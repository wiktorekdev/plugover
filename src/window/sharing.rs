//! The relay on this computer: what it shares, with whom, and pairing.

use super::{
    App, Sheet,
    devices::{PAD, battery, picture_of, port_label, unnamed_maker},
    icons,
    look::{self, Look, Tone, button, dialog, ghost, notice, quiet, switch, when},
};
use crate::{
    catalog::Risk,
    pictures,
    relay::{self, local::{Ask, Computer, Here, LOCKED, Link, Shared}},
};
use rune::{Cursor, El, Tx, col, el, icon, row, text};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, time::Duration};

const POLL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct State {
    pub here: Option<Here>,
    link: Arc<Mutex<Option<Link>>>,
    /// The first look is on its way, which may wait for a password.
    opening: bool,
    error: Option<String>,
    /// Nobody answers, so there is nothing to unlock.
    stopped: bool,
    /// The firewall is being opened for Tailscale.
    letting: bool,
    /// Switches pressed and not answered yet, and where they were put.
    turned: HashMap<String, bool>,
    /// Devices showing their details.
    pub open: HashSet<String>,
}

impl App {
    /// Asks the relay here, off the window's thread.
    pub fn ask_relay<T: DeserializeOwned + Send + 'static>(&self, ask: Ask, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        self.reach_relay(ask, false, then);
    }

    /// `unlock`: the desktop may ask for a password.
    fn reach_relay<T: DeserializeOwned + Send + 'static>(&self, ask: Ask, unlock: bool, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        let link = self.sharing.link.clone();
        let work = move || {
            let mut at = link.lock().unwrap();
            let mut open = match at.take() {
                Some(open) => open,
                None => {
                    let bridge = unlock.then(relay_program);
                    Link::open(&crate::relay_state(), bridge.as_deref())?
                }
            };
            // One that failed is not kept.
            let answer = open.ask::<T>(&ask)?;
            *at = Some(open);
            answer.map_err(anyhow::Error::msg)
        };
        self.aside(work, then);
    }

    /// Starts the relay's service, for which the desktop asks for a password.
    fn start_relay(&mut self) {
        if std::mem::replace(&mut self.sharing.opening, true) {
            return;
        }
        self.aside(|| crate::setup::run_fix("relay"), |s, answer, _| {
            s.sharing.opening = false;
            match answer {
                Ok(_) => s.open_relay(true),
                Err(e) => s.sharing.error = Some(e),
            }
        });
    }

    /// Makes this computer a sender too, and shows the code that pairs the first receiver.
    pub fn add_relay(&mut self, over: impl FnOnce(&mut App, bool) + Send + 'static) {
        let link = self.sharing.link.clone();
        let work = move || {
            #[cfg(windows)]
            let (then, mut open) = {
                let then = crate::setup::add_relay()?;
                let mut open = None;
                crate::setup::wait_for("the sender", || {
                    open = Link::open(&crate::relay_state(), None).ok();
                    open.is_some()
                })?;
                (then, open.expect("it was just opened"))
            };
            #[cfg(unix)]
            let (then, mut open) = (String::new(), Link::set_up(&crate::setup::program())?);
            let here = open.ask::<Here>(&Ask::Status)?.map_err(anyhow::Error::msg)?;
            *link.lock().unwrap() = Some(open);
            Ok((here, then))
        };
        self.aside(work, move |s, answer: Result<(Here, String), String>, _| {
            let worked = answer.is_ok();
            match answer {
                Ok((here, then)) => {
                    s.roles.1 = true;
                    s.take_here(here);
                    s.watch_relay();
                    s.go(super::Page::Sharing);
                    s.invite();
                    if !then.is_empty() {
                        s.note("The sender is set up", Some(then));
                    }
                }
                Err(e) => s.problem("The sender was not set up", e),
            }
            over(s, worked);
        });
    }

    /// The sender was removed from this computer.
    pub fn forget_relay(&mut self) {
        self.roles.1 = false;
        self.sharing = Default::default();
    }

    /// Starts looking at the relay here. Without `password` it only does if this process may.
    pub fn open_relay(&mut self, password: bool) {
        if std::mem::replace(&mut self.sharing.opening, true) {
            return;
        }
        (self.sharing.error, self.sharing.stopped) = (None, false);
        self.reach_relay::<Here>(Ask::Status, password, move |s, answer, tx| {
            s.sharing.opening = false;
            match answer {
                Ok(here) => {
                    tx.instant();
                    s.take_here(here);
                    s.watch_relay();
                    if !s.roles.0 {
                        s.load_settings();
                    }
                }
                Err(e) if e == LOCKED => {}
                Err(e) => {
                    s.sharing.stopped = !password;
                    s.sharing.error = Some(e);
                }
            }
        });
    }

    fn watch_relay(&self) {
        self.later(POLL, |s, _| {
            if !s.roles.1 {
                return;
            }
            s.ask_relay::<Here>(Ask::Status, |s, answer, _| {
                match answer {
                    Ok(here) => s.take_here(here),
                    // The one with the rights is gone, so the password is needed again.
                    Err(e) if e == LOCKED => {
                        s.sharing.here = None;
                        return;
                    }
                    Err(e) => s.sharing.error = Some(e),
                }
                s.watch_relay();
            });
        });
    }

    fn take_here(&mut self, here: Here) {
        if let Some(before) = &self.sharing.here {
            let new: Vec<String> = here.computers.iter().filter(|c| !before.computers.iter().any(|b| b.id == c.id)).map(|c| c.name.clone()).collect();
            let updated = before.version != here.version && here.version != crate::proto::VERSION;
            for name in new {
                self.sheets.retain(|x| *x != Sheet::Invite);
                self.note(format!("Paired with {name}"), None);
            }
            if updated {
                self.note("Plugover was updated", Some("Open this window again to use the new version.".into()));
            }
        }
        self.sheets.retain(|x| !matches!(x, Sheet::Unpair { id } if !here.computers.iter().any(|c| c.id == *id)));
        self.sharing.error = None;
        self.sharing.here = Some(here);
    }

    /// Has the relay change something. `on` is the switch that moved, and where to.
    fn tell_relay(&mut self, on: Option<(String, bool)>, ask: Ask, done: Option<String>) {
        if let Some((key, to)) = &on {
            self.sharing.turned.insert(key.clone(), *to);
        }
        self.ask_relay::<Value>(ask, move |s, answer, _| {
            match answer {
                Ok(_) => {
                    if let Some(done) = done {
                        s.note(done, None);
                    }
                }
                Err(e) => s.problem("That did not work", e),
            }
            // The switch stays where it was put until the relay says how it is.
            s.ask_relay::<Here>(Ask::Status, move |s, answer, _| {
                if let Ok(here) = answer {
                    s.take_here(here);
                }
                if let Some((key, _)) = on {
                    s.sharing.turned.remove(&key);
                }
            });
        });
    }

    /// Has the firewall let receivers in over Tailscale, for which the desktop may ask for a password.
    fn let_tailscale_in(&mut self) {
        if std::mem::replace(&mut self.sharing.letting, true) {
            return;
        }
        self.aside(|| crate::setup::run_fix("tailscale"), |s, answer, _| {
            s.sharing.letting = false;
            match answer {
                Ok(_) => {
                    if let Some(here) = &mut s.sharing.here {
                        here.tailscale_shut = false;
                    }
                    s.note("Receivers can connect over Tailscale", None);
                }
                Err(e) => s.problem("The firewall was not changed", e),
            }
        });
    }

    fn placed(&self, key: &str, saved: bool) -> bool {
        self.sharing.turned.get(key).copied().unwrap_or(saved)
    }

    fn invite(&mut self) {
        if self.sharing.here.as_ref().is_some_and(|h| h.pairing.is_none()) {
            self.tell_relay(None, Ask::Code { anywhere: false }, None);
        }
        self.open(Sheet::Invite);
    }
}

