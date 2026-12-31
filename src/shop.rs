//! The same words for a shop with Paymenter: install, update, undo, check. Extensions stay ordinary Paymenter zips.
//! Everything that is changed is copied before, and a shop that no longer opens afterwards is put back by itself.

use crate::directory::{Directory, Entry, newer};
use crate::github;
use crate::ops::{self, Done};
use crate::package::{plain, valid_id};
use crate::panel::{self, Hold, Panel, Place};
use crate::store::{self, Origin, now, when};
use crate::ui::{Dot, Ui};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use tar::EntryType;

const LIST: &str = "https://raw.githubusercontent.com/bloxent/list/main/paymenter.json";
const INSIDE: &str = include_str!("../shop/shop.php");
const DATABASE: &str = include_str!("../shop/database.php");
const USUAL: &[&str] = &["/var/www/paymenter", "/var/www/html/paymenter", "/srv/paymenter"];
const FIND: &str = r#"[ -f artisan ] && grep -q '"paymenter/paymenter"' composer.json 2>/dev/null && [ -d storage ] && exec stat -Lc '%u %g' storage; exit 9"#;
/// How many restore points stay.
const KEEP: usize = 10;
/// The most an extension may weigh once unpacked, and how many files it may have.
const HEAVY: u64 = 200 << 20;
const MANY: usize = 20_000;
const KINDS: [(&str, &str); 3] = [("server", "Servers"), ("gateway", "Gateways"), ("other", "Others")];

pub const WORDS: &[(&str, &str)] = &[
    ("shop", "What is installed in your shop, and what is new."),
    ("shop install <name>", "From the list, a .zip file or its GitHub page."),
    ("shop update [name]", "Update every extension of the shop, or one."),
    ("shop undo [number]", "Go back to before the last change."),
    ("shop off <name>", "Pause it. Settings and data stay."),
    ("shop on <name>", "Turn it back on."),
    ("shop remove <name>", "Take it out."),
    ("shop search [words]", "Look for extensions for Paymenter."),
    ("shop kit [name]", "Install a whole setup in one step, such as host."),
    ("shop connect", "Pair the shop with your panel. Needs Bridge on both sides."),
    ("shop check", "Find the problem and the command that fixes it."),
    ("shop backup", "The whole shop in one encrypted file."),
    ("shop history", "What was changed, and when."),
    ("shop new <Name>", "Start an extension for Paymenter of your own."),
    ("shop pack <folder>", "Make one zip of it, to share."),
];

pub struct Wish {
    pub place: Option<String>,
    /// The panel, for `connect` and kits.
    pub panel: Option<String>,
    pub directory: Option<String>,
    pub yes: bool,
    pub dry_run: bool,
    pub with_database: bool,
}

#[derive(Deserialize)]
struct There {
    kind: String,
    name: String,
    title: String,
    version: String,
    #[serde(default)]
    author: String,
    state: String,
    uses: u32,
}

impl There {
    fn key(&self) -> String {
        format!("{}/{}", self.kind, self.name)
    }

    /// Paymenter's own come and go with Paymenter.
    fn is_builtin(&self) -> bool {
        self.version == "builtin"
    }
}

#[derive(Deserialize)]
struct Look {
    version: String,
    name: String,
    #[serde(default)]
    php: String,
    all: Vec<There>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize, Default)]
struct Alive {
    codes: BTreeMap<String, u16>,
    #[serde(default)]
    errors: Vec<String>,
}

