//! A made-up relay for looking at every screen without one (`--snap`, `--scene`) and for tests.

use super::{App, Page, Sheet};
use crate::{api::{InputNode, Status}, catalog::Kind};
use serde_json::{Value, json};

pub const RELAY: &str = "sim-rig";
const PAD: &str = "bt-021020304050";
pub const PAD_ROW: &str = "sim-rig/bt-021020304050/054c:0ce6";

type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[
    ("devices", devices),
    ("graphs", |s| {
        devices(s);
        s.prefs.graphs = true;
    }),
    ("sharing", |s| {
        devices(s);
        let relay = &mut s.status.as_mut().unwrap().relays[0];
        relay.free_only = true;
        relay.devices[0].naming.as_mut().unwrap().serial = Some("G29-A".into());
        relay.devices[1].info.identity.blocked = Some("not shared with this computer".into());
        s.show_details("sim-rig/1-1/046d:c24f");
    }),
    ("details", |s| {
        devices(s);
        s.show_details(PAD_ROW);
    }),
    // Someone who does not stream games.
    ("sunshine", |s| {
        devices(s);
        s.status.as_mut().unwrap().sessions = vec!["Sunshine".into()];
        s.stream.0 = true;
    }),
    ("waiting", |s| {
        devices(s);
        let status = s.status.as_mut().unwrap();
        (status.session, status.sessions) = (false, Vec::new());
    }),
    ("no-streams", |s| {
        devices(s);
        s.show_details("sim-rig/1-1/046d:c24f");
        let status = s.status.as_mut().unwrap();
        (status.session, status.watching) = (false, false);
        status.sessions.clear();
    }),
    ("automations", |s| {
        devices(s);
        super::automations::sample::fill(s);
    }),
    ("automations-busy", |s| {
        devices(s);
        super::automations::sample::busy(s);
    }),
    ("automations-drag", |s| {
        devices(s);
        super::automations::sample::fill(s);
        super::automations::sample::drag(s);
    }),
    ("automations-drop", |s| {
        devices(s);
        super::automations::sample::fill(s);
        super::automations::sample::drop(s);
    }),
    ("automations-game", |s| {
        scene(s, "automations");
        super::automations::sample::open(s, 1, None, false);
    }),
    ("automations-device", |s| {
        scene(s, "automations");
        super::automations::sample::open(s, 4, None, false);
    }),
    ("automations-question", |s| {
        scene(s, "automations");
        super::automations::sample::open(s, 2, Some(vec![0]), true);
    }),
    ("automations-script", |s| {
        scene(s, "automations");
        super::automations::sample::script(s);
    }),
    ("automations-notify", |s| {
        scene(s, "automations");
        super::automations::sample::open(s, 4, Some(vec![1]), false);
    }),
    ("automations-until", |s| {
        scene(s, "automations");
        super::automations::sample::until(s);
    }),
    ("automations-ask", |s| {
        scene(s, "automations");
        super::automations::sample::ask_script(s);
    }),
    ("automations-undo", |s| {
        scene(s, "automations");
        super::automations::sample::undo(s);
    }),
    ("automations-time", |s| {
        scene(s, "automations");
        super::automations::sample::open(s, 3, None, false);
    }),
    ("automations-empty", |s| {
        scene(s, "automations");
        s.automations = Default::default();
        super::automations::sample::empty(s);
    }),
    ("offline", |s| {
        devices(s);
        let r = &mut s.status.as_mut().unwrap().relays[0];
        (r.online, r.error, r.latency) = (false, Some("connection refused".into()), None);
        (r.trouble, r.gone_since) = (Some(crate::api::Trouble::NotRunning), Some(crate::state::now() - 1500));
        r.devices.clear();
    }),
    ("other-version", |s| {
        scene(s, "offline");
        s.status.as_mut().unwrap().relays[0].hung_up = true;
    }),
    ("asleep", |s| {
        scene(s, "offline");
        s.status.as_mut().unwrap().relays[0].wake = Some(crate::api::Wake::Ready);
    }),
    ("waking", |s| {
        scene(s, "offline");
        s.status.as_mut().unwrap().relays[0].wake = Some(crate::api::Wake::Waking);
    }),
    ("offline-silent", |s| {
        scene(s, "offline");
        s.status.as_mut().unwrap().relays[0].trouble = Some(crate::api::Trouble::Silent);
    }),
    ("update-older", |s| {
        scene(s, "other-version");
        let id = s.status.as_ref().unwrap().relays[0].id.clone();
        s.updates.entry(Some(id.clone())).or_default().sample_older();
        s.open(Sheet::Relay { id });
    }),
    ("first", |s| {
        devices(s);
        s.status.as_mut().unwrap().relays.clear();
        s.pairing.sample();
    }),
    ("pair", |s| {
        devices(s);
        s.pairing.sample();
        s.open(Sheet::Pair);
    }),
    ("bad-address", |s| {
        scene(s, "pair");
        s.pairing.sample_refused("32");
    }),
    ("code", |s| {
        devices(s);
        s.pairing.target = Some(("Living Room".into(), "192.168.1.64:7275".into()));
        s.open(Sheet::Code);
    }),
    ("bluetooth", |s| {
        devices(s);
        let d = |name: &str, n: u8, icon: &str, paired: bool, connected: bool, rssi: i16| json!({"name":name,"address":format!("02:10:20:30:40:{n}"),"icon":icon,"paired":paired,"connected":connected,"rssi":rssi,"reconnect":paired.then_some(connected)});
        let nearby = json!([d("DualSense Wireless Controller", 50, "input-gaming", true, true, -48), d("Keychron K2", 51, "input-keyboard", true, false, -70), d("8BitDo Pro 2", 52, "input-gaming", false, false, -65)]);
        s.bluetooth.sample(RELAY, serde_json::from_value(nearby).unwrap());
        s.open(Sheet::Bluetooth { relay: RELAY.into() });
    }),
    ("no-adapter", |s| {
        devices(s);
        s.bluetooth.sample_without(RELAY, crate::bluetooth::NO_ADAPTER);
        s.open(Sheet::Bluetooth { relay: RELAY.into() });
    }),
    ("no-bluez", |s| {
        devices(s);
        s.bluetooth.sample_without(RELAY, crate::bluetooth::NO_SERVICE);
        s.open(Sheet::Bluetooth { relay: RELAY.into() });
    }),
    ("relay", |s| {
        devices(s);
        s.updates.entry(Some(RELAY.into())).or_default().sample();
        s.open(Sheet::Relay { id: RELAY.into() });
    }),
    ("relay-not-ours", |s| {
        devices(s);
        s.status.as_mut().unwrap().relays[0].no_manage = true;
        s.updates.entry(Some(RELAY.into())).or_default().sample();
        s.open(Sheet::Relay { id: RELAY.into() });
    }),
    ("computer-rights", |s| {
        relay_here(s);
        let laptop = &mut s.sharing.here.as_mut().unwrap().computers[1];
        laptop.no_manage = true;
        let key = format!("computer/{}", laptop.id);
        s.sharing.open.insert(key);
    }),
    ("drive", |s| {
        devices(s);
        let d = &mut s.status.as_mut().unwrap().relays[0].devices[5];
        (d.state, d.info.risk, d.info.identity.blocked) = (crate::api::DeviceState::Here, Some(crate::catalog::Risk::Storage), None);
        s.careful(Some(super::devices::PULLED), "Return SanDisk Ultra?".into(), "Return", |_| {});
    }),
    ("relay-here", relay_here),
    ("relay-details", |s| {
        relay_here(s);
        s.sharing.open.insert("bt-021020304050/054c:0ce6".into());
    }),
    ("relay-code", |s| {
        relay_here(s);
        s.sharing.sample_code();
        s.open(Sheet::Invite);
    }),
    ("relay-tailscale", |s| {
        relay_here(s);
        s.sharing.sample_code();
        s.sharing.here.as_mut().unwrap().tailscale_shut = true;
        s.open(Sheet::Invite);
    }),
    ("relay-locked", |s| (s.roles, s.page) = ((false, true), Page::Sharing)),
    ("relay-settings", |s| {
        relay_here(s);
        s.page = Page::Settings;
        s.updates.entry(None).or_default().sample();
    }),
    ("both", |s| {
        devices(s);
        s.roles = (true, true);
        s.sharing.sample();
        s.sharing.here.as_mut().unwrap().computers.clear();
        s.page = Page::Sharing;
        s.stream.0 = true;
    }),
    ("menu", |s| {
        devices(s);
        s.menu = Some(format!("relay-menu-{RELAY}"));
    }),
    ("forget", |s| {
        devices(s);
        s.open(Sheet::Forget { id: RELAY.into() });
    }),
    ("pad", |s| pad(s, false)),
    ("circles", |s| pad(s, true)),
    ("wheel", |s| {
        devices(s);
        let axes = json!([{"code":0,"value":9000,"min":-32768,"max":32767},{"code":1,"value":255,"min":0,"max":255},{"code":2,"value":55,"min":0,"max":255},{"code":5,"value":215,"min":0,"max":255}]);
        s.controls.sample(node(axes, (0x120..0x134).collect(), vec![0x122], "constant"), false);
        s.controls.sample_rate();
        s.open(Sheet::Controls { relay: RELAY.into(), busid: "1-1".into() });
    }),
    ("settings", |s| {
        devices(s);
        s.page = Page::Settings;
        s.settings.sample();
        s.updates.entry(None).or_default().sample();
    }),
    ("settings-checking", |s| {
        scene(s, "settings");
        s.updates.entry(None).or_default().sample_checking(false);
        s.settings.sample_rescanning();
    }),
    ("senders-older", |s| {
        scene(s, "settings");
        s.updates.clear();
        more_senders(s);
    }),
    ("senders-updating", |s| {
        scene(s, "senders-older");
        for (id, stage) in [(RELAY, "downloading"), ("aa02", "checking")] {
            s.updates.entry(Some(id.into())).or_default().sample_along(stage);
        }
    }),
    ("sender-updating", |s| {
        scene(s, "other-version");
        s.updates.entry(Some(RELAY.into())).or_default().sample_along("installing");
    }),
    ("update-here", |s| {
        scene(s, "settings");
        more_senders(s);
        s.open(Sheet::Change { relay: None, name: "Desktop PC".into(), version: "9.0.0".into() });
    }),
    ("settings-updating", |s| {
        scene(s, "settings");
        s.updates.entry(None).or_default().sample_checking(true);
    }),
    ("roles", |s| {
        devices(s);
        s.page = Page::Settings;
        s.settings.sample();
        s.open(Sheet::Roles { to: (true, true) });
    }),
    ("report", |s| {
        devices(s);
        s.page = Page::Settings;
        s.settings.sample();
        s.open(Sheet::Report);
    }),
    ("notes", |s| {
        devices(s);
        s.note("Paired with Living Room", None);
        s.problem("That did not work", "the sender refused: Desktop PC has 1-1");
    }),
    ("charging", |s| {
        devices(s);
        let devices = &mut s.status.as_mut().unwrap().relays[0].devices;
        for (at, percent) in [(2, 55), (4, 9)] {
            devices[at].info.battery = Some(crate::proto::Battery { percent, charging: true });
        }
    }),
    ("note", |s| {
        devices(s);
        s.note("Paired with Living Room", None);
    }),
    // The pictures in the docs, which scripts/pictures.sh makes.
    ("docs-devices", plain),
    ("docs-pair", |s| {
        plain(s);
        s.pairing.sample();
        s.open(Sheet::Pair);
    }),
    ("docs-code", |s| {
        s.prefs.round_corners = false;
        relay_here(s);
        s.sharing.sample_code();
        s.open(Sheet::Invite);
    }),
    ("docs-sharing", |s| {
        s.prefs.round_corners = false;
        relay_here(s);
    }),
    ("docs-test", |s| {
        pad(s, true);
        calm(s);
    }),
    ("docs-automations", |s| {
        plain(s);
        super::automations::sample::fill(s);
    }),
    ("down", |s| s.down = Some("the receiver daemon is not running".into())),
];