/// What asks for the password to reach the sender here.
fn relay_program() -> std::path::PathBuf {
    #[cfg(unix)]
    return crate::setup::program();
    #[cfg(windows)]
    "plugover".into()
}

/// Width of the column of switches, and of what is right of it.
const SHARED: f32 = 48.0;
const MORE: f32 = 30.0;

pub fn page(s: &App, l: &Look) -> El {
    let Some(here) = &s.sharing.here else { return locked(s, l) };
    // Side by side where there is room: what is plugged in, and who may have it.
    let narrow = l.width < 960.0;
    let side = |key: &str, share: f32| if narrow { col().w_full() } else { col().grow(share).flex_basis(0.0).shrink().min_w(0.0) }.key(key).gap(6.0);
    let mut out = col().key("sharing").w_full().gap(18.0);
    if let Some(e) = &s.sharing.error {
        out = out.child(notice(l, "error", &format!("The sender does not answer: {e}")));
    }

    let mut devices: Vec<&Shared> = here.devices.iter().filter(|d| d.info.identity.blocked.as_deref() != Some("USB hub")).collect();
    devices.sort_by(|a, b| (a.info.identity.kind, &a.info.identity.title, &a.info.busid).cmp(&(b.info.identity.kind, &b.info.identity.title, &b.info.busid)));
    let head = row().key("head").w_full().h(36.0).px(PAD).gap(PAD).center_y()
        .child(text(here.name.clone()).key("title").font(look::HEAD).color(l.ink).shrink().truncate())
        .child(text(here.addresses.join(", ")).key("at").font(look::BODY).color(l.dim).grow(1.0).shrink().truncate().selectable(true))
        .children((!devices.is_empty()).then(|| row().key("shared").w(SHARED).justify_center().child(text("Shared").key("text").font(look::SMALL).color(l.dim))))
        .child(el().key("rest").w(MORE));
    let list = match devices.is_empty() {
        true => col().key("list").w_full().child(plain(s, "none", icon(pictures::plug(l.dark), 30.0).key("icon").opacity(0.5).a11y_hidden(), l, "Nothing is plugged in", "Devices show up here by themselves")),
        false => col().key("list").w_full().gap(2.0).children(devices.into_iter().map(|d| device(s, l, here, d))),
    };

    // Until a receiver is paired, that is the first thing to do.
    let invite = if here.computers.is_empty() { button(l, "invite", "Add receiver", Some(&icons::PLUS), Tone::Main) } else { ghost(l, "invite", "Add receiver", &icons::PLUS) };
    let people = match here.computers.is_empty() {
        true => col().key("computers").w_full().child(plain(s, "nobody", icon(pictures::computer(l.dark), 30.0).key("icon").opacity(0.5).a11y_hidden(), l, "No receiver yet", "Add the computer to use devices on")),
        false => col().key("computers").w_full().gap(2.0).children(here.computers.iter().map(|c| computer(s, l, here, c))),
    };
    let on = s.placed("new", here.new_devices);
    let new = el().key("rules").w_full().pt(14.0).child(
        plain(s, "new", icon(&icons::USB, 20.0).key("icon").color(l.dim), l, "Share new devices", "Not drives or network adapters").child(switch(l, "switch", "Share new devices", on, true, move |s, _| {
            s.tell_relay(Some(("new".into(), !on)), Ask::NewDevices { shared: !on }, None);
        })),
    );
    let left = side("devices", 1.45).child(head).child(list);
    let right = side("people", 1.0)
        .child(row().key("head").w_full().h(36.0).pl(PAD).center_y().justify_between().child(text("Receivers").key("title").font(look::HEAD).color(l.ink)).child(invite.on_press(|s: &mut App| s.invite())))
        .child(people)
        .child(new);
    out.child(if narrow { col() } else { row() }.key("halves").w_full().gap(24.0).items_start().child(left).child(right))
}

