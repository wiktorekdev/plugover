//! The sender on Android. The Kotlin in android/kotlin is only what Android wants to start: a
//! service, an activity, and receivers for what it announces. They tell of it here (`Event`), and
//! are asked from here for what only they can do (`Ask`). The settings and all decisions are here.

#[cfg(target_os = "android")]
mod java;
pub mod keys;
pub mod updates;
pub mod usb;

use crate::{
    relay::{Relay, local::{Here, Shared}},
    state::{self, RelayState},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// What Android said.
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The process began. `name` is what this device is called in Android's settings.
    Start { dir: PathBuf, name: String, tv: bool, usb: bool },
    /// What is plugged in, which removable drives Android itself has open, the keyboards it uses, and
    /// whether the app may see their keys.
    Devices { devices: Vec<usb::Plugged>, mounted: Vec<usb::Volume>, keyboards: Vec<keys::Keyboard>, keys: bool },
    /// Something started the app that is not its user: the device was turned on (`boot`), the app was
    /// updated, or a USB device was plugged in. The answer says whether to share.
    Begin { boot: bool },
    /// Pressed in the notification.
    Stop,
    /// The tile in Android's panel was pressed.
    Flip,
    /// The tile is seen. The answer is what it shows.
    Tile,
    /// The service that keeps the process alive runs, or no longer does.
    Service { running: bool },
    Allowed(Allowed),
    /// The screens can be seen.
    Visible { on: bool },
    Installing(updates::Installing),
}

/// What the user lets the app do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct Allowed {
    pub notifications: bool,
    /// Android does not put the app to sleep to save the battery.
    pub background: bool,
    /// Whether Android has a screen to change that on; televisions often do not.
    pub can_ask_background: bool,
    /// Whether Android can put the tile into its panel, and it is not there.
    #[serde(default)]
    pub can_add_tile: bool,
}

/// What Android is asked for.
#[derive(Debug, Serialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask<'a> {
    /// Starts the service, which then says so.
    Serve,
    Unserve,
    /// The line in the notification.
    Say { title: &'a str, text: &'a str },
    /// Keeps the processor and Wi-Fi awake.
    Hold { on: bool },
    /// Asks the user to let the app use a USB device.
    Permit { device: &'a str },
    /// What the clock and the buttons at the edges of the screen are drawn over.
    Look { theme: Theme },
    /// Whether Android offers the app for every device that is plugged in.
    Offer { on: bool },
    Notifications,
    Background,
    /// Offers to put the tile into Android's panel.
    Tile,
    /// Opens Android's settings for accessibility services, to let the app see the keys.
    Keys,
    /// Opens Android's settings for drives, to eject one.
    Storage,
    /// Downloads to a file, or answers with what it got.
    Fetch { url: &'a str, file: Option<&'a Path> },
    /// Shows Android's own question about installing the file.
    Install { file: &'a Path },
}

#[cfg(target_os = "android")]
pub fn ask(what: Ask) -> Result<String> {
    java::ask(&serde_json::to_string(&what)?)
}

/// The screens are drawn on other systems too, for tests and pictures.
#[cfg(not(target_os = "android"))]
pub fn ask(what: Ask) -> Result<String> {
    anyhow::bail!("only Android can do this: {what:?}")
}

/// Asks where nobody waits for the answer.
fn tell(what: Ask) {
    if let Err(e) = ask(what) {
        eprintln!("{e:#}");
    }
}

/// What the app itself is set to. What is shared with whom is in `RelayState`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// What receivers call this device, when not by its own name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub sharing: bool,
    /// Share again after the device was turned on.
    pub boot: bool,
    /// Have Android offer the app for what is plugged in. Saying "always" there is the only way to
    /// use a device without being asked again.
    pub offer: bool,
    pub theme: Theme,
    pub update_checks: bool,
    /// The user does not want to be told that Android may stop the app.
    pub sleeps: bool,
    /// The user was asked to allow notifications.
    pub asked: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Default for Settings {
    fn default() -> Self {
        Self { name: None, sharing: true, boot: true, offer: true, theme: Theme::System, update_checks: true, sleeps: false, asked: false }
    }
}

struct Place {
    dir: PathBuf,
    name: String,
    tv: bool,
    usb: bool,
}

static PLACE: OnceLock<Place> = OnceLock::new();
static RELAY: Mutex<Option<Arc<Relay>>> = Mutex::new(None);
static SERVING: Mutex<Serving> = Mutex::new(Serving { on: false, trouble: None });
static VISIBLE: AtomicBool = AtomicBool::new(true);
static ALLOWED: Mutex<Option<Allowed>> = Mutex::new(None);

struct Serving {
    on: bool,
    /// Why it stopped by itself.
    trouble: Option<String>,
}

fn place() -> Result<&'static Place> {
    PLACE.get().context("Plugover did not start yet")
}

