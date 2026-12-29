//! The Plugover window. It is a client of the host daemon, like the CLI: everything it shows and
//! does goes through the daemon's API, so it can close, or crash, without touching a device.
#![allow(clippy::too_many_arguments)]

mod activity;
mod battery;
mod bluetooth;
mod controls;
mod devices;
mod filter;
mod icons;
mod look;
mod network;
mod pairing;
mod relay;
mod settings;
#[cfg(any(test, debug_assertions))]
mod sample;
mod updates;

use crate::{
    api::{RelayStatus, Status},
    hostd::{self, Request},
};
use look::{Look, button, quiet};
use rune::{App as RuneApp, AppHandle, AppSpec, Cx, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Toast, ToastRegion};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    thread,
    time::Duration,
};

const APP_ID: &str = "plugover";
/// How often the devices are asked for. The daemon waits a little longer than this when it
/// quits, so the window sees it and closes (`Daemon::quit`).
const POLL: Duration = Duration::from_secs(1);

#[derive(clap::Args, Default)]
pub struct Args {
    /// Rune's own flags for pictures of the sample screens (`--snap out.png --scene devices`), in
    /// debug builds with `--features window,rune/devtools`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
    _tool: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Devices,
    Activity,
    Settings,
}

/// What is open on top of the page; the last one is in front.
#[derive(Clone, PartialEq)]
enum Sheet {
    Pair,
    Code,
    Bluetooth { relay: String },
    ForgetBluetooth { relay: String, address: String, name: String },
    Relay { id: String },
    Rename { id: String },
    Forget { id: String },
    Controls { relay: String, busid: String },
    Event,
    Report,
    Change { relay: Option<String>, name: String, version: String },
}

#[derive(Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    theme: Theme,
    compact: bool,
    graphs: bool,
    battery_alerts: bool,
    battery_at: u8,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { theme: Theme::System, compact: false, graphs: true, battery_alerts: true, battery_at: 15 }
    }
}

struct Note {
    id: u64,
    title: String,
    detail: Option<String>,
    bad: bool,
}

pub struct App {
    /// Where the daemon listens; none for the sample state, which asks nobody.
    api: Option<(PathBuf, AppHandle<App>)>,
    status: Option<Status>,
    /// Why the last look at the daemon failed.
    down: Option<String>,
    page: Page,
    sheets: Vec<Sheet>,
    /// The one open menu or list.
    menu: Option<String>,
    /// What is being done, by the thing it is done to.
    busy: HashMap<String, &'static str>,
    notes: Vec<Note>,
    next_note: u64,
    prefs: Prefs,
    width: f32,
    devices: devices::State,
    network: network::State,
    battery: battery::State,
    pairing: pairing::State,
    bluetooth: bluetooth::State,
    relay: relay::State,
    controls: controls::State,
    activity: activity::State,
    settings: settings::State,
    updates: HashMap<Option<String>, updates::State>,
    warned: HashSet<String>,
}

fn prefs_file() -> PathBuf {
    crate::config_dir().join("window.toml")
}

impl App {
    fn new(api: Option<(PathBuf, AppHandle<App>)>) -> Self {
        Self {
            prefs: api.as_ref().and_then(|_| crate::state::load(&prefs_file()).ok()).unwrap_or_default(),
            battery: api.as_ref().map(|_| battery::State::load()).unwrap_or_default(),
            api,
            status: None,
            down: None,
            page: Page::Devices,
            width: SIZE.0,
            sheets: Vec::new(),
            menu: None,
            busy: HashMap::new(),
            notes: Vec::new(),
            next_note: 0,
            devices: Default::default(),
            network: Default::default(),
            pairing: Default::default(),
            bluetooth: Default::default(),
            relay: Default::default(),
            controls: Default::default(),
            activity: Default::default(),
            settings: Default::default(),
            updates: HashMap::new(),
            warned: HashSet::new(),
        }
    }

