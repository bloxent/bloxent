//! Bloxent's own section in the admin area of the panel.

use crate::ops::{self, Options};
use crate::package::{Files, Package, content_hash};
use crate::panel::Panel;
use crate::store::{Point, Store, now};
use crate::ui::{Dot, Ui};
use serde_json::{Value, json};
use std::io::{Cursor, Write};

pub const ID: &str = "byteprint";
const SHOWN: usize = 10;

macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../admin/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files![
    "extension.json" "routes/admin.php" "src/ByteprintProvider.php" "src/NoteCommand.php" "src/Guard.php" "src/Bridge.php" "src/Home.php" "src/Shelf.php"
    "early.php" "src/Quick.php" "src/Kept.php" "src/Dates.php"
    "src/PageData.php" "src/QuickFiles.php" "src/SettingWords.php" "src/Work.php" "src/Step.php" "src/Refused.php" "src/Before.php" "src/UpdateCommand.php" "src/LookCommand.php"
    "routes/server.php" "src/Jobs.php" "src/Health.php" "src/Beat.php" "src/Log.php" "src/Cleaner.php" "src/Secrets.php" "dist/health.js" "dist/log.js" "dist/late.js"
    "dist/client.js" "dist/client.css" "dist/page.js" "dist/places.js" "dist/words.js" "dist/known.js" "dist/ui.js"
    "dist/home.js" "dist/trouble.js" "dist/one.js" "dist/form.js" "dist/more.js" "dist/work.js" "dist/offer.js" "dist/rest.js"
    "dist/words/en.js" "dist/words/ar.js" "dist/words/de.js" "dist/words/fr.js" "dist/words/es.js" "dist/words/ru.js" "dist/words/zh-Hans.js"
];

