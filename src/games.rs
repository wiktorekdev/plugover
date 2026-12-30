//! Which games are installed here, and which of them, or of any other chosen programs, run now.
//!
//! One rule serves every store: a game runs while a program from its folder does, whatever its
//! files are called and however many of them there are. Only Steam, Heroic and Flatpak also leave
//! a mark of their own on what they start. This reads the process list and nothing else; it never
//! opens a game's process.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    /// Stays the same between runs: `steam:730`, `heroic:Quail`, `program:/opt/x/run`.
    pub id: String,
    pub name: String,
    pub signs: Signs,
    /// The command that starts it, where there is one.
    pub start: Option<Vec<String>>,
    /// Its icon's name in the desktop's theme, or a picture's path.
    pub icon: Option<String>,
}

/// What tells that a game runs. Any one of them is enough.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signs {
    /// Steam starts each game below a process that names its number.
    steam: Option<u32>,
    /// Any program in this folder.
    folder: Option<PathBuf>,
    /// This one program.
    program: Option<PathBuf>,
    /// A program with this file name, wherever it is.
    name: Option<String>,
    /// `KEY=value` in the environment.
    env: Option<String>,
    /// The name of its applications menu entry. Desktops start each app in a control group named
    /// after that, which also tells apps that are started by a script of another name.
    entry: Option<String>,
}

impl Game {
    fn new(store: &str, id: &str, name: &str, signs: Signs) -> Game {
        Game { id: format!("{store}:{id}"), name: name.into(), signs, start: None, icon: None }
    }

    fn started_by(self, command: &[&str]) -> Game {
        Game { start: Some(command.iter().map(|w| w.to_string()).collect()), ..self }
    }

    /// A program someone chose: the path of a file, or only the name of a process.
    pub fn program(what: &str) -> Game {
        let path = Path::new(what);
        let name = file_name(path);
        let signs = if name == what { Signs { name: Some(name.clone()), ..Signs::default() } } else { of_file(path, false) };
        Game { start: path.is_absolute().then(|| vec![what.to_string()]), ..Game::new("program", what, &name, signs) }
    }

    /// The game or program with this id. One that is not here any more is looked for by nothing.
    pub fn find(id: &str) -> Option<Game> {
        match id.split_once(':')? {
            ("program", what) => Some(Game::program(what)),
            ("menu", _) => apps().into_iter().find(|g| g.id == id),
            _ => installed().into_iter().find(|g| g.id == id),
        }
    }

    /// Where it comes from, as a person would say it.
    pub fn source(&self) -> &'static str {
        match self.id.split(':').next() {
            Some("steam") => "Steam",
            Some("shortcut") => "Added to Steam",
            Some("heroic") => "Heroic",
            Some("lutris") => "Lutris",
            Some("menu") => "Applications menu",
            _ => "Chosen program",
        }
    }
}

/// How a program started from `file` is recognized; `whole` also counts its neighbors, because
/// many games start through a small launcher next to the real one.
fn of_file(file: &Path, whole: bool) -> Signs {
    // An AppImage runs from a temporary mount and only says in the environment which file it was.
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")) {
        return Signs { env: Some(format!("APPIMAGE={}", file.display())), ..Signs::default() };
    }
    let folder = file.parent().filter(|_| whole).filter(|d| !shared(d));
    Signs { program: Some(file.into()), folder: folder.map(Into::into), ..Signs::default() }
}

/// A folder where unrelated programs lie side by side.
fn shared(dir: &Path) -> bool {
    let home = crate::home();
    let own = ["", "Applications", "Games", "Desktop", "Downloads", "bin", ".local/bin"];
    dir.starts_with("/usr") || dir.starts_with("/bin") || dir.components().count() < 3 || own.iter().any(|d| dir == home.join(d))
}