/// A row that is not a device, laid out like one: an icon in the picture's place and the words.
fn plain(s: &App, key: &str, lead: El, l: &Look, title: &str, detail: &str) -> El {
    let compact = s.prefs.compact;
    row().key(key).w_full().min_h(if compact { 44.0 } else { 56.0 }).px(PAD).py(if compact { 5.0 } else { 9.0 }).gap(PAD).center_y().radius(10.0)
        .child(row().key("lead").w(if compact { 28.0 } else { 34.0 }).justify_center().child(lead))
        .child(
            col().key("names").grow(1.0).shrink().gap(2.0)
                .child(text(title).key("title").font(look::NAME).color(l.ink).truncate())
                .children((!detail.is_empty()).then(|| row().key("about").w_full().child(look::words(detail).font(look::SMALL).color(l.dim).shrink().truncate()))),
        )
}

fn locked(s: &App, l: &Look) -> El {
    let at = &s.sharing;
    let mut card = l.panel("card").w(480.0).padding(32.0).gap(10.0)
        .child(row().key("graphic").w_full().pb(8.0).child(icon(&icons::LOCK, 26.0).key("icon").color(l.violet).a11y_hidden()))
        .child(text("This computer is a sender").key("title").font(look::TITLE).color(l.ink))
        .child(text("It shares its devices with paired computers. Unlock it to choose which ones and to pair a computer. Your system asks for an administrator's password.").key("why").font(look::BODY).color(l.dim).wrap());
    if let Some(e) = &at.error {
        card = card.child(notice(l, "error", e));
    }
    card = card.child(row().key("foot").w_full().justify_end().pt(8.0).child(when(!at.opening, button(l, "unlock", if at.opening { "Waiting for the password…" } else if at.stopped { "Start the sender" } else { "Unlock" }, None, Tone::Main), |s, _| if s.sharing.stopped { s.start_relay() } else { s.open_relay(true) })));
    row().key("locked").w_full().justify_center().pt(24.0).child(card)
}

