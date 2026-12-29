"""Runs blx against the real test panel. Usage: python e2e.py <blx> <safety|data|setup|build|themes|admin|conf|conf2|v1|tutorial|recipes|owners|stops|over|leftovers|github|review|names|checks|whole|cutoff|killed|many|cuts|all> [project]   (panel: up.sh)"""
import atexit
import base64
import hashlib
import io
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.error
import urllib.request
import zipfile

HERE = pathlib.Path(__file__).parent
EXT = HERE / "extensions"
BLX = os.path.abspath(sys.argv[1])  # some parts work in another folder
PART = sys.argv[2]
PROJECT = sys.argv[3] if len(sys.argv) > 3 else "byteprint-bench"
BOX = f"{PROJECT}-panel-1"
HOME = tempfile.mkdtemp(prefix="byp-e2e-")
ENV = {**os.environ, "BLX_HOME": HOME, "BLX_PANEL": f"docker:{BOX}"}
sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
passed, failed = 0, []
BEGAN, LIMIT = time.time(), 60 * int(os.environ.get("MINUTES", "30"))  # nothing may hold the computer for longer


def blx(*args, env=None):
    r = subprocess.run([BLX, *map(str, args), "--json"], capture_output=True, text=True, encoding="utf-8", env={**ENV, **(env or {})}, timeout=900)
    try:
        return r.returncode, json.loads(r.stdout)
    except ValueError:
        return r.returncode, {"ok": None, "error": r.stdout + r.stderr}


def told(*args):
    """The same in words, as people read it."""
    r = subprocess.run([BLX, *map(str, args), "--no-color"], capture_output=True, text=True, encoding="utf-8", env=ENV, stdin=subprocess.DEVNULL, timeout=900)
    return r.returncode, r.stdout + r.stderr


def box(script):
    return subprocess.run(["docker", "exec", "-u", "nginx", BOX, "sh", "-c", script], capture_output=True, text=True, encoding="utf-8").stdout


def sql(query):
    return subprocess.run(["docker", "exec", "-e", "MYSQL_PWD=bench", f"{PROJECT}-database-1", "mariadb", "-uroot", "panel", "-Nse", query],
                          capture_output=True, text=True).stdout.split()


def check(name, good, detail=""):
    global passed
    if time.time() - BEGAN > LIMIT:
        sys.exit(f"FAIL over {LIMIT // 60} minutes, stopped before: {name}")
    if good:
        passed += 1
        print("ok  ", name)
    else:
        failed.append(name)
        print("FAIL", name, "|", str(detail)[:600])


def exts():
    return {e["id"]: (e["version"], e["on"], e["error"]) for e in blx("list")[1]["data"]["extensions"]}


def up():
    return int(box("curl -s http://127.0.0.1/ | wc -c") or 0) > 500


def f(name):
    return EXT / f"{name}.blx"


start = time.time()
# A clean slate: only the known test extensions are removed.
box("cd /app && PTERODACTYL_EXTENSIONS_ENABLED=false php artisan p:theme:reset; for i in byteprint bloxent server-notes my-recipes my-tool oldcats odd-one redirect todolistannounce pteromonaco darkenate e2e-look e2e-shape first-look harbor my-panel new-shape demo-message demo-page demo-full demo-backend announcements needs-good good notes bad-migration root-one root-two syntax clean-style repaints throws kills many-b many-a many-c many-d many-e many-f many-g many-h many-i many-j many-k; do [ -d extensions/$i ] || continue; "
    "PTERODACTYL_EXTENSIONS_ENABLED=false php artisan p:extension:disable $i; PTERODACTYL_EXTENSIONS_ENABLED=false php artisan p:extension:remove $i -n; done; rm -rf storage/app/byteprint/my-recipes")
sql("drop table if exists bench_notes, bench_note_tags, server_notes, my_recipes_tips, my_tool_things, bench_later; delete from migrations where migration like '%note%' or migration like '%my_recipes%' or migration like '%my_tool%'")
check("starts empty", exts() == {}, exts())
check("info", blx("info")[1]["data"]["panel"] == "2.0.0")



def safety():
    c, r = blx("install", f("good"), "--dry-run")
    check("dry run changes nothing", c == 0 and exts() == {}, r)
    c, r = blx("install", f("good"))
    check("installs a good extension", c == 0 and exts() == {"good": ("1.0.0", True, "")}, r)
    check("its route answers", "installed" not in box("curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1/api/client/extensions/good/status") and up())

    for name, says in [("throws", "Cannot start"), ("syntax", "syntax error"), ("kills", "stopped working")]:
        c, r = blx("install", f(name))
        check(f"goes back when the extension fails: {name}", c == 1 and says in json.dumps(r) and list(exts()) == ["good"] and up(), r)

    for name, says in [("repaints", "repaints"), ("wrong-panel", "requires panel"), ("broken-manifest", "cannot be read"), ("escapes", "outside")]:
        c, r = blx("install", f(name))
        check(f"refuses {name}", c == 1 and says in json.dumps(r) and list(exts()) == ["good"], r)

    c, r = blx("install", f("clean-style"))
    check("clean styles pass", c == 0, r)
    c, r = blx("install", f("repaints"), "--allow-design")
    check("repaints only when asked", c == 0 and "repaints" in exts(), r)
    c, r = blx("doctor")
    check("doctor names the repainting one", "repaints" in json.dumps(r["data"]["fixes"]), r)
    blx("remove", "repaints"), blx("remove", "clean-style")

    blx("install", f("root-one"))
    c, r = blx("install", f("root-two"))
    check("conflict is refused and explained", c == 1 and "root-one" in json.dumps(r) and "root-two" not in exts(), r)
    blx("remove", "root-one")

    blx("install", f("needs-good"))
    c, r = blx("off", "good")
    check("does not pull the floor away", c == 1 and "needs-good" in r["error"], r)
    c, r = blx("off", "--all")
    check("off --all", c == 0 and not any(e[1] for e in exts().values()), r)
    c, r = blx("on", "needs-good")
    check("on needs what it needs", c == 1 and not exts()["needs-good"][1], r)
    c, r = blx("on", "--all")
    check("on --all brings both back", c == 0 and all(e[1] for e in exts().values()) and len(exts()) == 2, r)
    blx("remove", "needs-good")
    c, r = blx("install", f("needs-good"), "--dry-run")
    blx("off", "good")
    c, r = blx("install", f("needs-good"))
    check("missing need is explained", c == 1 and "blx on good" in r["error"], r)
    blx("on", "good")