    /// Asks the daemon off the window's thread and hands the answer to `then`.
    fn ask<T: DeserializeOwned + Send + 'static>(&self, req: Request, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        let Some((socket, handle)) = self.api.clone() else { return };
        thread::spawn(move || {
            let answer = hostd::ask::<T>(&socket, &req).map_err(|e| format!("{e:#}"));
            handle.update(move |s, tx| then(s, answer, tx));
        });
    }

    fn app_action<T: DeserializeOwned + Send + 'static>(&self, action: &str, body: Value, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        self.ask(Request::App { action: action.into(), body }, then);
    }

    /// Runs `then` after a while.
    fn later(&self, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        let Some((_, handle)) = self.api.clone() else { return };
        thread::spawn(move || {
            thread::sleep(wait);
            handle.update(then);
        });
    }

    /// Does something to one thing (`on`, which shows `doing` meanwhile), says how it went and
    /// looks at the devices again.
    fn act(&mut self, on: impl Into<String>, doing: &'static str, req: Request, done: Option<String>) {
        let on = on.into();
        if self.busy.contains_key(&on) {
            return;
        }
        self.busy.insert(on.clone(), doing);
        self.ask::<Value>(req, move |s, answer, _| {
            match answer {
                Ok(_) => {
                    if let Some(done) = done {
                        s.note(done, None);
                    }
                }
                Err(e) => s.problem("That did not work", e),
            }
            // It stays busy until the devices show the change, so nothing flickers back.
            s.refresh(move |s| {
                s.busy.remove(&on);
            });
        });
    }

    fn refresh(&self, then: impl FnOnce(&mut App) + Send + 'static) {
        self.ask::<Status>(Request::Status, move |s, answer, tx| {
            s.take_status(answer, tx);
            then(s);
        });
    }

    fn take_status(&mut self, answer: Result<Status, String>, tx: &mut Tx) {
        match answer {
            Ok(status) if status.quitting => tx.quit(),
            Ok(status) => {
                self.network.record(&status);
                if self.battery.record(&status, crate::state::now()) && self.api.is_some() {
                    self.battery.save();
                }
                self.warn_batteries(&status);
                self.updates_seen(&status);
                self.down = None;
                // Plugover was updated under this window; the new one comes with its own.
                let ours = crate::proto::VERSION;
                if status.version != ours && self.status.as_ref().is_some_and(|s| s.version == ours) {
                    self.app_action::<Value>("window", serde_json::json!({}), |_, _, tx| tx.quit());
                }
                self.status = Some(status);
                self.bluetooth_moved();
                if self.status.as_ref().is_some_and(|s| s.relays.is_empty()) {
                    self.look_for_first();
                }
                // What a sheet was about may be gone.
                let gone = |s: &App, sheet: &Sheet| match sheet {
                    Sheet::Bluetooth { relay } | Sheet::ForgetBluetooth { relay, .. } => s.relay(relay).is_none_or(|r| !r.online),
                    Sheet::Relay { id } | Sheet::Rename { id } | Sheet::Forget { id } => s.relay(id).is_none(),
                    Sheet::Controls { relay, busid } => {
                        s.relay(relay).is_none_or(|r| !r.devices.iter().any(|d| d.info.busid == *busid && d.state == crate::api::DeviceState::Here))
                    }
                    _ => false,
                };
                let sheets = std::mem::take(&mut self.sheets);
                self.sheets = sheets.into_iter().filter(|sheet| !gone(self, sheet)).collect();
            }
            Err(e) => self.down = Some(e),
        }
    }

    fn relay(&self, id: &str) -> Option<&RelayStatus> {
        self.status.as_ref()?.relays.iter().find(|r| r.id == id)
    }

    fn warn_batteries(&mut self, status: &Status) {
        if !self.prefs.battery_alerts {
            return;
        }
        let mut low = Vec::new();
        for r in &status.relays {
            for d in &r.devices {
                let Some(b) = d.info.battery.as_ref().filter(|_| d.info.identity.blocked.is_none()) else { continue };
                let key = format!("{}/{}/{}", r.id, d.info.busid, d.info.id);
                if b.charging || b.percent > self.prefs.battery_at {
                    self.warned.remove(&key);
                } else if self.warned.insert(key) {
                    low.push((format!("{} · {}% battery", d.info.identity.title, b.percent), r.name.clone()));
                }
            }
        }
        for (title, relay) in low {
            self.note(title, Some(relay));
        }
    }

    fn note(&mut self, title: impl Into<String>, detail: Option<String>) {
        self.show_note(title.into(), detail, false);
    }

    fn problem(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.show_note(title.into(), Some(detail.into()), true);
    }

    fn show_note(&mut self, title: String, detail: Option<String>, bad: bool) {
        self.next_note += 1;
        let id = self.next_note;
        self.notes.push(Note { id, title, detail, bad });
        if self.notes.len() > 3 {
            self.notes.remove(0);
        }
        self.later(Duration::from_secs(if bad { 9 } else { 4 }), move |s, _| s.notes.retain(|n| n.id != id));
    }

    fn open(&mut self, sheet: Sheet) {
        self.menu = None;
        self.sheets.push(sheet);
    }

    fn close(&mut self) {
        self.menu = None;
        match self.sheets.pop() {
            Some(Sheet::Bluetooth { .. }) => self.bluetooth.stop(),
            Some(Sheet::Controls { .. }) => self.controls = Default::default(),
            _ => {}
        }
    }

    fn set_prefs(&mut self, change: impl FnOnce(&mut Prefs)) {
        change(&mut self.prefs);
        if self.api.is_some()
            && let Err(e) = crate::state::save(&prefs_file(), &self.prefs)
        {
            self.problem("The setting was not saved", format!("{e:#}"));
        }
    }
}

