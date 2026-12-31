# A shop with Paymenter

[Paymenter](https://paymenter.org) sells what your panel runs. `blx` takes care of both with the same words, and of a shop alone just as well.
It needs Paymenter 1.6 or newer, installed directly or in Docker.

## Begin

You have `blx` already:

    blx shop install bloxent

You do not have it yet:

    curl -fsSL https://github.com/bloxent/bloxent/releases/latest/download/install.sh | sh -s -- --shop

This brings one page into the admin area of your shop: **Extensions, Bloxent**. From there everything goes with one press: put in, update, pause,
take out, go back. You do not need the terminal again, but you can use it.

Without a terminal: download `paymenter-bloxent-<version>.zip` from its releases and give it to Paymenter under **Extensions, Available Extensions**.

## The words

| | |
|---|---|
| `blx shop` | What is installed, and what is new |
| `blx shop search [words]` | What there is |
| `blx shop install <name>` | From the list. Also a `.zip`, a folder (`./MyNotes`) or the address of a project on GitHub |
| `blx shop update [name]` | All, or one |
| `blx shop off <name>`, `on <name>` | Pause it, and go on. Settings and data stay |
| `blx shop remove <name>` | Out, with its data |
| `blx shop undo [number]` | Back to before the last change, or before the one with this number |
| `blx shop undo --with-database` | The database goes back too. **Orders and payments since then are lost**, so it asks first |
| `blx shop kit host` | Everything a hosting of game servers needs, in one step |
| `blx shop connect` | Pairs the shop with your panel |
| `blx shop check` | Does it open, do bills and letters go out, is there room |
| `blx shop backup` | The whole shop in one encrypted file. Needs the extension Backups |

`blx` finds the shop in `/var/www/paymenter` and in Docker. Anywhere else, or when there are several: `--shop /path/to/paymenter` or `--shop docker:NAME`.

## It looks at the result

Before every change the database and the old files are copied. After it, `blx` opens the start page, the sign-in and the admin area, and reads what
Paymenter wrote into its log. Is something worse than before, that extension goes back by itself, with the tables it made, and you read why.

What this does not see: a mistake that shows only when somebody pays, or on a page of that extension. Then there is `blx shop undo`.

The last ten steps are kept. Those of the terminal lie with `blx`, those of the page in `storage/bloxent` of the shop. Each knows only its own. In Docker the
folder `storage/bloxent` goes when the container is made anew, unless you keep it in a volume.

## Shop and panel as one

    blx shop kit host

puts Bridge into both and pairs them. Then people buy in the shop, their server is made in the panel, and one sign-in opens both. With Roost on both sides they
also look alike. Nothing in the panel changes for servers that are there already.

A panel listens to one shop. A copy of your shop for trying things out cannot reach the real servers. Should another shop take its place, make a new code in the panel
under **Bridge**.

## Build one yourself

    blx shop new MyNotes
    blx shop install ./MyNotes      after every change
    blx shop pack ./MyNotes         one zip to share

You get a page for customers, a table, a setting and two languages, each in a small file that says what it is for. It is an ordinary extension of Paymenter: whoever gets
your zip needs no `blx`. For a payment provider or a server program, Paymenter's own `php artisan app:extension:create` begins it, and `pack` and `install` work the same.
Try it on a copy of your shop, not on the one with customers.

Good to know:

- `boot` runs with every page. Ask no other server there
- A listener of an event must never answer `false`. That stops all listeners after it
- Paymenter keeps quiet about an extension that cannot start and only writes it into its log. `blx shop install` and `blx shop check` read it to you
- Changes to a table always go into a new file of `database/migrations`, never into an old one
- Whatever a customer sends in, ask whose it is before you show, change or delete anything