fn settings_file() -> Result<PathBuf> {
    Ok(place()?.dir.join("app.toml"))
}

pub fn relay_state() -> Result<PathBuf> {
    Ok(place()?.dir.join("relay.toml"))
}

pub fn settings() -> Settings {
    settings_file().and_then(|f| state::load(&f)).unwrap_or_default()
}

/// Changes the settings, and what Android has to know of them.
pub fn set(change: impl FnOnce(&mut Settings)) -> Result<Settings> {
    let (before, after) = state::update(&settings_file()?, |s: &mut Settings| {
        let before = s.clone();
        change(s);
        Ok((before, s.clone()))
    })?;
    if before.name != after.name {
        restart();
    }
    if (before.sharing, before.offer) != (after.sharing, after.offer) {
        ask(Ask::Offer { on: after.sharing && after.offer })?;
    }
    if before.sharing != after.sharing {
        ask(if after.sharing { Ask::Serve } else { Ask::Unserve })?;
    }
    if before.theme != after.theme {
        ask(Ask::Look { theme: after.theme })?;
    }
    Ok(after)
}

/// What receivers call this device.
pub fn name() -> String {
    settings().name.or_else(|| Some(place().ok()?.name.clone())).filter(|n| !n.is_empty()).unwrap_or_else(|| "Android".into())
}

/// The name it has in Android's settings.
pub fn own_name() -> String {
    place().map(|p| p.name.clone()).unwrap_or_default()
}

pub fn television() -> bool {
    // Off Android only for pictures.
    cfg!(not(target_os = "android")) && std::env::var_os("PLUGOVER_TV").is_some() || place().is_ok_and(|p| p.tv)
}

/// Whether it can use USB devices at all. Some phones and televisions cannot.
pub fn has_usb() -> bool {
    place().is_ok_and(|p| p.usb)
}

pub fn visible() -> bool {
    VISIBLE.load(Ordering::SeqCst)
}

pub fn permissions() -> Option<Allowed> {
    *ALLOWED.lock().unwrap()
}

/// Whether the service runs, and why not if it failed.
pub fn serving() -> (bool, Option<String>) {
    let s = SERVING.lock().unwrap();
    (s.on, s.trouble.clone())
}

/// The one that serves, or that would.
pub fn relay() -> Result<Arc<Relay>> {
    let mut now = RELAY.lock().unwrap();
    if let Some(r) = &*now {
        return Ok(r.clone());
    }
    // Android keeps /sys from apps, so nothing is found there; `usb` knows the devices.
    let r = Arc::new(Relay::open(PathBuf::from("/sys"), relay_state()?)?);
    *now = Some(r.clone());
    Ok(r)
}

/// What Kotlin calls with an `Event`.
pub fn hear(event: &str) -> Result<String> {
    match serde_json::from_str(event).with_context(|| format!("not an event: {event}"))? {
        Event::Start { dir, name, tv, usb } => {
            let _ = PLACE.set(Place { dir, name, tv, usb });
            updates::tidy();
        }
        Event::Devices { devices, mounted, keyboards, keys } => {
            usb::replace(devices, mounted);
            keys::replace(keyboards, keys);
            #[cfg(target_os = "android")]
            {
                static STARTED: std::sync::Once = std::sync::Once::new();
                STARTED.call_once(|| drop(thread::spawn(usb::recover)));
            }
            if let Some(r) = &*RELAY.lock().unwrap() {
                r.bump();
            }
        }
        Event::Begin { boot } => {
            let s = settings();
            return Ok(if s.sharing && (s.boot || !boot) { "serve" } else { "" }.into());
        }
        Event::Stop => drop(set(|s| s.sharing = false)?),
        Event::Flip => drop(set(|s| s.sharing = !s.sharing)?),
        Event::Tile => {
            let on = settings().sharing;
            let here = RELAY.lock().unwrap().clone().filter(|_| on).and_then(|r| r.look_here().ok());
            return Ok(serde_json::json!({ "on": on, "says": brief(on, here.as_ref()) }).to_string());
        }
        Event::Service { running: true } => serve(),
        Event::Service { running: false } => {
            SERVING.lock().unwrap().on = false;
            hang_up();
        }
        Event::Allowed(now) => *ALLOWED.lock().unwrap() = Some(now),
        Event::Visible { on } => VISIBLE.store(on, Ordering::SeqCst),
        Event::Installing(how) => updates::installing(how),
    }
    Ok(String::new())
}