fn header(s: &App, l: &Look) -> El {
    // All as wide as each other, and wider the more room there is.
    let wide = 106.0 + ((l.width - 860.0) * 0.2).clamp(0.0, 38.0);
    let mut tabs = row().key("tabs").role("tablist").label("Pages").gap(4.0).padding(4.0).radius(11.0).fill(l.base).border(1.0, l.line).motion(look::SNAP);
    for (page, name, lead) in [(Page::Devices, "Devices", &icons::CABLE), (Page::Activity, "Activity", &icons::HISTORY), (Page::Settings, "Settings", &icons::SLIDERS_HORIZONTAL)] {
        let on = s.page == page;
        let mut tab = row()
            .key(name)
            .role("tab")
            .label(name)
            .checked(on)
            .focusable(true)
            .size(wide, 32.0)
            .gap(7.0)
            .center()
            .radius(8.0)
            .fill(if on { l.raised } else { rune::Color::TRANSPARENT })
            .border(1.0, if on { l.line } else { rune::Color::TRANSPARENT })
            .hover(l.hover)
            .on_press(move |s: &mut App| s.go(page))
            .child(icon(lead, 16.0).key("icon").color(if on { l.violet } else { l.dim }))
            .child(text(name).key("name").font(look::STRONG).color(if on { l.ink } else { l.dim }).a11y_hidden());
        if page == Page::Settings && s.status.as_ref().is_some_and(|s| s.update.is_some()) {
            tab = tab.child(el().key("update").size(7.0, 7.0).radius(3.5).fill(l.violet).help("Update available"));
        }
        tabs = tabs.child(tab);
    }
    let brand = row()
        .key("brand")
        .gap(10.0)
        .center_y()
        .child(icon(&icons::MARK, 32.0).key("mark"))
        .child(text("Plugover").key("name").font(look::LOGO).color(l.ink));
    let mut right = row().key("right").gap(if l.width < 1000.0 { 12.0 } else { 16.0 }).center_y();
    if let Some(status) = &s.status {
        if l.width >= 1120.0 {
            right = right.child(
                row().key("host").gap(8.0).center_y()
                    .child(icon(&icons::MONITOR, 17.0).key("icon").color(l.ink))
                    .child(text(status.host.clone()).key("name").font(look::STRONG).color(l.ink).max_w(140.0).truncate()),
            );
        }
        right = right.child(text(stream_line(status)).key("stream").font(look::BODY).color(if status.session { l.good } else { l.dim }).max_w(if l.width < 1000.0 { 140.0 } else { 320.0 }).truncate());
        if !status.relays.is_empty() {
            right = right.child(button(l, "pair", "Pair relay", Some(&icons::PLUS), look::Tone::Plain).on_press(|s: &mut App| s.start_pairing()));
        }
    }
    // Placed by its icon, not by the larger area that takes clicks: as far from its neighbor as the
    // others, and in line with the right edge of the page.
    right = right.child(
        quiet(l, "docs", "Documentation", &icons::CIRCLE_QUESTION_MARK).mx(-8.5).on_press(|_: &mut App, tx: &mut Tx| {
            let _ = tx.open_url(crate::DOCS);
        }),
    );
    col()
        .key("header")
        .w_full()
        .child(row().key("top").w_full().h(70.0).center().fill(l.surface).child(row().key("bar").w_full().max_w(1280.0).px(28.0).center_y().justify_between().child(row().key("left").gap(if l.width < 1000.0 { 20.0 } else { 28.0 }).center_y().child(brand).child(tabs)).child(right)))
        .child(l.rule("line"))
}

fn stream_line(s: &Status) -> String {
    match (s.session, s.watching) {
        (true, _) if s.sessions.is_empty() => "Streaming".into(),
        (true, _) => format!("{} active", s.sessions.join(", ")),
        (false, true) => "Waiting for a stream".into(),
        (false, false) => "No active stream".into(),
    }
}

impl App {
    fn go(&mut self, page: Page) {
        self.menu = None;
        self.page = page;
        match page {
            Page::Activity => self.load_activity(),
            Page::Settings => self.load_settings(),
            Page::Devices => {}
        }
    }
}

