//! The commands. Each one looks first, saves a way back, changes, then looks again.

use crate::batch::{Task, install_all};
use crate::conf;
use crate::color;
use crate::directory::{Directory, newer};
use crate::github;
use crate::menu;
use crate::package::{self, Package, content_hash, design, fixed_colours, theme_colours};
use crate::needs;
use crate::php;
use crate::slips;
use crate::panel::{Panel, Place, Rows, State, TRIED, Web, unmounted, untried};
use crate::store::{self, Before, Change, Loading, Origin, Point, RESTORE, Store, ended, when};
use crate::ui::{Dot, Ui};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub struct Options {
    pub dry_run: bool,
    pub yes: bool,
    pub with_database: bool,
    pub allow_design: bool,
    /// Take an extension from another place than before.
    pub new_source: bool,
    /// The developer's own work in progress.
    pub own: bool,
    /// With `backup restore`: take over the keys of the backup.
    pub with_key: bool,
    /// With `backup restore`: use a backup of another panel version.
    pub other_version: bool,
    /// With `backup restore`: use a copy that was made while the database may have been only half there.
    pub half: bool,
    /// With `admin`, the first time: leave the look of the panel as it is.
    pub no_theme: bool,
    /// With `admin`, the first time: neither extensions nor the theme.
    pub only_tool: bool,
    /// With `admin`, the first time: a kit instead of everything.
    pub kit: Option<String>,
    pub directory: Option<String>,
}

pub type Done = Result<Value, String>;

/// What the panel looked like before a change, to compare with after it.
pub struct Look {
    pub state: State,
    pub web: Web,
}

impl Look {
    pub fn new(panel: &Panel) -> Result<Self, String> {
        panel.database_there()?;
        std::thread::scope(|scope| {
            let web = scope.spawn(|| panel.web());
            let state = panel.state()?;
            Ok(Look { state, web: web.join().unwrap_or(Web::Unknown("no answer".into())) })
        })
    }

    pub fn healthy(&self) -> Result<(), String> {
        if self.state.crashed || matches!(self.web, Web::Broken(_)) {
            return Err(if self.state.closed { "The panel is in maintenance mode, so blx could not see whether a change works. Nothing was changed. Open it first: blx doctor --fix" } else { "The panel is already down, so nothing was changed. Start with blx doctor." }.into());
        }
        Ok(())
    }

    /// What got worse since `self`, in plain words. `own` are the extensions the change was about. People go on working while
    /// blx does: what a request of theirs ran into in another extension is only told, not counted.
    pub fn compare(&self, panel: &Panel, ui: &mut Ui, own: &[&str]) -> Result<(State, Option<String>), String> {
        let seen = self.seen(panel, ui, own)?;
        let worse = seen.worse();
        Ok((seen.state, worse))
    }

    /// The same with everything that got worse, one by one.
    pub fn seen(&self, panel: &Panel, ui: &mut Ui, own: &[&str]) -> Result<Seen, String> {
        let Look { state, mut web } = Look::new(panel)?;
        // It opened before. No answer now can be a moment of bad luck, twice it is not.
        if self.web == Web::Fine && matches!(web, Web::Unknown(_)) {
            web = panel.web();
            if let Web::Unknown(_) = web {
                web = Web::Broken("the page does not answer any more".into());
            }
        }
        let mut seen = Seen { state, web, down: None, bad: Vec::new() };
        if seen.state.crashed {
            seen.down = Some("the panel stopped working".into());
            return Ok(seen);
        }
        if let (Web::Fine, Web::Broken(why)) = (&self.web, &seen.web) {
            seen.down = Some(format!("the panel stopped working, {why}"));
            return Ok(seen);
        }
        let new: Vec<_> = seen.state.extensions.iter()
            .filter(|(id, e)| !e.error.is_empty() && self.state.extensions.get(*id).is_none_or(|b| b.error != e.error))
            .collect();
        if !new.is_empty() {
            let phases = panel.phases();
            let mut faults = None;
            for (id, e) in new {
                let broken = !matches!(phases.get(id).map(String::as_str), Some(phase) if !LOADING.contains(&phase));
                let had = self.state.extensions.get(id).is_some_and(|b| !b.error.is_empty());
                match blame(broken, own.contains(&id.as_str()), had) {
                    Blame::Change => {
                        let at = if broken { faults.get_or_insert_with(|| panel.faults()).get(id) } else { None };
                        seen.bad.push((id.clone(), match at {
                            Some((file, line)) => format!("{id} does not start. {file}, line {line}: \"{}\"", e.error.trim_end_matches('.')),
                            None => format!("{id} {}, \"{}\"", if broken { "does not start" } else { "reports an error" }, e.error),
                        }));
                    }
                    Blame::Others => ui.step(Dot::Care, "By the way", &format!("{id} reported an error meanwhile, not because of this change: \"{}\"", e.error)),
                    Blame::Nobody => {}
                }
            }
        }
        Ok(seen)
    }
}

/// A second look at the panel, next to the first.
pub struct Seen {
    pub state: State,
    pub web: Web,
    /// Why the panel as a whole does not work any more.
    pub down: Option<String>,
    /// The extensions that got worse, each with its reason.
    pub bad: Vec<(String, String)>,
}

impl Seen {
    pub fn worse(&self) -> Option<String> {
        self.down.clone().or_else(|| self.bad.first().map(|(_, why)| why.clone()))
    }
}

/// The panel's own words for an extension that could not be loaded. Every other phase is something that ran later.
const LOADING: [&str; 3] = ["register", "boot", "compatibility"];

/// Which extensions the panel skips. The others with an error run: something in them went wrong once, and the panel keeps that note until they are switched off and on.
pub fn skipped(panel: &Panel, state: &State) -> BTreeSet<String> {
    let failed: Vec<&String> = state.extensions.iter().filter(|(_, e)| e.enabled && !e.error.is_empty()).map(|(id, _)| id).collect();
    if failed.is_empty() {
        return BTreeSet::new();
    }
    let phases = panel.phases();
    failed.into_iter().filter(|id| !matches!(phases.get(*id).map(String::as_str), Some(phase) if !LOADING.contains(&phase))).cloned().collect()
}

#[derive(Debug, PartialEq)]
enum Blame {
    Change,
    Others,
    Nobody,
}

/// Whether a new error counts against the change: an extension that does not start any more, or the changed one itself.
fn blame(broken: bool, own: bool, had: bool) -> Blame {
    match (broken, own, had) {
        (true, ..) | (_, true, false) => Blame::Change,
        (_, false, false) => Blame::Others,
        _ => Blame::Nobody,
    }
}

pub fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// Looks at the panel while the terminal shows that something is going on.
pub fn look_at(panel: &Panel, ui: &Ui) -> Result<Look, String> {
    ui.busy("Looking at your panel");
    let look = Look::new(panel);
    ui.quiet();
    look
}

fn need<'a>(state: &'a State, id: &str) -> Result<&'a crate::panel::Installed, String> {
    if !package::valid_id(id) {
        return Err("That is not an extension name. See blx list.".into());
    }
    state.extensions.get(id).ok_or_else(|| format!("{id} is not installed. See blx list."))
}

/// Extensions that are on and need `id`.
fn dependents(state: &State, id: &str) -> Vec<String> {
    state.extensions.iter().filter(|(_, e)| e.enabled && e.manifest.requires.extensions.contains_key(id)).map(|(k, _)| k.clone()).collect()
}

pub fn info(panel: &Panel, ui: &Ui) -> Done {
    let look = look_at(panel, ui)?;
    let on = look.state.extensions.values().filter(|e| e.enabled).count();
    let off = look.state.extensions.len() - on;
    let errors = look.state.extensions.values().filter(|e| e.enabled && !e.error.is_empty()).count() + look.state.invalid.len();
    let health = if look.state.crashed || matches!(look.web, Web::Broken(_)) {
        format!("{} the panel is down, run blx doctor", ui.dot(&Dot::Bad))
    } else if errors > 0 {
        format!("{} {}, run blx doctor", ui.dot(&Dot::Care), count(errors, "problem"))
    } else {
        format!("{} all good", ui.dot(&Dot::Good))
    };
    let row = |k: &str, v: &str| format!("{} {v}", ui.soft(&format!("{k:<10}")));
    ui.logo(&[
        format!("{} {}", ui.bold("Bloxent"), ui.soft("by Zrzur")),
        row("Version", env!("CARGO_PKG_VERSION")),
        row("Panel", &look.state.version),
        row("Place", &panel.place_text()),
        row("Extensions", &format!("{on} on, {off} off")),
        row("Health", &health),
    ]);
    Ok(json!({"byteprint": env!("CARGO_PKG_VERSION"), "panel": look.state.version, "theme": look.state.theme, "on": on, "off": off, "problems": errors, "down": look.state.crashed || matches!(look.web, Web::Broken(_))}))
}

pub fn query(panel: &Panel, ui: &Ui, id: &str) -> Done {
    let state = panel.state()?;
    let e = need(&state, id)?;
    let m = &e.manifest;
    let row = |k: &str, v: &str| ui.line(&format!("  {} {v}", ui.soft(&format!("{k:<12}"))));
    let about = panel.about(id)?;
    let word = |key: &str| about[key].as_str().map(package::plain).filter(|t| !t.is_empty());
    let stopped = skipped(panel, &state).contains(id);
    ui.line(&format!("{} {} {}", ui.dot(if e.enabled && e.error.is_empty() { &Dot::Good } else if stopped { &Dot::Bad } else if e.enabled { &Dot::Care } else { &Dot::Off }), ui.bold(&m.name), m.version));
    row("Name", id);
    row("State", &if !e.enabled { "off".into() } else if e.error.is_empty() { "on".to_string() } else if stopped { format!("not working: {}", e.error) } else { format!("on. Something in it failed once: {}", e.error) });
    for (label, value) in [("Description", m.description.clone()), ("Author", word("author")), ("Needs panel", m.requires.panel.as_deref().map(package::plain))] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            row(label, &value);
        }
    }
    if !m.requires.extensions.is_empty() {
        row("Needs", &m.requires.extensions.keys().map(|k| package::plain(k)).collect::<Vec<_>>().join(", "));
    }
    for screen in about["ui"]["screens"].as_array().into_iter().flatten() {
        let (area, path) = (screen["area"].as_str().unwrap_or("server"), package::plain(screen["path"].as_str().unwrap_or_default()));
        row("Page", &match area { "admin" => format!("/panel/{path}"), "account" => format!("/account/{path}"), _ => format!("/server/…/{path}") });
    }
    Ok(json!({"id": id, "on": e.enabled, "error": e.error, "manifest": about}))
}

/// The panel's own log, for a report or a search.
pub fn debug(panel: &Panel, ui: &Ui, lines: &str) -> Done {
    let text = panel.log(lines)?;
    if text.trim().is_empty() {
        ui.line("The panel has written nothing down.");
    }
    let all: Vec<String> = text.lines().map(package::plain).collect();
    all.iter().for_each(|line| ui.raw(line));
    if !all.is_empty() {
        ui.line(&ui.soft("Read it before you share it: it can hold names, addresses and paths."));
    }
    Ok(json!({"lines": all}))
}

pub fn list(panel: &Panel, store: &Store, ui: &Ui) -> Done {
    let state = panel.state()?;
    let cut: BTreeMap<String, u32> = store.stopped(panel).iter().flat_map(|p| p.changes.iter().filter(|c| !c.done).map(|c| (c.id.clone(), p.number))).collect();
    if state.extensions.is_empty() && state.invalid.is_empty() {
        ui.line(&format!("No extensions yet. Add one with {}.", ui.cmd("blx install <file>")));
    } else {
        let skipped = skipped(panel, &state);
        let wide = state.extensions.keys().chain(state.invalid.keys()).map(String::len).max().unwrap_or(0).max(9);
        let version = state.extensions.values().map(|e| e.manifest.version.len()).max().unwrap_or(0).max(7);
        ui.line(&ui.soft(&format!("  {:<wide$}  {:<version$}  State", "Extension", "Version")));
        for (id, e) in &state.extensions {
            let (dot, word) = match (e.enabled, e.error.is_empty()) {
                (false, _) => (Dot::Off, "off".to_string()),
                (true, true) => (Dot::Good, "on".to_string()),
                (true, false) if skipped.contains(id) => (Dot::Bad, format!("not working: {}", e.error)),
                (true, false) => (Dot::Care, format!("on. Something in it failed once: {}", e.error)),
            };
            let (dot, word) = if cut.contains_key(id) { (Dot::Care, format!("{word}, but its last change was cut off")) } else { (dot, word) };
            let word = if e.unread { format!("{word}, but its extension.json cannot be read by blx") } else { word };
            ui.line(&format!("{} {}  {}  {word}", ui.dot(&dot), ui.bold(&format!("{:<wide$}", crate::names::short(id))), ui.soft(&format!("{:<version$}", e.manifest.version))));
        }
        for (id, error) in &state.invalid {
            ui.line(&format!("{} {}  {:<version$}  cannot be read: {error}", ui.dot(&Dot::Bad), ui.bold(&format!("{:<wide$}", crate::names::short(id))), ""));
        }
    }
    if !cut.is_empty() {
        ui.line("");
        ui.line(&format!("What was cut off goes back to before with {}", ui.cmd("blx undo --cut-off")));
    }
    let rows: Vec<Value> = state.extensions.iter().map(|(id, e)| json!({"id": id, "name": e.manifest.name, "version": e.manifest.version, "on": e.enabled, "error": e.error, "readable": !e.unread, "cut_off": cut.get(id)})).collect();
    Ok(json!({"extensions": rows, "unreadable": state.invalid}))
}

/// The checks shared by install, update and validate. Returns what must stop the install.
pub fn inspect(ui: &mut Ui, package: &Package, allow_design: bool) -> Result<(), String> {
    ui.step(Dot::Good, "Package", &count(package.files.len(), "file"));
    if package.manifest.description.as_deref() == Some("Say in one sentence what it does.") {
        ui.step(Dot::Care, "Text", "say in one sentence what it does, under description");
    }
    let found = design(&package.manifest, &package.files);
    let some = |list: &[String]| list.iter().take(3).map(|s| package::plain(s)).collect::<Vec<_>>().join(", ");
    if !found.repaints.is_empty() {
        let text = format!("repaints the whole panel: {}", some(&found.repaints));
        ui.step(if allow_design { Dot::Care } else { Dot::Bad }, "Design", &text);
        if !allow_design {
            return Err(format!("{} would change how your panel looks. To install it anyway, add --allow-design. If it is yours, start your styles with your prefix.", package.manifest.name));
        }
    } else if !found.unprefixed.is_empty() {
        ui.step(Dot::Care, "Design", &format!("{} could clash with other extensions: {}", count(found.unprefixed.len(), "style"), some(&found.unprefixed)));
    } else {
        ui.step(Dot::Good, "Design", if package.manifest.is_theme() { "a theme for the whole panel" } else { "keeps your theme" });
    }
    if package.manifest.is_theme() {
        for (scheme, tokens) in theme_colours(&package.manifest, &package.files) {
            ui.step(Dot::Off, if scheme == "dark" { "Dark" } else { "Light" }, &ui.swatch(&color::palette(&tokens)));
            let pairs = color::readable(&tokens);
            for (name, far, _) in pairs.iter().filter(|p| !p.2) {
                ui.step(Dot::Care, "Readable", &format!("{name} is hard to read in {scheme}, {far:.1} to 1"));
            }
            // Below 2 to 1 a text is as good as invisible. Between that and easy to read it stays the author's choice.
            if let Some((name, far, _)) = pairs.iter().find(|p| p.1 < 2.0) {
                return Err(format!("Nobody can read {name} in {scheme}: {far:.1} to 1. Make its colour and the one behind it more different."));
            }
            if !pairs.is_empty() && pairs.iter().all(|p| p.2) {
                ui.step(Dot::Good, "Readable", &format!("every text in {scheme} is easy to read"));
            }
        }
    } else {
        let own = if package.manifest.id == crate::admin::ID { Vec::new() } else { fixed_colours(&package.files) };
        if !own.is_empty() {
            ui.step(Dot::Care, "Colours", &format!("{} of its own that no theme changes: {}", count(own.len(), "colour"), some(&own)));
        }
    }
    if package.files.get("dist/client.js").is_some_and(|js| !String::from_utf8_lossy(js).contains("default")) {
        ui.step(Dot::Care, "Script", "has no export default, so the panel does not start it");
    }
    let brings = |f: &(&String, &Vec<u8>)| f.0.ends_with(".js") && String::from_utf8_lossy(f.1).contains(".css");
    if !package.manifest.is_theme() && package.files.contains_key("dist/client.css") && !package.files.iter().any(|f| brings(&f)) {
        ui.step(Dot::Care, "Styles", "dist/client.css is never loaded, the panel does not do that by itself; https://github.com/bloxent/bloxent/blob/main/docs/developers.md#showing-something has the four lines");
    }
    let missing = package.missing_modules();
    if !missing.is_empty() {
        ui.step(Dot::Care, "Script", &format!("asks for {}, which the panel does not share, so its pages may not open", missing.join(", ")));
    }
    Ok(())
}

/// What only a builder is asked: PHP reads every file, and what the package names has to be there.
pub fn careful(ui: &mut Ui, package: &Package, names: &conf::Names) -> Result<Vec<String>, String> {
    let found = slips::find(package);
    let mut wrong: Vec<String> = found.wrong.iter().map(|one| names.text(one)).collect();
    ui.busy("PHP reads the files");
    let need = package.manifest.requires.php.as_str();
    let seen = php::look(&package.files, need);
    ui.quiet();
    match seen? {
        php::Seen::Fine(version, _) if version.is_empty() => {}
        php::Seen::Fine(version, left) if left.is_empty() => ui.step(Dot::Good, "PHP", &format!("{version} reads every file")),
        php::Seen::Fine(version, left) => ui.step(Dot::Care, "PHP", &format!("{version} gave up on {}, mostly because it is too large. It was not checked", left.iter().take(3).map(|file| names.one(file)).collect::<Vec<_>>().join(", "))),
        php::Seen::Slips(bad) => wrong.splice(0..0, bad.iter().map(|(file, line, why)| format!("{}, line {line}: {}", names.one(file), why.trim_end_matches('.')))).for_each(drop),
        php::Seen::Nobody => ui.step(Dot::Care, "PHP", &format!("the PHP files were not checked: this machine has no PHP {} or newer and no panel in Docker. blx lab brings one, and then a slip is found here", php::wanted(need))),
    }
    if wrong.is_empty() {
        return Ok(found.hints.iter().map(|one| names.text(one)).collect());
    }
    let more = wrong.len().saturating_sub(12);
    wrong.truncate(12);
    if more > 0 {
        wrong.push(format!("and {more} more"));
    }
    Err(format!("The code has mistakes.\n{}", wrong.join("\n")))
}

