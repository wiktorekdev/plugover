//! Streaming apps, this computer's Plugover, and how the window looks.

use super::{App, Sheet, Theme, time::clock, icons, look::{self, Look, Tone, button, choice, dialog, line, notice, switch, when}, updates};
use crate::{api::Status, backup::{self, Backup}, setup::Role, relay::local::Ask, state::{self, Alerts}};
use rune::{El, FileDialogOptions, Tx, col, icon, row, text};
use rune_kit::SegmentedControl;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc, time::Instant};

#[derive(Clone, Deserialize)]
pub struct StreamApp {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub editable: bool,
    pub enabled: bool,
    #[serde(default)]
    pub automatic: bool,
    #[serde(default)]
    pub flatpak: bool,
}

impl StreamApp {
    fn key(&self) -> String {
        format!("{}{}", self.id, self.flatpak)
    }

    fn same(&self, other: &Self) -> bool {
        self.id == other.id && self.flatpak == other.flatpak
    }
}

#[derive(Deserialize)]
pub struct Integrations {
    pub apps: Vec<StreamApp>,
    pub punktfunk: bool,
    /// Its streams count here.
    #[serde(default = "yes")]
    pub punktfunk_on: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
pub struct Diagnosis {
    healthy: bool,
    report: String,
}

#[derive(Default)]
pub struct State {
    pub found: Option<Integrations>,
    scanning: bool,
    /// When the button was pressed that asked for the scan running now.
    rescanning: Option<Instant>,
    error: Option<String>,
    /// Apps that still run with their old configuration.
    changed: HashSet<String>,
    /// One is being turned on or off.
    changing: bool,
    /// Apps to turn on or off next, as they shall be.
    wanted: Vec<StreamApp>,
    /// Something was turned on or off since the scan that runs now began.
    stale: bool,
    pub autostart: Option<bool>,
    pub reconnect: Option<bool>,
    pub alerts: Option<Alerts>,
    diagnosis: Option<(Diagnosis, u64)>,
    diagnosing: bool,
    undiagnosed: Option<String>,
    /// What is being put right.
    fixing: Option<String>,
    /// What was read from a file and waits for a yes.
    backup: Option<Arc<Backup>>,
    /// A role is being added or removed here.
    changing_roles: bool,
}

#[derive(Deserialize)]
struct Setting {
    on: bool,
}

#[derive(Deserialize)]
struct Chosen {
    set: Alerts,
    chosen: bool,
}

impl App {
    pub fn load_settings(&mut self) {
        if self.roles == (false, true) {
            if self.sharing.here.is_some() && !self.updates.contains_key(&None) {
                self.look_up(None);
            }
            return;
        }
        self.scan_apps();
        if !self.updates.contains_key(&None) {
            self.look_up(None);
        }
        self.app_action::<Setting>("autostart", json!({}), |s, answer, tx| {
            // Switches show where they are when the page opens; they do not move there.
            tx.instant();
            s.settings.autostart = answer.ok().map(|a| a.on);
        });
        self.app_action::<Setting>("reconnect", json!({}), |s, answer, tx| {
            tx.instant();
            s.settings.reconnect = answer.ok().map(|a| a.on);
        });
        self.app_action::<Chosen>("alerts", json!({}), |s, answer, tx| {
            tx.instant();
            let Ok(a) = answer else { return };
            let before = Alerts { battery: s.prefs.battery_alerts, battery_at: s.prefs.battery_at, ..Alerts::default() };
            if !a.chosen && before != a.set {
                s.set_alerts(before);
            } else {
                s.settings.alerts = Some(a.set);
            }
        });
    }

    fn set_alerts(&mut self, set: Alerts) {
        let before = self.settings.alerts.replace(set.clone());
        self.app_action::<Chosen>("alerts", json!({ "set": set }), move |s, answer, _| match answer {
            Ok(a) => s.settings.alerts = Some(a.set),
            Err(e) => {
                s.settings.alerts = before;
                s.problem("The setting was not changed", e);
            }
        });
    }