fn file_name(path: &Path) -> String {
    // A Windows path stays one component here.
    path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

// ------------------------------------------------------------------- what runs

/// One running program.
struct Process {
    pid: i32,
    /// The last part of its control group's name.
    group: String,
    /// The files it runs: its own image, and what it runs for Wine or an interpreter.
    files: Vec<PathBuf>,
    args: Vec<String>,
    env: Vec<String>,
}

/// Programs that only run another file.
const INTERPRETERS: [&str; 9] = ["sh", "bash", "dash", "zsh", "python", "java", "mono", "dotnet", "perl"];

impl Process {
    fn new(image: Option<PathBuf>, args: Vec<String>, env: Vec<String>) -> Process {
        let mut files = Vec::new();
        let name = image.as_deref().map(file_name).unwrap_or_default();
        let interpreter = INTERPRETERS.contains(&name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'));
        // Wine and Proton: the image is Wine's or Python's, the game is an argument. Any other
        // program with such an argument only got its name. The last one counts, as Proton may run
        // its own before it.
        let runs = if interpreter || name.starts_with("wine") { args.len() } else { 1 };
        files.extend(args.iter().take(runs).rev().filter(|a| a.to_ascii_lowercase().ends_with(".exe")).map(|a| unix(a)));
        if let Some(image) = image {
            if interpreter {
                files.extend(args.iter().skip(1).find(|a| !a.starts_with('-')).filter(|a| a.starts_with('/')).map(PathBuf::from));
            }
            files.push(image);
        }
        files.extend(args.first().filter(|a| a.starts_with('/')).map(PathBuf::from));
        Process { pid: 0, group: String::new(), files, args, env }
    }

    fn is(&self, s: &Signs) -> bool {
        let env = |want: &String| self.env.iter().any(|e| e == want);
        let named = |want: &String| self.files.iter().any(|f| file_name(f).eq_ignore_ascii_case(want));
        s.steam.is_some_and(|id| self.steam_app() == Some(id))
            || s.folder.as_ref().is_some_and(|d| self.files.iter().any(|f| f.starts_with(d)))
            || s.program.as_ref().is_some_and(|p| self.files.contains(p))
            || s.name.as_ref().is_some_and(named)
            || s.env.as_ref().is_some_and(env)
            || s.entry.as_ref().is_some_and(|e| in_group(&self.group, e))
    }

    /// The game Steam started this for. Steam prepares shaders and runs installers the same way.
    fn steam_app(&self) -> Option<u32> {
        let preparing = |a: &String| matches!(file_name(Path::new(a)).as_str(), "fossilize_replay" | "iscriptevaluator.exe");
        if !self.args.iter().any(|a| a == "SteamLaunch") || self.args.iter().any(preparing) {
            return None;
        }
        self.args.iter().find_map(|a| a.strip_prefix("AppId="))?.parse().ok()
    }
}

/// Whether a control group named `app-<launcher>-<entry>@<number>.service` or
/// `app-<launcher>-<entry>-<number>.scope` is of the app with this menu entry.
fn in_group(group: &str, entry: &str) -> bool {
    let entry = escaped(entry);
    group.strip_prefix("app-").is_some_and(|rest| rest.split(['-', '@']).any(|part| part.trim_end_matches(".service").trim_end_matches(".scope") == entry))
}

/// A name as systemd writes it inside the name of a unit.
fn escaped(name: &str) -> String {
    name.bytes().map(|b| if b.is_ascii_alphanumeric() || b":_.".contains(&b) { char::from(b).to_string() } else { format!("\\x{b:02x}") }).collect()
}

/// Wine shows the whole disk as Z:. Its other drives depend on the prefix and stay as they are.
fn unix(arg: &str) -> PathBuf {
    match arg.strip_prefix("Z:").or_else(|| arg.strip_prefix("z:")) {
        Some(path) => path.replace('\\', "/").into(),
        None => arg.into(),
    }
}

/// This user's processes, read from `proc`.
fn processes(proc: &Path, env: bool, group: bool) -> Vec<Process> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: takes nothing and cannot fail.
    let me = unsafe { libc::getuid() };
    let list = |path: PathBuf| -> Vec<String> {
        let raw = fs::read(path).unwrap_or_default();
        raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
    };
    let mut found = Vec::new();
    for dir in fs::read_dir(proc).into_iter().flatten().flatten() {
        if !dir.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) || dir.metadata().map(|m| m.uid()).ok() != Some(me) {
            continue;
        }
        let dir = dir.path();
        // A file replaced by an update while it runs.
        let image = fs::read_link(dir.join("exe")).ok().map(|p| PathBuf::from(p.to_string_lossy().trim_end_matches(" (deleted)")));
        let args = list(dir.join("cmdline"));
        if image.is_none() && args.is_empty() {
            continue;
        }
        let mut p = Process::new(image, args, if env { list(dir.join("environ")) } else { Vec::new() });
        p.pid = dir.file_name().and_then(|n| n.to_str()?.parse().ok()).unwrap_or(0);
        if group {
            p.group = fs::read_to_string(dir.join("cgroup")).ok().and_then(|g| Some(g.trim_end().rsplit_once('/')?.1.to_string())).unwrap_or_default();
        }
        found.push(p);
    }
    found
}

/// Which of `games` run now, in their order.
pub fn running(games: &[Game]) -> Vec<bool> {
    running_in(Path::new("/proc"), games)
}

