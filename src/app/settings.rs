//! What the app does by itself, its updates, and help.

use super::{App, Page, parts::{self, Room, Tone, band, button, choice, input, line, link, rows, screen, section, toggle}};
use crate::{android::{self, Theme, updates::{self, Installing}}, icons, proto::VERSION, relay::local::Ask, state};
use rune::{El, TextEdit, TextStyle, Tx, col, row, text};

const GUIDE: &str = "https://wiktorekdev.github.io/plugover/android.html";

#[derive(Default)]
pub struct State {
    /// The name being typed.
    name: TextEdit,
    pub log: Option<String>,
    /// A newer release.
    pub newer: Option<String>,
    /// Someone asked, so the answer is shown also when there is none.
    asked: bool,
    /// What the updater does now.
    busy: Option<&'static str>,
    /// Why the last update did not work.
    failed: Option<String>,
}

#[cfg(test)]
impl State {
    pub fn typed(&self) -> &str {
        &self.name.text
    }
}

/// Looks at GitHub. `asked`: because someone wants to know, rather than by itself.
pub fn look_for_update(s: &mut App, asked: bool) {
    if s.settings.busy.is_some() || !(asked || s.now.settings.update_checks) {
        return;
    }
    if asked {
        s.settings.busy = Some("Checking…");
        s.settings.failed = None;
    }
    s.aside(updates::look, move |s, answer, _| {
        if asked {
            s.settings.busy = None;
        }
        match answer {
            Ok(newer) => (s.settings.newer, s.settings.asked) = (newer, asked),
            Err(why) if asked => s.settings.failed = Some(why),
            Err(_) => {}
        }
    });
}

fn install(s: &mut App, version: String) {
    (s.settings.busy, s.settings.failed) = (Some("Downloading…"), None);
    s.aside(move || updates::install(&version), |s, answer, _| {
        match answer {
            Ok(()) => s.settings.busy = Some("Waiting for Android…"),
            Err(why) => (s.settings.busy, s.settings.failed) = (None, Some(why)),
        }
    });
}

/// Android's installer said something new.
pub fn installing(s: &mut App) {
    match &s.now.installing {
        Some(Installing::Cancelled) => s.settings.busy = None,
        Some(Installing::Failed { why }) => (s.settings.busy, s.settings.failed) = (None, Some(why.clone())),
        Some(Installing::Asking) | None => {}
    }
}

pub fn page(s: &App, r: &Room) -> El {
    let l = &r.l;
    let now = &s.now.settings;
    let group = |key: &str, title: &str, all: Vec<El>| section(l, key, title, rows(l, "panel", all));

    let name = s.now.here.as_ref().map(|h| h.name.clone()).unwrap_or_default();
    let mut sharing = vec![link(l, "rename", "Name", &name, |s, tx| {
        rename(s);
        tx.focus_when_shown("name-field", false);
    })];
    if let Some(here) = &s.now.here {
        let on = s.placed("new", here.new_devices);
        sharing.push(toggle(l, "new", None, "Share new devices", "Drives and network adapters stay off", on, move |s, _| s.tell(Some(("new".into(), !on)), Ask::NewDevices { shared: !on })));
    }
    let (offer, boot) = (s.placed("offer", now.offer), s.placed("boot", now.boot));
    sharing.push(toggle(l, "offer", None, "Ask when something is plugged in", "Choose Always in Android's question and it does not ask about that device again", offer, move |s, _| s.set(Some(("offer".into(), !offer)), move |s| s.offer = !offer)));
    sharing.push(toggle(l, "boot", None, "Start with Android", "", boot, move |s, _| s.set(Some(("boot".into(), !boot)), move |s| s.boot = !boot)));
    let mut left = vec![group("sharing", "Sharing", sharing)];

    if let Some(may) = s.now.allowed {
        let mut all = Vec::new();
        if !s.tv {
            let about = if may.notifications { "Shows what is used and by whom" } else { "Off. Turn it on to see what is used and by whom" };
            all.push(link(l, "notifications", "Notification", about, |s, _| s.system(android::Ask::Notifications)));
        }
        if may.background {
            all.push(line(l, "background", None, "Running in the background", "Allowed", None));
        } else if may.can_ask_background {
            all.push(link(l, "background", "Running in the background", "Android may stop Plugover to save the battery", |s, _| s.system(android::Ask::Background)));
        }
        if !all.is_empty() {
            left.push(group("android", "Android", all));
        }
    }

    let u = &s.settings;
    let about = match (&u.busy, &u.failed, &u.newer) {
        (Some(busy), ..) => busy.to_string(),
        (_, Some(why), _) => why.clone(),
        (_, _, Some(v)) => format!("Version {v} is available"),
        _ if u.asked => "Up to date".into(),
        _ => String::new(),
    };
    let act = match &u.newer {
        Some(v) => {
            let v = v.clone();
            button(l, "update", "Update", None, Tone::Main).on_press(move |s: &mut App| install(s, v.clone()))
        }
        None => button(l, "check", "Check", None, Tone::Plain).on_press(|s: &mut App| look_for_update(s, true)),
    };
    let act = if u.busy.is_some() { parts::off(act) } else { act };
    let checks = s.placed("checks", now.update_checks);
    let updates = group("updates", "Updates", vec![
        line(l, "version", None, &format!("Plugover {VERSION}"), &about, Some(act)),
        toggle(l, "checks", None, "Look for updates", "Asks GitHub when the app is opened", checks, move |s, _| s.set(Some(("checks".into(), !checks)), move |s| s.update_checks = !checks)),
    ]);
    let theme = section(l, "look", "Appearance", choice(
        l, "theme", "Appearance", &[(Theme::System, "Automatic"), (Theme::Light, "Light"), (Theme::Dark, "Dark")], now.theme,
        |s, theme| {
            // At once: the file is written on the side.
            s.now.settings.theme = theme;
            s.set(None, move |s| s.theme = theme);
        },
    ));
    let help = group("help", "Help", vec![
        link(l, "guide", "Guide", GUIDE.trim_start_matches("https://"), |s, tx| {
            // Most televisions have no browser, and what opens instead says nothing useful.
            if s.tv || tx.open_url(GUIDE).is_err() {
                s.note(format!("Open {} on a phone or computer", GUIDE.trim_start_matches("https://")));
            }
        }),
        link(l, "log", "Log", "For a report of a problem", |s, _| {
            s.settings.log = None;
            s.open(Page::Log);
            s.aside(|| Ok(android::log()), |s, log, _| s.settings.log = log.ok());
        }),
        link(l, "reset", "Start over", "Forgets receivers and settings", |s, _| {
            s.ask("Start over?", "Every receiver has to be paired again, and all settings go back to how they were at first.", "Start over", true, |s| {
                s.change(None, android::reset);
            });
        }),
    ]);
    screen(r, band(r, "Settings", None, None, None), r.halves(left, vec![updates, theme, help]))
}