pub fn validate(ui: &mut Ui, path: &str, names: &conf::Names) -> Done {
    let package = Package::open(Path::new(path))?;
    let print = content_hash(&package.files);
    card(ui, &package, &print);
    inspect(ui, &package, false)?;
    let mut hints = careful(ui, &package, names)?;
    hints.extend(package.files.iter().filter(|(file, _)| file.ends_with(".php") && !file.contains("vendor/"))
        .flat_map(|(file, bytes)| jobs(&String::from_utf8_lossy(bytes)).into_iter().map(move |hint| format!("{}: {hint}", package::plain(&names.one(file))))));
    let some = |all: &[String]| {
        let few: Vec<String> = all.iter().take(3).map(|s| package::plain(&s.chars().take(160).collect::<String>())).collect();
        format!("{}{}", few.join(", "), if all.len() > 3 { format!(" and {} more", all.len() - 3) } else { String::new() })
    };
    let way = format!("Let the part inside mark what is around it with data-{}, and ask for that: https://github.com/bloxent/bloxent/blob/main/docs/developers.md#styles-that-keep-the-panel-fast", package.manifest.id);
    let styles = package::styles(&package.files);
    if !styles.gates.is_empty() {
        return Err(format!("These styles make every page of the panel slow, because they begin with :has(...) on something every page has: {}. {way}.", some(&styles.gates)));
    }
    if !styles.slow.is_empty() {
        hints.push(format!("these styles cost time at every change inside what they begin with, because something wide follows :has(...): {}. {way}", some(&styles.slow)));
    }
    hints.iter().for_each(|hint| ui.step(Dot::Care, "Hint", hint));
    ui.line(&ui.bold("Ready to install."));
    Ok(json!({"id": package.manifest.id, "version": package.manifest.version, "print": print, "hints": hints}))
}

/// Scheduled jobs that cost every panel something, also one where nothing is set up. Only a hint: the maker may have a reason.
fn jobs(php: &str) -> Vec<&'static str> {
    let code: String = php.lines().filter(|l| !["//", "*", "/*", "#"].iter().any(|c| l.trim_start().starts_with(c))).flat_map(|l| [l, "\n"]).collect();
    // One job goes from $schedule-> to the ; that is not inside its brackets.
    let one = |rest: &str| {
        let mut deep = 0i32;
        let end = rest.find(|c| {
            deep += match c { '(' | '{' | '[' => 1, ')' | '}' | ']' => -1, _ => 0 };
            c == ';' && deep <= 0
        });
        rest[..end.unwrap_or(rest.len())].to_string()
    };
    let all: Vec<String> = code.split("$schedule->").skip(1).map(one).collect();
    let mut hints = Vec::new();
    if all.iter().any(|job| (job.contains("->everyMinute()") || job.contains("->cron('* * * * *')")) && !job.contains("->when(") && !job.contains("->skip(")) {
        hints.push("a job runs every minute without a question first. Add ->when(...), so that it rests while nothing is set up");
    }
    if all.iter().any(|job| job.contains("->runInBackground()")) {
        hints.push("runInBackground starts PHP twice for each run. Short work on your own tables goes into ->call(...), work that asks another server into the queue");
    }
    hints
}

pub fn card(ui: &Ui, package: &Package, print: &str) {
    let m = &package.manifest;
    ui.card(print, &[format!("{} {}", ui.bold(&m.name), m.version), m.description.clone().unwrap_or_default()]);
}

/// Saves the way back for one extension into the point.
pub fn remember(panel: &Panel, store: &Store, point: &mut Point, state: &State, id: &str, after: Option<String>, files: bool) -> Result<(), String> {
    let origin = store.memory.projects.get(id).cloned();
    let mut before = state.extensions.get(id).map(|e| Before { version: e.manifest.version.clone(), enabled: e.enabled, raw: false, origin: origin.clone() });
    // Not installed can also mean that the panel cannot read it. Whatever lies there under its name belongs to the owner.
    if files && before.is_none() {
        let (all, rows) = (panel.save_all(id)?, panel.rows(id)?);
        let seen = Rows::read(&rows);
        if !all.is_empty() || !seen.is_empty() {
            store.put(point, &format!("{id}.all.tar.gz"), &all)?;
            store.put(point, &format!("{id}.rows.json"), &rows)?;
            let (version, enabled) = seen.extension.map_or(("unreadable".into(), true), |row| (package::plain(&row.version), row.enabled));
            before = Some(Before { version, enabled, raw: true, origin });
        }
    }
    let files = files && before.is_some();
    if files && before.as_ref().is_some_and(|b| !b.raw) {
        store.put(point, &format!("{id}.tar.gz"), &panel.save(id)?)?;
        if let Some(uploads) = panel.save_uploads(id)? {
            store.put(point, &format!("{id}.uploads.tar.gz"), &uploads)?;
        }
    }
    point.changes.push(Change { id: id.into(), before, after, files, done: false });
    store.write_point(point)
}

/// Takes back what is noted about an extension: its print, and the place it came from.
pub fn forget(store: &mut Store, change: &Change) {
    store.memory.prints.remove(&change.id);
    match change.before.as_ref().and_then(|b| b.origin.clone()) {
        Some(origin) => store.memory.projects.insert(change.id.clone(), origin),
        None => store.memory.projects.remove(&change.id),
    };
}

/// Every extension that is on and needs this one, also through others: in the order in which they can be switched off.
fn resting(state: &State, id: &str) -> Vec<String> {
    fn collect(state: &State, id: &str, found: &mut Vec<String>) {
        for (other, e) in &state.extensions {
            if e.enabled && e.manifest.requires.extensions.contains_key(id) && !found.contains(other) {
                collect(state, other, found);
                found.push(other.clone());
            }
        }
    }
    let mut found = Vec::new();
    collect(state, id, &mut found);
    found
}

/// Puts one extension back to how the point remembers it.
pub fn put_back(panel: &Panel, store: &Store, point: &Point, change: &Change, now: &State) -> Result<(), String> {
    let id = change.id.as_str();
    let off = now.crashed;
    let present = now.extensions.contains_key(id) || now.invalid.contains_key(id);
    match &change.before {
        None if present => {
            if now.theme == id {
                panel.wear("classic", off)?;
            }
            if now.extensions.get(id).is_some_and(|e| e.enabled) {
                panel.expect(&["p:extension:disable", id], off)?;
            }
            panel.own(id);
            if now.invalid.contains_key(id) {
                return panel.put_all(id, &[], &[]);
            }
            panel.expect(&["p:extension:remove", id], off)
        }
        None => Ok(()),
        Some(before) if before.raw => {
            let (all, rows) = (store.get(point, &format!("{id}.all.tar.gz"))?, store.get(point, &format!("{id}.rows.json"))?);
            if now.theme == id {
                panel.wear("classic", off)?;
            }
            if now.extensions.get(id).is_some_and(|e| e.enabled) {
                // It may not even stop well any more. Its files go either way.
                let _ = panel.expect(&["p:extension:disable", id], off);
            }
            panel.own(id);
            panel.put_all(id, &all, &rows)
        }
        Some(before) => {
            if now.theme == id && (change.files || !before.enabled) {
                panel.wear("classic", off)?;
            }
            if change.files {
                let old = store.get(point, &format!("{id}.tar.gz"))?;
                // Off first: replacing a crashing extension while it is on would start it again. The panel wants those off before that need it.
                let resting = resting(now, id);
                for other in &resting {
                    panel.expect(&["p:extension:disable", other], off)?;
                }
                if now.extensions.get(id).is_some_and(|e| e.enabled) {
                    panel.expect(&["p:extension:disable", id], off)?;
                }
                panel.own(id);
                panel.reinstall(id, &old, false, off)?;
                if before.enabled {
                    panel.expect(&["p:extension:enable", id], false)?;
                    for other in resting.iter().rev() {
                        panel.expect(&["p:extension:enable", other], off).map_err(|why| format!("it is back, but {other} needs it and stayed off: {why}"))?;
                    }
                    return Ok(());
                }
            }
            panel.expect(&[if before.enabled { "p:extension:enable" } else { "p:extension:disable" }, id], off && !change.files)
        }
    }
}

/// Several of them while one stops PHP for all. As long as that one is on, no other can be switched on again, and nobody can say which it is.
/// So all of them go off first. Then each comes back with the panel running, what is needed before what needs it.
pub fn put_back_crashed(panel: &Panel, store: &Store, point: &Point, changes: &[&Change], now: &State) -> Result<(), String> {
    let mut off: Vec<String> = Vec::new();
    for change in changes {
        let on = now.extensions.get(&change.id).is_some_and(|e| e.enabled);
        for id in resting(now, &change.id).into_iter().chain(on.then(|| change.id.clone())) {
            if !off.contains(&id) {
                off.push(id);
            }
        }
    }
    if off.contains(&now.theme) {
        panel.wear("classic", true)?;
    }
    for id in &off {
        panel.expect(&["p:extension:disable", id], true)?;
    }
    let mut left: Vec<&Change> = changes.to_vec();
    left.sort_by_key(|c| point.changes.iter().position(|p| p.id == c.id));
    while !left.is_empty() {
        let mut again = Vec::new();
        let mut why = String::new();
        let before = left.len();
        for change in left {
            if let Err(e) = put_back(panel, store, point, change, &panel.state()?) {
                why = format!("{} could not be put back: {e}", change.id);
                again.push(change);
            }
        }
        // One can wait for another. When nobody gets any further, that is the end of it.
        if again.len() == before {
            return Err(why);
        }
        left = again;
    }
    // Those that are no part of the change and only had to rest.
    for id in off.iter().rev().filter(|id| !changes.iter().any(|c| c.id == **id)) {
        panel.expect(&["p:extension:enable", id], false).map_err(|why| format!("{id} had to rest and stayed off: {why}"))?;
    }
    Ok(())
}

/// Goes back to the theme that was on, if the way back took it off.
pub fn settle_theme(panel: &Panel, want: &str) -> Result<(), String> {
    let now = panel.state()?;
    if now.theme == want || (want != "classic" && !now.extensions.get(want).is_some_and(|e| e.enabled)) {
        return Ok(());
    }
    panel.wear(want, false)
}

pub fn give_back(panel: &Panel, ui: &mut Ui, ids: &[&str]) {
    for (id, given) in panel.own_all(ids) {
        ui.step(Dot::Care, "Access", &format!("{} of {id} belonged to another user of this machine. The panel owns them again", count(given, "file")));
    }
}

/// Whether an extension is there, on or off and in the version it had before a change.
pub fn same(now: &State, change: &Change) -> bool {
    match (now.extensions.get(&change.id), &change.before) {
        (None, None) => !now.invalid.contains_key(&change.id),
        (Some(now), Some(before)) if !before.raw => now.manifest.version == before.version && now.enabled == before.enabled,
        _ => false,
    }
}

pub enum Outcome {
    /// And what the panel looks like with it.
    Running(State, Web),
    Reverted(String),
}

/// Installs one package that passed the checks and whose way back is in the point, and goes back if the panel gets worse.
#[allow(clippy::too_many_arguments)]
pub fn apply(panel: &Panel, store: &mut Store, ui: &mut Ui, point: &mut Point, look: &Look, package: &Package, change: &Change, from: &Origins, enable: bool) -> Result<Outcome, String> {
    let id = package.manifest.id.clone();
    if change.before.is_some() {
        give_back(panel, ui, &[&id]);
    }
    ui.busy(&format!("Installing {}", package.manifest.name));
    // Noted before: if this is cut off, an update must not take somebody else's extension of the same name.
    if let Some(origin) = from.get(&id) {
        store.came_from(&id, origin.as_ref())?;
    }
    if let Err(why) = panel.install(&package.archive, enable, false) {
        // The panel puts its own files back here; make sure nothing else is left.
        let (state, worse) = look.compare(panel, ui, &[&id])?;
        if worse.is_some() || !same(&state, change) {
            put_back(panel, store, point, change, &state)?;
            settle_theme(panel, &look.state.theme)?;
        }
        store.came_from(&id, change.before.as_ref().and_then(|b| b.origin.as_ref()))?;
        return Ok(Outcome::Reverted(why));
    }
    ui.busy("Making sure the panel runs");
    let seen = match look.seen(panel, ui, &[&id]) {
        Ok(seen) => seen,
        // The first extension on a panel whose list blx cannot read. Without the list the panel's own two commands have to do.
        Err(why) if change.before.is_none() && look.state.extensions.is_empty() => {
            let _ = panel.expect(&["p:extension:disable", &id], false);
            panel.expect(&["p:extension:remove", &id], false).map_err(|e| format!("{why} But {id} could not be taken out again: {e}"))?;
            store.came_from(&id, None)?;
            return Err(store.failed(point, why));
        }
        Err(why) => return Err(why),
    };
    if let Some(why) = seen.worse() {
        ui.busy("Going back");
        put_back(panel, store, point, change, &seen.state)?;
        store.came_from(&id, change.before.as_ref().and_then(|b| b.origin.as_ref()))?;
        settle_theme(panel, &look.state.theme)?;
        let (_, still) = look.compare(panel, ui, &[&id])?;
        return match still {
            None => Ok(Outcome::Reverted(why)),
            Some(still) => Err(format!("{why}. Going back did not fix it: {still}. See blx doctor.")),
        };
    }
    Ok(Outcome::Running(seen.state, seen.web))
}

pub fn save_database(panel: &Panel, store: &Store, point: &mut Point) -> Result<(), String> {
    store.put_database(point, &panel.dump()?)?;
    point.database = true;
    store.write_point(point)
}

fn ways_out(id: &str) -> String {
    format!("Repair it: blx install <file>. Take it out, with a copy: blx remove {id}")
}

/// Adds what the packages need and puts everything in the order it has to be installed.
fn complete(state: &State, list: Option<&Directory>, mut all: Vec<Package>, own: bool) -> Result<Vec<Package>, String> {
    let mut n = 0;
    while n < all.len() {
        let name = all[n].manifest.name.clone();
        // Also when the package came from a file: whoever keeps the list knows why. Only its developer may, to repair it.
        if let Some(why) = list.filter(|_| !(own && n == 0)).and_then(|l| l.withdrawn(&all[n].manifest.id, &all[n].manifest.version)) {
            return Err(format!("{name} {} was withdrawn from the extension list: {why}. It was not installed.", all[n].manifest.version));
        }
        let needs: Vec<String> = all[n].manifest.requires.extensions.keys().map(|k| package::plain(k)).collect();
        for id in needs {
            if all.iter().any(|p| p.manifest.id == id) {
                continue;
            }
            match state.extensions.get(&id) {
                Some(e) if e.enabled => {}
                Some(_) => return Err(format!("{name} needs {id}, which is off. Turn it on with blx on {id}.")),
                None if state.invalid.contains_key(&id) => return Err(format!("{name} needs {id}, and the panel cannot read that one. {}", ways_out(&id))),
                None => match list.filter(|l| !l.versions(&id).is_empty()) {
                    Some(list) => all.push(listed(list, list.need(&id).map_err(|why| format!("{name} needs {id}. {why}"))?, &id)?),
                    None => return Err(format!("{name} needs {id}, which is not installed. Install {id} first.")),
                },
            }
        }
        n += 1;
    }
    let mut order: Vec<Package> = Vec::new();
    while !all.is_empty() {
        let free = all.iter().position(|p| !all.iter().any(|q| q.manifest.id != p.manifest.id && p.manifest.requires.extensions.contains_key(&q.manifest.id)));
        order.push(all.remove(free.unwrap_or(0)));
    }
    Ok(order)
}

pub fn listed(list: &Directory, entry: &crate::directory::Entry, id: &str) -> Result<Package, String> {
    let package = Package::from_archive(list.fetch(entry)?)?;
    package.not_ours()?;
    if package.manifest.id == id { Ok(package) } else { Err(format!("The file for {id} holds another extension. Nothing was installed.")) }
}

/// The place each extension comes from, for those where it is new or known: a project on GitHub, or no such place.
pub type Origins = BTreeMap<String, Option<Origin>>;

/// The panel says what an extension requires, in its own words. This adds what to do about it.
pub fn what_helps(why: &str, id: &str) -> String {
    let Some((_, wants)) = why.split_once("\" requires ") else { return String::new() };
    if wants.starts_with("panel ") || wants.starts_with("sdk ") {
        format!(" It was made for another version of the panel. Take a version that fits this one, see blx show {id}, or change the panel first: blx ready <version> says what works there.")
    } else if wants.starts_with("php ") {
        " PHP belongs to the machine of the panel; in Docker it comes with the panel's image.".into()
    } else if let Some(other) = wants.strip_prefix("enabled extension \"").and_then(|w| w.split('"').next()).filter(|o| package::valid_id(o)) {
        format!(" Bring that one first: blx install {other}, or blx update {other} if it is there and older.")
    } else {
        String::new()
    }
}

/// Whether somebody wrote a path and not a name: ./x, /x, C:\x, or a package with its ending. blx often runs as root, so a folder that
/// only happens to lie here under the name of an extension is never taken for it.
pub fn is_path(what: &str) -> bool {
    let small = what.to_lowercase();
    what.contains(['/', '\\']) || matches!(what, "." | "..") || what.as_bytes().get(1) == Some(&b':') || [".blx", ".byp", ".pteroext", ".blueprint"].iter().any(|end| small.ends_with(end))
}

/// The package behind a link, a path or a name, and its project on GitHub.
fn wanted(store: &Store, ui: &mut Ui, what: &str, kind: &str, options: &Options) -> Result<(Package, Option<Origin>), String> {
    if github::is(what) {
        return from_github(ui, &github::Place::new(what)?).map(|(package, from)| (package, Some(from)));
    }
    let nothing = || format!("There is no file or {kind} called {}.", package::plain(what));
    if is_path(what) {
        return if Path::new(what).exists() { Ok((Package::open(Path::new(what))?, None)) } else { Err(nothing()) };
    }
    let shown = package::plain(what);
    if Path::new(what).exists() {
        ui.step(Dot::Care, "Here", &format!("something called {shown} lies in this folder too. blx takes the one from the extension list; to mean yours, write ./{shown}"));
    }
    if !package::valid_id(what) {
        return Err(nothing());
    }
    let list = Directory::load(options.directory.as_deref())?;
    let entry = list.need(what)?;
    ui.busy("Downloading");
    // The list may name a file of the very project it came from before. That is no other place, and its updates stay where they were.
    let same = store.memory.projects.get(what).filter(|from| entry.is_from(&from.project)).cloned();
    Ok((listed(&list, entry, what)?, same))
}

