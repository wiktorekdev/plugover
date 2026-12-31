//! What the app does by itself, its updates, and help.

use super::{App, Page, header, parts::{self, Tone, button, choice, glyph, heading, input, line, link, panel, rows, toggle}};
use crate::{android::{self, Theme, updates::{self, Installing}}, icons, look::Look, proto::VERSION, relay::local::Ask, state};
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

pub fn tab(s: &App, l: &Look) -> El {
    let now = &s.now.settings;
    let mut out = col().key("settings").w_full().gap(24.0).child(header(l, "Settings", "", None));
    let group = |key: &str, title: &str, all: Vec<El>| col().key(key).w_full().gap(10.0).child(heading(l, "title", title)).child(rows(l, panel(l, "panel"), all));

    let name = s.now.here.as_ref().map(|h| h.name.clone()).unwrap_or_default();
    let mut sharing = vec![link(l, "rename", Some(glyph(l, &icons::PENCIL)), "Name", &name, |s, tx| {
        rename(s);
        tx.focus_when_shown("name-field", false);
    })];
    if let Some(here) = &s.now.here {
        let on = s.placed("new", here.new_devices);
        sharing.push(toggle(l, "new", Some(glyph(l, &icons::USB)), "Share new devices", "Drives and network adapters stay off", on, move |s, _| s.tell(Some(("new".into(), !on)), Ask::NewDevices { shared: !on })));
    }
    let (offer, boot) = (s.placed("offer", now.offer), s.placed("boot", now.boot));
    sharing.push(toggle(l, "offer", Some(glyph(l, &icons::CABLE)), "Ask when something is plugged in", "Choose Always in Android's question and it does not ask about that device again", offer, move |s, _| s.set(Some(("offer".into(), !offer)), move |s| s.offer = !offer)));
    sharing.push(toggle(l, "boot", Some(glyph(l, &icons::POWER)), "Start with Android", "Share again after a restart", boot, move |s, _| s.set(Some(("boot".into(), !boot)), move |s| s.boot = !boot)));
    out = out.child(group("sharing", "Sharing", sharing));

    if let Some(may) = s.now.allowed {
        let mut all = Vec::new();
        if !s.tv {
            let (title, about) = ("Notification", if may.notifications { "Shows what is used and by whom" } else { "Off. Turn it on to see what is used and by whom" });
            all.push(link(l, "notifications", Some(glyph(l, &icons::BELL)), title, about, |s, _| s.system(android::Ask::Notifications)));
        }
        if may.background {
            all.push(line(l, "background", Some(glyph(l, &icons::BATTERY_CHARGING)), "Running in the background", "Allowed. Android does not stop Plugover to save the battery", None));
        } else if may.can_ask_background {
            all.push(link(l, "background", Some(glyph(l, &icons::BATTERY_LOW)), "Running in the background", "Android may stop Plugover to save the battery", |s, _| s.system(android::Ask::Background)));
        }
        if !all.is_empty() {
            out = out.child(group("android", "Android", all));
        }
    }

    out = out.child(col().key("look").w_full().gap(10.0).child(heading(l, "title", "Appearance")).child(choice(
        l, "theme", "Appearance", &[(Theme::System, "Automatic"), (Theme::Light, "Light"), (Theme::Dark, "Dark")], now.theme,
        |s, theme| {
            // At once: the file is written on the side.
            s.now.settings.theme = theme;
            s.set(None, move |s| s.theme = theme);
        },
    )));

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
            button(l, "update", "Update", Some(&icons::DOWNLOAD), Tone::Main).on_press(move |s: &mut App| install(s, v.clone()))
        }
        None => button(l, "check", "Check", None, Tone::Plain).on_press(|s: &mut App| look_for_update(s, true)),
    };
    let act = if u.busy.is_some() { parts::off(act) } else { act };
    let checks = s.placed("checks", now.update_checks);
    out = out.child(group("updates", "Updates", vec![
        line(l, "version", Some(glyph(l, &icons::DOWNLOAD)), &format!("Plugover {VERSION}"), &about, Some(act)),
        toggle(l, "checks", Some(glyph(l, &icons::REFRESH_CW)), "Look for updates", "Asks GitHub when the app is opened", checks, move |s, _| s.set(Some(("checks".into(), !checks)), move |s| s.update_checks = !checks)),
    ]));

    out.child(group("help", "Help", vec![
        link(l, "guide", Some(glyph(l, &icons::CIRCLE_QUESTION_MARK)), "Guide", GUIDE.trim_start_matches("https://"), |s, tx| {
            // Most televisions have no browser, and what opens instead says nothing useful.
            if s.tv || tx.open_url(GUIDE).is_err() {
                s.note(format!("Open {} on a phone or computer", GUIDE.trim_start_matches("https://")));
            }
        }),
        link(l, "log", Some(glyph(l, &icons::FILE)), "Log", "For a report of a problem", |s, _| {
            s.settings.log = None;
            s.open(Page::Log);
            s.aside(|| Ok(android::log()), |s, log, _| s.settings.log = log.ok());
        }),
        link(l, "reset", Some(glyph(l, &icons::ROTATE_CCW)), "Start over", "Forgets receivers and settings", |s, _| {
            s.ask("Start over?", "Every receiver has to be paired again, and all settings go back to how they were at first.", "Start over", true, |s| {
                s.change(None, android::reset);
            });
        }),
    ]))
}

/// Opens the page for a new name.
pub fn rename(s: &mut App) {
    s.settings.name = TextEdit::new(s.now.here.as_ref().map(|h| h.name.clone()).unwrap_or_default());
    s.open(Page::Name);
}

pub fn name(s: &App, l: &Look) -> (String, El) {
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
    ("Name".into(), col().key("name").w_full().gap(16.0)
        .child(input(l, "name-field", "Name", &s.settings.name, ["back", "save"], |s| &mut s.settings.name, save))
        .child(text(hint).key("hint").font(parts::SMALL).color(l.dim).px(6.0).wrap())
        .child(row().key("save-row").w_full().child(go)))
}

pub fn log(s: &App, l: &Look) -> (String, El) {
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
    ("Log".into(), body)
}
