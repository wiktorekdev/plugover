//! Updating Plugover, here and on relays.

use super::{App, Sheet, icons, look::{self, Look, Tone, button, notice}};
use crate::{api::Status, relay::local::Ask};
use rune::{El, Tx, col, el, icon, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const STAGES: [(&str, &str); 5] =
    [("checking", "Checking release"), ("downloading", "Downloading"), ("verifying", "Verifying signature"), ("installing", "Installing"), ("restarting", "Restarting service")];
const POLL: Duration = Duration::from_millis(1150);
/// Longer than an update may take, so silence after this means it went wrong.
const PATIENCE: Duration = Duration::from_secs(760);

fn late((_, since): &(String, Instant)) -> bool {
    since.elapsed() >= PATIENCE
}

/// What an installed Plugover says about itself; a relay also says the rest.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub current: String,
    latest: Option<String>,
    available: Option<bool>,
    packaged: bool,
    installable: bool,
    stage: String,
    failure: Option<String>,
    pub hostname: String,
    pub platform: String,
    pub arch: String,
    pub hosts: u32,
    pub uptime: u64,
    pub port: u16,
    pub reconnect_seconds: Option<u64>,
}

#[derive(Default)]
pub struct State {
    pub info: Option<Info>,
    checked: bool,
    /// What was asked and not answered yet.
    asking: Option<&'static str>,
    error: Option<String>,
    /// The version being installed, and since when.
    target: Option<(String, Instant)>,
    finished: Option<String>,
    /// What to call it when asking to update, once the check it waits for says which version is the newest.
    offer: Option<String>,
}

impl State {
    pub fn running(&self) -> bool {
        self.target.is_some() || self.stage().is_some()
    }

    pub fn waits(&self) -> bool {
        self.asking.is_some()
    }

    fn stage(&self) -> Option<usize> {
        let now = &self.info.as_ref()?.stage;
        STAGES.iter().position(|(s, _)| s == now)
    }

    fn give_up(&mut self) {
        self.target = None;
        if let Some(i) = &mut self.info {
            i.stage.clear();
        }
        self.error = Some("Could not verify the installed version.".into());
    }

    fn done(&mut self, version: &str) {
        *self = Self { finished: Some(format!("Updated to {version}")), ..Self::default() };
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample(&mut self) {
        self.info = Some(Info { current: crate::proto::VERSION.into(), latest: Some("9.0.0".into()), available: Some(true), installable: true, ..Info::default() });
        self.checked = true;
    }

    /// What a sender before 0.21 says.
    #[cfg(any(test, debug_assertions))]
    pub fn sample_older(&mut self) {
        self.info = Some(Info { current: "0.20.0".into(), installable: true, hostname: "rig".into(), platform: "linux".into(), arch: "aarch64".into(), hosts: 1, port: 7275, uptime: 90_000, ..Info::default() });
    }

    /// Being looked at again, with a newer version seen before or not.
    #[cfg(any(test, debug_assertions))]
    pub fn sample_checking(&mut self, newer: bool) {
        self.sample();
        self.asking = Some("check");
        self.info.as_mut().unwrap().available = Some(newer);
    }
}

impl App {
    /// Reads what is installed there, once.
    pub fn look_up(&mut self, relay: Option<String>) {
        self.manage(relay, "info", json!({}));
    }

    pub fn set_retry(&mut self, relay: &str, seconds: u64) {
        self.manage(Some(relay.into()), "reconnect_interval", json!({ "seconds": seconds }));
    }

    /// Looks again first: the version shown can be half a day old.
    fn offer_update(&mut self, relay: Option<String>, name: String) {
        self.manage(relay.clone(), "check", json!({}));
        if let Some(u) = self.updates.get_mut(&relay).filter(|u| u.asking == Some("check")) {
            u.offer = Some(name);
        }
    }

    fn manage(&mut self, relay: Option<String>, action: &'static str, mut body: Value) {
        let u = self.updates.entry(relay.clone()).or_default();
        if u.asking.is_some() {
            return;
        }
        u.asking = Some(action);
        if action != "info" {
            u.error = None;
        }
        body["action"] = action.into();
        if let Some(r) = &relay {
            body["relay"] = r.as_str().into();
        }
        let version = body["version"].as_str().map(str::to_string);
        let since = Instant::now();
        let took = move |s: &mut App, answer: Result<Info, String>, _: &mut Tx| {
            if action == "check" {
                s.go_round(since, move |s, _| s.managed(relay, action, version, answer));
            } else {
                s.managed(relay, action, version, answer);
            }
        };
        // Only a relay runs here, which then updates itself.
        if self.roles == (false, true) {
            if let Ok(action) = serde_json::from_value(body) {
                self.ask_relay(Ask::Manage { action }, took);
            }
            return;
        }
        self.app_action("manage", body, took);
    }