pub fn install(panel: &Panel, store: &mut Store, ui: &mut Ui, what: &str, options: &Options) -> Done {
    if what.ends_with(".blueprint") {
        return Err(format!("This is an extension for v1. Bring it to v2 first: blx convert {}", package::plain(what)));
    }
    if is_path(what) && !github::is(what) && conf::is(Path::new(what)) && !conf::MADE.iter().any(|made| what.contains(made)) {
        return Err("This folder has to be built first: blx dev, or blx build for once.".into());
    }
    let (package, origin) = wanted(store, ui, what, "extension", options)?;
    install_package(panel, store, ui, package, origin.as_ref().map_or(Source::Plain, Source::GitHub), options)
}

/// Several at once: everything is looked at before the first change, and one restore point holds all of them. One that does not work goes back
/// to what it was, the others stay.
pub fn install_many(panel: &Panel, store: &mut Store, ui: &mut Ui, whats: &[String], options: &Options) -> Done {
    let command = format!("install {}", whats.iter().map(|what| if is_path(what) { Package::open(Path::new(what)).map_or_else(|_| package::plain(what), |p| p.manifest.id) } else { package::plain(what) }).collect::<Vec<_>>().join(" "));
    same_again(panel, store, ui, &command, options)?;
    let look = look_at(panel, ui)?;
    look.healthy()?;
    let mut packages: Vec<Package> = Vec::new();
    let mut from = Origins::new();
    let mut asked = Vec::new();
    for what in whats {
        if what.ends_with(".blueprint") {
            return Err(format!("{} is an extension for v1. Nothing was changed. Bring it to v2 first: blx convert {}", package::plain(what), package::plain(what)));
        }
        let nothing = |why: String| format!("{} Nothing was changed.", ended(why.trim_end_matches(" Nothing was changed.")));
        let (package, source) = if what == crate::admin::ID {
            let (ours, there) = (crate::admin::package()?, look.state.extensions.get(what));
            if let Some(there) = there.filter(|e| e.enabled && e.error.is_empty() && !newer(&ours.manifest.version, &e.manifest.version)) {
                ui.line(&format!("Bloxent is in your panel already, as {}.", there.manifest.version));
                asked.push(json!({"id": what, "version": there.manifest.version, "changed": false}));
                continue;
            }
            (ours, None)
        } else {
            let (package, origin) = wanted(store, ui, what, "extension", options).map_err(nothing)?;
            (package, Some(origin))
        };
        let m = package.manifest.clone();
        if packages.iter().any(|p| p.manifest.id == m.id) {
            return Err(format!("{} is named twice. Nothing was changed.", m.id));
        }
        ui.line(&format!("{} {}", ui.bold(&m.name), m.version));
        inspect(ui, &package, options.allow_design).map_err(nothing)?;
        let source = source.as_ref().map_or(Source::Own, |origin| origin.as_ref().map_or(Source::Plain, Source::GitHub));
        agree_to_source(ui, store, &look.state, Some(&m), &m.id, source, options).map_err(nothing)?;
        agree_to_older(ui, &look.state, &m, options)?;
        from.extend(source.notes(&m.id));
        asked.push(json!({"id": m.id, "version": m.version, "previous": look.state.extensions.get(&m.id).map(|e| &e.manifest.version), "installed": [m.id], "changed": !options.dry_run}));
        packages.push(package);
    }
    let list = list_for_warnings(ui, options);
    let known: BTreeSet<String> = packages.iter().map(|p| p.manifest.id.clone()).collect();
    let packages = complete(&look.state, list.as_ref(), packages, false).map_err(|why| if why.contains("Nothing was") { why } else { format!("{} Nothing was changed.", ended(&why)) })?;
    for extra in packages.iter().filter(|p| !known.contains(&p.manifest.id)) {
        ui.step(Dot::Good, "Needs", &format!("{} {}, which comes along", extra.manifest.name, extra.manifest.version));
        inspect(ui, extra, options.allow_design)?;
    }
    if options.dry_run || packages.is_empty() {
        ui.line(&if packages.is_empty() { "Nothing was changed.".to_string() } else { format!("Would install {}. Nothing was changed.", packages.iter().map(|p| p.manifest.id.as_str()).collect::<Vec<_>>().join(", ")) });
        return Ok(asked.into());
    }
    let batch = install_all(panel, store, ui, look, &Task { command: &command, packages: &packages, from, whole: false, off: BTreeSet::new(), database: false })?;
    ui.line("");
    if !batch.done.is_empty() {
        ui.line(&format!("Changed your mind? {}{}", ui.cmd("blx undo"), if batch.done.len() > 1 { format!(" takes all {} back", batch.done.len()) } else { String::new() }));
        ui.line(&ui.soft("Extensions can read everything your panel can. Keep only the ones you trust."));
    }
    if !batch.failed.is_empty() {
        let names: Vec<&str> = batch.failed.iter().map(|(id, _)| id.as_str()).collect();
        return Err(format!("{} installed, {} not: {}. {} as before. Your panel is running.", batch.done.len(), names.len(), names.join(", "), if names.len() == 1 { "It is" } else { "They are" }));
    }
    Ok(asked.into())
}

/// Where a package comes from, as far as it matters for who is trusted.
#[derive(Clone, Copy)]
pub enum Source<'a> {
    /// The section of blx itself, or what a developer is working on.
    Own,
    /// A file, or the extension list of the owner.
    Plain,
    /// The list, with a file from the releases of the very project the extension came from.
    Same,
    GitHub(&'a Origin),
}

impl Source<'_> {
    fn notes(self, id: &str) -> Origins {
        match self {
            Source::Own | Source::Same => Origins::new(),
            Source::Plain => Origins::from([(id.to_string(), None)]),
            Source::GitHub(origin) => Origins::from([(id.to_string(), Some(origin.clone()))]),
        }
    }
}

/// An installed extension was trusted because of where it came from. Somebody else's project under the same name gets no free ride.
fn agree_to_source(ui: &mut Ui, store: &Store, state: &State, m: Option<&package::Manifest>, id: &str, source: Source, options: &Options) -> Result<(), String> {
    if !state.extensions.contains_key(id) && !state.invalid.contains_key(id) {
        return Ok(());
    }
    // Nothing tells two authors apart but what they say. That is enough against a name chosen twice by chance.
    let others = m.zip(state.extensions.get(id)).filter(|(m, e)| !e.unread && !e.manifest.same_author(m)).map(|(m, e)| {
        let by = |m: &package::Manifest| m.author().map_or("does not say who made it".to_string(), |a| format!("is by {a}"));
        format!("the installed {id} {}, and this one {}. They may have nothing in common but the name", by(&e.manifest), by(m))
    });
    let why = match (store.memory.projects.get(id), source) {
        // Whoever builds has it in the hand, so a word is enough.
        (_, Source::Own) => {
            if let Some(why) = others {
                ui.step(Dot::Care, "Author", &why);
            }
            return Ok(());
        }
        (None, Source::Plain) | (_, Source::Same) => match others {
            Some(why) => why,
            None => return Ok(()),
        },
        (Some(was), Source::GitHub(now)) => match moved(was, now) {
            Some(why) => format!("{id} {why}"),
            None => return Ok(()),
        },
        (Some(was), Source::Plain) => format!("{id} came from github.com/{} so far. This one does not, and its updates would not come from there any more", was.project),
        (None, Source::GitHub(now)) => format!("{id} is installed, but not from github.com/{}. From now on its updates would come from there", now.project),
    };
    ui.step(Dot::Care, "Source", &why);
    if options.dry_run || options.new_source || ui.ask("Take this one in its place?") {
        return Ok(());
    }
    Err(format!("{id} was not touched, because it comes from another place or author than before. --yes is not enough for that. If you want it, add --new-source."))
}

/// Why a project is not the one an extension came from, in words that follow its name.
fn moved(was: &Origin, now: &Origin) -> Option<String> {
    if was.same(now) {
        None
    } else if was.project.eq_ignore_ascii_case(&now.project) {
        Some(format!("came from github.com/{}. There is another project under that name now, maybe of somebody else", was.project))
    } else if was.number.is_some() && was.number == now.number {
        Some(format!("came from github.com/{}. That project belongs to somebody else now: github.com/{}", was.project, now.project))
    } else {
        Some(format!("came from github.com/{} so far, and this is github.com/{}", was.project, now.project))
    }
}

/// An older version can meet settings and tables of the newer one.
fn agree_to_older(ui: &mut Ui, state: &State, m: &package::Manifest, options: &Options) -> Result<(), String> {
    let Some(now) = state.extensions.get(&m.id).map(|e| &e.manifest.version).filter(|now| !options.own && newer(now, &m.version)) else { return Ok(()) };
    ui.step(Dot::Care, "Older", &format!("{now} is installed, and {} is older. It may not understand what the newer one saved", m.version));
    if options.dry_run || options.yes || ui.ask("Put the older one in its place?") { Ok(()) } else { Err("Nothing was changed, because this version is older than the installed one. To agree without a question, add --yes.".into()) }
}

fn from_github(ui: &mut Ui, place: &github::Place) -> Result<(Package, Origin), String> {
    ui.busy("Asking GitHub");
    let origin = place.origin()?;
    let found = place.find(None)?;
    ui.busy("Downloading");
    let package = Package::from_archive(found.download()?)?;
    package.not_ours()?;
    ui.step(Dot::Good, "From", &format!("github.com/{}, release {}", origin.project, found.version));
    Ok((package, origin))
}

pub fn install_package(panel: &Panel, store: &mut Store, ui: &mut Ui, package: Package, source: Source, options: &Options) -> Done {
    let m = package.manifest.clone();
    card(ui, &package, &content_hash(&package.files));
    let look = look_at(panel, ui)?;
    look.healthy()?;
    inspect(ui, &package, options.allow_design)?;
    agree_to_source(ui, store, &look.state, Some(&m), &m.id, source, options)?;
    agree_to_older(ui, &look.state, &m, options)?;
    let old = look.state.extensions.get(&m.id).map(|e| e.manifest.version.clone());
    let list = list_for_warnings(ui, options);
    let packages = complete(&look.state, list.as_ref(), vec![package], options.own)?;
    for extra in packages.iter().filter(|p| p.manifest.id != m.id) {
        ui.step(Dot::Good, "Needs", &format!("{} {}, which comes along", extra.manifest.name, extra.manifest.version));
        inspect(ui, extra, options.allow_design)?;
    }
    if options.dry_run {
        ui.line(&match &old {
            Some(old) => format!("Would replace {old} with {}. Nothing was changed.", m.version),
            None => format!("Would install {} {}. Nothing was changed.", m.name, m.version),
        });
        return Ok(json!({"id": m.id, "version": m.version, "changed": false}));
    }
    let batch = install_all(panel, store, ui, look, &Task { command: &format!("install {}", m.id), packages: &packages, from: source.notes(&m.id), whole: true, off: BTreeSet::new(), database: false })?;
    if !batch.failed.is_empty() {
        let extra = if batch.point.database { format!(" It may have left tables behind; blx undo {} --with-database clears them.", m.id) } else { String::new() };
        return Err(format!("{} was not installed. Your panel is as it was before.{extra}", m.name));
    }
    ui.line("");
    ui.line(&ui.bold(&format!("{} is ready.", m.name)));
    if m.id == crate::admin::ID {
        ui.line("Open it in your panel: Admin, Bloxent.");
    }
    if m.is_theme() {
        ui.line(&format!("Show it to everyone: {}", ui.cmd(&format!("blx theme {}", m.id))));
    }
    ui.line(&format!("Changed your mind? {}", ui.cmd(&format!("blx undo {}", m.id))));
    ui.line(&ui.soft("Extensions can read everything your panel can. Keep only the ones you trust."));
    Ok(json!({"id": m.id, "version": m.version, "previous": old, "installed": batch.done, "changed": true}))
}

/// The extension list also says what was withdrawn. When it is set up but cannot be asked, the owner has to know.
fn list_for_warnings(ui: &mut Ui, options: &Options) -> Option<Directory> {
    let list = Directory::load(options.directory.as_deref());
    if let (Err(why), true) = (&list, options.directory.is_some()) {
        ui.step(Dot::Care, "List", &format!("whether this version was withdrawn is not known: {why}"));
    }
    list.ok()
}

/// Used by `blx dev` after the first install: same checks and same way back, without a new restore point.
pub fn reload(panel: &Panel, store: &mut Store, ui: &mut Ui, package: &Package) -> Done {
    inspect(ui, package, false)?;
    let id = package.manifest.id.as_str();
    let look = look_at(panel, ui)?;
    let was = match look.state.extensions.get(id) {
        Some(e) if e.enabled && !look.state.crashed => Some(panel.save(id)?),
        _ => None,
    };
    ui.busy("Installing");
    panel.own(id);
    panel.install(&package.archive, true, look.state.crashed)?;
    let (state, worse) = look.compare(panel, ui, &[id])?;
    if let Some(why) = worse {
        panel.expect(&["p:extension:disable", id], state.crashed)?;
        if let Some(was) = was {
            panel.reinstall(id, &was, true, state.crashed)?;
        }
        return Err(format!("{why}. The last working version is back."));
    }
    store.memory.prints.insert(id.to_string(), content_hash(&package.files));
    store.save_memory()?;
    Ok(json!({"id": id}))
}

/// An installed version the list warns about.
struct Withdrawn {
    id: String,
    version: String,
    reason: String,
    /// Whether a newer version is there to go to.
    update: bool,
    command: String,
}

fn withdrawn(list: &Directory, state: &State) -> Vec<Withdrawn> {
    state.extensions.iter().filter_map(|(id, e)| {
        let version = &e.manifest.version;
        let reason = list.withdrawn(id, version)?.to_string();
        let update = list.get(id).is_some_and(|n| newer(&n.version, version));
        Some(Withdrawn { id: id.clone(), version: version.clone(), reason, update, command: format!("blx {} {id}", if update { "update" } else { "off" }) })
    }).collect()
}

/// What could not be asked, one line for each reason. When GitHub has had enough, that is the same for dozens.
fn not_asked(silent: &[(String, String)]) -> Vec<String> {
    let mut whys: Vec<&String> = Vec::new();
    for (_, why) in silent {
        if !whys.contains(&why) {
            whys.push(why);
        }
    }
    whys.into_iter().map(|why| {
        let ids: Vec<&str> = silent.iter().filter(|(_, w)| w == why).map(|(id, _)| id.as_str()).collect();
        let more = if ids.len() > 3 { format!(" and {} more", ids.len() - 3) } else { String::new() };
        format!("{}{more}: {why}", ids[..ids.len().min(3)].join(", "))
    }).collect()
}