/// Has the app do what its settings say, when someone opens it.
pub fn wake() {
    let s = settings();
    tell(Ask::Look { theme: s.theme });
    tell(Ask::Offer { on: s.sharing && s.offer });
    if s.sharing && !serving().0 {
        tell(Ask::Serve);
    }
}

fn serve() {
    let mut now = SERVING.lock().unwrap();
    if std::mem::replace(&mut now.on, true) {
        return;
    }
    now.trouble = None;
    drop(now);
    run();
}

/// Ends the relay; the next one starts with nothing lent.
fn hang_up() {
    if let Some(r) = RELAY.lock().unwrap().take() {
        r.stop();
    }
}

/// With another name, for receivers that find it over the network.
fn restart() {
    if serving().0 {
        hang_up();
        run();
    } else {
        *RELAY.lock().unwrap() = None;
    }
}

fn run() {
    let begun = relay().and_then(|r| {
        let port = state::load::<RelayState>(&relay_state()?)?.port.unwrap_or(crate::proto::DEFAULT_PORT);
        Ok((r, port))
    });
    let (relay, port) = match begun {
        Ok(b) => b,
        Err(e) => return failed(&e),
    };
    let watched = relay.clone();
    thread::spawn(move || watch(&watched));
    thread::spawn(move || {
        // The one before may hold the port for a moment.
        for left in (0..20).rev() {
            match relay.clone().serve(port) {
                Err(e) if left > 0 && in_use(&e) => thread::sleep(Duration::from_millis(100)),
                Err(e) => return failed(&e),
                Ok(()) => return,
            }
        }
    });
}

fn in_use(e: &anyhow::Error) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
}

fn failed(e: &anyhow::Error) {
    eprintln!("the sender ended: {e:#}");
    let mut now = SERVING.lock().unwrap();
    (now.on, now.trouble) = (false, Some(format!("{e:#}")));
    drop(now);
    tell(Ask::Unserve);
}