    pub fn scan_apps(&mut self) {
        if std::mem::replace(&mut self.settings.scanning, true) {
            return;
        }
        self.settings.stale = false;
        self.app_action::<Integrations>("integrations", json!({}), |s, answer, tx| {
            // It may still say what was so before, and a switch would jump back.
            if s.settings.stale {
                s.settings.scanning = false;
                if !s.settings.changing {
                    s.scan_apps();
                }
                return;
            }
            let took = |s: &mut App, _: &mut Tx| {
                let at = &mut s.settings;
                (at.scanning, at.rescanning) = (false, None);
                match answer {
                    Ok(found) => (at.found, at.error) = (Some(found), None),
                    Err(e) => at.error = Some(e),
                }
            };
            match s.settings.rescanning {
                Some(since) => s.go_round(since, took),
                None => took(s, tx),
            }
        });
    }

    fn diagnose(&mut self) {
        if std::mem::replace(&mut self.settings.diagnosing, true) {
            return;
        }
        self.settings.undiagnosed = None;
        let took = |s: &mut App, answer: Result<Diagnosis, String>, _: &mut Tx| {
            s.settings.diagnosing = false;
            match answer {
                Ok(d) => s.settings.diagnosis = Some((d, state::now())),
                Err(e) => s.settings.undiagnosed = Some(e),
            }
        };
        if self.roles == (false, true) {
            self.ask_relay(Ask::Diagnose, took);
        } else {
            self.app_action("diagnose", json!({}), took);
        }
    }

    fn save_backup(&mut self, tx: &mut Tx) {
        let Some((socket, _)) = self.api.clone() else { return };
        let options = FileDialogOptions { title: "Save the settings".into(), file_name: Some("plugover-settings.toml".into()), ..Default::default() };
        tx.save_file(options, move |s: &mut App, answer, _| match answer {
            Ok(Some(file)) => {
                s.aside(move || Ok(std::fs::write(file, backup::write(&socket)?)?), move |s, answer, _| match answer {
                    Ok(()) => s.note("Settings saved", Some("Pairings are not in the file.".into())),
                    Err(e) => s.problem("The settings were not saved", e),
                });
            }
            Ok(None) => {}
            Err(e) => s.problem("The file dialog did not open", e.to_string()),
        });
    }