fn running_in(proc: &Path, games: &[Game]) -> Vec<bool> {
    let processes = of_interest(proc, games);
    games.iter().map(|g| processes.iter().any(|p| p.is(&g.signs))).collect()
}

fn of_interest(proc: &Path, games: &[Game]) -> Vec<Process> {
    processes(proc, games.iter().any(|g| g.signs.env.is_some()), games.iter().any(|g| g.signs.entry.is_some()))
}

/// Starts a game or a program, apart from this process, so it goes on when Plugover restarts.
pub fn start(g: &Game) -> anyhow::Result<()> {
    let command = g.start.as_ref().ok_or_else(|| anyhow::anyhow!("Plugover does not know how to start {}", g.name))?;
    let name = g.id.split_once(':').map_or(g.id.as_str(), |(_, n)| n).trim_end_matches(".desktop");
    let unit = format!("app-plugover-{}@{}.service", escaped(name), hex::encode(crate::auth::random::<4>()));
    crate::setup::exec(Command::new("systemd-run").args(["--user", "--collect", "--quiet", "--slice=app.slice", "--unit", &unit, "--"]).args(command)).map(drop)
}

/// Asks a game or a program to close. True when it ran.
pub fn close(g: &Game) -> bool {
    let me = std::process::id() as i32;
    let its: Vec<i32> = of_interest(Path::new("/proc"), std::slice::from_ref(g)).iter().filter(|p| p.pid > 1 && p.pid != me && p.is(&g.signs)).map(|p| p.pid).collect();
    for pid in &its {
        // SAFETY: only sends a signal, to a process of this user.
        unsafe { libc::kill(*pid, libc::SIGTERM) };
    }
    !its.is_empty()
}

/// The programs that run now, to choose one from: each file once, by name.
pub fn programs() -> Vec<Game> {
    let mut seen = HashSet::new();
    let mut found: Vec<Game> = processes(Path::new("/proc"), false, false)
        .iter()
        .filter_map(|p| p.files.first())
        // Services of the desktop and Wine's own programs are never what someone looks for.
        .filter(|f| !["/usr/lib/", "/usr/libexec/", "C:\\windows\\"].iter().any(|d| f.to_string_lossy().to_lowercase().starts_with(&d.to_lowercase())))
        .filter(|f| seen.insert(f.to_path_buf()))
        .map(|f| Game::program(&f.to_string_lossy()))
        .collect();
    found.sort_by_key(|g| g.name.to_lowercase());
    found
}

// -------------------------------------------------------------- what is installed

/// The folders of the applications menu, the ones that count most first.
fn menus() -> Vec<PathBuf> {
    let data = std::env::var_os("XDG_DATA_DIRS").and_then(|d| d.into_string().ok()).filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let home = crate::home();
    let mut menus = vec![home.join(".local/share/applications"), home.join(".local/share/flatpak/exports/share/applications"), "/var/lib/flatpak/exports/share/applications".into()];
    menus.extend(data.split(':').map(|d| Path::new(d).join("applications")));
    menus
}

/// The games installed here, by name.
pub fn installed() -> Vec<Game> {
    installed_in(&crate::home(), &menus())
}

/// The programs in the applications menu, games too, by name.
pub fn apps() -> Vec<Game> {
    let mut apps: Vec<Game> = entries(&menus()).iter().filter(|e| !e.terminal).filter_map(|e| e.app(true)).collect();
    apps.sort_by_key(|g| g.name.to_lowercase());
    apps
}

fn installed_in(home: &Path, menus: &[PathBuf]) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    // Stores first: the applications menu often has the same games again.
    for g in steam(home).into_iter().chain(heroic(home)).chain(lutris(home)).chain(entries(menus).iter().filter(|e| e.game).filter_map(|e| e.app(false))) {
        let again = games.iter().any(|o| {
            let inside = |p: &PathBuf| o.signs.folder.as_ref().is_some_and(|d| p.starts_with(d)) || o.signs.program.as_ref() == Some(p);
            o.id == g.id || g.signs.program.as_ref().is_some_and(inside) || g.signs.folder.as_ref().is_some_and(inside)
        });
        if !again {
            games.push(g);
        }
    }
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// The file with the picture of a game or program.
#[cfg(feature = "window")]
pub fn picture(g: &Game) -> Option<PathBuf> {
    let icon = g.icon.as_deref()?;
    if icon.starts_with('/') {
        return Some(icon.into()).filter(|p: &PathBuf| p.is_file());
    }
    static THEME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let theme = THEME.get_or_init(theme).as_deref();
    let home = crate::home();
    let shares = [home.join(".local/share"), home.join(".local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/usr/local/share".into(), "/usr/share".into()];
    let sizes = ["scalable/apps", "48x48/apps", "64x64/apps", "128x128/apps", "256x256/apps", "512x512/apps", "apps/48", "apps/64", "32x32/apps"];
    let names = [format!("{icon}.svg"), format!("{icon}.png")];
    let in_theme = |theme: &str| shares.iter().flat_map(|s| sizes.iter().map(move |z| s.join("icons").join(theme).join(z))).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file());
    theme.and_then(in_theme).or_else(|| in_theme("hicolor")).or_else(|| shares.iter().flat_map(|s| names.iter().map(move |n| s.join("pixmaps").join(n))).find(|p| p.is_file())).or_else(|| in_theme("breeze"))
}

