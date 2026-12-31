//! The computers that may use what is plugged in here, and pairing them.

use super::{App, Page, header, parts::{self, Tone, button, card, heading, link, panel, rows, toggle}};
use crate::{icons, look::Look, relay::local::{Ask, Computer, Here}, state};
use rune::{El, TextStyle, col, el, icon, row, text};

fn uses(here: &Here, c: &Computer) -> Vec<String> {
    here.devices.iter().filter(|d| d.info.lent_to.as_deref() == Some(&c.name)).map(|d| d.info.identity.title.clone()).collect()
}

fn state(here: &Here, c: &Computer) -> String {
    let mut about = vec![if c.online { "Online".to_string() } else { "Offline".into() }];
    let uses = uses(here, c);
    if !uses.is_empty() {
        about.push(format!("Uses {}", uses.join(", ")));
    }
    if c.free_only {
        about.push("Only takes free devices".into());
    }
    about.join(" · ")
}

fn lead(l: &Look, c: &Computer, size: f32) -> El {
    el().key("lead").size(size, size)
        .child(icon(&icons::MONITOR, size).key("icon").color(l.dim))
        .child(el().key("dot").size(10.0, 10.0).radius(5.0).fill(if c.online { l.good } else { l.dim }).absolute(size - 7.0, -3.0))
        .a11y_hidden()
}

pub fn tab(s: &App, l: &Look) -> El {
    let none = s.now.here.as_ref().is_none_or(|h| h.computers.is_empty());
    let add = button(l, "add", "Add receiver", Some(&icons::PLUS), Tone::Main).on_press(|s: &mut App| s.invite());
    let mut out = col().key("receivers").w_full().gap(22.0).child(header(l, "Receivers", "Computers that can use the devices plugged in here", None));
    let Some(here) = &s.now.here else { return out };
    if none {
        return out.child(
            col().key("empty").w_full().py(40.0).gap(10.0).items_center()
                .child(icon(&icons::MONITOR, 42.0).key("icon").color(l.dim).a11y_hidden())
                .child(text("No receiver yet").key("title").font(parts::HEAD).color(l.ink))
                .child(text("Install Plugover on a Windows or Linux computer and pair it with this device.").key("how").font(parts::BODY).color(l.dim).max_w(380.0).align(rune::Align::Center).wrap())
                .child(el().key("space").h(8.0))
                .child(add),
        );
    }
    out = out.child(rows(l, panel(l, "panel"), here.computers.iter().map(|c| {
        let id = c.id.clone();
        link(l, &c.id, Some(lead(l, c, 26.0)), &c.name, &state(here, c), move |s, _| s.open(Page::Receiver { id: id.clone() }))
    })));
    out.child(row().key("add-row").w_full().child(add))
}

pub fn page(s: &App, l: &Look, id: &str) -> (String, El) {
    let found = s.now.here.as_ref().and_then(|h| Some((h, h.computers.iter().find(|c| c.id == id)?)));
    let Some((here, c)) = found else { return ("Receiver".into(), el()) };
    let key = format!("takeover/{id}");
    let free_only = !s.placed(&key, !c.free_only);
    let host = c.id.clone();
    let takeover = toggle(l, "takeover", None, "May take over devices in use", "It can take a device from another computer that uses it", !free_only, move |s, _| {
        s.tell(Some((key.clone(), free_only)), Ask::Takeover { host: host.clone(), allow: free_only });
    });
    let (host, name) = (c.id.clone(), c.name.clone());
    let unpair = button(l, "unpair", "Unpair", Some(&icons::TRASH_2), Tone::Danger).on_press(move |s: &mut App| {
        let host = host.clone();
        s.ask(format!("Unpair {name}?"), "Devices it uses come back at once. It needs a new code to use this one again.", "Unpair", true, move |s| s.tell(None, Ask::Unpair { host: host.clone() }));
    });
    let mut out = col().key("receiver").w_full().gap(22.0).child(
        col().key("top").w_full().pt(8.0).gap(12.0).items_center()
            .child(lead(l, c, 64.0))
            .child(text(state(here, c)).key("state").font(parts::STRONG).color(if c.online { l.good } else { l.ink }).align(rune::Align::Center).wrap()),
    );
    out = out.child(rows(l, panel(l, "rights"), [takeover]));
    let devices: Vec<El> = here.devices.iter().filter(|d| d.shared).map(|d| {
        let (key, id) = (format!("{}/{}", d.info.id, c.id), d.info.id.clone());
        let on = s.placed(&key, !d.not_for.contains(&c.id));
        let (me, host) = (key.clone(), c.id.clone());
        toggle(l, &format!("{key}/{}", d.info.busid), Some(icon(icons::device(d.info.identity.kind, l.dark), 28.0).key("lead").color(l.dim).a11y_hidden()), &d.info.identity.title, "", on, move |s, _| {
            s.tell(Some((me.clone(), !on)), Ask::Share { device: id.clone(), on: !on, host: Some(host.clone()) });
        })
    }).collect();
    if !devices.is_empty() {
        out = out.child(col().key("devices").w_full().gap(10.0).child(heading(l, "title", "What it may use")).child(rows(l, panel(l, "panel"), devices)));
    }
    (c.name.clone(), out.child(row().key("unpair-row").w_full().child(unpair)))
}