fn device(s: &App, l: &Look, here: &Here, d: &Shared) -> El {
    let info = &d.info;
    let title = info.identity.title.clone();
    let key = format!("{}/{}", info.busid, info.id);
    let open = s.sharing.open.contains(&key);
    let shared = s.placed(&key, d.shared);
    let twin = here.devices.iter().any(|o| o.info.busid != info.busid && (o.info.id == info.id || o.info.identity.title == title));
    let user = info.lent_to.as_ref();

    let mut about: Vec<String> = Vec::new();
    if let Some(u) = user {
        about.push(if shared { format!("In use by {u}") } else { format!("In use by {u} until it is returned") });
    } else if let Some(why) = &info.identity.blocked {
        about.push(format!("Stays here: {why}"));
    } else if let Some(risk) = info.risk {
        let mut kind = risk.label().to_string();
        kind[..1].make_ascii_uppercase();
        about.push(kind);
    }
    if !d.used_here.is_empty() && info.identity.blocked.is_none() {
        about.push(format!("Unmount it here first ({})", d.used_here.join(", ")));
    }
    about.extend(d.kept_from(here).filter(|_| shared));
    if twin && !info.busid.starts_with("bt-") {
        about.push(port_label(&info.busid));
    }
    let mut names = col().key("names").grow(1.0).shrink().gap(2.0).child(text(title.clone()).key("title").font(look::NAME).color(l.ink).wrap());
    if !about.is_empty() {
        names = names.child(row().key("about").w_full().child(look::words(about.join(" · ")).font(look::SMALL).color(if user.is_some() { l.violet } else { l.dim }).shrink().truncate()));
    }

    let mut end = row().key("end").gap(PAD).center_y();
    if let Some(b) = info.battery {
        end = end.child(battery(l, b.percent, b.charging));
    }
    if let Some(user) = user.filter(|_| !shared) {
        let (busid, drive, ask) = (info.busid.clone(), info.risk == Some(Risk::Storage), format!("Take {title} back from {user}?"));
        end = end.child(button(l, "back", "Take back", None, Tone::Plain).on_press(move |s: &mut App| {
            let busid = busid.clone();
            s.careful(drive.then_some("The other computer loses it at once, which is like pulling the drive out. Files it is still writing can be damaged."), ask.clone(), "Take back", move |s| {
                s.tell_relay(None, Ask::TakeBack { busid: busid.clone() }, None);
            });
        }));
    }
    let toggle = {
        let (key, device, risk, ask) = (key.clone(), info.id.clone(), info.risk, format!("Share {title}?"));
        switch(l, "switch", &format!("Share {title}"), shared, info.identity.blocked.is_none(), move |s, _| {
            let (key, device, on) = (key.clone(), device.clone(), !shared);
            s.careful(risk.filter(|_| on).map(relay::warning), ask.clone(), "Share", move |s| {
                s.tell_relay(Some((key.clone(), on)), Ask::Share { device: device.clone(), on, host: None }, None);
            });
        })
    };
    let me = key.clone();
    let turn = move |s: &mut App| {
        if !s.sharing.open.remove(&me) {
            s.sharing.open.insert(me.clone());
        }
    };
    let compact = s.prefs.compact;
    let main = row().key("main").w_full().min_h(if compact { 44.0 } else { 56.0 }).px(PAD).py(if compact { 5.0 } else { 9.0 }).gap(PAD).center_y().radius(10.0)
        .hover(l.hover).cursor(Cursor::Pointer).focusable(false).on_press(turn.clone())
        .child(picture_of(l, info, if compact { 28.0 } else { 34.0 }).opacity(if shared { 1.0 } else { 0.55 }))
        .child(names)
        .child(end)
        .child(row().key("shared").w(SHARED).justify_center().child(toggle))
        .child(quiet(l, "more", &format!("Details of {title}"), &icons::CHEVRON_DOWN).size(MORE, MORE).expanded(open).rotate(if open { std::f32::consts::PI } else { 0.0 }).on_press(turn));
    let mut out = col().key(key).w_full().clip_y().transition(look::leaving()).child(main);
    if open {
        out = out.child(details(s, l, here, d, shared));
    }
    out
}

