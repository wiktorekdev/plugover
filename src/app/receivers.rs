//! The computers that may use what is plugged in here, and pairing them.

use super::{App, Page, parts::{self, Room, Tone, Weight, band, button, card, rows, screen, section, toggle}, pictures};
use crate::{catalog::Risk, icons, look::Look, relay::local::{Ask, Computer}, state};
use rune::{Color, El, TextStyle, Transition, col, el, icon, row, text};

fn picture(l: &Look, size: f32) -> El {
    icon(pictures::computer(l.dark), size).key("picture").a11y_hidden()
}

fn state(c: &Computer) -> &'static str {
    if c.online { "Online" } else { "Offline" }
}

pub fn tile(l: &Look, c: &Computer) -> El {
    let id = c.id.clone();
    let lead = el().key("lead").child(picture(l, 36.0))
        .children(c.online.then(|| el().key("dot").size(13.0, 13.0).radius(6.5).border(2.5, if l.dark { Color::srgb(0x222126) } else { l.surface }).fill(l.good).absolute(27.0, -1.0)));
    parts::tile(l, &c.id, lead, &c.name, state(c), if c.online { Weight::Calm } else { Weight::Faint }, true).on_press(move |s: &mut App| s.open(Page::Receiver { id: id.clone() }))
}

pub fn page(s: &App, r: &Room, id: &str) -> El {
    let l = &r.l;
    let found = s.now.here.as_ref().and_then(|h| Some((h, h.computers.iter().find(|c| c.id == id)?)));
    let Some((here, c)) = found else { return screen(r, band(r, "Receiver", None, None, None), el()) };
    let top = band(r, &c.name, Some(picture(&r.bar, 72.0)), Some((state(c), if c.online { r.bar.good } else { r.bar.dim })), None);

    let key = format!("takeover/{id}");
    let takes = s.placed(&key, !c.free_only);
    let host = c.id.clone();
    let takeover = toggle(l, "takeover", None, "Take over devices in use", "It can take a device from another computer that uses it", takes, move |s, _| {
        s.tell(Some((key.clone(), !takes)), Ask::Takeover { host: host.clone(), allow: !takes });
    });
    let (host, name) = (c.id.clone(), c.name.clone());
    let unpair = button(l, "unpair", "Unpair", None, Tone::Danger).on_press(move |s: &mut App| {
        let host = host.clone();
        s.ask(format!("Unpair {name}?"), "Devices it uses come back at once. It needs a new code to use this one again.", "Unpair", true, move |s| s.tell(None, Ask::Unpair { host: host.clone() }));
    });
    let devices: Vec<El> = here.devices.iter().filter(|d| d.shared).map(|d| {
        let (key, id) = (format!("{}/{}", d.info.id, c.id), d.info.id.clone());
        let on = s.placed(&key, !d.not_for.contains(&c.id));
        let (me, host) = (key.clone(), c.id.clone());
        let lead = icon(pictures::device(d.info.identity.kind, d.info.risk == Some(Risk::Storage), l.dark), 30.0).key("lead").color(l.ink).a11y_hidden();
        let about = if d.info.lent_to.as_deref() == Some(&c.name) && !d.info.reserved { "In use" } else { "" };
        toggle(l, &format!("{key}/{}", d.info.busid), Some(lead), &d.info.identity.title, about, on, move |s, _| {
            s.tell(Some((me.clone(), !on)), Ask::Share { device: id.clone(), on: !on, host: Some(host.clone()) });
        })
    }).collect();
    let rights = vec![section(l, "rights", "This receiver", rows(l, "panel", [takeover])), row().key("unpair-row").w_full().child(unpair)];
    let body = if devices.is_empty() { col().w_full().gap(24.0).children(rights) } else { r.halves(vec![section(l, "devices", "Can use", rows(l, "panel", devices))], rights) };
    screen(r, top, body)
}

/// One digit of the code, in its own box. It is read from across the room and typed on another keyboard.
fn digit(l: &Look, i: usize, d: Option<char>, size: f32) -> El {
    el().key(format!("box{i}")).grow(1.0).flex_basis(0.0).h(size * 1.75).center().radius(12.0).fill(l.surface.alpha(if l.dark { 0.08 } else { 1.0 }))
        .children(d.map(|d| text(d).key(format!("{d}")).font(TextStyle::new(size, 600.0)).color(l.ink).transition(Transition::scale(0.9))))
}

