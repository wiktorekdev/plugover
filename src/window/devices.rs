//! The devices of every relay: what they are, where they are, and the switch that connects them.

use super::{
    App, Sheet, icons,
    look::{self, Look, Tone, button, choice, fact, ghost, switch, when},
    network,
};
use crate::{
    api::{DeviceNaming, DeviceState, DeviceStatus, Missing, RelayStatus, Status, Trouble, Wake},
    catalog::{Kind, Risk},
    hostd::Request,
    pictures,
    proto::DeviceInfo,
    state::Mode,
};
use clap::ValueEnum;
use rune::{Color, Cursor, El, LoopSpec, Shape, TextEdit, Tx, col, el, icon, row, text};
use std::{collections::{HashMap, HashSet}, rc::Rc, time::Duration};

/// Same as LOW_BATTERY in src/cli.rs.
const LOW_BATTERY: u8 = 15;

#[derive(Default)]
pub struct State {
    /// Rows showing their details.
    open: HashSet<String>,
    /// The row whose battery says how long it lasts.
    lasting: Option<String>,
    /// The row asking whether to take its device from another host.
    taking: Option<String>,
    /// The row asking whether one device's timing goes to all of its model.
    widening: Option<String>,
    /// Names being edited, by row.
    names: HashMap<String, Naming>,
    /// What waits for an answer in [`Sheet::Careful`].
    careful: Option<Careful>,
    /// Switches pressed in a row that is still being saved: which one, and where it was put.
    pub turned: HashMap<String, (&'static str, bool)>,
}

struct Careful {
    title: String,
    why: &'static str,
    yes: &'static str,
    go: Rc<dyn Fn(&mut App)>,
}

/// What a row does when it only saves a choice. That is quick, so nothing is said about it.
const SAVING: &str = "Saving…";

/// A name field. It saves by itself a moment after the last key.
#[derive(Clone)]
struct Naming {
    /// The name is for every device of the model.
    model: bool,
    edit: TextEdit,
    /// What the daemon has, or is being told.
    saved: String,
    /// Counts edits, so only the last one is saved.
    edits: u64,
    saving: bool,
    failed: Option<String>,
}

/// How long after the last key a name is saved.
const SETTLE: Duration = Duration::from_millis(500);

impl Naming {
    fn new(model: bool, n: &DeviceNaming) -> Self {
        let saved = if model { &n.model_name } else { &n.instance_name }.clone().unwrap_or_default();
        Self { model, edit: TextEdit::new(saved.clone()), saved, edits: 0, saving: false, failed: None }
    }
}

#[cfg(test)]
impl State {
    pub fn typed(&self, row: &str) -> Option<&str> {
        self.names.get(row).map(|n| n.edit.text.as_str())
    }
}

impl App {
    /// Moves a row's switch at once and has the daemon do it. The switch goes back if that failed.
    fn turn(&mut self, key: &str, which: &'static str, on: bool, doing: &'static str, req: Request, done: Option<String>) {
        if !self.busy.contains_key(key) {
            self.devices.turned.insert(key.into(), (which, on));
            self.act(key, doing, req, done);
        }
    }

    /// Where a row's switch is, `saved` being what the daemon has.
    pub fn turned(&self, key: &str, which: &str, saved: bool) -> bool {
        self.devices.turned.get(key).filter(|t| t.0 == which).map_or(saved, |t| t.1)
    }

    /// What a row is taking its time to do.
    pub fn doing(&self, key: &str) -> Option<&'static str> {
        self.busy.get(key).copied().filter(|what| *what != SAVING)
    }

    /// Does `go`, after asking when there is a reason to.
    pub fn careful(&mut self, why: Option<&'static str>, title: String, yes: &'static str, go: impl Fn(&mut App) + 'static) {
        match why {
            None => go(self),
            Some(why) => {
                self.devices.careful = Some(Careful { title, why, yes, go: Rc::new(go) });
                self.open(Sheet::Careful);
            }
        }
    }

    fn name_changed(&mut self, key: &str, device: &DeviceStatus, relay: &str) {
        let Some(n) = self.devices.names.get_mut(key) else { return };
        n.edits += 1;
        n.failed = None;
        let (edits, key, device, relay) = (n.edits, key.to_string(), device.clone(), relay.to_string());
        self.later(SETTLE, move |s, _| {
            if s.devices.names.get(&key).is_some_and(|n| n.edits == edits) {
                s.save_name(&key, &device, &relay);
            }
        });
    }

    fn save_name(&mut self, key: &str, d: &DeviceStatus, relay: &str) {
        let (Some(n), Some(naming)) = (self.devices.names.get_mut(key), &d.naming) else { return };
        let name = n.edit.text.trim().to_string();
        if name == n.saved && n.failed.is_none() {
            return;
        }
        (n.saving, n.failed) = (true, None);
        let before = std::mem::replace(&mut n.saved, name.clone());
        let (device, new) = (d.info.id.clone(), Some(name.clone()).filter(|n| !n.is_empty()));
        let req = if n.model {
            Request::Label { device, name: new, kind: naming.model_kind }
        } else {
            Request::DeviceName { relay: relay.into(), device, busid: d.info.busid.clone(), serial: naming.serial.clone(), name: new }
        };
        let key = key.to_string();
        self.ask::<serde_json::Value>(req, move |s, answer, _| {
            let problem = answer.err();
            match s.devices.names.get_mut(&key) {
                Some(n) => {
                    n.saving = false;
                    if problem.is_some() && n.saved == name {
                        n.saved = before;
                    }
                    n.failed = problem;
                }
                // The details were closed meanwhile.
                None => {
                    if let Some(e) = problem {
                        s.problem("The name was not saved", e);
                    }
                }
            }
            s.refresh(|_| {});
        });
    }

