//! Finding a relay on the network and pairing with it.

use super::{App, Sheet, icons, look::{self, Look, Tone, button, dialog, notice, when}};
use crate::{api::{Discovered, Found}, host, hostd::Request};
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use serde_json::Value;

const TITLE: &str = "Add a sender";
const SUBTITLE: &str = "Choose the computer with your USB or Bluetooth devices.";

#[derive(Default)]
pub struct State {
    /// The network was searched at least once since this screen came up.
    looked: bool,
    searching: bool,
    pub found: Option<Vec<Found>>,
    error: Option<String>,
    address: TextEdit,
    /// The typed address is being tried.
    trying: bool,
    /// What is wrong with it.
    refused: Option<String>,
    /// Name and address of the relay being paired.
    pub target: Option<(String, String)>,
    pub code: TextEdit,
    pairing: bool,
    failure: Option<String>,
}

impl App {
    pub fn start_pairing(&mut self) {
        self.pairing = State::default();
        self.open(Sheet::Pair);
        self.discover();
    }

    /// Looks for relays by itself the first time there is nothing else to show.
    pub fn look_for_first(&mut self) {
        if !self.pairing.looked {
            self.discover();
        }
    }

    fn discover(&mut self) {
        if self.pairing.searching {
            return;
        }
        (self.pairing.looked, self.pairing.searching, self.pairing.error) = (true, true, None);
        self.ask::<Discovered>(Request::Discover, |s, answer, _| {
            s.pairing.searching = false;
            match answer {
                Ok(d) => s.pairing.found = Some(d.relays),
                Err(e) => s.pairing.error = Some(e),
            }
        });
    }

    fn choose_relay(&mut self, name: String, address: String, tx: &mut Tx) {
        self.pairing.target = Some((name, address));
        self.pairing.code = TextEdit::default();
        self.pairing.failure = None;
        self.open(Sheet::Code);
        tx.focus_when_shown("code", false);
    }

    /// Asks for a code only once a relay answers at the typed address.
    fn try_address(&mut self) {
        let at = self.pairing.address.text.trim().to_string();
        if at.is_empty() || self.pairing.trying {
            return;
        }
        (self.pairing.trying, self.pairing.refused) = (true, None);
        let (tried, sheets) = (at.clone(), self.sheets.clone());
        self.aside(move || host::check(&tried), move |s, answer, tx| {
            s.pairing.trying = false;
            // Someone who typed on or went elsewhere does not want this one any more.
            if s.pairing.address.text.trim() != at || s.sheets != sheets {
                return;
            }
            match answer {
                Ok(()) => s.choose_relay(at.clone(), at, tx),
                Err(e) => {
                    s.pairing.refused = Some(e);
                    tx.focus("address", false);
                }
            }
        });
    }

    fn pair(&mut self) {
        let code = self.pairing.code.text.clone();
        let Some((name, address)) = self.pairing.target.clone() else { return };
        if self.pairing.pairing || code.len() != 6 {
            return;
        }
        (self.pairing.pairing, self.pairing.failure) = (true, None);
        self.ask::<Value>(Request::Pair { address, code }, move |s, answer, tx| {
            s.pairing.pairing = false;
            match answer {
                Ok(v) => {
                    s.sheets.retain(|x| !matches!(x, Sheet::Pair | Sheet::Code));
                    s.pairing = State::default();
                    s.note(format!("Paired with {}", v["relay"]["name"].as_str().unwrap_or(&name)), None);
                    s.refresh(|_| {});
                }
                Err(e) => {
                    s.pairing.failure = Some(e);
                    s.pairing.code = TextEdit::default();
                    tx.focus("code", false);
                }
            }
        });
    }
}