/// The desktop's icon theme.
#[cfg(feature = "window")]
fn theme() -> Option<String> {
    let config = crate::home().join(".config");
    let kde = fs::read_to_string(config.join("kdeglobals")).ok().and_then(|t| {
        let icons = t.split("\n[").find(|s| s.trim_start_matches('[').starts_with("Icons]"))?;
        Some(icons.lines().find_map(|l| l.strip_prefix("Theme="))?.trim().to_string())
    });
    let gtk = || fs::read_to_string(config.join("gtk-3.0/settings.ini")).ok()?.lines().find_map(|l| Some(l.strip_prefix("gtk-icon-theme-name")?.trim().strip_prefix('=')?.trim().to_string()));
    if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE")) { kde.or_else(gtk) } else { gtk() }
}

/// The value of a `"key"  "value"` line in Steam's text files.
fn steam_value<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines().filter_map(move |l| {
        let mut parts = l.split('"').skip(1).step_by(2);
        (parts.next()? == key).then(|| parts.next())?
    })
}

/// The tall cover in a game's folder; newer ones are each in a folder of their own there.
fn cover(folder: &Path) -> Option<PathBuf> {
    let inside = fs::read_dir(folder).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.is_dir());
    let folders: Vec<PathBuf> = std::iter::once(folder.to_path_buf()).chain(inside).collect();
    ["library_600x900.jpg", "library_capsule.jpg"].iter().flat_map(|name| folders.iter().map(move |f| f.join(name))).find(|p| p.is_file())
}

fn steam(home: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    for root in [".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
        let root = home.join(root);
        let folders = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        for library in steam_value(&folders, "path") {
            let apps = Path::new(library).join("steamapps");
            for file in fs::read_dir(&apps).into_iter().flatten().flatten() {
                if !file.file_name().to_string_lossy().starts_with("appmanifest_") {
                    continue;
                }
                let text = fs::read_to_string(file.path()).unwrap_or_default();
                let one = |key| steam_value(&text, key).next();
                let (Some(id), Some(name), Some(dir)) = (one("appid"), one("name"), one("installdir").filter(|d| !d.is_empty())) else { continue };
                // What Steam installs to run games with.
                if ["Proton ", "Steam Linux Runtime", "Steamworks "].iter().any(|t| name.starts_with(t)) {
                    continue;
                }
                let folder = apps.join("common").join(dir);
                let cover = cover(&root.join("appcache/librarycache").join(id));
                let game = Game::new("steam", id, name, Signs { steam: id.parse().ok(), folder: Some(real(&folder)), ..Signs::default() });
                games.push(Game { icon: cover.map(|p| p.to_string_lossy().into_owned()), ..game.started_by(&["steam", &format!("steam://rungameid/{id}")]) });
            }
        }
        for user in fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
            games.extend(shortcuts(&fs::read(user.path().join("config/shortcuts.vdf")).unwrap_or_default()));
        }
    }
    games
}

/// Programs added to Steam by hand. The file is a tree of `type, key, value` with types 0 for a
/// branch, 1 for text, 2 for a number and 8 for a branch's end.
fn shortcuts(mut raw: &[u8]) -> Vec<Game> {
    fn text(raw: &mut &[u8]) -> Option<String> {
        let end = raw.iter().position(|&b| b == 0)?;
        let s = String::from_utf8_lossy(&raw[..end]).into_owned();
        *raw = &raw[end + 1..];
        Some(s)
    }
    let mut games = Vec::new();
    let mut name = String::new();
    while let Some((&kind, rest)) = raw.split_first() {
        raw = rest;
        if kind == 8 {
            continue;
        }
        let Some(key) = text(&mut raw) else { break };
        match kind {
            0 => {}
            1 => {
                let Some(value) = text(&mut raw) else { break };
                if key.eq_ignore_ascii_case("AppName") {
                    name = value;
                } else if key.eq_ignore_ascii_case("Exe")
                    && let Some(signs) = command(&value, true, false)
                {
                    games.push(Game { start: Some(words(&value)), ..Game::new("shortcut", &value, &name, signs) });
                }
            }
            2 if raw.len() >= 4 => raw = &raw[4..],
            _ => break,
        }
    }
    games
}

