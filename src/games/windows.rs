//! Games and programs on Windows, from the stores' own lists and the Start menu.

use super::{Game, Signs, file_name, heroic, once, steam, words};
use crate::computer::wide;
use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Mutex,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, INVALID_HANDLE_VALUE, LPARAM},
        Storage::FileSystem::GetLogicalDrives,
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::WindowsAndMessaging::{EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE},
    },
    core::BOOL,
};

/// What opens an address of a store: Windows knows by itself.
pub(super) fn link(_: &str, address: String) -> Vec<String> {
    vec![address]
}

// ------------------------------------------------------------------- what runs

/// A path as it is compared: Windows does not tell large letters from small ones.
fn folded(path: &Path) -> PathBuf {
    path.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase().into()
}

/// The path Windows shows for a running program. One that is gone stays as written.
pub(super) fn real(path: &Path) -> PathBuf {
    folded(&path.canonicalize().unwrap_or_else(|_| path.into()))
}

/// How a program started from `file` is recognized; `whole` also counts its neighbors, because
/// many games start through a small launcher next to the real one.
pub(super) fn of_file(file: &Path, whole: bool) -> Signs {
    let file = folded(file);
    let folder = file.parent().filter(|_| whole).filter(|d| !shared(d)).map(Into::into);
    Signs { program: Some(file), folder, ..Signs::default() }
}

fn var(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| "?".into())
}

/// A folder where unrelated programs lie side by side.
fn shared(dir: &Path) -> bool {
    let home = var("USERPROFILE");
    let mut own = vec![var("ProgramFiles"), var("ProgramFiles(x86)"), var("LOCALAPPDATA"), var("LOCALAPPDATA").join("Programs"), var("APPDATA"), home.clone()];
    own.extend(["Desktop", "Downloads", "Documents", "Games"].map(|d| home.join(d)));
    dir.components().count() < 3 || dir.starts_with(folded(&var("SystemRoot"))) || own.iter().any(|d| folded(d) == dir)
}

/// The name of the Store's package that a program is part of, without its version, from
/// `…\WindowsApps\Name_1.2.3.0_x64__publisher\…`.
fn package(file: &Path) -> Option<String> {
    let text = folded(file);
    let mut parts = text.iter().skip_while(|p| *p != "windowsapps").skip(1);
    let full = parts.next()?.to_str()?;
    Some(format!("{}_{}", full.split_once('_')?.0, full.rsplit_once("__")?.1))
}

struct Process {
    pid: u32,
    /// Its path; only its name when Windows keeps that to itself.
    file: PathBuf,
    folded: PathBuf,
    package: Option<String>,
}

impl Process {
    fn new(pid: u32, file: PathBuf) -> Process {
        Process { pid, folded: folded(&file), package: package(&file), file }
    }

    fn is(&self, s: &Signs) -> bool {
        s.folder.as_ref().is_some_and(|d| self.folded.starts_with(d))
            || s.program.as_ref().is_some_and(|p| self.folded == *p)
            || s.name.as_ref().is_some_and(|n| file_name(&self.file).eq_ignore_ascii_case(n))
            || (s.package.is_some() && s.package == self.package)
    }
}

/// A process by its number, its parent's and its name: numbers are used again.
type Known = HashMap<(u32, u32, String), PathBuf>;

/// The programs of this session. Each is asked for its path once.
fn processes() -> Vec<Process> {
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let session = |pid| {
        let mut session = 0;
        // SAFETY: fills `session`.
        unsafe { ProcessIdToSessionId(pid, &mut session) };
        session
    };
    // SAFETY: takes nothing and cannot fail.
    let mine = session(unsafe { GetCurrentProcessId() });
    let mut known = KNOWN.lock().unwrap();
    let before = known.take().unwrap_or_default();
    let mut now = Known::new();
    // SAFETY: the snapshot is owned, and `entry` says its own size.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let key = (entry.th32ProcessID, entry.th32ParentProcessID, name);
            // Services run apart from everyone's desktop.
            if key.0 > 4 && (mine == 0 || session(key.0) == mine) {
                let path = before.get(&key).cloned().or_else(|| image(key.0)).unwrap_or_else(|| PathBuf::from(&key.2));
                now.insert(key, path);
            }
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
    }
    let found = now.iter().map(|((pid, ..), path)| Process::new(*pid, path.clone())).collect();
    *known = Some(now);
    found
}