/// Where an extension came from: a name in the list or a project on GitHub.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Came {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    github: Option<Origin>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    kind: String,
    name: String,
    /// The version before, and nothing when it was not there.
    was: Option<String>,
    now: Option<String>,
    state: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Point {
    number: u32,
    time: u64,
    words: String,
    items: Vec<Item>,
    #[serde(default)]
    undone: bool,
    #[serde(default)]
    whole: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Memory {
    #[serde(default)]
    came: BTreeMap<String, Came>,
    #[serde(default)]
    points: Vec<Point>,
}

/// A Paymenter extension, read out of its zip and looked at before anything is touched.
struct Pack {
    kind: &'static str,
    name: String,
    version: String,
    files: Vec<(String, Vec<u8>)>,
    came: Came,
}

struct Shop {
    panel: Panel,
    inside: String,
    database: String,
}

impl Drop for Shop {
    fn drop(&mut self) {
        self.panel.unstage(&self.inside);
        self.panel.unstage(&self.database);
    }
}

fn of_shop(why: &str) -> String {
    why.replace("The panel", "The shop").replace("the panel", "the shop").replace("this panel", "this shop").replace("--panel", "--shop")
}

impl Shop {
    fn find(wanted: Option<&str>) -> Result<Self, String> {
        let place = match wanted {
            Some(w) if w.starts_with("docker:") => Place::Docker(w[7..].to_string()),
            Some(w) => Place::Host(panel::whole(w)),
            None => match USUAL.iter().find(|f| Path::new(f).join("artisan").exists()) {
                Some(folder) => Place::Host((*folder).to_string()),
                None => {
                    let text = Panel::running().map_err(|e| of_shop(&e))?;
                    let names: Vec<&str> = text.lines().filter_map(|l| l.split_once('\t')).filter(|(_, image)| image.contains("paymenter/paymenter")).map(|(name, _)| name).collect();
                    match names.as_slice() {
                        [] => return Err("No shop with Paymenter was found. Say where it is with --shop /path/to/paymenter or --shop docker:NAME.".into()),
                        [one] => Place::Docker((*one).to_string()),
                        many => return Err(format!("There are several shops: {}. Pick one with --shop docker:NAME.", many.join(", "))),
                    }
                }
            },
        };
        let looked = Panel::at(place.clone(), None, None);
        let found = looked.read(FIND, &[], &[], false).map_err(|e| of_shop(&e))?;
        let text = found.text();
        let mut ids = text.split_whitespace().filter_map(|n| n.parse().ok());
        let Some(owner) = ids.next().zip(ids.next()).filter(|_| found.ok) else {
            return Err(if found.err.contains("permission denied") { "Docker does not let you look into that container. Run blx with sudo.".into() } else { format!("There is no Paymenter here: {}. Say where it is with --shop /path/to/paymenter or --shop docker:NAME.", looked.place_text()) });
        };
        let panel = Panel::at(place, Some(owner), None);
        let hand = |text: &str| panel.stage_as("/tmp/byteprint.", text.as_bytes(), false).map_err(|e| of_shop(&e));
        let inside = hand(INSIDE)?;
        let database = hand(DATABASE).inspect_err(|_| panel.unstage(&inside))?;
        Ok(Shop { panel, inside, database })
    }

    fn ask(&self, args: &[&str], stdin: &[u8]) -> Result<Value, String> {
        let done = self.panel.sh("f=$1; shift; exec php -d memory_limit=512M \"$f\" \"$@\"", &[&[self.inside.as_str()], args].concat(), stdin, false).map_err(|e| of_shop(&e))?;
        let text = done.text();
        let answer: Value = text.lines().rev().find(|l| l.starts_with('{')).and_then(|l| serde_json::from_str(l).ok()).ok_or_else(|| {
            let why = plain(done.err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("It ended without a word."));
            format!("The shop gave no answer: {}", store::ended(&why.chars().take(400).collect::<String>()))
        })?;
        match answer["wrong"].as_str() {
            Some(why) => {
                let at = answer["at"].as_str().map_or(String::new(), |at| format!(" ({})", plain(at)));
                Err(format!("{}{at}", store::ended(&plain(why))))
            }
            None => Ok(answer),
        }
    }

    fn read<T: serde::de::DeserializeOwned>(&self, args: &[&str]) -> Result<T, String> {
        serde_json::from_value(self.ask(args, &[])?).map_err(|_| "The shop answered something blx does not understand.".into())
    }

    fn look(&self) -> Result<Look, String> {
        self.read(&["look"])
    }

    fn alive(&self) -> Alive {
        self.read(&["alive"]).unwrap_or_else(|why| Alive { codes: BTreeMap::new(), errors: vec![why] })
    }

    fn dir(&self) -> PathBuf {
        store::home().join(format!("shop-{}", self.panel.key()))
    }

    fn memory(&self) -> Result<Memory, String> {
        match std::fs::read(self.dir().join("memory.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Memory::default()),
            Err(e) => Err(format!("The notes about this shop cannot be read: {e}.")),
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("The notes about this shop cannot be read: {e}. They are in {}.", self.dir().display())),
        }
    }

    fn remember(&self, memory: &Memory) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(memory).map_err(|e| e.to_string())?;
        store::write(&self.dir().join("memory.json"), &bytes).map_err(|e| format!("The notes about this shop cannot be written: {e}."))
    }

    fn hold(&self) -> Result<Hold, String> {
        let dir = self.dir();
        store::private_dir(&store::home()).and_then(|()| store::private_dir(&dir)).map_err(|e| format!("{} cannot be written: {e}. Run blx with sudo.", dir.display()))?;
        store::wait_for(|| self.panel.hold()).map_err(|e| of_shop(&e))
    }

    /// The folder of an extension as a tar, or nothing when it is not there.
    fn folder(&self, kind: &str, name: &str) -> Result<Option<Vec<u8>>, String> {
        let done = self.panel.read("cd \"extensions/$1\" && [ -d \"$2\" ] || exit 9; exec tar -cf - \"$2\"", &[folder_of(kind), name], &[], false).map_err(|e| of_shop(&e))?;
        // Nothing there is an answer; half a copy is none.
        if done.ok { Ok(Some(done.out)) } else if done.out.is_empty() && done.err.trim().is_empty() { Ok(None) } else { Err(format!("{name} could not be copied: {}", done.reason())) }
    }

    fn dump(&self) -> Result<Vec<u8>, String> {
        let done = self.panel.sh("exec php -d memory_limit=512M \"$1\" save \"$2\"", &[&self.inside, &self.database], &[], false).map_err(|e| of_shop(&e))?;
        let mut last = String::new();
        let mut text = GzDecoder::new(Cursor::new(&done.out));
        let mut part = vec![0; 1 << 20];
        // Read to its end: only then is it a copy.
        while let Ok(n @ 1..) = text.read(&mut part) {
            last.push_str(&String::from_utf8_lossy(&part[..n]));
            let from = last.len().saturating_sub(200);
            last = last.chars().skip(last[..].char_indices().take_while(|(at, _)| *at < from).count()).collect();
        }
        if done.ok && last.lines().last().is_some_and(|l| l.starts_with("-- whole ")) { Ok(done.out) } else { Err(format!("The database could not be copied, so nothing was changed. {}", done.reason())) }
    }

    fn swap(&self, kind: &str, name: &str, tar: Option<&[u8]>) -> Result<(), String> {
        self.ask(&[if tar.is_some() { "swap" } else { "take" }, kind, name], tar.unwrap_or_default()).map(|_| ())
    }

    fn switch(&self, kind: &str, name: &str, on: bool) -> Result<(), String> {
        self.ask(&["switch", kind, name, if on { "on" } else { "off" }], &[]).map(|_| ())
    }
}

fn folder_of(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("Others", |(_, folder)| folder)
}

fn good_name(name: &str) -> bool {
    name.len() <= 64 && name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The value of one word in `#[ExtensionMeta(…)]`.
fn meta(code: &str, key: &str) -> String {
    let pattern = format!(r#"(?s)ExtensionMeta\(.*?\b{key}\s*:\s*(?:'([^']*)'|"([^"]*)")"#);
    regex_lite::Regex::new(&pattern).ok().and_then(|r| r.captures(code).and_then(|c| c.get(1).or(c.get(2)).map(|m| plain(m.as_str())))).unwrap_or_default()
}

impl Pack {
    fn read(bytes: &[u8], came: Came) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "This is not a zip file.".to_string())?;
        if zip.len() > MANY {
            return Err("There are too many files in it.".into());
        }
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut room = HEAVY;
        for at in 0..zip.len() {
            let mut file = zip.by_index(at).map_err(|e| format!("The zip file is damaged: {e}."))?;
            let path = file.name().map_err(|e| format!("The zip file is damaged: {e}."))?.replace('\\', "/");
            if path.ends_with('/') || path.starts_with("__MACOSX/") {
                continue;
            }
            if file.is_symlink() || path.starts_with('/') || path.contains(|c: char| c.is_control() || c == ':') || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
                return Err(format!("It holds a file that has no business in an extension: {}. Nothing was installed.", plain(&path)));
            }
            let mut content = Vec::new();
            // Counted while it is unpacked: what the zip says about itself may be wrong.
            let got = (&mut file).take(room + 1).read_to_end(&mut content).map_err(|e| format!("The zip file is damaged: {e}."))? as u64;
            room = room.checked_sub(got).ok_or("Unpacked it is larger than 200 MB. Nothing was installed.")?;
            files.push((path, content));
        }
        let place = regex_lite::Regex::new(r"(?m)^\s*namespace\s+Paymenter\\Extensions\\(Servers|Gateways|Others)\\([A-Z][A-Za-z0-9]*)\s*;").map_err(|e| e.to_string())?;
        let mut found: Vec<(String, &'static str, String, String)> = Vec::new();
        for (path, content) in files.iter().filter(|(p, _)| p.ends_with(".php") && p.matches('/').count() <= 2) {
            let code = String::from_utf8_lossy(content);
            let Some(c) = place.captures(&code) else { continue };
            let (folder, name) = (&c[1], c[2].to_string());
            let base = path.rfind('/').map_or("", |n| &path[..=n]);
            if path[base.len()..] == format!("{name}.php") && good_name(&name) {
                let kind = KINDS.iter().find(|(_, f)| *f == folder).map_or("other", |(k, _)| k);
                found.push((base.to_string(), kind, name, meta(&code, "version")));
            }
        }
        let [(base, kind, name, version)] = found.as_slice() else {
            return Err(if found.is_empty() { "There is no extension for Paymenter in it.".into() } else { format!("There are several extensions in it: {}. Unpack it and install them one by one.", found.iter().map(|f| f.2.clone()).collect::<Vec<_>>().join(", ")) });
        };
        let (kind, name, version, base) = (*kind, name.clone(), version.clone(), base.clone());
        let files = files.into_iter().filter_map(|(path, content)| path.strip_prefix(&base).map(|p| (p.to_string(), content))).collect();
        Ok(Pack { kind, name, version, files, came })
    }

    fn tar(&self) -> Result<Vec<u8>, String> {
        let mut tar = tar::Builder::new(Vec::new());
        let mut add = |path: &str, kind: EntryType, mode: u32, bytes: &[u8]| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_mode(mode);
            header.set_mtime(now());
            header.set_size(bytes.len() as u64);
            tar.append_data(&mut header, path, bytes).map_err(|e| format!("The files could not be packed: {e}."))
        };
        let mut folders = std::collections::BTreeSet::from([self.name.clone()]);
        for (path, _) in &self.files {
            let whole = format!("{}/{path}", self.name);
            folders.extend(whole.match_indices('/').map(|(at, _)| whole[..at].to_string()));
        }
        for folder in folders {
            add(&format!("{folder}/"), EntryType::Directory, 0o755, &[])?;
        }
        for (path, bytes) in &self.files {
            add(&format!("{}/{path}", self.name), EntryType::Regular, 0o644, bytes)?;
        }
        tar.into_inner().map_err(|e| e.to_string())
    }

    fn key(&self) -> String {
        format!("{}/{}", self.kind, self.name)
    }
}

