//! Which games are installed here, and which of them, or of any other chosen programs, run now.
//!
//! One rule serves every store: a game runs while a program from its folder does, whatever its
//! files are called and however many of them there are. On Linux, Steam, Heroic and Flatpak also
//! leave a mark of their own on what they start. This reads the process list and nothing else; it
//! never looks inside a game's process.

use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
#[path = "games/linux.rs"]
mod os;
#[cfg(windows)]
#[path = "games/windows.rs"]
mod os;

use os::{command, link, of_file, real};
pub use os::{apps, close, installed, programs, running, start};
#[cfg(feature = "window")]
pub use os::picture;
#[cfg(all(windows, feature = "window"))]
pub use os::icon;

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
    /// An app from the Microsoft Store, by the name of its package without the version.
    #[cfg(windows)]
    package: Option<String>,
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

    fn started_by(self, command: Vec<String>) -> Game {
        Game { start: Some(command), ..self }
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
            Some("epic") => "Epic Games",
            Some("gog") => "GOG",
            Some("ubisoft") => "Ubisoft Connect",
            Some("xbox") => "Xbox",
            Some("menu") if cfg!(windows) => "Start menu",
            Some("menu") => "Applications menu",
            _ => "Chosen program",
        }
    }
}

fn file_name(path: &Path) -> String {
    // A Windows path stays one component here.
    path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

/// The value of a `"key"  "value"` line in Steam's text files.
fn steam_value(text: &str, key: &str) -> impl Iterator<Item = String> {
    text.lines().filter_map(move |l| {
        let mut parts = l.split('"').skip(1).step_by(2);
        (parts.next()? == key).then(|| parts.next())?.map(|v| v.replace("\\\\", "\\"))
    })
}

/// The tall cover in a game's folder; newer ones are each in a folder of their own there.
fn cover(folder: &Path) -> Option<PathBuf> {
    let inside = fs::read_dir(folder).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.is_dir());
    let folders: Vec<PathBuf> = std::iter::once(folder.to_path_buf()).chain(inside).collect();
    ["library_600x900.jpg", "library_capsule.jpg"].iter().flat_map(|name| folders.iter().map(move |f| f.join(name))).find(|p| p.is_file())
}

/// The games of Steam where it is installed in one of `roots`.
fn steam(roots: impl IntoIterator<Item = PathBuf>) -> Vec<Game> {
    let mut games = Vec::new();
    for root in roots {
        let folders = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        for library in steam_value(&folders, "path") {
            let apps = Path::new(&library).join("steamapps");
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
                let folder = apps.join("common").join(&dir);
                let cover = cover(&root.join("appcache/librarycache").join(&id));
                let game = Game::new("steam", &id, &name, Signs { steam: id.parse().ok(), folder: Some(real(&folder)), ..Signs::default() });
                games.push(Game { icon: cover.map(|p| p.to_string_lossy().into_owned()), ..game.started_by(link("steam", format!("steam://rungameid/{id}"))) });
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
fn heroic(roots: impl IntoIterator<Item = PathBuf>) -> Vec<Game> {
    use serde_json::Value;
    let mut games = Vec::new();
    for root in roots {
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
                games.push(Game::new("heroic", id, title, signs).started_by(link("xdg-open", format!("heroic://launch/{id}"))));
            }
        }
    }
    games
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

/// Every game once, by name. The lists of the stores come first: menus often have the same again.
fn once(found: impl IntoIterator<Item = Game>) -> Vec<Game> {
    let mut games: Vec<Game> = Vec::new();
    for g in found {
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

/// What Steam also sells and people leave on all day. It does not count as playing.
pub fn plays(g: &Game) -> bool {
    // Wallpaper Engine, SteamVR, Soundpad, Lossless Scaling, Borderless Gaming, VoiceAttack,
    // fpsVR, OVR Advanced Settings, OVR Toolkit, DisplayFusion, OBS Studio, Blender, Aseprite.
    const TOOLS: [u32; 13] = [431960, 250820, 629520, 993090, 388080, 583010, 908520, 1009850, 1068820, 227260, 1905180, 365670, 431730];
    !g.id.starts_with("menu:") && !g.signs.steam.is_some_and(|id| TOOLS.contains(&id))
}