const SIZE: (f32, f32) = (1180.0, 800.0);

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = match s.prefs.theme {
        Theme::System => cx.system_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    };
    let l = &Look::new(dark, s.width);
    let mut layer = Vec::new();
    let body = match (&s.status, s.page) {
        (None, _) => waiting(s, l),
        (Some(status), Page::Devices) if status.relays.is_empty() => pairing::first(s, l),
        (Some(status), Page::Devices) => devices::page(s, l, status, &mut layer),
        (Some(_), Page::Activity) => activity::page(s, l, &mut layer),
        (Some(status), Page::Settings) => settings::page(s, l, status, &mut layer),
    };
    let mut page = col().key("inner").w_full().max_w(1280.0).px(28.0).py(28.0).gap(20.0);
    if let Some(why) = s.down.as_ref().filter(|_| s.status.is_some()) {
        page = page.child(look::notice(l, "down", &format!("Plugover does not answer: {why}")));
    }
    page = page.child(body);
    for sheet in &s.sheets {
        match sheet {
            Sheet::Pair | Sheet::Code => pairing::sheet(s, l, sheet, &mut layer),
            Sheet::Bluetooth { relay } => bluetooth::sheet(s, l, relay, &mut layer),
            Sheet::ForgetBluetooth { relay, address, name } => bluetooth::forget(s, l, relay, address, name, &mut layer),
            Sheet::Relay { id } => relay::sheet(s, l, id, &mut layer),
            Sheet::Rename { id } => relay::rename(s, l, id, &mut layer),
            Sheet::Forget { id } => relay::forget(s, l, id, &mut layer),
            Sheet::Controls { relay, busid } => controls::sheet(s, l, relay, busid, &mut layer),
            Sheet::Event => activity::details(s, l, &mut layer),
            Sheet::Report => settings::report(s, l, &mut layer),
            Sheet::Change { relay, name, version } => updates::confirm(l, relay, name, version, &mut layer),
        }
    }
    if !s.notes.is_empty() {
        let mut region = ToastRegion::new();
        for n in &s.notes {
            let id = n.id;
            let mut toast = Toast::new(format!("note{id}"), n.title.clone())
                .wrap_title(true)
                .lead(icon(if n.bad { &icons::CIRCLE_ALERT } else { &icons::CHECK }, 18.0).color(if n.bad { l.danger } else { l.good }))
                .on_close(move |s: &mut App| s.notes.retain(|n| n.id != id))
                .closable();
            if let Some(detail) = &n.detail {
                toast = toast.description(detail.clone());
            }
            region = region.toast(toast.build(&l.k));
        }
        layer.push(region.build(&l.k));
    }
    let content = col()
        .w_full()
        .h_full()
        .fill(l.base)
        .on_layout(|s: &mut App, [_, _, w, _]| s.width = w)
        .child(header(s, l))
        .child(col().key(match s.page { Page::Devices => "devices", Page::Activity => "activity", Page::Settings => "settings" }).w_full().grow(1.0).items_center().scroll(ScrollSpec::default()).child(page));
    rune_kit::root(content, layer)
}

fn waiting(s: &App, l: &Look) -> El {
    let mut body = col().key("waiting").w_full().h(320.0).center().gap(14.0);
    body = match &s.down {
        None => body.child(rune_kit::Spinner::new().size(22.0).build(&l.k)),
        Some(why) => body
            .child(text("Plugover does not answer").key("title").font(look::HEAD).color(l.ink))
            .child(text(why.clone()).key("why").font(look::BODY).color(l.dim).max_w(560.0).wrap()),
    };
    body
}

fn spec() -> AppSpec<App> {
    AppSpec {
        fonts: &[include_bytes!("../../data/fonts/geist.ttf"), include_bytes!("../../data/fonts/grotesk.ttf")],
        families: ("Geist", "ui-monospace"),
        min_size: Some((860.0, 520.0)),
        #[cfg(debug_assertions)]
        scenes: sample::SCENES,
        ..AppSpec::new("Plugover", SIZE, || App::new(None), view)
    }
}

