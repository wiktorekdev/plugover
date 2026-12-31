//! The first screen: what is plugged in here, and the computers that may use it.

use super::{App, Page, devices, parts::{self, Room, Tone, Weight, button, card, quiet, screen, section, tile, tiles}, pictures, receivers};
use crate::{android, icons};
use rune::{El, col, el, icon, row, text};

/// Where a remote starts, and goes back to when what it was on is gone.
pub fn start(s: &App) -> String {
    if !s.usb || s.now.here.is_none() {
        return "settings".into();
    }
    devices::shown(s).first().map_or("add".into(), |(d, ..)| devices::tile_key(d))
}

fn top(s: &App, r: &Room) -> El {
    let l = &r.bar;
    let on = s.sharing();
    let here = s.now.here.as_ref();
    let name = here.map(|h| h.name.clone()).unwrap_or_default();
    let about = match here {
        _ if s.now.trouble.is_some() => "Stopped".into(),
        _ if !on => "Off".into(),
        Some(h) if !h.addresses.is_empty() => h.addresses.join(", "),
        _ => "Not connected to a network".into(),
    };
    let title = |font| text(name.clone()).key("title").role("heading").font(font).color(l.ink).wrap().max_lines(2);
    let gear = quiet(l, "settings", "Settings", &icons::SLIDERS).on_press(|s: &mut App| s.open(Page::Settings));
    let gear = if s.settings.newer.is_some() { gear.child(el().key("dot").size(8.0, 8.0).radius(4.0).fill(rune::Color::srgb(0xcdb8ff)).absolute(32.0, 9.0)) } else { gear };
    let mark = icon(&icons::MARK_WHITE, 26.0).key("mark").a11y_hidden();
    let switch = |detail: &str| parts::master(r, "Sharing", detail, on).on_press(move |s: &mut App| s.share(!on));
    if r.wide {
        return row().py(16.0).gap(18.0).center_y()
            .child(mark)
            .child(col().key("words").grow(1.0).shrink().gap(1.0).child(title(parts::TITLE)).child(text(about).key("about").font(parts::SMALL).color(l.dim)))
            .child(switch(""))
            .child(gear.offset(8.0, 0.0));
    }
    col().pt(8.0).pb(22.0).gap(14.0)
        .child(row().key("bar").w_full().center_y().child(mark).child(el().key("space").grow(1.0)).child(gear.offset(12.0, 0.0)))
        .child(title(parts::HERO))
        .child(switch(&about).w_full())
}

pub fn view(s: &App, r: &Room) -> El {
    let l = &r.l;
    let mut out = col().w_full().gap(28.0);
    let Some(here) = &s.now.here else { return screen(r, top(s, r), out) };
    if let Some(why) = &s.now.trouble {
        out = out.child(card(l, "trouble", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", why, vec![button(l, "again", "Try again", None, Tone::Main).on_press(|s: &mut App| s.share(true))]));
    }
    if !s.usb {
        return screen(r, top(s, r), out.child(card(l, "no-usb", &icons::UNPLUG, l.amber, "This device cannot share USB devices", "Android says that it does not take USB accessories, so there is nothing Plugover could share.", vec![])));
    }
    if s.sharing() && !here.computers.is_empty() && s.now.allowed.is_some_and(|a| !a.background && a.can_ask_background) && !s.now.settings.sleeps {
        out = out.child(card(
            l,
            "background",
            &icons::BATTERY_LOW,
            l.amber,
            "Keep sharing with the screen off",
            "Android may stop Plugover to save the battery, and devices drop out.",
            vec![
                button(l, "allow", "Allow", None, Tone::Main).on_press(|s: &mut App| s.system(android::Ask::Background)),
                button(l, "later", "Not now", None, Tone::Plain).on_press(|s: &mut App| s.set(None, |s| s.sleeps = true)),
            ],
        ));
    }

    let all = devices::shown(s);
    let list = if all.is_empty() {
        let how = if s.tv { "Plug a USB device into this TV" } else { "Plug a USB device in. A phone needs a USB-C adapter for it" };
        row().w_full().min_h(116.0).px(22.0).py(20.0).gap(20.0).center_y().radius(16.0).fill(l.surface)
            .child(icon(pictures::plug(l.dark), 52.0).key("picture").opacity(0.5).a11y_hidden())
            .child(col().key("words").grow(1.0).shrink().gap(3.0)
                .child(text("Nothing is plugged in").key("title").font(parts::NAME).color(l.ink))
                .child(text(how).key("how").font(parts::SMALL).color(l.dim).wrap()))
    } else if r.wide {
        tiles(r, "tiles", all.iter().map(|d| devices::tile(s, l, d, false)).collect())
    } else {
        // On a phone what is used right now has the row for itself, and so has everything on a small one.
        let one = r.inside() < 314.0;
        let (long, rest): (Vec<_>, Vec<_>) = all.iter().partition(|(_, _, w)| one || *w == Weight::Bright);
        col().w_full().gap(14.0)
            .children(long.into_iter().map(|d| devices::tile(s, l, d, true)))
            .children((!rest.is_empty()).then(|| tiles(r, "tiles", rest.into_iter().map(|d| devices::tile(s, l, d, false)).collect())))
    };
    let devices = section(l, "devices", "Devices", list.key("list"));

    let add = |about: &str, weight| tile(l, "add", icon(&icons::PLUS, 32.0).key("picture").color(l.violet).a11y_hidden(), "Add receiver", about, weight, true).on_press(|s: &mut App| s.invite());
    let receivers = if here.computers.is_empty() {
        // The first thing to do, so it is the brightest.
        add("The computer where you want to use your devices", Weight::Bright)
    } else {
        tiles(r, "tiles", here.computers.iter().map(|c| receivers::tile(l, c)).chain([add("", Weight::Calm)]).collect())
    };
    let receivers = section(l, "receivers", "Receivers", receivers);
    screen(r, top(s, r), if here.computers.is_empty() { out.child(receivers).child(devices) } else { out.child(devices).child(receivers) })
}