    fn choose_backup(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Choose saved settings".into(), filters: vec![("Settings".into(), vec!["toml".into()])], ..Default::default() };
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(file)) => match std::fs::read_to_string(file).map_err(Into::into).and_then(|t| backup::read(&t)) {
                Ok(b) => {
                    s.settings.backup = Some(Arc::new(b));
                    s.open(Sheet::Restore);
                }
                Err(e) => s.problem("The settings were not read", format!("{e:#}")),
            },
            Ok(None) => {}
            Err(e) => s.problem("The file dialog did not open", e.to_string()),
        });
    }

    fn restore_backup(&mut self) {
        let (Some((socket, _)), Some(b)) = (self.api.clone(), self.settings.backup.take()) else { return };
        self.aside(move || backup::put(&socket, &b), |s, answer, _| match answer {
            Ok(()) => {
                s.prefs = state::load(&super::prefs_file()).unwrap_or_default();
                s.automations = Default::default();
                s.load_settings();
                s.note("The settings are those of the file now", None);
            }
            Err(e) => s.problem("The settings were not changed", e),
        });
    }

    /// Makes this computer a receiver, a sender or both, one change after another.
    fn change_roles(&mut self, to: (bool, bool)) {
        let (host, relay) = self.roles;
        self.settings.changing_roles = self.roles != to;
        let removed = |role: Role| move || crate::setup::remove_role(role);
        // What is added comes first, so something of Plugover is always there.
        if to.1 && !relay {
            self.add_relay(move |s, worked| s.change_roles(if worked { to } else { s.roles }));
        } else if to.0 && !host {
            self.aside(crate::setup::add_host, move |s, answer, _| match answer {
                Ok(then) => {
                    s.roles.0 = true;
                    s.follow();
                    s.go(super::Page::Devices);
                    s.note("This computer can use devices from others now", Some(then).filter(|t| !t.is_empty()));
                    s.change_roles(to);
                }
                Err(e) => {
                    s.problem("The receiver was not set up", e);
                    s.change_roles(s.roles);
                }
            });
        } else if relay && !to.1 {
            self.aside(removed(Role::Relay), move |s, answer, _| {
                match answer {
                    Ok(()) => s.forget_relay(),
                    Err(e) => {
                        s.problem("The sender was not removed", e);
                        return s.change_roles(s.roles);
                    }
                }
                s.note("This computer shares nothing now", None);
                s.change_roles(to);
            });
        } else if host && !to.0 {
            self.aside(removed(Role::Host), move |s, answer, _| {
                match answer {
                    Ok(()) => (s.roles.0, s.status, s.down) = (false, None, None),
                    Err(e) => {
                        s.problem("The receiver was not removed", e);
                        return s.change_roles(s.roles);
                    }
                }
                s.note("This computer uses no devices from others now", None);
                s.change_roles(to);
            });
        }
    }

    fn fix(&mut self, what: &str) {
        if self.settings.fixing.is_some() {
            return;
        }
        self.settings.fixing = Some(what.into());
        let what = what.to_string();
        self.aside(move || crate::setup::run_fix(&what), |s, answer, _| {
            s.settings.fixing = None;
            match answer {
                Ok(then) => s.note("Fixed", Some(then.trim().to_string()).filter(|t| !t.is_empty())),
                Err(e) => return s.problem("It was not fixed", e),
            }
            s.diagnose();
        });
    }

    /// Turns an app on or off. The switch moves at once, and may be pressed again before that is done.
    fn set_hook(&mut self, app: &StreamApp) {
        let app = StreamApp { enabled: !app.enabled, ..app.clone() };
        let st = &mut self.settings;
        if let Some(found) = &mut st.found {
            if app.id == "punktfunk" {
                found.punktfunk_on = app.enabled;
            }
            found.apps.iter_mut().filter(|a| a.same(&app)).for_each(|a| a.enabled = app.enabled);
        }
        st.stale = true;
        st.wanted.retain(|a| !a.same(&app));
        st.wanted.push(app);
        self.next_hook();
    }

    /// Does what was pressed, one after another, then looks at how it all is.
    fn next_hook(&mut self) {
        if self.settings.changing {
            return;
        }
        if self.settings.wanted.is_empty() {
            return self.scan_apps();
        }
        self.settings.changing = true;
        let app = self.settings.wanted.remove(0);
        self.app_action::<Value>("integration", json!({"id":app.id,"flatpak":app.flatpak,"enable":app.enabled}), move |s, answer, _| {
            s.settings.changing = false;
            match answer {
                Ok(answer) if answer["restart"] == true => drop(s.settings.changed.insert(app.key())),
                Ok(_) => drop(s.settings.changed.remove(&app.key())),
                Err(e) => s.problem(format!("{} was not changed", app.title), e),
            }
            s.next_hook();
        });
    }

}

fn section(l: &Look, key: &str, title: &str, body: El) -> El {
    headed(l, key, title, None, body)
}

/// A title, with a button at its end, over what it is about.
fn headed(l: &Look, key: &str, title: &str, end: Option<El>, body: El) -> El {
    col().key(key).w_full().gap(12.0).child(row().key("head").w_full().h(34.0).center_y().justify_between().child(text(title).key("title").font(look::HEAD).color(l.ink)).children(end)).child(body)
}

pub fn page(s: &App, l: &Look, status: &Status, layer: &mut Vec<El>) -> El {
    columns(l, [vec![section(l, "computer", &status.host, look::rows(l, l.panel("panel"), [Some(updates::panel(s, l, None, &status.host, Some(&status.version), status.update.as_deref())), updates::senders(s, l, status), Some(roles(s, l)), Some(autostart(s, l)), Some(reconnect(s, l))].into_iter().flatten())), streams(s, l, status)], vec![appearance(s, l), alerts(s, l, layer), section(l, "maintenance", "Maintenance", look::rows(l, l.panel("panel"), [diagnostics(s, l), backup_line(l)]))]])
}

/// Side by side where there is room.
fn columns(l: &Look, [left, right]: [Vec<El>; 2]) -> El {
    let narrow = l.width < 1000.0;
    let side = |key: &str| if narrow { col().w_full() } else { col().grow(1.0).flex_basis(0.0).shrink() }.key(key).gap(32.0);
    if narrow { col() } else { row() }.key("settings").w_full().gap(32.0).items_start().child(side("left").children(left)).child(side("right").children(right))
}