pub fn run(socket: PathBuf, _args: Args) {
    // Run from memory on Linux, the process would be named after a number.
    #[cfg(target_os = "linux")]
    let _ = std::fs::write("/proc/self/comm", "plugover");
    #[cfg(debug_assertions)]
    if !_args._tool.is_empty() {
        return rune::run(spec());
    }
    rune::set_app_id(APP_ID);
    // The icon build.rs puts into the program.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    // A second start brings the open window to the front; a build being worked on is its own app.
    if !rune::single_instance(if cfg!(debug_assertions) { "plugover-debug" } else { APP_ID }) {
        return;
    }
    let app = RuneApp::new(spec());
    let handle = app.handle();
    let polling = (socket.clone(), handle.clone());
    let mut started = false;
    app.centered()
        .init(move || App::new(Some((socket, handle))))
        .on_ready(move |_| {
            if std::mem::replace(&mut started, true) {
                return;
            }
            let (socket, handle) = polling.clone();
            // A laptop's screen can be lower than the window, title bar and taskbar together.
            let low = |d: &rune::Display| d.primary && f64::from(d.size.1) / d.scale < f64::from(SIZE.1) + 90.0;
            if rune::displays().iter().any(low) {
                handle.update(|_, tx| tx.toggle_maximized());
            }
            thread::spawn(move || {
                loop {
                    let answer = hostd::ask::<Status>(&socket, &Request::Status).map_err(|e| format!("{e:#}"));
                    handle.update(move |s, tx| s.take_status(answer, tx));
                    thread::sleep(POLL);
                }
            });
        })
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_screen_draws_in_both_themes_and_down_to_the_smallest_window() {
        for (name, scene) in sample::SCENES {
            for (theme, size) in [(Theme::Dark, (1180.0, 800.0)), (Theme::Light, (860.0, 520.0))] {
                let mut s = App::new(None);
                scene(&mut s);
                s.prefs.theme = theme;
                let mut rt = rune::Runtime::new(s, view, size, rune::Env { system_dark: false, scale: 1.0 });
                rt.frame(0.0);
                rt.frame(0.1);
                assert!(rt.find("header").is_some(), "{name}");
                assert_eq!(rt.state.width, size.0, "{name}");
            }
        }
    }

    #[test]
    fn a_sheet_closes_with_what_it_was_about() {
        let mut s = App::new(None);
        s.status = Some(sample::status());
        s.sheets = vec![Sheet::Controls { relay: sample::RELAY.into(), busid: "1-1".into() }, Sheet::Report];
        let mut next = sample::status();
        next.relays[0].devices.retain(|d| d.info.busid != "1-1");
        let mut tx = Tx::default();
        s.take_status(Ok(next), &mut tx);
        assert!(s.sheets == [Sheet::Report]);
    }

    /// Typing, choosing and going on typing, through the window's real input handling.
    #[test]
    fn a_filter_is_typed_chosen_and_taken_off() {
        let mut s = App::new(None);
        sample::scene(&mut s, "activity");
        let mut rt = rune::Runtime::new(s, view, (1180.0, 800.0), rune::Env { system_dark: true, scale: 1.0 });
        let frames = |rt: &mut rune::Runtime<App>| (0..5).for_each(|_| { rt.frame(0.1); });
        frames(&mut rt);
        rt.click("search");
        rt.ime(rune::Ime::Commit("dev".into()));
        frames(&mut rt);
        rt.click("option0");
        frames(&mut rt);
        assert_eq!(rt.state.activity.query(), "device:");
        // The field has the focus back, so the keyboard goes on from here.
        rt.ime(rune::Ime::Commit("g29".into()));
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
        frames(&mut rt);
        assert_eq!(rt.state.activity.query(), "device:\"Logitech G29 Driving Force\" ");
        rt.click("error");
        assert!(rt.state.activity.query().ends_with("type:error"));
        rt.click("error");
        assert!(!rt.state.activity.query().contains("type:"));
    }

    #[test]
    fn a_name_being_typed_is_not_overwritten() {
        let mut s = App::new(None);
        sample::scene(&mut s, "details");
        let mut rt = rune::Runtime::new(s, view, (1180.0, 800.0), rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        let field = format!("name-{}", sample::PAD_ROW);
        rt.click(&field);
        rt.ime(rune::Ime::Commit("Player 1".into()));
        rt.frame(0.1);
        rt.update(|s, tx| s.take_status(Ok(sample::status()), tx));
        rt.frame(0.1);
        assert_eq!(rt.state.devices.typed(sample::PAD_ROW), Some("Player 1"));
    }

    #[test]
    fn a_settings_switch_moves_as_soon_as_it_is_pressed() {
        let mut s = App::new(None);
        sample::scene(&mut s, "settings");
        let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        rt.click("autostart/switch");
        rt.click("update-checks/switch");
        rt.click("punktfunk/switch");
        assert_eq!(rt.state.settings.autostart, Some(false));
        assert_eq!(rt.state.settings.update_checks, Some(false));
        assert!(!rt.state.settings.follows("punktfunk"));
    }
}