    fn managed(&mut self, relay: Option<String>, action: &str, version: Option<String>, answer: Result<Info, String>) {
        let Some(u) = self.updates.get_mut(&relay) else { return };
        u.asking = None;
        let offer = u.offer.take();
        let mut ask = None;
        match answer {
            Ok(mut new) => {
                if action == "check" {
                    (u.checked, u.finished) = (true, None);
                    ask = offer.zip(new.latest.clone().filter(|_| new.available == Some(true)));
                }
                if new.stage == "failed" && action != "check" {
                    (u.error, u.target) = (Some(new.failure.clone().unwrap_or_else(|| "The update failed".into())), None);
                } else if let Some((target, _)) = u.target.take_if(|(t, _)| new.stage == "idle" && *t == new.current) {
                    return u.done(&target);
                } else if let Some(v) = version {
                    (u.target, u.error) = (Some((v, Instant::now())), None);
                }
                // Only a check says what the latest release is.
                if let Some(old) = u.info.as_ref().filter(|old| action != "check" && old.current == new.current) {
                    (new.latest, new.available) = (old.latest.clone(), old.available);
                    new.reconnect_seconds = new.reconnect_seconds.or(old.reconnect_seconds);
                }
                u.info = Some(new);
                if u.stage().is_none() && u.target.as_ref().is_some_and(late) {
                    u.give_up();
                }
            }
            // Nobody answers while the service restarts.
            Err(_) if u.target.as_ref().is_some_and(|t| !late(t)) => {}
            Err(_) if u.target.is_some() => u.give_up(),
            Err(e) => u.error = Some(e),
        }
        if let Some((name, version)) = ask {
            self.open(Sheet::Change { relay, name, version });
        } else if u.running() {
            self.later(POLL, move |s, _| s.look_up(relay));
        }
    }

