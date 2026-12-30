//! Bluetooth devices around a relay: finding, pairing, reconnecting and forgetting them.

use super::{App, Sheet, devices::picture, icons, look::{self, Look, Tone, button, dialog, notice, quiet, when}};
use crate::{api::{DeviceState, DeviceStatus, RelayStatus}, bluetooth::{NO_ADAPTER, NO_SERVICE, Nearby, WINDOWS_NO_SERVICE}, catalog::Kind, hostd::Request};
use rune::{El, col, el, icon, row, text};
use rune_kit::{Menu, MenuItem};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// One look around, and how long to keep looking.
const ROUND: u64 = 2;
const SEARCH: Duration = Duration::from_secs(18);

#[derive(Default)]
pub struct State {
    relay: String,
    known: Option<Vec<Nearby>>,
    found: Vec<Nearby>,
    /// When the running search began.
    scanning: Option<Instant>,
    scanned: bool,
    /// The address being worked on, or "list".
    busy: Option<String>,
    problem: Option<String>,
    /// Answers to anything older are dropped.
    epoch: u64,
    /// The wireless devices the relay had when the list was read.
    listed: Vec<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    nearby: Option<Vec<Nearby>>,
}

impl State {
    /// Whether something can be done now. Looking at the list again is no reason to wait.
    fn free(&self) -> bool {
        self.busy.is_none() || (self.busy.as_deref() == Some("list") && self.known.is_some())
    }

    /// Ends a search; what it still hears is ignored.
    pub fn stop(&mut self) {
        self.epoch += 1;
        self.scanning = None;
    }