/// `paymenter-trials`, `Trials` and `BloxentTrials` mean the same.
fn bare(typed: &str) -> String {
    let small = typed.to_lowercase();
    let small = small.strip_prefix("paymenter-").unwrap_or(&small);
    small.strip_prefix("bloxent").filter(|r| !r.is_empty()).unwrap_or(small).replace('-', "")
}

fn is_for(there: &There, came: Option<&Came>, typed: &str) -> bool {
    bare(&there.name) == bare(typed) || came.and_then(|c| c.id.as_deref()).is_some_and(|id| bare(id) == bare(typed))
}

fn list(wish: &Wish) -> Result<Directory, String> {
    // The list for the shop lies beside the one for the panel.
    let place = wish.directory.as_deref().map(|d| d.strip_suffix("extensions.json").map_or_else(|| d.to_string(), |base| format!("{base}paymenter.json")));
    Directory::load(Some(place.as_deref().unwrap_or(LIST)))
}

fn entry<'a>(list: &'a Directory, typed: &str) -> Result<&'a Entry, String> {
    let found = list.newest().into_iter().find(|e| bare(&e.id) == bare(typed));
    found.ok_or_else(|| list.need(&typed.to_lowercase()).err().unwrap_or_default().replace("blx search", "blx shop search"))
}

fn from_list(list: &Directory, typed: &str) -> Result<Pack, String> {
    let entry = entry(list, typed)?;
    let pack = Pack::read(&list.fetch(entry)?, Came { id: Some(entry.id.clone()), github: None })?;
    if pack.version != entry.version {
        return Err(format!("The file for {} says {}, the list says {}. Nothing was installed.", entry.id, pack.version, entry.version));
    }
    Ok(pack)
}

fn open(typed: &str, wish: &Wish) -> Result<Pack, String> {
    if github::is(typed) {
        let place = github::Place::new(typed)?;
        return Pack::read(&place.find_zip()?.download()?, Came { id: None, github: Some(place.origin()?) });
    }
    if Path::new(typed).is_dir() && ops::is_path(typed) {
        return Pack::read(&zipped(Path::new(typed))?, Came { id: None, github: None });
    }
    if typed.to_lowercase().ends_with(".zip") || Path::new(typed).is_file() {
        let bytes = std::fs::read(typed).map_err(|e| format!("{} cannot be read: {e}.", plain(typed)))?;
        return Pack::read(&bytes, Came { id: None, github: None });
    }
    from_list(&list(wish)?, typed)
}

/// A folder as one zip, without what only its maker needs.
fn zipped(folder: &Path) -> Result<Vec<u8>, String> {
    fn walk(at: &Path, inside: &str, files: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for one in std::fs::read_dir(at)? {
            let one = one?;
            let name = one.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "tests") || name.ends_with(".zip") {
                continue;
            }
            let path = format!("{inside}/{name}");
            // A link could lead out of the folder and take along what nobody wanted to share.
            let kind = one.file_type()?;
            if kind.is_dir() { walk(&one.path(), &path, files)? } else if kind.is_file() { files.push((path, one.path())) }
            if files.len() > MANY {
                return Err(std::io::Error::other("there are too many files"));
            }
        }
        Ok(())
    }
    let bad = |e: std::io::Error| format!("{} cannot be read: {e}.", plain(&folder.display().to_string()));
    let whole = folder.canonicalize().map_err(bad)?;
    let name = whole.file_name().ok_or("Name the folder of the extension.")?.to_string_lossy().into_owned();
    let mut files = Vec::new();
    walk(&whole, &name, &mut files).map_err(bad)?;
    files.sort();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(0o644);
    for (inside, path) in files {
        zip.start_file(inside, how).map_err(|e| format!("The zip could not be made: {e}."))?;
        std::io::Write::write_all(&mut zip, &std::fs::read(&path).map_err(bad)?).map_err(bad)?;
    }
    zip.finish().map(Cursor::into_inner).map_err(|e| format!("The zip could not be made: {e}."))
}

fn pack(ui: &mut Ui, typed: &str) -> Done {
    if !Path::new(typed).is_dir() {
        return Err(format!("{} is no folder.", plain(typed)));
    }
    let bytes = zipped(Path::new(typed))?;
    let it = Pack::read(&bytes, Came { id: None, github: None })?;
    if it.version.is_empty() {
        return Err(format!("{} says no version. It stands in ExtensionMeta, for example version: '1.0.0'.", it.name));
    }
    // The version comes out of a file and becomes part of a name.
    if !it.version.chars().all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c)) {
        return Err(format!("{} is no version.", it.version));
    }
    let to = format!("{}-{}.zip", it.name, it.version);
    store::write(Path::new(&to), &bytes).map_err(|e| format!("{to} cannot be written: {e}."))?;
    ui.step(Dot::Good, &it.name, &format!("{} is in {to}, {} files", it.version, it.files.len()));
    Ok(json!({"file": to, "version": it.version}))
}

/// "MyNotes" as "My Notes", "my-notes" or "my_notes".
fn spaced(name: &str, with: char) -> String {
    let mut out = String::new();
    let mut before = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && before {
            out.push(with);
        }
        before = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c);
    }
    out
}