/// Opens the page for a new name.
pub fn rename(s: &mut App) {
    s.settings.name = TextEdit::new(s.now.here.as_ref().map(|h| h.name.clone()).unwrap_or_default());
    s.open(Page::Name);
}

pub fn name(s: &App, r: &Room) -> El {
    let l = &r.l;
    let typed = s.settings.name.text.trim().to_string();
    let error = state::checked_name(Some(typed.clone())).err().map(|e| format!("{e:#}"));
    let save = |s: &mut App, tx: &mut Tx| {
        let Ok(name) = state::checked_name(Some(s.settings.name.text.clone())) else { return };
        let name = name.filter(|n| *n != s.own_name);
        s.back(tx);
        s.set(None, move |s| s.name = name);
    };
    let go = button(l, "save", "Save", None, Tone::Main);
    let go = if error.is_some() { parts::off(go) } else { go.on_press(save) };
    let hint = error.unwrap_or_else(|| format!("What receivers call this device. Leave it empty for {}.", s.own_name));
    screen(r, band(r, "Name", None, None, None), col().w_full().max_w(560.0).gap(16.0)
        .child(input(l, "name-field", "Name", &s.settings.name, ["back", "save"], |s| &mut s.settings.name, save))
        .child(text(hint).key("hint").font(parts::SMALL).color(l.dim).wrap())
        .child(row().key("save-row").w_full().child(go)))
}

pub fn log(s: &App, r: &Room) -> El {
    let l = &r.l;
    let body = match &s.settings.log {
        None => text("Reading…").key("wait").font(parts::BODY).color(l.dim),
        Some(log) if log.trim().is_empty() => text("The log is empty.").key("none").font(parts::BODY).color(l.dim),
        Some(log) => {
            let copy = log.clone();
            col().key("log").w_full().gap(16.0)
                .child(row().key("copy-row").w_full().child(button(l, "copy", "Copy", Some(&icons::COPY), Tone::Main).on_press(move |s: &mut App, tx: &mut Tx| {
                    tx.copy(copy.clone());
                    s.note("Copied");
                })))
                // The newest first: that is what someone looks for, and a remote scrolls slowly.
                .children(log.lines().rev().take(120).enumerate().map(|(i, line)| {
                    col().key(format!("l{i}")).w_full().focusable(i % 8 == 7).child(text(line).key("text").w_full().font(TextStyle::new(12.0, 420.0).mono()).color(l.dim).wrap_anywhere())
                }))
        }
    };
    screen(r, band(r, "Log", None, None, None), col().w_full().child(body))
}