    #[cfg(any(test, debug_assertions))]
    pub fn show_details(&mut self, key: &str) {
        self.devices.open.insert(key.into());
    }
}

pub fn careful(s: &App, l: &Look, layer: &mut Vec<El>) {
    let Some(c) = &s.devices.careful else { return };
    let go = c.go.clone();
    look::ask(l, "careful-dialog", &c.title, c.why, c.yes, Tone::Main, layer, move |s, _| go(s));
}

/// A device's row, across refreshes.
fn key_of(relay: &RelayStatus, d: &DeviceStatus) -> String {
    format!("{}/{}/{}", relay.id, d.info.busid, d.info.id)
}

/// Who made a device, when its name does not say so already.
pub fn unnamed_maker(info: &crate::proto::DeviceInfo) -> Option<&str> {
    let i = &info.identity;
    (!i.maker.is_empty() && !i.title.to_lowercase().contains(&i.maker.to_lowercase())).then_some(&i.maker)
}

pub fn port_label(busid: &str) -> String {
    let Some((bus, ports)) = busid.split_once('-').filter(|(b, p)| b.parse::<u32>().is_ok() && p.split('.').all(|p| p.parse::<u32>().is_ok())) else {
        return if busid.starts_with("bt-") { "Bluetooth".into() } else { format!("Port {busid}") };
    };
    // An Android sender does not know its ports and counts devices of one model instead.
    if bus == "0" {
        return format!("Number {} of this model", ports.rsplit('.').next().unwrap_or(ports));
    }
    let mut ports = ports.split('.');
    let root = ports.next().unwrap_or_default();
    ports.fold(format!("Bus {bus}, port {root}"), |l, p| format!("{l}, hub port {p}"))
}

/// Rules for one of several of the same model need to say which one is meant.
fn has_twin(d: &DeviceStatus, relay: &RelayStatus) -> bool {
    relay.devices.iter().any(|o| o.info.busid != d.info.busid && o.info.id == d.info.id)
        || relay.missing.iter().any(|m| m.id == d.info.id && (m.port.is_some() || m.serial.is_some()))
}

/// What turning auto-connect on or off covers: this one device when there are more like it or the
/// rule already says so, else the model.
fn scope(d: &DeviceStatus, twin: bool, on: bool) -> (Option<String>, Option<String>) {
    if d.auto_port || d.auto_serial || (on && twin) { d.only_this() } else { (None, None) }
}

pub fn page(s: &App, l: &Look, status: &Status, layer: &mut Vec<El>) -> El {
    col().key("relays").w_full().gap(36.0).children(status.relays.iter().map(|r| relay(s, l, status, r, layer)))
}

fn relay(s: &App, l: &Look, status: &Status, r: &RelayStatus, layer: &mut Vec<El>) -> El {
    let id = r.id.clone();
    let mut actions = row().key("actions").gap(4.0).center_y();
    if r.online && status.bluetooth && r.bluetooth && !r.no_manage {
        let id = id.clone();
        actions = actions.child(ghost(l, "bluetooth", "Bluetooth", &icons::BLUETOOTH).on_press(move |s: &mut App| s.open_bluetooth(&id)));
    }
    actions = actions.child(super::relay::menu(s, l, r, layer));
    // What can be pressed has room around it, so its words stand further away than this.
    let mut name = row().key("name").gap(2.0).center_y()
        .child(text(r.name.clone()).key("title").font(look::HEAD).color(l.ink).max_w(460.0).truncate());
    // Why one is offline is said below.
    if r.online {
        name = name.child(match &r.latency {
            Some(latency) => speed(s, l, &network::ms(latency.average)),
            None => row().key("speed").h(26.0).px(8.0).center_y().child(online(l)),
        });
    } else if let Some(at) = r.gone_since.filter(|_| !r.hung_up && !r.pairing_required) {
        name = name.child(text(format!("Offline since {}", super::time::short(at))).key("gone").font(look::BODY).color(l.dim).ml(8.0));
    }
    let head = row().key("head").w_full().h(36.0).pl(PAD).pr(4.0).center_y().justify_between().child(name).child(actions);
    // What opens here slides out from under the name, over nothing below it.
    let mut out = col().key("top").w_full().gap(10.0).clip_y().child(head);
    if s.prefs.graphs && r.online {
        out = out.child(el().key("graphs").w_full().px(PAD).child(network::graphs(s, l, &r.id)));
    }

    if !r.online {
        out = out.child(offline(s, l, r));
    }
    if let Some(v) = r.version.as_ref().filter(|v| r.online && **v != status.version) {
        let which = if crate::setup::newer(v, &status.version) { "this computer" } else { r.name.as_str() };
        out = out.child(message(l, "versions", &format!("{} runs Plugover {v} and this computer {}.", r.name, status.version), &format!("Update {which} so both have the same version."), l.amber.alpha(0.5)));
    }
    if let Some(latency) = r.latency.as_ref().filter(|x| r.online && !x.good()) {
        out = out.child(message(
            l,
            "slow",
            &format!("The network to {} is slow or uneven: {} on average, varying by {}.", r.name, network::ms(latency.average), network::ms(latency.jitter)),
            "Force feedback needs a steady link; connecting both computers by cable usually fixes it.",
            l.amber.alpha(0.5),
        ));
    }

    let mut out = col().key(format!("relay-{id}")).w_full().gap(10.0).child(out);
    let mut devices: Vec<&DeviceStatus> = r.devices.iter().filter(|d| d.available_or_connected()).collect();
    // Game devices first, in a fixed order, so rows do not jump around when turned on or off.
    devices.sort_by(|a, b| (a.info.identity.kind, &a.info.identity.title, &a.info.busid).cmp(&(b.info.identity.kind, &b.info.identity.title, &b.info.busid)));
    if r.online || !r.missing.is_empty() {
        // One list, so a device that is connected or returned moves to its new place.
        let mut list = col().key("list").w_full().gap(2.0);
        if devices.is_empty() && r.missing.is_empty() {
            let what = if r.devices.is_empty() { "Plug in a device to get started." } else { "No devices are available to this computer." };
            list = list.child(el().key("none").px(PAD).py(12.0).child(text(what).key("text").font(look::BODY).color(l.dim)));
        }
        let (here, there): (Vec<&DeviceStatus>, Vec<&DeviceStatus>) = devices.iter().copied().partition(|d| d.state == DeviceState::Here);
        let mut titled = false;
        for (key, title, group) in [("here", "On this PC".to_string(), &here), ("there", format!("On {}", r.name), &there)] {
            let missing_too = key == "there" && !r.missing.is_empty();
            if group.is_empty() && !missing_too {
                continue;
            }
            // It takes its new place without sliding through the row that passes it.
            let at = format!("{key}-{}", if titled { here.len() } else { 0 });
            list = list.child(group_head(l, &at, &title, !std::mem::replace(&mut titled, true)).transition(look::through()));
            for d in group {
                let same_name = devices.iter().any(|o| o.info.busid != d.info.busid && o.info.identity.title == d.info.identity.title);
                list = list.child(device(s, l, status, r, d, same_name, layer));
            }
            if missing_too {
                list = list.children(r.missing.iter().map(|m| missing(s, l, r, m)));
            }
        }
        out = out.child(list);
    }
    out
}