/// Who may use a device, each pressed on or off, and what else there is to know about it in a line.
fn details(s: &App, l: &Look, here: &Here, d: &Shared, shared: bool) -> El {
    let info = &d.info;
    let who = here.computers.iter().map(|c| {
        let key = format!("{}/{}", info.id, c.id);
        let on = shared && s.placed(&key, !d.not_for.contains(&c.id));
        let (device, host, me) = (info.id.clone(), c.id.clone(), key.clone());
        let chip = button(l, &key, &c.name, Some(if on { &icons::CHECK } else { &icons::PLUS }), if on { Tone::Tint } else { Tone::Plain })
            .role("switch").label(format!("Let {} use {}", c.name, info.identity.title)).checked(on);
        when(shared, chip, move |s, _| {
            s.tell_relay(Some((me.clone(), !on)), Ask::Share { device: device.clone(), on: !on, host: Some(host.clone()) }, None);
        })
    });
    let mut facts = Vec::new();
    facts.extend(unnamed_maker(info).map(str::to_string));
    facts.push(format!("USB ID {}", info.id));
    if !info.busid.starts_with("bt-") {
        facts.push(port_label(&info.busid).replace(" · ", ", "));
    }
    facts.extend(info.serial.as_ref().map(|serial| format!("Serial {serial}")));
    let twins = here.devices.iter().filter(|o| o.info.id == info.id).count();
    if twins > 1 {
        facts.push(format!("The switches cover all {twins} of this model"));
    }
    col().key("details").w_full().gap(12.0).pl(PAD + 34.0 + PAD).pr(PAD).pt(2.0).pb(16.0)
        .children((!here.computers.is_empty()).then(|| row().key("who").w_full().flex_wrap().gap(8.0).children(who)))
        .child(text(facts.join(" · ")).key("facts").font(look::SMALL).color(l.dim).wrap_anywhere().selectable(true))
}

