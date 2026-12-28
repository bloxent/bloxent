//! Practice panels on this machine, for people who build. One is there without asking for a name; more get one.

use crate::panel::Panel;
use crate::store;
use crate::ui::{Dot, Ui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const PORT: u16 = 58300;
/// Enough for the panel with fifty extensions. The database and the cache have limits of their own beside it.
const MEMORY: &str = "1g";
const CPUS: &str = "2";
static NAME: OnceLock<String> = OnceLock::new();

/// What somebody said on the line. What they did not say stays as it was the last time.
#[derive(Default)]
pub struct Wish {
    pub port: Option<String>,
    pub memory: Option<String>,
    pub cpus: Option<String>,
    pub yes: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Setup {
    port: u16,
    memory: String,
    cpus: String,
}

/// With --name, before anything else is done.
pub fn call(name: &str) -> Result<(), String> {
    if !crate::package::valid_id(name) || name.len() > 30 {
        return Err("--name has small letters, digits and hyphens and starts with a letter, for example: blx lab --name second --port 58310".into());
    }
    let _ = NAME.set(name.into());
    Ok(())
}

fn name() -> Option<&'static str> {
    NAME.get().map(String::as_str)
}

fn project() -> String {
    name().map_or("byteprint-lab".into(), |name| format!("byteprint-lab-{name}"))
}

pub fn container() -> String {
    format!("{}-panel-1", project())
}

pub fn place() -> String {
    format!("docker:{}", container())
}

fn folder() -> PathBuf {
    let lab = store::home().join("lab");
    name().map_or(lab.clone(), |name| lab.join("more").join(name))
}

/// How it is written on the line, for what is said to do next.
fn line(words: &str) -> String {
    name().map_or(format!("blx {words}"), |name| format!("blx {words} --name {name}"))
}

impl Setup {
    fn read(wish: &Wish) -> Result<Self, String> {
        let old: Option<Setup> = std::fs::read(folder().join("setup.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if name().is_some() && old.is_none() && wish.port.is_none() {
            return Err(format!("A second practice panel needs a port of its own, for example: {} --port 58310", line("lab")));
        }
        let mut setup = old.unwrap_or(Setup { port: PORT, memory: MEMORY.into(), cpus: CPUS.into() });
        if let Some(port) = &wish.port {
            setup.port = port.parse().ok().filter(|p| *p >= 1024).ok_or("--port is a number from 1024 to 65535, for example: blx lab --port 58310")?;
        }
        if let Some(memory) = &wish.memory {
            setup.memory = size(memory).ok_or("--memory is what the panel may take at most, 512m or more, for example: blx lab --memory 2g")?;
        }
        if let Some(cpus) = &wish.cpus {
            setup.cpus = cpus.parse::<f64>().ok().filter(|n| (0.5..=64.0).contains(n)).map(|n| n.to_string()).ok_or("--cpus is how many processors it may use at most, for example: blx lab --cpus 1.5")?;
        }
        Ok(setup)
    }
}

/// 512m or 2g, as Docker takes it. Below 512 MB the panel does not start.
fn size(text: &str) -> Option<String> {
    let small = text.to_lowercase();
    let (number, unit) = small.trim_end_matches('b').split_at_checked(small.trim_end_matches('b').len().checked_sub(1)?)?;
    let megabytes = number.parse::<u32>().ok()?.checked_mul(match unit { "m" => 1, "g" => 1024, _ => return None })?;
    (512..=1_048_576).contains(&megabytes).then(|| format!("{number}{unit}"))
}

/// The password of the practice panel. Made once on this machine.
fn key() -> Result<String, String> {
    let place = folder().join("key");
    if let Some(key) = std::fs::read_to_string(&place).ok().filter(|k| !k.is_empty()) {
        return Ok(key);
    }
    // Its database only opens with the password it was made with.
    if there() {
        return Err(format!("There is a practice panel already, made with sudo or by another user, and its password is not in your folder. Use blx the way you did then, or remove that panel with everything in it: {}", line("lab remove")));
    }
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|e| format!("No password could be made: {e}."))?;
    let key = format!("Lab{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let more = folder().parent().map(PathBuf::from).unwrap_or_default();
    store::private_dir(&store::home()).and_then(|()| store::private_dir(&store::home().join("lab"))).and_then(|()| store::private_dir(&more)).and_then(|()| store::private_dir(&folder())).and_then(|()| store::write(&place, key.as_bytes())).map_err(|e| format!("{} cannot be written: {e}.", place.display()))?;
    Ok(key)
}

fn docker(words: &[&str], key: &str) -> Result<String, String> {
    let done = crate::panel::docker().args(words).env("LAB_KEY", key).output().map_err(|_| "A practice panel needs Docker, and Docker was not found on this machine.".to_string())?;
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().map(crate::package::plain).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>();
    if done.status.success() {
        return Ok(said(&done.stdout).join("\n"));
    }
    let lines = said(&done.stderr);
    if lines.iter().any(|l| l.contains("port is already allocated") || l.contains("address already in use") || l.contains("ports are not available")) {
        return Err(format!("Something on this machine uses that port already. Take another one: {} --port 58310", line("lab")));
    }
    Err(format!("The practice panel did not start.\n{}", lines[lines.len().saturating_sub(5)..].join("\n")))
}

/// Everything of it carries its name: containers, the network and what is stored.
fn parts(kind: &[&str]) -> Vec<String> {
    let label = format!("label=com.docker.compose.project={}", project());
    docker(&[kind, &["--filter", &label, "-q"]].concat(), "").map(|all| all.lines().map(String::from).collect()).unwrap_or_default()
}

fn there() -> bool {
    !parts(&["ps", "-a"]).is_empty() || !parts(&["volume", "ls"]).is_empty()
}

/// What blx itself kept about it. The folder of the first one also holds those of the others with their passwords, so only its own files go.
fn tidy(folder: &Path) {
    for file in ["key", "compose.yml", "seed.php", "setup.json"] {
        let _ = std::fs::remove_file(folder.join(file));
    }
    let _ = std::fs::remove_dir(folder);
}

/// Takes the panel away with all that is in it, and nothing else. It needs no password for that, so it also works when that one is lost.
fn remove(ui: &mut Ui, yes: bool) -> Result<Value, String> {
    docker(&["version", "--format", "ok"], "").map_err(|why| if why.starts_with("A practice") { why } else { "Docker does not answer, so nothing was removed. Start it first.".into() })?;
    if !there() {
        tidy(&folder());
        ui.line("There is no such practice panel, so there was nothing to remove.");
        return Ok(json!({"removed": false}));
    }
    ui.step(Dot::Care, "Remove", &format!("the practice panel {} with its database, its servers and what you installed in it. Your own folders stay", project()));
    if !yes && !ui.ask("Remove it for good?") {
        return Err(format!("Nothing was removed. To agree without a question: {} --yes", line("lab remove")));
    }
    ui.busy("Removing the practice panel");
    for (what, away) in [(vec!["ps", "-a"], vec!["rm", "-f"]), (vec!["volume", "ls"], vec!["volume", "rm"]), (vec!["network", "ls"], vec!["network", "rm"])] {
        let ids = parts(&what);
        if !ids.is_empty() {
            let words: Vec<&str> = away.into_iter().chain(ids.iter().map(String::as_str)).collect();
            docker(&words, "").map_err(|why| format!("Not all of it could be removed. {}", why.lines().last().unwrap_or_default()))?;
        }
    }
    ui.quiet();
    tidy(&folder());
    // The restore points of a panel that is gone lead nowhere, and a new one of that name would be taken for it.
    let _ = std::fs::remove_dir_all(store::home().join(format!("docker-{}", container())));
    ui.line("The practice panel is gone, with everything in it. The images stay in Docker, so a new one starts fast.");
    Ok(json!({"removed": true}))
}

pub fn run(ui: &mut Ui, word: Option<&str>, wish: &Wish) -> Result<Value, String> {
    match word {
        None | Some("stop") => {}
        Some("remove") => return remove(ui, wish.yes),
        Some(_) => return Err("There is blx lab, blx lab stop and blx lab remove.".into()),
    }
    let setup = Setup::read(wish)?;
    if word == Some("stop") && !there() {
        return Err(format!("There is no such practice panel. Start one: {}", line("lab")));
    }
    let key = key()?;
    let compose = folder().join("compose.yml");
    let bytes = serde_json::to_vec(&setup).map_err(|e| e.to_string())?;
    let text = [("${LAB_NAME}", project()), ("${LAB_PORT}", setup.port.to_string()), ("${LAB_MEMORY}", setup.memory.clone()), ("${LAB_CPUS}", setup.cpus.clone())].iter().fold(include_str!("../lab/compose.yml").to_string(), |text, (word, value)| text.replace(word, value));
    std::fs::write(&compose, text).and_then(|()| std::fs::write(folder().join("seed.php"), include_str!("../lab/seed.php"))).and_then(|()| std::fs::write(folder().join("setup.json"), bytes)).map_err(|e| format!("The practice panel cannot be prepared: {e}."))?;
    let file = compose.display().to_string();
    if word == Some("stop") {
        ui.busy("Stopping the practice panel");
        let done = docker(&["compose", "-p", &project(), "-f", &file, "stop"], &key);
        ui.quiet();
        done?;
        ui.line(&format!("The practice panel is stopped. Everything in it is kept. Start it again: {}", line("lab")));
        return Ok(json!({"running": false}));
    }
    let container = container();
    ui.busy("Starting a practice panel. The first time it is downloaded, which takes a few minutes");
    let started = docker(&["compose", "-p", &project(), "-f", &file, "up", "-d", "--wait"], &key).and_then(|_| {
        docker(&["exec", &container, "php", "artisan", "migrate", "--seed", "--force"], &key)?;
        // Fails when the user is already there, which is fine.
        let word = format!("--password={key}");
        let _ = docker(&["exec", &container, "php", "artisan", "p:user:make", "--email=lab@example.test", "--username=lab", "--name-first=Lab", "--name-last=Admin", &word, "--admin=1"], &key);
        docker(&["cp", &folder().join("seed.php").display().to_string(), &format!("{container}:/tmp/seed.php")], &key)?;
        docker(&["exec", &container, "php", "/tmp/seed.php"], &key)
    });
    ui.quiet();
    started?;
    let place = place();
    Panel::find(Some(&place), None)?;
    let address = format!("http://localhost:{}", setup.port);
    ui.step(Dot::Good, "Panel", &format!("{address}, only on this machine"));
    ui.step(Dot::Good, "Sign in", &format!("lab, password {key}"));
    ui.step(Dot::Off, "Limits", &format!("{} of memory and {} processors for the panel. Others: {} --memory 2g --cpus 1", setup.memory, setup.cpus, line("lab")));
    ui.line("");
    ui.line(&format!("Build on it: {}", ui.cmd(&line("dev --lab"))));
    ui.line(&ui.soft(&format!("Stop it with {}, remove it with {}. Its server is only for show, so the console and files stay empty.", line("lab stop"), line("lab remove"))));
    Ok(json!({"running": true, "address": address, "panel": place, "user": "lab"}))
}

/// `blx help lab`.
pub fn help() -> &'static str {
    "A panel to build on, on this machine and only for it. It needs Docker.\n
  blx lab                     Start it. The first time takes a few minutes, later some seconds
  blx lab stop                Stop it. Everything in it is kept
  blx lab remove              Take it away, with its database and everything in it. Asks first
  blx dev --lab               Work on an extension with it: installed again after every save\n
  --port <number>             Its address is http://localhost:<number>. Without a word 58300
  --memory <size>             What the panel may take at most: 512m or more. Without a word 1g
  --cpus <number>             How many processors it may use at most. Without a word 2
  --name <name>               A second one beside the first. It needs a port of its own, and its name
                              every time: blx lab --name second --port 58310, blx dev --lab --name second\n
What you say once is kept for the next start.\n"
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_docker_takes() {
        for (text, wanted) in [("1g", Some("1g")), ("2GB", Some("2g")), ("512m", Some("512m")), ("1536M", Some("1536m")), ("100m", None), ("g", None), ("", None), ("b", None), ("1t", None), ("-1g", None), ("1g; rm", None)] {
            assert_eq!(size(text).as_deref(), wanted, "{text}");
        }
    }

    #[test]
    fn the_file_for_docker_has_every_value() {
        let text = include_str!("../lab/compose.yml");
        for word in ["${LAB_NAME}", "${LAB_PORT}", "${LAB_MEMORY}", "${LAB_CPUS}", "${LAB_KEY}"] {
            assert!(text.contains(word), "{word}");
        }
    }

    #[test]
    fn what_is_kept_about_the_others_stays() {
        let lab = std::env::temp_dir().join(format!("byp-lab-{}", std::process::id()));
        let other = lab.join("more").join("second");
        std::fs::create_dir_all(&other).unwrap();
        for file in [lab.join("key"), other.join("key")] {
            std::fs::write(file, "x").unwrap();
        }
        tidy(&lab);
        assert!(!lab.join("key").exists() && other.join("key").exists());
        tidy(&other);
        assert!(!other.exists());
        std::fs::remove_dir_all(&lab).unwrap();
    }

    #[test]
    fn a_name_is_only_letters() {
        for bad in ["", "A", "a b", "../x", "a;b"] {
            assert!(call(bad).is_err(), "{bad}");
        }
    }
}