fn online(l: &Look) -> El {
    el().key("dot").size(7.0, 7.0).radius(3.5).fill(l.good).label("Online")
}

/// The round trip next to the relay's name, which shows and hides the network graphs.
fn speed(s: &App, l: &Look, now: &str) -> El {
    let open = s.prefs.graphs;
    row().key("speed").transition(look::through()).role("button").label(format!("Round trip {now}, network graphs")).help(if open { "Hide network graphs" } else { "Show network graphs" }).expanded(open)
        .focusable(true).cursor(Cursor::Pointer).h(26.0).px(8.0).gap(6.0).center().radius(7.0).hover(l.hover).press(l.press)
        .on_press(move |s: &mut App| s.set_prefs(|p| p.graphs = !open))
        .child(online(l))
        .child(text(now).key("text").font(look::BODY).color(l.dim).a11y_hidden())
        .child(look::arrow(l, open, 13.0).key("chevron"))
}

/// Where the devices under it are. The first one also names the switches.
fn group_head(l: &Look, key: &str, title: &str, first: bool) -> El {
    let mut head = row().key(key).w_full().h(30.0).px(PAD).gap(GAP).center_y().child(text(title).key("title").font(look::BODY).color(l.dim).grow(1.0));
    if first {
        head = head
            .child(row().key("auto").w(AUTO).justify_center().child(text("Auto").key("text").font(look::BODY).color(l.dim).help("Connects by itself")))
            .child(el().key("rest").w(ACTION + GAP + MORE));
        return head;
    }
    head.mt(8.0)
}

/// Why a sender's devices are not here and the one thing to do about it, laid out like a device.
/// Its name is right above.
fn offline(s: &App, l: &Look, r: &RelayStatus) -> El {
    let id = r.id.clone();
    let wake = |label: &str| {
        let id = id.clone();
        button(l, "wake", label, None, Tone::Tint).on_press(move |s: &mut App| s.act(format!("wake/{id}"), "Waking…", Request::Wake { relay: Some(id.clone()) }, None))
    };
    let updating = s.updates.get(&Some(r.id.clone())).and_then(|u| u.doing());
    let (title, detail, action) = if let Some(stage) = updating {
        ("Updating…", stage, None)
    } else if r.pairing_required {
        ("No longer knows this computer", "Pair it again with a new code.", Some(button(l, "pair", "Pair again", None, Tone::Tint).on_press(|s: &mut App| s.open(Sheet::Pair))))
    } else if r.hung_up {
        let id = id.clone();
        ("Runs an older Plugover", "Update it to use its devices here. It stays paired.", Some(button(l, "update", "Update", None, Tone::Tint).on_press(move |s: &mut App| s.manage_sender(&id))))
    } else {
        match r.wake {
            Some(Wake::Waking) => ("Waking up…", "This usually takes a few seconds.", None),
            Some(Wake::Failed) => ("Did not wake up", "It may be off, or Wake-on-LAN is off in its BIOS.", Some(wake("Try again"))),
            Some(Wake::Ready) => ("Asleep or turned off", "It can be woken from here.", Some(wake("Wake up"))),
            None => {
                let (title, detail) = r.trouble.map_or(("Does not answer", "Plugover keeps trying."), Trouble::says);
                (title, detail, None)
            }
        }
    };
    let size = if s.prefs.compact { 28.0 } else { PICTURE };
    let lead = if r.wake == Some(Wake::Waking) || updating.is_some() { look::spinner(l) } else { icon(pictures::computer(l.dark), size).key("picture").opacity(0.55).a11y_hidden() };
    row().key("offline").w_full().min_h(if s.prefs.compact { 44.0 } else { 56.0 }).px(PAD).py(6.0).gap(GAP).center_y()
        .child(row().key("lead").w(size).justify_center().child(lead))
        .child(
            col().key("text").grow(1.0).shrink().gap(2.0).live_region(rune::LiveRegion::Polite)
                .child(text(title).key("title").font(look::NAME).color(l.ink).truncate())
                .child(look::words(detail).font(look::SMALL).color(l.dim).wrap()),
        )
        .children(action)
}

