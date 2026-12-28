//! Bloxent was called Byteprint until 0.6, and blx was byp. What people have from then goes on working; it is all in here.
//! What stays under its old name on purpose, and why, is in docs/old-names.md.

use std::borrow::Cow;
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};

/// A variable of blx: BLX_HOME, or BYP_HOME from before.
pub fn var_os(name: &str) -> Option<OsString> {
    std::env::var_os(format!("BLX_{name}")).or_else(|| std::env::var_os(format!("BYP_{name}")))
}

pub fn var(name: &str) -> Result<String, std::env::VarError> {
    var_os(name).ok_or(std::env::VarError::NotPresent)?.into_string().map_err(std::env::VarError::NotUnicode)
}

/// The name of a project on GitHub today. Only our own old name is another one now, compared as a whole.
pub fn project(name: &str) -> String {
    match name.split_once('/') {
        Some((owner, project)) if owner.eq_ignore_ascii_case("byteprinthq") => format!("bloxent/{}", if project.eq_ignore_ascii_case("byteprint") { "bloxent" } else { project }),
        _ => name.to_string(),
    }
}

/// An address somebody saved while it was the right one. Exactly ours, everything else stays as it was typed.
pub fn address(saved: &str) -> String {
    match saved {
        "https://raw.githubusercontent.com/byteprinthq/list/main/list.json" => crate::whole::LIST,
        "https://github.com/byteprinthq/byteprint/releases/latest/download" => "https://github.com/bloxent/bloxent/releases/latest/download",
        _ => saved,
    }
    .to_string()
}

/// The page of Bloxent in the panel is the extension `byteprint` there and stays it. People type and read `bloxent`.
const PAGE: &str = "bloxent";

/// The page is not called by its new name while something else has it: an extension of somebody else, or a container of the owner.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// What the panel looks like decides whether the new name of the page is free. Told by whoever read it.
pub fn taken(yes: bool) {
    TAKEN.store(yes, Ordering::Relaxed);
}

/// Whether somebody typed the page of Bloxent, by either name.
pub fn is_page(typed: &str) -> bool {
    typed == PAGE || typed == crate::admin::ID
}

/// The identifier behind what was typed. `known` says whether an extension really has it: then that one is meant.
pub fn id(typed: &str, known: impl Fn(&str) -> bool) -> String {
    if typed == PAGE && !known(PAGE) { crate::admin::ID.into() } else { typed.into() }
}

/// A name for a column.
pub fn short(id: &str) -> &str {
    if id == crate::admin::ID && !TAKEN.load(Ordering::Relaxed) { PAGE } else { id }
}

/// A line for people: the page has its new name in it. Only where the identifier stands as a word of its own. In a path, an address, a
/// command of the panel, a value of JSON or the name of a container, and between quotes, it stays what it is.
pub fn shown(text: &str) -> Cow<'_, str> {
    let old = crate::admin::ID;
    if TAKEN.load(Ordering::Relaxed) || !text.contains(old) || text.contains("artisan ") {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, _) in text.match_indices(old) {
        let (before, after) = (&text[..at], &text[at + old.len()..]);
        let painted = before.rfind('\x1b').is_some_and(|n| before[n + 1..].strip_prefix('[').and_then(|c| c.strip_suffix('m')).is_some_and(|c| c.chars().all(|c| c.is_ascii_digit() || c == ';')));
        let begins = painted || before.chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '"'));
        let ends = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || matches!(c, '\x1b' | ')' | '"'));
        let mut rest = after.chars();
        let next = rest.next();
        let ends = ends(next) || (matches!(next, Some('.' | ',' | ':' | ';' | '?' | '!')) && ends(rest.next()));
        if begins && ends && !(before.ends_with('"') && after.starts_with('"')) {
            out.push_str(&text[from..at]);
            out.push_str(PAGE);
            from = at + old.len();
        }
    }
    out.push_str(&text[from..]);
    out.into()
}

/// The endings of a package, the one of today first.
pub const PACKAGES: [&str; 3] = [".blx", ".byp", ".pteroext"];

/// The name of a package without its ending.
pub fn stem(file: &str) -> &str {
    PACKAGES.iter().find_map(|e| file.strip_suffix(e)).unwrap_or(file)
}

/// How it was called: byp 0.6 asks a new version for its name, and scripts do too.
pub fn me() -> &'static str {
    let called = std::env::args_os().next().unwrap_or_default();
    let name = std::path::Path::new(&called).file_name().unwrap_or_default().to_string_lossy().into_owned();
    if name.starts_with("byp") { "byp" } else { "blx" }
}

/// `byp self-update` of 0.6 puts this program where byp was. The first time it runs there it becomes blx, and byp a link to it.
/// Each step replaces one name at once, so a cut leaves a program that works, and the next start goes on.
#[cfg(unix)]
pub fn settle_in() {
    use std::os::unix::process::CommandExt;
    if !crate::panel::is_root() {
        return;
    }
    let Ok(byp) = std::env::current_exe() else { return };
    if byp.file_name().is_none_or(|n| n != "byp") || std::fs::symlink_metadata(&byp).map_or(true, |m| m.file_type().is_symlink()) {
        return;
    }
    let blx = byp.with_file_name("blx");
    if become_blx(&byp, &blx).is_none() {
        return;
    }
    eprintln!("byp is called blx now. byp goes on working too.");
    // It only comes back when it did not work, and then it goes on as it is.
    let _ = std::process::Command::new(&blx).args(std::env::args_os().skip(1)).exec();
}

