# Coming from Blueprint

Blueprint is for Pterodactyl v1 and will not support v2. Bloxent does the same job on v2 and is written the same way:
`conf.yml`, `Components.yml`, `Console.yml`. It is a separate project with its own code and has nothing to do with
Blueprint or Pterodactyl.

## Bring an extension over

    blx convert my-extension.blueprint
    cd my-extension
    blx dev

`blx convert` takes a `.blueprint` file or the folder of an extension, writes a new folder and leaves yours alone. It

- moves PHP to the names v2 uses: the library, form requests, settings, routes, views;
- lets v1 components run: `@/api/http`, `ServerContext`, `useFlash`, `useStoreState`, `@/components/elements/…`, `react-router-dom`,
  `twin.macro` with `css={…}`;
- looks up every class of the panel you use, and tells you which ones v2 no longer has;
- says first if `dashboard.css` or `admin.css` repaints the panel, because an install refuses that. Such an extension is [a theme](themes.md);
- lists what is left for you: jQuery, install scripts, whole pages of the v1 admin area.

### What it leaves to you

**Bare words in scripts.** v1 filled in `{name}`, `{version}`, `{author}` and the others everywhere, also in the middle of JavaScript. There, `{name}` is
mostly a variable, so Bloxent only fills it in directly after a quote. `blx convert` and `blx validate` name the file and line
where a bare word has no variable of that name. Write `'{name}'`, or `{'{name}'}` between HTML tags in a component.
`{identifier}` is always filled in.

**Addresses.** `/api/client/extensions/…`, `/api/application/extensions/…` and `/extensions/…` are the same on v2 and stay. These change, and `convert` changes them:

| v1 | v2 |
|---|---|
| `/admin/extensions/my-extension` | `/panel/my-extension` |
| `/extensions/my-extension/file.png` from `data.public` | `{webroot/public}/file.png` |
| `/fs/extensions/my-extension/file.png` | `{webroot/fs}/file.png` |

**Install scripts.** They do not run. [Recipes](recipes.md) shows how to do each of their jobs.

**Files of the panel.** An extension of v1 could write into the panel's folder, start `bash`, or hide parts of a page by the names v1 gave its CSS classes.
On v2 none of this works: use the disk `{fs}`, a command in PHP, and [a theme](themes.md) that draws the part itself.

### Flags

| Flag of v1 | On v2 |
|---|---|
| `ignorePlaceholders` | Works in `conf.yml`. `convert` fills in or renames the words and takes it out |
| `forceLegacyPlaceholders` | `convert` turns `^#identifier#^` and `__identifier__` into today's words and takes it out |
| `hasInstallScript`, `hasRemovalScript`, `hasExportScript`, `developerEscalate…`, `developerIgnoreInstallScript` | No script runs, so there is nothing to choose |
| `developerIgnoreRebuild`, `developerKeepApplicationCache`, `developerForceMigrate` | Not needed: each extension is built alone, and new migrations always run |

### The starting points

| `blueprint -init` | Bloxent |
|---|---|
| Barebones | `blx init my-extension --template barebones` |
| Theming fundamentals | `blx create my-look --template theme`, or `layout` to rebuild pages |
| Admin configuration | `blx init my-extension --template form` |
| Working with components | `blx init my-extension --template components` |
| Console and schedules | `blx init my-extension --template console` |

It cannot know whether everything still does what you meant. Go through the pages once. And check the licence before you
share a version of somebody else's extension.

## The commands

| Blueprint | Bloxent |
|---|---|
| `blueprint -install a b`, `-remove a b` | `blx install a.blx b.blx`, `blx remove a b` |
| `-query name` | `blx query name`, all of them: `blx list` |
| `-init` | `blx init` |
| `-build`, `-watch` | `blx build`, `blx watch` |
| `-export` | `blx export`. There is no `expose`: Bloxent uploads nothing |
| `-dist` | Not needed, `blx` brings the types along |
| `-wipe` | Not needed, your folder is yours to delete |
| `-debug 100`, `-info`, `-version`, `-help` | `blx debug 100`, `blx info`, `blx version`, `blx help` |
| `source blueprint` | `source <(blx completions bash)`, also `zsh` and `fish` |
| `-upgrade` | `blx self-update` |

The old way of writing works too: `blx -install`, `-r`, `-b`, `-e` and the others.

## What is new

| | |
|---|---|
| `blx undo` | Back to before the last change, also the database |
| `blx doctor` | Finds the problem and the command that fixes it, or the extension that causes it |
| `blx off --all` | Everything off in an emergency, and back on |
| `blx lab` | A practice panel on your machine |
| `settings:` in `conf.yml` | A settings form without a view or controller |
| `requests.routers.server` | An API for one server, with the check who may see it |
| `Places:` in `Components.yml` | 159 places instead of about 50 |
| [Themes](themes.md) | Rebuild any of 78 parts of the panel, in React |

All of it: [Extensions with conf.yml](conf.md). From nothing to a finished file: [Your first extension](first-extension.md).

Not here yet: a public list of extensions. Until then you install from a file or from a list of your own.