fn message(l: &Look, key: &str, title: &str, detail: &str, edge: rune::Color) -> El {
    col()
        .key(key)
        .w_full()
        .padding(18.0)
        .gap(6.0)
        .radius(12.0)
        .fill(l.surface)
        .border(1.0, edge)
        .child(text(title).key("title").font(look::STRONG).color(l.ink).wrap())
        .child(text(detail).key("detail").font(look::BODY).color(l.dim).wrap())
}

pub fn picture(l: &Look, kind: Kind, size: f32) -> El {
    drawn(l, kind, false, size)
}

/// [`picture`] of a device that is there, which also tells a drive.
pub fn picture_of(l: &Look, info: &DeviceInfo, size: f32) -> El {
    drawn(l, info.identity.kind, info.risk == Some(Risk::Storage), size)
}

fn drawn(l: &Look, kind: Kind, drive: bool, size: f32) -> El {
    icon(pictures::device(kind, drive, l.dark), size).key("picture").color(l.dim).a11y_hidden()
}

pub fn battery(l: &Look, percent: u8, charging: bool) -> El {
    let color = if charging { l.violet } else if percent <= LOW_BATTERY { l.danger } else { l.dim };
    let level = el().key("level").h_full().w(18.0 * f32::from(percent.min(100)) / 100.0).radius(1.0).fill(color);
    // A wave that goes through the whole battery, also where it is still empty. Few frames are
    // enough for something this small.
    let wave = charging.then(|| {
        let (clear, light) = (Color::srgb(0xe4daff).alpha(0.0), Color::srgb(0xe4daff).alpha(0.8));
        el().key("wave").size(18.0, 6.0).absolute(0.0, 0.0).linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, clear), (0.7, light), (1.0, clear)])
            .looping(LoopSpec::slide(1.8, [-1.0, 0.0], [1.0, 0.0]).easing(rune::Easing::LINEAR).fps(20.0))
    });
    let inside = row().key("inside").size(18.0, 6.0).clip_rounded(1.0).child(level).children(wave);
    let bolt = charging.then(|| {
        let edge = [[7.5, 0.0], [1.0, 9.0], [5.0, 9.0], [3.5, 16.0], [10.0, 7.0], [6.0, 7.0]];
        let (around, ink) = (edge.into_iter().chain([edge[0], edge[1]]).collect::<Vec<_>>(), if l.dark { Color::WHITE } else { l.ink });
        el().key("bolt").size(11.0, 16.0).absolute(6.5, -2.0).a11y_hidden().shape(Shape::new().stroke(around, 1.8, l.base).fill(edge.to_vec(), ink))
    });
    row()
        .key("battery")
        .label(format!("Battery {percent}%{}", if charging { ", charging" } else { "" }))
        .gap(5.0)
        .center_y()
        .child(row().key("cell").size(24.0, 12.0).radius(3.5).border(1.5, color).padding(3.0).child(inside).children(bolt))
        // As wide for any number, so batteries stand in line.
        .child(text(format!("{percent}%")).key("text").font(look::SMALL).color(if charging { l.dim } else { color }).w(31.0).a11y_hidden())
}

/// A battery that says under the pointer how long it lasts, in words that slide out from behind it.
fn lasting(s: &App, l: &Look, key: &str, battery: El, left: String) -> El {
    let open = s.devices.lasting.as_deref() == Some(key);
    let me = key.to_string();
    let words = row().key("left").clip_x().h_full().center_y().justify_end()
        .child(text(left.clone()).key("text").font(look::SMALL).color(l.dim).mr(9.0).nowrap().opacity(if open { 1.0 } else { 0.0 }).a11y_hidden());
    row().key("lasting").role("status").label(left).h(28.0).center_y()
        .on_hover_change(move |s: &mut App, inside, tx| {
            tx.animated();
            if inside {
                s.devices.lasting = Some(me.clone());
            } else if s.devices.lasting.as_ref() == Some(&me) {
                s.devices.lasting = None;
            }
        })
        .child(if open { words } else { words.w(0.0) })
        .child(battery)
}

pub const PULLED: &str = "Eject it in the system first. Returning a drive that is still in use is like pulling it out, and files can be damaged.";

/// Space around a row, and between its cells.
pub const PAD: f32 = 12.0;
const GAP: f32 = 12.0;
/// Widths of a row's cells.
const PICTURE: f32 = 34.0;
const BATTERY: f32 = 66.0;
const TEST: f32 = 72.0;
const AUTO: f32 = 64.0;
const ACTION: f32 = 96.0;
const MORE: f32 = 30.0;

