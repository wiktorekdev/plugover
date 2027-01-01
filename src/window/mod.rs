//! The Plugover window. It is a client of the host daemon and of the relay here, like the CLI:
//! everything it shows and does goes through them, so it can close, or crash, without touching a
//! device.
#![allow(clippy::too_many_arguments)]

mod automations;
mod battery;
mod bluetooth;
mod controls;
mod curve;
mod devices;
#[cfg(any(windows, test, debug_assertions))]
pub mod installer;
mod look;
mod network;
mod pairing;
mod relay;
mod settings;
mod sharing;
#[cfg(any(test, debug_assertions))]
mod sample;
mod time;
mod updates;

use crate::{
    api::{RelayStatus, Status},
    hostd::{self, Request},
    icons,
};
use look::{Look, quiet};
use rune::{App as RuneApp, AppHandle, AppSpec, Cx, El, ScrollSpec, Tx, col, el, icon, row, text};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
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
    Automations,
    /// The relay on this computer.
    Sharing,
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
    /// Asks before a drive or a network adapter is moved.
    Careful,
    /// A code for another computer to pair with the relay here.
    Invite,
    /// A computer the relay here is paired with.
    Unpair { id: String },
    /// Asks before the settings of a file replace those here.
    Restore,
    /// Asks before this computer becomes a receiver, a sender or both.
    Roles { to: (bool, bool) },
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
    /// Whether the window has round corners, where it draws them itself.
    round_corners: bool,
    /// The network graphs under each relay's name.
    graphs: bool,
    /// Kept by the host since 0.20, which takes them over from here once.
    battery_alerts: bool,
    battery_at: u8,
    /// This computer was told to update to this version and its senders after it, which the window
    /// of the new version does.
    #[serde(skip_serializing_if = "Option::is_none")]
    senders_next: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { theme: Theme::System, compact: false, round_corners: true, graphs: false, battery_alerts: true, battery_at: 15, senders_next: None }
    }
}

struct Note {
    id: u64,
    title: String,
    detail: Option<String>,
    bad: bool,
    /// Its words are out. They slide out of the icon, and back in before it goes.
    open: bool,
}

pub struct App {
    /// Where the daemon listens; none for the sample state, which asks nobody.
    api: Option<(PathBuf, AppHandle<App>)>,
    /// Whether this computer is a host, and a relay.
    roles: (bool, bool),
    /// The daemon is looked at again and again.
    following: bool,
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
    automations: automations::State,
    network: network::State,
    battery: battery::State,
    pairing: pairing::State,
    bluetooth: bluetooth::State,
    relay: relay::State,
    controls: controls::State,
    sharing: sharing::State,
    settings: settings::State,
    updates: HashMap<Option<String>, updates::State>,
    /// Updating this computer updates its senders too.
    senders_too: bool,
    /// Whether the header says what streams: under the pointer, and for a moment after a change.
    stream: (bool, bool),
    /// Until when senders that show up are updated without being asked about.
    senders_until: Option<std::time::Instant>,
}

fn prefs_file() -> PathBuf {
    crate::config_dir().join("window.toml")
}

impl App {
    fn new(api: Option<(PathBuf, AppHandle<App>)>, roles: (bool, bool)) -> Self {
        Self {
            prefs: api.as_ref().and_then(|_| crate::state::load(&prefs_file()).ok()).unwrap_or_default(),
            battery: api.as_ref().map(|_| battery::State::load()).unwrap_or_default(),
            api,
            status: None,
            down: None,
            page: if roles == (false, true) { Page::Sharing } else { Page::Devices },
            roles,
            following: false,
            width: SIZE.0,
            sheets: Vec::new(),
            menu: None,
            busy: HashMap::new(),
            notes: Vec::new(),
            next_note: 0,
            devices: Default::default(),
            automations: Default::default(),
            network: Default::default(),
            pairing: Default::default(),
            bluetooth: Default::default(),
            relay: Default::default(),
            controls: Default::default(),
            sharing: Default::default(),
            settings: Default::default(),
            updates: HashMap::new(),
            senders_too: true,
            stream: (false, false),
            senders_until: None,
        }
    }

