//! `blx sdk`: what the panel gives an extension, read out of its own kit. Nothing is written down twice, so nothing here can be out of date.

use crate::package::plain;
use crate::project;
use crate::ui::Ui;
use regex_lite::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

type Texts = BTreeMap<String, String>;

/// Every file with types in the kit, by its path below package/.
pub fn types() -> Texts {
    let mut all = Texts::new();
    let mut kit = tar::Archive::new(flate2::read::GzDecoder::new(project::SDK));
    for mut entry in kit.entries().into_iter().flatten().flatten() {
        let Some(path) = entry.path().ok().and_then(|p| p.to_str().and_then(|p| p.strip_prefix("package/")).map(String::from)) else { continue };
        if path == "package.json" || path.ends_with(".d.ts") {
            let mut text = String::new();
            if entry.read_to_string(&mut text).is_ok() {
                all.insert(path, text);
            }
        }
    }
    all
}

/// Where a name really is: its file, what it is called there, and whether it is only a type.
#[derive(Clone)]
struct Place {
    file: String,
    name: String,
    kind: bool,
}

fn rule(text: &str) -> Regex {
    Regex::new(text).unwrap_or_else(|e| unreachable!("{text}: {e}"))
}

fn beside(file: &str, to: &str) -> String {
    let mut at: Vec<&str> = file.split('/').collect();
    at.pop();
    for part in to.split('/') {
        match part {
            "." => {}
            ".." => drop(at.pop()),
            part => at.push(part),
        }
    }
    let path = at.join("/");
    path.strip_suffix(".js").map_or(path.clone(), |p| format!("{p}.d.ts"))
}

/// `a, b as c, type D` as pairs of the name inside and the one outside.
fn names(list: &str) -> Vec<(String, String, bool)> {
    list.split(',').map(str::trim).filter(|w| !w.is_empty()).map(|one| {
        let (kind, one) = one.strip_prefix("type ").map_or((false, one), |rest| (true, rest));
        let (inside, outside) = one.split_once(" as ").unwrap_or((one, one));
        (inside.trim().to_string(), outside.trim().to_string(), kind)
    }).collect()
}

fn exports(texts: &Texts, file: &str, seen: &mut BTreeSet<String>) -> BTreeMap<String, Place> {
    let mut all = BTreeMap::new();
    let Some(text) = texts.get(file).filter(|_| seen.insert(file.into())) else { return all };
    for c in rule(r#"(?m)^export (type )?\{([^}]*)\}(?: from ['"]([^'"]+)['"])?;"#).captures_iter(text) {
        for (inside, outside, kind) in names(&c[2]) {
            let (mut place, kind) = (Place { file: file.into(), name: inside.clone(), kind }, kind || c.get(1).is_some());
            match c.get(3) {
                Some(from) if !from.as_str().starts_with('.') => {}
                Some(from) => place = found(texts, &beside(file, from.as_str()), &inside, 0),
                // Taken in from elsewhere and handed on.
                None => for i in rule(r#"(?m)^import (?:type )?\{([^}]*)\} from ['"](\.[^'"]+)['"];"#).captures_iter(text) {
                    if let Some((real, ..)) = names(&i[1]).into_iter().find(|(_, here, _)| *here == inside) {
                        place = found(texts, &beside(file, &i[2]), &real, 0);
                    }
                },
            }
            all.insert(outside, Place { kind, ..place });
        }
    }
    for c in rule(r"(?m)^export (?:declare )?(?:abstract )?(function|const|class|interface|type|enum|let) (\w+)").captures_iter(text) {
        all.insert(c[2].to_string(), Place { file: file.into(), name: c[2].to_string(), kind: matches!(&c[1], "interface" | "type") });
    }
    for c in rule(r#"(?m)^export (type )?\* from ['"](\.[^'"]+)['"];"#).captures_iter(text) {
        for (name, place) in exports(texts, &beside(file, &c[2]), seen) {
            all.entry(name).or_insert(Place { kind: place.kind || c.get(1).is_some(), ..place });
        }
    }
    all
}