fn new(ui: &mut Ui, name: &str) -> Done {
    if !good_name(name) {
        return Err("The name begins with a capital letter and has only letters and digits, for example MyNotes.".into());
    }
    if Path::new(name).exists() {
        return Err(format!("There is already something called {name} here."));
    }
    let fill = |text: &str| {
        text.replace("\r\n", "\n").replace("__NAME__", name).replace("__TITLE__", &spaced(name, ' ')).replace("__SMALL__", &name.to_lowercase())
            .replace("__PATH__", &spaced(name, '-').to_lowercase()).replace("__TABLE__", &spaced(name, '_').to_lowercase())
    };
    for (path, text) in [
        (format!("{name}.php"), include_str!("../templates/shop/Main.php")),
        ("Livewire/Page.php".into(), include_str!("../templates/shop/Page.php")),
        ("Models/Note.php".into(), include_str!("../templates/shop/Note.php")),
        (format!("database/migrations/2026_01_01_000000_create_ext_{}_notes_table.php", spaced(name, '_').to_lowercase()), include_str!("../templates/shop/tables.php")),
        ("resources/views/page.blade.php".into(), include_str!("../templates/shop/page.blade.php")),
        ("lang/en/t.php".into(), include_str!("../templates/shop/en.php")),
        ("lang/ar/t.php".into(), include_str!("../templates/shop/ar.php")),
        ("README.md".into(), include_str!("../templates/shop/README.md")),
    ] {
        let to = Path::new(name).join(path);
        std::fs::create_dir_all(to.parent().unwrap_or(Path::new(name))).and_then(|()| std::fs::write(&to, fill(text))).map_err(|e| format!("{} cannot be written: {e}.", to.display()))?;
    }
    ui.step(Dot::Good, name, "is ready, with a page, a table, a setting and two languages");
    ui.line(&format!("Put it into your shop: {}", ui.cmd(&format!("blx shop install ./{name}"))));
    Ok(json!({"folder": name}))
}

/// Whether the shop is worse than before, and why.
fn worse(before: &Alive, after: &Alive) -> Option<String> {
    let broken = |code: &u16| *code >= 500;
    if after.codes.is_empty() && !before.codes.is_empty() {
        return Some(after.errors.first().cloned().unwrap_or_else(|| "The shop no longer starts.".into()));
    }
    let page = after.codes.iter().find(|(path, code)| broken(code) && !before.codes.get(*path).is_some_and(broken));
    let new = after.errors.iter().find(|e| !before.errors.contains(e));
    match (page, new) {
        (Some((path, code)), why) => Some(format!("The page {path} answers {code}.{}", why.map_or(String::new(), |w| format!(" {}", store::ended(&plain(w)))))),
        (None, Some(why)) => Some(store::ended(&plain(why))),
        _ => None,
    }
}

/// Puts one back to how the point has it, files first and the switch after.
fn put_back(shop: &Shop, point: &Point, item: &Item) -> Result<(), String> {
    let saved = shop.dir().join(format!("{}-{}-{}.tar", point.number, item.kind, item.name));
    if item.was.is_some() {
        let tar = std::fs::read(&saved).map_err(|e| format!("The copy of {} cannot be read: {e}.", item.name))?;
        shop.swap(&item.kind, &item.name, Some(&tar))?;
        if item.state != "none" {
            shop.switch(&item.kind, &item.name, item.state == "on")?;
        }
    } else {
        shop.swap(&item.kind, &item.name, None)?;
        shop.ask(&["forget", &item.kind, &item.name], &[])?;
    }
    Ok(())
}

/// Whether the folders can change places. Asked first: what was told to go has thrown its data away already.
fn may(shop: &Shop, items: &[Item]) -> Result<(), String> {
    let keys: Vec<String> = items.iter().map(item_key).collect();
    let words: Vec<&str> = std::iter::once("may").chain(keys.iter().map(String::as_str)).collect();
    shop.ask(&words, &[]).map(|_| ())
}

/// A point with a copy of the database and of every folder that is about to change.
fn begin(shop: &Shop, memory: &mut Memory, words: &str, items: Vec<Item>) -> Result<Point, String> {
    may(shop, &items)?;
    let number = memory.points.iter().map(|p| p.number).max().unwrap_or(0) + 1;
    let write = |name: String, bytes: &[u8]| store::write(&shop.dir().join(name), bytes).map_err(|e| format!("The restore point cannot be written: {e}. Nothing was changed."));
    write(format!("{number}.sql.gz"), &shop.dump()?)?;
    for item in items.iter().filter(|i| i.was.is_some()) {
        let tar = shop.folder(&item.kind, &item.name)?.ok_or_else(|| format!("{} is not there any more. Nothing was changed.", item.name))?;
        write(format!("{number}-{}-{}.tar", item.kind, item.name), &tar)?;
    }
    let point = Point { number, time: now(), words: words.into(), items, undone: false, whole: false };
    memory.points.push(point.clone());
    while memory.points.len() > KEEP {
        let old = memory.points.remove(0);
        let _ = std::fs::remove_file(shop.dir().join(format!("{}.sql.gz", old.number)));
        for item in &old.items {
            let _ = std::fs::remove_file(shop.dir().join(format!("{}-{}-{}.tar", old.number, item.kind, item.name)));
        }
    }
    shop.remember(memory)?;
    Ok(point)
}

fn end(shop: &Shop, memory: &mut Memory, point: &Point) -> Result<(), String> {
    if let Some(p) = memory.points.iter_mut().find(|p| p.number == point.number) {
        p.whole = true;
        p.items.clone_from(&point.items);
    }
    shop.remember(memory)
}

fn put(ui: &mut Ui, wish: &Wish, shop: &Shop, words: &str, packs: &[Pack]) -> Done {
    ui.busy("Looking at your shop");
    let _hold = shop.hold()?;
    let look = shop.look()?;
    let before = shop.alive();
    let mut memory = shop.memory()?;
    let find = |pack: &Pack| look.all.iter().find(|t| t.key() == pack.key());
    for pack in packs {
        if let Some(there) = find(pack) {
            if there.is_builtin() {
                return Err(format!("{} belongs to Paymenter itself. Nothing was changed.", pack.name));
            }
            if newer(&there.version, &pack.version) {
                return Err(format!("{} {} is installed, and this is the older {}. To go back: blx shop undo", there.title, there.version, pack.version));
            }
        }
        // The same name from somewhere else is somebody else's program.
        if let (Some(old), true) = (memory.came.get(&pack.key()), find(pack).is_some()) && old.github.is_some() && pack.came.github.is_some() && old.github.as_ref().map(|o| o.number) != pack.came.github.as_ref().map(|o| o.number) {
            return Err(format!("{} came from another project on GitHub before. To take this one instead, remove it first: blx shop remove {}", pack.name, pack.name));
        }
    }
    if wish.dry_run {
        for pack in packs {
            ui.step(Dot::Good, &pack.name, &find(pack).map_or(format!("{} would be installed", pack.version), |t| format!("{} would become {}", t.version, pack.version)));
        }
        ui.line("Nothing was changed.");
        return Ok(json!({"dry_run": true}));
    }
    ui.busy("Copying the database and what will change");
    let items = packs.iter().map(|p| Item { kind: p.kind.into(), name: p.name.clone(), was: find(p).map(|t| t.version.clone()), now: Some(p.version.clone()), state: find(p).map_or("none".into(), |t| t.state.clone()) }).collect();
    let mut point = begin(shop, &mut memory, words, items)?;
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    for (pack, item) in packs.iter().zip(point.items.clone()) {
        ui.busy(&format!("{} {}", pack.name, pack.version));
        let marks = if item.was.is_none() { shop.ask(&["marks"], &[]).ok() } else { None };
        let tried = (|| {
            shop.swap(pack.kind, &pack.name, Some(&pack.tar()?))?;
            let what = if item.was.is_some() { "upgraded" } else { "installed" };
            shop.ask(&["tell", pack.kind, &pack.name, what, item.was.as_deref().unwrap_or_default()], &[])?;
            if item.was.is_none() && pack.kind == "other" {
                shop.ask(&["tell", pack.kind, &pack.name, "on"], &[])?;
            }
            shop.ask(&["fresh"], &[])?;
            worse(&before, &shop.alive()).map_or(Ok(()), Err)
        })();
        match tried {
            Ok(()) => {
                memory.came.insert(pack.key(), pack.came.clone());
                ui.step(Dot::Good, &pack.name, &item.was.as_ref().map_or(format!("{} installed", pack.version), |was| format!("{was} to {}", pack.version)));
                if item.was.is_none() && pack.kind != "other" {
                    ui.line(&format!("  Set it up in the admin area under {}, new.", folder_of(pack.kind)));
                }
                done.push(pack.name.clone());
            }
            Err(why) => {
                let tidy = || marks.as_ref().map_or(Ok(()), |m| shop.ask(&["unmark"], m.to_string().as_bytes()).map(|_| ()));
                match put_back(shop, &point, &item).and_then(|()| tidy()) {
                    Ok(()) => ui.step(Dot::Bad, &pack.name, &format!("{} It is as it was before.", store::ended(&why))),
                    Err(also) => ui.step(Dot::Bad, &pack.name, &format!("{} It could not be put back either: {also} Try: blx shop undo", store::ended(&why))),
                }
                point.items.retain(|i| i.name != item.name || i.kind != item.kind);
                failed.push(pack.name.clone());
            }
        }
    }
    let _ = shop.ask(&["fresh"], &[]);
    if done.is_empty() {
        memory.points.retain(|p| p.number != point.number);
        let _ = std::fs::remove_file(shop.dir().join(format!("{}.sql.gz", point.number)));
        shop.remember(&memory)?;
        return Err(format!("Nothing was changed: {} did not work here.", failed.join(", ")));
    }
    end(shop, &mut memory, &point)?;
    ui.line(&format!("Changed your mind? {}", ui.cmd("blx shop undo")));
    if failed.is_empty() { Ok(json!({"done": done, "point": point.number})) } else { Err(format!("{} did not work and is as before. The others are done.", failed.join(", "))) }
}