/// Settings where only a relay runs.
pub fn relay_page(s: &App, l: &Look) -> El {
    let name = s.sharing.here.as_ref().map_or("This computer", |h| &h.name);
    let maintenance = |row: El| section(l, "maintenance", "Maintenance", l.panel("panel").child(row));
    let (rows, rest) = match &s.sharing.here {
        Some(here) => (vec![updates::panel(s, l, None, &here.name, Some(&here.version), None), roles(s, l)], maintenance(diagnostics(s, l))),
        None => (vec![roles(s, l)], maintenance(line(l, "locked", &icons::LOCK, "Updates and diagnostics", "", button(l, "unlock", "Unlock", None, Tone::Plain).on_press(|s: &mut App| {
            s.go(super::Page::Sharing);
            s.open_relay(true);
        })))),
    };
    columns(l, [vec![section(l, "computer", name, look::rows(l, l.panel("panel"), rows)), rest], vec![appearance(s, l)]])
}

fn backup_line(l: &Look) -> El {
    let end = row().key("end").gap(8.0)
        .child(button(l, "save", "Save…", None, Tone::Plain).label("Save the settings to a file").on_press(|s: &mut App, tx: &mut Tx| s.save_backup(tx)))
        .child(button(l, "load", "Load…", None, Tone::Plain).label("Load settings from a file").on_press(|s: &mut App, tx: &mut Tx| s.choose_backup(tx)));
    line(l, "backup", &icons::FILE, "Settings file", "", end)
}

pub fn restore(l: &Look, layer: &mut Vec<El>) {
    look::ask(l, "restore", "Replace the settings here?", "Device names, Auto, automations, notifications and appearance become those of the file. Paired senders stay.", "Replace", Tone::Main, layer, |s, _| s.restore_backup());
}

const ROLES: [(bool, bool); 3] = [(true, false), (false, true), (true, true)];

/// What this computer is for.
fn roles(s: &App, l: &Look) -> El {
    let now = ROLES.iter().position(|r| *r == s.roles);
    let (says, end) = if s.settings.changing_roles {
        ("This can take a minute", look::spinner(l))
    } else {
        ("", SegmentedControl::new(&["Receiver", "Sender", "Both"], now).label("Role").on_pick(|s: &mut App, i, _| if s.roles != ROLES[i] { s.open(Sheet::Roles { to: ROLES[i] }) }).build(&l.k))
    };
    line(l, "roles", &icons::MONITOR, "Role", says, end)
}

/// Asks before the roles change, and says what that does.
pub fn ask_roles(s: &App, l: &Look, to: (bool, bool), layer: &mut Vec<El>) {
    let (host, relay) = s.roles;
    let title = match to {
        (true, true) => "Make this computer a receiver and a sender?",
        (false, _) => "Make this computer a sender?",
        _ => "Make this computer a receiver?",
    };
    let mut says = Vec::new();
    if to.1 && !relay {
        says.push("Adds the sender, which your local network can reach. Another computer needs a code from you to use your devices.");
    }
    if to.0 && !host {
        says.push("Adds the receiver and the driver it needs.");
    }
    if relay && !to.1 {
        says.push("Removes the sender. Devices that others use come back at once.");
    }
    if host && !to.0 {
        says.push("Removes the receiver. Devices it uses go back, and automations stop.");
    }
    if (relay && !to.1) || (host && !to.0) {
        says.push("Pairings and settings are kept.");
    }
    if cfg!(target_os = "linux") {
        says.push("Your system may ask for an administrator's password.");
    }
    look::ask(l, "roles-dialog", title, &says.join(" "), "Change", Tone::Main, layer, move |s, _| s.change_roles(to));
}

fn diagnostics(s: &App, l: &Look) -> El {
    let d = s.settings.diagnosis.as_ref();
    line(
        l,
        "diagnostics",
        &icons::STETHOSCOPE,
        "Diagnostics",
        &d.map_or(String::new(), |(d, _)| verdict(d)),
        button(l, "run", if d.is_some() { "View report" } else { "Run diagnostics" }, None, Tone::Plain).on_press(|s: &mut App| {
            s.open(Sheet::Report);
            if s.settings.diagnosis.is_none() {
                s.diagnose();
            }
        }),
    )
}

