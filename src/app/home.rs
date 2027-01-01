//! The first page, as the window of a sender has it: what is plugged in here, and the computers that
//! may use it.

use super::{App, devices, parts::{self, Room, Tone, button, notice, screen, tabs, toggle}, receivers};
use crate::{android, icons, relay::local::{Ask, Here}};
use rune::{El, col, text};

/// Where a remote starts, and goes back to when what it was on is gone.
pub fn start(s: &App) -> String {
    match &s.now.here {
        Some(here) if !barren(s, here) => devices::shown(here).first().map_or("add".into(), |d| devices::row_key(d)),
        _ => "settings".into(),
    }
}

/// It cannot use USB devices, and no keyboard is connected to it either.
fn barren(s: &App, here: &Here) -> bool {
    !s.usb && devices::shown(here).is_empty()
}

pub fn view(s: &App, r: &Room) -> El {
    let l = &r.l;
    let mut out = col().w_full().gap(18.0);
    let Some(here) = &s.now.here else { return screen(r, tabs(s, r, false), out) };
    if let Some(why) = &s.now.trouble {
        out = out.child(notice(l, "trouble", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", why, vec![button(l, "again", "Try again", None, Tone::Main).on_press(|s: &mut App| s.share(true))]));
    }
    if barren(s, here) {
        return screen(r, tabs(s, r, false), out.child(notice(l, "no-usb", &icons::UNPLUG, l.amber, "This device cannot share USB devices", "Android says that it does not take USB accessories. You can connect a Bluetooth keyboard to it and share that.", vec![])));
    }
    if s.sharing() && !here.computers.is_empty() && s.now.allowed.is_some_and(|a| !a.background && a.can_ask_background) && !s.now.settings.sleeps {
        out = out.child(notice(l, "background", &icons::BATTERY_LOW, l.amber, "Android may stop sharing to save the battery", "Devices drop out then.", vec![
            button(l, "allow", "Keep it running", None, Tone::Main).on_press(|s: &mut App| s.system(android::Ask::Background)),
            button(l, "later", "Not now", None, Tone::Plain).on_press(|s: &mut App| s.set(None, |s| s.sleeps = true)),
        ]));
    }

    let about = match here.addresses.as_slice() {
        _ if s.now.trouble.is_some() => "Sharing stopped".into(),
        _ if !s.sharing() => "Sharing is off".into(),
        [] => "Not connected to a network".into(),
        all => all.join(", "),
    };
    let head = col().key("head").w_full().px(12.0).gap(1.0)
        .child(text(here.name.clone()).key("title").role("heading").font(parts::TITLE).color(l.ink).wrap().max_lines(2))
        .child(text(about).key("about").font(parts::SMALL).color(l.dim).wrap());

    let on = s.placed("new", here.new_devices);
    let new = toggle(l, "new", Some(parts::sign(&icons::USB, l.dim)), "Share new devices", "Drives and network adapters stay off", on, move |s, _| s.tell(Some(("new".into(), !on)), Ask::NewDevices { shared: !on })).pl(12.0).pr(8.0).gap(12.0);
    out = out.child(head);
    screen(r, tabs(s, r, false), out.child(r.halves(1.2, vec![col().key("devices").w_full().gap(6.0).child(devices::list(s, r, here)).child(new)], vec![receivers::list(s, r, here)])))
}
