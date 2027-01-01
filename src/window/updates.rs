//! Updating Plugover, here and on relays.

use super::{App, Sheet, icons, look::{self, Look, Tone, button, notice}};
use crate::{api::{RelayStatus, Status}, relay::local::Ask, setup::newer};
use rune::{El, Tx, col, el, icon, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const STAGES: [(&str, &str); 5] =
    [("checking", "Checking release"), ("downloading", "Downloading"), ("verifying", "Verifying signature"), ("installing", "Installing"), ("restarting", "Restarting service")];
const POLL: Duration = Duration::from_millis(1150);
/// How long the senders of a receiver that was just updated have to show up.
const SENDERS: Duration = Duration::from_secs(60);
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
    /// It was told to update along with others: the check is followed by the update.
    along: bool,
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
        *self = Self { finished: Some(format!("Updated to {version}")), along: self.along, ..Self::default() };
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

    /// Told to update together with others.
    #[cfg(any(test, debug_assertions))]
    pub fn sample_along(&mut self, stage: &str) {
        self.info = Some(Info { current: "0.21.0".into(), stage: stage.into(), installable: true, ..Info::default() });
        (self.along, self.target) = (true, Some((crate::proto::VERSION.into(), Instant::now())));
    }

    /// What it does while it updates.
    pub fn doing(&self) -> Option<&'static str> {
        self.running().then(|| self.stage().map_or("Waiting for the service…", |i| STAGES[i].1))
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
        let (mut ask, mut go) = (None, None);
        match answer {
            Ok(mut new) => {
                if action == "check" {
                    (u.checked, u.finished) = (true, None);
                    let latest = new.latest.clone().filter(|_| new.available == Some(true));
                    if u.along && latest.is_some() {
                        match new.cannot() {
                            Some(why) => u.error = Some(why.into()),
                            None => go = latest.clone(),
                        }
                    }
                    ask = offer.zip(latest);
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
        if relay.is_none() && self.prefs.senders_next.is_some() && self.updates[&None].error.is_some() {
            self.set_prefs(|p| p.senders_next = None);
        }
        let u = &self.updates[&relay];
        if let Some(version) = go {
            self.manage(relay, "install", json!({ "version": version, "confirm": true }));
        } else if let Some((name, version)) = ask {
            self.senders_too = true;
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

impl Info {
    /// Why a newer version has to be installed some other way.
    fn cannot(&self) -> Option<&'static str> {
        match self {
            i if i.packaged => Some("Update it with its package manager"),
            i if i.platform == "android" => Some("Update it in Plugover on that device"),
            i if !i.installable => Some("Run setup on it to enable updates"),
            _ => None,
        }
    }
}

impl App {
    /// Whether the sender runs an older Plugover than the receiver here, which may update it.
    fn is_older(&self, r: &RelayStatus, ours: &str) -> bool {
        let said = self.updates.get(&Some(r.id.clone())).and_then(|u| u.info.as_ref()).map(|i| &i.current);
        let older = |v: Option<&String>| v.map(|v| newer(ours, v));
        // One that hangs up runs another version, and older ones say which when asked.
        !r.no_manage && !r.pairing_required && if r.online { older(r.version.as_ref()) == Some(true) } else { r.hung_up && older(said) != Some(false) }
    }

    fn update_senders(&mut self) {
        for u in self.updates.iter_mut().filter(|(relay, u)| relay.is_some() && !u.running() && !u.waits()).map(|(_, u)| u) {
            u.along = false;
        }
        self.update_older();
    }

    /// Starts on every older sender that was not told to update yet.
    fn update_older(&mut self) {
        let Some(status) = &self.status else { return };
        let older: Vec<String> = status.relays.iter().filter(|r| self.is_older(r, &status.version)).map(|r| r.id.clone()).collect();
        for id in older {
            let u = self.updates.entry(Some(id.clone())).or_default();
            if !u.along && !u.running() && !u.waits() {
                u.along = true;
                self.manage(Some(id), "check", json!({}));
            }
        }
    }

    /// In the first minute after this computer was updated, its senders are too.
    pub fn senders_follow(&mut self) {
        let ours = crate::proto::VERSION;
        if let Some(to) = self.prefs.senders_next.clone().filter(|to| !newer(to, ours)) {
            self.senders_until = (!newer(ours, &to)).then(|| Instant::now() + SENDERS);
            self.set_prefs(|p| p.senders_next = None);
        }
        if self.senders_until.take_if(|until| *until <= Instant::now()).is_none() && self.senders_until.is_some() {
            self.update_older();
        }
    }
}

/// Senders left behind by the receiver here, updated together.
pub fn senders(s: &App, l: &Look, status: &Status) -> Option<El> {
    let state = |r: &RelayStatus| s.updates.get(&Some(r.id.clone())).filter(|u| u.along);
    let older: Vec<&RelayStatus> = status.relays.iter().filter(|r| s.is_older(r, &status.version)).collect();
    let told: Vec<(&RelayStatus, &State)> = status.relays.iter().filter_map(|r| state(r).map(|u| (r, u))).collect();
    let busy = told.iter().any(|(_, u)| u.running() || u.waits());
    if older.is_empty() && !busy {
        return None;
    }
    let title = match &older[..] {
        _ if busy => "Updating senders".into(),
        [one] => format!("{} runs an older version", one.name),
        more => format!("{} senders run an older version", more.len()),
    };
    let how = |r: &RelayStatus, u: &State| {
        let now = match (&u.error, &u.finished) {
            _ if u.running() => u.doing()?,
            _ if u.waits() => STAGES[0].1,
            (Some(e), _) => e,
            (_, Some(done)) => done,
            _ => return None,
        };
        Some(format!("{}: {now}", r.name))
    };
    let mut detail = told.iter().filter_map(|(r, u)| how(r, u)).collect::<Vec<_>>().join("\n");
    if detail.is_empty() && older.len() > 1 {
        detail = older.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
    }
    let end = if busy {
        look::spinner(l)
    } else {
        button(l, "all", if older.len() > 1 { "Update all" } else { "Update" }, Some(&icons::DOWNLOAD), Tone::Main).on_press(|s: &mut App| s.update_senders())
    };
    Some(look::line(l, "senders", &icons::SERVER, &title, &detail, end).live_region(rune::LiveRegion::Polite))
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

pub fn confirm(s: &App, l: &Look, relay: &Option<String>, name: &str, version: &str, layer: &mut Vec<El>) {
    let (relay, to) = (relay.clone(), version.to_string());
    let senders = s.status.as_ref().filter(|_| relay.is_none()).map_or(0, |st| st.relays.iter().filter(|r| !r.no_manage).count());
    let too = senders > 0 && s.senders_too;
    let mut body = col().key("body").w_full().gap(20.0);
    if senders > 0 {
        let what = if senders == 1 { "Update its sender too" } else { "Update its senders too" };
        body = body.child(l.panel("too").child(look::line(l, "senders", &icons::SERVER, what, "Right after this computer. Different versions may not work together.", look::switch(l, "switch", what, too, true, |s, _| s.senders_too = !s.senders_too))));
    }
    let actions = row().key("actions").w_full().gap(10.0).justify_end()
        .child(button(l, "no", "Cancel", None, Tone::Plain).on_press(|s: &mut App| s.close()))
        .child(button(l, "yes", "Update now", None, Tone::Main).on_press(move |s: &mut App| {
            s.close();
            if relay.is_none() {
                let next = too.then(|| to.clone());
                s.set_prefs(|p| p.senders_next = next);
            }
            s.manage(relay.clone(), "install", json!({ "version": to, "confirm": true }));
        }));
    look::dialog("change-dialog", &format!("Update {name} to {version}?"), "Plugover will restart there. Devices in use may disconnect.", 480.0)
        .child(look::inside(body.child(actions)))
        .build(&l.k, layer);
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
    fn older_senders_are_updated_together() {
        let mut s = App::new(None, (true, false));
        let sender = |id: &str, version: &str, more: Value| {
            let mut r = json!({ "id": id, "name": id, "address": "", "online": true, "version": version, "devices": [] });
            r.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            r
        };
        let status: Status = serde_json::from_value(json!({ "host": "pc", "version": "1.2.0", "session": false, "relays": [
            sender("old", "1.1.0", json!({})),
            sender("older", "", json!({ "online": false, "version": null, "hung_up": true })),
            sender("new", "1.2.0", json!({})),
            sender("friend", "1.1.0", json!({ "no_manage": true })),
            sender("off", "1.1.0", json!({ "online": false })),
        ] })).unwrap();
        s.status = Some(status);
        s.update_senders();
        let mut asked: Vec<_> = s.updates.iter().filter(|(_, u)| u.along && u.waits()).map(|(r, _)| r.clone().unwrap()).collect();
        asked.sort();
        assert_eq!(asked, ["old", "older"]);

        let found = |more: Info| Info { latest: Some("1.2.0".into()), available: Some(true), installable: true, ..more };
        s.managed(Some("old".into()), "check", None, Ok(found(info("1.1.0", "idle"))));
        assert_eq!(s.updates[&Some("old".into())].asking, Some("install"), "goes on without a question");
        assert!(s.sheets.is_empty());
        s.managed(Some("older".into()), "check", None, Ok(found(Info { platform: "android".into(), installable: false, ..info("1.0.0", "idle") })));
        let phone = &s.updates[&Some("older".into())];
        assert!(!phone.waits() && phone.error.as_deref().is_some_and(|e| e.contains("on that device")));

        // Each is told once while the receiver waits for them, and again when someone asks.
        s.update_older();
        assert!(!s.updates[&Some("older".into())].waits());
        s.update_senders();
        assert!(s.updates[&Some("older".into())].waits());
    }

    #[test]
    fn senders_follow_only_the_update_they_were_promised() {
        for (to, follow, keep) in [(crate::proto::VERSION, true, false), ("0.0.1", false, false), ("999.0.0", false, true)] {
            let mut s = App::new(None, (true, false));
            s.prefs.senders_next = Some(to.into());
            s.senders_follow();
            assert_eq!((s.senders_until.is_some(), s.prefs.senders_next.is_some()), (follow, keep), "{to}");
        }
        let mut s = App::new(None, (true, false));
        s.updates.insert(None, State::default());
        s.prefs.senders_next = Some("999.0.0".into());
        s.managed(None, "info", None, Ok(Info { failure: Some("no space".into()), ..info("1.0.0", "failed") }));
        assert!(s.prefs.senders_next.is_none(), "an update that failed takes nobody along later");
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