pub fn update(panel: &Panel, store: &mut Store, ui: &mut Ui, only: &[String], options: &Options) -> Done {
    same_again(panel, store, ui, UPDATE, options)?;
    let look = look_at(panel, ui)?;
    look.healthy()?;
    ui.busy("Asking for new versions");
    let from: Vec<_> = store.memory.projects.iter().filter(|(id, _)| look.state.extensions.contains_key(*id) && (only.is_empty() || only.contains(id))).collect();
    let listed_now = Directory::load(options.directory.as_deref());
    // GitHub answers sixty questions an hour. What the list offers from the very same project needs none.
    let from: Vec<_> = from.into_iter().filter(|(id, origin)| !listed_now.as_ref().is_ok_and(|l| l.offers(id, &origin.project))).collect();
    let mut list = match listed_now {
        Ok(list) => list,
        // Without a list there is still GitHub.
        Err(_) if options.directory.is_none() && !from.is_empty() => Directory::parse(br#"{"format":1,"extensions":[]}"#, "")?,
        Err(why) => return Err(why),
    };
    let theirs: Vec<String> = from.iter().map(|(id, _)| (*id).clone()).collect();
    let (projects, now_at, silent) = github::newest(from.into_iter())?;
    // Also for one that could not be asked: the list does not silently take its place.
    list.prefer(projects, &theirs);
    for line in not_asked(&silent) {
        ui.step(Dot::Care, "Not asked", &line);
    }
    for id in only {
        need(&look.state, id)?;
    }
    let wanted: Vec<_> = look.state.extensions.iter()
        .filter(|(id, _)| only.is_empty() || only.contains(id))
        .filter_map(|(id, e)| list.after(id, &e.manifest.version).map(|n| (id.clone(), e.manifest.version.clone(), n.clone())))
        .collect();
    let looked = if only.is_empty() { look.state.extensions.len() } else { only.len() };
    ui.step(Dot::Good, "Check", &count(looked, "extension"));
    for (id, e) in look.state.extensions.iter().filter(|(id, _)| only.is_empty() || only.contains(id)) {
        let top = list.versions(id).into_iter().next().filter(|n| newer(&n.version, &e.manifest.version));
        if let Some((n, why)) = top.and_then(|n| Some((n, n.withdrawn.as_ref()?))) {
            ui.step(Dot::Care, "Left out", &format!("{id} {} was withdrawn: {why}", n.version));
        }
    }
    let gone: Vec<Withdrawn> = withdrawn(&list, &look.state).into_iter().filter(|w| only.is_empty() || only.contains(&w.id)).collect();
    for w in &gone {
        ui.step(Dot::Bad, "Withdrawn", &format!("{} {}: {}", w.id, w.version, w.reason));
    }
    let gone_data: Vec<Value> = gone.iter().map(|w| json!({"id": w.id, "version": w.version, "reason": w.reason, "command": w.command})).collect();
    // What an update brings away needs no further word.
    let finish = |ui: &Ui| {
        let left: Vec<&Withdrawn> = gone.iter().filter(|w| !w.update).collect();
        for w in &left {
            ui.line(&format!("There is no newer version of {} to go to. To pause it: {}", w.id, ui.cmd(&w.command)));
        }
        if left.is_empty() {
            ui.line(&ui.bold(if silent.is_empty() { "Everything is up to date." } else { "Everything that could be asked about is up to date." }));
        }
    };
    // A panel that took everything also gets what the list has new. Nobody sees it before somebody switches it on.
    let fresh = if only.is_empty() { crate::whole::fresh(panel, store, &list, &look.state) } else { Vec::new() };
    for e in &fresh {
        ui.step(Dot::Care, "New", &format!("{} {}, comes along switched off: {}", e.title(), e.version, e.description.as_deref().unwrap_or(&e.id)));
    }
    // Bloxent's own page comes with this program, not from the list. It is a part of the same step.
    let page = look.state.extensions.get(crate::admin::ID).map(|e| e.manifest.version.clone()).filter(|_| (only.is_empty() || only.iter().any(|id| id == crate::admin::ID)) && crate::admin::is_older(&look.state));
    if wanted.is_empty() && fresh.is_empty() && page.is_none() {
        finish(ui);
        return Ok(json!({"updated": [], "withdrawn": gone_data, "not_asked": silent.iter().map(|(id, _)| id).collect::<Vec<_>>()}));
    }
    for (id, old, new) in &wanted {
        ui.step(Dot::Care, "New", &format!("{id} {old} to {}", new.version));
        for e in list.news(id, old, &new.version) {
            let notes: Vec<&str> = e.notes.as_deref().unwrap_or_default().lines().collect();
            ui.line(&format!("  {}", ui.soft(&format!("New in {}", e.version))));
            notes.iter().take(8).for_each(|l| ui.line(&format!("    {l}")));
            if notes.len() > 8 {
                ui.line(&format!("    {} {}", ui.soft("All of it:"), ui.cmd(&format!("blx show {id}"))));
            }
        }
    }
    if let Some(old) = &page {
        ui.step(Dot::Care, "New", &format!("the page Bloxent {old} to {}", env!("CARGO_PKG_VERSION")));
    }
    if options.dry_run {
        ui.line("Nothing was changed.");
        let mut available: Vec<Value> = wanted.iter().map(|(id, old, new)| json!({
            "id": id, "from": old, "to": new.version, "news": list.news(id, old, &new.version).iter().map(|e| json!({"version": e.version, "notes": e.notes})).collect::<Vec<_>>(),
        })).collect();
        available.extend(page.map(|old| json!({"id": crate::admin::ID, "from": old, "to": env!("CARGO_PKG_VERSION"), "news": []})));
        return Ok(json!({"available": available, "new": fresh.iter().map(|e| &e.id).collect::<Vec<_>>(), "withdrawn": gone_data}));
    }
    // Download and check everything before the first change.
    let mut packages: Vec<Package> = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    // Also a new name of the same project, or its number when it was not known yet.
    let mut trusted = Origins::new();
    let mut from_here = Vec::new();
    for (id, _, entry) in &wanted {
        if let Some(now) = now_at.get(id) {
            if let Err(why) = agree_to_source(ui, store, &look.state, None, id, Source::GitHub(now), options) {
                ui.step(Dot::Bad, "Kept", &why);
                failed.push((id.clone(), why));
                continue;
            }
            trusted.insert(id.clone(), Some(now.clone()));
        }
        from_here.push(entry.clone());
    }
    let old = from_here.len();
    from_here.extend(fresh.iter().cloned());
    let mut stays_off = BTreeSet::new();
    for (n, (entry, got)) in from_here.iter().zip(crate::whole::fetch_all(ui, &list, &from_here)).enumerate() {
        let (id, is_new) = (&entry.id, n >= old);
        let ready = got.and_then(|p| {
            let repaints = !options.allow_design && !design(&p.manifest, &p.files).repaints.is_empty();
            if is_new {
                return if repaints { Err("it would change how your panel looks".into()) } else { complete(&look.state, Some(&list), vec![p], false) };
            }
            // A release can be called 1.2.0 and still hold the old file. Without this it would be offered again for ever.
            let installed = &look.state.extensions[id].manifest.version;
            if !newer(&p.manifest.version, installed) {
                return Err(format!("it is offered as {}, but the file in it says {}, which is not newer than yours. Its maker has to correct that", entry.version, p.manifest.version));
            }
            if repaints {
                return Err("the new version repaints the whole panel".to_string());
            }
            if !now_at.contains_key(id) {
                let same = store.memory.projects.get(id).is_some_and(|was| entry.is_from(&was.project));
                agree_to_source(ui, store, &look.state, Some(&p.manifest), id, if same { Source::Same } else { Source::Plain }, options)?;
            }
            // Each one brings its own needs, so one that cannot be met holds back nobody else.
            complete(&look.state, Some(&list), vec![p], false)
        });
        match ready {
            Ok(more) => {
                for p in more {
                    if !packages.iter().any(|q| q.manifest.id == p.manifest.id) {
                        if is_new {
                            stays_off.insert(p.manifest.id.clone());
                        }
                        packages.push(p);
                    }
                }
            }
            Err(why) if is_new => ui.step(Dot::Care, "Left out", &format!("{id}: {why}")),
            Err(why) => {
                ui.step(Dot::Bad, "Skipped", &format!("{id}: {why}"));
                failed.push((id.clone(), why));
            }
        }
    }
    let mut packages = complete(&look.state, Some(&list), packages, false)?;
    // The page goes last: until then the one that is there can say that something was cut off.
    packages.extend(page.map(|_| crate::admin::package()).transpose()?);
    let mut updated = Vec::new();
    if !packages.is_empty() {
        let batch = install_all(panel, store, ui, look, &Task { command: UPDATE, packages: &packages, from: trusted, whole: false, off: stays_off, database: false })?;
        updated = batch.done;
        if let Some(known) = &mut store.memory.everything {
            known.extend(updated.iter().filter(|id| fresh.iter().any(|e| e.id == **id)).cloned());
            store.save_memory()?;
        }
        failed.extend(batch.failed);
    }
    let way_back = |ui: &Ui| ui.line(&format!("Changed your mind? {}{}", ui.cmd("blx undo"), if updated.len() > 1 { format!(" takes all {} back", updated.len()) } else { String::new() }));
    if !failed.is_empty() {
        if !updated.is_empty() {
            way_back(ui);
        }
        return Err(format!("{} updated, {} kept on the old version. Your panel is running.", updated.len(), failed.len()));
    }
    finish(ui);
    way_back(ui);
    Ok(json!({"updated": updated, "withdrawn": gone_data}))
}

/// The name of an update among the restore points.
const UPDATE: &str = "update";

/// The same line again after a cut: what it had begun goes back first, then it starts anew, so that one way back is left at the end. Not when
/// somebody changed one of its extensions since. Then the step stays as it is, and `blx undo --cut-off` still knows it.
fn same_again(panel: &Panel, store: &mut Store, ui: &mut Ui, command: &str, options: &Options) -> Result<(), String> {
    let Some(last) = store.stopped_for_certain().pop().filter(|p| p.command == command && !options.dry_run && store.cut_off().is_some_and(|c| c.number == p.number)) else { return Ok(()) };
    let state = panel.state()?;
    let untouched = |c: &Change| state.extensions.get(&c.id).is_none_or(|e| Some(&e.manifest.version) == c.after.as_ref() || Some(&e.manifest.version) == c.before.as_ref().map(|b| &b.version));
    if !last.changes.iter().all(untouched) {
        return Ok(());
    }
    ui.step(Dot::Care, "Again", "this was cut off before. What it had begun goes back first, then it starts anew");
    // Only what somebody put into one that is new since then needs a word.
    let empty = |c: &Change| c.before.is_some() || !state.extensions.contains_key(&c.id) || (panel.rows(&c.id).is_ok_and(|rows| Rows::read(&rows).settings.is_empty()) && panel.uploads(&c.id) == 0);
    let yes = options.yes || last.changes.iter().all(empty);
    undo(panel, store, ui, Some(&last.number.to_string()), &Options { yes, with_database: false, kit: None, directory: None, ..*options }).map(|_| ())
}

/// A setup written by `blx kit save`.
#[derive(serde::Serialize, serde::Deserialize)]
struct KitFile {
    format: u32,
    kit: String,
    extensions: Vec<KitItem>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct KitItem {
    id: String,
    version: String,
}

pub fn kits(ui: &Ui, options: &Options) -> Done {
    let list = Directory::load(options.directory.as_deref())?;
    if list.kits.is_empty() {
        ui.line("The extension list has no kits yet.");
    }
    for kit in &list.kits {
        ui.line(&format!("{}  {}", ui.bold(&kit.name), ui.soft(&kit.description)));
        ui.line(&format!("  {}", kit.extensions.join(", ")));
        ui.line(&format!("  {}", ui.cmd(&format!("blx kit {}", kit.id))));
    }
    Ok(json!({"kits": list.kits.iter().map(|k| json!({"id": k.id, "name": k.name, "extensions": k.extensions})).collect::<Vec<_>>()}))
}

pub fn kit_save(panel: &Panel, ui: &mut Ui, path: &str, options: &Options) -> Done {
    if Path::new(path).exists() && !options.yes {
        return Err(format!("{path} exists already. Choose another name, or add --yes to replace it."));
    }
    let state = panel.state()?;
    let extensions: Vec<KitItem> = state.extensions.iter().filter(|(id, e)| e.enabled && *id != crate::admin::ID).map(|(id, e)| KitItem { id: id.clone(), version: e.manifest.version.clone() }).collect();
    if extensions.is_empty() {
        return Err("No extension is on, so there is nothing to save.".into());
    }
    let again = if is_path(path) || path.to_lowercase().ends_with(".json") { path.to_string() } else { format!("./{path}") };
    let name = Path::new(path).file_stem().map_or("kit".into(), |n| n.to_string_lossy().into_owned());
    let count_text = count(extensions.len(), "extension");
    let kit = KitFile { format: 1, kit: name, extensions };
    let text = serde_json::to_string_pretty(&kit).map_err(|e| e.to_string())? + "\n";
    std::fs::write(path, text).map_err(|e| format!("{path} cannot be written: {e}."))?;
    ui.step(Dot::Good, "Saved", &format!("{count_text} in {path}"));
    if let Ok(list) = Directory::load(options.directory.as_deref()) {
        for item in kit.extensions.iter().filter(|i| list.get(&i.id).is_none()) {
            ui.step(Dot::Care, "Note", &format!("{} is not in the extension list, so install it from its file first", item.id));
        }
    }
    ui.line(&ui.soft("It holds names and versions only: no settings, passwords or data."));
    ui.line(&format!("On the next panel: {}", ui.cmd(&format!("blx kit {again}"))));
    Ok(json!({"file": path, "extensions": kit.extensions.len()}))
}

pub fn kit(panel: &Panel, store: &mut Store, ui: &mut Ui, what: &str, options: &Options) -> Done {
    if what == crate::whole::ALL {
        return crate::whole::run(panel, store, ui, false, &Options { kit: Some(what.into()), directory: options.directory.clone(), ..*options });
    }
    let list = Directory::load(options.directory.as_deref());
    let by_path = is_path(what) || what.to_lowercase().ends_with(".json");
    if !by_path && Path::new(what).exists() {
        let shown = package::plain(what);
        ui.step(Dot::Care, "Here", &format!("something called {shown} lies in this folder too. blx takes the kit from the extension list; to mean yours, write ./{shown}"));
    }
    let (name, ids) = if by_path {
        let bytes = std::fs::read(what).map_err(|e| format!("{what} cannot be read: {e}."))?;
        // The number first: a later format may look different in everything else.
        if package::is_later(&bytes) {
            return Err("This kit was made with a newer blx. Yours is brought up to date with: blx self-update".into());
        }
        let file: KitFile = serde_json::from_slice(&bytes).ok().filter(|file: &KitFile| file.format == 1).ok_or_else(|| format!("{what} is not a kit file."))?;
        (package::plain(&file.kit), file.extensions.into_iter().map(|e| e.id).collect::<Vec<_>>())
    } else {
        let list = list.as_ref().map_err(Clone::clone)?;
        let kit = list.kits.iter().find(|k| k.id == what).ok_or_else(|| format!("There is no kit called {}. See blx kit.", package::plain(what)))?;
        (kit.name.clone(), kit.extensions.clone())
    };
    same_again(panel, store, ui, &format!("kit {name}"), options)?;
    let look = look_at(panel, ui)?;
    look.healthy()?;
    ui.line(&ui.bold(&name));
    let mut missing = Vec::new();
    if let Some(twice) = ids.iter().enumerate().find(|(n, id)| ids[..*n].contains(id)).map(|(_, id)| id) {
        return Err(format!("The kit names {} twice. Nothing was changed.", package::plain(twice)));
    }
    for id in &ids {
        if !package::valid_id(id) {
            return Err("The kit names an extension that cannot exist.".into());
        }
        match look.state.extensions.get(id) {
            Some(e) if e.enabled => ui.step(Dot::Off, "Have", &format!("{} {}", e.manifest.name, e.manifest.version)),
            Some(_) => return Err(format!("{id} is installed but off. Turn it on first: blx on {id}")),
            None if look.state.invalid.contains_key(id) => return Err(format!("{id} lies in the panel, but the panel cannot read it. Nothing was changed. {}", ways_out(id))),
            None => {
                missing.push(list.as_ref().map_err(Clone::clone)?.need(id)?.clone());
            }
        }
    }
    let packages = match &list {
        Ok(list) => crate::whole::fetch_all(ui, list, &missing).into_iter().collect::<Result<Vec<_>, _>>()?,
        Err(_) => Vec::new(),
    };
    let packages = complete(&look.state, list.as_ref().ok(), packages, false)?;
    for p in &packages {
        ui.step(Dot::Good, "Adds", &format!("{} {}", p.manifest.name, p.manifest.version));
        if !options.allow_design && !design(&p.manifest, &p.files).repaints.is_empty() {
            return Err(format!("{} would change how your panel looks. Nothing was changed.", p.manifest.name));
        }
    }
    if packages.is_empty() {
        ui.line("You already have everything in this kit.");
        return Ok(json!({"installed": []}));
    }
    if options.dry_run {
        ui.line("Nothing was changed.");
        return Ok(json!({"would_install": packages.iter().map(|p| p.manifest.id.clone()).collect::<Vec<_>>()}));
    }
    if ui.can_ask() && !options.yes && !ui.ask(&format!("Add {}?", count(packages.len(), "extension"))) {
        return Err("Nothing was changed.".into());
    }
    let batch = install_all(panel, store, ui, look, &Task { command: &format!("kit {name}"), packages: &packages, from: Origins::new(), whole: true, off: BTreeSet::new(), database: false })?;
    if !batch.failed.is_empty() {
        return Err(format!("The kit was not installed, because {} did not work. Your panel is as it was before.", batch.failed[0].0));
    }
    ui.line("");
    ui.line(&ui.bold(&format!("{name} is ready.")));
    ui.line(&format!("Changed your mind? {}", ui.cmd("blx undo")));
    Ok(json!({"installed": batch.done}))
}

/// Which extensions work with another panel version, before the panel is upgraded.
pub fn ready(panel: &Panel, ui: &mut Ui, version: &str, options: &Options) -> Done {
    let state = panel.state()?;
    let list = Directory::load(options.directory.as_deref()).ok();
    let on: Vec<_> = state.extensions.iter().filter(|(_, e)| e.enabled).collect();
    let rule = |r: &Option<String>| r.clone().unwrap_or_else(|| "*".into());
    let newest: Vec<_> = on.iter().map(|(id, e)| list.as_ref().and_then(|l| l.get(id)).filter(|n| newer(&n.version, &e.manifest.version))).collect();
    let mut rules: Vec<String> = on.iter().map(|(_, e)| rule(&e.manifest.requires.panel)).collect();
    rules.extend(newest.iter().map(|n| n.map_or("*".into(), |n| rule(&n.panel))));
    let fits = panel.fits(version, &rules)?;
    let version = package::plain(version);
    let mut waiting = Vec::new();
    for (n, (id, e)) in on.iter().enumerate() {
        if fits[n] {
            let word = if e.manifest.requires.panel.is_none() { "does not say, so try it on a test panel" } else { "ready" };
            ui.step(if e.manifest.requires.panel.is_none() { Dot::Care } else { Dot::Good }, "Ready", &format!("{id}: {word}"));
        } else if let Some(new) = newest[n].filter(|_| fits[on.len() + n]) {
            ui.step(Dot::Care, "Update", &format!("{id}: {} works with it, so run blx update {id} first", new.version));
            waiting.push(json!({"id": id, "update_to": new.version}));
        } else {
            ui.step(Dot::Bad, "Not yet", &format!("{id}: made for {}", rules[n]));
            waiting.push(json!({"id": id, "made_for": rules[n]}));
        }
    }
    if waiting.is_empty() {
        ui.line(&ui.bold(&format!("Every extension says it works with {version}.")));
        return Ok(json!({"ready": true}));
    }
    Err(format!("{} not ready for {version}. The panel would skip them after the upgrade.", if waiting.len() == 1 { "1 extension is".into() } else { format!("{} extensions are", waiting.len()) }))
}

pub fn turn(panel: &Panel, store: &mut Store, ui: &mut Ui, id: &str, on: bool, options: &Options) -> Done {
    let look = look_at(panel, ui)?;
    if let Some(why) = look.state.invalid.get(id).filter(|_| package::valid_id(id)) {
        ui.step(Dot::Bad, "Unreadable", &format!("{id}: {why}"));
        let ways = ways_out(id);
        if on {
            return Err(format!("The panel cannot read {id}, so it cannot be turned on. {ways}"));
        }
        ui.line(&format!("{} {id} does not run, the panel skips what it cannot read. {ways}", ui.dot(&Dot::Off)));
        return Ok(json!({"id": id, "changed": false}));
    }
    let e = need(&look.state, id)?;
    let name = e.manifest.name.clone();
    let word = if on { "on" } else { "off" };
    if e.enabled == on {
        ui.line(&format!("{} {name} is already {word}.", ui.dot(if on { &Dot::Good } else { &Dot::Off })));
        return Ok(json!({"id": id, "changed": false}));
    }
    if on {
        look.healthy()?;
    } else {
        let users = dependents(&look.state, id);
        if !users.is_empty() {
            return Err(format!("{} needs {name}, so {name} stays on. To turn it off anyway, start with: blx off {}", users.join(", "), users[0]));
        }
    }
    if options.dry_run {
        ui.line(&format!("Would turn {name} {word}. Nothing was changed."));
        return Ok(json!({"id": id, "changed": false}));
    }
    let mut point = store.begin(&format!("{word} {id}"))?;
    if !on && look.state.theme == id {
        point.theme = Some(id.into());
        panel.wear("classic", look.state.crashed)?;
        ui.step(Dot::Good, "Theme", "the panel is back in its own look");
    }
    remember(panel, store, &mut point, &look.state, id, Some(e.manifest.version.clone()), false)?;
    panel.expect(&[if on { "p:extension:enable" } else { "p:extension:disable" }, id], look.state.crashed)
        .map_err(|why| store.failed(&mut point, format!("{name} was not turned {word}: {why}")))?;
    let (state, worse) = look.compare(panel, ui, &[id])?;
    if let Some(why) = worse.filter(|_| on) {
        put_back(panel, store, &point, &point.changes[0], &state)?;
        return Err(store.failed(&mut point, format!("{name} is still off: {why}. Your panel is as it was before.")));
    }
    point.result = "done".into();
    store.write_point(&point)?;
    store.tidy();
    store.memory.paused.retain(|p| p != id);
    store.save_memory()?;
    if on {
        ui.line(&format!("{} {name} is on.", ui.dot(&Dot::Good)));
    } else {
        ui.line(&format!("{} {name} is off. Its data is still here.", ui.dot(&Dot::Off)));
        ui.line(&format!("  {} {}", ui.soft("Back on with"), ui.cmd(&format!("blx on {id}"))));
    }
    Ok(json!({"id": id, "changed": true, "on": on}))
}

/// Sorted so that every extension comes after the ones it needs.
fn in_order(state: &State, ids: &BTreeSet<String>) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    while order.len() < ids.len() {
        let next: Vec<String> = ids.iter().filter(|id| !order.contains(id)).filter(|id| {
            state.extensions.get(*id).is_none_or(|e| e.manifest.requires.extensions.keys().all(|d| !ids.contains(d) || order.contains(d)))
        }).cloned().collect();
        if next.is_empty() {
            order.extend(ids.iter().filter(|id| !order.contains(id)).cloned().collect::<Vec<_>>());
        }
        order.extend(next);
    }
    order
}

pub fn turn_all(panel: &Panel, store: &mut Store, ui: &mut Ui, on: bool, options: &Options) -> Done {
    let look = look_at(panel, ui)?;
    let ids: BTreeSet<String> = if on {
        look.healthy()?;
        store.memory.paused.iter().filter(|id| look.state.extensions.get(*id).is_some_and(|e| !e.enabled)).cloned().collect()
    } else {
        look.state.extensions.iter().filter(|(_, e)| e.enabled).map(|(id, _)| id.clone()).collect()
    };
    let mut order = in_order(&look.state, &ids);
    if !on {
        order.reverse();
    }
    if order.is_empty() {
        ui.line(if on { "Nothing to turn on. blx on --all brings back what blx off --all turned off." } else { "Every extension is already off." });
        return Ok(json!({"changed": []}));
    }
    if options.dry_run {
        ui.line(&format!("Would turn {}: {}. Nothing was changed.", if on { "on" } else { "off" }, order.join(", ")));
        return Ok(json!({"changed": []}));
    }
    let mut point = store.begin(if on { "on --all" } else { "off --all" })?;
    let (mut changed, mut failed) = (Vec::new(), Vec::new());
    for id in &order {
        remember(panel, store, &mut point, &look.state, id, Some(look.state.extensions[id].manifest.version.clone()), false)?;
        let mut done = panel.expect(&[if on { "p:extension:enable" } else { "p:extension:disable" }, id], look.state.crashed || !on);
        if !on && done.as_ref().is_err_and(|why| why.contains("is active")) {
            // An active theme can only be turned off after going back to the panel's own.
            point.theme = Some(id.clone());
            done = panel.expect(&["p:theme:reset"], true).and_then(|()| panel.expect(&["p:extension:disable", id], true));
        }
        if on && done.is_ok() {
            let (state, worse) = look.compare(panel, ui, &[id])?;
            if let Some(why) = worse {
                put_back(panel, store, &point, point.changes.last().ok_or("nothing to undo")?, &state)?;
                done = Err(why);
            }
        }
        match done {
            Ok(()) => changed.push(id.clone()),
            Err(why) => {
                point.changes.pop();
                ui.step(Dot::Bad, if on { "Still off" } else { "Still on" }, &format!("{id}: {why}"));
                failed.push(id.clone());
            }
        }
    }
    point.result = if changed.is_empty() { "failed" } else { "done" }.into();
    store.write_point(&point)?;
    store.tidy();
    store.memory.paused = if on { failed.clone() } else { changed.clone() };
    if on {
        if let Some(theme) = store.memory.theme.take() {
            settle_theme(panel, &theme)?;
        }
    } else if point.theme.is_some() {
        store.memory.theme.clone_from(&point.theme);
    }
    store.save_memory()?;
    if !failed.is_empty() {
        return Err(format!("{} could not be turned {}.", count(failed.len(), "extension"), if on { "on" } else { "off" }));
    }
    if on {
        ui.line(&format!("{} {} on again.", ui.dot(&Dot::Good), count(changed.len(), "extension")));
    } else {
        ui.line(&format!("{} Every extension is off. Your data is still here.", ui.dot(&Dot::Off)));
        ui.line(&format!("  {} {}", ui.soft("Back on with"), ui.cmd("blx on --all")));
    }
    Ok(json!({"changed": changed}))
}

pub fn remove(panel: &Panel, store: &mut Store, ui: &mut Ui, id: &str, options: &Options) -> Done {
    let look = look_at(panel, ui)?;
    if let Some(why) = look.state.invalid.get(id).filter(|_| package::valid_id(id)) {
        return remove_unreadable(panel, store, ui, &look, id, why, options);
    }
    let name = need(&look.state, id)?.manifest.name.clone();
    let users = dependents(&look.state, id);
    if !users.is_empty() {
        return Err(format!("{} needs {name}. Remove or turn that off first.", users.join(", ")));
    }
    if options.dry_run {
        ui.line(&format!("Would remove {name}. Nothing was changed."));
        return Ok(json!({"id": id, "changed": false}));
    }
    if ui.can_ask() && !options.yes {
        let settings = panel.rows(id).map_or("its settings".into(), |rows| count(Rows::read(&rows).settings.len(), "setting"));
        ui.line(&ui.bold(&format!("{name} goes, and for good with it: {settings} and {}.", count(panel.uploads(id), "uploaded file"))));
        ui.line("blx keeps a copy, but those come back only together with the whole database as it is now.");
        if !ui.ask(&format!("Remove {name}?")) {
            return Err("Nothing was changed.".into());
        }
    }
    let files = panel.files().ok().and_then(|mut all| all.remove(id)).unwrap_or_default();
    let mut point = store.begin(&format!("remove {id}"))?;
    remember(panel, store, &mut point, &look.state, id, None, true).map_err(|why| store.failed(&mut point, why))?;
    // The panel deletes the extension's settings with it, so only the database can bring them back.
    // All of that comes before the first change, so a full disk stops it here with everything in place.
    save_database(panel, store, &mut point).map_err(|why| store.failed(&mut point, why))?;
    ui.step(Dot::Good, "Restore", "point saved, with the database");
    if look.state.theme == id {
        point.theme = Some(id.into());
        store.write_point(&point)?;
        panel.wear("classic", look.state.crashed)?;
    }
    give_back(panel, ui, &[id]);
    if let Err(why) = panel.expect(&["p:extension:remove", id], look.state.crashed) {
        settle_theme(panel, &look.state.theme)?;
        return Err(store.failed(&mut point, format!("{name} was not removed: {why}")));
    }
    point.result = "done".into();
    store.write_point(&point)?;
    store.tidy();
    store.memory.prints.remove(id);
    store.memory.projects.remove(id);
    store.memory.paused.retain(|p| p != id);
    store.save_memory()?;
    ui.line(&format!("{} {name} is removed, with its settings.", ui.dot(&Dot::Good)));
    let tables = tables_made(&files);
    let left = panel.tables(&tables);
    match &left {
        Ok(left) if left.is_empty() => {}
        Ok(left) => ui.line(&format!("  Still in the database: {}. They are used again when you install it again.", left.join(", "))),
        Err(_) => ui.line(&format!("  It may have left these tables in the database: {}.", tables.join(", "))),
    }
    let left = left.unwrap_or(tables);
    // Only an extension that is on hears that it is being removed. blx does not turn it on for that: there was a reason to turn it off.
    let missed = !look.state.extensions[id].enabled && cleans_up(&files);
    if missed {
        ui.line("  It was off, so its own clean-up did not run. If it runs without trouble, you can catch up:");
        ui.line(&format!("  {}", ui.cmd(&format!("blx undo {id} && blx on {id} && blx remove {id}"))));
    }
    ui.line(&format!("  {} {}", ui.soft("Bring it back with"), ui.cmd(&format!("blx undo {id}"))));
    ui.line(&format!("  {} {}", ui.soft("Also its settings and uploads, but then the whole database goes back:"), ui.cmd(&format!("blx undo {id} --with-database"))));
    Ok(json!({"id": id, "changed": true, "tables": left, "clean_up_missed": missed}))
}

/// The panel's own command refuses what it cannot read, so the folder, the page files, the uploads and the settings go directly.
fn remove_unreadable(panel: &Panel, store: &mut Store, ui: &mut Ui, look: &Look, id: &str, why: &str, options: &Options) -> Done {
    ui.step(Dot::Bad, "Unreadable", &format!("{id}: {why}"));
    if options.dry_run {
        ui.line(&format!("Would remove {id}. Nothing was changed."));
        return Ok(json!({"id": id, "changed": false}));
    }
    let users = dependents(&look.state, id);
    if !users.is_empty() {
        return Err(format!("{} needs {id}. Remove or turn that off first.", users.join(", ")));
    }
    if ui.can_ask() && !options.yes {
        ui.line(&ui.bold(&format!("{id} goes, with its settings and uploads. blx keeps a copy of all that lies there.")));
        if !ui.ask(&format!("Remove {id}?")) {
            return Err("Nothing was changed.".into());
        }
    }
    let mut point = store.begin(&format!("remove {id}"))?;
    remember(panel, store, &mut point, &look.state, id, None, true).map_err(|why| store.failed(&mut point, why))?;
    save_database(panel, store, &mut point).map_err(|why| store.failed(&mut point, why))?;
    ui.step(Dot::Good, "Restore", "point saved, with everything that lay there and the database");
    panel.own(id);
    panel.put_all(id, &[], &[]).map_err(|why| store.failed(&mut point, format!("{id} was not removed: {why}")))?;
    point.result = "done".into();
    store.write_point(&point)?;
    store.tidy();
    store.memory.prints.remove(id);
    store.memory.projects.remove(id);
    store.memory.paused.retain(|p| p != id);
    store.save_memory()?;
    ui.line(&format!("{} {id} is removed, with its settings and uploads.", ui.dot(&Dot::Good)));
    ui.line("  Its own clean-up could not run, so tables it made may still be in the database.");
    ui.line(&format!("  {} {}", ui.soft("Bring it back exactly as it lay there:"), ui.cmd(&format!("blx undo {id}"))));
    Ok(json!({"id": id, "changed": true, "unreadable": true}))
}

/// The tables its migrations create, as far as they are named there.
fn tables_made(files: &package::Files) -> Vec<String> {
    let made = regex_lite::Regex::new(r#"Schema::(?:connection\([^)]*\)->)?create\(\s*['"]([A-Za-z0-9_]+)['"]"#).expect("a fixed pattern");
    let code = files.iter().filter(|(path, _)| path.starts_with("database/migrations/") && path.ends_with(".php"));
    let mut all: Vec<String> = code.flat_map(|(_, text)| made.captures_iter(&String::from_utf8_lossy(text)).map(|c| c[1].to_string()).collect::<Vec<_>>()).collect();
    all.sort();
    all.dedup();
    all
}

/// Whether it does something of its own when it is removed.
fn cleans_up(files: &package::Files) -> bool {
    files.iter().filter(|(path, _)| path.ends_with(".php")).any(|(path, text)| {
        let text = String::from_utf8_lossy(text);
        if path.starts_with("byteprint/") { text.contains("'removing' => true") } else { text.contains("ExtensionRemov") }
    })
}

/// Puts extensions back to how a point remembers them.
pub fn files_back(panel: &Panel, store: &Store, point: &Point, changes: &[Change]) -> Result<(), String> {
    let mut rest: Vec<&Change> = changes.iter().collect();
    // Many go back together, which takes a fraction of the time. Whatever that leaves goes one by one, with more care.
    if changes.len() > 1 {
        let state = panel.state()?;
        rest = not_back(panel, store, point, rest, &state)?;
        if state.crashed {
            return put_back_crashed(panel, store, point, &rest, &state);
        }
        let new: Vec<&str> = rest.iter().filter(|c| c.before.is_none()).map(|c| c.id.as_str()).collect();
        if new.len() > 1 {
            crate::batch::remove_many(panel, &new, &state);
        }
        let on = |id: &str| state.extensions.get(id).map(|e| e.enabled);
        let old: Vec<&Change> = rest.iter().filter(|c| c.files && c.before.as_ref().is_some_and(|b| !b.raw && on(&c.id) == Some(b.enabled))).copied().collect();
        if old.len() > 1 {
            crate::batch::reinstall_many(panel, store, point, &old)?;
        }
        if new.len() > 1 || old.len() > 1 {
            rest = not_back(panel, store, point, rest, &panel.state()?)?;
        }
    }
    rest.into_iter().try_for_each(|change| put_back(panel, store, point, change, &panel.state()?).map_err(|why| format!("{} could not be put back: {why}", change.id)))
}

/// Those that do not lie there as the point remembers them, each file looked at. After a cut most of them were never touched.
fn not_back<'a>(panel: &Panel, store: &Store, point: &Point, changes: Vec<&'a Change>, now: &State) -> Result<Vec<&'a Change>, String> {
    let files = if changes.iter().any(|c| c.files) { panel.files()? } else { BTreeMap::new() };
    let back = |c: &Change| -> Result<bool, String> {
        // One with an error may have caught it from the change. Putting it back clears that.
        if !same(now, c) || now.extensions.get(&c.id).is_some_and(|e| !e.error.is_empty()) {
            return Ok(false);
        }
        if !c.files {
            return Ok(true);
        }
        let saved = store.get(point, &format!("{}.tar.gz", c.id))?;
        let saved = package::unpacked(flate2::read::GzDecoder::new(saved.as_slice()))?;
        Ok(files.get(&c.id).zip(saved.get(&c.id)).is_some_and(|(now, was)| content_hash(now) == content_hash(was)))
    };
    let mut rest = Vec::new();
    for change in changes {
        if !back(change)? {
            rest.push(change);
        }
    }
    Ok(rest)
}

