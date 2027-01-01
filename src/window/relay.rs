//! One relay: what it is, its name here, its updates, and letting go of it.

use super::{App, Sheet, icons, look::{self, Look, Tone, button, choice, dialog, fact, fact_el, input, quiet, when}, updates};
use crate::{api::RelayStatus, hostd::Request};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Menu, MenuItem};

#[derive(Default)]
pub struct State {
    name: TextEdit,
}

impl App {
    pub fn manage_sender(&mut self, id: &str) {
        self.open(Sheet::Relay { id: id.into() });
        // One that runs an older Plugover answers this much.
        if self.relay(id).is_some_and(|r| r.online || r.hung_up) {
            self.look_up(Some(id.into()));
        }
    }
}

pub fn menu(s: &App, l: &Look, r: &RelayStatus, layer: &mut Vec<El>) -> El {
    let id = format!("relay-menu-{}", r.id);
    let (toggle, manage, rename, forget, name) = (id.clone(), r.id.clone(), r.id.clone(), r.id.clone(), r.name.clone());
    Menu::new(id.clone())
        .label(format!("Options for {}", r.name))
        .trigger(quiet(l, "options", &format!("Options for {}", r.name), &icons::ELLIPSIS))
        .open(s.menu.as_ref() == Some(&id))
        .on_toggle(move |s: &mut App| s.menu = if s.menu.as_ref() == Some(&toggle) { None } else { Some(toggle.clone()) })
        .on_close(|s: &mut App| s.menu = None)
        .item(MenuItem::new("Manage sender").icon(&icons::SERVER).on_select(move |s: &mut App| {
            s.manage_sender(&manage);
        }))
        .item(MenuItem::new("Rename").icon(&icons::PENCIL).on_select_tx(move |s: &mut App, tx: &mut Tx| {
            s.relay.name = TextEdit::new(name.clone());
            s.open(Sheet::Rename { id: rename.clone() });
            tx.focus_when_shown("relay-name", false);
        }))
        .separator()
        .item(MenuItem::new(format!("Forget {}", r.name)).icon(&icons::TRASH_2).danger(true).on_select(move |s: &mut App| s.open(Sheet::Forget { id: forget.clone() })))
        .build(&l.k, layer)
}