fn image(pid: u32) -> Option<PathBuf> {
    let mut path = vec![0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: this right only covers what everyone may know about a process, and `path` is as long
    // as is said.
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
    };
    (ok != 0).then(|| String::from_utf16_lossy(&path[..len as usize]).into())
}

/// Which of `games` run now, in their order.
pub fn running(games: &[Game]) -> Vec<bool> {
    let processes = processes();
    games.iter().map(|g| processes.iter().any(|p| p.is(&g.signs))).collect()
}

/// Starts a game or a program.
pub fn start(g: &Game) -> Result<()> {
    crate::computer::open(g.start.as_ref().with_context(|| format!("Plugover does not know how to start {}", g.name))?)
}

/// Asks the windows of a game or a program to close. True when it ran.
pub fn close(g: &Game) -> Result<bool> {
    struct Wanted {
        pids: HashSet<u32>,
        asked: usize,
    }
    unsafe extern "system" fn ask(window: HWND, wanted: LPARAM) -> BOOL {
        // SAFETY: `wanted` is the one below, which outlives the listing.
        unsafe {
            let wanted = &mut *(wanted as *mut Wanted);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if wanted.pids.contains(&pid) && IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
                wanted.asked += usize::from(PostMessageW(window, WM_CLOSE, 0, 0) != 0);
            }
        }
        1
    }
    let me = std::process::id();
    let mut wanted = Wanted { pids: processes().iter().filter(|p| p.pid != me && p.is(&g.signs)).map(|p| p.pid).collect(), asked: 0 };
    if wanted.pids.is_empty() {
        return Ok(false);
    }
    // SAFETY: `ask` gets back the pointer to `wanted`, which is alive all along.
    unsafe { EnumWindows(Some(ask), &raw mut wanted as LPARAM) };
    anyhow::ensure!(wanted.asked > 0, "{} runs without a window that could be closed", g.name);
    Ok(true)
}

/// The programs that run now, to choose one from: each file once, by name.
pub fn programs() -> Vec<Game> {
    let windows = folded(&var("SystemRoot"));
    let mut seen = HashSet::new();
    let mut found: Vec<Game> = processes().iter().filter(|p| !p.folded.starts_with(&windows) && p.file.is_absolute() && seen.insert(p.folded.clone())).map(|p| Game::program(&p.file.to_string_lossy())).collect();
    found.sort_by_key(|g| g.name.to_lowercase());
    found
}

// -------------------------------------------------------------- what is installed

/// A text in the registry.
fn value(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (wide(key), wide(name));
    let mut text = vec![0u16; 2048];
    let mut len = (text.len() * 2) as u32;
    // SAFETY: both names are NUL-terminated, and `text` is as long as is said.
    let got = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut len) };
    let text = String::from_utf16_lossy(&text[..(len as usize / 2).min(text.len())]);
    (got == ERROR_SUCCESS).then(|| text.trim_end_matches('\0').to_string()).filter(|t| !t.is_empty())
}

/// The keys inside a key of the registry.
fn keys(root: HKEY, key: &str) -> Vec<String> {
    let (key, mut open, mut found) = (wide(key), null_mut(), Vec::new());
    // SAFETY: `key` is NUL-terminated, `name` is as long as is said, and the key is closed again.
    unsafe {
        if RegOpenKeyExW(root, key.as_ptr(), 0, KEY_READ, &mut open) != ERROR_SUCCESS {
            return found;
        }
        for n in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(open, n, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) != ERROR_SUCCESS {
                break;
            }
            found.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        RegCloseKey(open);
    }
    found
}