/// A paired computer. What it may do unfolds under it, as the details of a device do.
fn computer(s: &App, l: &Look, here: &Here, c: &Computer) -> El {
    let uses: Vec<&str> = here.devices.iter().filter(|d| d.info.lent_to.as_deref() == Some(&c.name)).map(|d| d.info.identity.title.as_str()).collect();
    let mut about = vec![match (c.online, uses.as_slice()) {
        (false, _) => "Offline".to_string(),
        (true, []) => "Online".into(),
        (true, [one]) => format!("Uses {one}"),
        (true, uses) => format!("Uses {} devices", uses.len()),
    }];
    let (takes, manages) = (format!("takeover/{}", c.id), format!("manage/{}", c.id));
    let (may_take, may_manage) = (s.placed(&takes, !c.free_only), s.placed(&manages, !c.no_manage));
    let key = format!("computer/{}", c.id);
    let (me, open) = (key.clone(), s.sharing.open.contains(&key));
    // Open, its switches say the rest.
    if !may_take && !open {
        about.push("Only takes free devices".into());
    }
    if !may_manage && !open {
        about.push("May not manage this sender".into());
    }
    let turn = move |s: &mut App| {
        if !s.sharing.open.remove(&me) {
            s.sharing.open.insert(me.clone());
        }
    };
    let lead = el().key("lead").size(30.0, 30.0)
        .child(icon(pictures::computer(l.dark), 30.0).key("icon").opacity(if c.online { 1.0 } else { 0.5 }).a11y_hidden())
        .children(c.online.then(|| el().key("dot").size(8.0, 8.0).radius(4.0).fill(l.good).absolute(25.0, -2.0).a11y_hidden()));
    let more = quiet(l, "more", &format!("What {} may do", c.name), &icons::CHEVRON_DOWN).size(MORE, MORE).expanded(open).rotate(if open { std::f32::consts::PI } else { 0.0 }).on_press(turn.clone());
    let main = plain(s, "main", lead, l, &c.name, &about.join(" · ")).child(more).hover(l.hover).cursor(Cursor::Pointer).focusable(false).on_press(turn);
    let mut out = col().key(key).w_full().clip_y().transition(look::leaving()).child(main);
    if open {
        let right = |key: &str, name: &str, why: &str, on: bool, f: Box<dyn Fn(&mut App)>| {
            row().key(key).w_full().gap(16.0).center_y()
                .child(col().key("text").grow(1.0).shrink().gap(2.0)
                    .child(text(name).key("name").font(look::BODY).color(l.ink))
                    .child(text(why).key("why").font(look::SMALL).color(l.dim).wrap()))
                .child(switch(l, "switch", &format!("{name}: {}", c.name), on, true, move |s, _| f(s)))
        };
        let (host, other, unpair) = (c.id.clone(), c.id.clone(), c.id.clone());
        out = out.child(
            // The words begin under the computer's name.
            col().key("rights").w_full().gap(14.0).pl(PAD + if s.prefs.compact { 28.0 } else { 34.0 } + PAD).pr(PAD).pt(2.0).pb(18.0)
                .child(right("takeover", "Take over devices", "Also those another computer is using", may_take, Box::new(move |s| {
                    s.tell_relay(Some((takes.clone(), !may_take)), Ask::Takeover { host: host.clone(), allow: !may_take }, None);
                })))
                .child(right("manage", "Manage this sender", "Pair and forget its Bluetooth devices, and update Plugover here", may_manage, Box::new(move |s| {
                    s.tell_relay(Some((manages.clone(), !may_manage)), Ask::Managing { host: other.clone(), allow: !may_manage }, None);
                })))
                .child(row().key("foot").w_full().pt(2.0).child(button(l, "unpair", "Unpair", None, Tone::Danger).on_press(move |s: &mut App| s.open(Sheet::Unpair { id: unpair.clone() })))),
        );
    }
    out
}

pub fn unpair(s: &App, l: &Look, id: &str, layer: &mut Vec<El>) {
    let Some(c) = s.sharing.here.as_ref().and_then(|h| h.computers.iter().find(|c| c.id == id)) else { return };
    let (host, name) = (c.id.clone(), c.name.clone());
    look::ask(l, "unpair-dialog", &format!("Unpair {name}?"), "Devices it uses come back at once. It needs a new code to use this sender again.", "Unpair", Tone::Danger, layer, move |s, _| {
        s.tell_relay(None, Ask::Unpair { host: host.clone() }, Some(format!("Unpaired {name}")));
    });
}

