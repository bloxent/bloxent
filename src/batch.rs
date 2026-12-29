//! One or many extensions behind one restore point. Everything they replace is kept before the first change. Then they go in a few at a time,
//! with one look at the panel after each few. What does not work goes back to what it was, and the others stay.

use crate::ops::{self, Look, Origins, Outcome, Seen, count};
use crate::package::{Package, content_hash};
use crate::panel::{Panel, State};
use crate::store::{Before, Change, Point, Store};
use crate::ui::{Dot, Ui};
use std::collections::BTreeSet;

/// So many are installed by one start of the panel's command line. A bad one is on the panel no longer than these take.
pub const AT_A_TIME: usize = 8;

/// What goes behind one restore point.
pub struct Task<'a> {
    pub command: &'a str,
    /// In the order they have to go in.
    pub packages: &'a [Package],
    pub from: Origins,
    /// One failure takes all of them back.
    pub whole: bool,
    /// New ones that stay switched off until somebody switches them on.
    pub off: BTreeSet<String>,
    /// Copies the database also when none of them changes a table.
    pub database: bool,
}

pub struct Batch {
    pub done: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub point: Point,
}

struct Run<'a> {
    panel: &'a Panel,
    store: &'a mut Store,
    ui: &'a mut Ui,
    task: &'a Task<'a>,
    /// The panel as it was after the last extension that is through.
    look: Look,
    point: Point,
    done: Vec<String>,
    failed: Vec<(String, String)>,
}

pub fn install_all(panel: &Panel, store: &mut Store, ui: &mut Ui, look: Look, task: &Task) -> Result<Batch, String> {
    let point = store.begin(task.command)?;
    crate::admin::begun(panel, store, task.command, &task.packages.iter().map(|p| p.manifest.id.as_str()).collect::<Vec<_>>());
    let theme = look.state.theme.clone();
    let mut run = Run { panel, store, ui, task, look, point, done: Vec::new(), failed: Vec::new() };
    if let Err(why) = run.keep() {
        return Err(format!("{} Nothing was changed.", run.store.failed(&mut run.point, why)));
    }
    if let Err(why) = run.all(&theme) {
        return Err(if run.point.changes.is_empty() {
            format!("{} Nothing was changed.", run.store.failed(&mut run.point, why))
        } else if run.point.result == "failed" {
            why
        } else {
            format!("{why} What was begun goes back with: blx undo")
        });
    }
    run.point.result = if run.done.is_empty() { "failed" } else { "done" }.into();
    run.store.write_point(&run.point)?;
    run.store.tidy();
    Ok(Batch { done: run.done, failed: run.failed, point: run.point })
}

