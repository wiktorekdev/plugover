//! What the host tells through the desktop's own notifications, with or without the window open:
//! a battery that runs low, and a device that went away while it was in use.

use crate::{
    api::{DeviceState, Status},
    hostd::Daemon,
    state::Alerts,
};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread,
    time::Duration,
};

const TICK: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
struct Alert {
    title: String,
    body: String,
}

type Slot = (String, String); // (relay id, busid)

/// What the last look saw, and what was told already.
#[derive(Default)]
struct Told {
    low: HashSet<(Slot, String)>,
    drops: HashMap<Slot, u32>,
    /// Devices plugged in here, by name.
    here: HashMap<Slot, String>,
    /// Those that went away together with their relay or their cable.
    away: HashSet<Slot>,
}

impl Told {
    fn news(&mut self, status: &Status, set: &Alerts) -> Vec<Alert> {
        let mut news = Vec::new();
        let gone = |title: &str, now: String| Alert { title: format!("{title} disconnected"), body: now };
        // Where streams are reported, a device that goes away between them is not missed.
        let tell = set.dropouts && (status.session || !status.watching);
        let mut here = HashMap::new();
        for r in &status.relays {
            for d in &r.devices {
                let title = &d.info.identity.title;
                let slot = (r.id.clone(), d.info.busid.clone());
                if let Some(b) = d.info.battery.filter(|_| d.info.identity.blocked.is_none() && d.state != DeviceState::Elsewhere) {
                    let key = (slot.clone(), d.info.id.clone());
                    // A level that wavers around the limit is one warning.
                    if b.charging || b.percent > set.battery_at.saturating_add(5) {
                        self.low.remove(&key);
                    } else if set.battery && b.percent <= set.battery_at && self.low.insert(key) {
                        news.push(Alert { title: "Low battery".into(), body: format!("{title} has {}% left.", b.percent) });
                    }
                }
                let drops = self.drops.insert(slot.clone(), d.history.drops).unwrap_or(0);
                let back = d.state == DeviceState::Here;
                if self.away.contains(&slot) {
                    if back {
                        self.away.remove(&slot);
                        if tell {
                            news.push(Alert { title: format!("{title} is back"), body: format!("It is connected through {} again.", r.name) });
                        }
                    }
                } else if d.history.drops > drops && tell {
                    news.push(gone(title, match (&d.state, d.auto || d.returning) {
                        (DeviceState::Here, _) => "It is back already.".into(),
                        (DeviceState::Elsewhere, _) => "Another computer uses it now.".into(),
                        (DeviceState::Free, true) => "Plugover connects it again as soon as it can.".into(),
                        (DeviceState::Free, false) => "Open Plugover to connect it again.".into(),
                    }));
                }
                if back {
                    here.insert(slot, title.clone());
                }
            }
        }
        for (slot, title) in std::mem::replace(&mut self.here, here) {
            let Some(r) = status.relays.iter().find(|r| r.id == slot.0) else { continue };
            if r.devices.iter().any(|d| d.info.busid == slot.1) || !tell {
                continue;
            }
            news.push(gone(&title, if r.online { format!("It is not plugged into {} any more.", r.name) } else { format!("{} does not answer.", r.name) }));
            self.away.insert(slot);
        }
        news
    }
}

pub fn start(d: Arc<Daemon>) {
    thread::spawn(move || {
        let mut told = Told::default();
        loop {
            thread::sleep(TICK);
            let set = d.alerts();
            if !set.battery && !set.dropouts {
                told = Told::default();
                continue;
            }
            for a in told.news(&d.status(), &set) {
                if let Err(e) = show(&a) {
                    eprintln!("could not notify \"{}\": {e:#}", a.title);
                }
            }
        }
    });
}

/// What an automation was told to say.
#[cfg(any(target_os = "linux", windows))]
pub fn say(title: &str, body: &str) -> Result<()> {
    show(&Alert { title: title.into(), body: body.into() })
}

#[cfg(target_os = "linux")]
fn show(a: &Alert) -> Result<()> {
    const SERVICE: &str = "org.freedesktop.Notifications";
    zbus::block_on(async {
        let hints = HashMap::from([("desktop-entry", zbus::Variant::from("plugover"))]);
        let message = ("Plugover", 0u32, "plugover", a.title.as_str(), a.body.as_str(), Vec::<&str>::new(), hints, -1i32);
        zbus::Connection::session().await?.call_method(Some(SERVICE), "/org/freedesktop/Notifications", Some(SERVICE), "Notify", &message).await?;
        Ok(())
    })
}