/// What is newer than what is installed.
fn news<'a>(look: &'a Look, memory: &Memory, list: &'a Directory) -> Vec<(&'a There, &'a Entry)> {
    let newest = list.newest();
    look.all.iter().filter(|t| !t.is_builtin()).filter_map(|t| {
        let came = memory.came.get(&t.key());
        // From GitHub it is updated from there. One nobody noted counts as ours only with our name in it.
        if came.is_some_and(|c| c.github.is_some()) || (came.is_none() && !t.author.contains("Bloxent")) {
            return None;
        }
        newest.iter().find(|e| came.and_then(|c| c.id.as_deref()).map_or_else(|| bare(&e.id) == bare(&t.name), |id| id == e.id)).filter(|e| newer(&e.version, &t.version)).map(|e| (t, *e))
    }).collect()
}

fn update(ui: &mut Ui, wish: &Wish, shop: &Shop, only: Option<&str>) -> Done {
    ui.busy("Looking for updates");
    let (look, memory) = (shop.look()?, shop.memory()?);
    if let Some(typed) = only {
        find(&look, &memory, typed)?;
    }
    let wanted = |t: &There| only.is_none_or(|typed| is_for(t, memory.came.get(&t.key()), typed));
    let mut packs = Vec::new();
    let list = list(wish);
    if let Ok(list) = &list {
        for (_, entry) in news(&look, &memory, list).into_iter().filter(|(t, _)| wanted(t)) {
            packs.push(from_list(list, &entry.id)?);
        }
    }
    for there in look.all.iter().filter(|t| wanted(t)) {
        let Some(origin) = memory.came.get(&there.key()).and_then(|c| c.github.clone()) else { continue };
        let place = github::Place::new(&format!("https://github.com/{}", origin.project))?;
        match place.origin().and_then(|now| if now.number == origin.number { place.find_zip() } else { Err(format!("{} is another project on GitHub now.", origin.project)) }) {
            Ok(found) if newer(&found.version, &there.version) => packs.push(Pack::read(&found.download()?, Came { id: None, github: Some(origin) })?),
            Ok(_) => {}
            Err(why) => ui.step(Dot::Care, &there.name, &why),
        }
    }
    if packs.is_empty() {
        list?;
        ui.step(Dot::Good, "Shop", "everything is up to date");
        return Ok(json!({"done": []}));
    }
    put(ui, wish, shop, "update", &packs)
}

fn find<'a>(look: &'a Look, memory: &Memory, typed: &str) -> Result<&'a There, String> {
    let all: Vec<&There> = look.all.iter().filter(|t| is_for(t, memory.came.get(&t.key()), typed)).collect();
    match all.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("{} is not installed in this shop. See what is there with: blx shop", plain(typed))),
        // The exact name of the folder settles it.
        many => many.iter().find(|t| t.name == typed).copied().ok_or_else(|| format!("Which one? {}", many.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", "))),
    }
}

/// On, off and away.
fn turn(ui: &mut Ui, wish: &Wish, shop: &Shop, what: &str, typed: &str) -> Done {
    ui.busy("Looking at your shop");
    let _hold = shop.hold()?;
    // A shop that does not start cannot say what is on. What lies there is enough for off and remove.
    let look = shop.look().or_else(|why| if what == "on" { Err(why) } else { shop.read::<Value>(&["lying"]).and_then(|v| serde_json::from_value(json!({"version": "", "name": "", "all": v["all"]})).map_err(|_| why)) })?;
    let mut memory = shop.memory()?;
    let there = find(&look, &memory, typed)?;
    let (kind, name) = (there.kind.as_str(), there.name.as_str());
    if what == "remove" && there.is_builtin() {
        return Err(format!("{name} belongs to Paymenter itself. Turn it off instead: blx shop off {name}"));
    }
    if what == "on" && kind != "other" && there.uses == 0 {
        return Err(format!("{name} is not set up yet. That is done in the admin area under {}, new.", folder_of(kind)));
    }
    if wish.dry_run {
        ui.line(&format!("{name} would be {}. Nothing was changed.", match what { "on" => "turned on", "off" => "paused", _ => "taken out" }));
        return Ok(json!({"dry_run": true}));
    }
    if what == "remove" && !wish.yes {
        let used = if kind == "other" { "Its settings and its data in the shop are deleted.".to_string() } else { format!("It is set up {} times. Products that use it stop working.", there.uses) };
        if !ui.ask(&format!("Take {name} out of the shop? {used}")) {
            return Err("Nothing was changed. To agree without a question: --yes".into());
        }
    }
    let before = shop.alive();
    let item = Item { kind: kind.into(), name: name.into(), was: Some(there.version.clone()), now: if what == "remove" { None } else { Some(there.version.clone()) }, state: there.state.clone() };
    // In an emergency there may be no database to copy; pausing must work then too.
    let point = if what == "remove" { Some(begin(shop, &mut memory, &format!("{what} {name}"), vec![item.clone()])?) } else { None };
    match what {
        "on" => {
            shop.ask(&["tell", kind, name, "on"], &[])?;
            shop.ask(&["fresh"], &[])?;
            if let Some(why) = worse(&before, &shop.alive()) {
                shop.switch(kind, name, false)?;
                return Err(format!("{} So {name} is off again.", store::ended(&why)));
            }
        }
        "off" => {
            if shop.ask(&["tell", kind, name, "off"], &[]).is_err() && shop.switch(kind, name, false).is_err() {
                // It ends PHP before the shop can be asked: out of the way for a moment, switched off, and back.
                let tar = shop.folder(kind, name)?.ok_or("Its folder is gone.")?;
                shop.swap(kind, name, None)?;
                let switched = shop.switch(kind, name, false);
                shop.swap(kind, name, Some(&tar))?;
                switched?;
            }
            let _ = shop.ask(&["fresh"], &[]);
        }
        _ => {
            if let Err(why) = shop.ask(&["tell", kind, name, "away"], &[]) {
                ui.step(Dot::Care, name, &format!("could not clean up after itself: {why}"));
            }
            shop.swap(kind, name, None)?;
            shop.ask(&["forget", kind, name], &[])?;
            shop.ask(&["fresh"], &[])?;
            memory.came.remove(&item_key(&item));
        }
    }
    if let Some(point) = &point {
        end(shop, &mut memory, point)?;
    }
    ui.step(if what == "on" { Dot::Good } else { Dot::Off }, name, match what { "on" => "is on", "off" => "is paused. Settings and data stay", _ => "is taken out" });
    if what == "remove" {
        ui.line(&format!("Changed your mind? {}", ui.cmd("blx shop undo --with-database")));
    }
    Ok(json!({"name": name, "done": what}))
}