/// The Devices page before any relay is paired.
pub fn first(s: &App, l: &Look) -> El {
    let dot = |key: &str| el().key(key).size(28.0, 2.0).radius(1.0).fill(l.line);
    let mark = |key: &str, glyph| icon(glyph, 24.0).key(key).color(l.violet);
    row().key("first").w_full().justify_center().pt(24.0).child(
        l.panel("card").w(560.0).padding(32.0).gap(8.0)
            .child(row().key("graphic").w_full().center().gap(14.0).pb(12.0).a11y_hidden()
                .child(mark("relay", &icons::SERVER)).child(dot("a")).child(mark("key", &icons::KEY_ROUND)).child(dot("b")).child(mark("host", &icons::MONITOR)))
            .child(text(TITLE).key("title").font(look::TITLE).color(l.ink))
            .child(text(SUBTITLE).key("subtitle").font(look::BODY).color(l.dim).pb(12.0))
            .child(list(s, l)),
    )
}

fn list(s: &App, l: &Look) -> El {
    let p = &s.pairing;
    let mut out = col().key("pairing").w_full().gap(14.0).child(
        row().key("head").w_full().center_y().justify_between()
            .child(text("On your network").key("title").font(look::HEAD).color(l.ink))
            .child(when(!p.searching, button(l, "again", if p.searching { "Searching…" } else { "Search again" }, Some(&icons::REFRESH_CW), Tone::Plain), |s, _| s.discover())),
    );
    if let Some(e) = &p.error {
        out = out.child(notice(l, "error", e));
    }
    let found = p.found.as_deref().unwrap_or_default();
    if p.found.is_none() && p.error.is_none() {
        out = out.child(row().key("looking").w_full().h(64.0).center().gap(10.0).child(look::spinner(l)).child(text("Looking for senders…").key("text").font(look::BODY).color(l.dim)));
    } else if found.is_empty() && p.error.is_none() {
        out = out.child(text("No senders found. Start Plugover on the other computer or enter its address below.").key("none").font(look::BODY).color(l.dim).wrap());
    } else if !found.is_empty() {
        let rows = found.iter().map(|f| {
            // Without an answering address there is still one to show.
            let shown = f.address.clone().unwrap_or_else(|| f.addresses.join(", "));
            let end = match &f.address {
                _ if f.paired => look::done(l, "paired", "Paired", look::STRONG),
                None => text("Unreachable").key("gone").font(look::SMALL).color(l.dim),
                Some(at) => {
                    let (name, at) = (f.name.clone(), at.clone());
                    button(l, "select", "Select", None, Tone::Main).label(format!("Select {name}")).on_press(move |s: &mut App, tx: &mut Tx| s.choose_relay(name.clone(), at.clone(), tx))
                }
            };
            look::line(l, &f.id, &icons::SERVER, &f.name, &shown, end)
        });
        out = out.child(look::rows(l, l.panel("found"), rows));
    }
    let field = rune_kit::TextInput::new(&p.address)
        .label("Sender address")
        .placeholder("IP address, computer name or Tailscale name")
        .large()
        .width(None)
        .invalid(p.refused.is_some())
        .on_edit(|s: &mut App| &mut s.pairing.address)
        .on_change(|s: &mut App, _: &mut Tx| s.pairing.refused = None)
        .on_submit(|s: &mut App, _: &mut Tx| s.try_address())
        .build(&l.k)
        .key("address")
        .border(1.0, if p.refused.is_some() { l.danger } else { l.edge() });
    out = out.child(text("Connect by address").key("by-address").font(look::STRONG).color(l.ink).pt(6.0)).child(
        row().key("entry").w_full().gap(10.0).center_y()
            .child(el().key("field").grow(1.0).child(field))
            .child(when(!p.trying && !p.address.text.trim().is_empty(), button(l, "go", if p.trying { "Checking…" } else { "Continue" }, None, Tone::Main), |s, _| s.try_address())),
    );
    match &p.refused {
        Some(e) => out.child(text(e.clone()).key("refused").role("alert").font(look::BODY).color(l.danger).wrap()),
        None => out,
    }
}