fn device(s: &App, l: &Look, status: &Status, r: &RelayStatus, d: &DeviceStatus, same_name: bool, layer: &mut Vec<El>) -> El {
    let key = key_of(r, d);
    let info = &d.info;
    let title = &info.identity.title;
    let here = d.state == DeviceState::Here;
    let busy = s.doing(&key);
    let open = s.devices.open.contains(&key);
    let twin = has_twin(d, r);
    let wireless = info.busid.starts_with("bt-");
    let show_port = (twin || same_name || d.auto_port) && !wireless;
    let name = if show_port { format!("{title} at port {}", info.busid) } else { title.clone() };
    let withheld = info.identity.blocked.is_some();
    let model_rule = d.auto && !d.auto_port && !d.auto_serial && twin;

    let owner = match d.state {
        DeviceState::Elsewhere if !info.reserved && !r.free_only => info.lent_to.clone().filter(|o| o != crate::proto::OTHER_CLIENT),
        _ => None,
    };
    // The heading above says whether it is connected; a row only adds what differs from that.
    let state = match d.state {
        DeviceState::Here => None,
        DeviceState::Elsewhere => Some(format!("{} {}", if info.reserved { "Reserved for" } else { "In use by" }, info.lent_to.as_deref().unwrap_or("another receiver"))),
        _ if d.auto && !status.session && !d.always => Some("Waiting for a stream".into()),
        _ if (d.auto || d.returning) && d.error.is_some() => Some("Retrying…".into()),
        _ => None,
    };
    let place = if show_port { Some(port_label(&info.busid)) } else { model_rule.then(|| "All ports".to_string()) };
    let mut names = col().key("names").grow(1.0).shrink().gap(2.0).child(text(title.clone()).key("title").font(look::NAME).color(l.ink).wrap());
    for (key, about) in [("about", state), ("place", place)] {
        names = names.children(about.map(|about| row().key(key).w_full().child(look::words(about).font(look::SMALL).color(l.dim).shrink().truncate().live_region(rune::LiveRegion::Polite))));
    }
    let mut say = |key: &str, what: String, bad: bool| {
        let line = text(what).key(key).font(look::SMALL).color(if bad { l.danger } else { l.dim }).wrap();
        names = std::mem::replace(&mut names, el()).child(line);
    };
    if r.free_only && d.state == DeviceState::Elsewhere && !info.reserved {
        say("free-only", "Available when the other computer returns it".into(), false);
    }
    if d.overlap {
        say("overlap", "Port and serial rules both apply. Auto edits the active rule.".into(), false);
    }
    if let Some(model) = &d.auto_model {
        say("mode-switch", format!("Using the Auto rule for {model}"), false);
    }
    if withheld {
        say("withheld", "This computer cannot reconnect after you return it".into(), false);
    }
    let drive = info.risk == Some(Risk::Storage);
    if drive && here {
        say("eject", "Eject it in the system before you return it".into(), false);
    }
    if let Some(e) = d.error.as_ref().filter(|_| busy.is_none()) {
        say("error", format!("Could not connect: {e}"), true);
    }
    if let Some(screen) = &d.routed {
        say("routed", format!("Keyboard and mouse go into the stream's own screen ({screen})"), false);
    }
    if let Some(e) = &d.route_error {
        say("unrouted", format!("The game's screen does not get its keyboard or mouse: {e}"), true);
    }
    // Only for wheels whose driver is known; plugover doctor also names the others.
    if let Some(ff) = d.no_force_feedback.as_ref().filter(|f| f.driver.is_some()) {
        say("force", format!("No force feedback. {}", ff.advice), true);
    }

    let auto = {
        let (relay, id, key, mode) = (r.id.clone(), d.auto_model.clone().unwrap_or_else(|| info.id.clone()), key.clone(), None);
        let on = !d.auto;
        let (port, serial) = scope(d, twin, on);
        let doing = if on && d.state == DeviceState::Free && (status.session || !status.watching) { "Connecting…" } else { SAVING };
        let why = match info.risk.filter(|_| on) {
            Some(Risk::Storage) => Some("It goes back to the sender when the stream ends, which is like pulling the drive out. Files still being written then can be damaged."),
            Some(Risk::Network) => Some("The sender loses this adapter's connection while this computer uses it."),
            None => None,
        };
        let ask = format!("Connect {title} by itself?");
        switch(l, "auto", &format!("Connect {} by itself", if model_rule { format!("every {title}") } else { name.clone() }), s.turned(&key, "auto", d.auto), !withheld, move |s, _| {
            let (relay, id, key, port, serial) = (relay.clone(), id.clone(), key.clone(), port.clone(), serial.clone());
            s.careful(why, ask.clone(), "Turn on", move |s| {
                s.turn(&key, "auto", on, doing, Request::Auto { relay: Some(relay.clone()), device: id.clone(), on, port: port.clone(), serial: serial.clone(), mode }, None);
            });
        })
    };

    // Every cell keeps its width in every row, so the columns line up whatever a row holds.
    let mut test = row().key("test-cell").w(TEST);
    let mut auto = auto_cell(auto);
    let mut actions = row().key("actions").w(ACTION);
    if here && status.tests && matches!(info.identity.kind, Kind::Wheel | Kind::Pedals | Kind::Shifter | Kind::Joystick | Kind::Gamepad | Kind::Other) {
        let (relay, busid) = (r.id.clone(), info.busid.clone());
        test = test.child(ghost(l, "test", "Test", &icons::ACTIVITY).label(format!("Test the controls of {name}")).on_press(move |s: &mut App| s.test_controls(&relay, &busid)));
    }
    if d.state != DeviceState::Elsewhere {
        let (relay, busid, key, said) = (r.id.clone(), info.busid.clone(), key.clone(), name.clone());
        let what = busy.unwrap_or(if here { "Return" } else { "Connect" });
        let b = button(l, "connect", what, None, if here { Tone::Plain } else { Tone::Main }).w(ACTION).px(0.0).label(format!("{what} {name}"));
        actions = actions.child(when(busy.is_none(), b, move |s, _| {
            let (relay, busid) = (Some(relay.clone()), busid.clone());
            if here {
                let key = key.clone();
                s.careful(drive.then_some(PULLED), format!("Return {said}?"), "Return", move |s| {
                    s.act(key.clone(), "Returning…", Request::Detach { relay: relay.clone(), busid: busid.clone() }, None);
                });
            } else {
                s.act(key.clone(), "Connecting…", Request::Attach { relay, busid, take: false, expected_owner: None }, None);
            }
        }));
    }
    if let Some(owner) = owner {
        let sure = s.devices.taking.as_ref() == Some(&key);
        let (relay, busid, key, said) = (r.id.clone(), info.busid.clone(), key.clone(), name.clone());
        if sure {
            auto = row().key("keep-cell").w(AUTO).child(button(l, "keep", "Cancel", None, Tone::Plain).w(AUTO).px(0.0).on_press(|s: &mut App| s.devices.taking = None));
        }
        actions = actions.child(when(busy.is_none(), button(l, "take", busy.unwrap_or(if sure { "Confirm" } else { "Take over" }), None, if sure { Tone::Main } else { Tone::Plain }).w(ACTION).px(0.0), move |s, _| {
            if s.devices.taking.as_ref() != Some(&key) {
                s.devices.taking = Some(key.clone());
                return;
            }
            s.devices.taking = None;
            let (relay, busid, key, owner) = (relay.clone(), busid.clone(), key.clone(), owner.clone());
            s.careful(drive.then_some("The other computer loses it at once, which is like pulling the drive out. Files it is still writing can be damaged."), format!("Take over {said}?"), "Take over", move |s| {
                s.act(key.clone(), "Taking over…", Request::Attach { relay: Some(relay.clone()), busid: busid.clone(), take: true, expected_owner: Some(owner.clone()) }, None);
            });
        }));
    }

    let (toggle, closing, on_relay) = (key.clone(), d.clone(), r.id.clone());
    let turn = move |s: &mut App| {
        s.devices.widening = None;
        if !s.devices.open.remove(&toggle) {
            s.devices.open.insert(toggle.clone());
        }
        // What was typed last is kept.
        s.save_name(&toggle, &closing, &on_relay);
        s.devices.names.remove(&toggle);
    };
    // The chevron turns with the row, which opens anywhere it holds nothing else to press.
    let more = look::unfold(l, &format!("Details of {name}"), open).on_press(turn.clone());
    let mut level = row().key("battery-cell").min_w(BATTERY).justify_end();
    if let Some(b) = info.battery {
        let shown = battery(l, b.percent, b.charging);
        level = level.child(match super::battery::left(&s.battery, &r.id, d) {
            Some(left) => lasting(s, l, &key, shown, left),
            None => shown,
        });
    }

    let compact = s.prefs.compact;
    // A row that moves to the other list passes others, so its words show again once it is there.
    let moves = |what: El, name: &str| what.key(format!("{name}-{}", if here { "here" } else { "there" })).transition(look::through());
    let main = row()
        .key("main")
        .w_full()
        .min_h(if compact { 44.0 } else { 56.0 })
        .px(PAD)
        .py(if compact { 5.0 } else { 9.0 })
        .center_y()
        .gap(GAP)
        .radius(10.0)
        .hover(l.hover)
        .cursor(Cursor::Pointer)
        .focusable(false)
        .on_press(turn)
        .child(moves(picture_of(l, info, if compact { 28.0 } else { PICTURE }), "picture"))
        .child(moves(names, "names"))
        .child(moves(level, "battery-cell"))
        .child(test)
        .child(auto)
        .child(actions)
        .child(more);
    // The details show as the row grows over them, and a row that goes takes its room with it.
    let mut out = col().key(key.clone()).w_full().radius(10.0).clip_y().transition(look::leaving()).child(main);
    if open {
        out = out.fill(l.surface);
        out = out.child(details(s, l, status, r, d, &key, twin, layer));
    }
    out
}