impl Run<'_> {
    /// The way back for all of them, before anything is touched.
    fn keep(&mut self) -> Result<(), String> {
        let packages = self.task.packages;
        if self.task.database || packages.iter().any(Package::has_migrations) {
            self.ui.busy("Copying the database");
            ops::save_database(self.panel, self.store, &mut self.point)?;
        }
        // What a single one replaces is kept right before it goes in.
        if packages.len() > 1 {
            self.ui.busy("Keeping what is there now");
            let state = self.look.state.clone();
            let (there, new): (Vec<&str>, Vec<&str>) = packages.iter().map(|p| p.manifest.id.as_str()).partition(|id| state.extensions.contains_key(*id));
            for saved in self.panel.save_many(&there)? {
                self.store.put(&self.point, &format!("{}.{}", saved.id, saved.kind), &saved.bytes)?;
            }
            // Something can lie there under a name without being installed. All of it belongs to the owner.
            let lying = if new.is_empty() { Vec::new() } else { self.panel.lying(&new)? };
            for p in packages {
                let (id, after) = (&p.manifest.id, Some(p.manifest.version.clone()));
                if lying.contains(id) {
                    ops::remember(self.panel, self.store, &mut self.point, &state, id, after, true)?;
                    self.tell_raw();
                    continue;
                }
                let origin = self.store.memory.projects.get(id).cloned();
                let before = state.extensions.get(id).map(|e| Before { version: e.manifest.version.clone(), enabled: e.enabled, raw: false, origin });
                let files = before.is_some();
                self.point.changes.push(Change { id: id.clone(), before, after, files, done: false });
            }
            self.store.write_point(&self.point)?;
        }
        self.ui.step(Dot::Good, "Restore", if self.point.database { "point saved, with the database" } else { "point saved" });
        Ok(())
    }

    fn all(&mut self, theme: &str) -> Result<(), String> {
        let packages = self.task.packages;
        if let [one] = packages {
            ops::remember(self.panel, self.store, &mut self.point, &self.look.state, &one.manifest.id, Some(one.manifest.version.clone()), true)?;
            self.tell_raw();
            self.alone(one)?;
        } else {
            let there: Vec<&str> = self.point.changes.iter().filter(|c| c.before.is_some()).map(|c| c.id.as_str()).collect();
            ops::give_back(self.panel, self.ui, &there);
            // Noted before: if this is cut off, an update must not take somebody else's extension of the same name.
            for (id, origin) in &self.task.from {
                self.store.came_from(id, origin.as_ref())?;
            }
            let mut through = 0;
            // On an empty panel the first one also shows whether blx can read the list of this panel.
            for few in groups(packages, self.look.state.extensions.is_empty()) {
                self.ui.busy(&format!("Installing, {through} of {}", packages.len()));
                if let [one] = few { self.alone(one)? } else { self.few(few, theme)? }
                through += few.len();
                if self.task.whole && !self.failed.is_empty() {
                    break;
                }
            }
        }
        if self.task.whole && !self.failed.is_empty() {
            return self.all_back(theme);
        }
        if packages.len() > 1 && !self.done.is_empty() {
            let off = self.done.iter().filter(|id| self.look.state.extensions.get(*id).is_some_and(|e| !e.enabled)).count();
            let on = self.done.len() - off;
            let mut words = Vec::new();
            if on > 0 {
                words.push(if on == 1 { "1 extension is running".into() } else { format!("{on} extensions are running") });
            }
            if off > 0 {
                words.push(format!("{} installed, still off", if on > 0 { off.to_string() } else { count(off, "extension") }));
            }
            self.ui.step(Dot::Good, "Install", &words.join(", "));
        }
        Ok(())
    }

    fn tell_raw(&mut self) {
        if let Some(change) = self.point.changes.last().filter(|c| c.before.as_ref().is_some_and(|b| b.raw)) {
            self.ui.step(Dot::Care, "Copy", &format!("something called {} lies in the panel that it cannot read. All of it is kept in point {}", change.id, self.point.number));
        }
    }

    fn change(&self, id: &str) -> Result<Change, String> {
        self.point.changes.iter().find(|c| c.id == id).cloned().ok_or_else(|| "nothing to change".into())
    }

    fn enable(&self, change: &Change) -> bool {
        change.before.as_ref().map_or(!self.task.off.contains(&change.id), |b| b.enabled)
    }

    /// One by itself, with a look of its own.
    fn alone(&mut self, package: &Package) -> Result<(), String> {
        let m = &package.manifest;
        let change = self.change(&m.id)?;
        let single = self.task.packages.len() == 1;
        let enable = self.enable(&change);
        match ops::apply(self.panel, self.store, self.ui, &mut self.point, &self.look, package, &change, &self.task.from, enable)? {
            Outcome::Running(state, web) => {
                self.look = Look { state, web };
                if single {
                    let on = self.look.state.extensions.get(&m.id).is_some_and(|e| e.enabled);
                    self.ui.step(Dot::Good, "Install", &format!("{} {} {}", m.name, m.version, if on { "is running" } else { "is installed, still off" }));
                }
                self.through(&[package])
            }
            Outcome::Reverted(why) => {
                let why = format!("{why}{}", ops::what_helps(&why, &m.id));
                self.ui.step(Dot::Bad, "Install", &format!("{}: {why}", m.name));
                self.failed.push((m.id.clone(), why));
                // When all go back, the point still leads to the copy of the database.
                if !self.task.whole {
                    self.point.changes.retain(|c| c.id != m.id);
                }
                self.store.write_point(&self.point)
            }
        }
    }

    /// Written at once: if the power goes, it is known where it stopped.
    fn through(&mut self, some: &[&Package]) -> Result<(), String> {
        for p in some {
            let id = &p.manifest.id;
            self.store.memory.prints.insert(id.clone(), content_hash(&p.files));
            self.done.push(id.clone());
            if let Some(change) = self.point.changes.iter_mut().find(|c| c.id == *id) {
                change.done = true;
            }
        }
        self.store.save_memory()?;
        self.store.write_point(&self.point)
    }

    /// A few in one start of the panel's command line. If anything is wrong afterwards, those it can be about go back and in again one by one.
    fn few(&mut self, few: &[Package], theme: &str) -> Result<(), String> {
        let own: Vec<&str> = few.iter().map(|p| p.manifest.id.as_str()).collect();
        let folder = self.panel.stage_all(&few.iter().map(|p| (p.manifest.id.as_str(), p.archive.as_slice())).collect::<Vec<_>>(), "blx")?;
        let mut commands = Vec::new();
        for id in &own {
            let mut words = vec!["p:extension:install".to_string(), format!("{folder}/{id}.blx"), "--replace".into()];
            if self.enable(&self.change(id)?) {
                words.push("--enable".into());
            }
            commands.push(words);
        }
        let said = self.panel.many(&commands);
        self.panel.unstage(&folder);
        let refused: BTreeSet<&str> = own.iter().zip(&said).filter(|(_, said)| said.is_err()).map(|(id, _)| *id).collect();
        let seen = self.look.seen(self.panel, self.ui, &own)?;
        if refused.is_empty() && seen.worse().is_none() {
            self.look = Look { state: seen.state, web: seen.web };
            return self.through(&few.iter().collect::<Vec<_>>());
        }

        self.ui.busy("Going back with what did not work");
        let mut back = suspects(few, &refused, &seen);
        if let Some(why) = seen.worse().filter(|_| back.len() == few.len()) {
            self.ui.step(Dot::Care, "Again", &format!("together {why}, so {} go in one after the other. That takes longer", count(few.len(), "extension")));
        }
        let mut gone = BTreeSet::new();
        let mut now = seen;
        loop {
            self.back(&back.difference(&gone).cloned().collect(), &refused, now.down.is_none(), theme)?;
            gone.extend(back.iter().cloned());
            now = self.look.seen(self.panel, self.ui, &own)?;
            let Some(why) = now.worse() else { break };
            if gone.len() == few.len() {
                return Err(format!("{why}. Going back did not fix it. See blx doctor."));
            }
            back = own.iter().map(|id| (*id).to_string()).collect();
        }
        self.look = Look { state: now.state, web: now.web };
        self.through(&few.iter().filter(|p| !gone.contains(&p.manifest.id)).collect::<Vec<_>>())?;
        for package in few.iter().filter(|p| gone.contains(&p.manifest.id)) {
            self.ui.busy(&format!("Trying {} by itself", package.manifest.name));
            self.alone(package)?;
            if self.task.whole && !self.failed.is_empty() {
                break;
            }
        }
        Ok(())
    }

    /// Some of them become what they were, the last first, because one can need another.
    fn back(&self, which: &BTreeSet<String>, refused: &BTreeSet<&str>, runs: bool, theme: &str) -> Result<(), String> {
        let now = self.panel.state()?;
        if now.crashed {
            let all: Vec<&Change> = self.point.changes.iter().filter(|c| which.contains(&c.id)).collect();
            ops::put_back_crashed(self.panel, self.store, &self.point, &all, &now)?;
            return ops::settle_theme(self.panel, theme);
        }
        for change in self.point.changes.iter().rev().filter(|c| which.contains(&c.id)) {
            let now = self.panel.state()?;
            // What the panel refused it has put back by itself.
            if !(runs && refused.contains(change.id.as_str()) && ops::same(&now, change)) {
                ops::put_back(self.panel, self.store, &self.point, change, &now)?;
            }
        }
        ops::settle_theme(self.panel, theme)
    }

    /// One did not work, and they belong together.
    fn all_back(&mut self, theme: &str) -> Result<(), String> {
        let done: Vec<Change> = self.point.changes.iter().rev().filter(|c| c.done).cloned().collect();
        if !done.is_empty() {
            self.ui.busy("Going back");
            ops::files_back(self.panel, self.store, &self.point, &done)?;
            ops::settle_theme(self.panel, theme)?;
        }
        for id in self.task.packages.iter().map(|p| &p.manifest.id) {
            let change = self.change(id)?;
            if change.done {
                ops::forget(self.store, &change);
            } else {
                self.store.came_from(id, change.before.as_ref().and_then(|b| b.origin.as_ref()))?;
            }
        }
        self.store.save_memory()?;
        self.done.clear();
        Ok(())
    }
}