#[cfg(not(unix))]
pub fn settle_in() {}

#[cfg(unix)]
fn become_blx(byp: &std::path::Path, blx: &std::path::Path) -> Option<()> {
    use std::os::unix::fs::symlink;
    if std::fs::symlink_metadata(blx).is_ok() {
        // Something is there. Only a blx that is at least this new may have the name byp too.
        let there = crate::renew::version_of(blx)?;
        if crate::directory::newer(env!("CARGO_PKG_VERSION"), &there) {
            return None;
        }
    } else {
        crate::store::replace(blx, &std::fs::read(byp).ok()?, 0o755).ok()?;
    }
    let link = byp.with_file_name("byp.link");
    let _ = std::fs::remove_file(&link);
    symlink("blx", &link).ok()?;
    std::fs::rename(&link, byp).ok()?;
    // Red Hat's sudo does not look into /usr/local/bin, so the install line made a second way.
    let far = std::path::Path::new("/usr/bin/byp");
    if std::fs::read_link(far).is_ok_and(|to| to == byp) && std::fs::symlink_metadata("/usr/bin/blx").is_err() {
        let _ = symlink(blx, "/usr/bin/blx");
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_old_name_is_another_one_now() {
        for (old, new) in [("byteprinthq/motd", "bloxent/motd"), ("Byteprinthq/Motd", "bloxent/Motd"), ("byteprinthq/byteprint", "bloxent/bloxent")] {
            assert_eq!(project(old), new);
        }
        for other in ["byteprinthq-x/eggs", "x-byteprinthq/eggs", "evil/byteprinthq", "evil/byteprint", "byteprinthq", "bloxent/motd", "zrzur/roost"] {
            assert_eq!(project(other), other);
        }
    }

    #[test]
    fn saved_addresses() {
        assert_eq!(address("https://raw.githubusercontent.com/byteprinthq/list/main/list.json"), crate::whole::LIST);
        for other in ["https://raw.githubusercontent.com/byteprinthq-x/list/main/list.json", "https://raw.githubusercontent.com/byteprinthq/list/other/list.json", "/srv/list.json", "https://example.com/byteprinthq/list.json"] {
            assert_eq!(address(other), other);
        }
    }

    #[test]
    fn the_page_goes_by_its_new_name() {
        assert_eq!([id("bloxent", |_| false), id("byteprint", |_| false), id("motd", |_| false)], ["byteprint", "byteprint", "motd"]);
        assert_eq!(id("bloxent", |id| id == "bloxent"), "bloxent");
        for (told, seen) in [
            ("byteprint", "bloxent"), ("blx undo byteprint", "blx undo bloxent"), ("Would turn off: motd, byteprint, eggs. Nothing", "Would turn off: motd, bloxent, eggs. Nothing"),
            ("byteprint: it fell", "bloxent: it fell"), ("Back to before: install byteprint.", "Back to before: install bloxent."), ("\u{1b}[1mbyteprint\u{1b}[0m", "\u{1b}[1mbloxent\u{1b}[0m"),
            ("(byteprint)", "(bloxent)"), ("\"install byteprint\" and byteprint", "\"install bloxent\" and bloxent"),
        ] {
            assert_eq!(shown(told), seen);
        }
        for same in ["/app/extensions/byteprint", "extensions/byteprint/x.php", "/panel/byteprint", "byteprint-node", "byteprint.working", "byteprint:note", "/var/lib/byteprint", "docker:byteprint",
            "{\"id\":\"byteprint\"}", "'byteprint'@'localhost'", "$byteprint", "github.com/byteprinthq", "php artisan p:extension:enable byteprint", "byteprint_checks", "my-byteprint"] {
            assert_eq!(shown(same), same);
        }
    }

    #[test]
    fn endings() {
        assert_eq!([stem("a-1.0.0.blx"), stem("a-1.0.0.byp"), stem("a.pteroext"), stem("a.zip")], ["a-1.0.0", "a-1.0.0", "a", "a.zip"]);
    }

    #[cfg(unix)]
    #[test]
    fn byp_becomes_a_link_to_blx() {
        let folder = std::env::temp_dir().join(format!("blx-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (byp, blx) = (folder.join("byp"), folder.join("blx"));
        std::fs::write(&byp, "program").unwrap();
        // Cut off before the link was made: a rest of it is no hindrance.
        symlink_rest(&folder);
        become_blx(&byp, &blx).unwrap();
        assert_eq!(std::fs::read_link(&byp).unwrap(), std::path::Path::new("blx"));
        assert_eq!(std::fs::read_to_string(&byp).unwrap(), "program");
        // Somebody else's program with that name stays, and byp stays what it is.
        std::fs::remove_file(&byp).unwrap();
        std::fs::write(&byp, "program").unwrap();
        std::fs::write(&blx, "of somebody else").unwrap();
        assert!(become_blx(&byp, &blx).is_none());
        assert_eq!(std::fs::read_to_string(&blx).unwrap(), "of somebody else");
        assert!(!std::fs::symlink_metadata(&byp).unwrap().file_type().is_symlink());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    fn symlink_rest(folder: &std::path::Path) {
        std::os::unix::fs::symlink("nowhere", folder.join("byp.link")).unwrap();
    }
}