fn autostart(s: &App, l: &Look) -> El {
    let on = s.settings.autostart;
    line(l, "autostart", &icons::POWER, "Start at login", "", switch(l, "switch", "Start Plugover at login", on == Some(true), on.is_some(), move |s, _| {
        let on = on != Some(true);
        // The switch moves at once, like the others, and goes back if that did not work.
        s.settings.autostart = Some(on);
        s.app_action::<Setting>("autostart", json!({ "on": on }), move |s, answer, _| match answer {
            Ok(a) => s.settings.autostart = Some(a.on),
            Err(e) => {
                s.settings.autostart = Some(!on);
                s.problem("The setting was not changed", e);
            }
        });
    }))
}

fn reconnect(s: &App, l: &Look) -> El {
    let on = s.settings.reconnect;
    line(l, "reconnect", &icons::CABLE, "Reconnect after a dropout", "Devices you connected yourself", switch(l, "switch", "Reconnect devices after a dropout", on == Some(true), on.is_some(), move |s, _| {
        let on = on != Some(true);
        s.settings.reconnect = Some(on);
        s.app_action::<Setting>("reconnect", json!({ "on": on }), move |s, answer, _| match answer {
            Ok(a) => s.settings.reconnect = Some(a.on),
            Err(e) => {
                s.settings.reconnect = Some(!on);
                s.problem("The setting was not changed", e);
            }
        });
    }))
}

fn streams(s: &App, l: &Look, status: &Status) -> El {
    let st = &s.settings;
    let live = |id: &str| status.sessions.iter().any(|x| x.eq_ignore_ascii_case(id));
    let again = look::refresh(l, "rescan", "Rescan", st.rescanning.is_some()).on_press(|s: &mut App| {
        s.settings.rescanning.get_or_insert_with(Instant::now);
        s.scan_apps();
    });
    let mut body = col().key("body").w_full().gap(10.0);
    if let Some(found) = &st.found {
        let mut rows = Vec::new();
        for a in &found.apps {
            let id = a.key();
            let active = live(&a.id);
            let restart = format!("Restart {} to apply changes", a.title);
            let detail = if active {
                "Streaming now"
            } else if st.changed.contains(&id) {
                &restart
            } else if a.automatic && a.enabled {
                "Experimental, reads its log"
            } else if !a.automatic && !a.editable {
                "Configuration unavailable"
            } else {
                ""
            };
            let app = a.clone();
            let free = a.automatic || a.editable;
            let end = switch(l, "switch", &format!("Follow streams of {}", a.title), a.enabled, free, move |s, _| s.set_hook(&app));
            rows.push(line(l, &id, icons::app(&a.id), &a.title, detail, end));
        }
        let seen = found.punktfunk || live("punktfunk");
        rows.push(line(
            l,
            "punktfunk",
            icons::app("punktfunk"),
            "punktfunk",
            if live("punktfunk") {
                "Streaming now"
            } else if seen || !found.punktfunk_on {
                ""
            } else {
                "Needs its plugin"
            },
            if seen || !found.punktfunk_on {
                let app = StreamApp { id: "punktfunk".into(), title: "punktfunk".into(), editable: false, enabled: found.punktfunk_on, automatic: true, flatpak: false };
                switch(l, "switch", "Follow streams of punktfunk", found.punktfunk_on, true, move |s, _| s.set_hook(&app))
            } else {
                button(l, "guide", "Setup guide", None, Tone::Plain).on_press(|_: &mut App, tx: &mut Tx| {
                    let _ = tx.open_url(&format!("{}/install.html#what-setup-does", crate::DOCS.trim_end_matches('/')));
                })
            },
        ));
        body = body.child(look::rows(l, l.panel("panel"), rows));
        if !status.watching {
            body = body.child(text("Optional. Without a stream, devices with Auto on simply stay connected.").key("how").font(look::SMALL).color(l.dim).wrap());
        }
    } else if st.error.is_none() {
        body = body.child(l.panel("panel").child(row().key("wait").h(66.0).px(18.0).gap(12.0).center_y().child(look::spinner(l)).child(text("Looking for streaming apps…").key("text").font(look::BODY).color(l.dim))));
    }
    if let Some(e) = &st.error {
        body = body.child(notice(l, "error", e));
    }
    headed(l, "streams", "Stream detection", Some(again), body)
}