/// The games installed here, by name.
pub fn installed() -> Vec<Game> {
    let steam_here = value(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").or_else(|| value(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"));
    let found = steam(steam_here.map(|p| PathBuf::from(p.replace('/', "\\"))));
    once(found.into_iter().chain(epic(&var("ProgramData").join(r"Epic\EpicGamesLauncher\Data\Manifests"))).chain(gog()).chain(ubisoft()).chain(xbox()).chain(heroic([var("APPDATA").join("heroic")])))
}

/// Epic keeps a file for each game.
fn epic(manifests: &Path) -> Vec<Game> {
    let read = |file: fs::DirEntry| -> Option<Game> {
        let path = file.path();
        let g: Value = serde_json::from_slice(&fs::read(&path).ok().filter(|_| path.extension().is_some_and(|e| e == "item"))?).ok()?;
        let text = |key: &str| g[key].as_str().filter(|t| !t.is_empty());
        // Additions to a game have no program of their own.
        let (id, name, folder, _) = (text("AppName")?, text("DisplayName")?, text("InstallLocation")?, text("LaunchExecutable")?);
        let whole = text("CatalogNamespace").zip(text("CatalogItemId")).map_or_else(|| id.to_string(), |(space, item)| format!("{space}%3A{item}%3A{id}"));
        let icon = Path::new(folder).join(text("LaunchExecutable")?).to_string_lossy().into_owned();
        let game = Game::new("epic", id, name, Signs { folder: Some(real(Path::new(folder))), ..Signs::default() });
        Some(Game { icon: Some(icon), ..game.started_by(vec![format!("com.epicgames.launcher://apps/{whole}?action=launch&silent=true")]) })
    };
    fs::read_dir(manifests).into_iter().flatten().flatten().filter_map(read).collect()
}

fn gog() -> Vec<Game> {
    const LIST: &str = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    let read = |id: String| -> Option<Game> {
        let of = |name: &str| value(HKEY_LOCAL_MACHINE, &format!(r"{LIST}\{id}"), name);
        // Additions to a game name the game they need.
        if of("dependsOn").is_some() {
            return None;
        }
        let (folder, exe) = (of("path")?, of("exe")?);
        let game = Game::new("gog", &id, &of("gameName")?, Signs { folder: Some(real(Path::new(&folder))), ..Signs::default() });
        let mut start = vec![exe.clone()];
        start.extend(crate::automations::split(&of("launchParam").unwrap_or_default()));
        Some(Game { icon: Some(exe), ..game.started_by(start) })
    };
    keys(HKEY_LOCAL_MACHINE, LIST).into_iter().filter_map(read).collect()
}

/// Ubisoft Connect says only where its games are; their folders have their names.
fn ubisoft() -> Vec<Game> {
    const LIST: &str = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
    let read = |id: String| -> Option<Game> {
        let folder = value(HKEY_LOCAL_MACHINE, &format!(r"{LIST}\{id}"), "InstallDir")?;
        let folder = Path::new(folder.trim_end_matches(['/', '\\']));
        let signs = Signs { folder: Some(real(folder)), ..Signs::default() };
        Some(Game::new("ubisoft", &id, &file_name(folder), signs).started_by(vec![format!("uplay://launch/{id}/0")]))
    };
    keys(HKEY_LOCAL_MACHINE, LIST).into_iter().filter_map(read).collect()
}

/// The Xbox app keeps each game in a folder with its name, on any drive.
fn xbox() -> Vec<Game> {
    // SAFETY: takes nothing and cannot fail.
    let drives = unsafe { GetLogicalDrives() };
    let mut found = Vec::new();
    for root in (0..26u8).filter(|n| drives >> n & 1 == 1).map(|n| PathBuf::from(format!("{}:\\", char::from(b'A' + n)))) {
        // Someone may have chosen another folder; this file has its name.
        let Ok(chosen) = fs::read(root.join(".GamingRoot")) else { continue };
        let folder: Vec<u16> = chosen.get(8..).unwrap_or_default().as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
        for dir in fs::read_dir(root.join(String::from_utf16_lossy(&folder))).into_iter().flatten().flatten() {
            let content = dir.path().join("Content");
            if let Ok(manifest) = fs::read_to_string(content.join("appxmanifest.xml")) {
                found.extend(from_store(&manifest, &dir.file_name().to_string_lossy(), &content));
            }
        }
    }
    found
}