fn item_key(item: &Item) -> String {
    format!("{}/{}", item.kind, item.name)
}

fn undo(ui: &mut Ui, wish: &Wish, shop: &Shop, number: Option<&str>) -> Done {
    let _hold = shop.hold()?;
    let mut memory = shop.memory()?;
    let point = match number {
        Some(n) => memory.points.iter().find(|p| p.number.to_string() == n).cloned().ok_or_else(|| format!("There is no point {}. See blx shop history", plain(n)))?,
        None => memory.points.iter().rev().find(|p| !p.undone).cloned().ok_or("There is nothing to undo.")?,
    };
    // Going back over a change goes back over everything after it too, the newest first.
    let over: Vec<Point> = memory.points.iter().rev().filter(|p| p.number >= point.number && !p.undone).cloned().collect();
    if over.is_empty() {
        return Err(format!("Point {} was undone already.", point.number));
    }
    if wish.dry_run {
        ui.line(&format!("{} would be undone. Nothing was changed.", over.iter().map(|p| p.words.clone()).collect::<Vec<_>>().join(", ")));
        return Ok(json!({"dry_run": true}));
    }
    if wish.with_database && !wish.yes && !ui.ask(&format!("Put the database back to {}? Orders, payments and messages since then are lost.", when(point.time))) {
        return Err("Nothing was changed. To agree without a question: --yes".into());
    }
    ui.busy("Going back");
    may(shop, &over.iter().flat_map(|p| p.items.clone()).collect::<Vec<_>>())?;
    let kept = shop.dir().join("before-undo.sql.gz");
    if wish.with_database {
        store::write(&kept, &shop.dump()?).map_err(|e| format!("The database as it is now could not be kept: {e}. Nothing was changed."))?;
    }
    for p in &over {
        for item in &p.items {
            put_back(shop, p, item)?;
            ui.step(Dot::Good, &item.name, &item.was.as_ref().map_or("is gone again".to_string(), |was| format!("is {was} again")));
        }
        if let Some(m) = memory.points.iter_mut().find(|m| m.number == p.number) {
            m.undone = true;
        }
        shop.remember(&memory)?;
    }
    if wish.with_database {
        let sql = std::fs::read(shop.dir().join(format!("{}.sql.gz", point.number))).map_err(|e| format!("The copy of the database cannot be read: {e}."))?;
        shop.ask(&["load", &shop.database], &sql)?;
        ui.step(Dot::Good, "Database", &format!("is back at {}", when(point.time)));
        ui.line(&format!("As it was until now it lies in {}", kept.display()));
    }
    shop.ask(&["fresh"], &[])?;
    let alive = shop.alive();
    if alive.codes.values().any(|c| *c >= 500) || alive.codes.is_empty() {
        return Err(format!("It was undone, but the shop does not open. {} Next: blx shop check", alive.errors.first().map_or(String::new(), |e| store::ended(&plain(e)))));
    }
    Ok(json!({"undone": over.iter().map(|p| p.number).collect::<Vec<_>>()}))
}

fn shown(ui: &mut Ui, wish: &Wish, shop: &Shop) -> Done {
    ui.busy("Looking at your shop");
    let (look, memory) = (shop.look()?, shop.memory()?);
    let list = list(wish);
    let new = list.as_ref().map(|l| news(&look, &memory, l)).unwrap_or_default();
    ui.line(&format!("{}  {}", ui.bold(&plain(&look.name)), ui.soft(&format!("Paymenter {}, {}", plain(&look.version), shop.panel.place_text()))));
    let own: Vec<&There> = look.all.iter().filter(|t| !t.is_builtin()).collect();
    for t in &own {
        let dot = match t.state.as_str() { "on" => Dot::Good, "off" => Dot::Off, _ => Dot::Care };
        let state = match t.state.as_str() { "on" => "on", "off" => "paused", _ => "not set up" };
        let more = new.iter().find(|(n, _)| n.key() == t.key()).map_or(String::new(), |(_, e)| format!("  {}", ui.cmd(&format!("{} is there", e.version))));
        ui.line(&format!("{} {:<22} {:<10} {}{more}", ui.dot(&dot), plain(&t.name), plain(&t.version), ui.soft(state)));
    }
    if own.is_empty() {
        ui.line(&format!("Nothing of your own yet. Have a look: {}", ui.cmd("blx shop search")));
    } else if !new.is_empty() {
        ui.line(&format!("Get what is new: {}", ui.cmd("blx shop update")));
    }
    if let Err(why) = &list {
        ui.step(Dot::Care, "List", why);
    }
    Ok(json!({"version": look.version, "extensions": own.iter().map(|t| json!({"name": t.name, "kind": t.kind, "title": t.title, "version": t.version, "state": t.state, "newer": new.iter().find(|(n, _)| n.key() == t.key()).map(|(_, e)| &e.version)})).collect::<Vec<_>>()}))
}

fn search(ui: &mut Ui, wish: &Wish, words: &[String]) -> Done {
    let list = list(wish)?;
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let found: Vec<&Entry> = list.newest().into_iter().filter(|e| {
        let text = format!("{} {} {} {}", e.id, e.title(), e.description.as_deref().unwrap_or_default(), e.keywords.join(" ")).to_lowercase();
        words.iter().all(|w| text.contains(w))
    }).collect();
    for e in &found {
        ui.line(&format!("{:<14} {:<8} {}", ui.cmd(&e.id), e.version, ui.soft(e.description.as_deref().unwrap_or_default())));
    }
    ui.line(&if found.is_empty() { "Nothing found.".to_string() } else { format!("Install one: {}", ui.cmd("blx shop install <name>")) });
    Ok(found.iter().map(|e| json!({"id": e.id, "name": e.title(), "version": e.version, "description": e.description})).collect::<Vec<_>>().into())
}