/// Windows shows a notification only for an app it knows by its id, which setup registers.
#[cfg(windows)]
fn show(a: &Alert) -> Result<()> {
    crate::setup::notify(&a.title, &a.body)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn show(_: &Alert) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(online: bool, devices: serde_json::Value) -> Status {
        serde_json::from_value(serde_json::json!({
            "host":"PC","version":"0","session":true,"sessions":[],"watching":true,
            "relays":[{"id":"r","name":"Sim Rig","address":"","online":online,"devices":devices,"missing":[]}],
        }))
        .unwrap()
    }

    fn pad(state: &str, percent: u8, charging: bool, drops: u32) -> serde_json::Value {
        serde_json::json!([{
            "title":"DualSense","name":"DualSense","maker":"Sony","blocked":null,"lent_to":null,"kind":"gamepad","source":"catalog","id":"054c:0ce6","busid":"1-1","state":state,"auto":true,
            "battery":{"percent":percent,"charging":charging},"history":{"drops":drops,"last_drop":null,"last_error":null,"last_error_at":null},
        }])
    }

    fn said(told: &mut Told, online: bool, devices: serde_json::Value) -> Vec<String> {
        told.news(&status(online, devices), &Alerts::default()).into_iter().map(|a| format!("{}: {}", a.title, a.body)).collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "shows a notification on this desktop"]
    fn the_desktop_takes_a_notification() {
        show(&Alert { title: "Low battery".into(), body: "This is only a test of Plugover's notifications.".into() }).unwrap();
    }

    #[test]
    fn a_low_battery_is_told_once_until_it_was_charged() {
        let mut t = Told::default();
        assert!(said(&mut t, true, pad("here", 16, false, 0)).is_empty());
        assert_eq!(said(&mut t, true, pad("here", 15, false, 0)), ["Low battery: DualSense has 15% left."]);
        for percent in [16, 14, 20, 15] {
            assert!(said(&mut t, true, pad("here", percent, false, 0)).is_empty());
        }
        assert!(said(&mut t, true, pad("here", 15, true, 0)).is_empty());
        assert_eq!(said(&mut t, true, pad("here", 15, false, 0)).len(), 1);
        assert!(said(&mut t, true, pad("elsewhere", 5, false, 0)).is_empty());
    }

    #[test]
    fn a_device_that_drops_out_is_told_with_what_happens_next() {
        let mut t = Told::default();
        assert!(said(&mut t, true, pad("here", 90, false, 0)).is_empty());
        assert_eq!(said(&mut t, true, pad("here", 90, false, 1)), ["DualSense disconnected: It is back already."]);
        assert_eq!(said(&mut t, true, pad("free", 90, false, 2)), ["DualSense disconnected: Plugover connects it again as soon as it can."]);
        assert!(said(&mut t, true, pad("here", 90, false, 2)).is_empty());
        // Given back on purpose.
        assert!(said(&mut t, true, pad("free", 90, false, 2)).is_empty());
        said(&mut t, true, pad("here", 90, false, 2));
        assert_eq!(said(&mut t, false, serde_json::json!([])), ["DualSense disconnected: Sim Rig does not answer."]);
        assert!(said(&mut t, false, serde_json::json!([])).is_empty());
        assert!(said(&mut t, true, pad("free", 90, false, 3)).is_empty());
        assert_eq!(said(&mut t, true, pad("here", 90, false, 3)), ["DualSense is back: It is connected through Sim Rig again."]);
        assert_eq!(said(&mut t, true, serde_json::json!([])), ["DualSense disconnected: It is not plugged into Sim Rig any more."]);
    }

    #[test]
    fn nothing_is_told_between_streams_or_when_turned_off() {
        let mut t = Told::default();
        let quiet = Alerts { battery: false, dropouts: false, ..Default::default() };
        t.news(&status(true, pad("here", 90, false, 0)), &quiet);
        assert!(t.news(&status(true, pad("free", 5, false, 1)), &quiet).is_empty());
        let mut calm = status(true, pad("here", 90, false, 2));
        calm.session = false;
        assert!(t.news(&calm, &Alerts::default()).is_empty());
        // Nobody streams here: a device can be in use at any time.
        let mut plain = status(true, pad("here", 90, false, 3));
        (plain.session, plain.watching) = (false, false);
        assert_eq!(t.news(&plain, &Alerts::default()).len(), 1);
    }
}