/// The files people uploaded into their settings. Gives the names of those extensions that had some.
fn uploads_back(panel: &Panel, store: &Store, point: &Point, changes: &[Change]) -> Result<Vec<String>, String> {
    let name = |c: &Change| format!("{}.uploads.tar.gz", c.id);
    changes.iter().filter(|c| store.has(point, &name(c))).map(|c| panel.put_uploads(&store.get(point, &name(c))?).map(|()| c.id.clone())).collect()
}

/// Whether a copy holds nothing of an extension that was taken out, only the database and what goes with it.
fn only_database(point: &Point) -> bool {
    !point.changes.iter().any(|c| c.before.is_some() && c.after.is_none())
}

/// Loads the copy of a restore point while visitors see the maintenance page. If that fails, the database goes back to the copy made
/// a moment ago. If that fails too, the panel stays closed and the note about it stays: half a database is nothing to show anybody.
fn load_database(panel: &Panel, store: &mut Store, point: &Point, safety: Option<&Point>) -> Result<(), String> {
    let sql = store.get_database(point)?;
    store.close(panel)?;
    if let Err(why) = panel.restore(&sql) {
        drop(sql);
        let Some(copy) = safety else { return Err(why) };
        let load = || panel.restore(&store.get_database(copy)?);
        load().map_err(|e| format!("{why} The copy from just now could not be loaded either: {e}"))?;
        if !copy.changes.is_empty() {
            // The extensions may be back already, and have to go with it again.
            files_back(panel, store, copy, &copy.changes).and_then(|()| uploads_back(panel, store, copy, &copy.changes).map(|_| ())).and_then(|()| load()).map_err(|e| format!("{why} The extensions could not be put back to go with the copy from just now: {e}"))?;
        }
        store.as_before()?;
        store.whole(panel)?;
        panel.expect(&["cache:clear"], true)?;
        store.open_again(panel)?;
        return Err(format!("{why} The database and the extensions are as they were a moment ago. To try again: blx undo {} --with-database", point.number));
    }
    panel.expect(&["cache:clear"], true)?;
    store.open_again(panel)
}

/// Whether the panel is closed for visitors, and not by a blx that was cut off before it could open it again.
pub fn closed_by_owner(panel: &Panel, store: &Store) -> bool {
    panel.closed() && !store.memory.closed
}

/// Opens the notes for a command that changes the panel. With half a database there nothing else may, except what `settles` that.
pub fn enter(panel: &Panel, ui: &mut Ui, settles: bool) -> Result<Store, String> {
    let mut store = Store::open(panel, true)?;
    readable(&mut store, ui)?;
    let half = store.half();
    if let Some(half) = half.as_ref().filter(|_| !settles) {
        return Err(half.words());
    }
    if half.is_some() || !store.stopped_for_certain().is_empty() {
        ui.busy("The panel still finishes what a blx that was cut off had told it");
        panel.let_finish()?;
        panel.sweep();
        ui.quiet();
    }
    if half.is_some() {
        return Ok(store);
    }
    if store.memory.closed {
        let shut = panel.closed();
        match store.open_again(panel) {
            Ok(()) if shut => ui.step(Dot::Good, "Panel", "open again. blx had closed it for visitors and was cut off"),
            Ok(()) => {}
            Err(why) => ui.step(Dot::Bad, "Panel", &format!("still in maintenance mode. blx closed it and cannot open it yet: {}", why.trim_end_matches('.'))),
        }
    }
    Ok(store)
}

/// What is not known without the notes.
const NOTES: &str = "They say which extensions come from GitHub, what the files of each looked like, and what blx off --all paused. The restore points are not in them and stay";

/// Notes that cannot be read stop every command that changes something. Only somebody's word starts new ones.
pub fn readable(store: &mut Store, ui: &mut Ui) -> Result<(), String> {
    let Some(why) = store.unreadable.clone() else { return Ok(()) };
    let words = format!("What blx noted about this panel cannot be read: {}, {}", store.notes().display(), ended(&why));
    if ui.can_ask() && !store::wants_new_notes() {
        ui.line(&words);
        ui.line(&format!("{NOTES}. blx can start new ones and keep that file beside them."));
    }
    if !store::wants_new_notes() && !ui.ask("Go on without what is in it?") {
        return Err(format!("{words} Nothing was changed. {NOTES}. Put a good copy of that file back, or start new notes by adding --new-notes. The old file is kept then, under another name."));
    }
    let kept = store.start_anew()?;
    ui.step(Dot::Care, "Notes", &format!("start anew. The old ones are kept in {}", kept.display()));
    Ok(())
}

