//! PHP files are read by PHP itself before anything is installed. A slip in one of them stops there, with its file and line.
//! The builder needs no PHP for it: the practice panel or an image of the panel in Docker does it too.

use crate::package::{Files, plain};
use crate::panel::docker;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

/// Gets every file, answers with the slips. The first look finds what no PHP can read, the second what only shows when it is compiled. It only
/// reads: nothing of a file is ever run. A large one is left to the second look, because the first takes a hundred times its size in memory.
const LOOK: &str = r#"
$in = json_decode(stream_get_contents(STDIN), true); $dir = sys_get_temp_dir().'/byp-php-'.bin2hex(random_bytes(6)); mkdir($dir, 0700);
$names = []; $bad = []; $left = [];
foreach ($in as [$path, $code]) { $f = $dir.'/'.count($names).'.php'; file_put_contents($f, base64_decode($code)); $names[$f] = $path; }
foreach ($names as $f => $path) { if (filesize($f) > 300000) continue; try { token_get_all(file_get_contents($f), TOKEN_PARSE); } catch (Throwable $e) { $bad[$path] = [$e->getLine(), $e->getMessage()]; } }
$ask = function (array $files) { $run = proc_open([PHP_BINARY, '-n', '-d', 'memory_limit=-1', '-d', 'display_errors=1', '-l', ...$files], [1 => ['pipe', 'w'], 2 => ['redirect', 1]], $pipes); return $run ? [(string) stream_get_contents($pipes[1]), proc_close($run)] : ['', 0]; };
if (function_exists('proc_open')) foreach (array_chunk(array_keys(array_filter($names, fn ($path) => ! isset($bad[$path]))), 100) as $some) {
  [$said, $code] = $ask($some); if ($code === 0) continue;
  foreach ($some as $f) if (! str_contains($said, "No syntax errors detected in $f\n")) { [$one, $code] = $ask([$f]); if ($code === 0) continue;
    if (preg_match('/error:\s+(.*) in '.preg_quote($f, '/').' on line (\d+)/', $one, $m)) $bad[$names[$f]] = [(int) $m[2], strtr($m[1], $names)]; else $left[] = $names[$f]; }
}
array_map('unlink', array_keys($names)); rmdir($dir);
echo "\n", json_encode(['php' => PHP_VERSION, 'bad' => array_map(fn ($path) => [$path, ...$bad[$path]], array_keys($bad)), 'left' => $left], JSON_INVALID_UTF8_SUBSTITUTE);
"#;

/// The oldest PHP a v2 panel runs with. An older one stumbles over what is fine there.
const OLDEST: (u32, u32) = (8, 3);

pub enum Seen {
    /// Read by this PHP, except these: it ended before it could say anything about them, mostly for want of memory.
    Fine(String, Vec<String>),
    /// Each: the file, its line and what PHP said about it.
    Slips(Vec<(String, u64, String)>),
    /// Nothing on this machine could read them.
    Nobody,
}

/// The first two numbers of a version, also of a rule such as ^8.4 or >=8.4.1.
fn numbers(text: &str) -> (u32, u32) {
    let mut all = text.trim_start_matches(|c: char| !c.is_ascii_digit()).split(|c: char| !c.is_ascii_digit()).map(|n| n.parse::<u32>().unwrap_or(0));
    (all.next().unwrap_or(0), all.next().unwrap_or(0))
}

/// What the PHP that reads an extension has to be at least. One that asks for a newer PHP may use what an older one does not know.
fn least(rule: Option<&str>) -> (u32, u32) {
    numbers(rule.unwrap_or_default()).max(OLDEST)
}

/// The same in words.
pub fn wanted(rule: Option<&str>) -> String {
    let (large, small) = least(rule);
    format!("{large}.{small}")
}

fn fits(version: &str, need: (u32, u32)) -> bool {
    numbers(version) >= need
}

fn said(command: &mut Command) -> Option<String> {
    let done = command.stdin(Stdio::null()).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&done.stdout).trim().to_string()).filter(|text| !text.is_empty())
}

