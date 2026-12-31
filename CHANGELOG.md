# Changelog

## 0.8.0

- **Your shop too.** `blx shop` does for [Paymenter](https://paymenter.org) what `blx` does for the panel: `install`, `update`, `undo`, `off`, `on`, `remove`,
  `search`, `check`, `history`. It finds the shop by itself, installed directly or in Docker
- Before every change the database and the old files are copied. An extension that makes the shop worse goes back by itself, and you read why
- `blx shop kit host` sets up shop and panel in one step, `blx shop connect` pairs the two
- The page **Bloxent** in the admin area of the shop does the same with a press. `install.sh -s -- --shop` brings it
- For builders: `blx shop new MyNotes` starts an extension for Paymenter, `blx shop install ./MyNotes` tries it, `blx shop pack ./MyNotes` makes one zip of it
- The extensions for the shop have a list of their own. Nothing changes for a panel, or for an older `blx`

## 0.7.1

- **An update of many extensions is one step.** `blx update` keeps what is there once, puts the new versions in a few at a time and looks at the panel after
  each few. One `blx undo` brings every version back, with what was on and what was off. Before, each extension had a point of its own and only the last one went back
- A new version that does not work goes back to the one before and is named with its reason. The others stay updated
- The page Bloxent comes in the same step, and goes back with it
- `blx install a b c` and several files in one line do the same: everything is checked first, then it goes in as one step
- Cut off half way, `blx update` run again takes back what it had begun and starts anew. `blx undo --cut-off` works as before
- On the page, **Update all** and the updates at night are one step too, and **History** has one press that takes the last step back
- Fixed: a visitor could get an error page in the moment in which the page Bloxent itself was replaced

## 0.7.0

- **Byteprint is called Bloxent now, and `byp` is `blx`.** Only the name changes. Your panel, settings, extensions, rights, backups and restore points stay where they are
- After `byp self-update` the program is `blx`, and `byp` goes on working as another name of it. So do `BYP_HOME` and the other variables, and packages that end in `.byp`
- New packages end in `.blx`. The page of the panel takes `.blx`, `.byp`, `.pteroext` and `.zip`
- An extension that was installed from `github.com/byteprinthq` gets its updates from `github.com/bloxent`, without a question. No other name on GitHub is treated like that
- Fixed: an extension installed straight from its GitHub address was not updated when the list offers it from that very project; `update` said that it came from another place
- The page of the panel is `bloxent` wherever you type or read a name: `blx remove bloxent`, `undo`, `update`, `install`, `show`, `on`, `off`, `query`. `byteprint`
  goes on working, and `--json` still answers with it, because the panel knows the page by it
- `blx install bloxent` and `blx update bloxent` bring the page that belongs to this `blx`, and nothing else
- For builders: the library is `$bloxent` in views, scripts and all guides, and its classes are also there as `Bloxent\Runtime\...`. `$byteprint`, `$blueprint` and
  `Byteprint\Runtime\...` are the same things and stay
- New projects are made in `.bloxent`, and `blx init --ci` writes `.github/workflows/bloxent.yml`. A project that has the older ones keeps them
- What keeps its old name inside, and why, is in [docs/old-names.md](docs/old-names.md)
- At the bottom of every page of the panel stands "Bloxent by Zrzur", once, with every look
- The licence says that this line stays visible. Everything else in it is as it was, and versions up to 0.6.0 keep the licence they came with

## 0.6.0

**For everybody**

- **Health**, a new tab of the page Byteprint: whether the database, the cache, background work, the scheduler, mail and the disk work, whether the panel can
  write its files, and what extensions are doing right now. In plain words, and it changes nothing
- **Log**, beside it: the panel's own log, newest first, to search and to filter. Passwords, keys, tokens and addresses are taken out before the panel sends it
- An extension of **another author** with the same name no longer replaces yours without asking, neither in the terminal nor on the page
- When the file of an extension's page does not arrive, its page says so and opens by itself once the file is there, instead of staying empty
- A list or a download that answers "busy" for a moment is asked again before `byp` or the page gives up, and `byp` says that it was busy
- Somebody who opened the panel in the second an update stopped it no longer switches off the good version that came back
- `byp doctor` keeps hints apart from faults. A panel with hints only is healthy

**For builders**

- **Mistakes in PHP stop `byp validate`, `byp build` and `byp package`**, with file and line. Without PHP on your computer `byp lab` or the image of the panel
  reads it. A file that stops the panel at the start is named with its line too
- **`byp build` also checks the types now**, as `byp package` always did. An extension that built with mistakes in its types stops there
- TypeScript names the file in your own folder. The version, the rights, the class of the provider and your own classes behind `use` are checked too
- **Languages**: `data.languages` in `conf.yml`, one file for each, for pages, PHP, the settings and the menu
- **`byp sdk`** shows everything `@pterodactyl/sdk` has, and `byp init` sets up your editor with its types
- **`byp lab`** has `remove`, and `--name`, `--port`, `--memory` and `--cpus` for more than one
- **Work that others see**: one shared way to say what an extension is doing, to stop it, and to ask who is at work on a server.
  `$byteprint->job()`, or three events that need nothing but the panel
- The start `full` is full: a table, a right, two languages

## 0.5.0

- **Everything from the panel.** The page Byteprint installs, updates and removes extensions itself. The terminal is needed once, to bring
  Byteprint, and not even then: `byteprint-<version>.pteroext` of this release goes in with the panel's own upload
- **Get more** shows the newest versions first, everything for one game with one press, and all others by purpose. What an extension needs
  comes along
- **Your own files.** Choose `.pteroext` files or drop them anywhere on the page. It says what is in them, what they replace and whether they are
  the ones the list names, before anything happens
- **Updates** one by one or all together, Byteprint itself too. A download must have the checksum of the list. The version before is kept, and
  comes back by itself when the new one does not start
- **Back to the version before** with one press, on the page of the extension
- **Updates at night**, by themselves, when you switch it on under History. What did not start is not tried again by itself
- History says what was changed on the page, when and by whom
- `byp doctor` knows what the page installed, and no longer takes it for a change by hand. An older `byp` leaves a newer page alone
- `byp admin <folder>` writes the page into a file for the upload

## 0.4.2

- Fixed: `byp validate` said that a theme would break when its code uses something a plugin in its own `vite.config` makes. It now draws the
  parts with the theme's own plugins, aliases and defines
- `byp move` in Docker tries beforehand what the start of 2.x will do to your nginx settings, on a copy, and names the line nginx would
  refuse. Until now that only showed in the switch, and the old panel came back after three minutes
- When the new panel does not answer in the switch, `byp move` says what its container says, not only that the old panel is back
- `byp validate` gives a hint when a job runs every minute without a question first, or uses `runInBackground`. The guide has a new part
  about work on a schedule
- `byp build` lets the styles of an extension's pages come with its pages. Until now every page of the panel loaded all of them: for Files
  37 KB, now 3 KB. Your own `vite.config` stays as it is, and nothing changes its place in the order of the styles
- `byp validate` refuses styles that make every page of the panel slow, such as `body:has(.x) main`, and gives a hint about others with
  `:has(...)` that cost time. The guide has the way around them
- When the panel is down, `byp doctor` names the extension that stops it or does not fit it first, and guesses at the last change only when
  nothing is known
- `byp validate` says why a theme does not load, with the file and what it imports. Sometimes it said only that some parts would break

## 0.4.1

0.4.0 was never published: this is the first version with what follows.

- **From 1.x to 2.x.** `byp move` takes a panel from 1.12 or newer to 2.x on the same machine, in a folder or in Docker. It prepares and
  rehearses that on a copy beside the running panel, asks, and the panel is only off for the switch. If anything is not as it was before,
  the old panel comes back by itself. `byp move --look` only looks and says what is in the way
- **And back.** `byp move back` brings the old panel back, also after a power cut in the middle, and keeps a copy of what people did in the
  new one. It checks the room for that copy before it closes anything. `byp move away` deletes what is left over. Moving was not tried on
  ARM, with Podman or with SELinux on. Known: in Docker, if your nginx settings have their own part for `/assets/` in an included file,
  the move turns back and the old panel runs again. Put that part into `panel.conf` itself first, then move
- **Everything in one step.** The install line brings the page Byteprint, every extension of the list and the theme Roost, behind one
  restore point. `--kit`, `--no-theme` and `--only-tool` bring less, `byp kit everything` does it later. If it is cut off, the same line
  puts back what was half done and starts anew
- **The page Byteprint is new.** All extensions by purpose with a search, one page for each with its settings, what needs you in plain words,
  and what else there is, with pictures
- **A panel that is down.** When the panel's container stops as soon as it starts, after a new image for example, `byp doctor`, `byp off`
  and `byp undo` still work. They run in a second container beside it for that moment, and the panel is started again afterwards
- **Newer panels.** An extension PHP cannot load on a new version of the panel is turned off by itself, instead of closing every page. The
  page Byteprint says which one and why. `byp doctor` finds it from outside when even that page cannot open
- Fixed: with a panel in Docker, 0.3.1 and 0.3.2 could stand still without a word, on `byp install` for example, when Docker lost
  the end of what `byp` handed over. That can happen on a busy machine. Nothing waits for that end any more.
  If it catches you on the way to 0.4.1: press Ctrl C and run the same command again
- `byp` is never silent for long: when nothing has moved for a minute, it says what it waits for, how long already, and whether the panel is
  closed meanwhile. A call that only looks ends after ten minutes without an answer
- `byp doctor` compares what every extension uses with what this panel and this PHP have, and names what is gone, where it is used and
  what helps. Good after a new version of the panel
- `byp move` lets nginx send the panel's files compressed. A panel that came from 1.x in Docker keeps its old settings of nginx, and
  sent three times as much on a first visit. `byp doctor` says when a panel does that, and how to change it
- `byp undo --cut-off` no longer says that nothing was cut off when it was a restore. It names the command that finishes it
- When byp itself is killed, the next change first waits until the panel has finished what it was told, also a restore, and then clears what
  was handed over from /tmp. What older versions left there is not cleared
- When the panel's database does not answer, every command says so and where it was looked for after a few seconds, not after minutes
- What was cut off is named in `byp list` and on the page, and `byp undo --cut-off` goes back over all of it
- `byp update` asks the list instead of GitHub for what the list has from the same project. GitHub allows sixty questions an hour.
  `byp install <name>` no longer calls that project another place, and what could not be asked is said in one line
- A refusal says what helps: when an extension was made for another panel or PHP, and when a list, a kit or an extension needs a newer `byp`
- `byp undo` of an update works for an extension that others need. The panel refused it, and the way back stopped half way
- The commands on the page name the panel when there are several on one machine
- With many extensions every page of the panel answers faster: what it tells the browser about them is put together once instead of twice, and
  their language files are listed without a search
- The settings of an extension stand in the reader's language on its page, when the extension has the words

## 0.3.3

- Fixed: after `byp update` brought Byteprint's own section from 0.3.1 to 0.3.2, `byp undo` said "byteprint could not be put back" and left the
  section switched off. The rest of the panel was not touched. If you see that, run `byp undo` a second time: it puts everything right
- Fixed: after such an undo, `byp update` said "Everything is up to date" and left the section at the old version
- The panel opens faster from the second visit on. Browsers asked again for every file of every extension at each visit, about a hundred with
  everything installed. Now they keep them, and a new version of an extension still shows at once

## 0.3.2

- A panel with many extensions answers about three times faster. The panel checked the description of every extension again on every
  request; with fifty extensions that was two thirds of the work of each answer. Byteprint now remembers what the panel's own check
  said until a description, the panel or PHP changes. Switching Byteprint off takes this away again
- `byp update` also brings Byteprint's own section in the panel to the version of `byp`. Before, only `byp admin` did

## 0.3.1

First public version.

- Install, update, switch, undo and remove extensions and themes, with a way back for each change
- `byp install https://github.com/name/project` takes the newest release of a project and remembers where it came from
- `byp init`, `convert`, `create`, `dev`, `parts`, `take`, `validate`, `package`, `make-list`: everything to build extensions and themes
- A change that was cut off, by a power cut or a lost connection, is found and put back with `byp undo`
- `byp doctor` finds folders the panel's installer could not delete, and deletes them when you agree
- Files of an extension that another user of the machine owns (copied in by hand, for example) are given back to the panel
  before it is updated or removed. The panel could not delete them and left hidden `.previous-` folders behind
- What people run into in another extension while `byp` installs is told, but no reason to go back any more
- `byp remove` names the tables that are really left, and says when an extension could not tidy up because it was off
- `--wait` while another `byp` works on the same panel, and exit code 3 without it
- `byp self-update`
- Whatever lies in the panel under the name of an extension is copied before an install, also when the panel cannot read it, and
  comes back exactly as it was if the install fails. Extensions the panel cannot read can be removed and brought back
- `byp undo` says what goes with an installation, asks, and keeps a copy. `byp undo <number>` goes back to a point of `byp history`
- Extensions the panel accepts are never missing in `byp list`, even if `byp` does not understand all of their `extension.json`
- A withdrawn version is not installed, wherever it comes from
- The project on GitHub is remembered by its number. Another project, owner or source needs a yes or `--new-source`
- Links to GitHub that could mean a certain version are refused, not taken for the newest. Tags may have slashes
- `byp convert` and `byp build` never write or read outside the folder of the extension
- Only one `byp` changes a panel at a time, also when two people keep their restore points in different places
- A kit or an update that was cut off says at which extension
- An extension that runs and failed once is told apart from one the panel skips, in `byp list`, `byp query` and `byp doctor`
- The second way out of a cut-off way back leaves nothing unfinished, also when the panel's own note about it is lost
- An older version asks before it goes over a newer one, and nothing is installed twice in one command
- A panel its owner has closed stays closed
- Going back with the database that was cut off is known to every command: nothing else changes the panel, and each one names what
  finishes it. The panel stays closed until then and opens again afterwards, unless its owner had closed it. The same for a restore
- That note is kept in the panel too, so another `byp`, or one that lost its notes, does not take half a database for a whole one.
  `byp settle` is the way out when the copies are gone for good. When another `byp` settled it meanwhile, what is there now is kept
  before anything goes back. A copy of half a database is never named as a way back, and needs `--half`. Going back to the copy from before also puts the extensions back
- Notes of `byp` that cannot be read are not written over. `--new-notes` starts new ones and keeps the old file
- Nothing is begun with the database when it does not answer, so the panel is not left in maintenance mode
- A name is always the name from the list. A folder of that name in the current folder has to be written as a path, `./name`
- The project on GitHub is noted before the panel installs an extension, so an install that was cut off does not forget it
- `byp remove` in a terminal says what goes for good and asks once
- `byp kit` asks where `byp install` would: only when somebody is there to answer
- A download that only drips is given up. A withdrawn version stays withdrawn, whatever follows a `+` in it
- Failed changes push no restore point out that somebody can still go back to
- `install.sh --remove` stops when the section could not be taken out of the panel. A signed release is not installed without `openssl`
- `byp doctor`, `backup`, `ready`, `kit`, and a section in the admin area