fn appearance(s: &App, l: &Look) -> El {
    let themes = [Theme::System, Theme::Light, Theme::Dark];
    let now = themes.iter().position(|t| *t == s.prefs.theme);
    let (compact, round) = (s.prefs.compact, s.prefs.round_corners);
    let mut rows = vec![
        line(l, "theme", &icons::SUN, "Theme", "", SegmentedControl::new(&["System", "Light", "Dark"], now).label("Theme").on_pick(move |s: &mut App, i, _| s.set_prefs(|p| p.theme = themes[i])).build(&l.k)),
        line(l, "compact", &icons::LIST, "Compact device rows", "", switch(l, "switch", "Compact device rows", compact, true, move |s, _| s.set_prefs(|p| p.compact = !compact))),
    ];
    // Windows decides that for every window by itself.
    if cfg!(target_os = "linux") {
        rows.push(line(l, "corners", &icons::SQUARE_ROUND_CORNER, "Round window corners", "", switch(l, "switch", "Round window corners", round, true, move |s, _| s.set_prefs(|p| p.round_corners = !round))));
    }
    section(l, "appearance", "Appearance", look::rows(l, l.panel("panel"), rows))
}

fn alerts(s: &App, l: &Look, layer: &mut Vec<El>) -> El {
    let known = s.settings.alerts.is_some();
    let streams = s.status.as_ref().is_some_and(|s| s.session || s.watching);
    let set = s.settings.alerts.clone().unwrap_or_default();
    let mut end = row().key("end").gap(12.0).center_y();
    if known && set.battery {
        let levels: Vec<(String, String)> = (5..=30).step_by(5).map(|n| (n.to_string(), format!("{n}%"))).collect();
        let options: Vec<(&str, &str)> = levels.iter().map(|(v, n)| (v.as_str(), n.as_str())).collect();
        let set = set.clone();
        end = end.child(choice(s, l, "battery-at", "Battery warning threshold", &options, &set.battery_at.to_string(), 92.0, layer, move |s, v, _| {
            if let Ok(battery_at) = v.parse() {
                s.set_alerts(Alerts { battery_at, ..set.clone() });
            }
        }));
    }
    let (battery, dropouts) = (set.clone(), set.clone());
    end = end.child(switch(l, "switch", "Low battery alerts", known && set.battery, known, move |s, _| s.set_alerts(Alerts { battery: !battery.battery, ..battery.clone() })));
    let rows = [
        line(l, "battery", &icons::BATTERY_LOW, "Low battery", "", end),
        line(l, "dropouts", &icons::CABLE, "Lost devices", if streams { "During a stream" } else { "" }, switch(l, "switch", "Lost device alerts", known && set.dropouts, known, move |s, _| {
            s.set_alerts(Alerts { dropouts: !dropouts.dropouts, ..dropouts.clone() });
        })),
    ];
    section(l, "alerts", "Notifications", look::rows(l, l.panel("panel"), rows))
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Good,
    Warning,
    Broken,
}

/// One thing doctor looked at.
struct Check<'a> {
    outcome: Outcome,
    what: &'a str,
    /// What to do about it.
    hint: Option<&'a str>,
    /// What `setup::fix` calls it, when it can put this right.
    fix: Option<&'a str>,
}

/// Starts the lines meant only for this window (`term::fixable`).
const FIX: &str = "⇒ ";

fn checks(report: &str) -> Vec<Check<'_>> {
    let mut out: Vec<Check> = Vec::new();
    for line in report.lines().map(str::trim) {
        let found = [("✓ ", Outcome::Good), ("! ", Outcome::Warning), ("✗ ", Outcome::Broken)].into_iter().find_map(|(mark, outcome)| Some((line.strip_prefix(mark)?, outcome)));
        if let Some((what, outcome)) = found {
            out.push(Check { outcome, what, hint: None, fix: None });
        } else if let (Some(hint), Some(last)) = (line.strip_prefix("→ "), out.last_mut()) {
            last.hint = Some(hint);
        } else if let (Some(fix), Some(last)) = (line.strip_prefix(FIX), out.last_mut()) {
            last.fix = Some(fix);
        }
    }
    out
}