/// The code that pairs a computer.
pub fn invite(s: &App, l: &Look, layer: &mut Vec<El>) {
    let Some(here) = &s.sharing.here else { return };
    let mut body = col().key("body").w_full().gap(16.0);
    let open = here.pairing.as_ref();
    let anywhere = s.placed("anywhere", open.is_some_and(|p| p.anywhere));
    body = body.child(match open {
        Some(p) => look::pairing_code(l, &p.code, p.expires),
        None => col().key("no-code").w_full().py(24.0).gap(6.0).items_center()
            .child(text("No code is open").key("what").font(look::HEAD).color(l.ink))
            .child(text("The last one was used, or it expired.").key("why").font(look::BODY).color(l.dim)),
    });
    if !here.addresses.is_empty() && open.is_some() {
        body = body.child(look::relay_addresses(l, &here.addresses));
    }
    let mut reach = Vec::new();
    if here.tailscale_shut || s.sharing.letting {
        let letting = s.sharing.letting;
        reach.push(look::line(l, "tailscale", &icons::LOCK, "Over Tailscale", "The firewall here does not let it in yet.", when(!letting, button(l, "allow", if letting { "Allowing…" } else { "Allow" }, None, Tone::Tint), |s, _| s.let_tailscale_in())));
    }
    reach.push(look::line(l, "anywhere", &icons::RADIO, "From the internet too", "For a computer outside this network and your VPN.", switch(l, "switch", "Pair from the internet too", anywhere, open.is_some(), move |s, _| {
        s.tell_relay(Some(("anywhere".into(), !anywhere)), Ask::Code { anywhere: !anywhere }, None);
    })));
    body = body.child(look::rows(l, l.panel("reach"), reach));
    let foot = row().key("foot").w_full().gap(10.0).justify_end()
        .child(button(l, "new", "New code", Some(&icons::REFRESH_CW), Tone::Plain).on_press(move |s: &mut App| s.tell_relay(None, Ask::Code { anywhere }, None)))
        .child(button(l, "done", "Done", None, Tone::Main).on_press(|s: &mut App| s.close()));
    dialog("invite-dialog", "Add receiver", "Open Plugover on the receiver, choose Add sender and type this code.", 480.0).child(look::inside(body.child(foot))).build(&l.k, layer);
}

#[cfg(any(test, debug_assertions))]
impl State {
    pub fn sample(&mut self) {
        use crate::catalog::Kind;
        let device = |title: &str, kind: Kind, id: &str, busid: &str, extra: Value| {
            let mut d = serde_json::json!({
                "title":title,"name":title,"maker":title.split(' ').next(),"kind":format!("{kind:?}").to_lowercase(),"source":"catalog","blocked":null,
                "id":id,"busid":busid,"lent_to":null,"shared":true
            });
            d.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
            d
        };
        let j = |v: Value| v;
        self.here = Some(serde_json::from_value(serde_json::json!({
            "id":"sim-rig","name":"Sim Rig","version":crate::proto::VERSION,"addresses":["192.168.1.42"],"new_devices":true,"pairing":null,
            "devices":[
                device("Logitech G29 Driving Force", Kind::Wheel, "046d:c24f", "1-1", j(serde_json::json!({"lent_to":"Desktop PC"}))),
                device("Thrustmaster T-LCM", Kind::Pedals, "044f:b371", "1-2", j(serde_json::json!({"lent_to":"Desktop PC","shared":false}))),
                device("DualSense Wireless Controller", Kind::Gamepad, "054c:0ce6", "bt-021020304050", j(serde_json::json!({"battery":{"percent":78,"charging":false},"not_for":["laptop"]}))),
                device("Logitech MX Keys", Kind::Keyboard, "046d:b35b", "1-5", j(serde_json::json!({"shared":false}))),
                device("SanDisk Ultra", Kind::Other, "0781:5581", "1-6", j(serde_json::json!({"shared":false,"risk":"storage"}))),
                device("Samsung T7", Kind::Other, "04e8:61f5", "2-1", j(serde_json::json!({"shared":false,"risk":"storage","blocked":"Sim Rig runs from it"}))),
                device("USB Hub", Kind::Other, "2109:2817", "1-7", j(serde_json::json!({"blocked":"USB hub","shared":false}))),
            ],
            "computers":[{"id":"pc","name":"Desktop PC","online":true,"free_only":false},{"id":"laptop","name":"Laptop","online":false,"free_only":true}]
        })).expect("the sample is valid"));
    }

    pub fn sample_code(&mut self) {
        self.here.as_mut().unwrap().pairing = Some(relay::local::Pairing { code: "482915".into(), expires: crate::state::now() + 872, anywhere: false });
    }
}
