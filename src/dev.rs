//! For people who build extensions: create, dev, package.

use crate::conf;
use crate::lists;
use crate::menu::{self, Row};
use crate::ops::{self, Options};
use crate::package::{self, Package, content_hash};
use crate::panel::Panel;
use crate::project;
use crate::ui::{Dot, Ui};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

type Done = Result<Value, String>;

const TEMPLATES: &[(&str, &str)] = &[
    ("message", "A message on the dashboard, with a settings form"),
    ("page", "A page of its own on every server"),
    ("full", "A page on every server with its API, a table, rights and languages"),
    ("backend", "PHP only, no page"),
    ("react", "Your own page and message, written in React and TypeScript"),
    ("theme", "New colours, fonts and logo for the whole panel"),
    ("layout", "Rebuild the whole panel: menu, pages, cards, console, sign-in"),
];

fn title(id: &str) -> String {
    id.split('-').filter(|p| !p.is_empty()).map(|p| p[..1].to_uppercase() + &p[1..]).collect::<Vec<_>>().join(" ")
}

pub fn create(ui: &mut Ui, id: &str, template: Option<&str>) -> Result<Value, String> {
    if crate::names::is_page(id) {
        return Err(format!("The name \"{id}\" belongs to Bloxent itself. Choose another one."));
    }
    if !package::valid_id(id) {
        return Err("A name has small letters, digits and hyphens, and starts with a letter. For example: my-extension".into());
    }
    let template = match template {
        Some(t) => t,
        None => {
            let rows: Vec<Row> = TEMPLATES.iter().map(|(name, text)| Row::new(name, text)).collect();
            if menu::possible() { TEMPLATES[menu::pick(ui, "What should it start as?", &rows, 0).ok_or("Nothing was created.")?].0 } else { "message" }
        }
    };
    if !TEMPLATES.iter().any(|(name, _)| *name == template) {
        return Err(format!("There is no template called {}. Choose {}.", package::plain(template), TEMPLATES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")));
    }
    let folder = PathBuf::from(id);
    if folder.exists() {
        return Err(format!("There is already something called {id} here."));
    }
    let name = title(id);
    let space = name.replace(' ', "");
    let (routes, full) = (template == "backend", template == "full");
    let table = format!("{}_notes", id.replace('-', "_"));
    let (mut uses, mut boot) = (String::new(), String::new());
    if template == "message" {
        uses = "use Pterodactyl\\Services\\Extensions\\ExtensionSettingDefinition;\nuse Pterodactyl\\Services\\Extensions\\ExtensionSettingsDefinition;\n".into();
        boot = include_str!("../templates/settings.php").into();
    }
    if routes {
        boot += "        // Mounts routes/client.php at /api/client/extensions/__ID__.\n        $this->registerApiRoutes();\n";
    }
    if full {
        boot += "        // Mounts routes/server.php at /api/client/servers/{server}/extensions/__ID__.\n        $this->registerApiRoutes();\n        // resources/lang/<language>/ui.php\n        $this->loadExtensionTranslations();\n        // Rights a server owner can give to others. The owner and administrators have them all.\n        $this->registerPermissions('__NAME__', [\n            'view' => 'Read the notes.',\n            'edit' => 'Write and delete notes.',\n        ]);\n";
    }
    let mut manifest = json!({
        "id": id, "name": name, "version": "0.1.0", "description": "Say in one sentence what it does.",
        "requires": {"panel": "^2.0", "sdk": "^2.0", "php": "^8.3"},
        "icon": "puzzle", "provider": format!("{space}\\{space}Provider"), "autoload": {format!("{space}\\"): "src/"},
    });
    let client = match template {
        "message" => Some(include_str!("../templates/message/client.js")),
        "page" => Some(include_str!("../templates/page/client.js")),
        "full" => Some(include_str!("../templates/full/client.js")),
        _ => None,
    };
    if client.is_some() {
        let prefix: String = id.chars().filter(char::is_ascii_lowercase).take(8).collect::<String>() + "x";
        manifest["ui"] = json!({"entry": "dist/client.js", "mode": "native", "prefix": prefix});
        if template != "message" {
            manifest["ui"]["screens"] = json!([{"id": "main", "area": "server", "path": id, "nav": {"label": name, "icon": "puzzle"}}]);
            if full {
                manifest["ui"]["screens"][0]["permission"] = json!([format!("ext.{id}.view")]);
            }
        }
    }
    let fill = |text: &str| text.replace("\r\n", "\n").replace("__USE__", &uses).replace("__BOOT__", &boot).replace("__SPACE__", &space).replace("__TABLE__", &table).replace("__NS__", &space).replace("__NAME__", &name).replace("__ID__", id);
    match template {
        "theme" => return create_theme(ui, id, &name),
        "layout" | "react" => return create_project(ui, id, &name, template),
        _ => {}
    }
    let mut files = vec![
        ("extension.json".to_string(), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n"),
        (format!("src/{space}Provider.php"), fill(include_str!("../templates/provider.php"))),
        ("README.md".into(), fill(include_str!("../templates/README.md"))),
    ];
    if let Some(client) = client {
        files.push(("dist/client.js".into(), fill(client)));
    }
    if routes {
        files.push(("routes/client.php".into(), fill(include_str!("../templates/routes.php"))));
    }
    if full {
        files.extend([
            ("routes/server.php".to_string(), fill(include_str!("../templates/notes/routes.php"))),
            ("src/NotesController.php".into(), fill(include_str!("../templates/notes/NotesController.php"))),
            (format!("database/migrations/2026_01_01_000000_create_{table}_table.php"), fill(include_str!("../templates/notes/migration.php"))),
            ("resources/lang/en/ui.php".into(), fill(include_str!("../templates/full/en.php"))),
            ("resources/lang/ar/ui.php".into(), fill(include_str!("../templates/full/ar.php"))),
        ]);
    }
    write_all(ui, &folder, &files)?;
    ui.line("");
    ui.line(&ui.bold(&format!("{name} is ready to change.")));
    ui.line(&format!("Try it on a test panel: {}", ui.cmd(&format!("cd {id} && blx dev"))));
    Ok(json!({"id": id, "template": template, "files": files.iter().map(|f| &f.0).collect::<Vec<_>>()}))
}

fn create_theme(ui: &mut Ui, id: &str, name: &str) -> Done {
    let manifest = json!({
        "id": id, "type": "theme", "name": name, "version": "0.1.0", "description": "Say in one sentence what it does.",
        "requires": {"panel": "^2.0", "sdk": "^2.0"}, "icon": "palette",
        "theme": {"stylesheet": "dist/theme.css", "schemes": ["dark"], "settings": {
            "primary": {"type": "color", "label": "Main colour", "help": "Buttons and what is selected.", "default": "#2f6fed", "token": "--primary"},
            "corners": {"type": "number", "label": "Round corners", "default": 0.75, "min": 0, "max": 1.5, "step": 0.25, "unit": "rem", "token": "--radius"},
            "logo": {"type": "image", "label": "Logo", "token": "--brand-logo"},
        }},
    });
    let fill = |text: &str| text.replace("\r\n", "\n").replace("__NAME__", name).replace("__ID__", id);
    let files = [
        ("extension.json".to_string(), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n"),
        ("dist/theme.css".into(), fill(include_str!("../templates/theme/theme.css"))),
        ("README.md".into(), fill(include_str!("../templates/theme/README.md"))),
    ];
    write_all(ui, Path::new(id), &files)?;
    ui.line("");
    ui.line(&ui.bold(&format!("{name} is ready to change. All colours are in dist/theme.css.")));
    ui.line(&format!("See it on a test panel: {}", ui.cmd(&format!("cd {id} && blx dev"))));
    Ok(json!({"id": id, "template": "theme", "files": files.iter().map(|f| &f.0).collect::<Vec<_>>()}))
}

fn create_project(ui: &mut Ui, id: &str, name: &str, template: &str) -> Done {
    let prefix: String = id.chars().filter(char::is_ascii_lowercase).take(8).collect::<String>() + "x";
    let mut files = project::shared();
    let manifest = if template == "layout" {
        files.extend(project::layout());
        json!({
            "id": id, "type": "theme", "name": name, "version": "0.1.0", "description": "Say in one sentence what it does.",
            "requires": {"panel": "^2.0", "sdk": "^2.0"}, "icon": "layout-panel-left", "ui": {"entry": "dist/client.js"},
            "theme": {"stylesheet": "dist/theme.css", "schemes": ["dark", "light"], "settings": {
                "menu": {"type": "select", "label": "Menu", "default": "left", "options": {"left": "Left", "right": "Right"}, "attribute": format!("data-{id}-menu")},
                "corners": {"type": "number", "label": "Round corners", "default": 0.75, "min": 0.25, "max": 1.5, "step": 0.25, "unit": "rem", "token": "--radius"},
                "logo": {"type": "image", "label": "Logo", "token": "--brand-logo"},
            }},
        })
    } else {
        files.extend(project::react());
        json!({
            "id": id, "name": name, "version": "0.1.0", "description": "Say in one sentence what it does.",
            "requires": {"panel": "^2.0", "sdk": "^2.0"}, "icon": "puzzle",
            "ui": {"entry": "dist/client.js", "mode": "native", "prefix": prefix, "screens": [{"id": "main", "area": "server", "path": id, "nav": {"label": name, "icon": "puzzle"}}]},
        })
    };
    let fill = |text: &str| text.replace("\r\n", "\n").replace("__NAME__", name).replace("__ID__", id).replace("__PREFIX__", &prefix);
    let mut all = vec![("extension.json".to_string(), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n")];
    all.extend(files.iter().map(|(path, text)| ((*path).to_string(), fill(text))));
    write_all(ui, Path::new(id), &all)?;
    project::kit(Path::new(id))?;
    ui.line("");
    ui.line(&ui.bold(&format!("{name} is ready to change.")));
    ui.line(&format!("See it on a test panel: {}", ui.cmd(&format!("cd {id} && blx dev"))));
    if template == "layout" {
        ui.line(&format!("Every part you can rebuild: {}", ui.cmd("blx parts")));
    }
    Ok(json!({"id": id, "template": template, "files": all.iter().map(|f| &f.0).collect::<Vec<_>>()}))
}

fn write_all(ui: &mut Ui, folder: &Path, files: &[(String, String)]) -> Result<(), String> {
    for (path, text) in files {
        let path = folder.join(path);
        project::write(&path, text.as_bytes())?;
        ui.step(Dot::Good, "Created", &path.display().to_string().replace('\\', "/"));
    }
    Ok(())
}

/// The folder a panel can load, made from conf.yml if there is one.
fn made(ui: &mut Ui, folder: &Path, develop: bool) -> Result<(PathBuf, conf::Names), String> {
    if !conf::is(folder) {
        if !folder.is_file() && !folder.join("extension.json").is_file() {
            return Err(format!("There is no extension in {}: neither conf.yml nor extension.json. Go into its folder first, or start one: blx init my-extension", if folder == Path::new(".") { "this folder".into() } else { package::plain(&folder.display().to_string()) }));
        }
        return Ok((folder.to_path_buf(), conf::Names::default()));
    }
    let made = conf::Made::from(folder, develop)?;
    ui.step(Dot::Good, "conf.yml", "read, and everything it names is there");
    made.warnings.iter().for_each(|w| ui.step(Dot::Care, "Note", w));
    let place = made.write(folder)?;
    if folder.join("tsconfig.json").is_file() && made.files.contains_key("tsconfig.editor.json") {
        project::editor(&place)?;
    }
    Ok((place, made.names))
}

pub fn validate(ui: &mut Ui, folder: &str) -> Done {
    let (made, names) = made(ui, Path::new(folder), false)?;
    if project::is(&made) {
        project::build(ui, &made).and_then(|()| project::check(ui, &made)).map_err(|why| names.text(&why))?;
    }
    ops::validate(ui, &made.to_string_lossy(), &names)
}

/// Notes behind a value stand below each other, however long the value is.
fn tidy(text: &str) -> String {
    text.lines().map(|line| match line.split_once("  #") {
        Some((value, note)) if !value.trim().is_empty() => format!("{:<44}# {}\n", value.trim_end(), note.trim()),
        _ => format!("{line}\n"),
    }).collect()
}

/// conf.yml with everything in it, for reading.
pub fn conf_help() -> String {
    let mut text = include_str!("../templates/conf/conf.yml").replace("\r\n", "\n").replace("__SETTINGS__\n", &include_str!("../templates/conf/settings.yml").replace("\r\n", "\n"));
    for (key, value) in [("NAME", "My extension"), ("ID", "my-extension"), ("AUTHOR", "You"), ("admin.view", "admin/view.blade.php"), ("admin.controller", "admin/controller.php"), ("dashboard.components", "components"), ("data.public", "public"), ("data.console", "console"), ("data.languages", "languages"), ("requests.views", "views"), ("requests.app", "app"), ("requests.routers.client", "routes/client.php"), ("requests.routers.server", "routes/server.php"), ("requests.routers.web", "routes/web.php"), ("database.migrations", "migrations")] {
        text = text.replace(&format!("__{key}__"), value);
    }
    tidy(&text) + "\n# Every setting has a key and a label. type is text, textarea, number, select, toggle, color or password, which is kept encrypted. A select has options: { 30: \"A month\" }.\n# rules are those of Laravel: \"required|max:80\". frontend: true sends it to every browser, so never do that with a secret.\n\n# Rights a server owner can give to others: $request->user()->can('ext.my-extension.view', $server). In Components.yml: Permission: \"view\"\npermissions:\n  view: \"See the page.\"\n\n# Extensions that have to be there first.\nrequires:\n  extensions: { other-extension: \"^1.0\" }\n"
}

const KINDS: &[(&str, &str)] = &[
    ("barebones", "Only conf.yml and an empty page under Admin"),
    ("page", "A page under Admin"),
    ("form", "A page under Admin with a form that saves"),
    ("components", "React: a page on every server and a message on the dashboard"),
    ("console", "A command that also runs by itself every hour"),
    ("full", "All of it, with settings, an API, a table, rights, languages and a command"),
];
/// The workflow, and its name from before 0.7.
const CI: &str = ".github/workflows/bloxent.yml";
const OLD_CI: &str = ".github/workflows/byteprint.yml";

fn ci_hint(ui: &Ui) {
    ui.line(&format!("GitHub checks and packs it after every push, once you have filled in the two marked lines in {}.", ui.cmd(CI)));
}

/// Adds the workflow to a project that is already there.
fn add_ci(ui: &mut Ui) -> Done {
    if !Path::new("conf.yml").is_file() && !Path::new("extension.json").is_file() {
        return Err("There is no extension in this folder. Go into its folder first, or start one: blx init my-extension --ci".into());
    }
    if let Some(there) = [CI, OLD_CI].into_iter().find(|file| Path::new(file).exists()) {
        return Err(format!("{there} is already there. Delete it first if you want a new one."));
    }
    write_all(ui, Path::new("."), &[(CI.to_string(), include_str!("../templates/ci/bloxent.yml").replace("\r\n", "\n"))])?;
    ui.line("");
    ci_hint(ui);
    Ok(json!({"files": [CI]}))
}

macro_rules! conf_file {
    ($path:literal) => { ($path, include_str!(concat!("../templates/conf/", $path))) };
}

/// Starts a project that is written as conf.yml.
pub fn init(ui: &mut Ui, id: Option<&str>, kind: Option<&str>, ci: bool) -> Done {
    if ci && id.is_none() && kind.is_none() {
        return add_ci(ui);
    }
    let id = match id {
        Some(id) => id.to_string(),
        None => {
            let name = menu::ask(ui, "What is it called?").ok_or("Say its name, for example: blx init my-extension")?;
            let id: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            id.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
        }
    };
    if crate::names::is_page(&id) {
        return Err(format!("The name \"{id}\" belongs to Bloxent itself. Choose another one."));
    }
    if !package::valid_id(&id) {
        return Err("A name has small letters, digits and hyphens, and starts with a letter. For example: my-extension".into());
    }
    let kind = match kind {
        Some(kind) => kind.to_string(),
        None if menu::possible() => {
            let mut rows: Vec<Row> = KINDS.iter().map(|(name, text)| Row::new(name, text)).collect();
            rows.push(Row::new("theme", "A new look for the whole panel"));
            let picked = menu::pick(ui, "What should it start with?", &rows, 1).ok_or("Nothing was created.")?;
            KINDS.get(picked).map_or("theme", |kind| kind.0).to_string()
        }
        None => "page".into(),
    };
    if matches!(kind.as_str(), "theme" | "layout") {
        return Err(format!("A look for the whole panel is a theme, which has no conf.yml. For colours, fonts and a logo: blx create {id} --template theme. To rebuild pages and menus: blx create {id} --template layout"));
    }
    if !KINDS.iter().any(|(name, _)| *name == kind) {
        return Err(format!("There is no start called {}. Choose {}.", package::plain(&kind), KINDS.iter().map(|k| k.0).collect::<Vec<_>>().join(", ")));
    }
    let folder = PathBuf::from(&id);
    if folder.exists() {
        return Err(format!("There is already something called {id} here."));
    }
    let (full, name) = (kind == "full", title(&id));
    let form = full || kind == "form";
    let react = full || kind == "components";
    let author = menu::ask(ui, "Who makes it?").unwrap_or_default().replace(['"', '\\'], "");
    let console = full || kind == "console";
    let mut files = vec![if kind == "barebones" { ("admin/view.blade.php", include_str!("../templates/conf/admin/empty.blade.php")) } else if form { ("admin/view.blade.php", include_str!("../templates/conf/admin/form.blade.php")) } else { conf_file!("admin/view.blade.php") }];
    let mut names = vec![("admin.view", "admin/view.blade.php")];
    if form {
        files.push(conf_file!("admin/controller.php"));
        names.push(("admin.controller", "admin/controller.php"));
    }
    if react {
        files.extend([conf_file!("components/Components.yml"), conf_file!("components/Welcome.tsx"), conf_file!("components/Page.tsx"), conf_file!("routes/server.php"), conf_file!("app/HelloController.php")]);
        names.extend([("dashboard.components", "components"), ("requests.app", "app"), ("requests.routers.server", "routes/server.php")]);
    }
    let table = format!("{}_notes", id.replace('-', "_"));
    let migration = format!("migrations/2026_01_01_000000_create_{table}_table.php");
    if full {
        files.retain(|(path, _)| !matches!(*path, "components/Page.tsx" | "routes/server.php" | "app/HelloController.php"));
        files.extend([conf_file!("components/Notes.tsx"), conf_file!("languages/en.yml"), conf_file!("languages/ar.yml"), ("routes/server.php", include_str!("../templates/notes/routes.php")), ("app/NotesController.php", include_str!("../templates/notes/NotesController.php")), (migration.as_str(), include_str!("../templates/notes/migration.php"))]);
        names.extend([("data.languages", "languages"), ("database.migrations", "migrations")]);
    }
    if console {
        files.extend([conf_file!("console/Console.yml"), conf_file!("console/hello.php")]);
        names.push(("data.console", "console"));
    }
    let fill = |text: &str| text.replace("\r\n", "\n").replace("__SPACE__", "{appcontext}").replace("__TABLE__", &table).replace("__NAME__", &name).replace("__ID__", &id).replace("__AUTHOR__", &author);
    let mut conf = fill(include_str!("../templates/conf/conf.yml")).replace("__SETTINGS__\n", &if full { include_str!("../templates/conf/settings.yml").replace("\r\n", "\n") } else { String::new() });
    for key in ["admin.view", "admin.controller", "dashboard.components", "data.public", "data.console", "data.languages", "requests.views", "requests.app", "requests.routers.client", "requests.routers.server", "requests.routers.web", "database.migrations"] {
        let value = names.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v);
        conf = conf.replace(&format!("__{key}__"), value);
    }
    if full {
        conf += &format!("\n# Rights a server owner can give to others. Your PHP asks for them: $request->user()->can('ext.{id}.edit', $server)\npermissions:\n  view: \"Read the notes.\"\n  edit: \"Write and delete notes.\"\n");
    }
    let mut all = vec![("conf.yml".to_string(), tidy(&conf)), (".gitignore".to_string(), ".bloxent\n*.blx\n*.pteroext\n".to_string())];
    all.extend(files.iter().map(|(path, text)| ((*path).to_string(), fill(text))));
    if full && let Some((_, list)) = all.iter_mut().find(|(path, _)| path.ends_with("Components.yml")) {
        *list = list.replace("Component: \"Page\", AdminOnly: \"false\"", "Component: \"Notes\", AdminOnly: \"false\", Permission: \"view\"");
    }
    if react {
        all.push(("tsconfig.json".into(), project::editor_root("components")));
    }
    if kind == "console" && let Some((_, list)) = all.iter_mut().find(|(path, _)| path.ends_with("Console.yml")) {
        *list = list.replace("Interval: \"\"", "Interval: \"hourly\"");
    }
    if ci {
        all.push((CI.to_string(), include_str!("../templates/ci/bloxent.yml").replace("\r\n", "\n")));
    }
    write_all(ui, &folder, &all)?;
    if react {
        // So the editor knows the panel's own parts from the first minute. React itself comes with the first build.
        project::editor(&made(ui, &folder, false)?.0)?;
    }
    ui.line("");
    ui.line(&ui.bold(&format!("{name} is ready to change.")));
    ui.line(&format!("See it on a test panel: {}", ui.cmd(&format!("cd {id} && blx dev"))));
    if react {
        ui.line(&format!("What the panel gives your components: {}", ui.cmd("blx sdk")));
    }
    if ci {
        ci_hint(ui);
    }
    Ok(json!({"id": id, "template": kind, "files": all.iter().map(|f| &f.0).collect::<Vec<_>>()}))
}

pub fn package(ui: &mut Ui, folder: &str) -> Result<Value, String> {
    let folder = Path::new(folder);
    if !folder.is_dir() {
        return Err("Name the folder of your extension, or run this inside it.".into());
    }
    let (made, names) = made(ui, folder, false)?;
    if project::is(&made) {
        project::build(ui, &made).and_then(|()| project::check(ui, &made)).map_err(|why| names.text(&why))?;
    }
    let package = Package::open(&made)?;
    let m = &package.manifest;
    ops::card(ui, &package, &content_hash(&package.files));
    ops::inspect(ui, &package, false)?;
    ops::careful(ui, &package, &names)?;
    let safe: String = m.version.chars().filter(|c| c.is_ascii_alphanumeric() || ".-+".contains(*c)).collect();
    let base = format!("{}-{safe}", m.id);
    for ending in ["blx", "pteroext"] {
        let file = format!("{base}.{ending}");
        project::write(&folder.join(&file), &package.archive)?;
        ui.step(Dot::Good, "Made", &format!("{file}, {} KB", package.archive.len().div_ceil(1024)));
    }
    let entry = Value::Object(lists::entry(&package, &format!("{base}.blx")));
    ui.line("");
    ui.line(&format!("{} {}", ui.soft("Entry for an extension list:"), entry));
    ui.line(&format!("{} {}", ui.soft("Or let blx write the list for a folder of packages:"), ui.cmd("blx make-list <folder>")));
    Ok(entry)
}

/// Installs the folder, then again after every save, until it is stopped.
pub fn dev(panel: &Panel, ui: &mut Ui, folder: &str, options: &Options, once: bool) -> Result<Value, String> {
    let folder = Path::new(folder);
    let mut before = String::new();
    if !once {
        ui.line(&ui.soft("Use a test panel for this. Stop with Ctrl C."));
    }
    let mut first = true;
    let mut names = conf::Names::default();
    loop {
        let written = conf::is(folder);
        let built = written || project::is(folder);
        let mut read = if built { Err(String::new()) } else { Package::open(folder) };
        let print = if built { project::stamp(folder) } else { read.as_ref().map_or_else(Clone::clone, |p| content_hash(&p.files)) };
        if print != before {
            before = print;
            if built {
                read = made(ui, folder, true).and_then(|(made, own)| {
                    names = own;
                    if project::is(&made) {
                        project::build(ui, &made)?;
                        // While somebody is in the middle of writing, every save counts. Once is once: then it has to be right.
                        if once {
                            project::types(ui, &made)?;
                        }
                    }
                    Package::open(&made)
                });
            }
            let done = read.and_then(|package| {
                ops::careful(ui, &package, &names)?;
                let mut store = ops::enter(panel, ui, false)?;
                let (theme, id) = (package.manifest.is_theme(), package.manifest.id.clone());
                if first {
                    let done = ops::install_package(panel, &mut store, ui, package, ops::Source::Own, options)?;
                    if theme {
                        ops::theme(panel, &mut store, ui, &id, options)?;
                    }
                    Ok(done)
                } else { ops::reload(panel, &mut store, ui, &package) }
            }).map_err(|why| names.text(&why));
            match &done {
                Ok(_) => {
                    first = false;
                    ui.line(&format!("{} {}", ui.dot(&Dot::Good), ui.soft(if once { "Installed. Reload the page in your browser." } else { "Installed. Reload the page in your browser. Waiting for the next save." })));
                }
                Err(_) if once => {}
                Err(why) => ui.line(&format!("{} {why}", ui.dot(&Dot::Bad))),
            }
            if once {
                return done;
            }
        }
        crate::still::asking();
        std::thread::sleep(Duration::from_millis(400));
    }
}