fn check(ui: &mut Ui, wish: &Wish, shop: &Shop) -> Done {
    ui.busy("Checking your shop");
    let alive = shop.alive();
    let mut bad = 0;
    let wrong = alive.codes.iter().find(|(_, code)| **code >= 500);
    match (alive.codes.is_empty(), wrong) {
        (true, _) => {
            bad += 1;
            ui.step(Dot::Bad, "Shop", alive.errors.first().map_or("does not start", String::as_str));
        }
        (_, Some((path, code))) => {
            bad += 1;
            ui.step(Dot::Bad, "Shop", &format!("the page {path} answers {code}"));
        }
        _ => ui.step(Dot::Good, "Shop", "opens"),
    }
    let own: Vec<There> = shop.read::<Value>(&["lying"]).ok().and_then(|v| serde_json::from_value(v["all"].clone()).ok()).unwrap_or_default();
    for error in &alive.errors {
        // The one whose folder is named in the error is the one to pause first.
        let whose = own.iter().filter(|t| !t.is_builtin()).find(|t| error.contains(&format!("/{}/", t.name)) || error.contains(&format!("\\{}\\", t.name)));
        ui.step(Dot::Care, whose.map_or("Error", |t| &t.name), &plain(error));
        if let Some(t) = whose {
            ui.line(&format!("  Pause it: {}", ui.cmd(&format!("blx shop off {}", t.name))));
        }
    }
    if let Ok(look) = shop.look() {
        ui.step(Dot::Good, "PHP", &look.php);
        if let Ok(state) = shop.ask(&["state"], &[]) {
            for one in state["state"].as_array().into_iter().flatten() {
                let good = one["good"].as_bool() == Some(true);
                bad += usize::from(!good);
                ui.step(if good { Dot::Good } else { Dot::Care }, one["what"].as_str().unwrap_or_default(), one["text"].as_str().unwrap_or_default());
            }
        }
        if let (Ok(list), Ok(memory)) = (list(wish), shop.memory()) {
            let new = news(&look, &memory, &list).len();
            if new > 0 {
                ui.step(Dot::Care, "Updates", &format!("{new} waiting: blx shop update"));
            }
            for t in look.all.iter().filter(|t| !t.is_builtin()) {
                if let Some(why) = memory.came.get(&t.key()).and_then(|c| c.id.as_deref()).and_then(|id| list.withdrawn(id, &t.version)) {
                    bad += 1;
                    ui.step(Dot::Bad, &t.name, &format!("{} was withdrawn: {why}", t.version));
                }
            }
        }
        for error in look.errors.iter().filter(|e| !alive.errors.contains(e)) {
            ui.step(Dot::Care, "Error", &plain(error));
        }
    }
    if let Some(half) = shop.memory()?.points.iter().rev().find(|p| !p.whole && !p.undone) {
        bad += 1;
        ui.step(Dot::Bad, "Cut off", &format!("{} did not come to its end: blx shop undo {}", half.words, half.number));
    }
    if bad == 0 && alive.errors.is_empty() { Ok(json!({"good": true})) } else { Err("Something needs a look, see above.".into()) }
}

fn backup(ui: &mut Ui, shop: &Shop) -> Done {
    let look = shop.look()?;
    if !look.all.iter().any(|t| t.name == "BloxentBackups" && t.state == "on") {
        return Err("Backups are made by the extension Backups. Get it with: blx shop install backups".into());
    }
    ui.busy("Making a backup and reading it back");
    let done = shop.panel.artisan(&["bloxent:backup"], false).map_err(|e| of_shop(&e))?;
    if !done.ok {
        return Err(format!("The backup was not made. {}", done.reason()));
    }
    let text = plain(done.text().lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("done"));
    ui.step(Dot::Good, "Backup", &text);
    Ok(json!({"text": text}))
}

fn kit(ui: &mut Ui, wish: &Wish, shop: &Shop, name: Option<&str>) -> Done {
    let list = list(wish)?;
    let Some(name) = name else {
        for kit in &list.kits {
            ui.line(&format!("{:<12} {}", ui.cmd(&kit.id), ui.soft(&kit.description)));
        }
        return Ok(list.kits.iter().map(|k| json!({"id": k.id, "extensions": k.extensions, "panel": k.panel})).collect::<Vec<_>>().into());
    };
    let kit = list.kits.iter().find(|k| k.id == name).ok_or_else(|| format!("There is no kit {}. See them with: blx shop kit", plain(name)))?;
    let look = shop.look()?;
    let mut packs = Vec::new();
    for id in &kit.extensions {
        let entry = entry(&list, id)?;
        // What is there already stays as it is, also when it is paused.
        if !look.all.iter().any(|t| bare(&t.name) == bare(id) && !newer(&entry.version, &t.version)) {
            packs.push(from_list(&list, id)?);
        }
    }
    let done = if packs.is_empty() { json!({"done": []}) } else { put(ui, wish, shop, &format!("kit {}", kit.id), &packs)? };
    if kit.panel.is_empty() || wish.dry_run {
        return Ok(done);
    }
    let there = Panel::find(wish.panel.as_deref(), None).map_err(|e| format!("The shop is ready. The other half belongs into the panel: {e}"))?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    for id in kit.panel.iter().filter(|id| valid_id(id)) {
        if there.about(id).is_ok() {
            continue;
        }
        // The panel has its own way of installing, with its own restore points.
        let mut run = std::process::Command::new(&me);
        run.args(["install", id, "--yes"]);
        if let Some(panel) = &wish.panel {
            run.args(["--panel", panel]);
        }
        if let Some(d) = wish.directory.as_deref().filter(|d| d.ends_with("extensions.json")) {
            run.args(["--directory", d]);
        }
        ui.quiet();
        if !run.status().is_ok_and(|s| s.success()) {
            return Err(format!("The shop is ready, but {id} could not be installed in the panel. Afterwards: blx shop connect"));
        }
    }
    if kit.panel.iter().any(|id| id == "bridge") { connect(ui, wish, shop) } else { Ok(done) }
}

fn connect(ui: &mut Ui, wish: &Wish, shop: &Shop) -> Done {
    const CODE: &str = "require 'vendor/autoload.php'; $a = require 'bootstrap/app.php'; $a->make(Illuminate\\Contracts\\Console\\Kernel::class)->bootstrap(); if (! class_exists(Bridge\\Pair::class)) { exit(7); } Bridge\\Pair::code() || Bridge\\Pair::renew(); echo \"\\n\", Bridge\\Pair::code();";
    let look = shop.look()?;
    if !look.all.iter().any(|t| t.name == "BloxentBridge" && t.kind == "server") {
        return Err("The shop needs Bridge first: blx shop install bridge".into());
    }
    let there = Panel::find(wish.panel.as_deref(), None)?;
    ui.busy("Pairing the shop with the panel");
    // The code can make servers. It goes from one to the other and is shown nowhere.
    let said = there.sh("exec php -d display_errors=stderr -r \"$1\" </dev/null", &[CODE], &[], false)?;
    let text = said.text();
    let code = text.lines().last().map(str::trim).filter(|c| said.ok && c.starts_with("bridge1.")).ok_or("The panel needs Bridge first: blx install bridge")?;
    if wish.dry_run {
        ui.line("Both sides have Bridge and could be paired. Nothing was changed.");
        return Ok(json!({"dry_run": true}));
    }
    let _hold = shop.hold()?;
    let answer = shop.ask(&["pair"], code.as_bytes())?;
    if answer["good"].as_bool() == Some(true) {
        ui.step(Dot::Good, "Bridge", "the shop and the panel are one now");
        ui.line(&format!("Next, make a product in the shop and choose {} as its server.", plain(answer["name"].as_str().unwrap_or("Panel"))));
        Ok(json!({"connected": true}))
    } else {
        Err(format!("The two could not be joined, and nothing was changed. {}", store::ended(&plain(answer["why"].as_str().unwrap_or_default()))))
    }
}