fn details(s: &App, l: &Look, status: &Status, r: &RelayStatus, d: &DeviceStatus, key: &str, twin: bool, layer: &mut Vec<El>) -> El {
    let info = &d.info;
    let title = info.identity.title.clone();
    let wireless = info.busid.starts_with("bt-");
    let narrowed = d.auto_port || d.auto_serial;

    let narrow = l.width < 1000.0;
    let mut facts = if narrow { col().w_full() } else { col().grow(1.0).shrink() }.key("facts").gap(9.0);
    if let Some(maker) = unnamed_maker(info) {
        facts = facts.child(fact(l, "Maker", maker));
    }
    facts = facts.child(fact(l, if wireless { "Device ID" } else { "USB ID" }, info.id.clone()));
    facts = facts.child(if wireless {
        let hex = info.busid.trim_start_matches("bt-").to_uppercase();
        fact(l, "Address", hex.as_bytes().chunks(2).map(String::from_utf8_lossy).collect::<Vec<_>>().join(":"))
    } else {
        fact(l, "Location", port_label(&info.busid))
    });
    if let Some(serial) = info.serial.as_ref().filter(|_| !wireless) {
        facts = facts.child(fact(l, "Serial number", serial.clone()));
    }
    let h = &d.history;
    if h.drops > 0 {
        let times = if h.drops == 1 { "Once".into() } else { format!("{} times", h.drops) };
        facts = facts.child(fact(l, "Dropped out", format!("{times}{}", h.last_drop.map(|t| format!(", last at {}", super::time::clock(t))).unwrap_or_default())));
    }
    if let Some(e) = &h.last_error {
        facts = facts.child(fact(l, "Last error", format!("{}{e}", h.last_error_at.map(|t| format!("{}: ", super::time::clock(t))).unwrap_or_default())));
    }
    let mut fields = col().key("fields").w(376.0).gap(14.0);
    let k = info.identity.kind;
    if status.screens && (k == Kind::Keyboard || k == Kind::Mouse || d.desktop || d.routed.is_some() || d.route_error.is_some()) {
        let (id, on) = (info.id.clone(), key.to_string());
        fields = fields.child(field(l, "During streams", choice(s, l, &format!("desktop-{key}"), "Where it types and points during streams", &[("game", "Goes into the game"), ("desktop", "Stays with this computer")], if d.desktop { "desktop" } else { "game" }, 240.0, layer, move |s, v, _| {
            s.act(on.clone(), SAVING, Request::Desktop { device: id.clone(), on: v == "desktop" }, None);
        })));
    }
    if d.auto && info.identity.blocked.is_none() {
        let modes = [("always", "Always"), ("session", "During streams")];
        // A rule nobody chose a time for follows streams once something here reports them.
        let now = match d.mode {
            Mode::Auto if status.watching => "session",
            Mode::Session => "session",
            Mode::Auto | Mode::Always => "always",
        };
        let (relay, id, on) = (r.id.clone(), d.auto_model.clone().unwrap_or_else(|| info.id.clone()), key.to_string());
        let (port, serial) = if narrowed { d.only_this() } else { (None, None) };
        fields = fields.child(field(l, "Connects", choice(s, l, &format!("mode-{key}"), "When it connects", &modes, now, 240.0, layer, move |s, v, _| {
            let mode = Mode::from_str(v, true).ok();
            s.act(on.clone(), SAVING, Request::Auto { relay: Some(relay.clone()), device: id.clone(), on: true, port: port.clone(), serial: serial.clone(), mode }, None);
        })));
        // With one of its kind there is nothing to tell apart.
        if d.auto_model.is_none() && (twin || narrowed) {
            let by_port = d.only_this().0.is_some() && !wireless;
            let change = {
                let (relay, id, on, mode) = (r.id.clone(), d.auto_model.clone().unwrap_or_else(|| info.id.clone()), key.to_string(), d.mode);
                let this = d.only_this();
                move |s: &mut App, only: bool| {
                    s.devices.widening = None;
                    let (port, serial) = if only { this.clone() } else { (None, None) };
                    s.turn(&on, "only", only, SAVING, Request::Auto { relay: Some(relay.clone()), device: id.clone(), on: true, port, serial, mode: Some(mode) }, None);
                }
            };
            let (press, me) = (change.clone(), key.to_string());
            let this = if wireless { "Only this device" } else if by_port { "Only this port" } else { "Only this one" };
            let shown = if s.turned(key, "only", narrowed) { "one" } else { "model" };
            let which = choice(s, l, &format!("only-{key}"), "What Auto covers", &[("model", "Every one of this model"), ("one", this)], shown, 240.0, layer, move |s, v, _| match v == "one" {
                only if only == narrowed => {}
                false if twin => s.devices.widening = Some(me.clone()),
                only => press(s, only),
            });
            let mut only = col().key("only").gap(10.0).items_start().child(which);
            if s.devices.widening.as_deref() == Some(key) {
                only = only
                    .child(text(format!("Use this timing for every {title} on this sender? It replaces the rules for each of them.")).key("sure").font(look::SMALL).color(l.ink).wrap().w(240.0))
                    .child(
                        row().key("answer").gap(8.0)
                            .child(button(l, "all", "Apply to all", None, Tone::Main).on_press(move |s: &mut App| change(s, false)))
                            .child(button(l, "cancel", "Cancel", None, Tone::Plain).on_press(|s: &mut App| s.devices.widening = None)),
                    );
            }
            fields = fields.child(field(l, "Auto covers", only));
        }
    }
    fields = naming(s, l, r, d, key, layer).into_iter().fold(fields, |fields, (name, control)| fields.child(field(l, name, control)));

    if narrow { col().key("details").gap(18.0) } else { row().key("details").gap(44.0) }.w_full().items_start().pl(PAD + PICTURE + GAP).pr(20.0).pt(8.0).pb(22.0).child(fields).child(facts)
}

