# __TITLE__

An extension for [Paymenter](https://paymenter.org) 1.6 or newer. It gives every customer a page for notes, under their account.
Change it into what you want to build.

| | |
|---|---|
| `__NAME__.php` | Name, version, settings, and what happens when it is put in, updated and removed |
| `Livewire/Page.php`, `resources/views/page.blade.php` | The page |
| `Models/Note.php`, `database/migrations` | The table. A change to it later is always a **new** file here |
| `lang` | The words. One folder for each language |

    blx shop install ./__NAME__      put it into your shop, again after every change
    blx shop pack ./__NAME__         one file to share, made for Paymenter's own upload too

Before you give out a new version, raise `version` in `__NAME__.php`.