/// The extension with the section, made from the files inside this program.
pub fn package() -> Result<Package, String> {
    let version = env!("CARGO_PKG_VERSION");
    let kit: Value = serde_json::from_str(include_str!("../kit/parts.json")).map_err(|e| e.to_string())?;
    let parts: Vec<Value> = kit["parts"].as_array().into_iter().flatten().map(|p| json!({"name": p["name"], "kind": p["kind"], "about": p["about"]})).collect();
    let mut files = Files::new();
    for (name, text) in FILES {
        files.insert((*name).into(), text.replace("__VERSION__", version).into_bytes());
    }
    files.insert("dist/parts.js".into(), format!("export default {};\n", Value::from(parts)).into_bytes());
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in &files {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        zip.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Package::from_archive(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// The one step that brings Bloxent's own page, not at its end.
fn half_way(point: &Point) -> bool {
    point.command.starts_with("kit ") && point.changes.iter().any(|c| c.id == ID && c.before.is_none())
}

/// Whether the panel has the section from an earlier version of this program.
pub fn older(panel: &Panel) -> bool {
    // The name belongs to Bloxent, so the panel alone says it. blx forgets what it installed when that is undone.
    panel.state().is_ok_and(|s| is_older(&s))
}

pub fn is_older(state: &crate::panel::State) -> bool {
    state.extensions.get(ID).is_some_and(|e| e.enabled && crate::directory::newer(env!("CARGO_PKG_VERSION"), &e.manifest.version))
}

/// Writes the section into a folder as a file the panel takes. That way it gets onto a panel nobody has a terminal for.
pub fn save(ui: &mut Ui, folder: &str) -> Result<Value, String> {
    let package = package()?;
    let name = format!("bloxent-{}.pteroext", package.manifest.version);
    let place = std::path::Path::new(folder).join(&name);
    std::fs::write(&place, &package.archive).map_err(|e| format!("{} cannot be written: {e}.", place.display()))?;
    ui.step(Dot::Good, "Written", &place.display().to_string());
    ui.line("Upload it in the panel: Admin, Extensions, Install. Tick Enable after install.");
    Ok(json!({"file": name, "version": package.manifest.version, "sha256": crate::package::hex(&<sha2::Sha256 as sha2::Digest>::digest(&package.archive))}))
}

pub fn run(panel: &Panel, store: &mut Store, ui: &mut Ui, options: &Options) -> Result<Value, String> {
    bring(panel, store, ui, options.only_tool, options)
}

/// The page alone, for who asks for it by its name.
pub fn page(panel: &Panel, store: &mut Store, ui: &mut Ui, options: &Options) -> Result<Value, String> {
    bring(panel, store, ui, true, options)
}

fn bring(panel: &Panel, store: &mut Store, ui: &mut Ui, only_tool: bool, options: &Options) -> Result<Value, String> {
    let package = package()?;
    // The page brings its own updates. An older blx must not put its older page over them.
    if let Some(here) = panel.state()?.extensions.get(ID).filter(|e| e.enabled && e.error.is_empty() && crate::directory::newer(&e.manifest.version, &package.manifest.version)) {
        ui.line(&format!("Bloxent is in your panel already, as {}. That is newer than this blx, so it stays.", here.manifest.version));
        ui.line(&format!("Bring blx up to it with: {}", ui.cmd("blx self-update")));
        return Ok(json!({"id": ID, "version": here.manifest.version, "changed": false}));
    }
    // The same line again after a cut finishes it: back to before, and once more from the start.
    if !only_tool && store.stopped_for_certain().iter().any(half_way) {
        ui.step(Dot::Care, "Again", "everything in one step was cut off here. What it had begun goes back first, then it starts anew");
        if options.dry_run {
            return Ok(json!({"id": ID, "version": package.manifest.version, "changed": false}));
        }
        ops::undo_cut_off(panel, store, ui, options)?;
    }
    let same = store.memory.prints.get(ID).is_some_and(|print| *print == content_hash(&package.files));
    if same && panel.state()?.extensions.get(ID).is_some_and(|e| e.enabled && e.error.is_empty()) {
        ui.line("Bloxent is in your panel already: Admin, Bloxent.");
        return Ok(json!({"id": ID, "version": package.manifest.version, "changed": false}));
    }
    if !only_tool && !panel.state()?.extensions.contains_key(ID) {
        return crate::whole::run(panel, store, ui, true, options);
    }
    ops::install_package(panel, store, ui, package, ops::Source::Own, options)
}

/// The theme that comes with everything.
pub const ROOST: &str = "roost";

/// Why the look of the panel stays as it is, when it does.
pub fn kept<'a>(no_theme: bool, theme: &str, has_roost: bool, mut commands: impl Iterator<Item = &'a str>) -> Option<String> {
    if no_theme {
        Some("The look of your panel stays as it is.".into())
    } else if theme != "classic" {
        Some(format!("Your panel keeps its theme, {}.", crate::package::plain(theme)))
    } else if has_roost || commands.any(|c| c.starts_with("theme ")) {
        Some("Your panel keeps the look you chose.".into())
    } else {
        None
    }
}

/// Tells the section that a change begins. If it never hears of the end, the change was cut off, and the page can say so.
pub fn begun(panel: &Panel, store: &Store, command: &str, ids: &[&str]) {
    let _ = panel.note(json!({"begun": {"time": now(), "command": command, "ids": ids, "cut": cut(panel, store)}}).to_string().as_bytes());
}

fn cut(panel: &Panel, store: &Store) -> Vec<Value> {
    store.stopped(panel).iter().rev().take(SHOWN).map(|p| json!({"number": p.number, "command": p.command, "ids": p.changes.iter().map(|c| &c.id).collect::<Vec<_>>()})).collect()
}

/// Tells the section what blx did. It is a courtesy: when it does not work, nothing else suffers.
pub fn note(panel: &Panel, doctor: Option<&Value>) {
    let Ok(store) = Store::open(panel, false) else { return };
    let points: Vec<Value> = store.points().iter().rev().take(SHOWN).map(|p| json!({
        "number": p.number, "time": p.time, "command": p.command, "result": p.result, "database": p.database,
        "changes": p.changes.iter().map(|c| json!({"id": c.id, "before": c.before.as_ref().map(|b| &b.version), "after": c.after})).collect::<Vec<_>>(),
    })).collect();
    // The page asks the same extension list as blx does.
    let config = crate::store::Config::load();
    let list = config.directory;
    let mut notes = json!({"begun": {}, "state": {"byp": env!("CARGO_PKG_VERSION"), "time": now(), "points": points, "list": list, "cut": cut(panel, &store), "at": panel.must_be_named(config.panel.as_deref())}});
    if let Some(doctor) = doctor {
        notes["doctor"] = json!({"time": now(), "fixes": doctor["fixes"], "unfit": doctor["unfit"], "panel": doctor["panel"], "php": doctor["php"]});
    }
    let _ = panel.note(notes.to_string().as_bytes());
}

#[cfg(test)]
mod tests {
    #[test]
    fn roost_comes_once_and_never_over_a_choice() {
        let kept = |no, theme, has, commands: &[&'static str]| super::kept(no, theme, has, commands.iter().copied());
        assert_eq!(kept(false, "classic", false, &["install byteprint"]), None);
        assert!(kept(true, "classic", false, &[]).unwrap().contains("stays as it is"));
        assert!(kept(false, "night", false, &[]).unwrap().contains("night"));
        assert!(kept(false, "classic", true, &[]).is_some());
        assert!(kept(false, "classic", false, &["theme classic"]).is_some());
    }

    #[test]
    fn every_language_says_everything() {
        let names = |text: &str| text.lines().filter_map(|l| l.strip_prefix("        ")?.split_once(": ").map(|(name, _)| name.to_string())).collect::<Vec<_>>();
        let words = |language: &str| super::FILES.iter().find(|(name, _)| *name == format!("dist/words/{language}.js")).unwrap().1;
        let english = names(words("en"));
        assert!(english.len() > 200);
        for language in ["ar", "de", "fr", "es", "ru", "zh-Hans"] {
            assert_eq!(names(words(language)), english, "{language}");
        }
    }

    #[test]
    fn every_file_of_the_section_comes_along() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("admin");
        let mut folders = vec![root.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                assert!(super::FILES.iter().any(|(known, _)| *known == name), "{name} is missing in FILES");
            }
        }
    }

    #[test]
    fn the_section_is_a_good_package() {
        let package = super::package().unwrap();
        assert_eq!(package.manifest.id, super::ID);
        assert_eq!(package.manifest.version, env!("CARGO_PKG_VERSION"));
        assert!(package.missing_modules().is_empty());
        let found = crate::package::design(&package.manifest, &package.files);
        assert!(found.repaints.is_empty() && found.unprefixed.is_empty(), "{:?} {:?}", found.repaints, found.unprefixed);
    }
}