/// The column of the rows' switches.
fn auto_cell(auto: El) -> El {
    row().key("auto-cell").w(AUTO).justify_center().child(auto)
}

fn field(l: &Look, name: &str, control: El) -> El {
    row().key(format!("field-{name}")).w_full().gap(16.0).items_start()
        .child(text(name).key("name").font(look::SMALL).color(l.dim).w(120.0).pt(8.0))
        .child(col().key("control").grow(1.0).items_start().child(control))
}

/// What this device, or every one of its model, is called and shown as: fields and their names.
fn naming(s: &App, l: &Look, r: &RelayStatus, d: &DeviceStatus, key: &str, layer: &mut Vec<El>) -> Vec<(&'static str, El)> {
    let Some(n) = &d.naming else { return Vec::new() };
    let busy = s.doing(key).is_some();
    let at = s.devices.names.get(key).cloned().unwrap_or_else(|| Naming::new(false, n));
    let model = at.model;
    let (me, dev, relay) = (key.to_string(), d.clone(), r.id.clone());
    let scope = choice(s, l, &format!("scope-{key}"), "What the name is for", &[("device", "This device"), ("model", "All of this model")], if model { "model" } else { "device" }, 240.0, layer, move |s, v, _| {
        s.save_name(&me, &dev, &relay);
        if let Some(n) = &dev.naming {
            s.devices.names.insert(me.clone(), Naming::new(v == "model", n));
        }
    });
    let (me, dev, relay, naming) = (key.to_string(), d.clone(), r.id.clone(), n.clone());
    let (edited, submit) = ((me.clone(), dev.clone(), relay.clone()), (me.clone(), dev, relay));
    let field = rune_kit::TextInput::new(&at.edit)
        .label("Display name")
        .placeholder(n.model_title.clone())
        .large()
        .width(Some(240.0))
        .invalid(at.failed.is_some())
        .on_edit(rune::edit_access(move |s: &mut App| &mut s.devices.names.entry(me.clone()).or_insert_with(|| Naming::new(model, &naming)).edit))
        .on_change(move |s: &mut App, _: &mut Tx| s.name_changed(&edited.0, &edited.1, &edited.2))
        .on_submit(move |s: &mut App, _: &mut Tx| s.save_name(&submit.0, &submit.1, &submit.2))
        .build(&l.k)
        .key(format!("name-{key}"));
    let mut out = vec![("Name", field), ("Applies to", scope)];
    if model {
        let mut kinds = vec![("detected", "Detected kind")];
        let values: Vec<_> = Kind::value_variants().iter().map(|k| (format!("{k:?}").to_lowercase(), k.label())).collect();
        kinds.extend(values.iter().map(|(v, name)| (v.as_str(), *name)));
        let now = n.model_kind.map_or("detected".into(), |k| format!("{k:?}").to_lowercase());
        let (device, name, on) = (d.info.id.clone(), n.model_name.clone(), key.to_string());
        out.push(("Kind", choice(s, l, &format!("kind-{key}"), "What kind of device it is", &kinds, &now, 240.0, layer, move |s, v, _| {
            s.act(on.clone(), SAVING, Request::Label { device: device.clone(), name: name.clone(), kind: Kind::from_str(v, true).ok() }, None);
        })));
    }
    let typed = at.edit.text.trim();
    if typed.is_empty() && at.failed.is_none() && !at.saving && typed == at.saved && at.edits == 0 {
        return out;
    }
    let mut state = row().key("state").gap(10.0).center_y().min_h(34.0);
    if let Some(e) = &at.failed {
        state = state.child(text(e.clone()).key("failed").font(look::SMALL).color(l.danger).wrap().max_w(240.0));
    } else if at.saving || typed != at.saved {
        state = state.child(text("Saving…").key("saving").font(look::SMALL).color(l.dim));
    } else if at.edits > 0 {
        state = state.child(look::done(l, "saved", "Saved", look::SMALL));
    }
    if !typed.is_empty() {
        let (me, dev, relay, naming) = (key.to_string(), d.clone(), r.id.clone(), n.clone());
        state = state.child(when(!busy, button(l, "reset", "Reset", Some(&icons::ROTATE_CCW), Tone::Plain), move |s, _| {
            let at = s.devices.names.entry(me.clone()).or_insert_with(|| Naming::new(model, &naming));
            at.edit = TextEdit::new("");
            at.edits += 1;
            s.save_name(&me, &dev, &relay);
        }));
    }
    let (name, field) = out.remove(0);
    out.insert(0, (name, col().key("named").gap(8.0).items_start().child(field).child(state)));
    out
}

