//! What is plugged in here, and who uses it.

use super::{App, Now, Page, parts::{self, Entry, Room, Tone, button, fact, switch, toggle, under}};
use crate::{pictures, android, catalog::Risk, look::Look, relay::{self, local::{Ask, Here, Shared}}};
use rune::{Color, El, col, el, icon, text};

/// Hubs are not shown: they never leave, and nobody looks for them.
fn seen(d: &Shared) -> bool {
    d.info.identity.blocked.as_deref() != Some("USB hub")
}

/// One that Android uses itself (`android::keys`).
fn keyboard(d: &Shared) -> bool {
    crate::hid::is_bluetooth(&d.info.busid)
}

fn key(d: &Shared) -> String {
    format!("{}/{}", d.info.busid, d.info.id)
}

/// What the row of a device is called, for the focus.
pub fn row_key(d: &Shared) -> String {
    format!("at-{}", d.info.busid)
}

/// The devices in the order of the window.
pub fn shown(here: &Here) -> Vec<&Shared> {
    let mut all: Vec<&Shared> = here.devices.iter().filter(|d| seen(d)).collect();
    all.sort_by(|a, b| (a.info.identity.kind, &a.info.identity.title, &a.info.busid).cmp(&(b.info.identity.kind, &b.info.identity.title, &b.info.busid)));
    all
}

/// What is going on with it, if the switch does not say it all.
fn state(s: &App, l: &Look, here: &Here, d: &Shared) -> (String, Color) {
    let (info, shared) = (&d.info, s.placed(&key(d), d.shared));
    if let Some(why) = &info.identity.blocked {
        return (format!("Stays here: {why}"), l.dim);
    }
    if s.sharing() && s.now.waiting.contains(&info.busid) {
        return (if keyboard(d) { "Turn it on in Android's settings first" } else { "Android asks you first" }.into(), l.amber);
    }
    let off = here.computers.iter().filter(|c| d.not_for.contains(&c.id)).count();
    match &info.lent_to {
        Some(by) if info.reserved => (format!("Waiting for {by}"), l.dim),
        Some(by) if shared => (format!("In use by {by}"), l.violet),
        Some(by) => (format!("In use by {by} until it is returned"), l.violet),
        None if shared && !d.used_here.is_empty() => ("Eject it in Android first".into(), l.amber),
        None if shared && off > 0 => (format!("Off for {off} of {}", here.computers.len()), l.dim),
        None => (info.risk.map(|r| r.label()).map(|kind| kind[..1].to_uppercase() + &kind[1..]).unwrap_or_default(), l.dim),
    }
}

/// The list, under its titles.
pub fn list(s: &App, r: &Room, here: &Here) -> El {
    let l = &r.l;
    let all = shown(here);
    let out = col().key("list").w_full().gap(2.0).child(parts::titles(l, "Plugged in here", (!all.is_empty()).then(|| parts::column(l, "Shared"))));
    if all.is_empty() {
        return out.child(parts::empty(l, if s.tv { "Plug in a device to share it." } else { "Plug in a device to share it. Phones need a USB\u{2060}-\u{2060}C adapter." }));
    }
    out.children(all.into_iter().map(|d| device(s, l, here, d)))
}

fn device(s: &App, l: &Look, here: &Here, d: &Shared) -> El {
    let info = &d.info;
    let title = &info.identity.title;
    let shared = s.placed(&key(d), d.shared);
    let (about, ink) = state(s, l, here, d);
    let waiting = s.sharing() && s.now.waiting.contains(&info.busid) && info.identity.blocked.is_none();
    let end = if waiting {
        let busid = info.busid.clone();
        button(l, &format!("allow-{}", info.busid), "Allow", None, Tone::Main).on_press(move |s: &mut App| s.permit(&busid))
    } else {
        let one = d.clone();
        switch(l, &format!("share-{}", info.busid), &format!("Share {title}"), shared, info.identity.blocked.is_none().then_some(move |s: &mut App, _: &mut rune::Tx| s.share_device(&one, !shared)))
    };
    let lead = icon(pictures::device(info.identity.kind, info.risk == Some(Risk::Storage), l.dark), 36.0).key("picture").color(l.ink).opacity(if shared && s.sharing() { 1.0 } else { 0.5 }).a11y_hidden();
    let open = s.unfolded.as_ref() == Some(&row_key(d));
    Entry { key: row_key(d), lead, title, about: &about, ink, end: Some(end), open: open.then(|| details(s, l, here, d, shared, waiting)) }.build(l)
}