/// A game of the Xbox app, from its manifest.
fn from_store(manifest: &str, name: &str, content: &Path) -> Option<Game> {
    let of = |element: &str, attribute: &str| {
        let element = manifest.split(&format!("<{element} ")).nth(1)?.split('>').next()?;
        Some(element.split(&format!("{attribute}=\"")).nth(1)?.split('"').next()?.replace("&quot;", "\"").replace("&amp;", "&"))
    };
    let family = family(&of("Identity", "Name")?, &of("Identity", "Publisher")?);
    let signs = Signs { folder: Some(real(content)), package: Some(family.to_lowercase()), ..Signs::default() };
    let game = Game::new("xbox", &family, name, signs);
    Some(match of("Application", "Id") {
        Some(app) => {
            let app = format!(r"shell:AppsFolder\{family}!{app}");
            Game { icon: Some(app.clone()), ..game.started_by(vec![app]) }
        }
        None => game,
    })
}

/// What Windows calls a package: its name, and its publisher boiled down to 13 letters.
fn family(name: &str, publisher: &str) -> String {
    let raw: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let sum = Sha256::digest(&raw)[..8].iter().fold(0u128, |n, &b| n << 8 | u128::from(b)) << 1;
    let letters: String = (0..13).map(|i| char::from(b"0123456789abcdefghjkmnpqrstvwxyz"[(sum >> (60 - 5 * i) & 31) as usize])).collect();
    format!("{name}_{letters}")
}

/// The programs in the Start menu, by name.
pub fn apps() -> Vec<Game> {
    let mut seen = HashSet::new();
    let menus = [var("APPDATA"), var("ProgramData")].map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs"));
    let mut apps: Vec<Game> = menus.iter().flat_map(|m| entries(m, m, 0)).chain(store_apps()).filter(|g| seen.insert(g.name.to_lowercase())).collect();
    apps.sort_by_key(|g| g.name.to_lowercase());
    apps
}

/// The entries in a folder of the Start menu and the folders inside it.
fn entries(menu: &Path, dir: &Path, deep: usize) -> Vec<Game> {
    let mut found = Vec::new();
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        if path.is_dir() {
            if deep < 4 {
                found.extend(entries(menu, &path, deep + 1));
            }
            continue;
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let small = name.to_lowercase();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) || ["uninstall", "odinstaluj", "deinstall"].iter().any(|w| small.contains(w)) {
            continue;
        }
        let Some(signs) = fs::read(&path).ok().and_then(|raw| Link::read(&raw)).and_then(|l| l.signs()) else { continue };
        let id = path.strip_prefix(menu).unwrap_or(&path).to_string_lossy().into_owned();
        let path = path.to_string_lossy().into_owned();
        found.push(Game { icon: Some(path.clone()), ..Game::new("menu", &id, &name, signs).started_by(vec![path]) });
    }
    found
}

/// What an entry of the Start menu opens.
#[derive(Debug, Default, PartialEq)]
struct Link {
    target: String,
    arguments: String,
}