fn history(ui: &mut Ui, shop: &Shop) -> Done {
    let points = shop.memory()?.points;
    for p in points.iter().rev() {
        let what = p.items.iter().map(|i| match (&i.was, &i.now) {
            (Some(a), Some(b)) => format!("{} {a} to {b}", i.name),
            (None, Some(b)) => format!("{} {b}", i.name),
            _ => format!("{} out", i.name),
        }).collect::<Vec<_>>().join(", ");
        ui.line(&format!("{:>3}  {}  {:<18} {}", p.number, when(p.time), p.words, ui.soft(&format!("{what}{}", if p.undone { ", undone" } else if p.whole { "" } else { ", cut off" }))));
    }
    if points.is_empty() {
        ui.line("Nothing was changed yet.");
    }
    serde_json::to_value(points).map_err(|e| e.to_string())
}

pub fn run(ui: &mut Ui, words: &[String], wish: &Wish) -> Done {
    let word = words.first().map_or("list", String::as_str);
    let rest = words.get(1..).unwrap_or_default();
    let one = || match rest {
        [one] => Ok(one.as_str()),
        [] => Err(format!("Which one? For example: blx shop {word} trials")),
        _ => Err("One at a time, please.".to_string()),
    };
    let at_most = || if rest.len() < 2 { Ok(rest.first().map(String::as_str)) } else { Err("One at a time, please.".to_string()) };
    let shop = || Shop::find(wish.place.as_deref());
    match word {
        "list" => shown(ui, wish, &shop()?),
        "search" => search(ui, wish, rest),
        "install" => {
            if rest.is_empty() {
                one()?;
            }
            ui.busy("Getting it");
            let packs = rest.iter().map(|typed| open(typed, wish)).collect::<Result<Vec<_>, _>>()?;
            let mut keys: Vec<String> = packs.iter().map(Pack::key).collect();
            keys.sort_unstable();
            if keys.windows(2).any(|two| two[0] == two[1]) {
                return Err("The same extension is named twice. Nothing was changed.".into());
            }
            put(ui, wish, &shop()?, &format!("install {}", packs.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(" ")), &packs)
        }
        "update" => {
            let only = at_most()?;
            update(ui, wish, &shop()?, only)
        }
        "on" | "off" | "remove" => {
            let typed = one()?;
            turn(ui, wish, &shop()?, word, typed)
        }
        "undo" => {
            let number = at_most()?;
            undo(ui, wish, &shop()?, number)
        }
        "history" => history(ui, &shop()?),
        "new" => new(ui, one()?),
        "pack" => pack(ui, one()?),
        "check" | "doctor" => check(ui, wish, &shop()?),
        "backup" if rest.is_empty() => backup(ui, &shop()?),
        "backup" => Err("A backup is brought back in the shop itself: php artisan bloxent:restore <file>".into()),
        "kit" => {
            let name = at_most()?;
            kit(ui, wish, &shop()?, name)
        }
        "connect" => connect(ui, wish, &shop()?),
        _ => Err(format!("blx shop does not know {}. See blx help", plain(word))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const CODE: &str = "<?php\nnamespace Paymenter\\Extensions\\Others\\BloxentEggs;\n#[ExtensionMeta(\n    name: 'Eggs',\n    version: '1.2.0',\n)]\nclass BloxentEggs extends Extension {}\n";

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn read(files: &[(&str, &str)]) -> Result<Pack, String> {
        Pack::read(&zipped(files), Came { id: None, github: None })
    }

    #[test]
    fn finds_the_extension_wherever_it_lies() {
        for base in ["", "BloxentEggs/", "eggs-1.2.0/BloxentEggs/", "something-else/"] {
            let pack = read(&[(&format!("{base}BloxentEggs.php"), CODE), (&format!("{base}lang/en/t.php"), "x"), ("README.md", "hello")]).unwrap();
            assert_eq!((pack.kind, pack.name.as_str(), pack.version.as_str()), ("other", "BloxentEggs", "1.2.0"), "{base}");
            assert!(pack.files.iter().any(|(p, _)| p == "lang/en/t.php"));
            assert_eq!(pack.files.iter().any(|(p, _)| p == "README.md"), base.is_empty());
        }
    }

    #[test]
    fn refuses_what_is_not_one() {
        assert!(Pack::read(b"no zip", Came { id: None, github: None }).is_err());
        assert!(read(&[("a.php", "<?php")]).is_err());
        assert!(read(&[("Other.php", CODE)]).is_err());
        let two = CODE.replace("BloxentEggs", "BloxentMilk");
        assert!(read(&[("a/BloxentEggs.php", CODE), ("b/BloxentMilk.php", &two)]).is_err());
        for bad in ["../x.php", "a/../../x", "/etc/x", "C:/x", "a//b"] {
            assert!(read(&[("BloxentEggs.php", CODE), (bad, "x")]).is_err(), "{bad}");
        }
    }

    #[test]
    fn packs_with_folders_first() {
        let tar = read(&[("BloxentEggs.php", CODE), ("lang/en/t.php", "x")]).unwrap().tar().unwrap();
        let names: Vec<String> = tar::Archive::new(tar.as_slice()).entries().unwrap().map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["BloxentEggs/", "BloxentEggs/lang/", "BloxentEggs/lang/en/", "BloxentEggs/BloxentEggs.php", "BloxentEggs/lang/en/t.php"]);
    }

    #[test]
    fn names_for_everything() {
        assert_eq!((spaced("MyNotes2Go", ' '), spaced("SEO", '-')), ("My Notes2 Go".into(), "SEO".into()));
    }

    #[test]
    fn many_words_for_the_same() {
        for typed in ["trials", "Trials", "paymenter-trials", "BloxentTrials"] {
            assert_eq!(bare(typed), "trials");
        }
        assert_eq!(bare("bloxent"), "bloxent");
    }

    #[test]
    fn worse_only_when_something_new_is_wrong() {
        let alive = |code: u16, errors: &[&str]| Alive { codes: BTreeMap::from([("/".to_string(), code)]), errors: errors.iter().map(|e| (*e).to_string()).collect() };
        assert!(worse(&alive(200, &[]), &alive(200, &[])).is_none());
        assert!(worse(&alive(500, &["a"]), &alive(500, &["a"])).is_none());
        assert!(worse(&alive(200, &["a"]), &alive(200, &["a", "b"])).is_some());
        assert!(worse(&alive(200, &[]), &alive(500, &[])).is_some());
        assert!(worse(&alive(200, &[]), &Alive::default()).is_some());
        assert!(worse(&Alive::default(), &Alive::default()).is_none());
    }
}
