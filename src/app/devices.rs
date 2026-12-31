//! What is plugged in here, and who uses it.

use super::{App, Page, header, parts::{self, Tone, button, card, fact, heading, line, panel, rows, switch, toggle}};
use crate::{android, catalog::Risk, icons, look::Look, relay::{self, local::{Ask, Here, Shared}}};
use rune::{El, col, el, icon, row, text};

/// Hubs are not shown: they never leave, and nobody looks for them.
fn shown(here: &Here) -> Vec<&Shared> {
    let mut devices: Vec<&Shared> = here.devices.iter().filter(|d| d.info.identity.blocked.as_deref() != Some("USB hub")).collect();
    devices.sort_by(|a, b| (a.info.identity.kind, &a.info.identity.title, &a.info.busid).cmp(&(b.info.identity.kind, &b.info.identity.title, &b.info.busid)));
    devices
}

fn key(d: &Shared) -> String {
    format!("{}/{}", d.info.busid, d.info.id)
}

pub fn tab(s: &App, l: &Look) -> El {
    let on = s.sharing();
    let here = s.now.here.as_ref();
    let name = here.map(|h| h.name.clone()).unwrap_or_default();
    let about = match (on, here) {
        (true, Some(h)) if s.now.trouble.is_none() && !h.addresses.is_empty() => format!("Sharing at {}", h.addresses.join(", ")),
        _ if s.now.trouble.is_some() => "Not sharing".into(),
        (true, _) => "Not connected to a network".into(),
        _ => "Sharing is off".into(),
    };
    let master = switch(l, "sharing", "Sharing", on, move |s, _| s.share(!on));
    let mut out = col().key("devices").w_full().gap(22.0).child(header(l, &name, &about, Some(master)));
    let Some(here) = here else { return out };
    if let Some(why) = &s.now.trouble {
        out = out.child(card(l, "trouble", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", why, vec![button(l, "again", "Try again", None, Tone::Main).on_press(|s: &mut App| s.share(true))]));
    }
    if !s.usb {
        return out.child(card(l, "no-usb", &icons::UNPLUG, l.amber, "This device cannot share USB devices", "Android says that it does not take USB accessories, so there is nothing Plugover could share.", vec![]));
    }
    if on && here.computers.is_empty() {
        out = out.child(card(
            l,
            "first",
            &icons::MONITOR,
            l.violet,
            "Add a receiver",
            "Install Plugover on the computer where you want to use your devices, then pair it with this one.",
            vec![button(l, "add", "Add receiver", Some(&icons::PLUS), Tone::Main).on_press(|s: &mut App| s.invite())],
        ));
    }
    if on && !here.computers.is_empty() && s.now.allowed.is_some_and(|a| !a.background && a.can_ask_background) && !s.now.settings.sleeps {
        out = out.child(card(
            l,
            "background",
            &icons::BATTERY_LOW,
            l.amber,
            "Keep sharing with the screen off",
            "Android may stop Plugover to save the battery. Let it run in the background, or devices can drop out.",
            vec![
                button(l, "allow", "Allow", None, Tone::Main).on_press(|s: &mut App| s.system(android::Ask::Background)),
                button(l, "later", "Not now", None, Tone::Plain).on_press(|s: &mut App| s.set(None, |s| s.sleeps = true)),
            ],
        ));
    }
    let devices = shown(here);
    if devices.is_empty() {
        let how = if s.tv { "Plug a controller, wheel, headset or another USB device into this TV." } else { "Plug a controller, wheel, headset or another USB device into this device. A phone needs a USB-C adapter for it." };
        out = out.child(
            col().key("empty").w_full().py(48.0).gap(10.0).items_center()
                .child(icon(&icons::CABLE, 42.0).key("icon").color(l.dim).a11y_hidden())
                .child(text("Nothing is plugged in").key("title").font(parts::HEAD).color(l.ink))
                .child(text(how).key("how").font(parts::BODY).color(l.dim).max_w(380.0).align(rune::Align::Center).wrap()),
        );
    } else {
        out = out.child(col().key("list").w_full().gap(10.0).child(heading(l, "title", "Plugged in here")).child(rows(l, panel(l, "panel"), devices.iter().map(|d| device(s, l, d)))));
    }
    out
}

/// What is going on with it.
fn state(s: &App, here: &Here, d: &Shared, shared: bool) -> String {
    let info = &d.info;
    if !s.sharing() {
        return if shared { "Waits until sharing is on" } else { "Not shared" }.into();
    }
    if s.now.waiting.contains(&info.busid) {
        return "Needs your permission".into();
    }
    let mut about = Vec::new();
    match &info.lent_to {
        Some(by) if info.reserved => about.push(format!("Waiting for {by}")),
        Some(by) if shared => about.push(format!("Used by {by}")),
        Some(by) => about.push(format!("Used by {by} until it is returned")),
        None => {}
    }
    if let Some(why) = &info.identity.blocked {
        about.push(format!("Stays here: {why}"));
    } else if info.lent_to.is_none() {
        about.push(match (shared, info.risk) {
            (true, _) if !d.used_here.is_empty() => "Eject it in Android first".into(),
            (true, _) => "Free".into(),
            (false, Some(risk)) => format!("Not shared · {}", risk.label()),
            (false, None) => "Not shared".into(),
        });
    }
    let off = here.computers.iter().filter(|c| d.not_for.contains(&c.id)).count();
    if shared && off > 0 {
        about.push(format!("Off for {off} of {}", here.computers.len()));
    }
    about.join(" · ")
}

fn picture(l: &Look, d: &Shared, size: f32, lit: bool) -> El {
    el().key("lead").child(icon(icons::device(d.info.identity.kind, l.dark), size).key("picture").color(l.dim).a11y_hidden()).opacity(if lit { 1.0 } else { 0.55 })
}

fn device(s: &App, l: &Look, d: &Shared) -> El {
    let here = s.now.here.as_ref().expect("the list is from it");
    let (key, busid, title) = (key(d), d.info.busid.clone(), d.info.identity.title.clone());
    let shared = s.placed(&key, d.shared);
    let about = state(s, here, d, shared);
    let end = if s.sharing() && s.now.waiting.contains(&busid) {
        let busid = busid.clone();
        Some(button(l, "allow", "Allow", None, Tone::Main).on_press(move |s: &mut App| s.permit(&busid)))
    } else if d.info.identity.blocked.is_some() {
        None
    } else {
        let d = d.clone();
        Some(switch(l, "switch", &format!("Share {title}"), shared, move |s, _| s.share_device(&d, !shared)))
    };
    let label = format!("{title}, {about}");
    // The row and what is at its end are two things to press, side by side.
    row().key(key).w_full().center_y().pr(if end.is_some() { 12.0 } else { 0.0 }).gap(4.0)
        .child(
            line(l, "open", Some(picture(l, d, 38.0, s.sharing() && shared || d.info.lent_to.is_some())), &title, &about, None).grow(1.0).shrink().role("button").label(label).focusable(true).hover(l.hover).press(l.press).radius(18.0)
                .on_press(move |s: &mut App| s.open(Page::Device { busid: busid.clone() })),
        )
        .children(end)
}

pub fn page(s: &App, l: &Look, busid: &str) -> (String, El) {
    let found = s.now.here.as_ref().and_then(|h| Some((h, h.devices.iter().find(|d| d.info.busid == busid)?)));
    let Some((here, d)) = found else { return ("Device".into(), el()) };
    let info = &d.info;
    let title = info.identity.title.clone();
    let shared = s.placed(&key(d), d.shared);
    let waiting = s.sharing() && s.now.waiting.contains(busid);
    let mut out = col().key("device").w_full().gap(22.0).child(
        col().key("top").w_full().pt(8.0).pb(4.0).gap(12.0).items_center()
            .child(picture(l, d, 84.0, true))
            .child(text(info.identity.kind.label()).key("kind").font(parts::BODY).color(l.dim))
            .child(text(state(s, here, d, shared)).key("state").font(parts::STRONG).color(if info.lent_to.is_some() { l.good } else { l.ink }).align(rune::Align::Center).wrap()),
    );
    if waiting {
        let busid = busid.to_string();
        let how = if s.now.settings.offer {
            "Choose OK in Android's question. Check Always there too, and it does not ask about this device again."
        } else {
            "Choose OK in Android's question. It asks each time the device is plugged in, unless you turn on Ask when something is plugged in, in Settings."
        };
        out = out.child(card(l, "allow", &icons::LOCK, l.violet, "Android asks you first", how, vec![
            button(l, "ask", "Allow", None, Tone::Main).on_press(move |s: &mut App| s.permit(&busid)),
        ]));
    }
    if !d.used_here.is_empty() && info.identity.blocked.is_none() && info.lent_to.is_none() {
        out = out.child(card(l, "mounted", &icons::CIRCLE_ALERT, l.amber, "Eject the drive first", &format!("Android itself has {} open. Eject it in Android's storage settings, then another computer can use it.", d.used_here.join(", ")), vec![
            button(l, "storage", "Storage settings", None, Tone::Main).on_press(|s: &mut App| s.system(android::Ask::Storage)),
        ]));
    }
    if let Some(user) = info.lent_to.clone().filter(|_| !info.reserved) {
        let (busid, drive, ask) = (busid.to_string(), info.risk == Some(Risk::Storage), format!("Take {title} back from {user}?"));
        let why = if drive { "That is like pulling the drive out. Files it is still writing can be damaged." } else { "It stops working there at once." };
        out = out.child(row().key("back-row").w_full().justify_center().child(button(l, "take-back", "Take back", None, Tone::Danger).on_press(move |s: &mut App| {
            let busid = busid.clone();
            s.ask(ask.clone(), why, "Take back", true, move |s| s.tell(None, Ask::TakeBack { busid: busid.clone() }));
        })));
    }
    if !waiting && info.identity.blocked.is_none() {
        let one = d.clone();
        let what = if info.risk.is_some() { "Losing the connection to it can do harm, so it is off until you turn it on" } else { "Paired computers can use it" };
        let mut all = vec![toggle(l, "share", None, "Share it", what, shared, move |s, _| s.share_device(&one, !shared))];
        if shared {
            all.extend(here.computers.iter().map(|c| {
                let key = format!("{}/{}", info.id, c.id);
                let on = s.placed(&key, !d.not_for.contains(&c.id));
                let (device, host, me) = (info.id.clone(), c.id.clone(), key.clone());
                toggle(l, &key, Some(parts::glyph(l, &icons::MONITOR)), &c.name, "", on, move |s, _| {
                    s.tell(Some((me.clone(), !on)), Ask::Share { device: device.clone(), on: !on, host: Some(host.clone()) });
                })
            }));
        }
        out = out.child(col().key("sharing").w_full().gap(10.0).child(heading(l, "title", "Sharing")).child(rows(l, panel(l, "panel"), all)));
    }
    let i = &info.identity;
    let mut facts = Vec::new();
    if !i.maker.is_empty() && !i.title.to_lowercase().contains(&i.maker.to_lowercase()) {
        facts.push(fact(l, "Maker", &i.maker));
    }
    facts.push(fact(l, "USB ID", &info.id));
    facts.extend(info.serial.as_ref().map(|n| fact(l, "Serial number", n)));
    let twins = here.devices.iter().filter(|o| o.info.id == info.id).count();
    if twins > 1 {
        facts.push(fact(l, "Switches cover", &format!("all {twins} of this model")));
    }
    out = out.child(col().key("about").w_full().gap(10.0).child(heading(l, "title", "About it")).child(rows(l, panel(l, "facts"), facts)));
    (title, out)
}

impl App {
    /// Turns sharing on or off, for everything.
    pub fn share(&mut self, on: bool) {
        let used: Vec<String> = self.now.here.iter().flat_map(|h| &h.devices).filter(|d| d.info.lent_to.is_some()).map(|d| d.info.identity.title.clone()).collect();
        if on || used.is_empty() {
            return self.turn(on);
        }
        self.ask("Stop sharing?", format!("{} will stop working on the other computer.", used.join(", ")), "Stop", true, |s| s.turn(false));
    }

    fn turn(&mut self, on: bool) {
        let failed = self.now.trouble.is_some();
        self.set(Some(("sharing".into(), on)), move |s| s.sharing = on);
        if on && failed {
            self.system(android::Ask::Serve);
        }
    }

    /// Asks Android for something that needs no answer.
    pub fn system(&mut self, what: android::Ask<'static>) {
        self.aside(move || android::ask(what).map(drop), |s, answer, _| {
            if let Err(why) = answer {
                s.problem(why);
            }
        });
    }

    fn permit(&mut self, busid: &str) {
        let busid = busid.to_string();
        self.change(None, move || match android::usb::waiting(&busid) {
            Some(device) => android::ask(android::Ask::Permit { device: &device }).map(drop),
            None => Ok(()),
        });
    }

    fn share_device(&mut self, d: &Shared, on: bool) {
        let (key, device) = (key(d), d.info.id.clone());
        let tell = move |s: &mut App| s.tell(Some((key.clone(), on)), Ask::Share { device: device.clone(), on, host: None });
        match d.info.risk.filter(|_| on) {
            Some(risk) => self.ask(format!("Share {}?", d.info.identity.title), relay::warning(risk), "Share", false, tell),
            None => tell(self),
        }
    }

    /// Opens pairing and shows the code.
    pub fn invite(&mut self) {
        if !self.sharing() {
            self.turn(true);
        }
        self.open(Page::Code);
        if self.now.here.as_ref().is_some_and(|h| h.pairing.is_none()) {
            self.tell(None, Ask::Code { anywhere: false });
        }
    }
}
