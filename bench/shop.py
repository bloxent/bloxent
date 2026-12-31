"""Tries blx shop against a Paymenter of its own: python bench/shop.py <blx> <container>. It breaks that shop on purpose: never one with customers."""
import hashlib, io, json, os, pathlib, shutil, subprocess, sys, tempfile, zipfile

blx, box = sys.argv[1], sys.argv[2]
work = pathlib.Path(tempfile.mkdtemp(prefix="blx-shop-"))
env = os.environ | {"BLX_HOME": str(work / "home"), "MSYS_NO_PATHCONV": "1"}
good = bad = 0


def is_(what, want, got):
    global good, bad
    if want == got:
        good += 1
    else:
        bad += 1
        print(f"WRONG {what}: wanted {want!r}, got {str(got)[:700]!r}")


def has(what, part, text, yes=True):
    is_(f"{what} [{part}]", yes, part in text) if (part in text) == yes else is_(f"{what} [{part}]", yes, text)


def run(*words, code=0, shop=f"docker:{box}", more=None, keep=None):
    done = subprocess.run([blx, "shop", *words, "--shop", shop, "--directory", str(work / "extensions.json"), "--no-color"], capture_output=True, text=True, encoding="utf8", env=env | (more or {}), stdin=subprocess.DEVNULL)
    text = done.stdout + done.stderr
    if code is not None:
        is_(f"blx shop {' '.join(words)} ends with", code, done.returncode) if done.returncode == code else is_(f"blx shop {' '.join(words)}", code, text)
    return text


def inside(script, user="nginx"):
    return subprocess.run(["docker", "exec", "-i", "-u", user, "-w", "/app", box, "sh", "-c", script], capture_output=True, text=True, encoding="utf8", env=env).stdout.strip()


def ask(php):
    code = "require 'vendor/autoload.php'; $a = require 'bootstrap/app.php'; $a->make(Illuminate\\Contracts\\Console\\Kernel::class)->bootstrap(); echo \"\\n\", (function () { " + php + " })();"
    done = subprocess.run(["docker", "exec", "-u", "nginx", "-w", "/app", box, "php", "-r", code], capture_output=True, text=True, encoding="utf8", env=env)
    return (done.stdout.strip().splitlines() or [""])[-1]


def pack(name, version, boot="", installed="", upgraded="", kind="Others", base="Extension", head="", more=None, old="$old = null"):
    code = f"""<?php
namespace Paymenter\\Extensions\\{kind}\\{name};
{head}
use App\\Attributes\\ExtensionMeta;
use App\\Classes\\Extension\\{base};
use Illuminate\\Support\\Facades\\{{DB, Schema}};
#[ExtensionMeta(name: '{name[7:] or name}', description: 'x', version: '{version}', author: 'Bloxent by Zrzur')]
class {name} extends {base}
{{
    public function getConfig($values = []) {{ return []; }}
    public function boot() {{ {boot} }}
    public function installed() {{ {installed} }}
    public function upgraded({old}) {{ {upgraded} }}
    public function uninstalled() {{ {'Schema::dropIfExists(' + chr(39) + 'blx_eggs' + chr(39) + ');' if name == 'BloxentEggs' else ''} }}
}}
"""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(f"{name}/{name}.php", code)
        z.writestr(f"{name}/lang/en/t.php", f"<?php return ['v' => '{version}'];")
        z.writestr("README.md", "x")
        for path, text in (more or {}).items():
            z.writestr(path, text)
    return out.getvalue()


entries = []


def offer(id, version, data, **more):
    file = f"{id}-{version}.zip"
    (work / file).write_bytes(data)
    entries.append({"id": id, "name": id.title(), "description": f"All about {id}", "version": version, "file": file, "sha256": hashlib.sha256(data).hexdigest(), "panel": "1.6"} | more)
    (work / "paymenter.json").write_text(json.dumps({"format": 1, "extensions": entries, "kits": [{"id": "small", "name": "Small", "description": "Two at once", "extensions": ["eggs", "milk"]}]}))


