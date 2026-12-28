//! What a builder wants to hear before anybody installs it: mistakes that the panel would only show later, or never.
//! Asked by validate, build and package, never by an install: what is out there already goes on working.

use crate::package::{Files, Package, plain};
use regex_lite::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Debug)]
pub struct Found {
    /// These stop.
    pub wrong: Vec<String>,
    /// These are only said.
    pub hints: Vec<String>,
}

fn rule(text: &str) -> Regex {
    Regex::new(text).unwrap_or_else(|e| unreachable!("{text}: {e}"))
}

/// The panel compares versions as Composer does. This is what Composer can put in an order, without names of branches.
pub fn is_version(text: &str) -> bool {
    let text = text.split('+').next().unwrap_or_default();
    let end = r"[._-]?(?:(?:stable|beta|b|rc|alpha|a|patch|pl|p)(?:[.-]?\d+)*)?(?:[.-]?dev)?$";
    rule(&format!(r"(?i)^v?\d{{1,5}}(?:\.\d+){{0,3}}{end}")).is_match(text) || rule(&format!(r"(?i)^v?\d{{4}}(?:[.:-]?\d{{2}}){{1,6}}(?:[.:-]?\d{{1,3}}){{0,2}}{end}")).is_match(text)
}

/// The last part of a right: ext.my-extension.<this>.
pub fn is_right(text: &str) -> bool {
    text.len() <= 48 && text.starts_with(|c: char| c.is_ascii_lowercase()) && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The code alone: comments and texts are blanks, and every line stays where it was. What stands in them is no class and no `use`.
fn code(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let starts = |at: usize, word: &str| word.chars().enumerate().all(|(n, c)| all.get(at + n) == Some(&c));
    let blank = |out: &mut String, from: usize, to: usize| all[from..to.min(all.len())].iter().for_each(|c| out.push(if *c == '\n' { '\n' } else { ' ' }));
    let find = |from: usize, word: &str| (from..all.len()).find(|at| starts(*at, word));
    // Outside of <?php everything is a page.
    let (mut at, mut inside) = (0, false);
    while at < all.len() {
        if !inside {
            let end = find(at, "<?").unwrap_or(all.len());
            blank(&mut out, at, end);
            at = end + if starts(end, "<?php") { 5 } else if starts(end, "<?=") { 3 } else { 2 };
            blank(&mut out, end, at);
            // What comes first in a file stands as if after a semicolon.
            if end < all.len() {
                out.pop();
                out.push(';');
            }
            inside = true;
            continue;
        }
        let c = all[at];
        let end = if starts(at, "?>") {
            inside = false;
            at + 2
        } else if starts(at, "/*") {
            find(at + 2, "*/").map_or(all.len(), |end| end + 2)
        } else if starts(at, "//") || (c == '#' && all.get(at + 1) != Some(&'[')) {
            (at..all.len()).find(|n| all[*n] == '\n' || starts(*n, "?>")).unwrap_or(all.len())
        } else if matches!(c, '\'' | '"' | '`') {
            let mut n = at + 1;
            while n < all.len() && all[n] != c {
                n += if all[n] == '\\' { 2 } else { 1 };
            }
            n + 1
        } else if starts(at, "<<<") {
            let name: String = all[at + 3..].iter().skip_while(|c| matches!(c, ' ' | '\t' | '\'' | '"')).take_while(|c| c.is_alphanumeric() || **c == '_').collect();
            // Its end is its name at the beginning of a line, perhaps pushed in.
            let mut n = at + 3;
            loop {
                let Some(line) = find(n, "\n").filter(|_| !name.is_empty()) else { break if name.is_empty() { at + 3 } else { all.len() } };
                let first = (line + 1..all.len()).find(|n| !matches!(all[*n], ' ' | '\t')).unwrap_or(all.len());
                let after = first + name.chars().count();
                if starts(first, &name) && all.get(after).is_none_or(|c| !c.is_alphanumeric() && *c != '_') {
                    break after;
                }
                n = line + 1;
            }
        } else {
            out.push(c);
            at += 1;
            continue;
        };
        blank(&mut out, at, end);
        at = end;
    }
    out
}

/// Every class of the package with the file it is in. The spelling counts: on Linux App.php and app.php are two files.
fn classes(files: &Files) -> BTreeMap<String, String> {
    let named = rule(r"(?:^|[;{}\]])\s*(?:namespace\s+([\w\\]+)\s*[;{]|(?:(?:final|abstract|readonly)\s+)*(?:class|interface|trait|enum)\s+(\w+))");
    let mut all = BTreeMap::new();
    for (path, bytes) in files.iter().filter(|(path, _)| path.ends_with(".php") && !path.ends_with(".blade.php")) {
        let (code, mut before, mut at) = (code(&String::from_utf8_lossy(bytes)), String::new(), 0);
        while let Some(c) = named.captures_at(&code, at) {
            if let Some(space) = c.get(1) {
                before = format!("{}\\", space.as_str());
            } else if let Some(name) = c.get(2) {
                all.insert(format!("{before}{}", name.as_str()), path.clone());
            }
            // The sign that ends one is the one before the next.
            let end = c.get(0).map_or(code.len(), |m| m.end());
            at = if c.get(1).is_some() { end - 1 } else { end };
        }
    }
    all
}

/// Where the panel looks for a class: the first name in `autoload` it begins with, and then the rest as folders.
fn place(autoload: &[(String, String)], class: &str) -> Option<String> {
    let (space, folder) = autoload.iter().filter(|(space, _)| class.starts_with(space.as_str())).max_by_key(|(space, _)| space.len())?;
    Some(format!("{}{}.php", if folder.is_empty() { String::new() } else { format!("{}/", folder.trim_matches('/')) }, class[space.len()..].replace('\\', "/")))
}

/// Classes named by `use` at the top of a file, with their line.
fn uses(code: &str) -> Vec<(usize, String)> {
    let (one, many) = (rule(r"(?:^|;)\s*use\s+\\?([A-Za-z_][\w\\]*)(?:\s+as\s+\w+)?\s*;"), rule(r"(?:^|;)\s*use\s+\\?([A-Za-z_][\w\\]*)\\\{([^}]*)\}\s*;"));
    let mut found = Vec::new();
    for (n, line) in code.lines().enumerate() {
        if let Some(c) = many.captures(line) {
            found.extend(c[2].split(',').map(str::trim).filter(|w| !w.is_empty() && !w.starts_with("function ") && !w.starts_with("const ")).map(|w| (n + 1, format!("{}\\{}", &c[1], w.split_whitespace().next().unwrap_or_default()))));
        } else if let Some(c) = one.captures(line) {
            found.push((n + 1, c[1].to_string()));
        }
    }
    found
}

pub fn find(package: &Package) -> Found {
    let mut found = Found::default();
    let m = &package.manifest;
    if !is_version(&m.version) {
        found.wrong.push(format!("The version {} is no number the panel can compare. Write one such as 1.0.0", plain(&m.version)));
    }
    let about: Value = package.files.get("extension.json").and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
    for screen in about["ui"]["screens"].as_array().into_iter().flatten() {
        for right in screen["permission"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let own = right.strip_prefix(&format!("ext.{}.", m.id));
            let good = own.map_or_else(|| !right.starts_with("ext.") && right.contains('.') && right.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_*".contains(c)), is_right);
            if !good {
                found.wrong.push(format!("The page {} asks for the right \"{}\", and a right is never written like that. It is ext.{}.edit, or one of the panel such as file.read", plain(screen["path"].as_str().unwrap_or_default()), plain(right), m.id));
            }
        }
    }
    let dated = rule(r"^\d{4}_\d{2}_\d{2}_\d{6}_\w+\.php$");
    for file in package.files.keys().filter_map(|k| k.strip_prefix("database/migrations/")).filter(|f| f.ends_with(".php") && !dated.is_match(f)) {
        found.hints.push(format!("the migration {} has no date in its name. The panel runs each name once, whoever it belongs to, so one of another extension with the same name would keep yours from running. Name it like 2026_12_27_120000_create_{}_table.php. If people have it already, leave its name and do so with the next one", plain(file), m.id.replace('-', "_")));
    }
    let autoload: Vec<(String, String)> = about["autoload"].as_object().into_iter().flatten().filter_map(|(space, folder)| Some((space.trim_start_matches('\\').to_string(), folder.as_str()?.trim_start_matches("./").to_string()))).collect();
    let classes = classes(&package.files);
    if let Some(provider) = about["provider"].as_str().map(|p| p.trim_start_matches('\\')).filter(|p| !p.is_empty()) {
        let wanted = place(&autoload, provider);
        match (classes.get(provider), &wanted) {
            (_, None) => found.wrong.push(format!("extension.json names the class {} under provider, and autoload does not say in which folder it is", plain(provider))),
            (None, Some(file)) if package.files.contains_key(file) => found.wrong.push(format!("{} has no class {}, which extension.json names under provider", plain(file), plain(provider))),
            (None, Some(file)) => found.wrong.push(format!("The class {} is missing, which extension.json names under provider. The panel looks for it in {}", plain(provider), plain(file))),
            (Some(here), Some(file)) if here != file => found.wrong.push(format!("The class {} is in {}, and the panel looks for it in {}. Small and capital letters count", plain(provider), plain(here), plain(file))),
            _ => {}
        }
    }
    let spaces: BTreeSet<&str> = classes.keys().filter_map(|c| c.rsplit_once('\\').map(|(space, _)| space)).collect();
    for (path, bytes) in package.files.iter().filter(|(path, _)| crate::php::is_php(path)) {
        let code = code(&String::from_utf8_lossy(bytes));
        for (line, name) in uses(&code) {
            // Only its own names: about those of others only the panel can say something.
            if !autoload.iter().any(|(space, _)| name.starts_with(space.as_str())) || classes.contains_key(&name) || spaces.iter().any(|s| *s == name || s.starts_with(&format!("{name}\\"))) {
                continue;
            }
            // The runtime of conf.yml has a second name, see conf.rs.
            if name.strip_prefix("Bloxent\\Runtime\\").is_some_and(|rest| classes.contains_key(&format!("Byteprint\\Runtime\\{rest}"))) {
                continue;
            }
            // Asked for before it is used.
            let short = name.rsplit('\\').next().unwrap_or_default();
            if code.contains(&format!("_exists({short}::")) || code.contains(&format!("_exists(\\{name}::")) {
                continue;
            }
            found.wrong.push(format!("{}, line {line}: there is no class {}. The panel looks for it in {}", plain(path), plain(&name), plain(&place(&autoload, &name).unwrap_or_default())));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(files: &[(&str, &str)]) -> Package {
        let files: Files = files.iter().map(|(path, text)| ((*path).to_string(), text.as_bytes().to_vec())).collect();
        Package { manifest: crate::package::parse_manifest(&files["extension.json"]).unwrap(), files, archive: Vec::new() }
    }

    #[test]
    fn versions_the_panel_can_compare() {
        for good in ["1.0.0", "1.0", "2", "v1.2.3", "1.2.3.4", "1.0.0-beta.2", "1.0.0-rc1", "1.0.0RC1", "2026.12.27", "20261227", "1.0.0+build.5", "1.0.0-dev", "1.0.0-p1"] {
            assert!(is_version(good), "{good}");
        }
        for bad in ["one", "", "1.0.0.0.0", "1.x", "dev-main", "1,0", "1.0.0-foo", "latest", "1.0.0_x"] {
            assert!(!is_version(bad), "{bad}");
        }
    }

    #[test]
    fn rights_have_a_form() {
        assert!(is_right("edit") && is_right("edit-things2"));
        for bad in ["Edit Things", "", "2x", "edit_things", "a.b"] {
            assert!(!is_right(bad), "{bad}");
        }
        let with = |right: &str| find(&package(&[("extension.json", &format!(r#"{{"id":"a","name":"A","version":"1.0.0","ui":{{"screens":[{{"path":"p","permission":["{right}"]}}]}}}}"#))])).wrong.len();
        assert_eq!([with("ext.a.edit"), with("file.read"), with("Edit Things"), with("ext.a.Edit"), with("ext.b.edit")], [0, 0, 1, 1, 1]);
    }

    #[test]
    fn a_class_that_is_not_there_is_named() {
        let about = r#"{"id":"a","name":"A","version":"1.0.0","provider":"\\Shop\\ShopProvider","autoload":{"Shop\\":"src/"}}"#;
        let provider = "<?php\nnamespace Shop;\nuse Shop\\Api\\Basket;\nuse Shop\\{Till, Api as Doors};\nuse Pterodactyl\\Models\\Server;\nfinal class ShopProvider {}\n";
        let whole = [("extension.json", about), ("src/ShopProvider.php", provider), ("src/Api/Basket.php", "<?php\nnamespace Shop\\Api;\nclass Basket {}"), ("src/Till.php", "<?php namespace Shop;\nenum Till {}")];
        assert_eq!(find(&package(&whole)).wrong, Vec::<String>::new());
        let less = find(&package(&whole[..3])).wrong;
        assert!(less.len() == 1 && less[0].starts_with("src/ShopProvider.php, line 4: there is no class Shop\\Till") && less[0].ends_with("src/Till.php"), "{less:?}");
        assert!(find(&package(&whole[..1])).wrong[0].contains("is missing") );
        assert!(find(&package(&[whole[0], ("src/shopprovider.php", provider), whole[2], whole[3]])).wrong[0].contains("capital letters"));
        assert!(find(&package(&[whole[0], ("src/ShopProvider.php", "<?php\nnamespace Shop;\nclass Other {}")])).wrong[0].contains("has no class"));
    }

    #[test]
    fn the_runtime_is_known_by_both_names() {
        let about = r#"{"id":"a","name":"A","version":"1.0.0","autoload":{"Byteprint\\Runtime\\a\\":"byteprint/","Bloxent\\Runtime\\a\\":"byteprint/","My\\":"app/"}}"#;
        let library = ("byteprint/Library.php", "<?php\nnamespace Byteprint\\Runtime\\a;\nclass Library {}\n");
        let wrong = |class: &str| find(&package(&[("extension.json", about), library, ("app/One.php", &format!("<?php\nnamespace My;\nuse {class};\nclass One {{}}\n"))])).wrong;
        assert_eq!([wrong("Bloxent\\Runtime\\a\\Library"), wrong("Byteprint\\Runtime\\a\\Library")], [Vec::<String>::new(), Vec::new()]);
        assert!(wrong("Bloxent\\Runtime\\a\\Libary")[0].contains("there is no class"));
    }

    #[test]
    fn whatever_way_it_is_written_a_class_is_found() {
        let about = r#"{"id":"a","name":"A","version":"1.0.0","provider":"Shop\\ShopProvider","autoload":{"Shop\\":"src/"}}"#;
        let provider = "<?php\nnamespace Shop;\nuse Shop\\Basket;\nclass ShopProvider {}\n";
        let wrong = |provider: &str, basket: &str| find(&package(&[("extension.json", about), ("src/ShopProvider.php", provider), ("src/Basket.php", basket)])).wrong;
        for basket in ["<?php namespace Shop; class Basket {}", "<?php\nnamespace Shop;\n#[\\AllowDynamicProperties] final class Basket {}", "<?php declare(strict_types=1); namespace Shop;\nclass Basket {}",
            "<?php\nnamespace Shop { interface A {} readonly class Basket {} }", "<?php\n/* one */ namespace Shop;\n/** two */ abstract class Basket {}", "<?php\r\nnamespace Shop;\r\n\r\nenum Basket: string {}"] {
            assert_eq!(wrong(provider, basket), Vec::<String>::new(), "{basket}");
        }
        // Only a text or a comment that looks like one.
        let good = "<?php namespace Shop; class Basket {}";
        for more in ["/*\nuse Shop\\Old;\n*/", "const A = <<<PHP\nuse Shop\\Made;\nPHP;", "const A = <<<'X'\n  it's\nuse Shop\\Made;\n  X;", "const A = 'it\\'s\nuse Shop\\Made;\n';", "?>\nuse Shop\\Page;\n<?php"] {
            assert_eq!(wrong(&format!("{provider}{more}\n"), good), Vec::<String>::new(), "{more}");
        }
        // And one that only stands in a comment is none.
        assert!(wrong(provider, "<?php\nnamespace Shop;\n// class Basket {}\n/*\nclass Basket {}\n*/\n")[0].contains("line 3: there is no class Shop\\Basket"));
        assert!(wrong("<?php namespace Shop; use Shop\\Gone; class ShopProvider {}", good)[0].contains("Shop\\Gone"));
    }

    #[test]
    fn a_migration_without_a_date_is_a_hint() {
        let found = find(&package(&[("extension.json", r#"{"id":"a","name":"A","version":"1.0.0"}"#), ("database/migrations/create.php", ""), ("database/migrations/2026_01_02_030405_make_a.php", "")]));
        assert!(found.wrong.is_empty() && found.hints.len() == 1 && found.hints[0].contains("create.php"));
    }
}