impl Link {
    /// Reads a .lnk file (MS-SHLLINK).
    fn read(raw: &[u8]) -> Option<Link> {
        let short = |at: usize| Some(u16::from_le_bytes(raw.get(at..at + 2)?.try_into().ok()?) as usize);
        let long = |at: usize| Some(u32::from_le_bytes(raw.get(at..at + 4)?.try_into().ok()?) as usize);
        let unicode = |at: usize, most: usize| {
            let units = raw.get(at..)?.as_chunks().0.iter().take(most).map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0);
            Some(String::from_utf16_lossy(&units.collect::<Vec<_>>()))
        };
        let bytes = |at: usize| Some(raw.get(at..)?.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect::<String>());
        if long(0)? != 0x4c {
            return None;
        }
        let flags = long(0x14)?;
        let has = |bit: usize| flags >> bit & 1 == 1;
        let mut at = 0x4c;
        if has(0) {
            at += 2 + short(at)?;
        }
        let mut link = Link::default();
        if has(1) {
            // On a drive of this computer.
            if long(at + 8)? & 1 == 1 {
                let new = long(at + 4)? >= 0x24;
                let (base, rest) = if new { (unicode(at + long(at + 0x1c)?, 1024)?, unicode(at + long(at + 0x20)?, 1024)?) } else { (bytes(at + long(at + 0x10)?)?, bytes(at + long(at + 0x18)?)?) };
                link.target = base + &rest;
            }
            at += long(at)?;
        }
        // Its description, relative path, folder, arguments and icon.
        for bit in 2..7 {
            if has(bit) {
                let len = short(at)?;
                let wide = has(7);
                if bit == 5 {
                    link.arguments = if wide { unicode(at + 2, len)? } else { bytes(at + 2)?.chars().take(len).collect() };
                }
                at += 2 + if wide { len * 2 } else { len };
            }
        }
        // More follows in blocks, one of which has the path with %names% in it.
        while link.target.is_empty() && long(at).is_some_and(|size| size >= 8) {
            if long(at + 4)? == 0xa000_0001 {
                link.target = named(&unicode(at + 8 + 260, 260)?);
            }
            at += long(at)?;
        }
        (!link.target.is_empty()).then_some(link)
    }

    /// How what it opens is recognized. None for what is no program.
    fn signs(&self) -> Option<Signs> {
        let target = Path::new(&self.target);
        if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            return None;
        }
        let args = self.arguments.trim();
        // Some apps start through what updates them, with their own name behind that.
        if let Some(app) = args.split_once("--processStart").and_then(|(_, rest)| crate::automations::split(rest).into_iter().next()) {
            return Some(Signs { folder: target.parent().map(folded), name: Some(app), ..Signs::default() });
        }
        if args.is_empty() {
            return Some(of_file(target, false));
        }
        // A page in a browser or a command of Windows says nothing by the program that runs it.
        let browser = ["chrome.exe", "chrome_proxy.exe", "msedge.exe", "msedge_proxy.exe", "firefox.exe", "brave.exe"].contains(&file_name(target).to_lowercase().as_str());
        (!browser && !folded(target).starts_with(folded(&var("SystemRoot")))).then(|| of_file(target, false))
    }
}

/// A path with the variables in it filled in.
fn named(path: &str) -> String {
    let mut parts = path.split('%');
    let mut out = parts.next().unwrap_or_default().to_string();
    while let Some(name) = parts.next() {
        out.push_str(&std::env::var(name).unwrap_or_default());
        out.push_str(parts.next().unwrap_or_default());
    }
    out
}

/// Apps from the Microsoft Store. Only the shell knows what they are called in this language.
fn store_apps() -> Vec<Game> {
    let list = crate::setup::ps("[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)\nGet-StartApps | Where-Object AppID -like '*!*' | ForEach-Object { $_.AppID + \"`t\" + $_.Name }").unwrap_or_default();
    list.lines()
        .filter_map(|l| {
            let (id, name) = l.trim().split_once('\t')?;
            let app = format!(r"shell:AppsFolder\{id}");
            let signs = Signs { package: Some(id.split_once('!')?.0.to_lowercase()), ..Signs::default() };
            Some(Game { icon: Some(app.clone()), ..Game::new("menu", id, name, signs).started_by(vec![app]) })
        })
        .collect()
}

/// What a command of a program added to Steam starts.
pub(super) fn command(line: &str, whole: bool, _any: bool) -> Option<Signs> {
    Some(of_file(&real(Path::new(words(line).first()?)), whole))
}