/// Without the file it was read from, which the copied report has.
fn briefly(what: &str) -> String {
    match what.split_once(" (/").and_then(|(before, rest)| Some((before, rest.split_once(')')?.1))) {
        Some((before, after)) => format!("{before}{after}"),
        None => what.into(),
    }
}

fn verdict(d: &Diagnosis) -> String {
    match checks(&d.report).iter().filter(|c| c.outcome != Outcome::Good).count() {
        0 if d.healthy => "Everything looks fine".into(),
        0 => "Action needed".into(),
        1 => "1 thing needs attention".into(),
        n => format!("{n} things need attention"),
    }
}

pub fn report(s: &App, l: &Look, layer: &mut Vec<El>) {
    let st = &s.settings;
    let mut body = col().key("body").w_full().gap(16.0);
    let mut say = "Checking this computer…".to_string();
    if let Some(e) = &st.undiagnosed {
        say = "The check failed".into();
        body = body.child(notice(l, "failed", e));
    } else if let Some((d, at)) = &st.diagnosis {
        if !st.diagnosing {
            say = format!("{}. Checked at {}.", verdict(d), clock(*at));
        }
        let (good, flagged): (Vec<Check>, Vec<Check>) = checks(&d.report).into_iter().partition(|c| c.outcome == Outcome::Good);
        if good.is_empty() && flagged.is_empty() {
            body = body.child(notice(l, "said", d.report.trim()));
        }
        if !flagged.is_empty() {
            body = body.child(look::rows(l, l.panel("flagged"), flagged.iter().enumerate().map(|(i, c)| {
                let ink = if c.outcome == Outcome::Broken { l.danger } else { l.amber };
                let mut words = col().key("words").grow(1.0).shrink().gap(3.0).child(text(c.what.to_string()).key("what").font(look::STRONG).color(l.ink).wrap_anywhere().selectable(true));
                // With a button for it, the command is not needed.
                if let Some(hint) = c.hint.filter(|_| c.fix.is_none()) {
                    words = words.child(text(hint.to_string()).key("hint").font(look::SMALL).color(l.dim).wrap_anywhere().selectable(true));
                }
                row().key(format!("flag{i}")).w_full().px(16.0).py(13.0).gap(12.0).items_start().child(icon(&icons::CIRCLE_ALERT, 18.0).key("icon").color(ink)).child(words).children(c.fix.map(|fix| {
                    let what = fix.to_string();
                    let now = st.fixing.as_deref() == Some(fix);
                    when(st.fixing.is_none() && !st.diagnosing, button(l, "fix", if now { "Fixing…" } else { "Fix" }, None, Tone::Tint).label(format!("Fix: {}", c.what)), move |s, _| s.fix(&what))
                }))
            })));
        }
        if !good.is_empty() {
            body = body.child(col().key("good").w_full().gap(10.0).children(good.iter().enumerate().map(|(i, c)| {
                row().key(format!("good{i}")).w_full().gap(12.0).items_start()
                    .child(icon(&icons::CHECK, 16.0).key("icon").color(l.good))
                    .child(text(briefly(c.what)).key("text").font(look::BODY).color(if flagged.is_empty() { l.ink } else { l.dim }).grow(1.0).wrap_anywhere())
            })));
        }
    } else {
        body = body.child(row().key("wait").w_full().h(80.0).center().child(look::spinner(l)));
    }
    let mut foot = row().key("foot").w_full().gap(8.0).justify_end();
    if let Some((d, _)) = st.diagnosis.as_ref().filter(|_| !st.diagnosing) {
        if !d.healthy || checks(&d.report).iter().any(|c| c.outcome != Outcome::Good) {
            foot = foot.child(look::ghost(l, "help", "Troubleshooting", &icons::CIRCLE_QUESTION_MARK).on_press(|_: &mut App, tx: &mut Tx| {
                let _ = tx.open_url(&format!("{}/troubleshooting.html", crate::DOCS.trim_end_matches('/')));
            }));
        }
        foot = foot.child(look::ghost(l, "copy", "Copy report", &icons::COPY).on_press(|s: &mut App, tx: &mut Tx| {
            if let Some((d, _)) = &s.settings.diagnosis {
                tx.copy(d.report.lines().filter(|l| !l.trim().starts_with(FIX)).collect::<Vec<_>>().join("\n"));
                s.note("Report copied", None);
            }
        }));
    }
    foot = foot.child(when(!st.diagnosing, button(l, "again", if st.diagnosing { "Checking…" } else { "Check again" }, None, Tone::Plain), |s, _| s.diagnose()));
    dialog("report-dialog", "Diagnostics", &say, 560.0).child(look::inside(body.child(foot))).build(&l.k, layer);
}