/// Heroic: Epic, GOG and Amazon games, and those added by hand.
fn heroic(home: &Path) -> Vec<Game> {
    use serde_json::Value;
    let mut games = Vec::new();
    for root in [".config/heroic", ".var/app/com.heroicgameslauncher.hgl/config/heroic"] {
        let root = home.join(root);
        let read = |file: &str| -> Value { fs::read(root.join(file)).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default() };
        // GOG and Amazon say apart what is installed and what it is called.
        let mut folders: Vec<(String, String)> = Vec::new();
        for (list, id, path) in [(read("gog_store/installed.json")["installed"].take(), "appName", "install_path"), (read("nile_config/nile/installed.json"), "id", "path")] {
            for g in list.as_array().into_iter().flatten() {
                if let (Some(id), Some(path)) = (g[id].as_str(), g[path].as_str()) {
                    folders.push((id.into(), path.into()));
                }
            }
        }
        for (file, key) in [("store_cache/legendary_library.json", "library"), ("store_cache/gog_library.json", "games"), ("store_cache/nile_library.json", "library"), ("sideload_apps/library.json", "games")] {
            for g in read(file)[key].as_array().into_iter().flatten() {
                let (Some(id), Some(title)) = (g["app_name"].as_str(), g["title"].as_str()) else { continue };
                let folder = folders.iter().find(|(i, _)| i == id).map(|(_, p)| p.as_str());
                let folder = folder.or_else(|| g["install"]["install_path"].as_str().filter(|_| g["is_installed"] == true));
                let added = g["install"]["executable"].as_str().filter(|e| file.starts_with("sideload") && !e.is_empty());
                if folder.is_none() && added.is_none() {
                    continue;
                }
                let mut signs = added.map(|e| of_file(Path::new(e), true)).unwrap_or_default();
                signs.folder = folder.map(|f| real(Path::new(f))).or(signs.folder);
                signs.env.get_or_insert(format!("HEROIC_APP_NAME={id}"));
                games.push(Game::new("heroic", id, title, signs).started_by(&["xdg-open", &format!("heroic://launch/{id}")]));
            }
        }
    }
    games
}

/// Lutris keeps a file of settings per game. Its database would also have the names.
fn lutris(home: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    for dir in [".local/share/lutris/games", ".config/lutris/games", ".var/app/net.lutris.Lutris/data/lutris/games", ".var/app/net.lutris.Lutris/config/lutris/games"] {
        for file in fs::read_dir(home.join(dir)).into_iter().flatten().flatten() {
            let path = file.path();
            let Some(slug) = path.file_stem().and_then(|s| s.to_str()).filter(|_| path.extension().is_some_and(|e| e == "yml")) else { continue };
            // `hollow-knight-1712345678`: the number says when it was added.
            let slug = slug.rsplit_once('-').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(slug, |(s, _)| s);
            let text = fs::read_to_string(&path).unwrap_or_default();
            let value = |key: &str| text.lines().find_map(|l| l.trim_start().strip_prefix(key)?.strip_prefix(':')).map(|v| v.trim().trim_matches(['"', '\''])).filter(|v| !v.is_empty());
            let Some(exe) = value("exe") else { continue };
            // A relative path starts in the folder of Wine's drive.
            let exe = if exe.starts_with('/') { PathBuf::from(exe) } else { value("prefix").map(Path::new).unwrap_or(home).join(exe) };
            let name = text.lines().find_map(|l| l.strip_prefix("name:")).map(|n| n.trim().trim_matches(['"', '\'']).to_string());
            games.push(Game::new("lutris", slug, &name.unwrap_or_else(|| slug.replace('-', " ")), of_file(&real(&exe), true)).started_by(&["xdg-open", &format!("lutris:rungame/{slug}")]));
        }
    }
    games
}

/// One thing in the applications menu.
struct Entry {
    file: String,
    name: String,
    exec: String,
    icon: Option<String>,
    game: bool,
    /// It needs a terminal to be of any use.
    terminal: bool,
}