    fn take(&mut self, nearby: Vec<Nearby>) {
        let (saved, mut found): (Vec<_>, Vec<_>) = nearby.into_iter().partition(|d| d.paired || d.connected);
        // The strongest first, but what is already listed keeps its place under the pointer.
        let place = |d: &Nearby| self.found.iter().position(|f| f.address == d.address).unwrap_or(usize::MAX);
        found.sort_by_key(|d| (place(d), std::cmp::Reverse(d.rssi.unwrap_or(-128))));
        self.known = Some(saved);
        self.found = found;
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample_without(&mut self, relay: &str, problem: &str) {
        (self.relay, self.problem) = (relay.into(), Some(problem.into()));
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample(&mut self, relay: &str, nearby: Vec<Nearby>) {
        self.relay = relay.into();
        self.scanned = true;
        self.take(nearby);
    }
}

fn wireless(r: &RelayStatus) -> Vec<String> {
    let mut all: Vec<String> = r.devices.iter().map(|d| d.info.busid.clone()).filter(|b| b.starts_with("bt-")).collect();
    all.sort();
    all
}

impl App {
    pub fn open_bluetooth(&mut self, relay: &str) {
        self.bluetooth = State { relay: relay.into(), epoch: self.bluetooth.epoch + 1, ..Default::default() };
        self.open(Sheet::Bluetooth { relay: relay.into() });
        self.list_bluetooth();
    }

    fn list_bluetooth(&mut self) {
        let relay = self.bluetooth.relay.clone();
        self.bluetooth.listed = self.relay(&relay).map(wireless).unwrap_or_default();
        self.bluetooth_do("list", Request::BtScan { relay: Some(relay), seconds: 0 }, None);
    }

    /// A controller that woke up or went to sleep changes what the open list should say.
    pub fn bluetooth_moved(&mut self) {
        let b = &self.bluetooth;
        let open = self.sheets.iter().any(|x| matches!(x, Sheet::Bluetooth { .. }));
        if open && b.scanning.is_none() && b.busy.is_none() && b.known.is_some() && self.relay(&b.relay).is_some_and(|r| wireless(r) != b.listed) {
            self.list_bluetooth();
        }
    }

    fn bluetooth_do(&mut self, on: &str, req: Request, done: Option<String>) {
        self.bluetooth.stop();
        self.bluetooth.busy = Some(on.into());
        // Looking again shows the last answer until there is a new one.
        if on != "list" {
            self.bluetooth.problem = None;
        }
        self.bluetooth.scanned = false;
        self.menu = None;
        let epoch = self.bluetooth.epoch;
        self.ask::<Answer>(req, move |s, answer, _| {
            if s.bluetooth.epoch != epoch {
                return;
            }
            s.bluetooth.busy = None;
            match answer {
                Ok(a) => {
                    s.bluetooth.problem = None;
                    if let Some(mut nearby) = a.nearby {
                        // What the search found and is still new stays on screen.
                        let found = std::mem::take(&mut s.bluetooth.found);
                        nearby.extend(found.into_iter().filter(|f| !nearby.iter().any(|n| n.address == f.address)).collect::<Vec<_>>());
                        s.bluetooth.take(nearby);
                    }
                    if let Some(done) = done {
                        s.note(done, None);
                        s.refresh(|_| {});
                    }
                }
                Err(e) => s.bluetooth.problem = Some(e),
            }
        });
    }

    fn search_bluetooth(&mut self) {
        self.bluetooth.stop();
        let b = &mut self.bluetooth;
        (b.scanning, b.scanned, b.problem) = (Some(Instant::now()), false, None);
        self.look_around();
    }

    fn look_around(&mut self) {
        let epoch = self.bluetooth.epoch;
        self.ask::<Answer>(Request::BtScan { relay: Some(self.bluetooth.relay.clone()), seconds: ROUND }, move |s, answer, _| {
            let b = &mut s.bluetooth;
            let Some(start) = b.scanning.filter(|_| b.epoch == epoch) else { return };
            match answer {
                Ok(a) => {
                    b.take(a.nearby.unwrap_or_default());
                    b.scanned = true;
                    if start.elapsed() < SEARCH {
                        return s.look_around();
                    }
                }
                Err(e) => b.problem = Some(e),
            }
            b.stop();
        });
    }
}

pub fn sheet(s: &App, l: &Look, relay: &str, layer: &mut Vec<El>) {
    let (b, Some(r)) = (&s.bluetooth, s.relay(relay)) else { return };
    let without = b.problem.as_ref().and_then(|p| {
        if p.contains(NO_ADAPTER) {
            Some((format!("{} has no Bluetooth", r.name), "Plug a Bluetooth adapter into it, then check again.", None))
        } else if p.contains(NO_SERVICE) {
            Some((format!("Bluetooth is off on {}", r.name), "Its Bluetooth service, BlueZ, does not run. Install it there, or start it with this command, then check again.", Some("sudo systemctl enable --now bluetooth")))
        } else if p.contains(WINDOWS_NO_SERVICE) {
            Some((format!("Bluetooth is off on {}", r.name), "Turn Bluetooth on in the settings of Windows there, then check again.", None))
        } else {
            None
        }
    });
    if let Some((title, how, command)) = without {
        let mut body = col().key("without").w_full().gap(16.0)
            .child(
                row().key("what").w_full().gap(14.0).items_start()
                    .child(icon(&icons::BLUETOOTH, 24.0).key("icon").color(l.dim).a11y_hidden())
                    .child(col().key("words").grow(1.0).shrink().gap(4.0)
                        .child(text(title).key("title").font(look::HEAD).color(l.ink).wrap())
                        .child(text(how).key("how").font(look::BODY).color(l.dim).wrap())),
            );
        if let Some(command) = command {
            body = body.child(look::copyable(l, "command", command, |s: &mut App| s.note("Command copied", None)));
        }
        let again = when(b.free(), button(l, "again", if b.free() { "Check again" } else { "Checking…" }, Some(&icons::REFRESH_CW), Tone::Plain), |s, _| s.list_bluetooth());
        dialog("bluetooth-dialog", "Bluetooth", &format!("On {}", r.name), 560.0)
            .child(look::inside(body.child(row().key("foot").w_full().justify_end().child(again))))
            .build(&l.k, layer);
        return;
    }
    let mut over = Vec::new();
    let scanning = b.scanning.is_some();
    let nothing = b.scanned && !scanning && b.found.is_empty();
    let how = format!("Put it in pairing mode near {}.", r.name);
    // The search shows in its own card, so starting and stopping it moves nothing else.
    let mut body = col().key("bluetooth-body").w_full().gap(18.0).child(
        l.panel("scan").child(look::line_with(
            l,
            "row",
            if scanning { working(l, 20.0) } else { icon(&icons::BLUETOOTH_SEARCHING, 20.0).key("icon").color(l.dim) },
            if scanning { "Looking for devices…" } else { "Add a device" },
            if nothing { "No new devices found. Check pairing mode and try again." } else { &how },
            when(b.free(), button(l, "find", if scanning { "Stop scan" } else { "Find devices" }, None, if scanning { Tone::Plain } else { Tone::Main }).w(120.0).px(0.0), move |s, _| {
                if scanning {
                    s.bluetooth.stop();
                    s.bluetooth.scanned = false;
                } else {
                    s.search_bluetooth();
                }
            }),
        )),
    );
    if let Some(e) = &b.problem {
        body = body.child(notice(l, "problem", e));
    }
    let quiet_line = |key: &str, what: &str| text(what).key(key).font(look::BODY).color(l.dim).wrap();
    if !b.found.is_empty() {
        body = body.child(
            col().key("nearby").w_full().gap(10.0).clip_y().transition(look::leaving())
                .child(text("Nearby").key("title").font(look::HEAD).color(l.ink))
                .child(look::rows(l, l.panel("found"), b.found.iter().map(|d| device(s, l, r, d, &mut over)))),
        );
    }
    let mut saved = col().key("saved").w_full().gap(10.0).child(
        row().key("head").w_full().center_y().justify_between()
            .child(text("Saved devices").key("title").font(look::HEAD).color(l.ink))
            .child(when(b.free(), quiet(l, "refresh", "Refresh Bluetooth", &icons::REFRESH_CW), |s, _| s.list_bluetooth())),
    );
    saved = match &b.known {
        None if b.problem.is_none() => saved.child(look::spinner(l)),
        Some(known) if !known.is_empty() => saved.child(look::rows(l, l.panel("known"), known.iter().map(|d| device(s, l, r, d, &mut over)))),
        Some(_) => saved.child(quiet_line("none", "Pair your first controller, keyboard or mouse above.")),
        None => saved,
    };
    dialog("bluetooth-dialog", "Bluetooth", &format!("On {}", r.name), 640.0)
        .close_disabled(b.busy.as_deref().is_some_and(|b| b != "list"))
        .child(look::inside(body.child(saved)))
        .build(&l.k, layer);
    layer.extend(over);
}

/// A spinner where an icon of `size` was.
fn working(l: &Look, size: f32) -> El {
    el().key("working").size(size, size).center().transition(look::through()).child(look::spinner(l))
}

fn device(s: &App, l: &Look, r: &RelayStatus, d: &Nearby, over: &mut Vec<El>) -> El {
    let b = &s.bluetooth;
    let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
    let busid = format!("bt-{}", d.address.replace(':', "").to_lowercase());
    let linked: Option<&DeviceStatus> = r.devices.iter().find(|x| x.info.busid == busid);
    let here = linked.is_some_and(|x| x.state == DeviceState::Here);
    let in_use = linked.is_some_and(|x| x.state == DeviceState::Elsewhere);
    let blocked = linked.and_then(|x| x.info.identity.blocked.clone());
    let kind = linked.map_or(
        match d.icon.as_str() {
            "input-gaming" => Kind::Gamepad,
            "input-keyboard" => Kind::Keyboard,
            "input-mouse" => Kind::Mouse,
            _ => Kind::Bluetooth,
        },
        |x| x.info.identity.kind,
    );
    let mut state = if here {
        "On this PC".into()
    } else if in_use {
        format!("In use by {}", linked.and_then(|x| x.info.lent_to.as_deref()).unwrap_or("another receiver"))
    } else if d.connected {
        blocked.clone().unwrap_or_else(|| format!("Connected to {}", r.name))
    } else if d.paired {
        "Disconnected".into()
    } else if b.found.iter().any(|o| o.address != d.address && o.name == d.name) {
        // Two of the same name are told apart by their addresses.
        d.address.clone()
    } else {
        String::new()
    };
    if d.reconnect == Some(true) {
        state += " · Auto-reconnect";
    }
    if let Some(p) = linked.and_then(|x| x.info.battery) {
        state += &format!(" · {}%", p.percent);
    }
    let mut out = row().key(d.address.clone()).w_full().min_h(66.0).px(18.0).py(10.0).gap(16.0).center_y().transition(look::leaving()).child(if b.busy.as_deref() == Some(&d.address) { working(l, 32.0) } else { picture(l, kind, 32.0).transition(look::through()) }).child(
        col().key("text").grow(1.0).shrink().gap(2.0)
            .child(text(name.clone()).key("name").font(look::STRONG).color(l.ink).truncate())
            .children((!state.is_empty()).then(|| text(state).key("state").font(look::SMALL).color(if d.connected { l.good } else { l.dim }).truncate())),
    );
    if let Some(rssi) = d.rssi {
        let bars = [-128, -85, -70, -55].into_iter().enumerate().map(|(i, at)| el().key(format!("bar{i}")).size(3.0, 6.0 + i as f32 * 3.0).radius(1.0).fill(if rssi > at { l.violet } else { l.line }));
        out = out.child(
            row().key("signal").label(format!("Signal {rssi} dBm")).gap(8.0).center_y()
                .child(row().key("bars").gap(2.0).items_end().children(bars)),
        );
    }
    let free = b.free();
    let (relay, address) = (r.id.clone(), d.address.clone());
    if !d.connected {
        let (paired, name) = (d.paired, name.clone());
        let (relay, address) = (relay.clone(), address.clone());
        let b = button(l, "pair", if paired { "Reconnect" } else { "Pair" }, None, if paired { Tone::Plain } else { Tone::Main }).label(format!("{} {name}", if paired { "Reconnect" } else { "Pair" }));
        out = out.child(when(free, b, move |s, _| {
            s.bluetooth_do(&address, Request::BtPair { relay: Some(relay.clone()), address: address.clone() }, Some(format!("{name} {}", if paired { "reconnected" } else { "paired" })));
        }));
    } else if linked.is_some() && (blocked.is_none() || here) && !in_use {
        let (relay, address, name, busid) = (relay.clone(), address.clone(), name.clone(), busid.clone());
        out = out.child(when(free, button(l, "use", if here { "Return" } else { "Use on PC" }, None, if here { Tone::Plain } else { Tone::Main }), move |s, _| {
            let (relay, busid) = (Some(relay.clone()), busid.clone());
            let (req, said) = if here {
                (Request::Detach { relay, busid }, format!("Returned {name}"))
            } else {
                (Request::Attach { relay, busid, take: false, expected_owner: None }, format!("Connected {name}"))
            };
            s.bluetooth_do(&address, req, Some(said));
        }));
    }
    if (d.paired || d.connected) && ((!here && !in_use) || d.reconnect.is_some()) {
        let id = format!("bt-menu-{}", d.address);
        let toggle = id.clone();
        let mut menu = Menu::new(id.clone())
            .label(format!("Manage {name}"))
            .trigger(quiet(l, "manage", &format!("Manage {name}"), &icons::ELLIPSIS))
            .open(free && s.menu.as_ref() == Some(&id))
            .on_toggle(move |s: &mut App| s.menu = if s.menu.as_ref() == Some(&toggle) { None } else { Some(toggle.clone()) })
            .on_close(|s: &mut App| s.menu = None);
        if let Some(on) = d.reconnect.filter(|_| d.paired) {
            let (relay, address) = (relay.clone(), address.clone());
            menu = menu.item(MenuItem::new("Auto-reconnect").checked(on).on_select(move |s: &mut App| {
                s.bluetooth_do(&address, Request::BtReconnect { relay: relay.clone(), address: address.clone(), on: !on }, Some(format!("Auto-reconnect {}", if on { "disabled" } else { "enabled" })));
            }));
        }
        if !here && !in_use {
            if d.connected {
                let (relay, address, name) = (relay.clone(), address.clone(), name.clone());
                menu = menu.item(MenuItem::new("Disconnect").icon(&icons::UNPLUG).on_select(move |s: &mut App| {
                    s.bluetooth_do(&address, Request::BtDisconnect { relay: Some(relay.clone()), address: address.clone() }, Some(format!("{name} disconnected")));
                }));
            }
            let (relay, address, name) = (relay.clone(), address.clone(), name.clone());
            menu = menu.item(MenuItem::new("Forget device").icon(&icons::TRASH_2).danger(true).on_select(move |s: &mut App| {
                s.open(Sheet::ForgetBluetooth { relay: relay.clone(), address: address.clone(), name: name.clone() });
            }));
        }
        out = out.child(menu.build(&l.k, over));
    }
    out
}

pub fn forget(s: &App, l: &Look, relay: &str, address: &str, name: &str, layer: &mut Vec<El>) {
    let on = s.relay(relay).map_or(relay, |r| &r.name);
    let (id, at) = (relay.to_string(), address.to_string());
    look::ask(l, "forget-bt", &format!("Forget {name}?"), &format!("You will need to pair this device with {on} again."), "Forget device", Tone::Danger, layer, move |s, _| {
        s.bluetooth_do(&at, Request::BtForget { relay: Some(id.clone()), address: at.clone() }, Some("Device forgotten".into()));
    });
}