/// The same for a command that only looks.
pub fn mention_unreadable(store: &Store, ui: &mut Ui) {
    if let Some(why) = &store.unreadable {
        ui.step(Dot::Care, "Notes", &format!("what blx noted about this panel cannot be read, so something can be missing here: {}, {}", store.notes().display(), ended(why)));
    }
}

/// Somebody says that a database which was cut off half way is whole again. Only typed by hand, no option stands for it.
pub fn settle(panel: &Panel, store: &mut Store, ui: &mut Ui, options: &Options) -> Done {
    let Some(half) = store.half() else { return Err("There is nothing to settle: no way back with the database was cut off here.".into()) };
    if !half.by_word(store) {
        return Err(format!("The copy that finishes it is here, so this needs nobody's word. {}", half.words()));
    }
    ui.step(Dot::Bad, "Database", &half.words());
    if options.dry_run {
        ui.line("Would take your word that the database is whole. Nothing was changed.");
        return Ok(json!({"changed": false}));
    }
    if !ui.can_ask() {
        return Err("Nothing was changed. This takes the word of somebody who looked, so it is asked in a terminal only, and --yes does not answer it.".into());
    }
    ui.line("");
    ui.line(&ui.bold("blx cannot see whether the database is whole. A table can be empty or missing: servers, users, settings."));
    ui.line("Look first. If something is missing, bring it back from a copy of your own. After this no command warns of it any more, and the panel opens.");
    if menu::ask(ui, "If it is whole, type: the database is whole").is_none_or(|said| said.to_lowercase() != "the database is whole") {
        return Err("Nothing was changed.".into());
    }
    // The panel has to read it, or nobody can say that.
    let state = panel.state()?;
    // Whether the extensions of that point are back is seen, not asked.
    if let Some(mut point) = store.memory.loading.as_ref().and_then(|l| store.points().into_iter().find(|p| p.number == l.point && p.result == "unfinished" && p.command != RESTORE)) {
        let back = |c: &Change| state.extensions.get(&c.id).map(|e| &e.manifest.version) == c.before.as_ref().map(|b| &b.version);
        if point.changes.iter().all(back) {
            point.result = "undone".into();
            store.write_point(&point)?;
        }
    }
    store.as_before()?;
    store.whole(panel)?;
    ui.step(Dot::Good, "Settled", "by your word");
    store.open_again(panel).map_err(|why| left_open(store, why))?;
    ui.step(Dot::Good, "Panel", if panel.closed() { "closed for visitors, as you left it" } else { "open" });
    ui.line(&format!("See whether all is well: {}", ui.cmd("blx doctor")));
    Ok(json!({"changed": true}))
}

/// What a command that did not come to its end leaves for the next one.
pub fn left_open(store: &Store, why: String) -> String {
    match store.half() {
        Some(half) => format!("{} {}", ended(&why), half.words()),
        None if store.memory.closed => format!("{} Visitors still see the maintenance page. To open the panel: blx doctor --fix", ended(&why)),
        None => why,
    }
}

fn agree_to_database(ui: &Ui, point: &Point, options: &Options) -> Result<(), String> {
    ui.line("");
    ui.line(&ui.bold(&format!("The whole panel database goes back to {}.", when(point.time))));
    ui.line("Everything saved since then is lost: new servers, users, settings and other changes.");
    if options.yes || ui.ask("Go back with the database?") { Ok(()) } else { Err("Nothing was changed. To agree without a question, add --yes.".into()) }
}

/// `which` is an extension, or the number of a point as blx history shows it.
pub fn undo(panel: &Panel, store: &mut Store, ui: &mut Ui, which: Option<&str>, options: &Options) -> Done {
    let known = |id: &str| store.points().iter().any(|p| p.changes.iter().any(|c| c.id == id)) || panel.state().is_ok_and(|s| s.extensions.contains_key(id) || s.invalid.contains_key(id));
    let which = which.map(|typed| crate::names::id(typed, known));
    let which = which.as_deref();
    // When the panel's note about it is gone, another blx may have settled it, and people went on. Then this is a way back like any other:
    // it looks first, and keeps what is there now.
    let again = store.half().is_some_and(|h| h.gone);
    let resume = match store.half() {
        None => None,
        Some(half) => {
            let number = which.and_then(|w| w.parse::<u32>().ok());
            let point = half.taken_by(number, which.filter(|_| number.is_none())).filter(|_| options.with_database).cloned();
            let mut point = point.ok_or_else(|| half.words())?;
            if let Some(loading) = store.memory.loading.as_ref().filter(|l| again && l.point == point.number && point.result == "unfinished") {
                point.result = if loading.was.is_empty() { "done".into() } else { loading.was.clone() };
            }
            // The copy from before counts as long as it is not itself what is loaded.
            let safety = half.safety.filter(|s| s.number != point.number);
            Some((point, safety))
        }
    };
    go_back_to(panel, store, ui, which, resume, again, options).map_err(|why| left_open(store, why))
}

/// What was cut off, when this is the second way out of it. Its note has to stay: it names both ways, and says which point is open until then.
fn begun_with<'a>(store: &Store, points: &'a [Point], point: &Point) -> Option<(&'a Point, Loading)> {
    let noted = store.memory.loading.clone().filter(|l| l.point == point.number || l.safety == Some(point.number))?;
    points.iter().find(|p| p.number == noted.point).map(|first| (first, noted))
}

/// With `resume` it finishes what was cut off: that point, and the copy of the database from before it. With `again` too, somebody else may
/// have finished it already, so that point is gone back to anew.
fn go_back_to(panel: &Panel, store: &mut Store, ui: &mut Ui, which: Option<&str>, resume: Option<(Point, Option<Point>)>, again: bool, options: &Options) -> Done {
    let number = which.and_then(|w| w.parse::<u32>().ok());
    let id = which.filter(|_| number.is_none());
    if id.is_some_and(|id| !package::valid_id(id)) {
        return Err("That is not an extension name. See blx history.".into());
    }
    let resuming = resume.is_some() && !again;
    let (resumed, safety) = resume.unzip();
    let mut safety: Option<Point> = safety.flatten().filter(|_| !again);
    if again {
        ui.step(Dot::Care, "Cut off", "this was begun before and may be settled since, so what is there now is kept first");
    }
    let points = store.points();
    let found = || points.iter().rev()
        .filter(|p| p.open() || (p.result == "failed" && options.with_database && p.database) || (p.result == "kept" && number.is_some()))
        .find(|p| number.is_none_or(|n| p.number == n) && id.is_none_or(|id| p.changes.iter().any(|c| c.id == id)))
        .cloned();
    let mut point = resumed.or_else(found)
        .ok_or_else(|| which.map_or("There is nothing to undo.".to_string(), |w| format!("There is nothing to undo for {w}. See blx history.")))?;
    // A copy to keep can be used again and again.
    let kept = point.result == "kept";
    if point.command == RESTORE {
        return Err(format!("That one is brought back with: blx backup restore {}", store.place(&point, "backup.tar.gz").display()));
    }
    if kept && only_database(&point) && !options.with_database {
        return Err(format!("Point {} holds only the database. To go back to it, add --with-database.", point.number));
    }
    let owner_closed = closed_by_owner(panel, store);
    if options.with_database && !point.database {
        return Err("That change did not touch the database, so there is no copy to go back to. Leave out --with-database.".into());
    }
    if options.with_database && point.changes.len() > 1 && id.is_some() && !resuming {
        return Err("The database can only go back for the whole update. Use blx undo --with-database.".into());
    }
    if resuming {
        let first = store.memory.loading.as_ref().map_or(point.number, |l| l.point);
        ui.step(Dot::Care, "Cut off", &if first == point.number {
            format!("going back to point {first} did not come to its end, so it starts again from the copy")
        } else {
            format!("going back to point {first} did not come to its end. The panel becomes what it was before that, from point {}", point.number)
        });
        if options.dry_run {
            ui.line("Would load that copy again and finish. Nothing was changed.");
            return Ok(json!({"changed": []}));
        }
    }
    if options.with_database && !options.dry_run {
        store.get_database(&point)?;
        panel.takes_database()?;
    }
    let seen = if resuming { Err(String::new()) } else { look_at(panel, ui) };
    let begun = seen.is_err();
    let look = match seen {
        Ok(look) => look,
        // Half a database, for example after the power went while one was put back. With the whole one the panel answers again.
        Err(why) if options.with_database && !options.dry_run => {
            if !resuming {
                ui.step(Dot::Bad, "Panel", &why);
            }
            agree_to_database(ui, &point, options)?;
            if !resuming {
                let mut copy = store.begin("before going back with the database")?;
                if let Err(why) = save_database(panel, store, &mut copy) {
                    if again {
                        return Err(format!("The database as it is now cannot be copied, and it may be whole. {} Nothing was changed.", store.failed(&mut copy, why)));
                    }
                    ui.step(Dot::Care, "Safety", &format!("the database as it is now cannot be copied. {}", store.failed(&mut copy, why)));
                } else {
                    store.keep(&mut copy)?;
                    ui.step(Dot::Good, "Safety", &format!("the database as it is now is kept in point {}", copy.number));
                }
            }
            // What was cut off keeps its note, with both ways, until one of them came to its end.
            let first = begun_with(store, &points, &point).filter(|_| resuming || again);
            let (first, noted) = first.unwrap_or_else(|| (&point, Loading { point: point.number, was: point.result.clone(), ..Loading::default() }));
            match store.loading(panel, first, noted) {
                Err(why) if resuming => {
                    ui.step(Dot::Care, "Note", &why.replace("Nothing was changed. ", "It goes on all the same. "));
                    store.save_memory()?;
                }
                noted => noted?,
            }
            load_database(panel, store, &point, safety.as_ref())?;
            look_at(panel, ui)?
        }
        Err(why) => return Err(why),
    };
    let chosen: Vec<Change> = point.changes.iter().rev().filter(|c| id.is_none_or(|id| c.id == id)).cloned().collect();
    ui.step(Dot::Good, "Restore", &format!("point {} found, from {}", point.number, when(point.time)));
    let cut_off = !again && store.cut_off().is_some_and(|p| p.number == point.number);
    if cut_off && !resuming {
        ui.step(Dot::Care, "Cut off", "that command never came to its end, so everything it had begun goes back");
    }
    // Undoing an older change must not throw away a newer one without saying so. What is back already is fine: this may be the second try.
    for change in &chosen {
        let now = look.state.extensions.get(&change.id).map(|e| e.manifest.version.clone());
        let back = now == change.before.as_ref().map(|b| b.version.clone()) || (look.state.invalid.contains_key(&change.id) && change.before.as_ref().is_some_and(|b| b.raw));
        if !(cut_off || resuming || kept && only_database(&point) || back || point.result == "failed" || now == change.after) {
            return Err(format!("{} was changed since then, so this would undo more than you see. See blx history.", change.id));
        }
    }
    // What the change brought in goes out again, and with it whatever people did with it since.
    let taken: Vec<&Change> = chosen.iter().filter(|_| !resuming).filter(|c| match &c.before {
        None => look.state.extensions.contains_key(&c.id) || look.state.invalid.contains_key(&c.id),
        Some(before) => before.raw && look.state.extensions.contains_key(&c.id),
    }).collect();
    let mut words: Vec<String> = chosen.iter().map(|c| match &c.before {
        Some(b) if b.raw => format!("put back what lay there as {} before", c.id),
        None => format!("remove {} with its settings", c.id),
        Some(b) => format!("{} back to {}, {}", c.id, b.version, if b.enabled { "on" } else { "off" }),
    }).collect();
    if let Some(theme) = &point.theme {
        words.push(format!("theme back to {theme}"));
    }
    if options.dry_run {
        ui.line(&format!("Would {}. Nothing was changed.", words.join("; ")));
        return Ok(json!({"changed": []}));
    }
    if !taken.is_empty() {
        ui.line("");
        // Counting asks the panel once for each. For a whole set that takes minutes, and nobody reads forty lines.
        let set = taken.len() > 3;
        if set {
            let names: Vec<&str> = taken.iter().rev().map(|c| c.id.as_str()).collect();
            ui.line(&ui.bold(&format!("{} go, with their settings, uploaded files and everything they wrote into the database since {}:", count(taken.len(), "extension"), when(point.time))));
            ui.line(&names.join(", "));
        }
        for change in taken.iter().filter(|_| !set) {
            let settings = match panel.rows(&change.id) {
                Ok(rows) => count(Rows::read(&rows).settings.len(), "setting"),
                // The panel's own tables can be what is broken, and the whole database that comes back is the cure.
                Err(_) if options.with_database => "its settings, which cannot be counted now".into(),
                Err(why) => return Err(why),
            };
            ui.line(&ui.bold(&format!("{} goes, with everything since {}: {settings}, {} and what it wrote into the database.", change.id, when(point.time), count(panel.uploads(&change.id), "uploaded file"))));
        }
        ui.line("blx keeps a copy first, and names the command that brings it back.");
        if !options.yes && !begun && !ui.ask("Take it out?") {
            return Err("Nothing was changed. To agree without a question, add --yes.".into());
        }
    }
    if options.with_database && !begun {
        agree_to_database(ui, &point, options)?;
    }
    if !resuming && (options.with_database || !taken.is_empty()) {
        let mut copy = store.begin(&if taken.is_empty() { "before going back with the database".to_string() } else { format!("before undoing {}", point.command) })?;
        // With the database also what stays installed: whoever goes to this copy instead needs the files that belong to it.
        let gone = |c: &Change| taken.iter().any(|t| t.id == c.id);
        let mut saved = chosen.iter().filter(|c| options.with_database || gone(c)).try_for_each(|c| {
            let after = c.before.as_ref().map(|b| b.version.clone()).filter(|_| !gone(c));
            remember(panel, store, &mut copy, &look.state, &c.id, after, true)
        });
        if let (Err(why), true) = (&saved, options.with_database) {
            // The panel's own tables can be what is broken, and the whole database that comes back is the cure.
            ui.step(Dot::Care, "Safety", &format!("{why} The database as it is now is kept all the same"));
            saved = Ok(());
        }
        let saved = saved.and_then(|()| save_database(panel, store, &mut copy));
        saved.map_err(|why| format!("{} Nothing was changed.", store.failed(&mut copy, why)))?;
        copy.theme = Some(look.state.theme.clone()).filter(|t| taken.iter().any(|c| c.id == *t));
        store.keep(&mut copy)?;
        ui.step(Dot::Good, "Safety", &format!("{} is kept in point {}", if taken.is_empty() { "the database as it is now" } else { "everything as it is now" }, copy.number));
        safety = Some(copy);
    }
    // Noted before the first change. If this is cut off, every command knows it and names the way.
    if options.with_database && !begun && (again || store.memory.loading.is_none()) {
        let first = begun_with(store, &points, &point).filter(|_| again);
        let (first, noted) = first.unwrap_or_else(|| (&point, Loading { point: point.number, safety: safety.as_ref().map(|s| s.number), was: point.result.clone(), poor: false }));
        store.loading(panel, first, noted)?;
    }
    if !kept {
        // If this is cut off too, the same command again finishes it.
        point.result = "unfinished".into();
        store.write_point(&point)?;
    }
    if let Err(why) = files_back(panel, store, &point, &chosen) {
        if !options.with_database {
            return Err(why);
        }
        // The panel's own tables may be what is broken. With them back it can work on its extensions again.
        load_database(panel, store, &point, safety.as_ref())?;
        files_back(panel, store, &point, &chosen)?;
    }
    for change in &chosen {
        forget(store, change);
    }
    // Only the change that touched the theme also decides about it.
    let theme = point.theme.clone().unwrap_or_else(|| look.state.theme.clone());
    settle_theme(panel, &theme).map_err(|why| format!("The theme {theme} could not be put back: {why}"))?;
    ui.step(Dot::Good, "Files", "put back");
    if chosen.iter().any(|c| c.after.is_none() && c.before.as_ref().is_some_and(|b| !b.raw)) && !options.with_database {
        ui.step(Dot::Care, "Settings", "start fresh, the panel deleted them with the extension");
    }
    if options.with_database {
        load_database(panel, store, &point, safety.as_ref())?;
        ui.step(Dot::Good, "Database", "put back");
        // Settings only hold the names of uploaded files, so the files belong to the database.
        for id in uploads_back(panel, store, &point, &chosen)? {
            ui.step(Dot::Good, "Uploads", &format!("files in the settings of {id} put back"));
        }
    }
    let (_, worse) = look.compare(panel, ui, &chosen.iter().map(|c| c.id.as_str()).collect::<Vec<_>>())?;
    if !kept {
        point.changes.retain(|c| !chosen.iter().any(|x| x.id == c.id));
        point.theme = None;
        point.result = "done".into();
        if point.changes.is_empty() {
            point.changes = chosen.iter().rev().cloned().collect();
            point.result = "undone".into();
        }
        store.write_point(&point)?;
    }
    if kept {
        store.as_before()?;
    }
    store.whole(panel)?;
    store.tidy();
    if let Some(why) = worse {
        ui.step(Dot::Bad, "Panel", &why);
        return Err("It was put back, but the panel has a problem. Run blx doctor.".into());
    }
    ui.step(Dot::Good, "Panel", if owner_closed { "closed for visitors, as you left it" } else { "running" });
    ui.line(&ui.bold(&if kept { format!("Back to point {}.", point.number) } else { format!("Back to before: {}.", point.command) }));
    let mut told = json!({"undone": chosen.iter().map(|c| c.id.clone()).collect::<Vec<_>>(), "database": options.with_database});
    if let Some(copy) = safety.filter(|s| !only_database(s)) {
        let way = format!("blx undo {}", copy.number);
        ui.line(&format!("  {} {}", ui.soft("Bring it back with"), ui.cmd(&way)));
        ui.line(&format!("  {} {}", ui.soft("Also its settings and data, but then the whole database goes back:"), ui.cmd(&format!("{way} --with-database"))));
        told["kept"] = json!({"point": copy.number, "bring_back": format!("{way} --with-database")});
    }
    Ok(told)
}