    /// Does `work` off the window's thread and hands the answer to `then`. What it changes moves
    /// like what a press changes, unless `then` says `tx.instant()`.
    fn aside<T: Send + 'static>(&self, work: impl FnOnce() -> anyhow::Result<T> + Send + 'static, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        let Some((_, handle)) = self.api.clone() else { return };
        thread::spawn(move || {
            let answer = work().map_err(|e| format!("{e:#}"));
            handle.update(move |s, tx| {
                tx.animated();
                then(s, answer, tx);
            });
        });
    }

    /// Asks the daemon.
    fn ask<T: DeserializeOwned + Send + 'static>(&self, req: Request, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        let Some((socket, _)) = self.api.clone() else { return };
        self.aside(move || hostd::ask::<T>(&socket, &req), then);
    }

    fn app_action<T: DeserializeOwned + Send + 'static>(&self, action: &str, body: Value, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        self.ask(Request::App { action: action.into(), body }, then);
    }

    /// Looks at the daemon again and again, from now on.
    fn follow(&mut self) {
        let Some((socket, handle)) = self.api.clone() else { return };
        if std::mem::replace(&mut self.following, true) {
            return;
        }
        thread::spawn(move || {
            loop {
                let answer = hostd::ask::<Status>(&socket, &Request::Status).map_err(|e| format!("{e:#}"));
                handle.update(move |s, tx| {
                    // It can stop being a receiver, and become one again.
                    if s.roles.0 {
                        s.take_status(answer, tx);
                    }
                });
                thread::sleep(POLL);
            }
        });
    }

    /// Runs `then` once what began to go round at `since` is back where it was, so that a quick
    /// answer does not flash by. A little later than that, so it never has to go all the way back.
    fn go_round(&self, since: Instant, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        let gone = since.elapsed().as_secs_f64();
        let whole = (gone / look::TURN).ceil().max(1.0) * look::TURN + 0.05;
        self.later(Duration::from_secs_f64(whole - gone), then);
    }

    /// Runs `then` after a while.
    fn later(&self, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
        let Some((_, handle)) = self.api.clone() else { return };
        thread::spawn(move || {
            thread::sleep(wait);
            handle.update(move |s, tx| {
                tx.animated();
                then(s, tx);
            });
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
                s.devices.turned.remove(&on);
            });
        });
    }

    /// Starts the daemon, which the window then sees by itself.
    fn start(&mut self) {
        let Some((socket, _)) = self.api.clone() else { return };
        self.busy.insert(START.into(), "Starting…");
        self.aside(move || crate::setup::start_if_stopped(&socket), |s, answer, _| {
            s.busy.remove(START);
            if let Err(e) = answer {
                s.problem("Plugover did not start", e);
            }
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
                // The first one only fills the empty window.
                if self.status.is_some() {
                    tx.animated();
                }
                self.network.record(&status);
                if self.battery.record(&status, crate::state::now()) && self.api.is_some() {
                    self.battery.save();
                }
                self.updates_seen(&status);
                self.down = None;
                // Plugover was updated under this window; the new one comes with its own.
                let ours = crate::proto::VERSION;
                if status.version != ours && self.status.as_ref().is_some_and(|s| s.version == ours) {
                    self.app_action::<Value>("window", serde_json::json!({}), |_, _, tx| tx.quit());
                }
                let streams = |s: &Status| (s.session, s.sessions.clone());
                if self.status.as_ref().is_some_and(|s| streams(s) != streams(&status)) {
                    self.stream.1 = true;
                    self.later(Duration::from_secs(4), |s, _| s.stream.1 = false);
                }
                self.status = Some(status);
                self.senders_follow();
                self.automations_follow();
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
            Err(e) => {
                tx.animated();
                self.down = Some(e);
            }
        }
    }

    fn relay(&self, id: &str) -> Option<&RelayStatus> {
        self.status.as_ref()?.relays.iter().find(|r| r.id == id)
    }

    fn note(&mut self, title: impl Into<String>, detail: Option<String>) {
        self.show_note(title.into(), detail, false);
    }

    fn problem(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        // Errors begin small, to follow others; here one stands alone.
        let detail: String = detail.into();
        let mut rest = detail.chars();
        let detail = rest.next().map(|c| c.to_uppercase().chain(rest).collect()).unwrap_or_default();
        self.show_note(title.into(), Some(detail), true);
    }

    fn show_note(&mut self, title: String, detail: Option<String>, bad: bool) {
        self.next_note += 1;
        let id = self.next_note;
        // What went well is told one at a time.
        self.notes.retain(|n| bad || n.bad);
        // The sample screens stand still.
        self.notes.push(Note { id, title, detail, bad, open: self.api.is_none() });
        if self.notes.len() > 3 {
            self.notes.remove(0);
        }
        let turn = move |s: &mut App, open: bool| s.notes.iter_mut().filter(|n| n.id == id).for_each(|n| n.open = open);
        let stay = Duration::from_secs(if bad { 9 } else { 3 });
        self.later(Duration::from_millis(160), move |s, _| turn(s, true));
        self.later(stay, move |s, _| turn(s, false));
        self.later(stay + Duration::from_millis(260), move |s, _| s.notes.retain(|n| n.id != id));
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

/// How tall the header is, which is the window's title bar too.
const HEADER: f32 = 54.0;

/// `controls` is the room the window's own buttons take at each side.
fn header(s: &App, l: &Look, controls: (f32, f32)) -> El {
    let mut tabs = row().key("tabs").role("tablist").label("Pages").gap(4.0);
    let (host, relay) = s.roles;
    for (page, name, there) in [(Page::Devices, "Devices", host || !relay), (Page::Automations, "Automations", s.automates()), (Page::Sharing, "Sharing", relay), (Page::Settings, "Settings", true)] {
        if !there {
            continue;
        }
        let on = s.page == page;
        let mut tab = row()
            .key(name)
            .role("tab")
            .label(name)
            .checked(on)
            .focusable(true)
            .h(32.0)
            .px(12.0)
            .gap(7.0)
            .center()
            .radius(8.0)
            .fill(if on { l.press } else { rune::Color::TRANSPARENT })
            .hover(l.hover)
            .on_press(move |s: &mut App| s.go(page))
            .child(text(name).key("name").font(look::STRONG).color(if on { l.ink } else { l.dim }).a11y_hidden());
        if page == Page::Settings && s.status.as_ref().is_some_and(|s| s.update.is_some()) {
            tab = tab.child(el().key("update").size(7.0, 7.0).radius(3.5).fill(l.violet).help("Update available"));
        }
        tabs = tabs.child(tab);
    }
    // One pace for all of it, or the words of `stream` slide over what is next to them.
    let mut right = row().key("right").gap(6.0).center_y().motion(rune::Spring::new(0.36, 0.0));
    if let Some(status) = &s.status {
        // Many never stream; only those who do want to know that nothing streams now.
        right = right.children((status.session || status.watching).then(|| stream(s, l, status)));
        if !status.relays.is_empty() {
            right = right.child(look::ghost(l, "pair", "Add sender", &icons::PLUS).on_press(|s: &mut App| s.start_pairing()));
        }
    }
    right = right.child(quiet(l, "docs", "Documentation", &icons::CIRCLE_QUESTION_MARK).on_press(|_: &mut App, tx: &mut Tx| {
        let _ = tx.open_url(crate::DOCS);
    }));
    row()
        .key("header")
        .w_full()
        .h(HEADER)
        .pl(18.0 + controls.0)
        .pr(12.0 + controls.1)
        .center_y()
        .justify_between()
        .window_drag()
        .child(row().key("left").gap(18.0).center_y().child(icon(&icons::MARK_WHITE, 24.0).key("mark").a11y_hidden()).child(tabs))
        .child(right)
}

/// The apps that stream, or that none does. Their icons are enough to know at a glance; what they
/// say slides out from behind them under the pointer, and by itself when that changes.
fn stream(s: &App, l: &Look, status: &Status) -> El {
    let what = if !status.session {
        "Waiting for a stream".into()
    } else if status.sessions.is_empty() {
        "Streaming".into()
    } else if l.width < 1000.0 {
        status.sessions.join(", ")
    } else {
        format!("Streaming with {}", status.sessions.join(" and "))
    };
    let open = s.stream.0 || s.stream.1;
    let apps = if status.sessions.is_empty() { vec![String::new()] } else { status.sessions.clone() };
    let last = apps.len() - 1;
    let icons = apps.iter().enumerate().map(|(i, app)| {
        let glyph = icon(icons::app(&app.to_ascii_lowercase()), 20.0).key("icon").color(if status.session { l.ink } else { l.dim });
        let live = (status.session && i == last).then(|| el().key("live").size(8.0, 8.0).radius(4.0).fill(l.good).border(1.5, l.frame[0]).absolute(14.0, 13.0));
        el().key(app.clone()).size(20.0, 20.0).ml(if i == 0 { 0.0 } else { 6.0 }).child(glyph).children(live)
    });
    let words = row().key("words").clip_x().h_full().center_y()
        .child(text(what.clone()).key("text").font(look::BODY).color(if status.session { l.ink } else { l.dim }).ml(9.0).nowrap().opacity(if open { 1.0 } else { 0.0 }).a11y_hidden());
    row().key("stream").role("status").label(what).h(32.0).px(8.0).center_y()
        .on_hover_change(|s: &mut App, inside, tx| {
            tx.animated();
            s.stream.0 = inside;
        })
        .children(icons)
        .child(if open { words } else { words.w(0.0) })
}

impl App {
    fn go(&mut self, page: Page) {
        self.menu = None;
        self.close_value();
        self.page = page;
        match page {
            Page::Settings => self.load_settings(),
            Page::Automations => {
                self.scan_apps();
                self.load_automations();
            }
            Page::Devices | Page::Sharing => {}
        }
    }
}

/// What is busy while the daemon starts.
const START: &str = "start";

const SIZE: (f32, f32) = (1040.0, 700.0);

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = match s.prefs.theme {
        Theme::System => cx.system_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    };
    let l = &Look::new(dark, s.width);
    cx.focus_ring(2.0, 1.0, l.violet);
    cx.press_on_return();
    let mut layer = Vec::new();
    let body = match (&s.status, s.page) {
        (_, Page::Sharing) => sharing::page(s, l),
        (_, Page::Settings) if s.roles == (false, true) => settings::relay_page(s, l),
        (None, _) => waiting(s, l),
        (Some(status), Page::Devices) if status.relays.is_empty() => pairing::first(s, l),
        (Some(status), Page::Devices) => devices::page(s, l, status, &mut layer),
        (Some(_), Page::Automations) => automations::page(s, l, &mut layer),
        (Some(status), Page::Settings) => settings::page(s, l, status, &mut layer),
    };
    // Rows of devices reach further out than their text, to light up under the pointer.
    let side = if matches!(s.page, Page::Devices | Page::Sharing) { 12.0 } else { 24.0 };
    // Automations have the whole pane, and scroll by themselves.
    let whole = s.page == Page::Automations && s.status.is_some();
    let mut page = if whole { col().key("inner").w_full().h_full() } else { col().key("inner").w_full().max_w(1180.0).px(side).pt(14.0).pb(24.0).gap(16.0) };
    if let Some(why) = s.down.as_ref().filter(|_| s.status.is_some()) {
        page = page.child(l.panel("down").border(1.0, l.danger.alpha(0.35)).child(row().key("in").w_full().px(18.0).py(14.0).gap(16.0).center_y().child(stopped(l, why).grow(1.0).shrink()).child(start(s, l))));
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
            Sheet::Careful => devices::careful(s, l, &mut layer),
            Sheet::Invite => sharing::invite(s, l, &mut layer),
            Sheet::Unpair { id } => sharing::unpair(s, l, id, &mut layer),
            Sheet::Roles { to } => settings::ask_roles(s, l, *to, &mut layer),
            Sheet::Restore => settings::restore(l, &mut layer),
            Sheet::Report => settings::report(s, l, &mut layer),
            Sheet::Change { relay, name, version } => updates::confirm(s, l, relay, name, version, &mut layer),
        }
    }
    if !s.notes.is_empty() {
        layer.push(notes(s, l));
    }
    // Pages change on the pane, which stays.
    let holder = col()
        .key(match s.page { Page::Devices => "devices", Page::Automations => "automations", Page::Sharing => "sharing", Page::Settings => "settings" })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .transition(look::through());
    // What goes on under an edge fades out before it, so nothing looks cut or stuck to it.
    let page = if whole { holder } else { holder.scroll(ScrollSpec::default()).scroll_edge_fade(28.0) }.child(page);
    let pane = col()
        .key("pane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(l.base)
        .linear_gradient(std::f32::consts::PI, [(0.0, l.base), (1.0, if l.dark { rune::Color::srgb(0x191328) } else { l.base })])
        .child(page);
    let [frame, light] = l.frame;
    // Even at both sides, so the page's edge looks the same all around. It is brighter while a
    // stream runs; nothing moves otherwise, so an open window costs a game nothing.
    let streaming = s.status.as_ref().is_some_and(|s| s.session);
    let glow = el().key("glow").w_full().h(260.0).absolute(0.0, 0.0).a11y_hidden()
        .radial_gradient([0.5, 0.0], [l.width.max(1.0) * 0.6, 260.0], [(0.0, light), (1.0, light.alpha(0.0))])
        .opacity(if streaming { 1.0 } else { 0.5 })
        .motion(rune::Spring::new(1.2, 0.0));
    let bar = cx.chrome_insets();
    // The bar is dark in both themes, and so is what stands on it.
    let on_bar = &Look { dim: rune::Color::srgb(if dark { 0xaaa3bb } else { 0xd6ccf2 }), ..Look::new(true, s.width) };
    cx.caption_color(on_bar.ink);
    let content = col()
        .w_full()
        .h_full()
        .fill(frame)
        .motion(look::SNAP)
        .on_layout(|s: &mut App, [_, _, w, _]| s.width = w)
        .child(glow)
        .child(header(s, on_bar, (bar.leading, bar.trailing)))
        .child(col().key("below").w_full().grow(1.0).min_h(0.0).child(pane));
    shaped(cx, s.prefs.round_corners, rune_kit::root(content, layer))
}

/// Rounds the corners of the window itself, with everything in it. Windows does that by itself;
/// on Linux a window that draws its own title bar has to. One that touches the screen's edges or
/// another window keeps them square, or what is behind would show there.
fn shaped(cx: &mut Cx<App>, round: bool, content: El) -> El {
    let snug = cx.is_maximized() || cx.is_full_screen() || cx.tiled_edges().is_some_and(|e| e.any());
    let radius = if cfg!(target_os = "linux") && round && !snug { 12.0 } else { 0.0 };
    el().key("window").w_full().h_full().clip_corners([radius; 4])
        .on_paste(|s: &mut App, text: &str, _: &mut Tx| if s.page == Page::Automations {
            s.paste(text);
        })
        .child(content)
}

/// What was done and what went wrong, in the middle at the bottom, away from the rows' buttons.
fn notes(s: &App, l: &Look) -> El {
    let one = |n: &Note| {
        let (id, color) = (n.id, if n.bad { l.danger } else { l.good });
        let mut words = col().key("words").pl(10.0).pr(6.0).gap(2.0).max_w(440.0).child(text(n.title.clone()).key("title").font(look::STRONG).color(l.ink).nowrap());
        if let Some(detail) = &n.detail {
            words = words.child(text(detail.clone()).key("detail").font(look::BODY).color(l.dim).wrap());
        }
        let clip = row().key("clip").clip_x().items_center().opacity(if n.open { 1.0 } else { 0.0 }).a11y_hidden().child(words);
        let mark = icon(if n.bad { &icons::CIRCLE_ALERT } else { &icons::CHECK }, 18.0).key("icon").color(color);
        let pill = row().key(format!("note{id}")).role(if n.bad { "alert" } else { "status" }).label(n.title.clone()).description(n.detail.clone().unwrap_or_default())
            .min_h(40.0).px(11.0).py(if n.detail.is_some() { 11.0 } else { 0.0 }).center_y().radius(20.0).fill(l.k.c.layer_01).cursor(rune::Cursor::Pointer)
            .motion(look::SNAP).transition(rune::Transition::move_edge(rune::Edge::Bottom))
            .on_press(move |s: &mut App| s.notes.retain(|n| n.id != id))
            .child(mark).child(if n.open { clip } else { clip.w(0.0).h(18.0) });
        l.k.elevate(pill, &l.k.elevation.floating)
    };
    col().key("notes").role("region").label("Notifications").pin(Some(0.0), None, Some(0.0), Some(24.0)).items_center().gap(8.0).children(s.notes.iter().map(one))
}

fn waiting(s: &App, l: &Look) -> El {
    let mut body = col().key("waiting").w_full().h(320.0).center().gap(14.0);
    body = match &s.down {
        None => body.child(look::ring(l, 22.0, l.dim)),
        Some(why) => body
            .child(stopped(l, why))
            .child(start(s, l)),
    };
    body
}

/// Why the window has nothing new to show, in words for who only wants it back.
fn stopped(l: &Look, why: &str) -> El {
    let what = if why.contains("is not running") { "Plugover is not running".into() } else { format!("Plugover does not answer: {why}") };
    text(what).key("stopped").role("alert").font(look::BODY).color(l.dim).max_w(560.0).wrap()
}

fn start(s: &App, l: &Look) -> El {
    let busy = s.busy.contains_key(START);
    look::when(!busy, look::button(l, "start", if busy { "Starting…" } else { "Start" }, None, look::Tone::Plain), |s, _| s.start())
}

fn spec() -> AppSpec<App> {
    AppSpec {
        fonts: &[include_bytes!("../../data/fonts/geist.ttf")],
        families: ("Geist", "ui-monospace"),
        min_size: Some((860.0, 520.0)),
        #[cfg(debug_assertions)]
        scenes: sample::SCENES,
        ..AppSpec::new("Plugover", SIZE, || App::new(None, (true, false)), view)
    }
}

/// Where the system looks for graphics drivers.
#[cfg(target_os = "linux")]
const DRIVERS: [&str; 3] = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "__EGL_VENDOR_LIBRARY_FILENAMES"];