/// The file with the picture of a game.
#[cfg(feature = "window")]
pub fn picture(g: &Game) -> Option<PathBuf> {
    let icon = Path::new(g.icon.as_deref()?);
    icon.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")).then(|| icon.into())
}

/// The icon Windows shows for a program: how wide and high it is, and its colors as RGBA.
#[cfg(feature = "window")]
pub fn icon(g: &Game) -> Option<(u32, u32, Vec<u8>)> {
    use windows_sys::Win32::{
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
        UI::{
            Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName},
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, GetSystemMetrics, ICONINFO, SM_CXICON},
        },
    };
    let what = wide(g.icon.as_deref()?);
    // SAFETY: everything Windows gives is given back, and the picture is as large as the header says.
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut item = null_mut();
        if SHParseDisplayName(what.as_ptr(), null_mut(), &mut item, 0, null_mut()) < 0 {
            return None;
        }
        let mut info: SHFILEINFOW = zeroed();
        let got = SHGetFileInfoW(item.cast(), 0, &mut info, size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON);
        CoTaskMemFree(item.cast());
        if got == 0 || info.hIcon.is_null() {
            return None;
        }
        let mut parts: ICONINFO = zeroed();
        let known = GetIconInfo(info.hIcon, &mut parts);
        DestroyIcon(info.hIcon);
        if known == 0 {
            return None;
        }
        let size = GetSystemMetrics(SM_CXICON);
        let mut about: BITMAPINFO = zeroed();
        // A negative height reads it from the top down.
        about.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
        let mut colors = vec![0u8; (size * size * 4) as usize];
        let screen = GetDC(null_mut());
        let rows = GetDIBits(screen, parts.hbmColor, 0, size as u32, colors.as_mut_ptr().cast(), &mut about, DIB_RGB_COLORS);
        ReleaseDC(null_mut(), screen);
        DeleteObject(parts.hbmColor);
        DeleteObject(parts.hbmMask);
        for c in colors.as_chunks_mut::<4>().0 {
            c.swap(0, 2);
        }
        // Without any transparency it is an icon from before there was some, which is not worth drawing.
        (rows > 0 && colors.as_chunks::<4>().0.iter().any(|c| c[3] > 0)).then_some((size as u32, size as u32, colors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str) -> Process {
        Process::new(9, path.into())
    }

    #[test]
    fn a_game_runs_while_a_program_from_its_folder_does() {
        let game = Signs { folder: Some(folded(Path::new(r"D:\Games\WRC"))), ..Signs::default() };
        assert!(at(r"d:\games\wrc\bin\WRC.exe").is(&game));
        assert!(!at(r"D:\Games\WRC2\wrc.exe").is(&game), "another folder that starts the same");
        let one = Game::program(r"C:\Tools\SimHub\SimHub.exe");
        assert_eq!((one.name.as_str(), one.start.as_deref()), ("SimHub.exe", Some(&[r"C:\Tools\SimHub\SimHub.exe".to_string()][..])));
        assert!(at(r"C:\tools\simhub\simhub.exe").is(&one.signs) && !at(r"C:\tools\simhub\other.exe").is(&one.signs));
        assert!(at(r"E:\x\SimHub.exe").is(&Game::program("simhub.exe").signs));
        assert_eq!(of_file(Path::new(r"C:\Windows\notepad.exe"), true).folder, None, "everything of Windows is there");
        assert!(of_file(Path::new(r"C:\Program Files\OBS\obs.exe"), true).folder.is_some());
    }

    #[test]
    fn packages_are_known_by_their_name_and_publisher() {
        assert_eq!(family("Microsoft.WindowsCalculator", "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"), "Microsoft.WindowsCalculator_8wekyb3d8bbwe");
        let calculator = r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.2_x64__8wekyb3d8bbwe\CalculatorApp.exe";
        assert_eq!(package(Path::new(calculator)).as_deref(), Some("microsoft.windowscalculator_8wekyb3d8bbwe"));
        let manifest = "<Package><Identity Name=\"A.Game\" Publisher=\"CN=X &amp; Y\" Version=\"1.0.0.0\"/>\n<Applications><Application Id=\"Game\" Executable=\"x.exe\"></Application></Applications></Package>";
        let game = from_store(manifest, "A Game", Path::new(r"C:\XboxGames\A Game\Content")).unwrap();
        assert_eq!(game.start.unwrap(), [format!(r"shell:AppsFolder\{}!Game", family("A.Game", "CN=X & Y"))]);
    }

    #[test]
    fn a_link_with_a_path_full_of_names_is_read() {
        let mut raw = vec![0u8; 0x4c];
        raw[0] = 0x4c;
        raw[0x14] = 0xa0; // arguments, in Unicode
        raw.extend(2u16.to_le_bytes());
        raw.extend("-a".encode_utf16().flat_map(u16::to_le_bytes));
        raw.extend(0x314u32.to_le_bytes());
        raw.extend(0xa000_0001u32.to_le_bytes());
        raw.extend([0; 260]);
        let mut path: Vec<u8> = r"%SystemRoot%\Ż.exe".encode_utf16().flat_map(u16::to_le_bytes).collect();
        path.resize(520, 0);
        raw.extend(path);
        let link = Link::read(&raw).unwrap();
        assert_eq!(link, Link { target: format!(r"{}\Ż.exe", std::env::var("SystemRoot").unwrap()), arguments: "-a".into() });
        assert_eq!(link.signs(), None, "a command of Windows");
        for end in 0..raw.len() {
            Link::read(&raw[..end]);
        }
    }

    #[test]
    fn epic_games_are_read_from_their_manifests() {
        let dir = std::env::temp_dir().join(format!("plugover-epic-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("1.item"), r#"{"AppName":"Fir","DisplayName":"Fir Game","InstallLocation":"D:\\Epic\\Fir","LaunchExecutable":"Fir.exe","CatalogNamespace":"ns","CatalogItemId":"it"}"#).unwrap();
        fs::write(dir.join("2.item"), r#"{"AppName":"Add","DisplayName":"An addition","InstallLocation":"D:\\Epic\\Fir","LaunchExecutable":""}"#).unwrap();
        let found = epic(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].start.as_deref().unwrap(), ["com.epicgames.launcher://apps/ns%3Ait%3AFir?action=launch&silent=true"]);
        assert!(at(r"D:\epic\fir\bin\game.exe").is(&found[0].signs));
        fs::remove_dir_all(dir).unwrap();
    }

    /// Run by automations.yml, on a computer where someone is signed in.
    #[test]
    #[ignore = "opens and closes a program, and needs a desktop"]
    fn a_program_from_the_start_menu_opens_and_closes() {
        let apps = apps();
        for a in &apps {
            std::println!("{} | {} | {:?}", a.name, a.id, a.signs);
        }
        assert!(apps.len() > 5);
        std::println!("games: {:?}", installed());
        let one = Game::program(&format!(r"{}\System32\charmap.exe", std::env::var("SystemRoot").unwrap()));
        let is = |want: bool| {
            for _ in 0..100 {
                if running(std::slice::from_ref(&one)) == [want] {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            false
        };
        // It runs a while before it has a window.
        let closed = |g: &Game| (0..200).any(|_| matches!(close(g), Ok(true)) || { std::thread::sleep(std::time::Duration::from_millis(100)); false });
        assert!(is(false));
        assert!(!close(&one).unwrap());
        start(&one).unwrap();
        assert!(is(true), "it opened");
        assert!(closed(&one));
        assert!(is(false), "it closed");
        // The same through the Start menu.
        let entry = apps.iter().find(|a| a.id.ends_with(".lnk") && running(std::slice::from_ref(a)) == [false] && a.id.to_lowercase().contains("character map")).expect("Character Map is in the Start menu");
        start(entry).unwrap();
        assert!(is(true), "the entry opened it");
        assert!(closed(entry));
        assert!(is(false));
        #[cfg(feature = "window")]
        assert!(icon(entry).is_some());
    }
}