/// Goes back over everything that was cut off, the newest first. Each one is an ordinary way back.
pub fn undo_cut_off(panel: &Panel, store: &mut Store, ui: &mut Ui, options: &Options) -> Done {
    // A database that was being loaded has a way of its own, and that comes first.
    if let Some(half) = store.half() {
        return Err(half.words());
    }
    let points = store.points();
    let mut back = Vec::new();
    let mut stopped = store.stopped_for_certain();
    if stopped.is_empty() {
        ui.line("Nothing was cut off.");
    }
    while let Some(point) = stopped.pop() {
        // Something newer stands on part of it. Which of the two counts is for the owner to say.
        if let Some(newer) = points.iter().find(|p| p.number > point.number && p.result == "done" && p.changes.iter().any(|c| point.changes.iter().any(|d| d.id == c.id))) {
            ui.step(Dot::Care, "Left", &format!("point {}, because point {} changed the same extension later. To go back all the same: blx undo {}", point.number, newer.number, point.number));
            continue;
        }
        undo(panel, store, ui, Some(&point.number.to_string()), options).map_err(|why| if back.is_empty() { why } else { format!("{why} {} before it went well.", count(back.len(), "way back")) })?;
        back.push(point.number);
    }
    Ok(json!({"undone": back}))
}

pub fn history(panel: &Panel, store: &Store, ui: &Ui) -> Done {
    let mut points = store.points();
    // The newest one may simply not be done yet.
    if let (Some(last), true) = (points.last_mut().filter(|p| p.result == "unfinished"), store.cut_off_now(panel).1) {
        last.result = "running now".into();
    }
    for p in points.iter_mut().filter(|p| p.result == "unfinished" && !p.open() && store.memory.loading.as_ref().is_none_or(|l| l.point != p.number)) {
        p.result = "stopped before it changed anything".into();
    }
    if points.is_empty() {
        ui.line("Nothing has been changed with blx yet.");
    }
    for p in points.iter().rev() {
        let dot = match p.result.as_str() {
            "done" => Dot::Good,
            "failed" => Dot::Bad,
            "unfinished" | "running now" => Dot::Care,
            _ => Dot::Off,
        };
        let database = if p.database { ", database copy kept" } else { "" };
        ui.line(&format!("{} {:>3}  {}  {}  {}", ui.dot(&dot), p.number, ui.soft(&when(p.time)), ui.bold(&p.command), ui.soft(&format!("{}{database}", p.result))));
    }
    Ok(json!({"points": points}))
}

pub fn doctor(panel: &Panel, store: &Store, ui: &mut Ui, options: &Options) -> Done {
    let mut fixes: Vec<(String, String)> = Vec::new();
    mention_unreadable(store, ui);
    if store.unreadable.is_some() {
        fixes.push(("Start new notes, the old file is kept.".into(), "blx doctor --fix --new-notes".into()));
    }
    if let Some(half) = store.half().filter(|_| !panel.busy()) {
        // Whatever else could be seen now says nothing, and no other advice may stand beside this.
        ui.step(Dot::Bad, "Database", &half.words());
        if panel.closed() {
            ui.step(Dot::Care, "Panel", "in maintenance mode: visitors see an error page until then");
        } else if !half.gone {
            ui.step(Dot::Bad, "Panel", "open for visitors all the same, as after a new container. Close it until then: php artisan down");
        }
        ui.line("");
        // Whoever settles it opens the panel again. One that blx closed and that is still closed was probably not settled by anybody.
        let waits = half.gone && store.memory.closed && panel.closed();
        let first = if waits { half.way() } else { half.first() };
        let label = if waits { "The panel is still closed by blx, so probably nobody settled it" } else if half.gone { "If the panel is whole" } else { "Finish it" };
        ui.line(&format!("{label}: {}", ui.cmd(&first)));
        return Ok(json!({"healthy": false, "fixes": [{"reason": "The database may be only half there. Nothing else goes on before that is settled.", "command": first}]}));
    }
    let look = look_at(panel, ui)?;
    // Asked only now: to ask takes the lock for a moment, and a command that starts together with this one would be turned away.
    let (cut_off, busy) = store.cut_off_now(panel);
    if busy {
        ui.step(Dot::Care, "Running", "another blx command is changing this panel right now, so what follows can be half way");
    }
    let down = look.state.crashed || matches!(look.web, Web::Broken(_));
    let mut guess = None;
    if look.state.closed && !look.state.crashed {
        let (who, why) = if store.memory.closed { (". blx closed it and could not open it again", "Open it again.") } else { ("", "Open it again, if nobody is working on it.") };
        ui.step(Dot::Bad, "Panel", &format!("{}, in maintenance mode: visitors see an error page{who}", look.state.version));
        fixes.push((why.into(), "blx doctor --fix".into()));
    } else if down {
        let why = if let Web::Broken(why) = &look.web { why.clone() } else if panel.falls().is_some() { "its container stops as soon as it starts".into() } else { "its own commands stop early".into() };
        ui.step(Dot::Bad, "Panel", &format!("{}, down: {why}", look.state.version));
        let last = store.points().iter().rev().find(|p| p.open()).and_then(|p| p.changes.last().map(|c| c.id.clone()));
        guess = last.filter(|id| look.state.extensions.get(id).is_some_and(|e| e.enabled));
        fixes.push(("Bloxent can find the extension that causes it.".into(), "blx doctor --find".into()));
        fixes.push(("Turning every extension off brings the panel back if one of them is the cause.".into(), "blx off --all".into()));
    } else if let Some(name) = panel.falls() {
        ui.step(Dot::Bad, "Panel", &format!("{}, down: its container stops as soon as it starts, and no extension is why", look.state.version));
        fixes.push(("The container says itself what stops it.".into(), format!("docker logs --tail 40 {name}")));
    } else if let Web::Unknown(why) = &look.web {
        ui.step(Dot::Care, "Panel", &format!("{}, but {why}; add --url with its address", look.state.version));
    } else {
        ui.step(Dot::Good, "Panel", &format!("{}, healthy", look.state.version));
    }
    // Also when the panel is down: then this names who stops it.
    let mut fit = needs::Answer::default();
    match needs::ask(panel, store, &look.state, down, ui) {
        Ok(answer) => fit = answer,
        Err(why) => ui.step(Dot::Care, "Fits", &format!("whether the extensions fit this panel could not be checked: {why}")),
    }
    let unfit = needs::tell(&fit, &look.state, down, ui, &mut fixes);
    // Only a guess, so not beside one that is known not to fit.
    if let Some(id) = guess.filter(|_| unfit.as_array().is_none_or(Vec::is_empty)) {
        fixes.insert(0, (format!("The last change was {id}, so it is the first to try."), format!("blx off {id}")));
    }
    let known = |mut all: Value| {
        for (key, value) in [("unfit", unfit.clone()), ("panel", json!(look.state.version)), ("php", json!(fit.php))] {
            all[key] = value;
        }
        for fix in all["fixes"].as_array_mut().into_iter().flatten() {
            if unfit.as_array().into_iter().flatten().any(|one| fix["command"] == format!("blx update {}", one["id"].as_str().unwrap_or_default())) {
                fix["unfit"] = json!(true);
            }
        }
        all
    };
    if untried(&look.state.version) {
        ui.step(Dot::Care, "Version", &format!("this blx was tried with panel {TRIED}; a newer blx may know {} better: blx self-update", look.state.version));
    }
    if let Some(point) = &cut_off {
        ui.step(Dot::Bad, "Cut off", &format!("{}, from {}, never came to its end{}", point.command, when(point.time), point.stopped_at()));
        fixes.push((BEFORE.into(), "blx undo".into()));
    }
    let broken: Vec<_> = look.state.extensions.iter().filter(|(_, e)| e.enabled && !e.error.is_empty()).collect();
    for (id, _) in look.state.extensions.iter().filter(|(_, e)| e.unread) {
        ui.step(Dot::Care, "Extensions", &format!("{id}: the panel runs it, but blx cannot read its extension.json. on, off and remove work"));
    }
    if broken.is_empty() && look.state.invalid.is_empty() {
        ui.step(Dot::Good, "Extensions", &format!("{} on, no errors", look.state.extensions.values().filter(|e| e.enabled).count()));
    }
    let skipped = if broken.is_empty() { BTreeSet::new() } else { skipped(panel, &look.state) };
    let faults = if skipped.is_empty() { BTreeMap::new() } else { panel.faults() };
    for (id, e) in broken {
        if !skipped.contains(id) {
            ui.step(Dot::Care, "Extensions", &format!("{id} runs, but something in it failed once: {}. The panel keeps that note until you switch it off and on: blx off {id}, then blx on {id}", e.error.trim_end_matches('.')));
            continue;
        }
        ui.step(Dot::Bad, "Extensions", &format!("{id}: {}{}", faults.get(id).map_or(String::new(), |(file, line)| format!("{file}, line {line}: ")), e.error));
        fixes.push((format!("{id} does not start. The panel skips it."), format!("blx off {id}")));
    }
    for (id, why) in &look.state.invalid {
        ui.step(Dot::Bad, "Extensions", &format!("{id}: {why}"));
        fixes.push((format!("The panel cannot read {id}, so it does not run. Install it again from its file; its settings stay. What lies there now is kept."), "blx install <file>".into()));
        fixes.push((format!("Or take {id} out, with a copy."), format!("blx remove {id}")));
    }
    if let Some(why) = &look.state.theme_problem {
        ui.step(Dot::Bad, "Theme", &format!("{} cannot be shown, so people see the panel's own look: {why}", look.state.theme));
        fixes.push(("Update that theme, or go back to the panel's own look.".into(), "blx theme classic".into()));
    } else if look.state.theme != "classic" {
        ui.step(Dot::Good, "Theme", &look.state.theme);
    }
    if options.directory.is_some() {
        ui.busy("Reading the extension list");
        match Directory::load(options.directory.as_deref()) {
            Ok(list) => for w in withdrawn(&list, &look.state) {
                ui.step(Dot::Bad, "Withdrawn", &format!("{} {}: {}", w.id, w.version, w.reason));
                fixes.push((format!("{} {} was withdrawn from the extension list: {}.", w.id, w.version, w.reason), w.command));
            },
            // The panel itself is fine without it.
            Err(why) => ui.step(Dot::Care, "List", &why),
        }
    }
    let foreign = panel.foreign_files();
    if foreign > 0 {
        ui.step(Dot::Bad, "Access", &format!("{} the panel may not write, so installing can fail", count(foreign, "file")));
        fixes.push(("Give the panel its own files back.".into(), "blx doctor --fix".into()));
    } else {
        ui.step(Dot::Good, "Access", "the panel can write its files");
    }
    for left in panel.leftovers(false).unwrap_or_default() {
        match &left.only {
            None => {
                ui.step(Dot::Care, "Leftover", &format!("{}, which the panel could not delete after a change. Nothing uses it", left.place));
                if !fixes.iter().any(|(why, _)| why.starts_with("Delete what")) {
                    fixes.push(("Delete what is left over. It asks first.".into(), "blx doctor --fix".into()));
                }
            }
            Some(id) => {
                let name = if id.is_empty() { "an extension" } else { id };
                ui.step(Dot::Bad, "Leftover", &format!("{} may be the only copy of {name}, which is missing. Do not delete it", left.place));
                if cut_off.is_none() && !busy {
                    fixes.push((format!("Install {name} again. Its data is still in the database."), format!("blx install {}", if id.is_empty() { "<file>" } else { id })));
                }
            }
        }
    }
    if panel.worker_gave_up() {
        ui.step(Dot::Bad, "Queue", "the worker has stopped, so mail and tasks are waiting");
        fixes.push(("Start the worker again.".into(), "blx doctor --fix".into()));
    }
    // Both are advice, and the panel works without it. Whoever watches "healthy" gets no alarm.
    let mut hint = Vec::new();
    storage(panel, ui, &mut hint);
    hint.extend(packed(panel, ui));
    let hints: Vec<Value> = hint.iter().map(|(why, fix)| json!({"reason": why, "command": fix})).collect();
    if !look.state.crashed {
        let ids = with_pages(&look.state);
        let gone = panel.unpublished(&ids)?;
        if gone.is_empty() {
            ui.step(Dot::Good, "Page files", "where the browser looks for them");
        } else {
            ui.step(Dot::Bad, "Page files", &format!("missing in public/assets/extensions: {}. Their pages stay empty", gone.join(", ")));
            fixes.push(("Publish them again from the extension folders.".into(), "blx doctor --fix".into()));
        }
    }
    let files = match panel.files() {
        Ok(files) => files,
        // Named above already; the rest can only be checked once the files can be read.
        Err(_) if foreign > 0 => {
            for (what, how) in &fixes {
                ui.line("");
                ui.line(&format!("{what} {}", ui.cmd(how)));
            }
            let data: Vec<Value> = fixes.iter().map(|(why, fix)| json!({"reason": why, "command": fix})).collect();
            return Ok(known(json!({"healthy": false, "fixes": data, "hints": hints})));
        }
        Err(why) => return Err(why),
    };
    // What the page Bloxent installed is no change by hand either.
    let by_page = panel.page_prints();
    let changed: Vec<&String> = store.memory.prints.iter().filter(|(id, print)| files.get(*id).map(content_hash).is_some_and(|now| now != **print && by_page.get(*id) != Some(&now))).map(|(id, _)| id).collect();
    if changed.is_empty() {
        ui.step(Dot::Good, "Files", "nothing changed");
    } else {
        for id in changed {
            ui.step(Dot::Care, "Files", &format!("{id} was changed by hand after installing"));
            fixes.push((format!("If you did not change {id} yourself, install it again."), "blx install <file>".into()));
        }
    }
    let mut painted = false;
    for (id, e) in look.state.extensions.iter().filter(|(_, e)| e.enabled) {
        let found = files.get(id).map(|f| design(&e.manifest, f)).unwrap_or_default();
        if !found.repaints.is_empty() {
            painted = true;
            ui.step(Dot::Care, "Design", &format!("{id} repaints the whole panel: {}", found.repaints.iter().take(3).map(|s| package::plain(s)).collect::<Vec<_>>().join(", ")));
            fixes.push((format!("If the panel looks wrong, turn {id} off."), format!("blx off {id}")));
        }
    }
    if !painted {
        ui.step(Dot::Good, "Design", "keeps your theme");
    }
    ui.line("");
    if fixes.is_empty() {
        ui.line(&ui.bold("Nothing to fix."));
    }
    for (why, fix) in &fixes {
        ui.line(&format!("{why} {}", ui.cmd(fix)));
    }
    if !hint.is_empty() {
        ui.line("");
        ui.line(&ui.bold("Not a fault, but better:"));
    }
    for (why, fix) in &hint {
        ui.line(&format!("{why} {}", ui.cmd(fix)));
    }
    let data: Vec<Value> = fixes.iter().map(|(why, fix)| json!({"reason": why, "command": fix})).collect();
    if down && !fixes.is_empty() { Err("The panel is down.".into()) } else { Ok(known(json!({"healthy": fixes.is_empty(), "fixes": data, "hints": hints}))) }
}

const BEFORE: &str = "Put everything back to before it.";

/// For a command that only looks: says that what it sees may be half a database.
pub fn mention_half(panel: &Panel, store: &Store, ui: &mut Ui) {
    mention_unreadable(store, ui);
    if let Some(half) = store.half().filter(|_| !panel.busy()) {
        ui.step(Dot::Bad, "Database", &half.words());
    }
}

/// Before a new change: says that the last one was cut off, and how to clear that up.
pub fn mention_cut_off(store: &Store, ui: &mut Ui) {
    if let Some(point) = store.cut_off() {
        ui.step(Dot::Care, "Cut off", &format!("{}, from {}, never came to its end{}. {BEFORE} blx undo", point.command, when(point.time), point.stopped_at()));
    }
}

/// Extensions that are on and bring files for the browser.
fn with_pages(state: &State) -> Vec<&str> {
    state.extensions.iter().filter(|(_, e)| e.enabled && e.error.is_empty() && e.manifest.has_pages()).map(|(id, _)| id.as_str()).collect()
}

/// A panel that came from 1.x in Docker keeps settings of nginx without it. blx only says how: those files belong to the owner.
fn packed(panel: &Panel, ui: &mut Ui) -> Option<(String, String)> {
    let server = panel.uncompressed()?;
    ui.step(Dot::Care, "Speed", "the web server sends the panel's files uncompressed, about three times as much on a first visit");
    let has = |file: &str| panel.sh("exec grep -qF 'location ^~ /assets/ {' \"$1\"", &[file], &[], true).is_ok_and(|o| o.ok);
    Some(match (&panel.place, server.as_str()) {
        (Place::Docker(name), "nginx") if has(CONF) => ("Compress them. This tries the new settings first, and puts the old ones back if nginx does not take them.".into(), compress(name)),
        (_, "apache") => ("Compress them.".into(), "a2enmod deflate && systemctl reload apache2".into()),
        (_, "caddy") => ("Compress them: put this line into the block of the panel in the Caddyfile, then reload Caddy.".into(), "encode gzip".into()),
        (_, "nginx") => ("Compress them: put this line into the part for /assets/ in the settings of nginx, then nginx -t && nginx -s reload.".into(), crate::site::GZIP.into()),
        _ => ("Compress them: turn on gzip for css and js in your web server. For nginx it is this line, in the part for /assets/.".into(), crate::site::GZIP.into()),
    })
}

const CONF: &str = "/etc/nginx/http.d/panel.conf";

/// One line into both parts, tried before nginx reads it. The file as it was stays beside it, where nginx does not look.
fn compress(name: &str) -> String {
    format!("docker exec {name} sh -c 'cp -p {CONF} {CONF}.was && {{ sed -i \"s#location ^~ /assets/\\(extensions/\\)\\{{0,1\\}} {{#& {}#\" {CONF} && nginx -t && nginx -s reload || cp {CONF}.was {CONF}; }}'", crate::site::GZIP)
}

/// In Docker, everything that is not on a mount is gone when the container is made anew.
fn storage(panel: &Panel, ui: &mut Ui, fixes: &mut Vec<(String, String)>) {
    let Some((mounts, service)) = panel.mounts() else { return };
    let loose = unmounted(&mounts);
    let Place::Docker(name) = &panel.place else { return };
    if loose.is_empty() {
        return ui.step(Dot::Good, "Storage", "outside the container, so an upgrade keeps it");
    }
    let list = loose.iter().map(|(target, _)| *target).collect::<Vec<_>>().join(", ");
    ui.step(Dot::Care, "Storage", &format!("only inside the container, gone when it is made anew: {list}"));
    for (target, folder) in &loose {
        fixes.push((format!("Copy {target} out of the container first."), format!("mkdir -p {folder} && docker cp -a {name}:{target}/. {folder}")));
        fixes.push(match service {
            Some(_) => ("Then add this line in your compose file, under volumes of the panel.".into(), format!("- \"{folder}:{target}\"")),
            None => ("Then add this to the docker run line of the panel.".into(), format!("-v {folder}:{target}")),
        });
    }
    fixes.push(match service {
        Some(service) => ("At the end, in the folder of the compose file.".into(), format!("docker compose up -d {service}")),
        None => ("At the end, make the container anew with that line.".into(), format!("docker stop {name}")),
    });
}