/// A device with a rule that is not plugged into the relay now.
fn missing(s: &App, l: &Look, r: &RelayStatus, m: &Missing) -> El {
    let key = format!("{}/missing/{}/{}/{}", r.id, m.id, m.port.as_deref().unwrap_or_default(), m.serial.as_deref().unwrap_or_default());
    let mut where_ = if m.ambiguous { "Shared serial number. Choose a port for Auto".into() } else if r.online { format!("Not plugged into {}", r.name) } else { String::new() };
    if let Some(p) = m.port.as_ref().filter(|_| r.online) {
        where_ += &format!(" at port {p}");
    }
    if let Some(sn) = &m.serial {
        where_ += &format!("{}serial {sn}", if where_.is_empty() { "" } else { ", " });
    }
    let mut out = row().key(key.clone()).w_full().transition(look::leaving()).min_h(if s.prefs.compact { 44.0 } else { 56.0 }).px(PAD).py(6.0).gap(GAP).center_y().child(picture(l, m.kind.unwrap_or(Kind::Other), if s.prefs.compact { 28.0 } else { PICTURE }).opacity(0.55)).child(
        col().key("text").grow(1.0).shrink().gap(2.0)
            .child(text(m.title.clone()).key("title").font(look::NAME).color(l.dim).truncate())
            .children((!where_.is_empty()).then(|| look::words(where_).font(look::SMALL).color(l.dim))),
    );
    if let Some(named) = &m.named {
        let req = (r.id.clone(), m.id.clone(), named.port.clone(), named.serial.clone());
        let on = key.clone();
        out = out.child(button(l, "reset", "Reset name", None, Tone::Plain).on_press(move |s: &mut App| {
            let (relay, device, busid, serial) = req.clone();
            s.act(on.clone(), SAVING, Request::DeviceName { relay, device, busid, serial, name: None }, None);
        }));
    }
    let (relay, device, port, serial, title) = (r.id.clone(), m.id.clone(), m.port.clone(), m.serial.clone(), m.title.clone());
    let auto = switch(l, "auto", &format!("Connect {} by itself", m.title), s.turned(&key, "auto", true), true, move |s, _| {
        s.turn(&key.clone(), "auto", false, SAVING, Request::Auto { relay: Some(relay.clone()), device: device.clone(), on: false, port: port.clone(), serial: serial.clone(), mode: None }, Some(format!("{title} removed")));
    });
    // In the same column as the other rows' switches.
    out.child(auto_cell(auto)).child(el().key("rest").w(ACTION + GAP + MORE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_read_as_places() {
        assert_eq!(port_label("1-2"), "Bus 1, port 2");
        assert_eq!(port_label("3-1.4"), "Bus 3, port 1, hub port 4");
        assert_eq!(port_label("bt-021020304050"), "Bluetooth");
        assert_eq!(port_label("0-4.94.201.79.2"), "Number 2 of this model");
        assert_eq!(port_label("odd"), "Port odd");
    }

    #[test]
    fn one_of_several_is_named_by_its_serial_or_its_port() {
        let status = super::super::sample::status();
        let mut d = status.relays[0].devices[0].clone();
        assert_eq!(scope(&d, false, true), (None, None), "the only one of its model");
        assert_eq!(scope(&d, true, true), (Some(d.info.busid.clone()), None), "no serial number of its own");
        d.naming.as_mut().unwrap().serial = Some("A1".into());
        assert_eq!(scope(&d, true, true), (None, Some("A1".into())));
        d.auto_port = true;
        assert_eq!(scope(&d, false, false), (Some(d.info.busid.clone()), None), "turning off a port's rule names the port");
        (d.auto_port, d.auto_serial, d.info.serial) = (false, true, Some("B2".into()));
        assert_eq!(scope(&d, false, false), (None, Some("B2".into())), "a serial rule stays addressable");
    }
}