/// Follows a name through the files that only hand it on.
fn found(texts: &Texts, file: &str, name: &str, deep: u8) -> Place {
    let here = Place { file: file.into(), name: name.into(), kind: false };
    let Some(text) = texts.get(file).filter(|_| deep < 6) else { return here };
    if name == "default" {
        return rule(r"(?m)^export default (?:function |class )?(\w+)\b").captures(text).map_or(here.clone(), |c| Place { name: c[1].to_string(), ..here });
    }
    for c in rule(r#"(?m)^export (?:type )?\{([^}]*)\} from ['"](\.[^'"]+)['"];"#).captures_iter(text) {
        if let Some((inside, ..)) = names(&c[1]).into_iter().find(|(_, outside, _)| outside == name) {
            return found(texts, &beside(file, &c[2]), &inside, deep + 1);
        }
    }
    if declared(text, name).is_some() {
        return here;
    }
    for c in rule(r#"(?m)^import (?:type )?\{([^}]*)\} from ['"](\.[^'"]+)['"];"#).captures_iter(text) {
        if let Some((real, ..)) = names(&c[1]).into_iter().find(|(_, inside, _)| inside == name) {
            return found(texts, &beside(file, &c[2]), &real, deep + 1);
        }
    }
    let on = rule(r#"(?m)^export (?:type )?\* from ['"](\.[^'"]+)['"];"#);
    on.captures_iter(text).map(|c| found(texts, &beside(file, &c[1]), name, deep + 1)).find(|place| texts.get(&place.file).is_some_and(|t| declared(t, &place.name).is_some())).unwrap_or(here)
}

/// Where the line begins that says what a name is. The second answer is true for the later ones of `const a: A, b: B;`.
fn declared(text: &str, name: &str) -> Option<(usize, bool)> {
    let first = rule(&format!(r"(?m)^(?:export )?(?:default )?(?:declare )?(?:abstract )?(?:function|const|class|interface|type|enum|let) {name}\b")).find(text).map(|m| (m.start(), false));
    first.or_else(|| rule(&format!(r"(?m)^export declare const .*?, ({name}): ")).captures(text).and_then(|c| c.get(1)).map(|m| (m.start(), true)))
}

/// The words of the kit about one name: its comment and its type.
fn words(texts: &Texts, place: &Place) -> Option<String> {
    let text = texts.get(&place.file)?;
    let Some((start, later)) = declared(text, &place.name) else {
        // Something of another package that the panel only hands on.
        return rule(&format!(r"(?m)^export \{{[^}}]*\b{}\b[^}}]*\}} from '[^.][^']*';", place.name)).find(text).map(|m| m.as_str().to_string());
    };
    let mut deep = 0i32;
    let rest = &text[start..];
    let mut end = rest.len();
    let mut before = ' ';
    for (at, c) in rest.char_indices() {
        match c {
            '{' | '(' | '[' => deep += 1,
            '}' | ')' | ']' => {
                deep -= 1;
                // An interface or a class ends with its bracket, everything else with a semicolon.
                if deep == 0 && c == '}' && rest[at + 1..].starts_with(['\n', '\r']) {
                    end = at + 1;
                    break;
                }
            }
            ',' if deep == 0 && later => {
                end = at;
                break;
            }
            ';' if deep == 0 && before != '\\' => {
                end = at + 1;
                break;
            }
            _ => {}
        }
        before = c;
    }
    let above = text[..start].trim_end();
    let note = above.ends_with("*/").then(|| above.rfind("/**").map(|from| above[from..].to_string())).flatten().map_or(String::new(), |note| note + "\n");
    Some(note + rest[..end].trim_start_matches("export ").trim_start_matches("default ").trim_start_matches("declare "))
}

/// The types in the same file that the words of a name speak of, and that nobody can take in by themselves.
fn nearby(texts: &Texts, place: &Place, said: &str) -> Vec<String> {
    let Some(text) = texts.get(&place.file) else { return Vec::new() };
    let mut names: Vec<String> = rule(r"\b[A-Z]\w+\b").find_iter(said).map(|m| m.as_str().to_string()).filter(|n| *n != place.name).collect();
    names.dedup();
    let mut done = BTreeSet::new();
    names.into_iter().filter(|name| done.insert(name.clone()) && rule(&format!(r"(?m)^(?:declare )?(?:interface|type) {name}\b")).is_match(text))
        .take(5).filter_map(|name| words(texts, &Place { name, ..place.clone() })).collect()
}

/// The first sentence of the comment, without its stars.
fn about(words: &str) -> String {
    let note = words.strip_prefix("/**").and_then(|w| w.split_once("*/")).map_or(String::new(), |(note, _)| note.lines().map(|l| l.trim().trim_start_matches('*').trim()).collect::<Vec<_>>().join(" "));
    let note = note.trim();
    note.split_once(". ").map_or(note, |(first, _)| first).trim_end_matches('.').to_string()
}

const PLACES: &[(&str, &str, &str)] = &[
    ("@pterodactyl/sdk", "types/index.d.ts", "Parts, hooks and helpers for your pages"),
    ("@pterodactyl/sdk/api", "types/api.d.ts", "The way to the panel's API"),
    ("@pterodactyl/sdk/theme", "types/theme.d.ts", "Only for themes"),
];

pub fn run(ui: &Ui, word: Option<&str>) -> Result<Value, String> {
    let texts = types();
    let word = word.unwrap_or_default().trim();
    let small = word.to_lowercase();
    let mut found = Vec::new();
    let every: Vec<BTreeMap<String, Place>> = PLACES.iter().map(|(_, file, _)| exports(&texts, file, &mut BTreeSet::new())).collect();
    // Said exactly: then only that one, with what belongs to it.
    let exact = every.iter().any(|all| all.contains_key(word));
    for ((module, _, title), all) in PLACES.iter().zip(&every) {
        let mut fits: Vec<(&String, &Place)> = all.iter().filter(|(name, _)| name.to_lowercase().contains(&small)).collect();
        if exact {
            fits.retain(|(name, _)| *name == word || **name == format!("{word}Props"));
        }
        // The names of the API and of themes are many, so without a word they are only counted.
        if word.is_empty() && *module != "@pterodactyl/sdk" {
            ui.line(&format!("{} {}", ui.bold(module), ui.soft(&format!("{title}: {} names. blx sdk <word> looks there too", all.len()))));
            continue;
        }
        found.extend(fits.into_iter().map(|(name, place)| (*module, name.clone(), place.clone())));
    }
    if found.is_empty() {
        return Err(format!("The panel has nothing called {} for extensions. See everything: blx sdk", plain(word)));
    }
    let whole = !word.is_empty() && found.len() <= 4;
    let mut module = "";
    let mut data = Vec::new();
    for (from, name, place) in &found {
        if module != *from {
            ui.line("");
            ui.line(&ui.bold(from));
            module = from;
        }
        let kind = if place.kind { "type" } else if name.starts_with("use") && name.chars().nth(3).is_some_and(char::is_uppercase) { "hook" } else if name.starts_with(char::is_uppercase) { "part" } else { "helper" };
        let text = words(&texts, place).unwrap_or_default();
        if whole {
            ui.line(&format!("  {}", ui.cmd(&format!("import {}{{ {name} }} from '{from}';", if place.kind { "type " } else { "" }))));
            text.lines().take(80).for_each(|line| ui.line(&format!("  {}", plain(line))));
            // Types it is made of that have no name outside.
            for inner in nearby(&texts, place, &text) {
                inner.lines().take(40).for_each(|line| ui.line(&format!("  {}", plain(line))));
            }
            ui.line("");
        } else if !word.is_empty() || !place.kind {
            ui.line(&format!("  {} {} {}", ui.cmd(&format!("{name:<32}")), ui.soft(&format!("{kind:<6}")), ui.soft(&plain(&about(&text)))));
        }
        data.push(json!({"name": name, "module": from, "kind": kind, "about": about(&text), "type": text}));
    }
    if !whole {
        ui.line("");
        ui.line(&format!("One of them with its types: {}", ui.cmd("blx sdk Card")));
    }
    Ok(json!({"found": data}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_its_words() {
        let texts = types();
        for (module, file, _) in PLACES {
            let all = exports(&texts, file, &mut BTreeSet::new());
            assert!(all.len() > 10, "{module} {}", all.len());
            let silent: Vec<&String> = all.iter().filter(|(_, place)| words(&texts, place).is_none()).map(|(name, _)| name).collect();
            assert!(silent.is_empty(), "{module}: {silent:?}");
        }
    }

    #[test]
    fn known_ones_are_found() {
        let texts = types();
        let all = exports(&texts, PLACES[0].1, &mut BTreeSet::new());
        for name in ["Card", "Button", "Dialog", "http", "useCurrentServer", "useExtensionTranslation", "definePterodactylExtension", "bytesToString", "ServerContentBlock"] {
            assert!(all.contains_key(name), "{name}");
        }
        assert!(words(&texts, &all["useExtensionTranslation"]).unwrap().contains("group?: string"));
        assert!(about(&words(&texts, &all["useExtensionTranslation"]).unwrap()).starts_with("resources/lang"));
        assert!(all["ExtensionTranslation"].kind);
    }
}