/// The packages in the pieces they go in. The page Bloxent goes by itself: nothing else should run while its own files change.
fn groups(packages: &[Package], first_alone: bool) -> Vec<&[Package]> {
    let mut all = Vec::new();
    let mut from = 0;
    for (n, p) in packages.iter().enumerate() {
        let alone = p.manifest.id == crate::admin::ID || (first_alone && n == 0);
        if alone && from < n {
            all.push(&packages[from..n]);
            from = n;
        }
        if alone || n + 1 - from == AT_A_TIME || n + 1 == packages.len() {
            all.push(&packages[from..=n]);
            from = n + 1;
        }
    }
    all
}

/// Which of a few have to go back: those the panel refused, those that do not start, and what needs one of them. All of them when it cannot be told.
fn suspects(few: &[Package], refused: &BTreeSet<&str>, seen: &Seen) -> BTreeSet<String> {
    let own = |id: &str| few.iter().any(|p| p.manifest.id == id);
    if seen.down.is_some() || seen.bad.iter().any(|(id, _)| !own(id)) {
        return few.iter().map(|p| p.manifest.id.clone()).collect();
    }
    let mut back: BTreeSet<String> = refused.iter().map(|id| (*id).to_string()).chain(seen.bad.iter().map(|(id, _)| id.clone())).collect();
    // Whatever is needed comes first, so one way through is enough.
    for p in few {
        if p.manifest.requires.extensions.keys().any(|id| back.contains(id)) {
            back.insert(p.manifest.id.clone());
        }
    }
    back
}