impl Entry {
    /// With `any`, also stores and things that stream from elsewhere, which are not games.
    fn app(&self, any: bool) -> Option<Game> {
        let mut signs = command(&self.exec, false, any)?;
        if any {
            signs.entry = Some(self.file.trim_end_matches(".desktop").to_string());
        }
        // What stands for a file to open is left out: nothing is opened.
        let start = words(&self.exec).into_iter().filter(|w| !(w.len() == 2 && w.starts_with('%'))).map(|w| w.replace("%%", "%")).collect();
        Some(Game { start: Some(start), icon: self.icon.clone(), ..Game::new("menu", &self.file, &self.name, signs) })
    }
}

/// What the applications menu shows. A file found again in a later folder is the same thing.
fn entries(dirs: &[PathBuf]) -> Vec<Entry> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for file in dirs.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()) {
        let path = file.path();
        let name = file.file_name().to_string_lossy().into_owned();
        if path.extension().is_none_or(|e| e != "desktop") || !seen.insert(name.clone()) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        // Only the entry itself, not its extra actions.
        let entry = text.split("\n[").next().unwrap_or_default();
        let value = |key: &str| entry.lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=')).map(str::trim);
        let yes = |key: &str| value(key) == Some("true");
        let elsewhere = value("OnlyShowIn").is_some_and(|only| !desktop.is_empty() && !only.split(';').any(|d| desktop.split(':').any(|is| is == d)));
        if yes("NoDisplay") || yes("Hidden") || elsewhere {
            continue;
        }
        if let (Some(title), Some(exec)) = (value("Name"), value("Exec")) {
            found.push(Entry {
                file: name,
                name: title.into(),
                exec: exec.into(),
                icon: value("Icon").filter(|i| !i.is_empty()).map(Into::into),
                game: value("Categories").is_some_and(|c| c.split(';').any(|c| c == "Game")),
                terminal: yes("Terminal"),
            });
        }
    }
    found
}

/// The words of a command, without the quotes around them.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        let (word, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        words.push(word.to_string());
        rest = after.trim_start();
    }
    words
}

/// What a command starts, unless that is a store or something that streams from elsewhere and only
/// games are wanted.
fn command(line: &str, whole: bool, any: bool) -> Option<Signs> {
    const NOT_GAMES: [&str; 18] = [
        "steam", "steam-runtime", "heroic", "lutris", "bottles", "bottles-cli", "hydralauncher", "legendary", "itch", "xdg-open", "wine", "protonup-qt", "net.davidotek.pupgui2", "oversteer", "moonlight",
        "punktfunk-client", "chiaki", "plugover",
    ];
    let words = words(line);
    let mut words = words.iter().map(String::as_str).skip_while(|w| *w == "env" || *w == "/usr/bin/env" || (w.contains('=') && !w.starts_with('/')));
    let first = Path::new(words.next()?);
    let name = file_name(first);
    if !any && NOT_GAMES.contains(&name.to_lowercase().as_str()) {
        return None;
    }
    if name == "flatpak" {
        let app = words.skip_while(|w| *w != "run").skip(1).find(|w| !w.starts_with('-'))?;
        let store = ["com.valvesoftware.Steam", "com.heroicgameslauncher.hgl", "net.lutris.Lutris", "com.usebottles.bottles", "com.moonlight_stream.Moonlight", "net.davidotek.pupgui2"].contains(&app);
        return (any || !store).then(|| Signs { env: Some(format!("FLATPAK_ID={app}")), ..Signs::default() });
    }
    let file = if first.is_absolute() { first.to_path_buf() } else { std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(first)).find(|p| p.is_file())? };
    let mut signs = of_file(&real(&file), whole);
    // A program that runs others, such as Python or a browser for web apps, says nothing by itself.
    if any && (INTERPRETERS.contains(&name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')) || words.any(|w| w.starts_with("--app"))) {
        signs.program = None;
    }
    Some(signs)
}