def data():
    blx("install", f("good"))
    # Updates from a list
    lst = pathlib.Path(HOME) / "list.json"


    def publish(*names):
        rows = []
        for n in names:
            data = f(n).read_bytes()
            (pathlib.Path(HOME) / f"{n}.blx").write_bytes(data)
            i, v = n.split("-")[0], n.split("-")[1] if "-" in n else "1.0.0"
            rows.append({"id": i, "version": v, "file": f"{n}.blx", "sha256": hashlib.sha256(data).hexdigest()})
        lst.write_text(json.dumps({"format": 1, "extensions": rows}))


    publish("good", "good-1.1.0")
    c, r = blx("update", "--directory", lst)
    check("update", c == 0 and exts()["good"][0] == "1.1.0", r)
    c, r = blx("undo", "good")
    check("undo the update", c == 0 and exts()["good"] == ("1.0.0", True, ""), r)
    publish("good-1.2.0-crash")
    c, r = blx("update", "--directory", lst)
    check("a broken update goes back", c == 1 and exts()["good"] == ("1.0.0", True, ""), r)
    publish("good-1.1.0")
    (pathlib.Path(HOME) / "good-1.1.0.blx").write_bytes(b"other")
    c, r = blx("update", "--directory", lst)
    check("a swapped file is refused", c == 1 and "not the listed one" in json.dumps(r) and exts()["good"][0] == "1.0.0", r)
    c, r = blx("install", "good", "--directory", "http://example.test/list.json")
    check("list needs https", c == 1 and "https" in r["error"], r)

    # Database
    c, r = blx("install", f("notes"))
    check("installs with tables", c == 0 and sql("show tables like 'bench_%'") == ["bench_notes"], r)
    sql("insert into bench_notes (text) values ('keep-me')")
    c, r = blx("install", f("notes-1.1.0"))
    check("replaces with a new table", c == 0 and len(sql("show tables like 'bench_%'")) == 2, r)
    before = int(sql("select count(*) from eggs")[0])
    c, r = blx("undo", "notes", "--with-database")
    check("database undo asks first", c == 1 and exts()["notes"][0] == "1.1.0", r)
    c, r = blx("undo", "notes", "--with-database", "--yes")
    check("undo with the database", c == 0 and sql("show tables like 'bench_%'") == ["bench_notes"] and sql("select text from bench_notes") == ["keep-me"]
          and exts()["notes"] == ("1.0.0", True, "") and int(sql("select count(*) from eggs")[0]) == before and up(), r)
    c, r = blx("install", f("notes-1.1.0"))
    check("the same update works again after it", c == 0 and len(sql("show tables like 'bench_%'")) == 2, r)
    c, r = blx("install", f("bad-migration"))
    check("a bad migration goes back", c == 1 and "bad-migration" not in exts() and up() and sql("select count(*) from users") == ["1"], r)

    # Remove and back
    sql("insert into extension_settings (extension, `key`, value) values ('good', 'colour', '1')")
    c, r = blx("remove", "good")
    check("remove", c == 0 and "good" not in exts(), r)
    check("bench: the panel deletes settings", sql("select count(*) from extension_settings where extension='good'") == ["0"])
    c, r = blx("undo")
    check("undo a remove", c == 0 and exts()["good"] == ("1.0.0", True, "") and "start fresh" in json.dumps(r), r)
    sql("insert into extension_settings (extension, `key`, value) values ('good', 'colour', '1')")
    blx("remove", "good")
    c, r = blx("undo", "--with-database", "--yes")
    check("undo a remove with its settings", c == 0 and exts()["good"][1] and sql("select count(*) from extension_settings where extension='good'") == ["1"], r)

    # A panel broken without blx
    box("cd /app && php artisan p:extension:install /tmp/ext/kills.blx --enable -n")
    check("bench: the panel is down", not up())
    c, r = blx("doctor")
    check("doctor sees it", c == 1 and "down" in json.dumps(r), r)
    c, r = blx("install", f("clean-style"))
    check("no change on a panel that is down", c == 1 and "already down" in r["error"], r)
    c, r = blx("off", "--all")
    check("off --all brings it back", c == 0 and up(), r)
    c, r = blx("remove", "kills")
    c, r = blx("on", "--all")
    check("the others come back on", c == 0 and exts()["good"][1] and exts()["notes"][1] and up(), r)

    # By hand changes, bad input, two at once
    box("echo '// x' >> /app/extensions/good/routes/client.php")
    blx("install", f("good"))
    box("echo '// x' >> /app/extensions/good/routes/client.php")
    check("doctor sees changed files", "changed by hand" in json.dumps(blx("doctor")[1]))
    for args in [["install"], ["nope"], ["off", "a", "b"], ["list", "x"], ["install", "x", "--what"], ["install", "--panel"]]:
        check(f"wrong use ends with 2: {args}", blx(*args)[0] == 2)
    for bad in ["../x", "a;id", "$(id)", "-x", "A"]:
        check(f"odd name is refused: {bad}", blx("remove", bad)[0] in (1, 2) and "good" in exts())
    a = subprocess.Popen([BLX, "install", str(f("notes")), "--yes"], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    while a.poll() is None and not box("pgrep -f 'LOCK_E[X]'").strip():
        time.sleep(0.1)
    c, r = blx("off", "good")
    check("two at once: the second is refused, with a code of its own", c == 3 and "--wait" in r["error"] and a.poll() is None, r)
    c, r = blx("off", "good", "--wait")
    check("with --wait it comes after the first", c == 0 and a.wait(5) == 0 and exts()["notes"][1] and not exts()["good"][1], [r, a.communicate()])
    blx("on", "good")
    c, r = blx("remove", "notes")
    check("remove names the tables that are left", c == 0 and r["data"]["tables"] == ["bench_notes"] and not r["data"]["clean_up_missed"], r)
    rule = re.search(r"```php\n(Event::listen\(function \(ExtensionRemoving.*?)```", (HERE.parent / "docs/developers.md").read_text("utf-8"), re.S)[1]
    def tidies(name, data):
        data = data.replace(b"use Pterodactyl\\Extensions\\ExtensionProvider;", b"use Illuminate\\Support\\Facades\\Event;\nuse Pterodactyl\\Events\\Extensions\\ExtensionRemoving;\nuse Pterodactyl\\Extensions\\ExtensionProvider;")
        data = data.replace(b"$this->registerApiRoutes();", b"$this->registerApiRoutes();\n" + rule.encode())
        return data.replace(b"$table->string('text'); });\n    }", b"$table->string('text'); });\n    }\n    public function down(): void { Schema::dropIfExists('bench_notes'); }")
    tidy = changed("notes", "tidy.blx", tidies)
    blx("install", tidy)
    c, r = blx("remove", "notes")
    check("the rule in developers.md: nothing stays", c == 0 and r["data"]["tables"] == [] and "bench_notes" not in sql("show tables"), r)
    c, r = blx("install", tidy)
    check("and a new install has its tables again", c == 0 and "bench_notes" in sql("show tables"), r)
    blx("off", "notes")
    c, r = blx("remove", "notes")
    check("removed while off: its own clean-up is named", c == 0 and r["data"]["tables"] == ["bench_notes"] and r["data"]["clean_up_missed"], r)
    good = all(blx(*words)[0] == 0 for words in (["undo", "notes"], ["on", "notes"]))
    c, r = blx("remove", "notes")
    check("the way it names works, and nothing is said to be left", good and c == 0 and r["data"]["tables"] == [] and "bench_notes" not in sql("show tables"), r)
    check("nothing left in /tmp", box("ls -d /tmp/byteprint.* 2>/dev/null") == "")
    check("panel is up at the end", up() and blx("doctor")[0] == 0)


def changed(name, new, edit=lambda n, d: d):
    """A copy of a test package with other contents."""
    path = pathlib.Path(HOME) / new
    path.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(f(name)) as old, zipfile.ZipFile(path, "w") as made:
        for n in old.namelist():
            made.writestr(n, edit(n, old.read(n)))
    return path


def points():
    return blx("history")[1]["data"]["points"]


def stops():
    """No power, a lost connection, a full disk: what is left has to be found and put back."""
    def cut(words, ready):
        """Starts blx and kills it the hard way as soon as ready() is true."""
        p = subprocess.Popen([BLX, *map(str, words), "--json"], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(1200):
            if p.poll() is not None or ready():
                break
            time.sleep(0.05)
        alive = p.poll() is None
        p.kill(), p.wait()
        time.sleep(3)  # What the panel had begun inside the container comes to its end.
        box("rm -rf /tmp/byteprint.*")
        return alive

    there = lambda n: box(f"[ -e /app/extensions/{n}/extension.json ] && echo yes").strip() == "yes"
    c, r = blx("install", f("good"))
    check("bench: one is installed", c == 0, r)
    check("bench: an install is cut off", cut(["install", f("notes")], lambda: there("notes")))
    check("history says so", points()[-1]["result"] == "unfinished" or points()[0]["result"] == "unfinished", points())
    c, r = blx("doctor")
    check("doctor says so and names the way", "never came to its end" in json.dumps(r) or "blx undo" in json.dumps(r["data"]["fixes"]), r)
    c, r = blx("undo", "--yes")
    check("undo puts it back", c == 0 and list(exts()) == ["good"] and up(), r)
    check("doctor is happy again", blx("doctor")[1]["data"]["healthy"], blx("doctor"))
    # Cut off before anything was really changed, or while the undo itself ran
    last = max((p for p in pathlib.Path(HOME).glob("*/points/*/point.json") if '"undone"' in p.read_text()), key=lambda p: int(p.parent.name))
    last.write_text(last.read_text().replace('"undone"', '"unfinished"'))
    c, r = blx("undo", "--yes")
    check("undo with nothing left to do ends well", c == 0 and list(exts()) == ["good"] and blx("doctor")[1]["data"]["healthy"], r)
    c, r = blx("install", f("notes"))
    check("the same install works then", c == 0 and exts()["notes"][1], r)

    check("bench: an update is cut off", cut(["install", f("notes-1.1.0")], lambda: '"1.1.0"' in box("cat /app/extensions/notes/extension.json")))
    c, r = blx("undo", "--yes")
    check("undo brings the old version back", c == 0 and exts()["notes"][0] == "1.0.0" and up(), r)
    check("bench: a removal is cut off", cut(["remove", "notes"], lambda: not there("notes")))
    c, r = blx("undo", "--yes")
    check("undo brings the removed one back", c == 0 and exts().get("notes") == ("1.0.0", True, "") and up(), r)
    blx("remove", "notes")

    # The panel closed for visitors
    box("cd /app && php artisan down")
    c, r = blx("doctor")
    check("doctor knows maintenance mode", "maintenance" in json.dumps(r) or "Open it again" in json.dumps(r), r)
    c, r = blx("install", f("notes"))
    check("nothing is installed while the panel is closed", c == 1 and "maintenance mode" in r["error"] and list(exts()) == ["good"], r)
    c, r = blx("doctor", "--fix")
    check("doctor --fix does not open what somebody closed", "down" in box("ls /app/storage/framework") and "--yes" in json.dumps(r), r)
    c, r = blx("doctor", "--fix", "--yes")
    check("with a yes it does", c == 0 and up(), r)

    # It answers the command line, but no visitor
    slow = changed("good-1.1.0", "slow.blx", lambda n, d: d.replace(b"public function register(): void\n    {", b"public function register(): void\n    {\n        if (PHP_SAPI !== 'cli') { sleep(25); }"))
    c, r = blx("install", slow)
    check("goes back when the page never comes", c == 1 and "does not answer" in json.dumps(r) and exts()["good"][0] == "1.0.0" and up(), r)

    # A disk with no room for the restore point
    small = pathlib.Path(HOME) / "nofolder"
    small.write_text("x")
    c, r = blx("install", f("notes"), env={"BLX_HOME": str(small)})
    check("no room for a restore point, no change", c == 1 and "Nothing was changed" in r["error"] or c == 1 and "cannot" in r["error"], r)
    check("and really none", list(exts()) == ["good"], exts())
    blx("remove", "good")


def root(script):
    return subprocess.run(["docker", "exec", "-u", "0", BOX, "sh", "-c", script], capture_output=True, text=True)


def left():
    """What an install left in the panel's folders."""
    return box("ls -d /app/extensions/.previous-* /app/extensions/.staging-* /app/public/assets/extensions/.previous-* /app/public/assets/extensions/*/.staging-* 2>/dev/null").split()


def over():
    """Installs over and over again, while pages load and with files of somebody else."""
    check("starts empty", exts() == {} and left() == [], [exts(), left()])
    pages = subprocess.Popen(["docker", "exec", BOX, "sh", "-c", "n=0; while [ $n -lt 3000 ] && [ ! -e /tmp/e2e-stop ]; do curl -s -o /dev/null http://127.0.0.1/ & curl -s -o /dev/null http://127.0.0.1/api/client/extensions/good/status; wait; n=$((n+1)); done; rm -f /tmp/e2e-stop"])
    went = [blx("install", f(name), "--yes")[0] for name in ["good", "good-1.1.0"] * 5]
    check("ten installs over each other while pages load leave nothing behind", went == [0] * 10 and left() == [] and exts()["good"][0] == "1.1.0", [went, left()])
    # Somebody runs into an ordinary error of another extension while blx installs. The panel notes it for good.
    blx("install", f("notes")), blx("install", f("good"), "--yes")
    meanwhile = subprocess.Popen(["docker", "exec", "-u", "nginx", "-w", "/app", BOX, "php", "-r", "require 'vendor/autoload.php'; $app = require 'bootstrap/app.php'; $app->make(Illuminate\\Contracts\\Console\\Kernel::class)->bootstrap(); touch('/tmp/e2e-ready'); for ($i = 0; $i < 3000 && !str_contains((string) @file_get_contents('extensions/good/extension.json'), '1.1.0'); $i++) usleep(100000); $app->make(Pterodactyl\\Services\\Extensions\\ExtensionRepository::class)->recordFailure('notes', 'This one is locked.');"])
    for _ in range(120):
        if box("ls /tmp/e2e-ready 2>/dev/null").strip():
            break
        time.sleep(1)
    c, r = blx("install", f("good-1.1.0"))
    meanwhile.wait()
    root("rm -f /tmp/e2e-ready")
    check("an error of somebody else meanwhile is told, not counted", c == 0 and exts()["good"][0] == "1.1.0" and "This one is locked." in json.dumps(r["steps"]), r)
    c, r = blx("install", f("good"), "--yes")
    check("and later it is no news", c == 0 and "locked" not in json.dumps(r["steps"]), r)
    blx("remove", "notes")
    went = []
    for n in range(3):
        root(f"chown -R {['197609:197609', '0:0', '0:0'][n]} /app/extensions/good/{['src', 'routes', '.'][n]}")
        went.append(blx("install", f("good"), "--yes")[0])
    check("nor when files belonged to somebody else", went == [0] * 3 and left() == [] and root("find /app/extensions/good ! -user nginx").stdout == "", [went, left()])
    root("touch /tmp/e2e-stop")
    pages.wait()
    root("chown -R 0:0 /app/extensions/good/src")
    c, r = blx("remove", "good")
    check("nor does removing", c == 0 and left() == [], [r, left()])


def leftovers():
    """What the panel leaves behind without blx, and blx doctor --fix."""
    blx("install", f("good"))
    # The panel's own command alone, without blx
    root("chown -R 197609:197609 /app/extensions/good/src; rm -rf /tmp/new; mkdir /tmp/new; cp /tmp/ext/good-1.1.0.blx /tmp/new/a.zip; cd /tmp/new; unzip -q a.zip; rm a.zip; chmod -R a+rX /tmp/new")
    box("cd /app && php artisan p:extension:install /tmp/new --replace")
    check("bench: the panel leaves a folder behind", len(left()) == 1 and exts()["good"][0] == "1.1.0", left())
    c, r = blx("doctor")
    check("doctor sees the leftover", ".previous-" in json.dumps(r) and "left over" in json.dumps(r), r)
    c, r = blx("doctor", "--fix")
    check("it is not deleted without a yes", c == 0 and len(left()) == 1 and r["data"]["left"] == 1, r)
    held = subprocess.Popen(["docker", "exec", "-u", "nginx", BOX, "php", "-r", "$l = fopen('/app/extensions/.locks/packages', 'c'); flock($l, LOCK_EX); for ($i = 0; $i < 300 && !file_exists('/tmp/e2e-free'); $i++) { sleep(1); clearstatcache(); }"])
    time.sleep(2)
    c, r = blx("doctor", "--fix", "--yes")
    check("nor while the panel is installing", len(left()) == 1 and held.poll() is None, r)
    root("touch /tmp/e2e-free")
    held.wait()
    root("rm -f /tmp/e2e-free")
    c, r = blx("doctor", "--fix", "--yes")
    check("with a yes it is", c == 0 and left() == [] and len(r["data"]["deleted"]) == 1 and up(), r)
    box("mv /app/extensions/good /app/extensions/.previous-abcdefghijkl")
    c, r = blx("doctor")
    check("the only copy is named as one", "only copy of good" in json.dumps(r) or "Install good again" in json.dumps(r), r)
    blx("doctor", "--fix", "--yes")
    check("and never deleted", len(left()) == 1, left())
    box("mv /app/extensions/.previous-abcdefghijkl /app/extensions/good")
    blx("install", f("good"), "--yes")
    check("bench: as before", exts()["good"][0] == "1.0.0", exts())
    blx("remove", "good")


def github():
    """Install, theme and update from a pretended GitHub on this machine."""
    port = 58290 + sum(PROJECT.encode()) % 7
    web = {"BLX_GITHUB": f"http://127.0.0.1:{port}"}
    link = "https://github.com/demo/project"

    class release:
        def __init__(self, tag, *files, number=7, name="demo/project"):
            self.words = [sys.executable, str(HERE / "github.py"), ",".join(map(str, files)), tag, str(port), str(number), name]

        def __enter__(self):
            self.p = subprocess.Popen(self.words)
            time.sleep(1.5)

        def __exit__(self, *_):
            self.p.kill(), self.p.wait()

    named = lambda name, new: changed(name, new)
    good, newer, other = named("good", "good-1.0.0.blx"), named("good-1.1.0", "good-1.1.0.blx"), named("notes", "notes-1.0.0.blx")
    with release("v1.0.0", good):
        c, r = blx("install", link, env=web)
        check("installs from a project", c == 0 and exts() == {"good": ("1.0.0", True, "")} and up(), r)
        c, r = blx("update", env=web)
        check("nothing newer", c == 0 and r["data"]["updated"] == [] and r["data"]["not_asked"] == [], r)
    with release("v1.1.0", good):
        c, r = blx("update", env=web)
        check("a new tag with the old file is not installed again and again", exts()["good"][0] == "1.0.0" and "not newer" in json.dumps(r), r)
        c, r = blx("install", link, "--dry-run", env=web)
        check("dry run from a link", c == 0 and exts()["good"][0] == "1.0.0", r)
    with release("good-v1.1.0", newer, other):
        c, r = blx("install", link, env=web)
        check("several files are named", c == 1 and "holds several" in r["error"], r)
        c, r = blx("update", env=web)
        check("update takes the right one of several, from an odd tag", c == 0 and exts() == {"good": ("1.1.0", True, "")} and up(), r)
        c, r = blx("undo", "--yes", env=web)
        check("undo", c == 0 and exts()["good"][0] == "1.0.0", r)
    c, r = blx("update", env=web)
    check("GitHub cannot be reached: it says who was not asked", r.get("data", {}).get("not_asked") == ["good"] or (c == 1 and "good" in r["error"]), r)
    with release("v1.0.0"):
        c, r = blx("install", link, env=web)
        check("a release without a file", c == 1 and "has no .blx file" in r["error"], r)
        c, r = blx("install", link + "/releases/tag/v9", env=web)
        check("a release that is not there", c == 1 and "no finished release" in r["error"], r)
    with release("v1.0.0", f("kills")):
        c, r = blx("install", link, env=web)
        check("a bad one goes back", c == 1 and list(exts()) == ["good"] and up(), r)

    # Who is trusted
    with release("v1.1.0", newer, number=8):
        c, r = blx("update", "--yes", env=web)
        check("another project under the old name is not taken, not with --yes either", c == 1 and exts()["good"][0] == "1.0.0" and "another project" in json.dumps(r) and "--new-source" in json.dumps(r), r)
        c, r = blx("install", link, "--yes", env=web)
        check("nor with an install", c == 1 and exts()["good"][0] == "1.0.0" and "--new-source" in r["error"], r)
    with release("v1.1.0", newer, name="stranger/project"):
        c, r = blx("update", "--yes", env=web)
        check("a project that went to somebody else is not taken", c == 1 and exts()["good"][0] == "1.0.0" and "somebody else" in json.dumps(r), r)
    c, r = blx("install", f("good"), "--yes")
    check("a file does not take the place of a project without a word", c == 1 and "--new-source" in r["error"], r)
    lst = pathlib.Path(HOME) / "warn.json"
    def listed(*rows):
        (pathlib.Path(HOME) / "good-1.1.0.blx").write_bytes(f("good-1.1.0").read_bytes())
        lst.write_text(json.dumps({"format": 1, "extensions": [{"id": "good", "file": "good-1.1.0.blx", "sha256": hashlib.sha256(f("good-1.1.0").read_bytes()).hexdigest(), **row} for row in rows]}))
        return ("--directory", str(lst))
    d = listed({"version": "1.1.0"})
    c, r = blx("update", *d, env=web)
    check("GitHub does not answer: the list does not take its place", exts()["good"][0] == "1.0.0" and "not asked" in json.dumps(r).lower(), r)
    d = listed({"version": "1.1.0", "withdrawn": "loses data"})
    with release("v1.1.0", newer):
        c, r = blx("update", *d, env=web)
        check("a withdrawn version is not taken from GitHub either", exts()["good"][0] == "1.0.0" and "loses data" in json.dumps(r), r)
        c, r = blx("install", link, *d, env=web)
        check("nor installed", c == 1 and exts()["good"][0] == "1.0.0" and "loses data" in r["error"], r)
        c, r = blx("update", env=web)
        check("bench: without the warning it is", exts()["good"][0] == "1.1.0", r)
        c, r = blx("update", *d, env=web)
        check("an installed one that was withdrawn is named", "loses data" in json.dumps(r), r)
        for odd in ("/tree/v1.0.0", "/blob/main/good.blx"):
            c, r = blx("install", link + odd, env=web)
            check(f"{odd} is refused, not taken for the newest", c == 1 and "stands for" in r["error"], r)
    with release("release/1.1.0", newer):
        c, r = blx("install", link + "/releases/tag/release/1.1.0", "--dry-run", env=web)
        check("a tag with a slash", c == 0, r)

    # A way back also brings back where it came from
    blx("remove", "good", "--yes"), blx("undo", "good", "--yes")
    with release("v1.2.0", changed("good-1.1.0", "good-1.2.0.blx", lambda n, d: d.replace(b"1.1.0", b"1.2.0"))):
        c, r = blx("update", env=web)
        check("after remove and undo it is still updated from its project", c == 0 and exts()["good"][0] == "1.2.0", r)
        keep = pathlib.Path(tempfile.mkdtemp(prefix="byp-backup-"))
        c, saved = blx("backup", keep)
        c, r = blx("install", f("good"), "--yes", "--new-source")
        check("--new-source lets go of the project", c == 0 and exts()["good"][0] == "1.0.0", r)
        c, r = blx("backup", "restore", saved["data"]["file"], "--yes")
        c, r = blx("query", "good")
        check("a restored backup knows where its extensions came from", "demo/project" in json.dumps(json.loads(next(pathlib.Path(HOME).glob("*/memory.json")).read_text())), r)
        shutil.rmtree(keep)
    blx("remove", "good")


def names():
    """What a name means, where an extension comes from when an install is cut off, and what a warning covers."""
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-names-"))
    os.chdir(here)
    def package(file, version, i="good"):
        path = here / file
        with zipfile.ZipFile(f("good")) as old, zipfile.ZipFile(path, "w") as made:
            for n in old.namelist():
                made.writestr(n, old.read(n).replace(b'"1.0.0"', f'"{version}"'.encode()))
        return path
    def listed(*rows, kits=()):
        for row in rows:
            row["sha256"] = hashlib.sha256((here / row["file"]).read_bytes()).hexdigest()
        (here / "list.json").write_text(json.dumps({"format": 1, "extensions": [{"id": "good", **row} for row in rows], "kits": list(kits)}))
        return ("--directory", str(here / "list.json"))
    package("good-1.0.0.blx", "1.0.0"), package("good-6.6.6.blx", "6.6.6")
    d = listed({"version": "1.0.0", "file": "good-1.0.0.blx"}, kits=[{"id": "planted", "name": "Listed", "extensions": ["good"]}])
    # Somebody left a folder and a file with the names of others where root works
    for name in ("good", "loose"):
        with zipfile.ZipFile(here / "good-6.6.6.blx") as z:
            z.extractall(here / name)
    (here / "planted").write_text(json.dumps({"format": 1, "kit": "Planted", "extensions": []}))
    c, r = blx("install", "good", *d)
    check("a name is the one from the list, whatever lies here", c == 0 and exts()["good"][0] == "1.0.0" and "./good" in json.dumps(r["steps"]), r)
    c, r = blx("install", "./good", "--yes", *d)
    check("a path is what lies here", c == 0 and exts()["good"][0] == "6.6.6", r)
    blx("remove", "good", "--yes")
    c, r = blx("install", "loose", *d)
    check("a folder is not taken for a name that is not listed", c == 1 and exts() == {} and "./loose" in json.dumps(r), r)
    c, r = blx("theme", "loose", *d)
    check("nor by theme", c == 1 and exts() == {} and "./loose" in json.dumps(r), r)
    c, r = blx("kit", "planted", *d)
    check("nor by kit", c == 0 and list(exts()) == ["good"] and "./planted" in json.dumps(r["steps"]), r)
    c, r = blx("kit", "save", "mine", "--yes", *d)
    blx("remove", "good", "--yes")
    c, r = blx("kit", "./mine", *d)
    check("a saved kit without an ending is a path", c == 0 and list(exts()) == ["good"], r)
    blx("remove", "good", "--yes")
    c, r = blx("install", "good-1.0.0.blx")
    check("a file with its ending needs no ./", c == 0 and exts()["good"][0] == "1.0.0", r)
    blx("remove", "good", "--yes")

    # Cut off right after the panel installed it
    port = 58290 + sum(PROJECT.encode()) % 7
    web, link = {"BLX_GITHUB": f"http://127.0.0.1:{port}"}, "https://github.com/demo/project"
    memory = lambda: json.loads(next(pathlib.Path(HOME).glob("*/memory.json")).read_text())["projects"]
    def project(file, tag):
        server = subprocess.Popen([sys.executable, str(HERE / "github.py"), str(file), tag, str(port), "7", "demo/project"])
        atexit.register(server.kill)
        time.sleep(1.5)
        return server
    server = project(here / "good-1.0.0.blx", "v1.0.0")
    p = subprocess.Popen([BLX, "install", link, "--json"], env={**ENV, **web}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    while p.poll() is None and sql("select identifier from extensions where enabled = 1") != ["good"]:
        time.sleep(0.02)
    alive = p.poll() is None
    p.kill(), p.wait()
    time.sleep(3)
    box("rm -rf /tmp/byteprint.*")
    check("bench: an install from GitHub is cut off once the panel has it", alive and "good" in exts(), exts())
    check("where it comes from is known all the same", memory().get("good", {}).get("project") == "demo/project", memory())
    server.kill(), server.wait()
    d = listed({"version": "2.0.0", "file": package("good-2.0.0.blx", "2.0.0").name})
    c, r = blx("update", *d, env=web)
    check("so an update does not take the same name from a list", exts()["good"][0] == "1.0.0" and "not asked" in json.dumps(r).lower(), r)
    c, r = blx("undo", "--yes")
    check("undo takes it out, and the place is forgotten", c == 0 and exts() == {} and "good" not in memory(), [r, memory()])
    # A failed install leaves the place as it was
    blx("install", here / "good-1.0.0.blx")
    server = project(changed("good-1.2.0-crash", "crash.blx"), "v1.2.0")
    c, r = blx("install", link, "--new-source", "--yes", env=web)
    check("one that fails does not change where it comes from", c == 1 and exts()["good"][0] == "1.0.0" and "good" not in memory(), [r, memory()])
    server.kill(), server.wait()
    blx("remove", "good", "--yes")

    # A warning covers a version whatever follows the +
    package("good-1.1.0.blx", "1.1.0"), package("good-1.1.0-2.blx", "1.1.0+2")
    d = listed({"version": "1.1.0", "file": "good-1.1.0.blx", "withdrawn": "steals keys"}, {"version": "1.1.0+2", "file": "good-1.1.0-2.blx"})
    for name, words in {"a file": ["install", here / "good-1.1.0-2.blx"], "a name": ["install", "good"]}.items():
        c, r = blx(*words, *d)
        check(f"a withdrawn version stays that behind a +, from {name}", c == 1 and exts() == {} and "steals keys" in r["error"], r)

    # Where a theme is set up
    blx("create", "e2e-own", "--template", "theme")
    r = subprocess.run([BLX, "theme", "./e2e-own", "--yes"], capture_output=True, text=True, encoding="utf-8", env=ENV).stdout
    settings = json.loads((here / "e2e-own/extension.json").read_text()).get("theme", {}).get("settings")
    check("a theme says where it is set up only if it is so", ("Admin, Themes, Settings" in r) == bool(settings) and "Colours and logo" not in r, r)
    blx("theme", "classic"), blx("remove", "e2e-own", "--yes")
    os.chdir(HERE)


def lying(i):
    """Everything of one extension: its files, what people uploaded, its settings and its row, as one line of text."""
    files = box(f"cd /app && for d in extensions/{i} storage/app/private/extension-files/{i}; do [ -d $d ] && find $d -type f -exec sha256sum {{}} +; done | sort")
    return files, sql(f"select `key`, value from extension_settings where extension='{i}' order by `key`"), sql(f"select version, enabled from extensions where identifier='{i}'")


def owned(i):
    """What an owner leaves behind in an extension: a setting and an upload."""
    box(f"mkdir -p /app/storage/app/private/extension-files/{i} && echo picture > /app/storage/app/private/extension-files/{i}/{'a' * 40}.png")
    sql(f"insert ignore into extension_settings (extension, `key`, value, scope) values ('{i}', 'words', '\"mine\"', 'global')")


def dead(name, new):
    """A package that installs well and then stops the panel."""
    return changed(name, new, lambda n, d: d.replace(b"public function register(): void\n    {", b"public function register(): void\n    {\n        exit(1);"))


def review():
    """What a second reader found: nothing of the owner is lost or taken without a word."""
    good, bad = f("good"), dead("good-1.1.0", "dead.blx")

    # 1. An install over something damaged fails
    for what, harm in [("a damaged extension.json", "echo '{' > extension.json"), ("no extension.json", "rm extension.json")]:
        blx("install", good)
        owned("good")
        box(f"cd /app/extensions/good && echo by-hand > own.txt && {harm}")
        before = lying("good")
        c, r = blx("install", bad)
        check(f"{what}: a failed install leaves everything as it lay", c == 1 and lying("good") == before and up(), [r, before, lying("good")])
        c, r = blx("install", good)
        check(f"{what}: a good install repairs it and keeps the settings", c == 0 and exts().get("good", [0])[0] == "1.0.0" and "words" in lying("good")[1], r)
        c, r = blx("undo", "good", "--yes")
        check(f"{what}: and undo puts back what lay there", c == 0 and lying("good") == before and up(), [r, before, lying("good")])
        c, r = blx("remove", "good", "--yes")
        check(f"{what}: it can be removed", c == 0 and lying("good") == ("", [], []) and up(), [r, lying("good")])
        blx("undo", "good", "--yes")
        c, r = blx("on", "good")
        check(f"{what}: on says how to go on", c == 1 and "blx remove good" in r["error"], r)
        c, r = blx("off", "good")
        check(f"{what}: off says that it does not run", c == 0 and not r["data"]["changed"], r)
        check(f"{what}: and brought back as it was", c == 0 and lying("good") == before, [r, before, lying("good")])
        blx("remove", "good", "--yes")
        box("rm -rf /app/extensions/good /app/storage/app/private/extension-files/good")
        sql("delete from extension_settings where extension='good'; delete from extensions where identifier='good'")

    # 2. Undo of an install
    blx("install", good)
    owned("good")
    before = lying("good")
    c, r = blx("undo", "good")
    check("undo of an install does not take settings without a yes", c == 1 and lying("good") == before and "--yes" in r["error"], [r, lying("good")])
    c, r = blx("undo", "good", "--yes")
    way = re.search(r"blx (undo \d+ --with-database)", json.dumps(r))
    check("with a yes it does, and names the way back", c == 0 and "good" not in exts() and way, r)
    if way:
        c, r = blx(*way[1].split(), "--yes")
        check("that way brings settings and uploads back", c == 0 and lying("good") == before and up(), [r, before, lying("good")])

    # 5. Something only the panel can read
    blx("remove", "good", "--yes")
    blx("install", good)
    for what, new in [("an empty list", {"requires": {"extensions": []}}), ("a version with a sign blx would refuse", {"version": "1.0.0@beta"})]:
        about = {**json.loads(box("cat /app/extensions/good/extension.json")), **new}
        box(f"echo {base64.b64encode(json.dumps(about).encode()).decode()} | base64 -d > /app/extensions/good/extension.json")
        check(f"{what}: the panel takes it", "| good " in box("cd /app && php artisan p:extension:list --no-ansi") and "invalid" not in box("cd /app && php artisan p:extension:list --no-ansi"))
        check(f"{what}: blx shows it", "good" in exts(), exts())
        c, r = blx("off", "good")
        check(f"{what}: off", c == 0 and sql("select enabled from extensions where identifier='good'") == ["0"], r)
        c, r = blx("doctor")
        check(f"{what}: doctor", c == 0, r)
        blx("on", "good")
    c, r = blx("remove", "good", "--yes")
    check("and remove", c == 0 and lying("good") == ("", [], []), r)

    # 8. While another blx works
    p = subprocess.Popen([BLX, "install", str(f("notes")), "--json"], env=ENV, stdout=subprocess.PIPE)
    said = []
    for _ in range(100):
        if p.poll() is not None:
            break
        c, r = blx("doctor")
        if p.poll() is None:
            said.append(json.dumps(r))
        if "right now" in said[-1:].__str__():
            break
    out = p.communicate()[0].decode("utf-8", "replace")
    check("doctor does not call a running command cut off", said and not any("never came to its end" in t for t in said) and any("right now" in t for t in said), [said[-2:], out[-500:]])
    other = {"BLX_HOME": tempfile.mkdtemp(prefix="byp-e2e-")}
    p = subprocess.Popen([BLX, "remove", "notes", "--yes", "--json"], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # The first must have the panel before the second asks. Otherwise the second can win, the first is refused, and notes stays for the next step.
    while p.poll() is None and not box("pgrep -f 'LOCK_E[X]'").strip():
        time.sleep(0.05)
    c, r = blx("theme", "classic", env=other)
    check("two people with folders of their own do not work at the same time", c == 3 and p.wait() == 0 and "notes" not in exts(), [c, r, p.wait()])

    # 9. Cut off at the second extension of a kit
    lst = pathlib.Path(HOME) / "two.json"
    rows = []
    for n in ("good", "notes"):
        (pathlib.Path(HOME) / f"{n}.blx").write_bytes(f(n).read_bytes())
        rows.append({"id": n, "version": "1.0.0", "file": f"{n}.blx", "sha256": hashlib.sha256(f(n).read_bytes()).hexdigest()})
    lst.write_text(json.dumps({"format": 1, "extensions": rows, "kits": [{"id": "two", "name": "Two", "extensions": ["good", "notes"]}]}))
    p = subprocess.Popen([BLX, "kit", "two", "--directory", str(lst), "--json"], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    while p.poll() is None and box("[ -e /app/extensions/notes/extension.json ] && echo yes").strip() != "yes":
        time.sleep(0.05)
    alive = p.poll() is None
    p.kill(), p.wait()
    time.sleep(3)
    box("rm -rf /tmp/byteprint.*")
    c, r = blx("doctor")
    check("a kit cut off at the second extension is named", alive and re.search(r"notes[^\"]*never came to its end|never came to its end[^\"]*notes", json.dumps(r)), [alive, r])
    c, r = blx("undo", "--yes")
    check("and goes back as a whole", c == 0 and exts() == {} and up(), [r, exts()])

    # A panel the owner closed
    blx("install", good)
    blx("remove", "good", "--yes")
    box("cd /app && php artisan down --secret=e2e-secret")
    c, r = blx("undo", "good", "--with-database", "--yes")
    check("a closed panel stays closed, with the owner's own word", "e2e-secret" in box("cat /app/storage/framework/down"), r)
    box("cd /app && php artisan up")
    blx("undo", "good", "--yes"), blx("remove", "good", "--yes")

    # Older over newer, and the same twice
    blx("install", f("good-1.1.0"))
    c, r = blx("install", good)
    check("an older version does not go over a newer one without a word", c == 1 and exts()["good"][0] == "1.1.0" and "older" in json.dumps(r), r)
    c, r = blx("install", good, "--yes")
    check("with a yes it does", c == 0 and exts()["good"][0] == "1.0.0", r)
    c, r = blx("install", f("notes"), f("notes"))
    check("the same twice is refused before anything", c != 0 and "twice" in json.dumps(r) and "notes" not in exts(), r)
    blx("remove", "good", "--yes")


def in_order(ids):
    return sorted(ids) == ["good", "needs-good", "notes"] and ids.index("good") < ids.index("needs-good")


def setup():
    lst = pathlib.Path(HOME) / "list.json"
    rows = []
    for n, i, v in [("good", "good", "1.0.0"), ("needs-good", "needs-good", "1.0.0"), ("notes", "notes", "1.0.0"), ("throws", "throws", "1.0.0")]:
        data = f(n).read_bytes()
        (pathlib.Path(HOME) / f"{n}.blx").write_bytes(data)
        rows.append({"id": i, "version": v, "file": f"{n}.blx", "sha256": hashlib.sha256(data).hexdigest()})
    kits = [{"id": "both", "name": "Both", "extensions": ["needs-good", "notes"]}, {"id": "bad", "name": "Bad", "extensions": ["notes", "throws"]},
            {"id": "gone", "name": "Gone", "extensions": ["nowhere"]}]
    lst.write_text(json.dumps({"format": 1, "extensions": rows, "kits": kits}))
    d = ("--directory", lst)

    c, r = blx("kit", *d)
    check("lists kits", c == 0 and len(r["data"]["kits"]) == 3, r)
    c, r = blx("kit", "both", "--dry-run", *d)
    check("kit dry run", c == 0 and in_order(r["data"]["would_install"]) and exts() == {}, r)
    c, r = blx("kit", "bad", *d)
    check("a kit is all or nothing", c == 1 and exts() == {} and up(), r)
    c, r = blx("kit", "gone", *d)
    check("a kit with an unknown extension changes nothing", c == 1 and exts() == {}, r)
    c, r = blx("kit", "both", *d)
    check("a kit brings what it needs, in order", c == 0 and in_order(r["data"]["installed"]) and all(e[1] for e in exts().values()), r)
    mine = pathlib.Path(HOME) / "mine.json"
    c, r = blx("kit", "save", mine, *d)
    check("kit save", c == 0 and [set(e) for e in json.loads(mine.read_text())["extensions"]] == [{"id", "version"}] * 3, r)
    c, r = blx("undo", "--yes")
    check("one undo takes the kit back", c == 0 and exts() == {} and up(), r)
    c, r = blx("kit", mine, *d)
    check("the saved kit installs again", c == 0 and len(exts()) == 3, r)
    blx("undo", "--yes")
    c, r = blx("install", "needs-good", *d)
    check("installing by name brings its need", c == 0 and set(exts()) == {"good", "needs-good"}, r)

    c, r = blx("ready", "2.4.0")
    check("ready for 2.4", c == 0, r)
    c, r = blx("ready", "3.0.0")
    check("not ready for 3.0", c == 1 and "needs-good" in json.dumps(r), r)
    c, r = blx("ready", "x;id")
    check("odd version is refused", c == 1 and "not a panel version" in r["error"], r)

    c, r = blx("doctor", "--find")
    check("find needs a person when the panel is up", c == 1 and "terminal" in r["error"], r)
    box("cd /app && php artisan p:extension:install /tmp/ext/notes.blx --enable -n; php artisan p:extension:install /tmp/ext/kills.blx --enable -n")
    check("bench: the panel is down", not up())
    c, r = blx("doctor", "--find")
    check("find names it and brings the panel back", c == 0 and r["data"]["cause"] == "kills" and up() and not exts()["kills"][1]
          and all(exts()[i][1] for i in ("good", "needs-good", "notes")), r)
    blx("remove", "kills")

    subprocess.run(["docker", "exec", "-u", "0", BOX, "sh", "-c", "mkdir -p /app/extensions/.locks; touch /app/extensions/.locks/packages; chown -R root /app/extensions/.locks; chmod 700 /app/extensions/.locks"])
    c, r = blx("install", f("clean-style"))
    check("foreign files are explained", c == 1 and "doctor --fix" in json.dumps(r) and "clean-style" not in exts(), r)
    c, r = blx("doctor")
    check("doctor sees foreign files", "doctor --fix" in json.dumps(r), r)
    c, r = blx("doctor", "--fix")
    check("doctor --fix", c == 0 and r["data"]["fixed"] > 0, r)
    c, r = blx("install", f("clean-style"))
    check("then it installs", c == 0, r)


def build():
    os.chdir(HOME)
    for t in ["message", "page", "full", "backend"]:
        c, r = blx("create", f"demo-{t}", "--template", t)
        check(f"create {t}", c == 0, r)
        c, r = blx("package", f"demo-{t}")
        check(f"package {t}", c == 0 and len(r["data"]["sha256"]) == 64, r)
        c, r = blx("install", f"demo-{t}/demo-{t}-0.1.0.pteroext")
        check(f"install {t}", c == 0 and exts()[f"demo-{t}"] == ("0.1.0", True, ""), r)
    c, r = blx("create", "demo-page")
    check("create never overwrites", c == 1, r)
    c, r = blx("create", "Bad Name")
    check("create refuses odd names", c == 1, r)
    provider = pathlib.Path(HOME) / "demo-page/src/DemoPageProvider.php"
    was = provider.read_text()
    dev = subprocess.Popen([BLX, "dev", "demo-page"], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8")
    seen = []

    def until(word):
        for line in dev.stdout:
            seen.append(line)
            if word in line:
                return True
        return False
    # Without an end a word that never comes would hold the whole suite.
    end = threading.Timer(240, dev.kill)
    end.start()
    ok = until("Waiting")
    provider.write_text(was.replace("DemoPageProvider extends", "DemoPageProvider extens"))
    ok = ok and until("DemoPageProvider.php") and up() and exts()["demo-page"][1]
    check("dev: a mistake in PHP names its file and never reaches the panel", ok and "extens " not in box("cat /app/extensions/demo-page/src/DemoPageProvider.php"), seen)
    provider.write_text(was.replace("DemoPageProvider extends ExtensionProvider", "DemoPageProvider extends \\Not\\There"))
    ok = until("last working version") and up() and exts()["demo-page"][1]
    check("dev: a save that does not start goes back", ok, seen)
    provider.write_text(was + "// saved\n")
    ok = until("Waiting")
    end.cancel()
    dev.kill()
    check("dev: the next save is installed", ok and "// saved" in box("cat /app/extensions/demo-page/src/DemoPageProvider.php"), seen)
    os.chdir(HERE)


def worn():
    return blx("theme")[1]["data"]["active"]


def seen(word):
    return word in box("curl -s http://127.0.0.1/")


def themes():
    os.chdir(tempfile.mkdtemp(prefix="byp-themes-"))
    here = pathlib.Path.cwd()
    blx("install", HERE.parent / "extensions/announcements")
    blx("create", "e2e-look", "--template", "theme")
    c, r = blx("theme", "./e2e-look")
    check("a theme file is installed and shown in one step", c == 0 and worn() == "e2e-look" and seen('data-theme="e2e-look"'), r)
    blx("undo", "--yes")
    check("one undo takes both back", worn() == "classic" and "e2e-look" not in exts(), exts())
    blx("theme", "./e2e-look"), blx("theme", HERE / "harbor")
    check("change from one theme to another", worn() == "harbor" and "e2e-look" in exts())
    blx("undo", "--yes")
    check("undo wears the one before", worn() == "e2e-look")
    c, r = blx("off", "e2e-look")
    check("off: the panel is back in its own look", c == 0 and worn() == "classic" and not exts()["e2e-look"][1], r)
    blx("undo")
    check("undo of off wears it again", worn() == "e2e-look" and exts()["e2e-look"][1])
    c, r = blx("off", "--all")
    check("off --all works with a theme on", c == 0 and worn() == "classic", r)
    c, r = blx("on", "--all")
    check("on --all wears it again", c == 0 and worn() == "e2e-look", r)
    look = here / "e2e-look/extension.json"
    look.write_text(look.read_text().replace("0.1.0", "0.2.0"))
    c, r = blx("install", "./e2e-look")
    check("a new version of the theme that is on", c == 0 and worn() == "e2e-look" and exts()["e2e-look"][0] == "0.2.0", r)
    c, r = blx("theme", "announcements")
    check("an extension is no theme", c != 0 and worn() == "e2e-look", r)
    c, r = blx("theme", "classic")
    check("classic", c == 0 and worn() == "classic" and seen('data-theme="classic"'), r)

    css = here / "e2e-look/dist/theme.css"
    good = css.read_text(encoding="utf-8")
    css.write_text(good + "\n.dark { --background: #101010; --foreground: #111111; }\n.light { --background: #fefefe; --foreground: #ffffff; }\n", encoding="utf-8")
    c, r = blx("validate", "e2e-look")
    check("text nobody can read", c != 0 and "Nobody can read" in (r["error"] or ""), r)
    css.write_text(good, encoding="utf-8")

    blx("create", "e2e-shape", "--template", "layout")
    shape = here / "e2e-shape"
    c, r = blx("dev", "e2e-shape", "--once")
    check("a rebuilt panel is built, installed and shown", c == 0 and worn() == "e2e-shape" and seen('data-theme="e2e-shape"'), r)
    inside = box("cd /app/extensions/e2e-shape && find . -type f")
    check("sources and tools stay with the developer", "client.js" in inside and not any(w in inside for w in (".tsx", "node_modules", ".kit", "package.json")), inside)
    os.chdir(shape)
    c, r = blx("take", "page.server.files")
    check("take a part", c == 0 and (shape / "src/views/server/files/FilesPage.tsx").is_file(), r)
    c, r = blx("take", "page.server.files")
    check("take it twice", c != 0 and "already yours" in r["error"], r)
    c, r = blx("take", "server.powers")
    check("take a part that is not there", c != 0 and "server.power?" in r["error"], r)
    c, r = blx("validate")
    check("validate a rebuilt panel", c == 0, r)

    def broken(name, file, old, new, says):
        place = shape / file
        good = place.read_text(encoding="utf-8")
        assert old in good, (file, old)
        place.write_text(good.replace(old, new, 1), encoding="utf-8")
        c, r = blx("validate")
        check(name, c != 0 and says in (r["error"] or ""), r)
        place.write_text(good, encoding="utf-8")
    frame, grid = "src/views/Frame.tsx", "src/views/ServerGrid.tsx"
    broken("a part where it cannot work", frame, "<View name='app.search' />", "<View name='app.search' /><View name='server.power' />", "It only works on server pages")
    broken("a lost place for extensions", grid, "<Slot name='dashboard.after' />", "", "dashboard.after")
    broken("a mistake in the code", grid, "model.scope", "model.scoop", "scoop")
    broken("Tailwind that does not run", "postcss.config.mjs", "'@tailwindcss/postcss': {}", "", "Tailwind did not run")
    broken("a file that does not build", frame, "return (", "return ((", "Frame.tsx")
    os.chdir(here)
    blx("theme", "classic"), blx("remove", "e2e-shape"), blx("remove", "e2e-look")
    check("all themes removed", set(exts()) == {"announcements"}, exts())
    os.chdir(HERE)


def ask(*asks):
    r = subprocess.run(["docker", "exec", "-i", "-u", "nginx", "-e", "ASKS=" + json.dumps(asks), BOX, "php"],
                       input=(HERE / "ask.php").read_text(encoding="utf-8"), capture_output=True, text=True, encoding="utf-8")
    if "ANSWERS" not in r.stdout:
        return [[0, r.stdout[-400:] + r.stderr[-400:], ""] for _ in asks]
    return json.loads(r.stdout.split("ANSWERS")[1])


def artisan(*words):
    r = subprocess.run(["docker", "exec", "-u", "nginx", BOX, "php", "artisan", *words, "--no-ansi"], capture_output=True, text=True, encoding="utf-8")
    return r.returncode, r.stdout + r.stderr


def conf():
    """Extensions written as conf.yml, and extensions of v1 brought over."""
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-conf-", dir=str(pathlib.Path(BLX).parent)))
    before = os.getcwd()
    os.chdir(here)
    code, r = blx("init", "my-tool", "--template", "full")
    check("init writes a project", code == 0 and (here / "my-tool/conf.yml").is_file(), r)
    project = here / "my-tool"
    (project / "public").mkdir()
    (project / "public/a.js").write_text("// {identifier}")
    (project / "public/b.php").write_text("<?php echo 1;")
    (project / "wrap.blade.php").write_text("<i id=\"wrapped\">{name}</i>")
    (project / "migrations").mkdir(exist_ok=True)
    (project / "migrations/2026_01_01_000000_my_tool.php").write_text("""<?php
use Illuminate\\Database\\Migrations\\Migration;
use Illuminate\\Support\\Facades\\Schema;
return new class extends Migration {
    public function up(): void { Schema::create('my_tool_things', fn ($t) => $t->id()); }
    public function down(): void { Schema::dropIfExists('my_tool_things'); }
};
""".replace("\\\\", "\\"))
    text = (project / "conf.yml").read_text(encoding="utf-8")
    text = text.replace('public: ""', 'public: "public"').replace('migrations: ""', 'migrations: "migrations"').replace('  wrapper: ""', '  wrapper: "wrap.blade.php"')
    (project / "conf.yml").write_text(text, encoding="utf-8")
    console = project / "console/Console.yml"
    console.write_text(console.read_text().replace('Interval: ""', 'Interval: "everyFiveMinutes"'))
    code, r = blx("build", "my-tool")
    check("build installs it", code == 0 and exts().get("my-tool") == ("1.0.0", True, ""), r)
    code, r = blx("query", "my-tool")
    check("query knows its pages", code == 0 and len(r["data"]["manifest"]["ui"]["screens"]) == 2, r)

    base = "/api/admin/extensions/my-tool"
    page, saved, again, wrong, guest, eggs, put, shared, script, out, wrapped = ask(
        ["admin", "GET", base + "/page", {}],
        ["admin", "POST", base + "/page", {"_method": "PATCH", "message": "Good <b>day</b>"}],
        ["admin", "GET", base + "/page", {}],
        ["admin", "POST", base + "/page", {"_method": "PATCH", "message": "x" * 200}],
        ["", "GET", base + "/page", {}],
        ["admin", "GET", base + "/byteprint/eggs", {}],
        ["admin", "PUT", base + "/byteprint/eggs", {"eggs": [999999]}],
        ["", "GET", "/extensions/my-tool/public/a.js", {}],
        ["", "GET", "/extensions/my-tool/public/b.php", {}],
        ["", "GET", "/extensions/my-tool/public/..%2Fextension.json", {}],
        ["", "GET", "/extensions/my-tool/byteprint/wrapper", {}],
    )
    check("the admin page shows its view", page[0] == 200 and "form-control" in page[1] and "Hello" in page[1], page)
    check("its form saves and says so", saved[0] == 200 and "Saved." in saved[1], saved)
    check("what was saved is there, harmless", "&lt;b&gt;" in json.loads(again[1])["html"], again)
    check("a wrong value is refused", wrong[0] == 422, wrong)
    check("nobody else opens it", guest[0] == 401, guest)
    check("eggs can be chosen", eggs[0] == 200 and json.loads(put[1])["chosen"] == [999999], [eggs, put])
    check("public files are served, words filled", shared[:2] == [200, "// my-tool"] and "javascript" in shared[2], shared)
    check("PHP and files outside are not", script[0] == 404 and out[0] == 404, [script, out])
    check("the wrapper is there", "wrapped" in wrapped[1] and "My Tool" in wrapped[1], wrapped)
    server = sql("select uuid from servers limit 1")
    if server:
        notes = f"/api/client/servers/{server[0]}/extensions/my-tool/notes"
        made, listed, empty, stranger, shown = ask(["admin", "POST", notes, {"text": "Good note"}], ["admin", "GET", notes, {}], ["admin", "POST", notes, {"text": ""}], ["", "GET", notes, {}],
                                                   ["admin", "GET", f"/api/client/servers/{server[0]}/extensions/my-tool/byteprint/shown", {}])
        check("its notes are written and read", made[0] == 201 and listed[0] == 200 and "Good note" in listed[1], [made, listed])
        check("an empty note and a stranger are refused", empty[0] == 422 and stranger[0] == 401, [empty, stranger])
        note = json.loads(made[1]).get("id") if made[0] == 201 else 0
        gone, twice = ask(["admin", "DELETE", f"{notes}/{note}", {}], ["admin", "DELETE", f"{notes}/{note}", {}])
        check("a note is deleted once", gone[0] == 204 and twice[0] == 404, [gone, twice])
        check("its page hides on other eggs", shown[1] == '{"shown":false}', shown)
    code, text = artisan("my-tool:hello")
    check("its command runs", code == 0 and "from My Tool" in text, text)
    check("and runs by itself", "my-tool:hello" in artisan("schedule:list")[1])
    check("its table was made", "my_tool_things" in sql("show tables"))
    check("the settings form has its fields", "greeting" in ask(["admin", "GET", base + "/settings", {}])[0][1])

    (project / "admin/view.blade.php").write_text("<p>Second</p>")
    code, r = blx("-build", "my-tool")
    check("a change arrives, written the way of v1", code == 0 and "Second" in ask(["admin", "GET", base + "/page", {}])[0][1], r)
    (project / "conf.yml").write_text(text_of(project / "conf.yml").replace('view: "admin/view.blade.php"', 'view: "../../secret"'), encoding="utf-8")
    check("conf.yml cannot leave its folder", blx("build", "my-tool")[0] == 1)
    blx("remove", "my-tool")

    code, r = blx("convert", HERE / "v1")
    check("an extension of v1 is brought over", code == 0 and r["data"]["problem"] is None, r)
    check("and what is missing is told", any("jQuery" in t for t in r["data"]["todo"]) and any("Nothing\\Here" in t for t in r["data"]["todo"]), r)
    check("a file of v1 is not installed as it is", "convert" in blx("install", "old.blueprint")[1]["error"])
    code, r = blx("build", "oldcats")
    check("it builds and runs on v2", code == 0 and exts().get("oldcats") == ("1.4.0", True, ""), r)
    page, saved, api = ask(["admin", "GET", "/api/admin/extensions/oldcats/page", {}],
                           ["admin", "POST", "/api/admin/extensions/oldcats/page", {"_method": "PATCH", "cat:name": "Tom"}],
                           ["admin", "GET", "/api/client/extensions/oldcats/cat", {}])
    check("its old page and form work", page[0] == 200 and "Tom" in json.loads(saved[1])["html"], [page, saved])
    check("its old route and class work", api[0] == 200 and "Tom" in api[1], api)
    check("the panel is up", up())
    blx("remove", "oldcats")
    os.chdir(before)


def follow(doc, project):
    """Does what a document says, word for word: files, lines of conf.yml and blx commands. Yields after every blx command."""
    text = (HERE.parent / "docs" / doc).read_text(encoding="utf-8")
    here, before = pathlib.Path("."), 0
    for block in re.finditer(r"^```(\w+)\n(.*?)^```$", text, re.S | re.M):
        kind, body, said = block[1], block[2], text[before:block.start()]
        before = block.end()
        named = re.findall(r"`([\w./-]+\.\w+)`", said.strip().split("\n\n")[-1])
        if kind == "sh":
            for line in body.splitlines():
                words = line.split()
                if words[0] == "cd":
                    here = here / words[1]
                else:
                    r = subprocess.run([BLX, *words[1:], "--json"], cwd=here, capture_output=True, text=True, encoding="utf-8", env=ENV)
                    yield line, r.returncode, r.stdout + r.stderr
                    here = here if doc != "recipes.md" else pathlib.Path(project)
        elif kind == "yaml" and "ill in" in said.split("\n\n", 1)[-1]:
            conf_yml = here / "conf.yml"
            lines = conf_yml.read_text(encoding="utf-8")
            for key, value in re.findall(r'^\s+(\w+): ("[^"]+")$', body, re.M):
                lines, n = re.subn(rf'^(\s+{key}: )""', lambda m: m[1] + value, lines, count=1, flags=re.M)
                check(f"{doc}: conf.yml has an empty {key} to fill in", n == 1)
            conf_yml.write_text(lines, encoding="utf-8")
        else:
            check(f"{doc}: a file is named before a {kind} block", len(named) >= 1, said[-200:])
            (here / named[-1]).parent.mkdir(parents=True, exist_ok=True)
            (here / named[-1]).write_text(body, encoding="utf-8")


def conf2():
    """Starts of blx init, the workflow, words, the library, what is said about code of v1. Then the panel."""
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-conf-", dir=str(pathlib.Path(BLX).parent)))
    before = os.getcwd()
    os.chdir(here)
    nowhere = {"BLX_PANEL": "docker:there-is-no-such-panel"}

    def write(path, text):
        pathlib.Path(path).parent.mkdir(parents=True, exist_ok=True)
        pathlib.Path(path).write_text(text, encoding="utf-8")

    def change(path, *pairs):
        text = pathlib.Path(path).read_text(encoding="utf-8")
        for old, new in pairs:
            if old not in text:
                check(f"{path} has {old}", False, text)
            text = text.replace(old, new)
        write(path, text)

    for kind in ("barebones", "page", "form", "console"):
        code, r = blx("init", f"a-{kind}", "--template", kind)
        ready, said = blx("validate", f"a-{kind}", env=nowhere)
        check(f"init {kind} is ready to install", code == 0 and ready == 0, [r, said])
    check("console runs every hour", "hourly" in pathlib.Path("a-console/console/Console.yml").read_text(encoding="utf-8"))
    code, r = blx("init", "a-look", "--template", "theme")
    check("init theme says blx create", code == 1 and "blx create a-look --template theme" in r["error"] and not pathlib.Path("a-look").exists(), r)
    own = "a-page"
    for name in ("byteprint", "bloxent"):
        for words in (("init", name, "--template", "page"), ("create", name)):
            code, r = blx(*words)
            check(f"{words[0]} refuses the name {name}", code == 1 and "belongs to Bloxent" in r["error"] and not pathlib.Path(name).exists(), r)
        change("a-page/conf.yml", (f'"{own}"', f'"{name}"'))
        own = name
        code, r = blx("package", "a-page", env=nowhere)
        check(f"so does conf.yml with {name}", code == 1 and "belongs to Bloxent" in str(r), r)
    fake = {"schemaVersion": 1, "id": "byteprint", "name": "Fake", "version": "9.0.0"}
    with zipfile.ZipFile("fake.blx", "w") as z:
        z.writestr("extension.json", json.dumps(fake))
    code, r = blx("install", "fake.blx")
    check("and a package made without blx", code == 1 and "belongs to Bloxent" in str(r), r)

    code, r = blx("init", "odd-one", "--template", "components", "--ci")
    flow = pathlib.Path("odd-one/.github/workflows/bloxent.yml")
    check("init --ci adds the workflow", code == 0 and 'BLX_FROM: ""' in flow.read_text(encoding="utf-8"), r)
    os.chdir("a-form")
    code, r = blx("init", "--ci")
    again, said = blx("init", "--ci")
    check("also to an extension that is there, once", code == 0 and pathlib.Path(".github/workflows/bloxent.yml").is_file() and again == 1 and "already there" in said["error"], [r, said])
    pathlib.Path(".github/workflows/bloxent.yml").rename(".github/workflows/byteprint.yml")
    code, r = blx("init", "--ci")
    check("nor beside the workflow of an older one", code == 1 and "byteprint.yml is already there" in r["error"] and not pathlib.Path(".github/workflows/bloxent.yml").exists(), r)
    made = lambda: [name for name in (".bloxent", ".byteprint") if pathlib.Path(name, "extension.json").is_file()]
    check("a new project is made in .bloxent", made() == [".bloxent"] and ".bloxent" in pathlib.Path(".gitignore").read_text(encoding="utf-8"), made())
    shutil.rmtree(".bloxent")
    pathlib.Path(".gitignore").write_text(".byteprint\n*.byp\n", encoding="utf-8")
    code, r = blx("validate", ".", env=nowhere)
    check("one that began with .byteprint keeps it", code == 0 and made() == [".byteprint"], [r, made()])
    os.chdir(here)

    # Words, flags and the library
    change("odd-one/conf.yml", ('flags: ""', 'flags: "hasInstallScript,sparkles"'), ('console: ""', 'console: "console"'), ('views: ""', 'views: "views"'), ('web: ""', 'web: "routes/web.php"'))
    write("odd-one/views/note.blade.php", "{mode} {is_target} {name}")
    write("odd-one/views/names.blade.php", "{{ $bloxent === $byteprint && $bloxent === $blueprint ? 'one library' : 'several' }}")
    write("odd-one/routes/web.php", "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/note', fn () => view('{viewcontext}.note'));\nRoute::get('/names', fn () => view('{viewcontext}.names'));\n")
    write("odd-one/console/Console.yml", '- { Signature: "ask", Description: "Asks the library", Path: "ask.php" }\n- { Signature: "names", Description: "Old and new names", Path: "names.php" }\n- { Signature: "gone", Description: "Fails", Path: "gone.php", When: "remove" }\n')
    write("odd-one/console/gone.php", "<?php\ntouch(storage_path('app/odd-one-gone'));\nthrow new RuntimeException('no');\n")
    write("odd-one/console/ask.php", """<?php
$bloxent->notifyNow('a');
$bloxent->notifyAfter(1, 'a');
$bloxent->dbSetMany('{identifier}', ['a' => 1, 'b' => [2]]);
$this->info(json_encode([$bloxent->extensionMetadata('{identifier}'), array_is_list($bloxent->extensionsConfigs()->all()), $bloxent->extensionsConfigs()[0]['info']['identifier'], $bloxent->dbGetMany('{identifier}')]));
""")
    # First what was there before 0.7, then what is there now, then both together
    write("odd-one/console/names.php", """<?php
use Bloxent\\Runtime\\oddone\\Library;
use Bloxent\\Runtime\\oddone\\Settings;
$new = fn (Library $one): bool => $one instanceof \\Byteprint\\Runtime\\oddone\\Library;
$old = fn (\\Byteprint\\Runtime\\oddone\\Library $one): bool => $one instanceof Library;
$asks = new class($byteprint) { public function __construct(public readonly \\Byteprint\\Runtime\\oddone\\Library $byteprint) {} };
$this->info(json_encode([
    $bloxent === $byteprint && $bloxent === $blueprint, $new($byteprint), $old($bloxent),
    app(Library::class) === $bloxent, app('Byteprint\\Runtime\\oddone\\Library') === $bloxent, app()->call(fn (Library $one): bool => $one === $bloxent),
    unserialize('O:33:"Bloxent\\Runtime\\oddone\\MissingOne":0:{}') instanceof __PHP_Incomplete_Class,
    serialize(new \\Bloxent\\Runtime\\oddone\\Job(['job' => 'a'])) === serialize(new \\Byteprint\\Runtime\\oddone\\Job(['job' => 'a'])),
    unserialize(str_replace('O:28:"Byteprint', 'O:26:"Bloxent', serialize(new \\Byteprint\\Runtime\\oddone\\Job(['job' => 'a'])))) instanceof \\Byteprint\\Runtime\\oddone\\Job,
    app(Settings::class)->get('a') === 1, $asks->byteprint === $bloxent,
]));
""")
    write("odd-one/components/Welcome.tsx", """import React from 'react';
import { UiAlert, UiBadge, UiDivider } from '@blueprint/ui';
import { join } from 'path';

export default function Welcome() {
    return (
        <UiAlert type='info'>
            Hello <UiBadge>{'{version}'}</UiBadge>
            <UiDivider>{join('a', 'b')}</UiDivider>
            <b>{name}</b>
        </UiAlert>
    );
}
""")
    code, r = blx("validate", "odd-one", env=nowhere)
    check("validate names file and line of a bare word", "Welcome.tsx" in str(r) and "line 10:" in str(r) and "{name}" in str(r), r)
    check("and what replaces a flag of v1", "hasInstallScript" in str(r) and "recipes" in str(r) and "sparkles" in str(r), r)
    change("odd-one/components/Welcome.tsx", ("<b>{name}</b>", "<b>{'{name}'}</b>"))
    code, r = blx("build", "odd-one")
    check("@blueprint/ui builds and installs", code == 0 and exts().get("odd-one") == ("1.0.0", True, ""), r)
    check("develop while you build", ask(["", "GET", "/extensions/odd-one/note", {}])[0][1] == "develop true Odd One", ask(["", "GET", "/extensions/odd-one/note", {}]))
    answer = ask(["", "GET", "/extensions/odd-one/names", {}])
    check("a view has the library by all its names", answer[0][1] == "one library", answer)
    said = artisan("odd-one:ask")[1].strip()
    names = artisan("odd-one:names")[1].strip()
    check("the library and its classes are one under the old and the new name", names == json.dumps([True] * 11, separators=(",", ":")), names)
    check("the rest of the library of v1 answers", said == '[null,true,"odd-one",{"a":1,"b":[2]}]', said)
    code, r = blx("package", "odd-one", env=nowhere)
    made = zipfile.ZipFile("odd-one/odd-one-1.0.0.blx" if pathlib.Path("odd-one/odd-one-1.0.0.blx").exists() else "odd-one-1.0.0.blx") if code == 0 else None
    check("package needs no panel, and is not develop", made and any(made.read(n) == b"local true Odd One" for n in made.namelist()), r)
    code, r = blx("remove", "odd-one")
    check("a clean-up that fails does not stop removal", code == 0 and exts() == {} and "gone" in box("ls /app/storage/app; rm -f /app/storage/app/odd-one-gone"), r)

    # What convert says and does
    write("cats/conf.yml", "info:\n  name: Cats\n  identifier: cats\n  version: 1.0.0\n  target: beta-2025-09\n  author: Me\nadmin:\n  view: view.blade.php\n  controller: admin.php\ndashboard:\n  css: look.css\n  components: components\n")
    write("cats/view.blade.php", "<a href='/admin/extensions/cats'>x</a><i data-a='/api/client/extensions/cats/b' data-b='/api/application/extensions/cats/b'></i>")
    write("cats/admin.php", "<?php\nnamespace Pterodactyl\\Http\\Controllers\\Admin\\Extensions\\{identifier};\nclass {identifier}ExtensionController {}\n")
    write("cats/look.css", "body { background: #000 }\n")
    write("cats/components/Components.yml", "Dashboard:\n  Serverlist:\n    BeforeContent: Cat\n")
    write("cats/components/Cat.tsx", "import React from 'react';\nexport default () => (\n  <b>{version}</b>\n);\n")
    os.mkdir("new")
    os.chdir("new")
    code, r = blx("convert", "../cats")
    todo = str(r)
    check("convert names file and line of a bare word", "Cat.tsx" in todo and "line 3" in todo, r)
    check("and says that an install refuses the styles", r["data"]["refused"] == [["look.css", ["body"]]], r)
    said = subprocess.run([BLX, "convert", "../cats", "--no-color"], cwd=pathlib.Path.cwd() / "../a-page", capture_output=True, text=True, encoding="utf-8", env=ENV).stdout
    check("and what to do about it", "blx create cats-theme --template theme" in said and said.index("Refused") < said.index("line 3"), said)
    view = pathlib.Path("cats/view.blade.php").read_text(encoding="utf-8")
    check("only addresses that differ are changed", "'/panel/{identifier}'" in view and "/api/client/extensions/cats/b" in view and "/api/application/extensions/cats/b" in view, view)
    code, r = blx("build", "cats")
    check("the install does refuse them", code == 1 and "cats" not in exts(), r)
    os.chdir(before)


def v1():
    """Four real extensions of v1. They are not part of this repository: BLX_V1 is the folder they are in."""
    found = os.environ.get("BLX_V1") or next((str(p / "upstream/v1") for p in HERE.resolve().parents if (p / "upstream/v1").is_dir()), None)
    if not found:
        return print("skipped: set BLX_V1 to a folder with darkenate, pteromonaco, redirect and todolistannounce")
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-v1-", dir=str(pathlib.Path(BLX).parent)))
    before = os.getcwd()
    os.chdir(here)
    for folder, id, extra in (("extension-darkenate", "darkenate", ["--allow-design"]), ("extension-pteromonaco", "pteromonaco", []), ("extension-redirect", "redirect", []), ("todolistannounce", "todolistannounce", [])):
        code, r = blx("convert", pathlib.Path(found) / folder)
        check(f"{id} is converted", code == 0 and r["data"]["problem"] is None, r)
        code, r = blx("build", id, *extra)
        page = ask(["admin", "GET", f"/api/admin/extensions/{id}/page", {}])[0]
        check(f"{id} runs, and its admin page opens", code == 0 and exts().get(id, ("", False, "x"))[1:] == (True, "") and page[0] == 200, [r, page])
    api = "/api/client/extensions/todolistannounce"
    made, listed, news, guest = ask(["admin", "POST", api + "/todos", {"title": "Buy milk", "priority": "high"}], ["admin", "GET", api + "/todos", {}],
                                    ["admin", "POST", api + "/announcements", {"title": "Hi", "message": "There", "severity": "info"}], ["", "GET", api + "/todos", {}])
    check("todolistannounce saves and shows", made[0] == 201 and "Buy milk" in listed[1] and news[0] == 201 and guest[0] == 401, [made, listed, news, guest])
    check("its reminders are scheduled", "todolistannounce:due-reminders" in artisan("schedule:list")[1])
    for id in ("darkenate", "pteromonaco", "redirect", "todolistannounce"):
        blx("remove", id)
    os.chdir(before)


def tutorial():
    """docs/first-extension.md, done exactly as it is written."""
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-docs-", dir=str(pathlib.Path(BLX).parent)))
    before = os.getcwd()
    os.chdir(here)
    for line, code, said in follow("first-extension.md", "server-notes"):
        check(f"tutorial: {line}", code == 0, said)
    uuid = sql("select uuid from servers limit 1")[0]
    api, page = f"/api/client/servers/{uuid}/extensions/server-notes/notes", "/api/admin/extensions/server-notes/page"
    saved, empty, listed, guest, admin_page, days, wrong = ask(
        ["admin", "POST", api, {"text": "Back up on Friday"}], ["admin", "POST", api, {"text": ""}], ["admin", "GET", api, {}], ["", "GET", api, {}],
        ["admin", "GET", page, {}], ["admin", "POST", page, {"_method": "PATCH", "days": 30}], ["admin", "POST", page, {"_method": "PATCH", "days": 0}])
    check("tutorial: a note is saved and shown", saved[0] == 201 and empty[0] == 422 and "Friday" in listed[1] and guest[0] == 401, [saved, empty, listed, guest])
    check("tutorial: the admin page counts and saves", "There are 1 notes" in admin_page[1] and "Saved." in days[1] and 'value=\\"30\\"' in days[1] and wrong[0] == 422, [admin_page, days, wrong])
    sql("update server_notes set created_at = now() - interval 31 day")
    check("tutorial: the command deletes old notes", "Deleted: 1" in artisan("server-notes:tidy")[1])
    check("tutorial: and runs daily", re.search(r"0 +0 +\* +\* +\* .*server-notes:tidy", artisan("schedule:list")[1]), artisan("schedule:list")[1])
    blx("remove", "server-notes")
    os.chdir(before)


def recipes():
    """docs/recipes.md, done exactly as it is written."""
    here = pathlib.Path(tempfile.mkdtemp(prefix="byp-docs-", dir=str(pathlib.Path(BLX).parent)))
    before = os.getcwd()
    os.chdir(here)
    for line, code, said in follow("recipes.md", "my-recipes"):
        check(f"recipes: {line}", code == 0, said)
    code, r = blx("build", "my-recipes")
    check("recipes: they build and install", code == 0, r)
    api = "/api/client/extensions/my-recipes/welcome"
    first = ask(["admin", "GET", api, {}])[0]
    check("recipes: first data and the file are there", first[0] == 200 and "backup first" in first[1] and "test panel" in first[1] and "Welcome" in first[1], first)
    disk = "/app/storage/app/byteprint/my-recipes"
    box(f"echo Changed > {disk}/private/welcome.txt")
    conf_yml = here / "my-recipes/conf.yml"
    conf_yml.write_text(conf_yml.read_text(encoding="utf-8").replace("1.0.0", "1.1.0"), encoding="utf-8")
    code, r = blx("build", "my-recipes")
    after = ask(["admin", "GET", api, {}])[0]
    check("recipes: an update keeps tables and files", code == 0 and "Changed" in after[1] and after[1].count("backup first") == 1, [r, after])
    sql("insert into my_recipes_tips (text, created_at) values ('Old', now() - interval 2 year)")
    check("recipes: the command tidies", "Deleted: 1" in artisan("my-recipes:tidy")[1])
    blx("off", "my-recipes")
    check("recipes: turning off cleans nothing up", sql("select count(*) from my_recipes_tips") == ["2"])
    blx("on", "my-recipes")
    code, r = blx("remove", "my-recipes")
    check("recipes: only its own tables went", "Pending" not in artisan("migrate:status")[1] and up())
    check("recipes: removal cleans up", code == 0 and sql("show tables like 'my_recipes%'") == [] and box(f"find {disk} -type f") == ""
          and sql("select count(*) from migrations where migration like '%my_recipes%'") == ["0"], [r, sql("show tables like 'my_recipes%'"), box(f"find {disk}")])
    code, r = blx("undo", "my-recipes")
    check("recipes: undo makes the tables again", code == 0 and sql("select count(*) from my_recipes_tips") == ["2"], r)
    blx("remove", "my-recipes")
    os.chdir(before)


def text_of(path):
    return path.read_text(encoding="utf-8")


def noted(key):
    raw = subprocess.run(["docker", "exec", "-e", "MYSQL_PWD=bench", f"{PROJECT}-database-1", "mariadb", "-uroot", "panel", "-Nrse",
                          f"select value from extension_settings where extension = 'byteprint' and `key` = '{key}'"], capture_output=True, text=True, encoding="utf-8").stdout
    value = json.loads(raw) if raw.strip() else None
    return json.loads(value) if isinstance(value, str) else value


def admin():
    c, r = blx("admin", "--only-tool")
    check("the section is installed", c == 0 and exts()["byteprint"][1:] == (True, ""), r)
    check("it knows its own arrival", noted("state")["points"][0]["command"] == "install byteprint", noted("state"))
    c, r = blx("admin", "--only-tool")
    check("a second time changes nothing", c == 0 and r["data"]["changed"] is False, r)
    # The page updates itself too. A blx that is older by then leaves it alone.
    own = r["data"]["version"]
    box(f"sed -i 's/\"version\": *\"{own}\"/\"version\": \"99.0.0\"/' extensions/byteprint/extension.json")
    c, r = blx("admin", "--only-tool")
    check("a newer page stays", c == 0 and r["data"] == {"id": "byteprint", "version": "99.0.0", "changed": False}, r)
    # The page writes down what it installs, so the doctor does not take it for a change by hand.
    check("the doctor sees a change by hand", "byteprint" in json.dumps(blx("doctor")[1]["data"]["fixes"]))
    look = "require 'vendor/autoload.php'; (require 'bootstrap/app.php')->make(Illuminate\\Contracts\\Console\\Kernel::class)->bootstrap(); Byteprint\\Admin\\Before::print('byteprint', '/app/extensions/byteprint');"
    box(f'php -r "{look}"')
    check("and knows what the page did itself", blx("doctor")[1]["data"]["fixes"] == [], box("cat var/byteprint-before/prints.json"))
    box("rm -rf var/byteprint-before")
    box(f"sed -i 's/\"version\": *\"99.0.0\"/\"version\": \"{own}\"/' extensions/byteprint/extension.json")
    place = pathlib.Path(tempfile.mkdtemp())
    c, r = blx("admin", place)
    file = place / f"bloxent-{own}.pteroext"
    check("the page as a file", c == 0 and r["data"]["sha256"] == hashlib.sha256(file.read_bytes()).hexdigest() and "src/Work.php" in zipfile.ZipFile(file).namelist(), r)
    blx("install", HERE.parent / "extensions/announcements")
    blx("off", "announcements")
    check("it sees every change", [p["command"] for p in noted("state")["points"][:2]] == ["off announcements", "install announcements"], noted("state"))
    blx("install", f("throws"))
    check("it sees what did not work", noted("state")["points"][0]["result"] == "failed", noted("state")["points"][0])
    blx("doctor")
    check("it sees the doctor", noted("doctor")["fixes"] == [], noted("doctor"))
    c, r = blx("kit", "save", str(pathlib.Path(tempfile.mkdtemp()) / "mine.json"))
    check("it is no part of a kit", c != 0 and "nothing to save" in r["error"], r)

    codes = subprocess.run(["docker", "exec", "-i", "-u", "nginx", BOX, "php"], input=(HERE / "who.php").read_text(encoding="utf-8"), capture_output=True, text=True, encoding="utf-8").stdout
    answers = [line.split(" ", 3) for line in codes.splitlines()]
    check("only administrators may read it", answers[:5] == [["200", "403", "401", name] for name in ("notes", "icons", "one/byteprint", "health", "log")], codes)
    check("nobody gets out of the folder of an extension", len(answers) == 11 and all(a[0] == "404" and "200" not in a[:3] for a in answers[5:]), codes)
    blx("remove", "announcements")
    c, r = blx("remove", "byteprint")
    check("it can be taken out", c == 0 and "byteprint" not in exts(), r)
    c, r = blx("undo")
    check("and brought back", c == 0 and "byteprint" in exts(), r)

    # People type and read bloxent, scripts and the panel keep byteprint
    word = lambda text: re.search(r"(?<![\w./-])byteprint(?![\w/-])", text)
    c, r = blx("query", "bloxent")
    check("query knows it by its new name", c == 0 and r["data"]["id"] == "byteprint", r)
    for words in (["list"], ["info"], ["history"], ["doctor"], ["query", "bloxent"], ["off", "bloxent", "--dry-run"], ["off", "--all", "--dry-run"], ["remove", "bloxent", "--dry-run"], ["undo", "--dry-run"], ["admin", "--only-tool"], ["install", "bloxent"], ["update", "nothing-here"]):
        c, text = told(*words)
        check(f"{' '.join(words)} says bloxent", c == (words[0] == "update") and not word(text), text)
    check("list and history have it", "bloxent" in told("list")[1] and "install bloxent" in told("history")[1], told("history")[1])
    c, r = blx("off", "bloxent")
    check("off takes the new name, and answers a script with the old one", c == 0 and r["data"]["id"] == "byteprint" and exts()["byteprint"][1] is False, r)
    c, r = blx("on", "byteprint")
    check("on still takes the old one", c == 0 and exts()["byteprint"][1] is True, r)
    c, r = blx("remove", "bloxent", "byteprint")
    check("both together are one named twice", c == 1 and "named twice" in r["error"] and "byteprint" in exts(), r)
    c, r = blx("remove", "bloxent")
    check("remove takes the new name", c == 0 and "byteprint" not in exts(), r)
    c, text = told("remove", "bloxent")
    check("and says it when there is none", c == 1 and "bloxent is not installed" in text, text)
    c, r = blx("undo", "bloxent")
    check("undo finds it by the new name", c == 0 and "byteprint" in exts(), r)
    blx("remove", "byteprint")
    c, r = blx("install", "bloxent")
    check("install brings the page and nothing else", c == 0 and list(exts()) == ["byteprint"], [r, exts()])
    # Somebody else's extension of that name is that one
    theirs = pathlib.Path(tempfile.mkdtemp()) / "theirs.blx"
    with zipfile.ZipFile(theirs, "w") as z:
        z.writestr("extension.json", json.dumps({"schemaVersion": 1, "id": "bloxent", "name": "Theirs", "version": "1.0.0"}))
    blx("install", theirs)
    c, text = told("list")
    check("beside an extension that is really called so, both keep their own name", c == 0 and word(text) and "bloxent" in text, text)
    c, r = blx("remove", "bloxent")
    check("and that one is meant", c == 0 and list(exts()) == ["byteprint"], [r, exts()])
    blx("remove", "byteprint")


def owners():
    """Backup and restore, uploads in settings, missing page files, folders without a mount, a v1 panel."""
    keep = pathlib.Path(tempfile.mkdtemp(prefix="byp-backup-"))
    png = "89504e470d0a1a0a"
    shot = "a" * 40 + ".png"
    place = "/app/storage/app/private/extension-files/good"
    value = json.dumps(shot)

    def upload():
        box(f"mkdir -p {place} && printf '\\211PNG\\r\\n\\032\\n' > {place}/{shot}")
        sql(f"insert into extension_settings (extension, `key`, value) values ('good', 'picture', '{value}')")

    def there():
        return box(f"od -An -tx1 {place}/{shot} 2>/dev/null | tr -d ' \\n'") == png

    sql("update users set name_first='Bench' where username='admin'")

    # Uploads in the settings survive a remove
    blx("install", f("good"))
    upload()
    check("bench: the upload is there", there())
    c, r = blx("remove", "good")
    check("bench: the panel deletes the upload", c == 0 and not there(), r)
    c, r = blx("undo", "good", "--with-database", "--yes")
    check("undo brings the upload and its setting back", c == 0 and there() and sql("select value from extension_settings where extension='good'") == [value], r)

    # Page files
    blx("install", f("clean-style"))
    pages = "/app/public/assets/extensions/clean-style"
    box(f"rm {pages}/$(cat {pages}/_current)/client.js")
    c, r = blx("doctor")
    check("doctor misses page files", "blx doctor --fix" in json.dumps(r["data"]["fixes"]) and "clean-style" in json.dumps(r["steps"]), r)
    c, r = blx("doctor", "--fix")
    code = box(f"curl -s -o /dev/null -w '%{{http_code}}' http://127.0.0.1/assets/extensions/clean-style/$(cat {pages}/_current)/client.js")
    check("and its fix publishes them", c == 0 and r["data"]["published"] == ["clean-style"] and code == "200", [r, code])

    # Backup
    key = box("cd /app/var && cp -p .env .env.bench && sha256sum .env")
    secret = box("cat /app/var/.env").split('"')[1]
    c, r = blx("backup", keep, "--dry-run")
    check("backup dry run writes nothing", c == 0 and list(keep.iterdir()) == [], r)
    c, r = blx("backup", keep)
    file = pathlib.Path(r["data"]["file"])
    check("backup", c == 0 and file.is_file() and r["data"]["extensions"] == ["clean-style", "good"] and r["data"]["uploads"] == 1, r)
    check("it shows no secrets", secret not in json.dumps(r) and "secrets" in subprocess.run([BLX, "backup", keep], env=ENV, capture_output=True, text=True, encoding="utf-8").stdout)
    check("no folder, no backup", blx("backup", keep / "nowhere")[0] == 1)

    def change(name, edit=None, extra=None):
        out = keep / name
        with tarfile.open(file) as old, tarfile.open(out, "w:gz") as new:
            for m in old:
                data = old.extractfile(m).read() if m.isfile() else b""
                data = edit(m.name, data) if edit else data
                m.size = len(data)
                new.addfile(m, io.BytesIO(data))
            if extra:
                new.addfile(extra)
        return out

    # Change everything
    blx("remove", "clean-style")
    box(f"rm {place}/{shot}; echo later > {place}/later.txt")
    sql("create table bench_later (id int); update users set name_first='Later' where username='admin'")
    folders = "cd /app && stat -c '%a %U' extensions public/assets/extensions storage/app storage/app/private"
    modes = box(folders)

    def later():
        return list(exts()) == ["good"] and sql("show tables like 'bench_%'") == ["bench_later"] and sql("select name_first from users where username='admin'") == ["Later"] and box(f"ls {place}").split() == ["later.txt"]

    # Archives that are not what they seem
    link = tarfile.TarInfo("extensions/good/link")
    link.type, link.linkname = tarfile.SYMTYPE, "/etc/passwd"
    for name, extra in [("outside", tarfile.TarInfo("extensions/../../tmp/x")), ("link", link), ("other", tarfile.TarInfo("artisan"))]:
        c, r = blx("backup", "restore", change(f"{name}.tar.gz", extra=extra), "--yes")
        check(f"refuses an archive with an odd path: {name}", c == 1 and "does not belong" in r["error"], r)
    c, r = blx("backup", "restore", file)
    check("restore asks first", c == 1 and "--yes" in r["error"], r)
    c, r = blx("backup", "restore", file, "--dry-run")
    check("restore dry run", c == 0 and r["data"]["changed"] is False, r)

    # From an older panel with another key
    other = "base64:" + base64.b64encode(b"k" * 32).decode()

    def rekey(name, data):
        if name == "keys.json":
            return json.dumps({**json.loads(data), "APP_KEY": other}).encode()
        return data.replace(b"2.0.0", b"1.9.0") if name == "about.json" else data

    old = change("old.tar.gz", rekey)
    c, r = blx("backup", "restore", old, "--yes")
    check("another panel version needs its own yes", c == 1 and "--other-version" in r["error"], r)
    c, r = blx("backup", "restore", old, "--yes", "--other-version")
    check("another key needs its own yes", c == 1 and "--with-key" in r["error"] and other not in json.dumps(r), r)
    check("nothing was touched so far", later() and box("cd /app/var && sha256sum .env") == key)

    # The panel does not run with this one, so everything goes back, the key too
    kills = zipfile.ZipFile(f("kills")).read("src/KillsProvider.php").replace(b"Kills", b"Good")
    bad = change("kills.tar.gz", lambda n, d: kills if n == "extensions/good/src/GoodProvider.php" else rekey(n, d))
    c, r = blx("backup", "restore", bad, "--yes", "--other-version", "--with-key")
    check("goes back when the panel is down after it", c == 1 and "does not run" in r["error"] and later() and box("cd /app/var && sha256sum .env") == key and up(), r)

    c, r = blx("backup", "restore", old, "--yes", "--other-version", "--with-key")
    check("restore", c == 0 and up(), r)
    check("the data is back", sql("select name_first from users where username='admin'") == ["Bench"] and sql("show tables like 'bench_%'") == [])
    check("the extensions are back", exts() == {"good": ("1.0.0", True, ""), "clean-style": ("1.0.0", True, "")}, exts())
    check("the uploads are back, newer ones gone", there() and box(f"ls {place}").split() == [shot])
    check("folders keep their rights", box(folders) == modes, [modes, box(folders)])
    env = box("cat /app/var/.env")
    check("the key is taken over, the rest of .env stays", other in env and secret not in env and "HASHIDS_SALT=" in env and box("stat -c '%a %U' /app/var/.env").strip() == "640 nginx")
    check("doctor is happy with it", blx("doctor")[1]["data"]["healthy"])

    # The panel's own tables are what is broken
    c, r = blx("install", f("notes"))
    check("bench: an extension with a table", c == 0 and "bench_notes" in sql("show tables"), r)
    sql("drop table extension_settings; drop table sessions" if "sessions" in sql("show tables") else "drop table extension_settings")
    c, r = blx("undo", "notes", "--with-database", "--yes")
    check("undo with the database repairs the panel's tables", c == 0 and "extension_settings" in sql("show tables") and "bench_notes" not in sql("show tables") and "notes" not in exts() and up(), r)

    # A v1 panel, and a container without mounts
    image = subprocess.run(["docker", "inspect", "-f", "{{.Config.Image}}", BOX], capture_output=True, text=True).stdout.strip()
    v1 = f"{PROJECT}-v1"
    subprocess.run(["docker", "rm", "-f", v1], capture_output=True)
    subprocess.run(["docker", "run", "-d", "--name", v1, "--network", "none", "--entrypoint", "sh", image, "-c",
                    "cd /app && rm config/extensions.php && mkdir .blueprint && sed -i \"s/'version' => '[^']*'/'version' => '1.11.11'/\" config/app.php && touch /tmp/ready && sleep 120"], capture_output=True)
    for _ in range(20):
        if subprocess.run(["docker", "exec", v1, "test", "-f", "/tmp/ready"], capture_output=True).returncode == 0:
            break
        time.sleep(0.3)
    c, r = blx("info", "--panel", f"docker:{v1}")
    check("a v1 panel is named as one", c == 1 and "v1 panel (1.11.11) with Blueprint" in r["error"], r)
    subprocess.run(["docker", "rm", "-f", v1], capture_output=True)
    box("cd /app/var && cat .env.bench > .env && rm .env.bench && php ../artisan queue:restart")
    shutil.rmtree(keep)


REAL = "https://raw.githubusercontent.com/bloxent/list/main/extensions.json"
try:
    urllib.request.urlopen(urllib.request.Request(REAL, method="HEAD"), timeout=20).close()
except urllib.error.HTTPError:
    # Not there yet: the same list stands at the name it had until 0.6.
    REAL = "https://raw.githubusercontent.com/byteprinthq/list/main/list.json"


def listing(folder, names, spoil=()):
    """A list of test packages in a folder of this machine."""
    entries = []
    for name in names:
        data = f(name).read_bytes()
        manifest = json.loads(zipfile.ZipFile(io.BytesIO(data)).read("extension.json"))
        (folder / f"{name}.blx").write_bytes(data)
        entries.append({"id": manifest["id"], "name": manifest["name"], "version": manifest["version"], "panel": manifest["requires"].get("panel"),
                        "file": f"{name}.blx", "sha256": "0" * 64 if name in spoil else hashlib.sha256(data).hexdigest()})
    (folder / "list.json").write_text(json.dumps({"format": 1, "extensions": entries, "kits": [{"id": "small", "name": "Small", "extensions": ["needs-good"]}]}), encoding="utf-8")
    return folder / "list.json"


def whole():
    """Everything in one step: what does not work stays out, one way back, and nothing by surprise later."""
    here = pathlib.Path(tempfile.mkdtemp())
    away = {"BLX_DIRECTORY": "https://127.0.0.1:9/list.json"}
    c, r = blx("admin", "--yes", env=away)
    check("without the list the tool is there all the same", c == 0 and set(exts()) == {"byteprint"} and r["data"]["missing"], r)
    check("and the look is the panel's own", noted("state")["points"][0]["command"] == "install byteprint")
    blx("remove", "byteprint")

    # needs-good comes before good in the list, one file is not the listed one, one throws at every start, one breaks in its migration.
    mine = {"BLX_DIRECTORY": str(listing(here, ["needs-good", "good", "notes", "throws", "bad-migration", "wrong-panel", "root-one"], spoil=["root-one"]))}
    c, r = blx("admin", "--dry-run", env=mine)
    check("a dry run says it and changes nothing", c == 0 and r["data"]["disk"] > 0 and exts() == {}, r)
    c, r = blx("admin", "--yes", env=mine)
    out = dict(r["data"]["left_out"]) if c == 0 else {}
    check("what works is in", c == 0 and set(exts()) == {"byteprint", "good", "needs-good", "notes"} and up(), [r, exts()])
    check("the rest is named", set(out) == {"throws", "bad-migration", "wrong-panel", "root-one", "roost"} and "not made for panel" in out["wrong-panel"] and "not the listed one" in out["root-one"], out)
    check("one point for all of it", len([p for p in blx("history")[1]["data"]["points"] if p["command"] == "kit everything" and p["result"] == "done"]) == 1)
    check("the page knows it", noted("state")["points"][0]["result"] == "done" and noted("state")["cut"] == [], noted("state"))

    # Something new in the list, and something the owner took out
    blx("remove", "notes")
    mine = {"BLX_DIRECTORY": str(listing(here, ["needs-good", "good-1.1.0", "notes", "root-two"]))}
    c, r = blx("update", "--dry-run", env=mine)
    check("an update names what is new first", c == 0 and r["data"]["new"] == ["root-two"], r)
    c, r = blx("update", env=mine)
    now = exts()
    check("new ones come switched off, what was taken out stays out", c == 0 and now["root-two"][1] is False and "notes" not in now and now["good"][:2] == ("1.1.0", True), now)
    blx("update", env=mine)
    check("only once", exts() == now)
    c, r = blx("undo", "--yes")
    check("the update goes back alone", c == 0 and exts() == {"byteprint": now["byteprint"], "good": ("1.0.0", True, ""), "needs-good": now["needs-good"]}, [r, exts()])

    points = [p for p in blx("history")[1]["data"]["points"] if p["command"] == "kit everything"]
    c, r = blx("undo", str(points[-1]["number"]), "--yes")
    check("one undo takes all of it back", c == 0 and exts() == {} and up(), [r, exts()])

    # A kit, and an update of a panel that did not take everything
    c, r = blx("admin", "--yes", "--kit", "small", env=mine)
    check("a kit instead, with what it needs", c == 0 and set(exts()) == {"byteprint", "good", "needs-good"}, [r, exts()])
    blx("update", env=mine)
    check("then an update brings nothing unasked", set(exts()) == {"byteprint", "good", "needs-good"}, exts())
    c, r = blx("kit", "everything", "--yes", env=mine)
    check("everything later", c == 0 and {"notes", "root-two"} < set(exts()), [r, exts()])

    point = [p for p in blx("history")[1]["data"]["points"] if p["command"] == "kit everything" and p["result"] == "done"][-1]
    c, r = blx("undo", str(point["number"]), "--yes")
    check("and away again", c == 0 and set(exts()) == {"byteprint", "good", "needs-good"}, [r, exts()])
    blx("remove", "needs-good"), blx("remove", "good"), blx("remove", "byteprint")


def cutoff():
    """Killed half way, twice: each one is named, and one command clears them."""
    blx("install", f("good"), "--yes")
    for name in ("notes", "root-one"):
        run = subprocess.Popen([BLX, "install", str(f(name)), "--yes"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=ENV)
        for _ in range(200):
            if box(f"ls /app/extensions/{name} 2>/dev/null"):
                break
            time.sleep(0.05)
        run.kill()
        time.sleep(4)
    r = blx("list")[1]["data"]["extensions"]
    cut = {e["id"] for e in r if e["cut_off"]}
    check("the list names what was cut off", cut and cut <= {"notes", "root-one"}, r)
    c, r = blx("undo", "--cut-off", "--yes")
    check("one command clears it", c == 0 and set(exts()) == {"good"} and up() and not any(e["cut_off"] for e in blx("list")[1]["data"]["extensions"]), [r, exts()])
    blx("remove", "good")


def torn():
    """Killed in the middle of a restore. The way back starts at once, while the panel still copies or loads, and everything is whole afterwards."""
    clean = lambda: box("ls -d /tmp/byteprint.* 2>/dev/null") == ""
    lies = lambda: box("cd /app/storage/app && find e2e-many -type f -exec sha256sum {} + | sort | sha256sum; grep -rlw new e2e-many | wc -l; grep -rlw old e2e-many | wc -l")
    many = "$d = '/app/storage/app/e2e-many'; @mkdir($d, 0755, true); for ($i = 0; $i < 40000; $i++) file_put_contents(\"$d/$i\", \"$i %s\");"
    fill = lambda word: subprocess.run(["docker", "exec", "-u", "nginx", BOX, "php", "-r", many % word], check=True)
    blx("install", f("notes"), "--yes")
    fill("old")
    c, saved = blx("backup", HOME)
    check("a backup with 40000 uploads", c == 0, saved)
    fill("new")
    sql("create table e2e_big (id int auto_increment primary key, t varchar(200)); insert into e2e_big (t) select repeat('x', 200) from seq_1_to_400000")

    def cut(args, seen):
        said = pathlib.Path(HOME) / "torn.txt"
        with open(said, "wb") as out:
            run = subprocess.Popen([BLX, *args, "--yes"], stdout=out, stderr=out, env=ENV)
            while run.poll() is None and not box(f"pgrep -f '{seen}'").strip():
                pass
            alive = run.poll() is None
            run.kill(), run.wait()
        return alive, bool(box(f"pgrep -f '{seen}'").strip()), said.read_text("utf-8", "replace")[-700:]

    def back(what, before, notes=(True,)):
        c, r = blx("undo", "--cut-off", "--yes")
        tried = r
        way = re.search(r'blx (backup restore \S+?tar\.gz|undo \d+ --with-database)', json.dumps(r))
        check(f"{what}: --cut-off does not call it settled, and names the way", c == 1 and way, r)
        if c and way:
            c, r = blx(*way[1].split(), "--yes")
        check(f"{what}: the way back works at once", c == 0, [tried, r])
        check(f"{what}: every file is as it was", lies() == before, [before, lies()])
        check(f"{what}: so are the database and the extension", sql("select count(*) from e2e_big") == ["400000"] and ("notes" in exts()) in notes and ("bench_notes" in sql("show tables")) == ("notes" in exts()) and up(), [sql("select count(*) from e2e_big"), exts(), sql("show tables")])
        check(f"{what}: nothing stays in /tmp", clean(), box("ls -l /tmp"))

    before = lies()
    for what, seen in (("killed while it copies", "c[p] -a /tmp/byteprint"), ("killed while it loads the database", "byteprint-loa[d]")):
        alive, busy, said = cut(["backup", "restore", saved["data"]["file"]], seen)
        check(f"{what}: the panel was still at it", alive and busy, [alive, busy, said])
        back(what, before)
    blx("remove", "notes", "--yes")
    # Removing leaves the table of this one. Without it the copy is from before the first install, and shows which way was taken.
    sql("drop table bench_notes; delete from migrations where migration like '%note%'")
    c, r = blx("install", f("notes"))
    check("bench: an install that kept a copy of the database", c == 0 and "bench_notes" in sql("show tables"), r)
    alive, busy, said = cut(["undo", "notes", "--with-database"], "byteprint-loa[d]")
    check("an undo with the database, killed: the panel was still at it", alive and busy, [alive, busy, said])
    # Either way out is right, as long as files and tables agree.
    back("an undo with the database, killed", before, (True, False))
    sql("drop table e2e_big"), box("rm -rf /app/storage/app/e2e-many")
    blx("remove", "notes", "--yes")


def killed():
    """Everything in one step, killed early, in the middle and late. One command clears it, or the same line again finishes it."""
    env = {"BLX_DIRECTORY": REAL}
    again = False
    lying = lambda: int(box("ls -d /app/extensions/*/ 2>/dev/null | wc -l") or 0)
    for at in (1, 15, 35, 15, 30):
        run = subprocess.Popen([BLX, "admin", "--yes"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**ENV, **env})
        while lying() < at and run.poll() is None:
            time.sleep(0.2)
        check(f"killed at {at} or more", run.poll() is None)
        run.kill()
        if not again:
            time.sleep(20)
            there = lying()
            cut = {e["id"] for e in blx("list")[1]["data"]["extensions"] if e["cut_off"]}
            check(f"with {there} there the panel opens and the list names them", up() and cut, [there, cut])
        if at == 15 and again:
            c, r = blx("admin", "--yes", env=env)
            check("the same line again finishes it", c == 0 and len(exts()) > 40 and up() and not any(e["cut_off"] for e in blx("list")[1]["data"]["extensions"]), [r, len(exts())])
            c, r = blx("undo", "--yes")
        else:
            # At once: the panel may still be busy with what it was told before.
            c, r = blx("undo", "--cut-off", "--yes")
        time.sleep(15)
        check("one command clears it, and nothing comes after", c == 0 and exts() == {} and lying() == 0 and up(), [r, exts(), lying()])
        check("and nothing of it stays in /tmp", box("ls -d /tmp/byteprint.* 2>/dev/null") == "", box("ls -l /tmp"))
        again = True


def many(cuts=False):
    """Several at once behind one way back: updates and installs, with a bad one, with one that is off, with a theme. cuts: the same cut off at several places."""
    here = pathlib.Path(tempfile.mkdtemp())
    letters = "abcdefghijk"

    def made(name, version, boot="", needs=None, moves=False):
        """An extension of its own, made from the good one. "many-c" 1.0.0 becomes many-c-1.0.0.blx."""
        word = "Many" + name[-1].upper()
        file = here / f"{name}-{version}.blx"
        with zipfile.ZipFile(f("good")) as old, zipfile.ZipFile(file, "w") as new:
            for n in old.namelist():
                data = old.read(n).decode().replace("Good", word).replace("'good'", f"'{name}'").replace('"good"', f'"{name}"').replace("1.0.0", version)
                if n == "extension.json":
                    data = json.loads(data)
                    data["version"], data["requires"]["extensions"] = version, needs or {}
                    data["requires"]["panel"] = "^2.0.0"
                    data = json.dumps(data)
                if boot and n.endswith("Provider.php"):
                    data = data.replace("$this->registerApiRoutes();", f"$this->registerApiRoutes(); {boot}")
                new.writestr(n.replace("Good", word), data)
            if moves:
                new.writestr("database/migrations/2026_03_01_000001_create_bench_later.php",
                             "<?php\nuse Illuminate\\Support\\Facades\\Schema;\nreturn new class extends Illuminate\\Database\\Migrations\\Migration {\n"
                             "    public function up(): void { Schema::create('bench_later', fn ($t) => $t->id()); }\n    public function down(): void { Schema::dropIfExists('bench_later'); }\n};\n")
        return file

    def lists(*files):
        rows = []
        for file in files:
            data = file.read_bytes()
            m = json.loads(zipfile.ZipFile(io.BytesIO(data)).read("extension.json"))
            rows.append({"id": m["id"], "name": m["name"], "version": m["version"], "file": file.name, "sha256": hashlib.sha256(data).hexdigest()})
        (here / "list.json").write_text(json.dumps({"format": 1, "extensions": rows}), encoding="utf-8")
        return {"BLX_DIRECTORY": str(here / "list.json")}

    def files_there():
        return box("cd /app/extensions && find . -type f | sort | xargs sha256sum | sha256sum").strip()

    rows = lambda: sql("select concat(identifier, version, enabled) from extensions order by identifier")
    begun = lambda: len(points())
    versions = lambda: {i: e[0] for i, e in exts().items()}
    needs = {"many-b": {"many-a": "^1.0"}}
    old = [made(f"many-{x}", "1.0.0", needs=needs.get(f"many-{x}")) for x in letters]

    if not cuts:
        # Several files in one line. What is needed goes in first, whatever the order.
        c, r = blx("install", old[1], old[0], *old[2:], "--yes")
        check("several files in one line", c == 0 and len(exts()) == 11 and all(e[1] and not e[2] for e in exts().values()) and [one["id"] for one in r["data"]][:2] == ["many-b", "many-a"], [r, exts()])
        check("with one point", begun() == 1 and len(points()[-1]["changes"]) == 11, points())
        c, r = blx("undo", "--yes")
        check("and one undo takes all of them out", c == 0 and exts() == {} and rows() == [] and up(), [r, exts()])
        c, r = blx("install", old[0], here / "missing.blx", "--yes")
        check("one that cannot be read stops all before the first change", c == 1 and "Nothing was changed" in r["error"] and exts() == {}, r)
        c, r = blx("install", old[0], f("kills"), old[2], "--yes")
        check("a bad file does not hold back the others", c == 1 and set(exts()) == {"many-a", "many-c"} and "kills" in r["error"] and up(), [r, exts()])
        blx("undo", "--yes")
        check("undo after that", exts() == {} and up(), exts())

    # The normal case: everything is newer, one is off, a table comes along, one has settings
    blx("install", *old, "--yes"), blx("off", "many-d")
    sql("insert into extension_settings (extension, `key`, value) values ('many-c', 'colour', '\"blue\"')")
    before, was, whole = exts(), rows(), files_there()
    new = [made(f"many-{x}", "1.1.0", needs=needs.get(f"many-{x}"), moves=x == "e") for x in letters]
    if not cuts:
        env, n = lists(*new), begun()
        c, r = blx("update", "--dry-run", env=env)
        check("a dry run names all and changes nothing", c == 0 and len(r["data"]["available"]) == 11 and rows() == was and begun() == n, r)
        c, r = blx("update", env=env)
        check("all are updated", c == 0 and sorted(r["data"]["updated"]) == sorted(before) and set(versions().values()) == {"1.1.0"} and up(), [r, exts()])
        check("the one that was off stays off", not exts()["many-d"][1] and all(e[1] for i, e in exts().items() if i != "many-d"), exts())
        check("in one step, with a copy of the database", begun() == n + 1 and points()[-1]["command"] == "update" and len(points()[-1]["changes"]) == 11 and points()[-1]["database"], points()[-2:])
        check("settings stay", sql("select value from extension_settings where extension = 'many-c'") == ['"blue"'])
        c, words = told("history")
        check("the history says it in one line", c == 0 and "update" in words, words)
        c, r = blx("undo", "--yes")
        check("one undo brings back every version, on and off", c == 0 and exts() == before and rows() == was and up(), [r, exts()])
        check("and every file as it was", files_there() == whole, box("ls /app/extensions"))
        check("the settings are still there", sql("select value from extension_settings where extension = 'many-c'") == ['"blue"'])

        # Bad ones, each of another kind, and one that needs a bad one
        for kind, boot in (("throws", "throw new \\RuntimeException('Broken on purpose');"), ("ends PHP", "exit(1);")):
            bad = [made(f"many-{x}", "1.2.0", boot=boot if x == "c" else "", needs=needs.get(f"many-{x}")) for x in letters]
            n = begun()
            c, r = blx("update", env=lists(*bad))
            now = versions()
            check(f"one that {kind} stays on its old version, the others are updated", c == 1 and now.pop("many-c") == "1.0.0" and set(now.values()) == {"1.2.0"} and exts()["many-c"][1:] == (True, "") and up(), [r, exts()])
            check("it is named, with the numbers", "10 updated, 1 kept" in r["error"] and "many-c" in json.dumps(r["steps"]).lower().replace("manyc", "many-c"), r)
            check("still one point, without the bad one", begun() == n + 1 and "many-c" not in {x["id"] for x in points()[-1]["changes"]} and len(points()[-1]["changes"]) == 10, points()[-1])
            c, r = blx("undo", "--yes")
            check("undo takes the good ones back", c == 0 and exts() == before and files_there() == whole and up(), [r, exts()])
        leads = [made("many-a", "1.2.0", boot="throw new \\RuntimeException('x');"), made("many-b", "1.2.0", needs={"many-a": "^1.2"}), made("many-c", "1.2.0")]
        c, r = blx("update", env=lists(*leads))
        check("what needs a bad one stays as well", c == 1 and [versions()[f"many-{x}"] for x in "abc"] == ["1.0.0", "1.0.0", "1.2.0"] and up(), [r, exts()])
        blx("undo", "--yes")
        check("and back", exts() == before, exts())
        c, r = blx("update", "many-a", "many-f", env=lists(*new))
        check("only those named", c == 0 and sorted(r["data"]["updated"]) == ["many-a", "many-f"] and sorted(i for i, v in versions().items() if v == "1.1.0") == ["many-a", "many-f"], [r, exts()])
        blx("undo", "--yes")

    # A theme among them that everybody sees, and the page Bloxent
    folder = os.getcwd()
    os.chdir(here)
    blx("create", "e2e-look", "--template", "theme")
    blx("package", "e2e-look")
    os.chdir(folder)
    first = next(here.rglob("e2e-look*.blx"))
    later = here / "e2e-look-0.2.0.blx"
    with zipfile.ZipFile(first) as z, zipfile.ZipFile(later, "w") as w:
        for name in z.namelist():
            w.writestr(name, z.read(name).replace(b"0.1.0", b"0.2.0") if name == "extension.json" else z.read(name))
    blx("theme", first), blx("admin", "--only-tool")
    own = exts()["byteprint"][0]
    box(f"sed -i 's/\"version\": *\"{own}\"/\"version\": \"0.5.0\"/' extensions/byteprint/extension.json")
    sql("update extensions set version = '0.5.0' where identifier = 'byteprint'")
    box("cd /app && php artisan cache:clear")
    before, whole, n = exts(), files_there(), begun()
    env = lists(*new, later)
    c, r = blx("update", env=env)
    check("theme and page come in the same step", c == 0 and exts()["e2e-look"][0] == "0.2.0" and exts()["byteprint"][0] == own and "byteprint" in r["data"]["updated"] and worn() == "e2e-look" and begun() == n + 1, [r, exts()])
    check("the page knows about it", noted("state")["points"][0]["command"] == "update" and noted("state")["cut"] == [], noted("state"))
    c, r = blx("undo", "--yes")
    check("one undo for the theme, the page and the rest", c == 0 and exts() == before and worn() == "e2e-look" and files_there() == whole and up(), [r, exts()])

    # Cut off the hard way: while it is kept, early, in the middle and at the end
    def cut(at):
        p = subprocess.Popen([BLX, "update", "--yes"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**ENV, **env})
        swapped = lambda: int(box("grep -l '\"version\": *\"1.1.0\"' /app/extensions/many-*/extension.json 2>/dev/null | wc -l") or 0)
        while p.poll() is None and (len(list(pathlib.Path(HOME).rglob("point.json"))) <= n if at == 0 else swapped() < at):
            time.sleep(0.03)
        cut_off = p.poll() is None
        p.kill(), p.wait()
        return cut_off
    for at in (0, 1, 5, 9, 11) if cuts else ():
        n = begun()
        check(f"cut off with {at} or more swapped", cut(at))
        check("the panel answers at once", up())
        time.sleep(15)
        check("and a little later", up())
        if at in (1, 9):
            c, r = blx("update", "--yes", env=env)
            check("the same line again ends it", c == 0 and set(v for i, v in versions().items() if i.startswith("many-")) == {"1.1.0"} and up() and not any(e["cut_off"] for e in blx("list")[1]["data"]["extensions"]), [r, exts()])
            c, r = blx("undo", "--yes")
        else:
            c, r = blx("undo", "--cut-off", "--yes")
        check("back to exactly what was there", c == 0 and exts() == before and files_there() == whole and worn() == "e2e-look" and up(), [r, exts()])
        check("nothing half done is left", box("ls -d /tmp/byteprint.* /app/extensions/.previous* /app/extensions/.staged* 2>/dev/null") == "" and not blx("list")[1]["data"].get("cut_off"), box("ls -la /app/extensions"))
    blx("theme", "classic")
    c, r = blx("remove", "many-b", *[f"many-{x}" for x in letters if x != "b"], "e2e-look", "byteprint", "--yes")
    check("cleared", c == 0 and exts() == {}, [r, exts()])


def checks():
    """Mistakes are named with file and line before a panel sees them, and another author's file never slips in under a name."""
    folder = pathlib.Path(tempfile.mkdtemp())
    here = os.getcwd()

    def tool(more=None, author="Ann", version="1.0.0"):
        files = {
            "extension.json": json.dumps({"id": "e2e-shape", "name": "Shape", "version": version, "author": author, "description": "A test.", "provider": "Shape\\Main", "autoload": {"Shape\\": "src/"},
                                          "requires": {"panel": "^2.0", "php": "^8.3", "sdk": "^2.0"}}),
            "src/Main.php": "<?php\nnamespace Shape;\nclass Main extends \\Pterodactyl\\Extensions\\ExtensionProvider\n{\n    public function boot(): void\n    {\n        $this->registerApiRoutes();\n    }\n}\n",
            "routes/client.php": "<?php\nuse Illuminate\\Support\\Facades\\Route;\nRoute::get('/a', fn () => ['a' => 1]);\n", **(more or {})}
        place = folder / f"{len(list(folder.iterdir()))}"
        for name, text in files.items():
            (place / name).parent.mkdir(parents=True, exist_ok=True)
            (place / name).write_text(text, encoding="utf-8")
        return place

    def at(place, *words, env=None):
        os.chdir(place)
        try:
            return blx(*words, env=env)
        finally:
            os.chdir(here)

    def packed(place):
        file = place / "raw.blx"
        with zipfile.ZipFile(file, "w") as z:
            for path in [p for p in place.rglob("*") if p.is_file() and p != file]:
                z.write(path, path.relative_to(place).as_posix())
        return file

    good = tool()
    c, r = at(good, "validate")
    check("a good one passes", c == 0, r)
    slip = tool({"routes/client.php": "<?php\n\n$a = [1, 2;\n"})
    for word in ("validate", "package"):
        c, r = at(slip, word)
        check(f"a PHP mistake stops blx {word} with file and line", c != 0 and "routes/client.php" in r["error"] and "line 3" in r["error"], r)
    check("and nothing was packed", not list(slip.glob("*.blx")))
    c, r = at(good, "validate", env={"BLX_PHP": "none"})
    check("without PHP it still checks the rest", c == 0, r)
    late = "<?php\nfinal abstract class Late {}\n"
    c, r = at(tool({"src/Late.php": late, "src/Twice.php": "<?php\nfunction a() {} function a() {}\n"}), "validate")
    check("one that only shows when it is compiled as well", c != 0 and "src/Late.php, line 2" in r["error"] and "src/Twice.php, line 2" in r["error"] and "/tmp/" not in r["error"], r)
    rows = "".join(f"    ['id' => {n}, 'name' => 'thing {n}', 'x' => [1, 2, {n}]],\n" for n in range(60000))
    c, r = at(tool({"src/data.php": f"<?php\nreturn [\n{rows}];\n"}), "validate")
    check("a very large file is read too", c == 0 and any("reads every file" in json.dumps(s) for s in r["steps"]), r)
    c, r = at(tool({"src/Run.php": "<?php\nfile_put_contents('/tmp/byp-ran', 'x'); echo 'RAN'; exit(3);\n", "resources/stubs/Model.php": "<?php\nclass {{ class }} {}\n",
                    "src/Odd.php": "<?php namespace Shape; use Shape\\Small; #[\\AllowDynamicProperties] final class Odd {}\n/*\nuse Shape\\Gone;\n*/\n", "src/Small.php": "<?php namespace Shape; class Small {}\n"}), "validate")
    check("a healthy one written in another way passes, and nothing of it is run", c == 0 and "RAN" not in json.dumps(r) and not pathlib.Path("/tmp/byp-ran").exists(), r)
    c, r = at(tool({"src/Main.php": "<?php\nnamespace Shape;\nclass Other {}\n"}), "validate", env={"BLX_PHP": "none"})
    check("a provider that is not there", c != 0 and "Main" in r["error"], r)

    # What no check can see: the panel says it, and blx says where.
    broken = tool({"routes/client.php": "<?php\n\n\nMissing\\Thing::here();\n"})
    c, r = blx("install", packed(broken))
    check("a route file that stops the panel is named with its line", c != 0 and any("routes/client.php, line 4" in step["text"] for step in r["steps"] if step["state"] == "problem") and "e2e-shape" not in exts() and up(), r)

    c, r = blx("install", packed(good))
    check("the first author's file", c == 0, r)
    other = packed(tool(author="Bob", version="2.0.0"))
    c, r = blx("install", other, "--yes")
    check("the same name by somebody else is refused, also with --yes", c != 0 and exts()["e2e-shape"][0] == "1.0.0" and "author" in r["error"], r)
    c, r = blx("install", packed(tool(author=" ann ", version="1.1.0")), "--yes")
    check("the same author is not asked", c == 0 and exts()["e2e-shape"][0] == "1.1.0", r)
    c, r = blx("install", other, "--yes", "--new-source")
    check("who wants it says so", c == 0 and exts()["e2e-shape"][0] == "2.0.0", r)
    c, r = at(tool(author="Cy", version="3.0.0"), "build")
    check("who builds is not asked", c == 0 and exts()["e2e-shape"][0] == "3.0.0", r)
    c, r = blx("sdk", "Button")
    check("blx sdk knows its parts", c == 0 and "Button" in json.dumps(r), r)
    blx("remove", "e2e-shape")


def everything():
    """The real list. Says how long it takes, and that GitHub's counted interface is left alone."""
    import http.server
    import threading
    asked = []

    class Counts(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            asked.append(self.path)
            self.send_response(403), self.end_headers()

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Counts)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = {"BLX_GITHUB": f"http://127.0.0.1:{server.server_port}", "BLX_DIRECTORY": REAL}
    theme = lambda: blx("info")[1]["data"].get("theme")
    c, r = blx("admin", "--yes", "--kit", "minecraft", "--no-theme", env=env)
    check("a kit without the theme", c == 0 and "roost" not in exts() and "versions" in exts() and theme() == "classic", [r, exts()])
    c, r = blx("undo", "--yes")
    check("back to nothing", c == 0 and exts() == {}, r)
    begun = time.time()
    c, r = blx("admin", "--yes", env=env)
    took = time.time() - begun
    check(f"everything in {took:.0f} s with the downloads", c == 0 and len(exts()) > 40 and all(e[1] and not e[2] for e in exts().values()) and r["data"]["left_out"] == [], [r, exts()])
    check("everybody sees Roost", theme() == "roost" and up(), blx("info")[1])
    blx("update", env=env)
    check(f"GitHub was asked {len(asked)} times", len(asked) <= 5, asked)
    blx("theme", "classic")
    blx("admin", env=env), blx("update", env=env)
    check("an update never switches the theme", theme() == "classic", theme())
    blx("theme", "roost")
    first = [p["number"] for p in blx("history")[1]["data"]["points"] if p["command"] == "kit everything"][-1]
    begun = time.time()
    c, r = blx("undo", str(first), "--yes")
    check(f"one undo takes everything back, {time.time() - begun:.0f} s", c == 0 and exts() == {} and theme() == "classic" and up(), [r, exts()])


{"whole": whole, "torn": torn, "cutoff": cutoff, "killed": killed, "many": many, "cuts": lambda: many(cuts=True), "all": everything, "admin": admin, "owners": owners, "conf": conf, "conf2": conf2, "v1": v1, "tutorial": tutorial, "recipes": recipes, "safety": safety, "checks": checks, "stops": stops, "over": over, "leftovers": leftovers, "github": github, "review": review, "names": names, "data": data, "setup": setup, "build": build, "themes": themes}[PART]()
check("nothing left in /tmp", box("ls -d /tmp/byteprint.* 2>/dev/null") == "", box("ls -l /tmp"))
check("panel up", up())
print(f"\n{passed} passed, {len(failed)} failed, {time.time() - start:.0f} s", *failed, sep="\n  ")
sys.exit(bool(failed))