pub fn scene(s: &mut App, name: &str) {
    SCENES.iter().find(|(n, _)| *n == name).unwrap().1(s);
}

fn relay_here(s: &mut App) {
    (s.roles, s.page) = ((false, true), Page::Sharing);
    s.sharing.sample();
}

fn devices(s: &mut App) {
    s.status = Some(status());
    s.network.fill(RELAY);
    let pad = s.status.as_ref().unwrap().relays[0].devices[2].clone();
    s.battery.fill(RELAY, &pad);
}

/// As most people have it: nothing streams and nothing went wrong.
fn plain(s: &mut App) {
    devices(s);
    calm(s);
}

fn calm(s: &mut App) {
    s.prefs.round_corners = false;
    let status = s.status.as_mut().unwrap();
    (status.session, status.watching, status.automations) = (false, false, Some(Vec::new()));
    status.sessions.clear();
    status.relays[0].devices.iter_mut().for_each(|d| d.error = None);
    status.relays[0].missing.clear();
}

fn pad(s: &mut App, circles: bool) {
    devices(s);
    let axes = json!([
        {"code":0,"value":190,"min":0,"max":255},{"code":1,"value":60,"min":0,"max":255},{"code":2,"value":130,"min":0,"max":255},
        {"code":3,"value":128,"min":0,"max":255},{"code":4,"value":128,"min":0,"max":255},{"code":5,"value":0,"min":0,"max":255},
        {"code":16,"value":1,"min":-1,"max":1},{"code":17,"value":0,"min":-1,"max":1}
    ]);
    s.controls.sample(node(axes, vec![0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x138, 0x139, 0x13a, 0x13b, 0x13c, 0x13d, 0x13e], vec![0x130, 0x136], "rumble"), circles);
    s.open(Sheet::Controls { relay: RELAY.into(), busid: PAD.into() });
}

