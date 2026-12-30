//! Made-up automations for pictures and tests.

use super::{App, Page, Pop, What};
use crate::automations::Automation;
use serde_json::{Value, json};

fn device(id: &str, title: &str, kind: &str) -> Value {
    json!({"relay": crate::window::sample::RELAY, "device": id, "title": title, "kind": kind})
}

pub fn fill(s: &mut App) {
    let wheel = || device("046d:c24f", "Logitech G29 Driving Force", "wheel");
    let pad = || device("054c:0ce6", "DualSense Wireless Controller", "gamepad");
    let hub = json!({"id": "menu:simhub.desktop", "name": "SimHub"});
    let list: Vec<Automation> = serde_json::from_value(json!([
        {"id": 1, "on": true, "at": [16, 16], "back": 0, "when": {"is": "running", "game": true, "program": {"id": "steam:1849250", "name": "EA SPORTS WRC"}}, "steps": [
            {"do": "connect", "device": wheel()},
            {"do": "connect", "device": device("044f:b371", "Thrustmaster T-LCM", "pedals")},
            {"do": "open", "program": hub},
            {"do": "wait", "seconds": 5},
            {"do": "script", "path": "/home/me/fans.sh", "args": "--fast \"{program}\""}
        ]},
        {"id": 2, "on": true, "at": [324, 16], "back": 120, "when": {"is": "plugged", "device": pad()}, "steps": [
            {"do": "if", "when": {"is": "charging", "device": pad()}, "then": [{"do": "notify", "text": "Charging"}], "else": [{"do": "connect", "device": pad()}, {"do": "volume", "percent": 30}]}
        ]},
        {"id": 3, "on": false, "at": [16, 330], "when": {"is": "shortcut", "keys": "ctrl+alt+d"}, "steps": [{"do": "connect", "device": device("046d:b35b", "Logitech MX Keys", "keyboard")}]},
        {"id": 4, "on": true, "at": [324, 372], "when": {"is": "battery", "device": "any", "under": 15}, "steps": [{"do": "disconnect", "device": "same"}, {"do": "notify", "text": "Charge me!"}]}
    ]))
    .expect("the sample is valid");
    (s.automations.list, s.automations.loaded) = (list, true);
    s.page = Page::Automations;
    let status = s.status.as_mut().expect("the devices come first");
    status.automations = Some(serde_json::from_value(json!([{"id": 1, "running": false}, {"id": 2, "running": false}, {"id": 3, "running": false}, {"id": 4, "running": false}])).expect("valid"));
    let c = &mut s.automations.choose;
    let choice = |id: &str, name: &str, from| super::choose::Choice { program: crate::automations::Program { id: id.into(), name: name.into() }, from };
    c.listed = true;
    c.speakers = [("hdmi", "Screen"), ("usb", "USB Headphones")].map(|(id, name)| crate::automations::Named { id: id.into(), name: name.into() }).into();
    c.games = vec![choice("steam:1849250", "EA SPORTS WRC", "Steam"), choice("heroic:x", "Euro Truck Simulator 2", "Heroic"), choice("menu:x", "SuperTuxKart", "Applications menu")];
    c.apps = vec![choice("menu:discord.desktop", "Discord", ""), choice("menu:obs.desktop", "OBS Studio", ""), choice("menu:simhub.desktop", "SimHub", "")];
}

/// The second card runs, and something did not work.
pub fn busy(s: &mut App) {
    fill(s);
    s.status.as_mut().unwrap().automations = Some(serde_json::from_value(json!([
        {"id": 2, "running": true, "step": [0, 1, 1]},
        {"id": 1, "running": false, "problems": [[[1], "Laptop uses Thrustmaster T-LCM now"]]},
        {"id": 3, "running": false}, {"id": 4, "running": false}
    ])).expect("valid"));
}

pub fn open(s: &mut App, id: u32, place: Option<Vec<usize>>, question: bool) {
    s.open_value(Pop { id, place, ask: 0, what: if question { What::Question } else { What::Value } });
}

pub fn drag(s: &mut App) {
    let step = s.automations.list[0].steps.remove(2);
    s.automations.moving = Some(super::Moving { load: super::Load::Step(step), fresh: false, before: Vec::new(), grip: super::GRIP, at: [600.0, 330.0], to: Some((2, vec![0, 1, 1])) });
}

pub fn ask_script(s: &mut App) {
    if let Some(ask) = s.automations.list[1].steps[0].ask_mut() {
        ask.when = crate::automations::When::Script(crate::automations::Script { path: "/home/me/tv-on.sh".into(), args: String::new() });
    }
    open(s, 2, Some(vec![0]), false);
}

pub fn script(s: &mut App) {
    if let crate::automations::Step::Script { then, .. } = &mut s.automations.list[0].steps[4] {
        *then = Some(crate::automations::Script { path: "/home/me/fans.sh".into(), args: "--quiet".into() });
    }
    open(s, 1, Some(vec![4]), false);
}

/// A step that waits for one of two things.
pub fn until(s: &mut App) {
    let steps: Vec<crate::automations::Step> = serde_json::from_value(json!([
        {"do": "until", "limit": 300, "any": true, "when": {"is": "plugged", "device": device("046d:c24f", "Logitech G29 Driving Force", "wheel")}, "also": [{"is": "time", "from": 1200, "to": 1380, "days": [true, true, true, true, true, true, true]}]},
        {"do": "if", "when": {"is": "running", "program": {"id": "x", "name": "SimHub"}}, "also": [{"is": "unplugged", "device": device("054c:0ce6", "DualSense Wireless Controller", "gamepad")}], "then": [{"do": "volume", "percent": 30}]}
    ])).expect("valid");
    s.automations.list[0].steps.truncate(1);
    s.automations.list[0].steps.extend(steps);
    s.open_value(Pop { id: 1, place: Some(vec![1]), ask: 0, what: What::Value });
}

pub fn undo(s: &mut App) {
    s.open_value(Pop { id: 1, place: None, ask: 0, what: What::Back });
}

/// A whole card on its way to be deleted.
pub fn drop(s: &mut App) {
    s.automations.view = [168.0, 54.0, 872.0, 646.0];
    s.automations.moving = Some(super::Moving { load: super::Load::Card(1), fresh: false, before: Vec::new(), grip: [150.0, 26.0], at: [120.0, 330.0], to: None });
}

pub fn empty(s: &mut App) {
    s.automations.loaded = true;
}

/// A card about a sender, choosing where its sound goes.
pub fn sender(s: &mut App) {
    let steps: Vec<crate::automations::Step> = serde_json::from_value(json!([{"do": "output"}, {"do": "volume", "percent": 40}])).expect("valid");
    let first = &mut s.automations.list[0];
    first.when = Some(crate::automations::When::Online { sender: Some(crate::automations::Named { id: crate::window::sample::RELAY.into(), name: "Sim Rig".into() }) });
    first.steps = steps;
    open(s, 1, Some(vec![0]), false);
}
