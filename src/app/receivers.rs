//! The computers that may use what is plugged in here, and pairing them.

use super::{App, parts::{self, Entry, Room, Tone, band, button, notice, rows, screen, toggle, under}, pictures};
use crate::{icons, look::Look, relay::local::{Ask, Computer, Here}, state};
use rune::{El, TextStyle, Transition, col, el, icon, row, text};

pub fn list(s: &App, r: &Room, here: &Here) -> El {
    let l = &r.l;
    let out = col().key("receivers").w_full().gap(2.0).child(parts::titles(l, "Paired receivers", None));
    // Until a receiver is paired, that is the first thing to do.
    if here.computers.is_empty() {
        return out.child(parts::empty(l, "Add the computer where you want to use your devices."))
            .child(row().key("add-row").w_full().px(12.0).pt(4.0).child(button(l, "add", "Add receiver", Some(&icons::PLUS), Tone::Main).on_press(|s: &mut App| s.invite())));
    }
    let add = parts::pressable("add", "button", "Add receiver", row()).w_full().min_h(56.0).px(12.0).gap(12.0).center_y().radius(12.0).hover(l.hover).press(l.press)
        .child(parts::sign(&icons::PLUS, l.violet))
        .child(text("Add receiver").key("text").font(parts::NAME).color(l.ink).a11y_hidden())
        .on_press(|s: &mut App| s.invite());
    out.children(here.computers.iter().map(|c| computer(s, l, here, c))).child(add)
}

fn computer(s: &App, l: &Look, here: &Here, c: &Computer) -> El {
    let uses: Vec<&str> = here.devices.iter().filter(|d| d.info.lent_to.as_deref() == Some(&c.name) && !d.info.reserved).map(|d| d.info.identity.title.as_str()).collect();
    let about = match (c.online, uses.as_slice()) {
        (false, _) => "Offline".into(),
        (true, []) => "Online".into(),
        (true, uses) => format!("Uses {}", uses.join(", ")),
    };
    let lead = el().key("lead").size(36.0, 36.0).center().child(icon(pictures::computer(l.dark), 30.0).key("picture").opacity(if c.online { 1.0 } else { 0.5 }).a11y_hidden())
        .children(c.online.then(|| el().key("dot").size(9.0, 9.0).radius(4.5).fill(l.good).absolute(28.0, 1.0)));
    let open = (s.unfolded.as_ref() == Some(&c.id)).then(|| {
        let key = format!("takeover/{}", c.id);
        let takes = s.placed(&key, !c.free_only);
        let (host, unpair, name) = (c.id.clone(), c.id.clone(), c.name.clone());
        vec![
            toggle(l, "takeover", Some(el().key("space").w(28.0)), "May take over devices in use", "", takes, move |s, _| {
                s.tell(Some((key.clone(), !takes)), Ask::Takeover { host: host.clone(), allow: !takes });
            }).pr(8.0),
            under("unpair-row", button(l, "unpair", "Unpair", None, Tone::Danger).on_press(move |s: &mut App| {
                let host = unpair.clone();
                s.ask(format!("Unpair {name}?"), "Devices it uses come back at once. It needs a new code to use this one again.", "Unpair", true, move |s| s.tell(None, Ask::Unpair { host: host.clone() }));
            })),
        ]
    });
    Entry { key: c.id.clone(), lead, title: &c.name, about: &about, ink: l.dim, end: None, open }.build(l)
}

/// The code that pairs a computer.
pub fn code(s: &App, r: &Room) -> El {
    let l = &r.l;
    let top = band(r, "Add receiver");
    let Some(here) = &s.now.here else { return screen(r, top, el()) };
    let open = here.pairing.as_ref();
    let anywhere = s.placed("anywhere", open.is_some_and(|p| p.anywhere));

    // Read out in two halves, and by a screen reader one digit at a time. It is read from across the
    // room too, and typed on another keyboard.
    let size = if r.wide { 64.0 } else if r.inside() < 340.0 { 42.0 } else { 54.0 };
    let code = match open {
        Some(p) => {
            let (a, b) = p.code.split_at(p.code.len() / 2);
            let spoken: Vec<String> = p.code.chars().map(|c| c.to_string()).collect();
            let left = p.expires.saturating_sub(state::now());
            let half = |key: &str, what: &str| text(what).key(key).font(TextStyle::new(size, 600.0).tracking(size * 0.08)).color(l.ink);
            col().key("code").gap(6.0).items_center()
                .child(row().key("digits").role("img").label(spoken.join(" ")).gap(size * 0.34).child(half("a", a)).child(half("b", b)))
                .child(text(format!("Expires in {}:{:02}", left / 60, left % 60)).key("until").font(parts::BODY).color(if left < 60 { l.amber } else { l.dim }))
        }
        None => col().key("no-code").gap(6.0).items_center()
            .child(text("No code is open").key("what").font(parts::TITLE).color(l.ink))
            .child(text("The last one was used, or it expired.").key("why").font(parts::BODY).color(l.dim).wrap()),
    };
    let new = button(l, "new", "New code", Some(&icons::REFRESH_CW), if open.is_some() { Tone::Plain } else { Tone::Main }).autofocus().on_press(move |s: &mut App| s.tell(None, Ask::Code { anywhere }));
    let code = parts::panel(l, "box").child(col().key("in").w_full().px(12.0).py(26.0).gap(20.0).items_center().child(code.transition(Transition::opacity())).child(new));

    let mut more = Vec::new();
    if !here.addresses.is_empty() && open.is_some() {
        more.push(parts::line(l, "address", None, &here.addresses.join(", "), "Type this if the computer does not find this device", None));
    }
    if open.is_some() {
        more.push(toggle(l, "anywhere", None, "From the internet too", "For a computer outside this network and your VPN", anywhere, move |s, _| {
            s.tell(Some(("anywhere".into(), !anywhere)), Ask::Code { anywhere: !anywhere });
        }));
    }
    let mut out = col().w_full().gap(18.0);
    if !s.now.serving && s.now.trouble.is_some() {
        out = out.child(notice(l, "off", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", "Nobody can pair until it runs again.", vec![]));
    }
    let how = text("Open Plugover on the computer, choose Add sender and type this code.").key("how").font(parts::BODY).color(l.ink).wrap();
    let more = if more.is_empty() { vec![] } else { vec![rows(l, "more", more)] };
    screen(r, top, out.child(how).child(r.halves(1.0, vec![code], more)))
}