pub fn sheet(s: &App, l: &Look, id: &str, layer: &mut Vec<El>) {
    let Some(r) = s.relay(id) else { return };
    let mut over = Vec::new();
    let key = Some(r.id.clone());
    let state = s.updates.get(&key);
    let mut facts = col().key("facts").w_full().gap(10.0)
        .child(fact(l, "Sender ID", r.id.clone()))
        .child(fact(l, "Connection", if r.online { "Online · Encrypted" } else { "Offline" }));
    if let Some(e) = r.error.as_ref().filter(|_| !r.online && !r.hung_up) {
        facts = facts.child(fact(l, "Problem", e.clone()));
    }
    if let Some(i) = state.and_then(|u| u.info.as_ref()) {
        let up = i.uptime;
        facts = facts
            .child(fact(l, "System", format!("{} · {} {}", i.hostname, i.platform, i.arch)))
            .child(fact(l, "Service uptime", format!("{}h {}m", up / 3600, up / 60 % 60)))
            .child(fact(l, "Paired receivers", i.hosts.to_string()))
            .child(fact(l, "Listening port", i.port.to_string()));
        if let Some(now) = i.reconnect_seconds.filter(|_| r.online && !r.no_manage) {
            let times: Vec<(String, String)> = [15, 30, 60, 120].iter().map(|t| (t.to_string(), format!("Every {t} s"))).collect();
            let options: Vec<(&str, &str)> = times.iter().map(|(v, n)| (v.as_str(), n.as_str())).collect();
            let id = r.id.clone();
            facts = facts.child(fact_el(l, "Bluetooth retry", choice(s, l, "bt-retry", "Bluetooth retry interval", &options, &now.to_string(), 160.0, &mut over, move |s, v, _| {
                if let Ok(seconds) = v.parse() {
                    s.set_retry(&id, seconds);
                }
            })));
        }
    }
    // Hubs are left out: they never leave, and nobody looks for them.
    let kept: Vec<String> = r.devices.iter().filter(|d| !d.available_or_connected()).filter_map(|d| {
        let i = &d.info.identity;
        i.blocked.as_ref().filter(|why| *why != "USB hub").map(|why| format!("{} ({why})", i.title))
    }).collect();
    if !kept.is_empty() {
        facts = facts.child(fact(l, "Stays there", kept.join(", ")));
    }
    let end = if r.no_manage {
        text(format!("Plugover {}. This computer may not manage {}. Turn that on in Plugover there, under Paired receivers.", r.version.as_deref().unwrap_or_default(), r.name)).key("how").font(look::SMALL).color(l.dim).wrap()
    } else if r.online || state.is_some_and(|u| u.running() || r.hung_up && u.info.is_some()) {
        let theirs = state.and_then(|u| u.info.as_ref()).map(|i| i.current.as_str());
        let ours = s.status.as_ref().map(|s| s.version.as_str()).filter(|v| r.hung_up && theirs.is_some_and(|t| crate::setup::newer(v, t)));
        l.panel("updates").child(updates::panel(s, l, key, &r.name, r.version.as_deref(), ours))
    } else {
        let how = match state {
            _ if r.pairing_required => "Pair it again with Add sender to manage it.",
            _ if !r.hung_up => "Check that it is on, that Plugover runs on it and that its firewall allows TCP 7275 from this computer. On an Android device, open Plugover and turn sharing on. Running plugover doctor on either computer says what is wrong.",
            Some(u) if u.waits() => "Asking which Plugover runs there…",
            _ => "It does not say which Plugover runs there. Update it on that computer, in Settings or with plugover update.",
        };
        text(how).key("how").font(look::SMALL).color(l.dim).wrap()
    };
    dialog("relay-dialog", &r.name, &r.address, 560.0).child(look::inside(col().key("body").w_full().gap(20.0).child(facts).child(end))).build(&l.k, layer);
    layer.extend(over);
}

pub fn rename(s: &App, l: &Look, id: &str, layer: &mut Vec<El>) {
    let Some(r) = s.relay(id) else { return };
    let typed = s.relay.name.text.trim().to_string();
    let ready = !typed.is_empty() && typed != r.name;
    let id = r.id.clone();
    let save = move |s: &mut App, _: &mut Tx| {
        let name = s.relay.name.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        s.close();
        s.act(format!("rename/{id}"), "Renaming…", Request::RenameRelay { relay: id.clone(), name: name.clone() }, Some(format!("Renamed to {name}")));
    };
    let body = row().key("rename").w_full().gap(10.0).center_y()
        .child(el().key("field").grow(1.0).child(input(l, "relay-name", "Sender name", "Sender name", &s.relay.name, None, |s| &mut s.relay.name, save.clone())))
        .child(when(ready, button(l, "save", "Rename", None, Tone::Main), save));
    dialog("rename-dialog", "Rename sender", "Display name on this receiver", 440.0).child(look::inside(body)).build(&l.k, layer);
}

pub fn forget(s: &App, l: &Look, id: &str, layer: &mut Vec<El>) {
    let Some(r) = s.relay(id) else { return };
    let (relay, name) = (r.id.clone(), r.name.clone());
    look::ask(
        l,
        "forget-dialog",
        &format!("Forget {name}?"),
        "Connected devices will return to the sender. Their names and connection rules on this receiver will be removed.",
        "Forget",
        Tone::Danger,
        layer,
        move |s, _| s.act(format!("forget/{relay}"), "Removing…", Request::Forget { relay: relay.clone() }, Some(format!("Removed {name}"))),
    );
}