/// Finds the one extension that causes a problem by switching halves on and off.
pub fn find(panel: &Panel, store: &mut Store, ui: &mut Ui) -> Done {
    let look = look_at(panel, ui)?;
    let down = |look: &Look| look.state.crashed || matches!(look.web, Web::Broken(_));
    let automatic = down(&look);
    if let Some(name) = panel.falls().filter(|_| !automatic) {
        return Err(format!("The panel's container stops as soon as it starts, but no extension is why. It says itself what stops it: docker logs --tail 40 {name}"));
    }
    if !automatic && !menu::possible() {
        return Err("The panel answers, so somebody has to say whether the problem is there. Run this in a terminal.".into());
    }
    let ids: BTreeSet<String> = look.state.extensions.iter().filter(|(_, e)| e.enabled && !e.manifest.is_theme()).map(|(id, _)| id.clone()).collect();
    let order = in_order(&look.state, &ids);
    if order.is_empty() {
        return Err("No extension is on, so the problem comes from somewhere else.".into());
    }
    let rounds = usize::BITS - order.len().leading_zeros() + 1;
    ui.line(&format!("Bloxent turns extensions off and on, about {rounds} times, and puts everything back at the end."));
    if !automatic && !ui.ask("Start?") {
        return Err("Nothing was changed.".into());
    }
    let mut point = store.begin("doctor --find")?;
    for id in &order {
        remember(panel, store, &mut point, &look.state, id, Some(look.state.extensions[id].manifest.version.clone()), false)?;
    }
    // Leaves only the first `keep` on. They never need a later one, so each step is allowed.
    let set = |keep: usize| -> Result<(), String> {
        let state = panel.state()?;
        let on = |id: &String| state.extensions.get(id).is_some_and(|e| e.enabled);
        for id in order[keep..].iter().rev().filter(|id| on(id)) {
            panel.expect(&["p:extension:disable", id], true)?;
        }
        for id in order[..keep].iter().filter(|id| !on(id)) {
            panel.expect(&["p:extension:enable", id], true)?;
        }
        Ok(())
    };
    let mut search = || -> Result<Option<String>, String> {
        let mut bad = |keep: usize| -> Result<bool, String> {
            ui.busy(&format!("Trying with {} of {} on", keep, order.len()));
            set(keep)?;
            let now = Look::new(panel)?;
            ui.quiet();
            let there = if automatic { down(&now) } else { ui.ask(&format!("{keep} of {} are on. Reload the panel: is the problem still there?", order.len())) };
            ui.step(if there { Dot::Bad } else { Dot::Good }, "Tried", &format!("{keep} of {} on: {}", order.len(), if there { "problem" } else { "fine" }));
            Ok(there)
        };
        if bad(0)? {
            return Ok(None);
        }
        let (mut fine, mut broken) = (0, order.len());
        while broken - fine > 1 {
            let middle = usize::midpoint(fine, broken);
            if bad(middle)? { broken = middle } else { fine = middle }
        }
        Ok(Some(order[broken - 1].clone()))
    };
    let found = search();
    // Everything goes back, except an extension that takes the whole panel down.
    ui.busy("Putting everything back");
    let back = set(order.len());
    let guilty = found.as_ref().ok().cloned().flatten();
    if let (true, Some(id)) = (automatic, &guilty) {
        let state = panel.state()?;
        let mut off = dependents(&state, id);
        off.push(id.clone());
        for id in off {
            panel.expect(&["p:extension:disable", &id], true)?;
        }
    }
    point.result = "undone".into();
    store.write_point(&point)?;
    back?;
    let Some(id) = found? else {
        return Err("The problem is there with every extension off, so none of them causes it. Everything is as it was.".into());
    };
    ui.line("");
    ui.line(&ui.bold(&format!("It is {id}.")));
    if automatic {
        ui.line("It is off now, and the panel works again. The others are as they were.");
    } else {
        ui.line(&format!("Everything is as it was. To turn it off: {}", ui.cmd(&format!("blx off {id}"))));
    }
    Ok(json!({"cause": id}))
}

pub fn fix(panel: &Panel, store: &mut Store, ui: &mut Ui, options: &Options) -> Done {
    let foreign = panel.foreign_files();
    let shut = panel.closed();
    // One that blx closed and could not open again needs no question.
    let closed = shut && (options.yes || !closed_by_owner(panel, store) || ui.ask("Visitors see the maintenance page. Open the panel for them?"));
    if closed {
        panel.expect(&["up"], true).map_err(|why| format!("The panel cannot be opened yet: {} If its database does not answer, start that first. Then: blx doctor --fix", ended(&why)))?;
        store.memory.closed = false;
        store.save_memory()?;
        ui.step(Dot::Good, "Panel", "open again, no longer in maintenance mode");
    } else if shut {
        ui.step(Dot::Care, "Panel", "still in maintenance mode, as somebody left it. To open it without a question, add --yes");
    }
    let mut worker = false;
    if panel.worker_gave_up() {
        if !panel.wake_worker() {
            return Err("The queue worker does not start. Run blx with sudo, or look at blx debug.".into());
        }
        ui.step(Dot::Good, "Queue", "the worker runs again");
        worker = true;
    }
    if foreign > 0 {
        ui.busy("Giving the files back");
        panel.fix_files()?;
        ui.step(Dot::Good, "Access", &format!("{} given back to the panel", count(foreign, "file")));
    }
    let (mut deleted, mut kept) = (Vec::new(), 0);
    let left: Vec<String> = panel.leftovers(false).unwrap_or_default().into_iter().filter(|l| l.only.is_none()).map(|l| l.place).collect();
    if !left.is_empty() {
        left.iter().for_each(|place| ui.line(&format!("Left over from a change, used by nothing: {place}")));
        if options.yes || ui.ask("Delete it?") {
            deleted = panel.leftovers(true)?.into_iter().filter(|l| l.gone).map(|l| l.place).collect();
            deleted.iter().for_each(|place| ui.step(Dot::Good, "Leftover", &format!("{place} is deleted")));
        } else {
            ui.step(Dot::Off, "Leftover", "not deleted. To agree without a question, add --yes");
        }
        kept = left.len().saturating_sub(deleted.len());
    }
    // A panel that is down needs blx doctor --find first.
    let gone = match panel.state() {
        Ok(state) if !state.crashed => panel.unpublished(&with_pages(&state))?,
        _ => Vec::new(),
    };
    for id in &gone {
        ui.busy(&format!("Publishing {id}"));
        panel.publish(id, false).map_err(|why| format!("The page files of {id} could not be published: {why}"))?;
        ui.step(Dot::Good, "Page files", &format!("{id} published again"));
    }
    if !shut && !worker && foreign == 0 && gone.is_empty() && left.is_empty() {
        ui.line(&ui.bold("Nothing here that blx can fix by itself. See blx doctor."));
    }
    Ok(json!({"fixed": foreign, "worker": worker, "published": gone, "opened": closed, "deleted": deleted, "left": kept}))
}

pub fn themes(panel: &Panel, ui: &Ui, options: &Options) -> Done {
    ui.busy("Looking at your panel");
    let state = panel.state()?;
    let files = panel.files().unwrap_or_default();
    ui.quiet();
    let mut rows = vec![("classic".to_string(), "Classic".to_string(), color::palette(&color::Tokens::new()), true)];
    for (id, e) in state.extensions.iter().filter(|(_, e)| e.manifest.is_theme()) {
        let colours = files.get(id).and_then(|f| theme_colours(&e.manifest, f).into_iter().next()).map(|(_, t)| color::palette(&t)).unwrap_or_default();
        rows.push((id.clone(), e.manifest.name.clone(), colours, true));
    }
    for entry in Directory::load(options.directory.as_deref()).map(|l| l.themes().into_iter().cloned().collect::<Vec<_>>()).unwrap_or_default() {
        if !state.extensions.contains_key(&entry.id) {
            rows.push((entry.id.clone(), entry.name.clone().unwrap_or(entry.id), Vec::new(), false));
        }
    }
    let wide = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
    for (id, name, colours, here) in &rows {
        let on = *id == state.theme;
        let word = if on { "on" } else if *here { "ready" } else { "in the list" };
        ui.line(&format!("{} {}  {}  {}", ui.dot(if on { &Dot::Good } else { &Dot::Off }), ui.bold(&format!("{id:<wide$}")), if colours.is_empty() { ui.soft(name) } else { ui.swatch(colours) }, ui.soft(word)));
    }
    ui.line("");
    ui.line(&format!("Change it for everyone: {}", ui.cmd("blx theme <name>")));
    Ok(json!({"active": state.theme, "themes": rows.iter().map(|r| json!({"id": r.0, "name": r.1, "installed": r.3})).collect::<Vec<_>>()}))
}

/// Where a theme is set up: on a page of its own in the admin area, or where the panel shows the settings of every theme.
fn settings_of(about: &Value) -> Option<String> {
    let own = about["ui"]["screens"].as_array().into_iter().flatten().find(|s| s["area"] == "admin" && s["nav"]["label"].is_string());
    let some = about["theme"]["settings"].as_object().is_some_and(|s| !s.is_empty());
    own.map(|s| package::plain(s["nav"]["label"].as_str().unwrap_or_default())).or(some.then(|| "Themes, Settings".into()))
}

/// Installs a theme if needed and shows it to everyone, as one change.
pub fn theme(panel: &Panel, store: &mut Store, ui: &mut Ui, what: &str, options: &Options) -> Done {
    let look = look_at(panel, ui)?;
    look.healthy()?;
    let classic = matches!(what, "classic" | "reset" | "off");
    let known = look.state.extensions.get(what).map(|e| (e.manifest.is_theme(), e.enabled, e.manifest.version.clone()));
    let mut packages = Vec::new();
    let mut origin = None;
    let id = if classic {
        "classic".to_string()
    } else if let Some((is_theme, ..)) = known.as_ref() {
        if !is_theme {
            return Err(format!("{what} is an extension, not a theme. See blx theme."));
        }
        what.to_string()
    } else {
        let (package, project) = wanted(store, ui, what, "theme", options)?;
        origin = project;
        if !package.manifest.is_theme() {
            return Err(format!("{} is an extension, not a theme. Install it with blx install.", package.manifest.name));
        }
        card(ui, &package, &content_hash(&package.files));
        inspect(ui, &package, options.allow_design)?;
        let id = package.manifest.id.clone();
        agree_to_source(ui, store, &look.state, Some(&package.manifest), &id, origin.as_ref().map_or(Source::Plain, Source::GitHub), options)?;
        agree_to_older(ui, &look.state, &package.manifest, options)?;
        packages = complete(&look.state, list_for_warnings(ui, options).as_ref(), vec![package], options.own)?;
        id
    };
    if packages.is_empty() && look.state.theme == id {
        ui.line(&format!("{} {id} is already on.", ui.dot(&Dot::Good)));
        return Ok(json!({"theme": id, "changed": false}));
    }
    if options.dry_run {
        ui.line(&format!("Would change the theme from {} to {id}. Nothing was changed.", look.state.theme));
        return Ok(json!({"theme": id, "changed": false}));
    }
    let old = look.state.theme.clone();
    let from = origin.as_ref().map_or(Source::Plain, Source::GitHub).notes(&id);
    let command = format!("theme {id}");
    let before = Look { state: panel.state()?, web: panel.web() };
    let mut point = if packages.is_empty() {
        let mut point = store.begin(&command)?;
        if let Some((_, false, version)) = known.filter(|_| !classic) {
            remember(panel, store, &mut point, &before.state, &id, Some(version), false)?;
            panel.expect(&["p:extension:enable", &id], false).map_err(|why| store.failed(&mut point, format!("{id} was not turned on: {why}")))?;
        }
        point
    } else {
        let batch = install_all(panel, store, ui, look, &Task { command: &command, packages: &packages, from, whole: true, off: BTreeSet::new(), database: false })?;
        if !batch.failed.is_empty() {
            return Err("The theme was not installed. Your panel is as it was before.".into());
        }
        store.points().pop().ok_or("The restore point is gone.")?
    };
    point.theme = Some(old.clone());
    point.result = "done".into();
    store.write_point(&point)?;
    ui.busy("Changing the look");
    // An update can leave an installed theme off; it has to be on to be shown.
    let changed = (|| {
        if !classic && !panel.state()?.extensions.get(&id).is_some_and(|e| e.enabled) {
            panel.expect(&["p:extension:enable", &id], false)?;
        }
        panel.wear(&id, false)?;
        before.compare(panel, ui, &[&id])
    })();
    let why = match changed {
        Ok((state, None)) if state.theme_problem.is_none() => None,
        Ok((state, worse)) => worse.or(state.theme_problem),
        Err(why) => Some(why),
    };
    if let Some(why) = why {
        ui.busy("Going back");
        panel.wear("classic", true)?;
        for change in point.changes.iter().rev() {
            put_back(panel, store, &point, change, &panel.state()?)?;
            forget(store, change);
        }
        settle_theme(panel, &old)?;
        point.result = "failed".into();
        store.write_point(&point)?;
        store.save_memory()?;
        return Err(format!("{id} cannot be shown: {why}. Your panel looks as it did before."));
    }
    store.tidy();
    ui.step(Dot::Good, "Theme", &format!("{old} to {id}"));
    ui.line("");
    ui.line(&ui.bold(&if classic { "The panel is back in its own look.".to_string() } else { format!("Everyone sees {id} now.") }));
    if !classic {
        if let Some(place) = panel.about(&id).ok().as_ref().and_then(settings_of) {
            ui.line(&ui.soft(&format!("Its settings: Admin, {place}.")));
        }
        ui.line(&ui.soft("You still see the old look? Admin, Themes, Stop preview."));
    }
    ui.line(&format!("Changed your mind? {}", ui.cmd("blx undo")));
    Ok(json!({"theme": id, "previous": old, "changed": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_reason_is_said_once() {
        let silent: Vec<(String, String)> = ["a", "b", "c", "d", "e"].iter().map(|id| ((*id).into(), if *id == "c" { "gone" } else { "too often" }.into())).collect();
        assert_eq!(super::not_asked(&silent), ["a, b, d and 1 more: too often", "c: gone"]);
        assert!(super::not_asked(&[]).is_empty());
    }

    #[test]
    fn a_job_every_minute_wants_a_question() {
        let asks = "$schedule->call(function () { a(); b(); })->when(fn () => Work::waits())->everyMinute();";
        let plain = "$schedule->call([Work::class, 'run'])->everyMinute();";
        assert!(jobs(asks).is_empty());
        assert!(jobs("$schedule->call(fn () => 1)->hourly(); // ->runInBackground()").is_empty());
        assert!(jobs(&format!("// {plain}\n * {plain}")).is_empty());
        assert_eq!(jobs(&format!("{asks}\n{plain}")).len(), 1);
        // A question somewhere behind it is not the question of this job.
        assert_eq!(jobs(&format!("{plain}\n$query->when(true);")).len(), 1);
        assert_eq!(jobs("$schedule->command('a:b')->cron('* * * * *')\n    ->runInBackground();").len(), 2);
    }

    #[test]
    fn errors_of_other_people_do_not_count() {
        assert_eq!(blame(false, false, false), Blame::Others);
        assert_eq!(blame(false, false, true), Blame::Nobody);
        assert_eq!(blame(true, false, false), Blame::Change);
        assert_eq!(blame(false, true, false), Blame::Change);
        assert_eq!(blame(false, true, true), Blame::Nobody);
        assert_eq!(blame(true, false, true), Blame::Change);
    }

    #[test]
    fn a_name_is_no_path() {
        for path in ["./x", "../x", "/x", "x/", "a/b", ".", "..", "C:\\x", "C:x", "\\\\host\\x", "x.blx", "X.BYP", "x-1.0.0.pteroext", "old.blueprint"] {
            assert!(is_path(path), "{path}");
        }
        for name in ["x", "roost", "blx", "server-notes", "x.zip"] {
            assert!(!is_path(name), "{name}");
        }
    }

    #[test]
    fn says_where_a_theme_is_set_up() {
        let place = |about: Value| settings_of(&about);
        assert_eq!(place(json!({"ui": {"screens": [{"area": "server"}, {"area": "admin", "nav": {"label": "Loupe"}}]}, "theme": {"settings": {"a": 1}}})).as_deref(), Some("Loupe"));
        assert_eq!(place(json!({"theme": {"settings": {"a": 1}}})).as_deref(), Some("Themes, Settings"));
        assert_eq!(place(json!({"theme": {"settings": {}}, "ui": {"screens": [{"area": "admin"}]}})), None);
    }

    #[test]
    fn knows_what_an_extension_leaves() {
        let files = |list: &[(&str, &str)]| list.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec())).collect::<package::Files>();
        let mine = files(&[
            ("database/migrations/1_a.php", "Schema::create('b_two', fn () => 1); Schema::connection('x')->create( \"a_one\", 1); Schema::table('users', 1);"),
            ("src/A.php", "Schema::create('no', 1);"),
        ]);
        assert_eq!(tables_made(&mine), ["a_one", "b_two"]);
        assert!(!cleans_up(&mine));
        assert!(cleans_up(&files(&[("src/A.php", "listen(ExtensionRemoving::class)")])));
        assert!(!cleans_up(&files(&[("byteprint/Provider.php", "use ExtensionRemoving;"), ("byteprint/conf.php", "'removing' => false")])));
        assert!(cleans_up(&files(&[("byteprint/conf.php", "'removing' => true")])));
    }

    #[test]
    fn a_refusal_of_the_panel_says_what_helps() {
        let say = |wants: &str| what_helps(&format!("Extension \"shop\" requires {wants}"), "shop");
        assert!(say("panel ^3.0; installed version is 2.0.0.").contains("blx show shop"));
        assert!(say("php ^9.0; installed version is 8.4.29.").contains("image"));
        assert!(say("enabled extension \"node\" ^9.0.").contains("blx update node"));
        assert_eq!(say("enabled extension \"no; rm\" ^9.0."), "");
        assert_eq!(what_helps("The migration failed.", "shop"), "");
    }
}