/// What a device shows when it was pressed.
fn details(s: &App, l: &Look, here: &Here, d: &Shared, shared: bool, waiting: bool) -> Vec<El> {
    let info = &d.info;
    let title = info.identity.title.clone();
    let words = |what: &str| text(what).key("text").font(parts::SMALL).color(l.dim).wrap();
    let mut out = Vec::new();
    if waiting {
        out.push(under("how", words(if keyboard(d) {
            "Allow opens Android's accessibility settings. Turn on Plugover there. It gets the keys of a keyboard only while another computer uses that keyboard."
        } else if s.now.settings.offer {
            "Check Always in Android's question, and it does not ask about this device again."
        } else {
            "Android asks each time it is plugged in, unless you turn on Ask when something is plugged in, in Settings."
        })));
    }
    if let Some(user) = info.lent_to.clone().filter(|_| !info.reserved) {
        let (busid, ask) = (info.busid.clone(), format!("Take {title} back from {user}?"));
        let why = if info.risk == Some(Risk::Storage) { "That is like pulling the drive out. Files it is still writing can be damaged." } else { "It stops working there at once." };
        out.push(under("take-back-row", button(l, "take-back", "Take back", None, Tone::Plain).on_press(move |s: &mut App| {
            let busid = busid.clone();
            s.ask(ask.clone(), why, "Take back", true, move |s| s.tell(None, Ask::TakeBack { busid: busid.clone() }));
        })));
    } else if !d.used_here.is_empty() && info.identity.blocked.is_none() {
        out.push(under("mounted", words(&format!("Android has {} open. Eject it in Android's storage settings, then another computer can use it.", d.used_here.join(", ")))));
        out.push(under("storage-row", button(l, "storage", "Storage settings", None, Tone::Plain).on_press(|s: &mut App| s.system(android::Ask::Storage))));
    }
    if shared && info.identity.blocked.is_none() {
        out.extend(here.computers.iter().map(|c| {
            let key = format!("{}/{}", info.id, c.id);
            let on = s.placed(&key, !d.not_for.contains(&c.id));
            let (device, host, me) = (info.id.clone(), c.id.clone(), key.clone());
            toggle(l, &key, Some(el().key("space").w(28.0)), &format!("For {}", c.name), "", on, move |s, _| {
                s.tell(Some((me.clone(), !on)), Ask::Share { device: device.clone(), on: !on, host: Some(host.clone()) });
            }).pr(8.0)
        }));
    }
    let i = &info.identity;
    if !i.maker.is_empty() && !i.title.to_lowercase().contains(&i.maker.to_lowercase()) {
        out.push(fact(l, "Maker", &i.maker));
    }
    out.push(fact(l, "USB ID", &info.id));
    out.extend(info.serial.as_ref().map(|n| fact(l, "Serial number", n)));
    let twins = here.devices.iter().filter(|o| o.info.id == info.id).count();
    if twins > 1 {
        out.push(fact(l, "Switches cover", &format!("all {twins} of this model")));
    }
    out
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
        self.change(None, move || android::permit(&busid));
    }

    fn share_device(&mut self, d: &Shared, on: bool) {
        let (key, device) = (key(d), d.info.id.clone());
        let tell = move |s: &mut App| s.tell(Some((key.clone(), on)), Ask::Share { device: device.clone(), on, host: None });
        match d.info.risk.filter(|_| on) {
            Some(risk) => self.ask(format!("Share {}?", d.info.identity.title), relay::warning(risk), "Share", false, tell),
            None => tell(self),
        }
    }

    /// Opens pairing, and the page once there is a code to show.
    pub fn invite(&mut self) {
        if !self.sharing() {
            self.turn(true);
        }
        if self.now.here.as_ref().is_none_or(|h| h.pairing.is_some()) {
            return self.open(Page::Code);
        }
        self.aside(
            || {
                android::relay()?.do_here(Ask::Code { anywhere: false })?;
                Ok(Now::look())
            },
            |s, answer, tx| match answer {
                Ok(now) => {
                    s.take(now, tx);
                    s.open(Page::Code);
                }
                Err(why) => s.problem(why),
            },
        );
    }
}