/// The code that pairs a computer.
pub fn code(s: &App, r: &Room) -> El {
    let l = &r.l;
    let top = band(r, "Add receiver", None, None, None);
    let Some(here) = &s.now.here else { return screen(r, top, el()) };
    let open = here.pairing.as_ref();
    let anywhere = s.placed("anywhere", open.is_some_and(|p| p.anywhere));

    let digits: Vec<char> = open.iter().flat_map(|p| p.code.chars()).collect();
    let many = digits.len().max(6);
    let size = if r.inside() < 340.0 { 32.0 } else { 40.0 };
    // Read out in two halves, and by a screen reader one digit at a time.
    let spoken: Vec<String> = digits.iter().map(char::to_string).collect();
    let half = |key: &str, of: std::ops::Range<usize>| row().key(key).grow(1.0).flex_basis(0.0).gap(7.0).children(of.map(|i| digit(l, i, digits.get(i).copied(), size)).collect::<Vec<_>>());
    let boxes = row().key("digits").role("img").label(if spoken.is_empty() { "No code".into() } else { spoken.join(" ") }).w_full().gap(18.0).child(half("left", 0..many / 2)).child(half("right", many / 2..many));
    let left = open.map(|p| p.expires.saturating_sub(state::now()));
    let (until, ink) = match left {
        Some(left) => (format!("Expires in {}:{:02}", left / 60, left % 60), if left < 60 { l.amber } else { l.dim }),
        None => ("This code was used, or it expired".into(), l.dim),
    };
    let new = button(l, "new", "New code", Some(&icons::REFRESH_CW), if open.is_some() { Tone::Plain } else { Tone::Main }).autofocus().on_press(move |s: &mut App| s.tell(None, Ask::Code { anywhere }));
    let code = col().key("code").w_full().gap(16.0).child(boxes).child(
        row().key("under").w_full().gap(12.0).center_y().justify_between().child(text(until).key("until").font(parts::BODY).color(ink).shrink().wrap()).child(new),
    );

    let step = |n: usize, what: &str| {
        row().key(format!("step{n}")).w_full().min_h(52.0).px(20.0).py(10.0).gap(16.0).center_y()
            .child(text(n.to_string()).key("n").font(parts::STRONG).color(l.violet).w(14.0))
            .child(text(what).key("what").font(parts::BODY).color(l.ink).shrink().wrap())
    };
    let steps = rows(l, "steps", [step(1, "Open Plugover on the computer"), step(2, "Choose Add sender"), step(3, "Type this code")]);
    let mut more = Vec::new();
    if !here.addresses.is_empty() {
        more.push(parts::line(l, "address", None, &here.addresses.join(", "), "Type this if the computer does not find this device", None));
    }
    if open.is_some() {
        more.push(toggle(l, "anywhere", None, "From the internet too", "For a computer outside this network and your VPN", anywhere, move |s, _| {
            s.tell(Some(("anywhere".into(), !anywhere)), Ask::Code { anywhere: !anywhere });
        }));
    }
    let more = rows(l, "more", more);
    let mut out = col().w_full().gap(24.0);
    if !s.now.serving && s.now.trouble.is_some() {
        out = out.child(card(l, "off", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", "Nobody can pair until it runs again.", vec![]));
    }
    let body = if r.wide { r.halves(vec![code, more], vec![steps]) } else { r.halves(vec![code, steps], vec![more]) };
    screen(r, top, out.child(body))
}

/// It worked.
pub fn paired(r: &Room, name: &str) -> El {
    let l = &r.l;
    let check = el().key("check").size(40.0, 40.0).center().radius(20.0).fill(l.good).border(4.0, l.base).absolute(82.0, 62.0)
        .transition(Transition::scale(0.5).allow_small_scale()).enter_delay(0.22)
        .child(icon(&icons::CHECK, 20.0).key("icon").color(if l.dark { l.base } else { Color::WHITE }));
    let body = col().w_full().pt(if r.wide { 14.0 } else { 70.0 }).gap(8.0).items_center()
        .child(el().key("lead").size(112.0, 112.0).child(picture(l, 112.0)).child(check).a11y_hidden())
        .child(text(format!("Paired with {name}")).key("title").role("heading").font(parts::TITLE).color(l.ink).align(rune::Align::Center).wrap())
        .child(text("Choose Connect there beside a device to use it.").key("how").font(parts::BODY).color(l.dim).max_w(360.0).align(rune::Align::Center).wrap())
        .child(el().key("space").h(10.0))
        .child(button(l, "done", "Done", None, Tone::Main).min_w(160.0).autofocus().on_press(|s: &mut App, tx: &mut rune::Tx| s.back(tx)));
    screen(r, band(r, "Add receiver", None, None, None), body)
}