/// PHP on this machine, else the practice panel, else an image of the panel, without a network and without any folder of this machine.
fn runner(need: (u32, u32)) -> Option<Command> {
    let wish = crate::names::var("PHP").unwrap_or_default();
    if wish == "none" {
        return None;
    }
    if wish != "docker" && said(Command::new("php").args(["-r", "echo PHP_VERSION;"])).is_some_and(|version| fits(&version, need)) {
        let mut here = Command::new("php");
        here.args(["-d", "display_errors=stderr"]);
        return Some(here);
    }
    let lab = crate::lab::container();
    if said(docker().args(["container", "inspect", "--format", "{{.State.Running}} {{.State.Paused}}", &lab])).as_deref() == Some("true false") {
        let mut there = docker();
        there.args(["exec", "-i", &lab, "php", "-d", "display_errors=stderr"]);
        return Some(there);
    }
    let image = said(docker().args(["container", "inspect", "--format", "{{.Config.Image}}", &lab]))
        .or_else(|| said(docker().args(["image", "ls", "ghcr.io/pterodactyl/panel", "--format", "{{.Repository}}:{{.Tag}}"])).and_then(|all| all.lines().find(|l| l.contains(":v2")).map(String::from)))
        .or_else(|| {
            let panel = crate::panel::Panel::containers().ok()?.into_iter().next()?;
            said(docker().args(["container", "inspect", "--format", "{{.Config.Image}}", &panel]))
        })?;
    let mut anew = docker();
    anew.args(["run", "--rm", "-i", "--network", "none", "--pull", "never", "--memory", "512m", "--entrypoint", "php", &image, "-d", "display_errors=stderr"]);
    Some(anew)
}

/// Whether PHP has anything to read there. Views are HTML with words of Blade, what comes from Composer is not the builder's, and stubs are
/// patterns that only become PHP when somebody fills them in.
pub fn is_php(path: &str) -> bool {
    path.ends_with(".php") && !path.ends_with(".blade.php") && !path.split('/').rev().skip(1).any(|folder| matches!(folder, "vendor" | "stubs"))
}

pub fn look(files: &Files, rule: Option<&str>) -> Result<Seen, String> {
    let need = least(rule);
    let all: Vec<Value> = files.iter().filter(|(path, _)| is_php(path)).map(|(path, bytes)| json!([path, base64(bytes)])).collect();
    if all.is_empty() {
        return Ok(Seen::Fine(String::new(), Vec::new()));
    }
    let Some(mut run) = runner(need) else { return Ok(Seen::Nobody) };
    let mut child = run.args(["-r", LOOK]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("PHP could not be started: {e}."))?;
    let mut to = child.stdin.take().ok_or("PHP could not be started.")?;
    let what = Value::from(all).to_string();
    let hand_over = std::thread::spawn(move || to.write_all(what.as_bytes()));
    let done = child.wait_with_output().map_err(|e| format!("PHP could not be asked: {e}."))?;
    let _ = hand_over.join();
    let text = String::from_utf8_lossy(&done.stdout);
    let Some(answer) = text.lines().last().and_then(|line| serde_json::from_str::<Value>(line).ok()) else {
        // Docker that does not answer, an image that is gone: no reason to call the files wrong.
        return Ok(Seen::Nobody);
    };
    let bad: Vec<_> = answer["bad"].as_array().into_iter().flatten().map(|one| (plain(one[0].as_str().unwrap_or_default()), one[1].as_u64().unwrap_or(0), plain(one[2].as_str().unwrap_or_default()))).collect();
    let version = plain(answer["php"].as_str().unwrap_or_default());
    if bad.is_empty() {
        let left = answer["left"].as_array().into_iter().flatten().filter_map(Value::as_str).map(plain).collect();
        return Ok(Seen::Fine(version, left));
    }
    // An older PHP stumbles over what a newer one knows, so its word is no mistake of the builder.
    Ok(if fits(&version, need) { Seen::Slips(bad) } else { Seen::Nobody })
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_for_bytes() {
        for (from, to) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("\u{ff}", "w78=")] {
            assert_eq!(base64(from.as_bytes()), to);
        }
    }

    #[test]
    fn views_and_libraries_are_not_read() {
        assert!(is_php("app/A.php") && is_php("routes/client.php"));
        assert!(!is_php("resources/views/a.blade.php") && !is_php("vendor/a/b.php") && !is_php("app/vendor/b.php") && !is_php("a.js"));
        assert!(!is_php("resources/stubs/Model.php") && is_php("app/stubs.php"));
    }

    #[test]
    fn an_older_php_is_not_asked() {
        let old = least(None);
        assert!(fits("8.3.0", old) && fits("8.5.1-dev", old) && fits("9.0", old) && !fits("8.2.30", old) && !fits("7.4", old) && !fits("", old));
        // The extension says that it needs a newer one.
        assert!(!fits("8.3.20", least(Some("^8.4"))) && fits("8.4.1", least(Some(">=8.4.0"))) && fits("8.3.0", least(Some("^8.1"))) && fits("8.3.0", least(Some("*"))));
    }
}