/// The code that pairs a computer.
pub fn code(s: &App, l: &Look) -> (String, El) {
    let title = "Add receiver".to_string();
    let Some(here) = &s.now.here else { return (title, el()) };
    let open = here.pairing.as_ref();
    let anywhere = s.placed("anywhere", open.is_some_and(|p| p.anywhere));
    let mut out = col().key("code").w_full().gap(22.0)
        .child(text("Open Plugover on the computer, choose Add sender and type this code.").key("how").font(parts::BODY).color(l.dim).px(6.0).wrap());
    if !s.now.serving && s.now.trouble.is_some() {
        out = out.child(card(l, "off", &icons::CIRCLE_ALERT, l.danger, "Sharing stopped", "Nobody can pair until it runs again.", vec![]));
    }
    let shown = match open {
        Some(p) => {
            let left = p.expires.saturating_sub(state::now());
            // Read out in two halves, and by a screen reader one digit at a time.
            let (a, b) = p.code.split_at(p.code.len() / 2);
            let spoken: Vec<String> = p.code.chars().map(String::from).collect();
            let size = if l.width < 380.0 { 46.0 } else { 56.0 };
            let half = |key: &str, d: &str| text(d).key(key).font(TextStyle::new(size, 620.0).mono().tracking(5.0)).color(l.ink);
            col().key("open").w_full().py(30.0).gap(12.0).items_center()
                .child(row().key("digits").label(spoken.join(" ")).gap(18.0).child(half("a", a)).child(half("b", b)))
                .child(text(format!("Expires in {}:{:02}", left / 60, left % 60)).key("left").font(parts::BODY).color(if left < 60 { l.amber } else { l.dim }))
        }
        None => col().key("closed").w_full().py(34.0).gap(6.0).items_center()
            .child(text("No code is open").key("what").font(parts::HEAD).color(l.ink))
            .child(text("The last one was used, or it expired.").key("why").font(parts::BODY).color(l.dim)),
    };
    out = out.child(panel(l, "box").child(shown));
    out = out.child(row().key("new-row").w_full().justify_center().child(button(l, "new", "New code", Some(&icons::REFRESH_CW), Tone::Plain).autofocus().on_press(move |s: &mut App| s.tell(None, Ask::Code { anywhere }))));
    if open.is_some() && !here.addresses.is_empty() {
        let how = if here.addresses.len() > 1 { "Not on the list there? Type one of these addresses" } else { "Not on the list there? Type this address" };
        out = out.child(
            col().key("addresses").w_full().gap(8.0).items_center().child(text(how).key("how").font(parts::BODY).color(l.dim).align(rune::Align::Center).wrap())
                .children(here.addresses.iter().map(|a| text(a).key(a.as_str()).font(TextStyle::new(21.0, 600.0).mono()).color(l.ink))),
        );
    }
    if open.is_some() {
        out = out.child(rows(l, panel(l, "reach"), [toggle(l, "anywhere", Some(parts::glyph(l, &icons::GLOBE)), "From the internet too", "For a computer outside this network and your VPN", anywhere, move |s, _| {
            s.tell(Some(("anywhere".into(), !anywhere)), Ask::Code { anywhere: !anywhere });
        })]));
    }
    (title, out)
}