/// Height of the box of one digit.
const CELL: f32 = 64.0;

pub fn sheet(s: &App, l: &Look, which: &Sheet, layer: &mut Vec<El>) {
    if *which == Sheet::Pair {
        dialog("pair", TITLE, SUBTITLE, 560.0).child(look::inside(list(s, l))).build(&l.k, layer);
        return;
    }
    let p = &s.pairing;
    let Some((name, _)) = &p.target else { return };
    let code = rune_kit::TextInput::new(&p.code)
        .label("Pairing code")
        .placeholder("000000")
        .plain()
        .height(CELL)
        .width(None)
        .invalid(p.failure.is_some())
        .on_edit(|s: &mut App| &mut s.pairing.code)
        .on_change(|s: &mut App, _: &mut Tx| {
            let digits: String = s.pairing.code.text.chars().filter(char::is_ascii_digit).take(6).collect();
            if digits != s.pairing.code.text {
                s.pairing.code = TextEdit::new(digits);
            }
            s.pairing.failure = None;
        })
        .on_submit(|s: &mut App, _: &mut Tx| s.pair())
        .build(&l.k)
        .key("code")
        .absolute(0.0, 0.0)
        // What is drawn at nothing at all cannot be pressed either.
        .opacity(0.01);
    // What is typed goes into a field nobody sees, and shows in a box for each digit.
    let typed: Vec<char> = p.code.text.chars().collect();
    let cells = (0..6).map(|i| {
        let next = i == typed.len() && !p.pairing;
        let edge = if p.failure.is_some() { l.danger } else if next { l.accent } else { l.edge() };
        row().key(format!("digit{i}")).grow(1.0).flex_basis(0.0).h(CELL).center().radius(10.0).fill(l.surface).border(if next { 2.0 } else { 1.0 }, edge)
            .children(typed.get(i).map(|c| text(c.to_string()).key(format!("typed{i}")).font(TextStyle::new(28.0, 600.0)).color(l.ink)))
    });
    let code = el().key("digits").w_full().h(CELL).child(row().key("boxes").w_full().gap(10.0).a11y_hidden().children(cells)).child(code);
    let mut body = col().key("body").w_full().gap(16.0).child(code);
    if let Some(e) = &p.failure {
        body = body.child(notice(l, "failure", e));
    }
    body = body
        .child(text("To get a code, open Plugover on the sender and choose Add receiver. Without a window there, run \u{201c}plugover code\u{201d} as an administrator.").key("how").font(look::BODY).color(l.dim).wrap());
    let foot = row().key("foot").w_full().justify_between().center_y()
        .child(when(!p.pairing, button(l, "back", "Back", Some(&icons::ARROW_LEFT), Tone::Plain), |s, _| s.close()))
        .child(when(!p.pairing && p.code.text.len() == 6, button(l, "pair", if p.pairing { "Pairing…" } else { "Add sender" }, Some(&icons::KEY_ROUND), Tone::Main), |s, _| s.pair()));
    dialog("code-dialog", &format!("Pair with {name}"), "Enter the six-digit code from the sender. It expires in 15 minutes.", 480.0)
        .close_disabled(p.pairing)
        .child(look::inside(body.child(foot)))
        .build(&l.k, layer);
}

impl State {
    #[cfg(any(test, debug_assertions))]
    pub fn sample_refused(&mut self, address: &str) {
        self.address = TextEdit::new(address);
        self.refused = host::check(address).err().map(|e| e.to_string());
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample(&mut self) {
        self.looked = true;
        self.found = Some(vec![
            Found { id: "sim-rig".into(), name: "Sim Rig".into(), paired: true, address: Some("192.168.1.42:7275".into()), addresses: vec![] },
            Found { id: "living-room".into(), name: "Living Room".into(), paired: false, address: Some("192.168.1.64:7275".into()), addresses: vec![] },
        ]);
    }
}
