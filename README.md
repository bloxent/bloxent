# Byteprint

Your game panel, complete: more than fifty extensions for **Pterodactyl v2** and a look where every server is a world of its own.
Free, installed with one line, and taken back with one. By Zrzur.

![A panel with Byteprint: every server stands in the landscape of its game, with its load and its buttons](art/panel.webp)

- **For your game:** pages of their own for Rust, ARK, FiveM, Palworld, Counter-Strike 2, Garry's Mod and more, and for Minecraft versions, plugins, mods, worlds and players
- **For every server:** files, backups, settings, logs that say why it does not start, alerts, plans, statistics
- **For the owner:** tickets, roles, domains, news, a status page, many machines at once
- **In seven languages:** English, Arabic, German, French, Spanish, Russian and Chinese

[See every extension with pictures on the website](https://byteprinthq.github.io/).

> **This is young.** The first public version came out in December 2026. What it was tried with, and what not, stands under
> [Good to know before you start](#good-to-know-before-you-start). Try it on a copy of your panel first, or save one with `byp backup`.

## Install

On the Linux machine your panel is on, installed directly or in Docker:

    curl -fsSL https://github.com/byteprinthq/byteprint/releases/latest/download/install.sh | sh

Everything comes from the [releases of this repository](https://github.com/byteprinthq/byteprint/releases): the line fetches the program that GitHub built
from this source. It checks the download, puts `byp` into `/usr/local/bin` and finds your panel. Then it brings everything in one step: the page
Byteprint in the admin area, every extension of the list, and the theme Roost. Before that it says what comes, what it takes and how to go
back, and `byp undo` takes all of it back. A panel that already wears another theme keeps it.

Less, with this behind `sh`:

| | |
|---|---|
| ` -s -- --kit minecraft` | One kit instead of everything. `starter` is a small one |
| ` -s -- --no-theme` | Your panel keeps its look |
| ` -s -- --only-tool` | Only `byp` and its page |
| ` -s -- --remove` | Takes `byp` and its page out again. Your panel stays as it is |

**Without a terminal**, when you only have the website of your panel: download `byteprint-<version>.pteroext` from the
[newest release](https://github.com/byteprinthq/byteprint/releases/latest), then in the panel **Admin, Extensions, Install**, with **Enable after install**.

Either way you do this once. From then on everything happens in the panel, on the page **Admin, Byteprint**: the newest extensions, installed with
one press, updates one by one, all together or by themselves at night, your own `.pteroext` files by dropping them on the page, the version before
when you do not like the new one, and the updates of Byteprint itself.

![The page of Byteprint in the admin area: the newest extensions, each installed with one press, and a file of your own](art/page.webp)

**Health** on that page says in plain words whether what the panel stands on works, and what extensions are doing right now:

![Health: database, cache, background work, scheduler, mail, disk and files, each with a dot and a sentence](art/health.webp)

**Log** shows the panel's own log. Passwords, keys and addresses are taken out before the panel sends it:

![The log: newest first, with a search, and numbers in the place of passwords and addresses](art/log.webp)

On the machine you get any extension with the address of its page on GitHub, or by its name:

    byp install https://github.com/byteprinthq/saves
    byp install saves

## It looks at the result

The panel can install an extension by itself, but it does not look at the result: one that crashes the panel is
reported as installed. `byp` looks. If the panel is worse afterwards, everything goes back.

    $ byp install good-1.1.0.byp
    ● Package    3 files
    ● Design     keeps your theme
    ● Restore    point saved
    ● Install    Good: the panel stopped working, the page does not answer any more
    ● Good was not installed. Your panel is as it was before.

## If you run a panel

| You want | You type |
|---|---|
| Everything, with the arrow keys | `byp` |
| An extension, from GitHub, a list or a file | `byp install <link, name or file>` |
| Another look | `byp theme <file or link>` |
| The last change gone | `byp undo` |
| To know what is wrong and what fixes it | `byp doctor` |
| A panel back that is down, also when its container does not start | `byp doctor --find` |
| A panel 1.x on 2.x, with a way back | `byp move` |
| To know whether that would work, without a change | `byp move --look` |
| Database, keys, extensions and uploads in one file | `byp backup` |
| To know what works with the next panel version | `byp ready 2.1.0` |

It works through the panel's own commands and never changes the panel's own files. If the power goes in the middle of a
change, `byp undo` puts back what was half done. Extensions that would repaint your whole panel are stopped. [Everything for server owners](docs/owners.md)

## If you build

    byp init my-extension       one conf.yml, your views, PHP and React beside it
    cd my-extension
    byp dev --lab               a practice panel in Docker, and every save is shown on it
    byp package                 one file to share

- **From v1?** `byp convert old.blueprint` brings an extension over and says what it could not.
- **A theme** can change colours, or replace any part of the panel: menu, pages, cards, console, sign-in.
  Start with `byp create my-panel --template layout`.
- `byp sdk` shows what the panel gives you to build with, `byp parts` lists every part and place of the panel, `byp take` gives you the source of a part.

- [Your first extension, step by step](docs/first-extension.md)
- [conf.yml](docs/conf.md)
- [Recipes](docs/recipes.md)
- [Library](docs/library.md)
- [Work that others see](docs/shared.md)
- [Themes](docs/themes.md)
- [Directly for the panel](docs/developers.md)
- [Your own extension list](docs/lists.md)
- [Coming from Blueprint](docs/from-blueprint.md)

## Good to know before you start

- **Panel 2.0 or newer.** A panel 1.x gets there with `byp move`; every other command changes nothing on it.
- **Linux.** Tried on Debian, Ubuntu, AlmaLinux, Rocky Linux and Alpine, with the panel on the machine itself, in Docker and in Podman:
  [which version with what](docs/owners.md#what-it-was-tried-with). Every release
  is also tried on fresh Ubuntu 22.04, 24.04 (ARM) and 26.04 machines. Not tried: a machine where SELinux is on.
- **It runs as root**, because the panel's files belong to another user. The panel's own code runs as that user, not as root.
- **Extensions are programs.** They can read everything the panel can. `byp` finds mistakes, not bad intentions.
- **What it connects to:** the address you installed it from, the extension list you chose (`byp` for updates, and the panel itself when an
  administrator opens the page Byteprint, for the list and its pictures, at most every six hours), GitHub for extensions that came from
  there, and npm when you build an extension with packages. There is no tracking and nothing is sent about you.

- [Report a security problem](SECURITY.md)
- [Work on Byteprint itself](CONTRIBUTING.md)
- [Changes](CHANGELOG.md)

## Who builds it

Byteprint is a volunteer project, like [Zrzur](https://zrzur.com), the open-source chat platform it comes from. It was started in December 2026 by the
founder of Zrzur, who works on both alongside school and pays the costs personally. There is no company behind it. An update or an answer
can take a while, and we promise no dates. We read every report. [More about the project](https://github.com/byteprinthq)

Pterodactyl is a trademark of its owners; this project is not part of it.

## Licence

[PolyForm Perimeter 1.0.0 with one condition of our own](LICENSE). Copyright (c) 2026 [Zrzur](https://zrzur.com). In plain words (the licence itself is what counts):

- You may use it for free, also on a panel you earn money with.
- You may read the code, change it for yourself, and send changes back.
- You may not sell it, sell a changed version, or offer something in its place, not even for free.
- The notice with our name stays in every copy.
- The line "Byteprint by Zrzur" at the bottom of the pages stays visible. Everything here is free, and that line is how people find who makes it.
- Parts that came from others keep their own licence. They are named in the file.

The source is open to read; it is not "open source" in the sense of the Open Source Initiative, because of the third point.