/// The path the kernel shows for it. One that is gone stays as written.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plugover-games-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: PathBuf, text: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn process(image: &str, args: &[&str]) -> Process {
        Process::new(Some(image.into()), args.iter().map(|a| a.to_string()).collect(), Vec::new())
    }

    fn folder(dir: &str) -> Signs {
        Signs { folder: Some(dir.into()), ..Signs::default() }
    }

    #[test]
    fn a_game_runs_while_a_program_from_its_folder_does() {
        let game = folder("/games/wrc");
        assert!(process("/games/wrc/bin/wrc", &["./wrc"]).is(&game));
        assert!(!process("/games/wrc2/wrc", &["wrc"]).is(&game), "another folder that starts the same");
        // Wine, by either way of writing the path.
        assert!(process("/usr/bin/wine64-preloader", &["Z:\\games\\wrc\\WRC.exe", "-dx12"]).is(&game));
        assert!(process("/usr/bin/python3.13", &["python3", "/proton/proton", "waitforexitandrun", "/games/wrc/WRC.exe"]).is(&game));
        assert!(process("/usr/bin/bash", &["bash", "/games/wrc/start.sh"]).is(&game));
        // Looking at the folder is not playing.
        assert!(!process("/usr/bin/dolphin", &["dolphin", "/games/wrc"]).is(&game));
        assert!(!process("/usr/bin/code", &["code", "/games/wrc/settings.ini"]).is(&game));
        assert!(!process("/usr/bin/plugover", &["plugover", "games", "/games/wrc/WRC.exe"]).is(&game));
        assert!(!process("/usr/bin/bash", &["bash", "-c", "ls /games/wrc"]).is(&game));
    }

    #[test]
    fn steam_preparing_a_game_is_not_the_game() {
        let game = Signs { steam: Some(570), ..Signs::default() };
        let reaper = |app: &str, what: &str| process("/s/reaper", &["/s/reaper", "SteamLaunch", app, "--", what]);
        assert!(reaper("AppId=570", "/games/dota/dota.sh").is(&game));
        assert!(!reaper("AppId=5701", "/games/other").is(&game));
        assert!(!reaper("AppId=570", "/s/fossilize_replay").is(&game));
        assert!(!process("/s/steam", &["steam", "AppId=570"]).is(&game));
    }

    #[test]
    fn a_chosen_program_is_a_file_or_a_name() {
        let by_file = Game::program("/opt/simhub/SimHub.exe");
        assert_eq!(by_file.name, "SimHub.exe");
        assert!(process("/usr/bin/wine", &["Z:\\opt\\simhub\\SimHub.exe"]).is(&by_file.signs));
        assert!(!process("/usr/bin/wine", &["Z:\\elsewhere\\SimHub.exe"]).is(&by_file.signs));
        assert!(!process("/opt/simhub/other", &[]).is(&by_file.signs), "only the chosen one");
        let by_name = Game::program("simhub.exe");
        assert!(process("/usr/bin/wine", &["C:\\Program Files\\SimHub\\SimHub.exe"]).is(&by_name.signs));
        // What the list of running programs shows can be chosen from it.
        let wine = Game::program("C:\\Program Files\\SimHub\\SimHub.exe");
        assert_eq!(wine.name, "SimHub.exe");
        assert!(process("/usr/bin/wine", &["C:\\Program Files\\SimHub\\SimHub.exe"]).is(&wine.signs));
    }

    #[test]
    fn an_app_is_known_by_the_group_the_desktop_started_it_in() {
        assert_eq!(escaped("org.kde.konsole"), "org.kde.konsole");
        assert_eq!(escaped("obs-studio"), "obs\\x2dstudio");
        for group in ["app-discord@0a1b2c.service", "app-gnome-discord-4242.scope", "app-discord-12.scope", "app-plugover-discord@ff.service"] {
            assert!(in_group(group, "discord"), "{group}");
        }
        assert!(in_group(r"app-obs\x2dstudio@12.service", "obs-studio"));
        for group in ["app-discord\\x2dcanary@0a.service", "discord.service", "session-2.scope", ""] {
            assert!(!in_group(group, "discord"), "{group}");
        }
    }

    #[test]
    fn a_menu_entry_can_be_started() {
        let menu = dir("menu");
        let entry = |file: &str, more: &str| write(menu.join(file), format!("[Desktop Entry]\nName={file}\n{more}\n"));
        entry("a.desktop", "Exec=/opt/a/run --open %U --at 5%%\nIcon=a-icon");
        entry("hidden.desktop", "Exec=/opt/b\nNoDisplay=true");
        entry("top.desktop", "Exec=/usr/bin/top\nTerminal=true");
        entry("steam.desktop", "Exec=/usr/bin/steam %U");
        let found = entries(std::slice::from_ref(&menu));
        assert!(!found.iter().any(|e| e.name == "hidden.desktop"));
        let app = |name: &str, any| found.iter().find(|e| e.name == name).unwrap().app(any);
        let a = app("a.desktop", true).unwrap();
        assert_eq!((a.id.as_str(), a.icon.as_deref()), ("menu:a.desktop", Some("a-icon")));
        assert_eq!(a.start.unwrap(), ["/opt/a/run", "--open", "--at", "5%"]);
        assert!(app("steam.desktop", false).is_none(), "a store is not a game");
        assert!(app("steam.desktop", true).is_some(), "but it can be opened");
        fs::remove_dir_all(menu).unwrap();
    }

    #[test]
    fn running_reads_the_process_list() {
        let proc = dir("proc");
        for (pid, image, args, env) in [("10", "/games/a/a", "a\0", ""), ("11", "/tmp/.mount_x/run", "run\0", "HOME=/h\0APPIMAGE=/apps/Launcher.AppImage\0")] {
            write(proc.join(pid).join("cmdline"), args);
            write(proc.join(pid).join("environ"), env);
            std::os::unix::fs::symlink(image, proc.join(pid).join("exe")).unwrap();
        }
        write(proc.join("sys/cmdline"), "not a process");
        let games = [Game::new("x", "a", "A", folder("/games/a")), Game::new("x", "b", "B", folder("/games/b")), Game::program("/apps/Launcher.AppImage")];
        assert_eq!(running_in(&proc, &games), [true, false, true]);
        fs::remove_dir_all(proc).unwrap();
    }

    #[test]
    fn finds_games_of_every_store_once() {
        let home = dir("home");
        let steam = home.join(".local/share/Steam");
        write(steam.join("steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", steam.display()));
        let manifest = |id: u32, name: &str, dir: &str| write(steam.join(format!("steamapps/appmanifest_{id}.acf")), format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n"));
        manifest(730, "Counter-Strike 2", "csgo");
        manifest(1493710, "Proton Experimental", "Proton - Experimental");
        write(steam.join("steamapps/common/csgo/cs2"), "");
        write(steam.join("userdata/1/config/shortcuts.vdf"), b"\0shortcuts\0\x000\0\x02appid\0\x01\0\0\0\x01AppName\0Party\0\x01Exe\0\"/games/party/Party.exe\"\0\x08\x08\x08");
        write(home.join(".config/heroic/store_cache/legendary_library.json"), r#"{"library":[{"app_name":"Quail","title":"Quail","is_installed":true,"install":{"install_path":"/games/quail"}},{"app_name":"No","title":"Not installed","is_installed":false,"install":{}}]}"#);
        write(home.join(".config/heroic/gog_store/installed.json"), r#"{"installed":[{"appName":"12","install_path":"/games/witch"}]}"#);
        write(home.join(".config/heroic/store_cache/gog_library.json"), r#"{"games":[{"app_name":"12","title":"Witch"},{"app_name":"13","title":"Owned only"}]}"#);
        write(home.join(".local/share/lutris/games/hollow-knight-1712345678.yml"), "game:\n  exe: drive_c/HK/hk.exe\n  prefix: /games/hk\n");
        let menu = home.join("menu");
        let entry = |file: &str, name: &str, exec: &str, category: &str| write(menu.join(file), format!("[Desktop Entry]\nName={name}\nExec={exec}\nCategories={category};\n\n[Desktop Action x]\nName=Other\nExec=other\n"));
        entry("cs.desktop", "Counter-Strike 2", "steam steam://rungameid/730", "Game");
        entry("cs-direct.desktop", "CS", &format!("\"{}\"", steam.join("steamapps/common/csgo/cs2").display()), "Game");
        entry("tux.desktop", "Tux", "/usr/bin/flatpak run --branch=stable org.tux.Tux @@u %U @@", "Game");
        entry("mine.desktop", "Mine", "env A=b /games/mine/mine %u", "ActionGame;Game");
        entry("editor.desktop", "Editor", "/usr/bin/editor", "Utility");
        let found = installed_in(&home, &[menu]);
        let names: Vec<_> = found.iter().map(|g| (g.name.as_str(), g.source())).collect();
        assert_eq!(names, [("Counter-Strike 2", "Steam"), ("hollow knight", "Lutris"), ("Mine", "Applications menu"), ("Party", "Added to Steam"), ("Quail", "Heroic"), ("Tux", "Applications menu"), ("Witch", "Heroic")]);
        let signs = |name: &str| found.iter().find(|g| g.name == name).unwrap().signs.clone();
        assert_eq!(signs("hollow knight").folder, Some("/games/hk/drive_c/HK".into()));
        assert_eq!(signs("Party").folder, Some("/games/party".into()));
        assert_eq!(signs("Quail").env.as_deref(), Some("HEROIC_APP_NAME=Quail"));
        assert_eq!(signs("Tux").env.as_deref(), Some("FLATPAK_ID=org.tux.Tux"));
        assert_eq!(signs("Mine"), Signs { program: Some("/games/mine/mine".into()), ..Signs::default() });
        fs::remove_dir_all(home).unwrap();
    }
}