    /// The new version answering is what says an update is done.
    pub fn updates_seen(&mut self, status: &Status) {
        for (relay, u) in &mut self.updates {
            let now = match relay {
                None => Some(&status.version),
                Some(id) => status.relays.iter().find(|r| r.id == *id && r.online).and_then(|r| r.version.as_ref()),
            };
            if let Some((target, _)) = u.target.take_if(|(t, _)| now == Some(t)) {
                u.done(&target);
            }
        }
    }
}

/// The version there and what can be done about it. `hint` is a newer release seen elsewhere.
pub fn panel(s: &App, l: &Look, relay: Option<String>, name: &str, current: Option<&str>, hint: Option<&str>) -> El {
    let none = State::default();
    let u = s.updates.get(&relay).unwrap_or(&none);
    let info = u.info.as_ref();
    let latest = match info {
        Some(i) if i.available == Some(true) => i.latest.as_deref(),
        Some(i) if i.latest.is_some() => None,
        _ => hint,
    };
    let running = u.running();
    let summary = if running {
        u.stage().map_or("Waiting for the service…", |i| STAGES[i].1).to_string()
    } else if let Some(done) = &u.finished {
        done.clone()
    } else if let Some(v) = latest {
        let how = match info {
            Some(i) if i.packaged => ". Update with your package manager.",
            Some(i) if i.platform == "android" => ". Update it in Plugover on that device.",
            Some(i) if !i.installable => ". Run setup on that computer to enable updates.",
            _ => "",
        };
        format!("Version {v} available{how}")
    } else if u.checked {
        "Up to date".into()
    } else {
        String::new()
    };
    let checking = u.asking == Some("check");
    let end = if running {
        look::spinner(l)
    } else if latest.is_some() && info.is_some_and(|i| i.installable && !i.packaged) {
        let name = name.to_string();
        let update = if checking || u.asking == Some("install") { look::working(l, "install", "Update", Tone::Main) } else { button(l, "install", "Update", Some(&icons::DOWNLOAD), Tone::Main) };
        update.on_press(move |s: &mut App| s.offer_update(relay.clone(), name.clone()))
    } else {
        look::refresh(l, "check", "Check for updates", checking).on_press(move |s: &mut App| s.manage(relay.clone(), "check", json!({})))
    };
    let mut out = col().key("update-panel").w_full().child(
        row().key("version").w_full().min_h(66.0).px(18.0).py(12.0).gap(16.0).center_y()
            .child(icon(&icons::MARK, 20.0).key("mark"))
            .child(
                col().key("text").grow(1.0).shrink().gap(2.0)
                    .child(text(format!("Plugover {}", info.map(|i| i.current.as_str()).or(current).unwrap_or_default())).key("title").font(look::STRONG).color(l.ink))
                    .children((!summary.is_empty()).then(|| el().key("summary").live_region(rune::LiveRegion::Polite).child(look::words(summary).font(look::SMALL).color(l.dim).wrap()))),
            )
            .child(end),
    );
    if running {
        let at = u.stage().map_or(0, |i| i + 1);
        out = out.child(row().key("progress").label("Update progress").w_full().px(18.0).pb(16.0).gap(6.0).children((0..STAGES.len()).map(|i| el().key(format!("s{i}")).h(4.0).grow(1.0).radius(2.0).fill(if i < at { l.violet } else { l.line }))));
    }
    if let Some(e) = u.error.as_ref().filter(|_| !running) {
        out = out.child(el().key("failed").w_full().px(18.0).pb(14.0).child(notice(l, "error", e)));
    }
    out
}

pub fn confirm(l: &Look, relay: &Option<String>, name: &str, version: &str, layer: &mut Vec<El>) {
    let (relay, to) = (relay.clone(), version.to_string());
    look::ask(
        l,
        "change-dialog",
        &format!("Update {name} to {version}?"),
        "Plugover will restart there. Devices in use may disconnect.",
        "Update now",
        Tone::Main,
        layer,
        move |s, _| s.manage(relay.clone(), "install", json!({ "version": to, "confirm": true })),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(current: &str, stage: &str) -> Info {
        Info { current: current.into(), stage: stage.into(), ..Info::default() }
    }

    #[test]
    fn update_offers_the_newest_version_and_not_the_one_seen_before() {
        let mut s = App::new(None, (true, false));
        let found = |latest: &str| Info { latest: Some(latest.into()), available: Some(latest != "1.0.0"), installable: true, ..info("1.0.0", "idle") };
        s.updates.insert(None, State { info: Some(found("2.0.0")), ..State::default() });
        let press = |s: &mut App, answer| {
            let u = s.updates.get_mut(&None).unwrap();
            (u.asking, u.offer) = (Some("check"), Some("Desktop PC".into()));
            s.managed(None, "check", None, answer);
        };
        press(&mut s, Err("no network".into()));
        press(&mut s, Ok(found("1.0.0")));
        assert!(s.sheets.is_empty(), "nothing to offer");
        press(&mut s, Ok(found("3.0.0")));
        assert!(s.sheets.contains(&Sheet::Change { relay: None, name: "Desktop PC".into(), version: "3.0.0".into() }));
        s.sheets.clear();
        s.managed(None, "check", None, Ok(found("3.0.0")));
        assert!(s.sheets.is_empty(), "looking alone does not ask");
    }

    #[test]
    fn an_update_ends_when_the_new_version_answers_and_survives_the_restart() {
        let mut s = App::new(None, (true, false));
        s.updates.insert(None, State::default());
        s.managed(None, "install", Some("2.0.0".into()), Ok(info("1.0.0", "checking")));
        assert!(s.updates[&None].running());
        s.managed(None, "info", None, Err("connection refused".into()));
        let u = &s.updates[&None];
        assert!(u.running() && u.error.is_none(), "silence during the restart is expected");
        s.managed(None, "info", None, Ok(info("2.0.0", "idle")));
        let u = &s.updates[&None];
        assert!(!u.running() && u.finished.as_deref() == Some("Updated to 2.0.0"));

        s.managed(None, "install", Some("3.0.0".into()), Ok(info("2.0.0", "checking")));
        let failed = Info { failure: Some("bad signature".into()), ..info("2.0.0", "failed") };
        s.managed(None, "info", None, Ok(failed));
        let u = &s.updates[&None];
        assert!(!u.running() && u.error.as_deref() == Some("bad signature"));

        // The old version answering, or nobody, for too long. (No such moment just after boot.)
        let Some(long_ago) = Instant::now().checked_sub(PATIENCE) else { return };
        for answer in [Ok(info("2.0.0", "idle")), Err("connection refused".into())] {
            s.managed(None, "install", Some("3.0.0".into()), Ok(info("2.0.0", "checking")));
            s.updates.get_mut(&None).unwrap().target.as_mut().unwrap().1 = long_ago;
            s.managed(None, "info", None, answer);
            let u = &s.updates[&None];
            assert!(!u.running() && u.error.as_deref() == Some("Could not verify the installed version."));
        }
    }
}