impl State {
    #[cfg(test)]
    pub fn follows(&self, app: &str) -> bool {
        self.found.as_ref().is_some_and(|f| if app == "punktfunk" { f.punktfunk_on } else { f.apps.iter().any(|a| a.id == app && a.enabled) })
    }

    /// The streaming apps here that Plugover can follow, by the name their streams come under.
    pub fn sources(&self) -> Vec<(String, String)> {
        let Some(found) = &self.found else { return Vec::new() };
        let own = found.punktfunk.then(|| ("punktfunk".to_string(), "punktfunk".to_string()));
        own.into_iter().chain(found.apps.iter().filter(|a| a.enabled).map(|a| (a.id.clone(), a.title.clone()))).collect()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample_rescanning(&mut self) {
        self.rescanning = Some(Instant::now());
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample(&mut self) {
        self.autostart = Some(true);
        self.reconnect = Some(true);
        self.alerts = Some(Alerts::default());
        self.found = Some(Integrations {
            punktfunk: true,
            punktfunk_on: true,
            apps: vec![StreamApp { id: "sunshine".into(), title: "Sunshine".into(), editable: true, enabled: true, automatic: false, flatpak: false }],
        });
        self.diagnosis = Some((Diagnosis { healthy: false, report: "✓ The receiver service runs\n! Bluetooth devices a sender's Bluetooth devices cannot connect: /dev/uhid is not writable for you\n    → plugover setup --receiver adds a udev rule\n    ⇒ uhid\n! Logitech G29 Driving Force no force feedback on this computer\n    → Install new-lg4ff, the driver for this wheel.\n✓ Sunshine streams followed, through its log (/home/me/.config/sunshine.log); experimental\n✓ Sim Rig answers in 1.4 ms".into() }, state::now()));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_switch_pressed_again_while_the_first_press_is_saved_goes_back() {
        let mut s = super::App::new(None, (true, false));
        s.settings.sample();
        let app = |s: &super::App| s.settings.found.as_ref().unwrap().apps[0].clone();
        for on in [false, true, false] {
            let now = app(&s);
            s.set_hook(&now);
            assert_eq!(app(&s).enabled, on);
        }
        // The first is on its way, and only the last of the others follows it.
        assert!(s.settings.changing);
        assert_eq!(s.settings.wanted.iter().map(|a| a.enabled).collect::<Vec<_>>(), [false]);
    }

    #[test]
    fn a_report_is_summed_up_by_its_findings() {
        let d = |healthy, report: &str| super::verdict(&super::Diagnosis { healthy, report: report.into() });
        assert_eq!(d(true, "✓ one\n  detail ! not a finding\n✓ two"), "Everything looks fine");
        assert_eq!(d(false, "✓ one\n! two\n    → fix it\n✗ three"), "2 things need attention");
        assert_eq!(d(false, "cannot run"), "Action needed");
        let found = super::checks("✓ one\n! two\n    → fix it");
        assert_eq!((found[0].hint, found[1].hint), (None, Some("fix it")));
        let fixable = super::checks("✗ one\n    → do it\n    ⇒ tls\n! two");
        assert_eq!((fixable[0].fix, fixable[1].fix, fixable.len()), (Some("tls"), None, 2));
        assert_eq!(super::briefly("Streams followed, through its log (/home/me/a.log); experimental"), "Streams followed, through its log; experimental");
        assert_eq!(super::briefly("Sender home online (fast)"), "Sender home online (fast)");
    }
}
