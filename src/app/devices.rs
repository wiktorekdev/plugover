//! What is plugged in here, and who uses it.

use super::{App, Page, parts::{self, Room, Tone, Weight, band, button, card, fact, rows, screen, section, toggle}, pictures};
use crate::{android, catalog::Risk, icons, look::Look, relay::{self, local::{Ask, Shared}}};
use rune::{El, el, col, icon};

/// Hubs are not shown: they never leave, and nobody looks for them.
fn seen(d: &Shared) -> bool {
    d.info.identity.blocked.as_deref() != Some("USB hub")
}

fn key(d: &Shared) -> String {
    format!("{}/{}", d.info.busid, d.info.id)
}

/// What is going on with it.
fn state(s: &App, d: &Shared) -> (String, Weight) {
    let (info, shared) = (&d.info, s.placed(&key(d), d.shared));
    if let Some(why) = &info.identity.blocked {
        return (format!("Stays here: {why}"), Weight::Faint);
    }
    if !s.sharing() {
        return if shared { ("Paused".into(), Weight::Calm) } else { ("Not shared".into(), Weight::Faint) };
    }
    if s.now.waiting.contains(&info.busid) {
        return ("Allow in Android".into(), Weight::Asks);
    }
    match &info.lent_to {
        Some(by) if info.reserved => (format!("Waiting for {by}"), Weight::Calm),
        Some(by) if shared => (format!("On {by}"), Weight::Bright),
        Some(by) => (format!("On {by} until it is returned"), Weight::Bright),
        None if shared && !d.used_here.is_empty() => ("Eject it in Android first".into(), Weight::Asks),
        None if shared => ("Ready".into(), Weight::Calm),
        None => ("Not shared".into(), Weight::Faint),
    }
}

fn picture(l: &Look, d: &Shared, size: f32) -> El {
    icon(pictures::device(d.info.identity.kind, d.info.risk == Some(Risk::Storage), l.dark), size).key("picture").color(l.ink).a11y_hidden()
}

/// What the tile of a device is called, for the focus.
pub fn tile_key(d: &Shared) -> String {
    format!("at-{}", d.info.busid)
}

/// The devices as the first screen shows them: what is used comes first.
pub fn shown(s: &App) -> Vec<(&Shared, String, Weight)> {
    let mut all: Vec<_> = s.now.here.iter().flat_map(|h| &h.devices).filter(|d| seen(d)).map(|d| {
        let (about, weight) = state(s, d);
        (d, about, weight)
    }).collect();
    all.sort_by(|(a, _, x), (b, _, y)| {
        let of = |d: &Shared| (d.info.identity.kind, d.info.identity.title.clone(), d.info.busid.clone());
        x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal).then_with(|| of(a).cmp(&of(b)))
    });
    all
}

pub fn tile(s: &App, l: &Look, (d, about, weight): &(&Shared, String, Weight), long: bool) -> El {
    let busid = d.info.busid.clone();
    let page = Page::Device { busid: busid.clone() };
    let size = if long { 60.0 } else { 52.0 };
    // It flies to the page it opens, and back.
    let picture = if s.pages.contains(&page) { el().key("away").size(size, size) } else { picture(l, d, size).matched(format!("picture-{busid}")) };
    let asks = s.sharing() && s.now.waiting.contains(&busid);
    parts::tile(l, &tile_key(d), picture, &d.info.identity.title, about, *weight, long).on_press(move |s: &mut App| {
        if asks { s.permit(&busid) } else { s.open(page.clone()) }
    })
}

pub fn page(s: &App, r: &Room, busid: &str) -> El {
    let l = &r.l;
    let found = s.now.here.as_ref().and_then(|h| Some((h, h.devices.iter().find(|d| d.info.busid == busid)?)));
    let Some((here, d)) = found else { return screen(r, band(r, "Device", None, None, None), el()) };
    let info = &d.info;
    let title = info.identity.title.clone();
    let shared = s.placed(&key(d), d.shared);
    let waiting = s.sharing() && s.now.waiting.contains(busid);
    let (about, weight) = state(s, d);
    let take_back = info.lent_to.clone().filter(|_| !info.reserved).map(|user| {
        let (busid, drive, ask) = (busid.to_string(), info.risk == Some(Risk::Storage), format!("Take {title} back from {user}?"));
        let why = if drive { "That is like pulling the drive out. Files it is still writing can be damaged." } else { "It stops working there at once." };
        button(&r.bar, "take-back", "Take back", None, Tone::Plain).on_press(move |s: &mut App| {
            let busid = busid.clone();
            s.ask(ask.clone(), why, "Take back", true, move |s| s.tell(None, Ask::TakeBack { busid: busid.clone() }));
        })
    });
    let ink = match weight {
        Weight::Bright => rune::Color::srgb(0xcdb8ff),
        Weight::Asks => r.bar.amber,
        _ => r.bar.dim,
    };
    let top = band(r, &title, Some(picture(&r.bar, d, 72.0).matched(format!("picture-{busid}"))), Some((&about, ink)), take_back);

    let mut out = col().w_full().gap(24.0);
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
    let mut sharing = Vec::new();
    if !waiting && info.identity.blocked.is_none() {
        let one = d.clone();
        let what = if info.risk.is_some() { "Losing the connection to it can do harm, so it is off until you turn it on" } else { "" };
        let mut all = vec![toggle(l, "share", None, "Share this device", what, shared, move |s, _| s.share_device(&one, !shared))];
        if shared {
            all.extend(here.computers.iter().map(|c| {
                let key = format!("{}/{}", info.id, c.id);
                let on = s.placed(&key, !d.not_for.contains(&c.id));
                let (device, host, me) = (info.id.clone(), c.id.clone(), key.clone());
                toggle(l, &key, Some(icon(pictures::computer(l.dark), 28.0).key("lead").a11y_hidden()), &c.name, "", on, move |s, _| {
                    s.tell(Some((me.clone(), !on)), Ask::Share { device: device.clone(), on: !on, host: Some(host.clone()) });
                })
            }));
        }
        sharing.push(section(l, "sharing", "Sharing", rows(l, "panel", all)));
    }
    let i = &info.identity;
    let mut facts = vec![fact(l, "Kind", i.kind.label())];
    if !i.maker.is_empty() && !i.title.to_lowercase().contains(&i.maker.to_lowercase()) {
        facts.push(fact(l, "Maker", &i.maker));
    }
    facts.push(fact(l, "USB ID", &info.id));
    facts.extend(info.serial.as_ref().map(|n| fact(l, "Serial number", n)));
    let twins = here.devices.iter().filter(|o| o.info.id == info.id).count();
    if twins > 1 {
        facts.push(fact(l, "Switches cover", &format!("all {twins} of this model")));
    }
    let facts = section(l, "about", "Details", rows(l, "facts", facts));
    let body = if sharing.is_empty() { facts } else { r.halves(sharing, vec![facts]) };
    screen(r, top, out.child(body))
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