TABLE = "Schema::hasTable('blx_eggs') || Schema::create('blx_eggs', function ($t) { $t->id(); $t->string('v'); }); DB::table('blx_eggs')->insert(['v' => '1.0.0']);"
UP = "DB::table('blx_eggs')->insert(['v' => 'from '.$old]);"
version = lambda name="BloxentEggs", kind="Others": inside(f"grep -o \"version: '[^']*'\" extensions/{kind}/{name}/{name}.php 2>/dev/null")
state = lambda name="BloxentEggs": ask(f"return json_encode(App\\Models\\Extension::where('extension', '{name}')->pluck('enabled')->map(fn ($e) => (bool) $e)->all());")
rows = lambda: ask("return Illuminate\\Support\\Facades\\Schema::hasTable('blx_eggs') ? Illuminate\\Support\\Facades\\DB::table('blx_eggs')->pluck('v')->implode(',') : 'no table';")
page = lambda: inside("curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1/login")

try:
    offer("eggs", "1.0.0", pack("BloxentEggs", "1.0.0", installed=TABLE, upgraded=UP))
    offer("milk", "1.0.0", pack("BloxentMilk", "1.0.0"))
    offer("rack", "1.0.0", pack("BloxentRack", "1.0.0", kind="Servers", base="Server"))

    # The empty shop, and mistakes
    has("empty", "Nothing of your own yet", run())
    has("search", "All about milk", run("search", "milk")); has("search", "Nothing found", run("search", "nothing-like-it"))
    has("unknown", "not in the extension list", run("install", "bread", code=1)); has("not there", "is not installed", run("off", "eggs", code=1))
    has("nothing to undo", "nothing to undo", run("undo", code=1)); has("wrong place", "no Paymenter here", run(shop=f"docker:{box.replace('store-1', 'cache-1')}", code=1))
    has("dry", "would be installed", run("install", "eggs", "--dry-run")); is_("nothing there", "", version())

    # In, on, and back
    has("in", "1.0.0 installed", run("install", "eggs")); is_("lies there", "version: '1.0.0'", version()); is_("on", "[true]", state()); is_("its table", "1.0.0", rows())
    is_("owner", "nginx:nginx 755", inside("stat -c '%U:%G %a' extensions/Others/BloxentEggs")); is_("nothing left over", "", inside("ls -d extensions/.blx 2>/dev/null; ls /tmp/byteprint.* 2>/dev/null"))
    is_("no other file", "BloxentEggs.php\nlang", inside("ls extensions/Others/BloxentEggs")); has("list", "BloxentEggs", run()); has("up to date", "up to date", run("update"))
    run("undo"); is_("gone", "", version()); is_("no row", "[]", state()); run("install", "paymenter-eggs"); is_("again", "[true]", state())
    has("server", "Set it up in the admin area under Servers", run("install", "rack")); is_("not made up", "[]", state("BloxentRack")); has("cannot be on", "not set up yet", run("on", "rack", code=1))

    # New versions
    offer("eggs", "1.1.0", pack("BloxentEggs", "1.1.0", installed=TABLE, upgraded=UP)); has("new", "1.1.0 is there", run())
    has("dry", "would become 1.1.0", run("update", "--dry-run")); is_("untouched", "version: '1.0.0'", version()); has("update", "1.0.0 to 1.1.0", run("update")); is_("told the old one", True, rows().endswith("from 1.0.0"))
    has("older", "is the older 1.0.0", run("install", str(work / "eggs-1.0.0.zip"), code=1))
    run("undo"); is_("files back", "version: '1.0.0'", version()); is_("data stays", True, rows().endswith("from 1.0.0")); is_("still on", "[true]", state())
    run("update"); before = rows(); run("undo", "--with-database", "--yes"); is_("database too", True, len(rows()) < len(before)); is_("and the files", "version: '1.0.0'", version()); is_("page", "200", page())

    # Broken ones: each is put back by itself
    run("off", "eggs"); is_("off", "[false]", state()); run("on", "eggs"); is_("on", "[true]", state())
    broken = {
        "a mistake php cannot catch": pack("BloxentEggs", "1.2.0", old="$old"),
        "a mistake in the code": pack("BloxentEggs", "1.2.0", head="this is no php"),
        "throws when it is told": pack("BloxentEggs", "1.2.0", upgraded="DB::table('blx_eggs')->insert(['v' => 'half']); throw new \\Exception('no luck');"),
        "throws at every start": pack("BloxentEggs", "1.2.0", boot="throw new \\Exception('cannot start');"),
        "ends php at the start": pack("BloxentEggs", "1.2.0", boot="exit(1);"),
        "breaks the pages": pack("BloxentEggs", "1.2.0", boot="\\Illuminate\\Support\\Facades\\Route::matched(function () { throw new \\Exception('no page'); });"),
    }
    for what, data in broken.items():
        entries[:] = [e for e in entries if e["version"] != "1.2.0"]; offer("eggs", "1.2.0", data)
        text = run("update", code=1); has(what, "as it was before", text); is_(f"{what}: files", "version: '1.0.0'", version()); is_(f"{what}: on", "[true]", state()); is_(f"{what}: page", "200", page())
    is_("no point for nothing", True, "cut off" not in run("history"))
    offer("milk", "1.1.0", pack("BloxentMilk", "1.1.0")); run("install", str(work / "milk-1.0.0.zip"))
    text = run("update", code=1); has("one bad, one good", "1.0.0 to 1.1.0", text); has("one bad, one good", "The others are done", text); is_("the good one", "version: '1.1.0'", version("BloxentMilk")); is_("the bad one", "version: '1.0.0'", version())

    # Somebody else put a broken one in: blx still finds and pauses it
    entries[:] = [e for e in entries if e["version"] != "1.2.0"]; offer("nothing", "0.1.0", pack("BloxentNothing", "0.1.0"))
    for what, line in {"throws": "throw new \\\\Exception(1);", "ends php": "exit(1);"}.items():
        inside(f"cp extensions/Others/BloxentEggs/BloxentEggs.php /tmp/eggs-good; sed -i \"s/public function boot() {{/public function boot() {{ {line}/\" extensions/Others/BloxentEggs/BloxentEggs.php")
        text = run("check", code=1); has(f"{what}: check", "BloxentEggs" if what == "throws" else "Shop", text); run("off", "eggs"); inside("cat /tmp/eggs-good > extensions/Others/BloxentEggs/BloxentEggs.php; rm /tmp/eggs-good"); is_(f"{what}: off", "[false]", state()); is_(f"{what}: page", "200", page()); run("on", "eggs")

    # What must not get in
    for what, data, says in [
        ("a way out", pack("BloxentEvil", "1.0.0", more={"../../evil.php": "x"}), "no business"), ("no zip", b"nothing", "not a zip"), ("nothing in it", pack("BloxentEvil", "1.0.0").replace(b"BloxentEvil.php", b"BloxentGood.php"), "no extension"),
        ("Paymenter's own", pack("Stripe", "9.0.0", kind="Gateways", base="Gateway"), "belongs to Paymenter"),
    ]:
        (work / "bad.zip").write_bytes(data); has(what, says, run("install", str(work / "bad.zip"), code=1))
    offer("wrong", "1.0.0", pack("BloxentWrong", "1.0.0")); (work / "wrong-1.0.0.zip").write_bytes(pack("BloxentWrong", "1.0.1")); has("another file", "not the listed one", run("install", "wrong", code=1))
    offer("lied", "2.0.0", pack("BloxentLied", "1.0.0")); has("another version", "the list says 2.0.0", run("install", "lied", code=1))
    inside("ln -s /tmp extensions/Others/BloxentNothing"); has("a link", "link to somewhere else", run("install", "nothing", code=1)); inside("rm extensions/Others/BloxentNothing")

    # A folder of another user: nothing is thrown away
    run("install", str(work / "eggs-1.0.0.zip"), code=None); was = [rows(), version()]; inside("chown root:root extensions/Others/BloxentEggs", "root")
    for words in (["remove", "eggs", "--yes"], ["undo"]):
        has(f"{words[0]} what is not ours", "belongs to another user", run(*words, code=1)); is_("nothing happened", was, [rows(), version()])
    inside("chown nginx:nginx extensions/Others/BloxentEggs", "root")

    # A new one of your own, from nothing to a zip
    here = subprocess.run([blx, "shop", "new", "MyNotes", "--no-color"], capture_output=True, text=True, encoding="utf8", env=env, cwd=work); is_("new", 0, here.returncode)
    is_("not twice", 1, subprocess.run([blx, "shop", "new", "MyNotes"], capture_output=True, env=env, cwd=work).returncode); is_("no bad name", 1, subprocess.run([blx, "shop", "new", "../x"], capture_output=True, env=env, cwd=work).returncode)
    has("from a folder", "0.1.0 installed", run("install", str(work / "MyNotes"))); is_("its page", "302", inside("curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1/account/my-notes")); has("again", "0.1.0", run("install", str(work / "MyNotes")))
    made = subprocess.run([blx, "shop", "pack", "MyNotes", "--no-color"], capture_output=True, text=True, encoding="utf8", env=env, cwd=work); is_("packed", True, (work / "MyNotes-0.1.0.zip").exists()); is_("its files", 8, len(zipfile.ZipFile(work / "MyNotes-0.1.0.zip").namelist()))
    run("remove", "MyNotes", "--yes"); is_("no table left", "false", ask("return json_encode(Illuminate\\Support\\Facades\\Schema::hasTable('ext_my_notes_notes'));")); run("remove", "eggs", "--yes")

    # One that fails in the middle of its tables leaves none behind
    offer("half", "1.0.0", pack("BloxentHalf", "1.0.0", installed="Schema::create('blx_half', function ($t) { $t->id(); }); DB::table('migrations')->insert(['migration' => 'blx_half', 'batch' => 99]); throw new \\Exception('half way');"))
    has("half", "half way", run("install", "half", code=1)); is_("no table, no note", "[false,0]", ask("return json_encode([Illuminate\\Support\\Facades\\Schema::hasTable('blx_half'), Illuminate\\Support\\Facades\\DB::table('migrations')->where('migration', 'blx_half')->count()]);"))

    # Two at the same moment, and one that was cut off
    hold = subprocess.Popen(["docker", "exec", "-i", "-u", "nginx", "-w", "/app", box, "php", "-r", "$f = fopen('artisan', 'r'); flock($f, LOCK_EX); echo 'x'; fgets(STDIN);"], stdin=subprocess.PIPE, stdout=subprocess.PIPE); hold.stdout.read(1)
    has("busy", "Another blx", run("off", "milk", code=1)); hold.stdin.close(); hold.wait()
    for file in (work / "home").glob("*/memory.json"):
        notes = json.loads(file.read_text()); notes["points"][-1]["whole"] = False; file.write_text(json.dumps(notes))
    has("cut off", "did not come to its end", run("check", code=1))

    # A kit, and out again
    has("kits", "Two at once", run("kit")); run("remove", "milk", "--yes"); is_("out", "", version("BloxentMilk")); is_("no row", "[]", state("BloxentMilk"))
    run("kit", "small"); is_("milk is back", "version: '1.1.0'", version("BloxentMilk")); is_("eggs too", "version: '1.1.0'", version())
    has("remove asks", "--yes", run("remove", "eggs", code=1)); was = rows(); run("remove", "eggs", "--yes"); is_("table gone", "no table", rows()); run("undo", "--with-database", "--yes"); is_("all back", [was, "version: '1.1.0'", "[true]"], [rows(), version(), state()])
    run("remove", "eggs", "--yes"); run("undo"); is_("back without the database", ["version: '1.1.0'", "[true]", "no table"], [version(), state(), rows()])
    has("backup needs its extension", "blx shop install backups", run("backup", code=1)); has("connect needs Bridge", "blx shop install bridge", run("connect", code=1))
    is_("json", True, json.loads(run("--json").splitlines()[-1])["ok"]); is_("page at the end", "200", page()); is_("nothing left over", "", inside("ls -d extensions/.blx 2>/dev/null; ls /tmp/byteprint.* 2>/dev/null"))
    is_("private", True, os.name == "nt" or all(f.stat().st_mode & 0o77 == 0 for f in (work / "home").rglob("*")))
finally:
    for name in ("BloxentEggs", "BloxentMilk", "BloxentRack", "MyNotes"):
        inside(f"rm -r extensions/Others/{name} extensions/Servers/{name} 2>/dev/null")
        ask(f"App\\Models\\Extension::where('extension', '{name}')->withTrashed()->forceDelete(); Illuminate\\Support\\Facades\\Schema::dropIfExists('blx_eggs');")
    shutil.rmtree(work, ignore_errors=True)
print(f"{good} right, {bad} wrong")
sys.exit(1 if bad else 0)