/// Keeps the notification true, and the device awake while there is something to use.
fn watch(relay: &Relay) {
    let (mut said, mut held) = (None, None);
    while !relay.stopped() {
        if let Ok(here) = relay.look_here() {
            let now = summary(&here);
            if said.as_ref() != Some(&now) {
                tell(Ask::Say { title: &now.0, text: &now.1 });
                said = Some(now);
            }
            let hold = here.devices.iter().any(|d| ready(d) || d.info.lent_to.is_some());
            if held != Some(hold) {
                tell(Ask::Hold { on: hold });
                held = Some(hold);
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Shared, and Android lets the app use it.
fn ready(d: &Shared) -> bool {
    d.shared && !waiting(&d.info.busid)
}

/// The user has yet to let the app use what is at `busid`.
pub fn waiting(busid: &str) -> bool {
    usb::waiting(busid).is_some() || keys::waiting(busid)
}

/// Has Android ask its user to.
pub fn permit(busid: &str) -> Result<()> {
    if keys::waiting(busid) {
        return ask(Ask::Keys).map(drop);
    }
    usb::waiting(busid).map_or(Ok(()), |device| ask(Ask::Permit { device: &device }).map(drop))
}

/// The notification: who uses what, or else what is there to use.
fn summary(here: &Here) -> (String, String) {
    let used: Vec<String> = here.devices.iter().filter_map(|d| Some(format!("{} is used by {}", d.info.identity.title, d.info.lent_to.as_ref()?))).collect();
    if !used.is_empty() {
        return (used.join("\n"), String::new());
    }
    let title = "Sharing is on".to_string();
    if here.computers.is_empty() {
        return (title, "Add a receiver to use a device there".into());
    }
    let names: Vec<&str> = here.devices.iter().filter(|d| ready(d)).map(|d| d.info.identity.title.as_str()).collect();
    let text = match here.devices.iter().find(|d| d.shared) {
        _ if !names.is_empty() => names.join(", "),
        Some(d) => format!("Open Plugover to allow {}", d.info.identity.title),
        None => "No device is plugged in".into(),
    };
    (title, text)
}

/// The same in a few words, for the tile.
fn brief(on: bool, here: Option<&Here>) -> String {
    let used: Vec<&str> = here.iter().flat_map(|h| &h.devices).filter(|d| d.info.lent_to.is_some()).map(|d| d.info.identity.title.as_str()).collect();
    match used[..] {
        _ if !on => "Off".into(),
        [] => "On".into(),
        [one] => format!("{one} in use"),
        _ => format!("{} devices in use", used.len()),
    }
}

/// The app's log, which `eprintln!` ends up in; for someone who reports a problem.
pub fn log() -> String {
    let out = std::process::Command::new("logcat").args(["-d", "-t", "400", "-v", "time", "-s", "Rune:V", "Plugover:V", "AndroidRuntime:E"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Forgets pairings and settings. For "Start over".
pub fn reset() -> Result<()> {
    let dir = &place()?.dir;
    for f in ["relay.toml", "pairing.toml", "app.toml"] {
        match fs::remove_file(dir.join(f)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    restart();
    // Sharing is on again at first, and so is what Android has to know of.
    wake();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_are_understood_as_kotlin_writes_them() {
        for e in [
            json!({"event":"start","dir":"/data/user/0/x/files","name":"Shield","tv":true,"usb":true}),
            json!({"event":"devices","keys":true,"keyboards":[{"id":4,"name":"K380","vid":1133,"pid":45890,"descriptor":"a5"}],"mounted":[{"id":"AAAA-0001","label":"SanDisk"}],"devices":[{"name":"/dev/bus/usb/001/002","allowed":false,"vid":1133,"pid":49743,
                "class":0,"subclass":0,"protocol":0,"version":"99.0","configurations":1,"manufacturer":null,"product":"G29","serial":null,"input":null,
                "interfaces":[[3,0,0]]}]}),
            json!({"event":"begin","boot":false}),
            json!({"event":"stop"}),
            json!({"event":"flip"}),
            json!({"event":"tile"}),
            json!({"event":"service","running":true}),
            json!({"event":"allowed","notifications":true,"background":false,"can_ask_background":true}),
            json!({"event":"installing","state":"asking"}),
            json!({"event":"installing","state":"failed","why":"no room"}),
        ] {
            serde_json::from_value::<Event>(e.clone()).unwrap_or_else(|why| panic!("{e}: {why}"));
        }
    }

    #[test]
    fn the_notification_says_who_uses_what() {
        let here = |devices: serde_json::Value, computers: serde_json::Value| {
            serde_json::from_value::<Here>(json!({"id":"a","name":"Shield","version":"1","addresses":[],"new_devices":true,"pairing":null,"devices":devices,"computers":computers})).unwrap()
        };
        let pad = |lent: Option<&str>| json!([{"title":"DualSense","name":"DualSense","maker":"Sony","kind":"gamepad","source":"catalog","blocked":null,"id":"054c:0ce6","busid":"1-1","lent_to":lent,"shared":true}]);
        let pc = json!([{"id":"pc","name":"Desktop","online":true,"free_only":false}]);
        assert_eq!(summary(&here(pad(Some("Desktop")), pc.clone())).0, "DualSense is used by Desktop");
        assert_eq!(summary(&here(pad(None), pc.clone())), ("Sharing is on".into(), "DualSense".into()));
        assert_eq!(summary(&here(json!([]), pc)).1, "No device is plugged in");
        assert!(summary(&here(pad(None), json!([]))).1.contains("Add a receiver"));
        assert_eq!(brief(true, Some(&here(pad(Some("Desktop")), json!([])))), "DualSense in use");
        assert_eq!([brief(true, Some(&here(pad(None), json!([])))), brief(false, None)], ["On", "Off"]);
    }
}
