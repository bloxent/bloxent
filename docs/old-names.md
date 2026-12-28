# What still says byteprint, and why

Until 0.6 Bloxent was called Byteprint, and `blx` was `byp`. What people see has the new name. What machines, databases and other
people's extensions already know kept the old one, because a new one would lose something or break somebody's work. You can rely on
these names; they will not change.

| Name | Where | Why it stays |
|---|---|---|
| `byteprint` | the page's identifier in the panel: `extensions/byteprint`, its row, settings and rights in the database, its address `/panel/byteprint`. Also in what `blx ... --json` answers and in the panel's own list of extensions | The panel knows an extension by it. Under another one it would be a new extension without your settings. `blx` calls it `bloxent` in everything it says to people |
| `Byteprint\Admin`, `Byteprint\Runtime`, `Byteprint\Extensions` | PHP: the page, and the namespaces behind `{runtime}` and `{appcontext}` | Extensions that were built before have it inside, and jobs that wait in the queue name their class. `Bloxent\Runtime\...` is there as well, see below |
| the word `byteprint` for `{engine}` | extensions made from `conf.yml` | Code may compare it |
| `byteprint.working`, `byteprint.job`, `byteprint.cancel`, `byteprint:...` | events, locks, cache, commands of the panel | Old and new extensions talk to each other through them on one panel |
| `byteprint:update`, `byteprint:look`, `byteprint:note` | commands of the page for `php artisan` | The page and `blx` call each other through them, in every pair of versions |
| `/var/lib/byteprint`, `~/.byteprint` | restore points and settings | Whoever has it keeps it. Only a machine that never had `byp` gets `/var/lib/bloxent` or `~/.bloxent` |
| `var/.byteprint-database.json`, `/tmp/byteprint.*` | notes and locks inside the panel | An older `byp` on the same panel looks there before it changes something |
| `byteprint-node`, `byteprint-proxy` | programs, services and folders of the extensions Node and Web Domains | They run on your machines under that name |
| the css classes `byp-...` | inside the page | Nobody sees them |
| `list.json` in `bloxent/list` | the list for `byp` up to 0.6, with the addresses it knows. `blx` reads `extensions.json` beside it | An older `byp` asks for exactly this file, under the old name of the organisation, and GitHub leads it there |
| `byp-linux-x86_64` and the others, `# byp` in `SHA256SUMS` | files of a release | `byp self-update` up to 0.6 asks for exactly these |

## What goes on working

- `byp` is a link to `blx`.
- `blx remove byteprint`, `blx undo byteprint` and the others mean the page, as `bloxent` does. Should another extension really be called `bloxent`
  on your panel, that one is meant, and the page is `byteprint`. New extensions cannot take either name.
- `$byteprint` and `$blueprint` are the same library as `$bloxent`, in views and in scripts of `Console.yml`.
- `Byteprint\Runtime\<yours>\Library` and the other classes behind `{runtime}` have a second name, `Bloxent\Runtime\<yours>\Library`, from the first build with 0.7.
  Both are one class: for type hints, `instanceof`, the container and jobs in the queue. Each extension has a runtime of its own in a namespace of its own, so
  several on one panel, older and newer, do not meet. The old name stays the real one, so an older build of your extension still reads what a newer one queued.
- A project with a folder `.byteprint`, or with that name in its `.gitignore` or `tsconfig.json`, goes on using it. New ones have `.bloxent`. To change over:
  write `.bloxent` in both files and delete the folder `.byteprint`; the next build makes the new one.
- `.github/workflows/byteprint.yml` goes on running. `blx init --ci` writes `bloxent.yml`, and only where neither is there.
- Every variable `BYP_...` is read when the one with `BLX_...` is not set.
- Packages may end in `.blx`, `.byp` or `.pteroext`.
- `github.com/byteprinthq/<name>` means `github.com/bloxent/<name>`: exactly this owner, nothing that only looks like it.