/// Rune gives a window with round corners to the graphics card whenever it finds one, so it is not
/// to find one. Where this does not help, the window is drawn by the card as before.
#[cfg(target_os = "linux")]
fn hide_drivers() -> [Option<std::ffi::OsString>; 3] {
    DRIVERS.map(|name| {
        let before = std::env::var_os(name);
        // SAFETY: nothing else runs in this process yet.
        unsafe { std::env::set_var(name, "/dev/null") };
        before
    })
}

/// Undoes [`hide_drivers`] once the window is there, or a browser opened from it would find none.
#[cfg(target_os = "linux")]
fn show_drivers(before: &[Option<std::ffi::OsString>; 3]) {
    for (name, value) in DRIVERS.iter().zip(before) {
        // SAFETY: only the thread this runs on, the window's, uses libraries that read variables
        // without Rust's lock.
        unsafe {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
    }
}

pub fn run(socket: PathBuf, roles: (bool, bool), _args: Args) {
    // Run from memory on Linux, the process would be named after a number.
    #[cfg(target_os = "linux")]
    let _ = std::fs::write("/proc/self/comm", "plugover");
    #[cfg(debug_assertions)]
    if !_args._tool.is_empty() && std::env::var_os("PLUGOVER_INSTALLER").is_some() {
        return installer::show_samples();
    }
    #[cfg(debug_assertions)]
    if !_args._tool.is_empty() && std::env::var_os("PLUGOVER_ANDROID").is_some() {
        return crate::app::show_samples();
    }
    #[cfg(debug_assertions)]
    if !_args._tool.is_empty() {
        return rune::run(spec());
    }
    #[cfg(target_os = "linux")]
    let drivers = hide_drivers();
    rune::set_app_id(APP_ID);
    // The icon build.rs puts into the program.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    // A second start brings the open window to the front; a build being worked on is its own app.
    if !rune::single_instance(if cfg!(debug_assertions) { "plugover-debug" } else { APP_ID }) {
        return;
    }
    let app = RuneApp::new(spec());
    let (window, handle) = (app.handle(), app.handle());
    let mut started = false;
    app.centered()
        // For the round corners, see `shaped`.
        .transparent(cfg!(target_os = "linux"))
        // A graphics driver alone takes more memory than all the rest, and time to start.
        .cpu_first(rune::CpuFirst::Only)
        .titlebar(rune::Titlebar::new(HEADER).own_frame(true))
        .init(move || App::new(Some((socket, window)), roles))
        .on_ready(move |_| {
            if std::mem::replace(&mut started, true) {
                return;
            }
            #[cfg(target_os = "linux")]
            show_drivers(&drivers);
            // A laptop's screen can be lower than the window, title bar and taskbar together.
            let low = |d: &rune::Display| d.primary && f64::from(d.size.1) / d.scale < f64::from(SIZE.1) + 90.0;
            if rune::displays().iter().any(low) {
                handle.update(|_, tx| tx.toggle_maximized());
            }
            if roles.1 {
                handle.update(|s, _| s.open_relay(false));
            }
            if roles != (false, true) {
                handle.update(|s, _| s.follow());
            }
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
                let mut s = App::new(None, (true, false));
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
    fn a_note_leaves_the_buttons_beside_it_alone_and_goes_when_pressed() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "note");
        // Low enough for the first row to be as far down as the note.
        let mut rt = rune::Runtime::new(s, view, (1040.0, 218.0), rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        let (button, note) = (rt.find("connect").unwrap(), rt.find("note1").unwrap());
        assert!((button.1 - note.1).abs() < 20.0, "{button:?} {note:?}");
        rt.click("connect");
        assert_eq!(rt.state.busy.len(), 1);
        rt.click("note1");
        assert!(rt.state.notes.is_empty());
    }

    #[test]
    fn a_sheet_closes_with_what_it_was_about() {
        let mut s = App::new(None, (true, false));
        s.status = Some(sample::status());
        s.sheets = vec![Sheet::Controls { relay: sample::RELAY.into(), busid: "1-1".into() }, Sheet::Report];
        let mut next = sample::status();
        next.relays[0].devices.retain(|d| d.info.busid != "1-1");
        let mut tx = Tx::default();
        s.take_status(Ok(next), &mut tx);
        assert!(s.sheets == [Sheet::Report]);
    }

    #[test]
    fn a_row_opens_its_details_and_its_buttons_only_do_their_own_thing() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "devices");
        s.status.as_mut().unwrap().relays[0].devices.retain(|d| d.info.busid.starts_with("bt-"));
        let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        let field = format!("name-{}", sample::PAD_ROW);
        rt.click("connect");
        rt.frame(0.1);
        assert!(rt.find(&field).is_none(), "Return does not open the details");
        for open in [true, false] {
            rt.click("names-here");
            rt.frame(0.1);
            assert_eq!(rt.find(&field).is_some(), open);
        }
        rt.click("speed");
        rt.frame(0.1);
        assert!(rt.find("network").is_some(), "the round trip shows the graphs");
    }

    #[test]
    fn a_pairing_code_shows_a_digit_in_each_box() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "code");
        let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        rt.click("digits");
        rt.ime(rune::Ime::Commit("48-2 9".into()));
        rt.frame(0.1);
        assert_eq!(rt.state.pairing.code.text, "4829");
        assert!(rt.find("typed3").is_some() && rt.find("typed4").is_none());
    }

    #[test]
    fn a_name_being_typed_is_not_overwritten() {
        let mut s = App::new(None, (true, false));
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
    fn sharing_a_drive_asks_first_and_other_devices_do_not() {
        let mut s = App::new(None, (false, true));
        s.sharing.sample();
        s.sharing.here.as_mut().unwrap().devices.retain(|d| d.info.busid == "1-5" || d.info.busid == "1-6");
        for (busid, asks) in [("1-5", false), ("1-6", true)] {
            let mut one = App::new(None, (false, true));
            one.sharing.here = s.sharing.here.clone();
            one.sharing.here.as_mut().unwrap().devices.retain(|d| d.info.busid == busid);
            let mut rt = rune::Runtime::new(one, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
            rt.frame(0.1);
            assert!(rt.find("Devices").is_none(), "a sender has no tab for a receiver's devices");
            rt.click("shared/switch");
            rt.frame(0.1);
            assert_eq!(rt.state.sheets.contains(&Sheet::Careful), asks);
        }
    }

    #[test]
    fn a_settings_switch_moves_as_soon_as_it_is_pressed() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "settings");
        let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        rt.click("autostart/switch");
        rt.click("punktfunk/switch");
        assert_eq!(rt.state.settings.autostart, Some(false));
        assert!(!rt.state.settings.follows("punktfunk"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_streams_is_told_under_the_pointer() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "devices");
        let mut rt = rune::Runtime::new(s, view, (1180.0, 800.0), rune::Env { system_dark: true, scale: 1.0 });
        // It gets wider towards the left.
        let middle = |rt: &mut rune::Runtime<App>| {
            (0..60).for_each(|i| { rt.frame(f64::from(i) / 60.0); });
            rt.find("stream").unwrap()
        };
        let before = middle(&mut rt);
        rt.pointer_move(before.0, before.1);
        assert!(middle(&mut rt).0 < before.0 - 50.0);
        rt.pointer_move(300.0, 400.0);
        assert!((middle(&mut rt).0 - before.0).abs() < 1.0);
    }

    #[test]
    fn a_battery_says_how_long_it_lasts_under_the_pointer() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "devices");
        let mut rt = rune::Runtime::new(s, view, (1180.0, 800.0), rune::Env { system_dark: true, scale: 1.0 });
        let middle = |rt: &mut rune::Runtime<App>| {
            (0..60).for_each(|i| { rt.frame(f64::from(i) / 60.0); });
            rt.find("lasting").unwrap()
        };
        let before = middle(&mut rt);
        rt.pointer_move(before.0, before.1);
        assert!(middle(&mut rt).0 < before.0 - 40.0, "its words slide out to the left");
        rt.pointer_move(300.0, 700.0);
        assert!((middle(&mut rt).0 - before.0).abs() < 1.0);
    }

    /// Windows rounds them by itself, so there is no switch there.
    #[cfg(target_os = "linux")]
    #[test]
    fn corners_are_round_until_turned_off() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"dark","compact":true}"#).unwrap();
        assert!(prefs.round_corners, "also with settings saved before there was a choice");
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "settings");
        let mut rt = rune::Runtime::new(s, view, (1180.0, 1000.0), rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        rt.click("corners/switch");
        assert!(!rt.state.prefs.round_corners);
    }

    #[test]
    fn an_auto_switch_moves_as_soon_as_it_is_pressed() {
        let mut s = App::new(None, (true, false));
        sample::scene(&mut s, "devices");
        s.status.as_mut().unwrap().relays[0].devices.retain(|d| d.info.busid.starts_with("bt-"));
        let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        let on = sample::status().relays[0].devices.iter().find(|d| d.info.busid.starts_with("bt-")).unwrap().auto;
        rt.click("auto-cell/auto");
        rt.frame(0.1);
        assert_eq!(rt.state.turned(sample::PAD_ROW, "auto", on), !on);
        assert!(rt.state.doing(sample::PAD_ROW).is_none(), "saving it is not shown as work");
    }
}