/// Two senders that run an older version.
fn more_senders(s: &mut App) {
    let relays = &mut s.status.as_mut().unwrap().relays;
    relays.push(serde_json::from_value(json!({"id":"aa02","name":"Living room Pi","address":"192.168.1.50:7275","online":true,"devices":[]})).unwrap());
    for r in relays {
        r.version = Some("0.21.0".into());
    }
}

fn node(axes: Value, buttons: Vec<u16>, pressed: Vec<u16>, feedback: &str) -> InputNode {
    serde_json::from_value(json!({"name":"Sample","axes":axes,"buttons":buttons,"pressed":pressed,"feedback":feedback})).unwrap()
}

pub fn status() -> Status {
    let device = |title: &str, kind: Kind, id: &str, busid: &str, here: bool, extra: Value| {
        let kind = format!("{kind:?}").to_lowercase();
        let mut d = json!({
            "title":title,"name":title,"maker":title.split(' ').next(),"kind":kind,"source":"catalog","blocked":null,
            "id":id,"busid":busid,"state":if here { "here" } else { "free" },"auto":here,
            "lent_to":here.then_some("Desktop PC"),
            "naming":{"model_title":title,"model_name":null,"model_kind":null,"instance_name":null,"serial":null}
        });
        d.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
        d
    };
    let devices = [
        device("Logitech G29 Driving Force", Kind::Wheel, "046d:c24f", "1-1", true, json!({})),
        device("Thrustmaster T-LCM", Kind::Pedals, "044f:b371", "1-2", true, json!({})),
        device("DualSense Wireless Controller", Kind::Gamepad, "054c:0ce6", PAD, true, json!({"auto":false,"battery":{"percent":78,"charging":false},"pad":"playstation"})),
        device("HyperX Cloud II", Kind::Audio, "0951:16a4", "1-4", false, json!({"state":"elsewhere","lent_to":"Laptop"})),
        device("Logitech MX Keys", Kind::Keyboard, "046d:b35b", "1-5", false, json!({"battery":{"percent":9,"charging":false},"error":"the sender refused"})),
        device("SanDisk Ultra", Kind::Other, "0781:5581", "1-6", false, json!({"blocked":"not shared by the sender"})),
        device("USB Hub", Kind::Other, "2109:2817", "1-7", false, json!({"blocked":"USB hub"})),
    ];
    serde_json::from_value(json!({
        "host":"Desktop PC","version":crate::proto::VERSION,"session":true,"sessions":["punktfunk"],"watching":true,"bluetooth":true,"screens":true,"tests":true,
        "relays":[{
            "id":RELAY,"name":"Sim Rig","address":"192.168.1.42:7275","online":true,"version":crate::proto::VERSION,"bluetooth":true,
            "latency":{"average":1.4,"jitter":0.3,"slowest":1.6},"devices":devices,
            "missing":[{"id":"044f:b66e","title":"Thrustmaster T300RS","kind":"wheel","port":"1-3"}]
        }]
    }))
    .expect("the sample is a valid status")
}