/// The quick way out for several. What it does not manage, the careful way does afterwards.
pub fn remove_many(panel: &Panel, ids: &[&str], state: &State) {
    let mut commands: Vec<Vec<String>> = Vec::new();
    for id in ids.iter().filter(|id| **id != state.theme) {
        let Some(e) = state.extensions.get(*id) else { continue };
        if e.enabled {
            commands.push(vec!["p:extension:disable".into(), (*id).into()]);
        }
        commands.push(vec!["p:extension:remove".into(), (*id).into()]);
    }
    for some in commands.chunks(2 * AT_A_TIME) {
        panel.many(some);
    }
}

/// The quick way back to the versions from before, for those that are on or off as they were. The same goes for what it does not manage.
pub fn reinstall_many(panel: &Panel, store: &Store, point: &Point, changes: &[&Change]) -> Result<(), String> {
    panel.own_all(&changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>());
    for some in changes.chunks(AT_A_TIME) {
        let saved: Vec<(&str, Vec<u8>)> = some.iter().map(|c| Ok((c.id.as_str(), store.get(point, &format!("{}.tar.gz", c.id))?))).collect::<Result<_, String>>()?;
        let folder = panel.stage_saved(&saved.iter().map(|(id, bytes)| (*id, bytes.as_slice())).collect::<Vec<_>>())?;
        let commands: Vec<Vec<String>> = some.iter().map(|c| vec!["p:extension:install".into(), format!("{folder}/{}", c.id), "--replace".into()]).collect();
        panel.many(&commands);
        panel.unstage(&folder);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::Web;

    fn package(id: &str, needs: &str) -> Package {
        let manifest = format!(r#"{{"id":"{id}","name":"{id}","version":"1.0.0","requires":{{"extensions":{{{needs}}}}}}}"#);
        Package { manifest: crate::package::parse_manifest(manifest.as_bytes()).unwrap(), files: Default::default(), archive: Vec::new() }
    }

    fn sizes(packages: &[Package], first: bool) -> Vec<usize> {
        let groups = groups(packages, first);
        assert_eq!(groups.concat_ids(), packages.iter().map(|p| p.manifest.id.clone()).collect::<Vec<_>>(), "every one once, in order");
        groups.iter().map(|g| g.len()).collect()
    }

    trait Ids {
        fn concat_ids(&self) -> Vec<String>;
    }

    impl Ids for Vec<&[Package]> {
        fn concat_ids(&self) -> Vec<String> {
            self.iter().flat_map(|g| g.iter().map(|p| p.manifest.id.clone())).collect()
        }
    }

    #[test]
    fn a_few_at_a_time_and_the_page_by_itself() {
        let some = |n: usize| (0..n).map(|n| package(&format!("e{n}"), "")).collect::<Vec<_>>();
        assert_eq!(sizes(&some(0), false), [0usize; 0]);
        assert_eq!(sizes(&some(8), false), [8]);
        assert_eq!(sizes(&some(17), false), [8, 8, 1]);
        assert_eq!(sizes(&some(10), true), [1, 8, 1]);
        let mut last = some(9);
        last.push(package(crate::admin::ID, ""));
        assert_eq!(sizes(&last, false), [8, 1, 1]);
        let mut first = vec![package(crate::admin::ID, "")];
        first.extend(some(3));
        assert_eq!(sizes(&first, true), [1, 3]);
        first.insert(2, package(crate::admin::ID, ""));
        assert_eq!(sizes(&first, false), [1, 1, 1, 2]);
    }

    #[test]
    fn a_bad_one_takes_only_those_along_that_need_it() {
        let few = [package("node", ""), package("backups", r#""node":"^1.0""#), package("copies", r#""backups":"*""#), package("players", "")];
        let seen = |down: Option<&str>, bad: &[&str]| Seen { state: State::default(), web: Web::Fine, down: down.map(String::from), bad: bad.iter().map(|id| ((*id).to_string(), "x".to_string())).collect() };
        let names = |refused: &[&str], seen: Seen| suspects(&few, &refused.iter().copied().collect(), &seen).into_iter().collect::<Vec<_>>();
        assert_eq!(names(&["players"], seen(None, &[])), ["players"]);
        assert_eq!(names(&[], seen(None, &["node"])), ["backups", "copies", "node"]);
        assert_eq!(names(&["players"], seen(None, &["copies"])), ["copies", "players"]);
        assert_eq!(names(&[], seen(Some("the panel stopped working"), &[])).len(), 4);
        assert_eq!(names(&[], seen(None, &["somebody-elses"])).len(), 4, "one of the few is why, and nobody can say which");
    }
}
