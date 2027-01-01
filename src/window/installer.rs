//! `plugover setup` in a window, for someone who double-clicked the program on Windows: what this
//! computer is for, what will change, how it goes, and what comes next.

use super::{icons, look::{self, Look, Tone, button, notice, switch_in}};
use crate::{relay, setup::{self, About, Role, guided}, state};
use rune::{AppHandle, AppSpec, Cursor, Cx, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};
use std::{sync::Mutex, thread, thread::JoinHandle, time::Duration};

const SIZE: (f32, f32) = (760.0, 540.0);

/// What runs now. Closing the window does not stop it halfway.
static WORK: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

enum Stage {
    /// Looking at this computer, or working out what to do.
    Waiting(&'static str),
    Choose,
    Ready(setup::Plan),
    /// The steps, and how many are done.
    Working(Vec<String>, usize),
    Done(Ending),
    Failed(String),
}

#[derive(Default)]
struct Ending {
    /// What pairs the first computer.
    code: Option<Code>,
    /// What setup warned about on its way.
    notes: Vec<String>,
}

struct Code {
    digits: String,
    expires: u64,
    /// Where this relay is.
    addresses: Vec<String>,
    /// The computer that used it.
    paired: Option<String>,
}

impl Code {
    fn new() -> anyhow::Result<Self> {
        let digits = relay::open_pairing(&crate::relay_state(), false)?;
        Ok(Self { digits, expires: state::now() + relay::PAIR_MINUTES * 60, addresses: crate::net::addresses().iter().map(ToString::to_string).collect(), paired: None })
    }
}

pub struct Installer {
    /// None for the sample screens, which change nothing.
    handle: Option<AppHandle<Installer>>,
    stage: Stage,
    found: Option<setup::Found>,
    role: Role,
    purge: bool,
    /// Why the button at the end did nothing.
    unopened: Option<String>,
}

impl Installer {
    fn new(handle: Option<AppHandle<Installer>>) -> Self {
        Self { handle, stage: Stage::Waiting("Looking at this computer…"), found: None, role: Role::Host, purge: false, unopened: None }
    }

    /// Does `work` on a thread of its own and shows what comes of it.
    fn work<T: Send + 'static>(&self, work: impl FnOnce(&AppHandle<Installer>) -> anyhow::Result<T> + Send + 'static, then: impl FnOnce(&mut Installer, T) + Send + 'static) {
        let Some(handle) = self.handle.clone() else { return };
        *WORK.lock().unwrap() = Some(thread::spawn(move || {
            let answer = work(&handle);
            handle.update(move |s, tx| {
                tx.animated();
                match answer {
                    Ok(v) => then(s, v),
                    Err(e) => s.stage = Stage::Failed(format!("{e:#}")),
                }
            });
        }));
    }

    fn look(&mut self) {
        self.stage = Stage::Waiting("Looking at this computer…");
        self.work(|_| guided::look(), |s, found| {
            s.found = Some(found);
            s.stage = Stage::Choose;
        });
    }

    fn plan(&mut self, role: Role) {
        self.role = role;
        self.stage = Stage::Waiting("Working out what to do…");
        let purge = self.purge;
        // Looked at again: something may have been installed meanwhile.
        self.work(move |_| guided::plan(role, purge), |s, plan| s.stage = Stage::Ready(plan));
    }

    fn go(&mut self) {
        let Stage::Ready(plan) = std::mem::replace(&mut self.stage, Stage::Choose) else { return };
        self.stage = Stage::Working(plan.steps.iter().map(|(title, _)| title.clone()).collect(), 0);
        let role = self.role;
        let fresh = self.found.as_ref().is_some_and(|f| f.relay.is_none());
        let work = move |handle: &AppHandle<Installer>| {
            let handle = handle.clone();
            guided::carry_out(role, plan, move |n| {
                handle.update(move |s, tx| {
                    tx.animated();
                    if let Stage::Working(_, done) = &mut s.stage {
                        *done = n;
                    }
                });
            })?;
            let code = if role == Role::Relay && fresh { Some(Code::new()?) } else { None };
            Ok(Ending { code, notes: std::mem::take(&mut *crate::term::WARNED.lock().unwrap()) })
        };
        self.work(work, |s, ending| {
            if let Some(found) = &mut s.found {
                let now = Some(crate::proto::VERSION.to_string());
                match s.role {
                    Role::Host => found.host = now,
                    Role::Relay => found.relay = now,
                    Role::Uninstall => {}
                }
            }
            s.stage = Stage::Done(ending);
            s.count_down();
        });
    }

    /// Looks every second at the code on screen: how long it still works, and who used it.
    fn count_down(&self) {
        let (Some(handle), Stage::Done(Ending { code: Some(_), .. })) = (self.handle.clone(), &self.stage) else { return };
        let hosts = || state::load::<state::RelayState>(&crate::relay_state()).map(|r| r.hosts).unwrap_or_default();
        thread::spawn(move || {
            // An earlier installation may have left some. One paired again has a new key.
            let before: Vec<String> = hosts().into_iter().map(|h| h.key).collect();
            loop {
                thread::sleep(Duration::from_secs(1));
                let paired = hosts().into_iter().find(|h| !before.contains(&h.key)).map(|h| h.name);
                let over = paired.is_some();
                handle.update(move |s, tx| {
                    if let Stage::Done(Ending { code: Some(code), .. }) = &mut s.stage {
                        if paired.is_some() {
                            tx.animated();
                        }
                        code.paired = paired;
                    }
                });
                if over {
                    return;
                }
            }
        });
    }

    fn renew(&mut self) {
        match Code::new() {
            Ok(new) => {
                if let Stage::Done(ending) = &mut self.stage {
                    ending.code = Some(new);
                }
            }
            Err(e) => self.unopened = Some(format!("{e:#}")),
        }
    }
}

fn view(s: &Installer, cx: &mut Cx<Installer>) -> El {
    let dark = cx.system_dark();
    let l = &Look::new(dark, SIZE.0);
    cx.focus_ring(2.0, 1.0, l.violet);
    cx.press_on_return();
    let (key, body) = match &s.stage {
        Stage::Waiting(what) => ("waiting", col().w_full().h(340.0).center().gap(14.0).child(look::ring(l, 22.0, l.dim)).child(text(*what).key("what").font(look::BODY).color(l.dim))),
        Stage::Choose => ("choose", choose(s, l)),
        Stage::Ready(plan) => ("ready", ready(s, l, plan)),
        Stage::Working(steps, done) => ("working", working(s, l, steps, *done)),
        Stage::Done(ending) => ("done", done(s, l, ending)),
        Stage::Failed(why) => ("failed", failed(l, why)),
    };
    let page = col().key(key).w_full().grow(1.0).min_h(0.0).items_center().transition(look::through()).scroll(ScrollSpec::default())
        .child(col().key("inner").w_full().px(28.0).pt(24.0).pb(24.0).gap(18.0).child(body.key("body")));
    let bar = cx.chrome_insets();
    let on_bar = Look::new(true, SIZE.0);
    cx.caption_color(on_bar.ink);
    let header = row().key("header").w_full().h(super::HEADER).pl(18.0 + bar.leading).pr(12.0 + bar.trailing).gap(12.0).center_y().window_drag()
        .child(icon(&icons::MARK_WHITE, 24.0).key("mark").a11y_hidden())
        .child(text("Plugover setup").key("name").font(look::STRONG).color(on_bar.ink))
        .child(text(crate::proto::VERSION).key("version").font(look::BODY).color(on_bar.ink.alpha(0.6)));
    let [frame, light] = l.frame;
    let glow = el().key("glow").w_full().h(260.0).absolute(0.0, 0.0).a11y_hidden().radial_gradient([0.5, 0.0], [SIZE.0 * 0.6, 260.0], [(0.0, light), (1.0, light.alpha(0.0))]).opacity(0.7);
    let pane = col().key("pane").w_full().grow(1.0).min_h(0.0).fill(l.base).child(page);
    rune_kit::root(col().w_full().h_full().fill(frame).child(glow).child(header).child(col().key("below").w_full().grow(1.0).min_h(0.0).child(pane)), Vec::new())
}

fn title(l: &Look, what: &str, more: &str) -> El {
    col().key("title").w_full().gap(6.0)
        .child(text(what).key("what").font(look::TITLE).color(l.ink).wrap())
        .child(text(more).key("more").font(look::BODY).color(l.dim).wrap())
}

fn foot(left: Option<El>, right: impl IntoIterator<Item = El>) -> El {
    row().key("foot").w_full().pt(6.0).gap(10.0).center_y().justify_between()
        .child(left.unwrap_or_else(|| el().key("none")))
        .child(row().key("right").gap(10.0).children(right))
}

fn choose(s: &Installer, l: &Look) -> El {
    let Some(found) = &s.found else { return el() };
    let streams = found.punktfunk || !found.sunshine.is_empty();
    let card = |key: &str, role: Role, glyph: &'static Icon, name: &str, what: &str, installed: &Option<String>, suggested: bool| {
        let badge = match installed {
            Some(v) => Some(format!("Installed, {v}")),
            None => suggested.then(|| "Suggested".to_string()),
        };
        l.panel(key).role("button").label(format!("{name}. {what}")).focusable(true).cursor(Cursor::Pointer).grow(1.0).flex_basis(0.0).min_h(170.0).padding(22.0).gap(8.0).hover(l.hover).press(l.press)
            .on_press(move |s: &mut Installer| s.plan(role))
            .child(row().key("top").w_full().h(34.0).pb(6.0).center_y().justify_between()
                .child(icon(glyph, 28.0).key("icon").color(l.violet).a11y_hidden())
                .children(badge.map(|b| row().key("badge").h(24.0).px(10.0).center().radius(12.0).fill(l.violet.alpha(0.14)).child(text(b).key("text").font(look::SMALL).color(l.violet)))))
            .child(text(name).key("name").font(look::HEAD).color(l.ink))
            .child(text(what).key("what").font(look::BODY).color(l.dim).wrap())
    };
    let cards = row().key("cards").w_full().gap(14.0)
        .child(card("host", Role::Host, &icons::MONITOR, "Receiver", "Use devices here that are plugged into another computer, as if they were plugged in here.", &found.host, streams && found.relay.is_none()))
        .child(card("relay", Role::Relay, &icons::USB, "Sender", "Share the devices plugged in here with computers you pair. A computer can be both.", &found.relay, !streams && found.host.is_none()));
    let remove = (found.relay.is_some() || found.host.is_some()).then(|| look::ghost(l, "remove", "Uninstall Plugover", &icons::TRASH_2).on_press(|s: &mut Installer| s.plan(Role::Uninstall)));
    let guide = look::ghost(l, "guide", "Which one do I need?", &icons::CIRCLE_QUESTION_MARK).on_press(|_: &mut Installer, tx: &mut Tx| {
        let _ = tx.open_url(&format!("{}how-it-works.html", crate::DOCS));
    });
    col().w_full().gap(20.0).child(title(l, "What is this computer for?", "Set up Plugover on both computers: the one your devices are plugged into, and the one you want to use them on.")).child(cards).child(foot(remove, [guide]))
}

fn ready(s: &Installer, l: &Look, plan: &setup::Plan) -> El {
    let removing = s.role == Role::Uninstall;
    let rows = plan.notices.iter().enumerate().map(|(i, setup::Notice(about, what, why))| {
        let glyph = match about {
            About::Program => &icons::DOWNLOAD,
            About::Update => &icons::REFRESH_CW,
            About::Firewall => &icons::LOCK,
            About::Streams => &icons::MONITOR_PLAY,
            About::Removal => &icons::TRASH_2,
        };
        look::line(l, &format!("notice{i}"), glyph, what, why, el().key("none"))
    });
    let (what, more) = match s.role {
        Role::Host => ("Set up the receiver", "Plugover will start with Windows and be in the Start menu. Setup also does this:"),
        Role::Relay => ("Set up the sender", "Plugover will start with Windows and be in the Start menu. Setup also does this:"),
        Role::Uninstall => ("Uninstall Plugover?", "Devices in use go back to the computer they are plugged into."),
    };
    let more = if plan.notices.is_empty() { "Plugover will start with Windows and be in the Start menu." } else { more };
    let mut out = col().w_full().gap(16.0).child(title(l, what, more));
    if !plan.notices.is_empty() {
        out = out.child(look::rows(l, l.panel("plan"), rows));
    }
    if removing {
        let purge = s.purge;
        out = out.child(l.panel("purge").child(look::line(l, "purge", &icons::TRASH_2, "Delete pairings and settings too", "Without this they are there again after you reinstall.", switch_in(l, "switch", "Delete pairings and settings too", purge, true, move |s: &mut Installer, _| {
            s.purge = !purge;
            s.plan(Role::Uninstall);
        }))));
    }
    let back = button(l, "back", "Back", Some(&icons::ARROW_LEFT), Tone::Plain).on_press(|s: &mut Installer| (s.stage, s.purge) = (Stage::Choose, false));
    let go = button(l, "go", if removing { "Uninstall" } else { "Install" }, None, if removing { Tone::Danger } else { Tone::Main }).on_press(|s: &mut Installer| s.go());
    let all = look::ghost(l, "all", "Every change", &icons::LIST).on_press(|_: &mut Installer, tx: &mut Tx| {
        let _ = tx.open_url(&format!("{}files.html#windows", crate::DOCS));
    });
    let right = if removing { vec![go] } else { vec![all, go] };
    out.child(foot(Some(back), right))
}

fn working(s: &Installer, l: &Look, steps: &[String], done: usize) -> El {
    let rows = steps.iter().enumerate().map(|(i, step)| {
        let mark = match i.cmp(&done) {
            std::cmp::Ordering::Less => icon(&icons::CHECK, 18.0).key("done").color(l.good),
            std::cmp::Ordering::Equal => look::spinner(l),
            std::cmp::Ordering::Greater => el().key("next").size(6.0, 6.0).radius(3.0).fill(l.dim.alpha(0.5)),
        };
        row().key(format!("step{i}")).w_full().min_h(42.0).px(16.0).gap(12.0).center_y()
            .child(row().key("mark").size(18.0, 18.0).center().child(mark.transition(look::through())))
            .child(text(step.clone()).key("what").font(look::BODY).color(if i <= done { l.ink } else { l.dim }).grow(1.0).wrap())
    });
    let what = if s.role == Role::Uninstall { "Removing Plugover" } else { "Installing Plugover" };
    col().w_full().gap(16.0).child(title(l, what, "Windows may show a driver being installed. This can take a few minutes.")).child(look::rows(l, l.panel("steps"), rows))
}

fn done(s: &Installer, l: &Look, ending: &Ending) -> El {
    let paired = ending.code.as_ref().and_then(|c| c.paired.as_ref());
    let (what, more) = match s.role {
        Role::Host => ("Plugover is ready", "Open it and choose Add sender: the computer your devices are plugged into."),
        Role::Relay if paired.is_some() => ("The sender is ready", "Your computers know each other. Open Plugover to choose what this one shares."),
        Role::Relay if ending.code.is_some() => ("The sender is ready", "On the receiver, open Plugover, choose Add sender and type this code."),
        Role::Relay => ("The sender is up to date", "Its pairings are kept."),
        Role::Uninstall => ("Plugover is gone", "usbipd-win and usbip-win2 stay installed. Remove them in Settings, under Apps, if nothing else uses them."),
    };
    let mut out = col().w_full().gap(16.0).child(title(l, what, more));
    if let Some(name) = paired {
        out = out.child(look::done(l, "paired", &format!("Paired with {name}"), look::HEAD));
    } else if let Some(code) = &ending.code {
        out = out.child(look::pairing_code(l, &code.digits, code.expires));
        if state::now() >= code.expires {
            out = out.child(row().key("renew").w_full().justify_center().child(button(l, "new", "New code", Some(&icons::REFRESH_CW), Tone::Tint).on_press(|s: &mut Installer| s.renew())));
        } else if !code.addresses.is_empty() {
            out = out.child(look::relay_addresses(l, &code.addresses));
        }
    }
    for (i, n) in ending.notes.iter().enumerate() {
        out = out.child(look::notice_in(l, &format!("note{i}"), n, l.amber));
    }
    if let Some(e) = &s.unopened {
        out = out.child(notice(l, "unopened", e));
    }
    let close = |tone| button(l, "close", "Close", None, tone).on_press(|_: &mut Installer, tx: &mut Tx| tx.quit());
    let mut right = Vec::new();
    if s.role == Role::Uninstall {
        right.push(close(Tone::Main));
    } else {
        right.push(close(Tone::Plain));
        right.push(button(l, "open", "Open Plugover", None, Tone::Main).on_press(|s: &mut Installer, tx: &mut Tx| match setup::open_window() {
            Ok(()) => tx.quit(),
            Err(e) => s.unopened = Some(format!("{e:#}")),
        }));
    }
    // The other role, for a computer that both shares and uses devices.
    let other = match (s.role, &s.found) {
        (Role::Host, Some(f)) if f.relay.is_none() => Some((Role::Relay, "Make it a sender too", &icons::USB)),
        (Role::Relay, Some(f)) if f.host.is_none() && ending.code.as_ref().is_none_or(|c| c.paired.is_some()) => Some((Role::Host, "Make it a receiver too", &icons::MONITOR)),
        _ => None,
    };
    out.child(foot(other.map(|(role, what, glyph)| look::ghost(l, "other", what, glyph).on_press(move |s: &mut Installer| s.plan(role))), right))
}

fn failed(l: &Look, why: &str) -> El {
    let log = setup::log_path().display().to_string();
    let copied = log.clone();
    col().w_full().gap(16.0)
        .child(title(l, "Setup did not finish", "Nothing else was changed after this."))
        .child(notice(l, "why", why))
        .child(look::fact(l, "Full log", log))
        .child(foot(
            Some(look::ghost(l, "copy", "Copy the log", &icons::COPY).on_press(move |_: &mut Installer, tx: &mut Tx| tx.copy(std::fs::read_to_string(&copied).unwrap_or_default()))),
            [button(l, "again", "Start over", None, Tone::Main).on_press(|s: &mut Installer| s.look())],
        ))
}

fn spec() -> AppSpec<Installer> {
    AppSpec {
        fonts: &[include_bytes!("../../data/fonts/geist.ttf")],
        families: ("Geist", "ui-monospace"),
        min_size: Some((SIZE.0, 480.0)),
        #[cfg(debug_assertions)]
        scenes: SCENES,
        ..AppSpec::new("Plugover setup", SIZE, || Installer::new(None), view)
    }
}

/// Runs the installer's window. This process has administrator rights already.
#[cfg(windows)]
pub fn run() {
    rune::set_app_id("plugover-setup");
    rune::set_app_icon_resource(1);
    if !rune::single_instance("plugover-setup") {
        return;
    }
    let app = rune::App::new(spec()).cpu_first(rune::CpuFirst::Only);
    let handle = app.handle();
    app.centered()
        .titlebar(rune::Titlebar::new(super::HEADER).own_frame(true))
        .args([])
        .init(move || {
            let mut s = Installer::new(Some(handle));
            s.look();
            s
        })
        .run();
    // Closed while it worked: it still finishes.
    let work = WORK.lock().unwrap().take();
    if let Some(work) = work {
        let _ = work.join();
    }
}

/// The sample screens, for pictures of them (`PLUGOVER_INSTALLER=1 plugover window --snap …`).
#[cfg(debug_assertions)]
pub fn show_samples() {
    rune::run(spec());
}

#[cfg(any(test, debug_assertions))]
type Scene = (&'static str, fn(&mut Installer));

#[cfg(any(test, debug_assertions))]
const SCENES: &[Scene] = &[
    ("choose", |s| {
        s.found = Some(setup::Found { lines: Vec::new(), punktfunk: true, sunshine: Vec::new(), relay: None, host: None });
        s.stage = Stage::Choose;
    }),
    ("again", |s| {
        s.found = Some(setup::Found { lines: Vec::new(), punktfunk: true, sunshine: Vec::new(), relay: None, host: Some("0.13.0".into()) });
        s.stage = Stage::Choose;
    }),
    ("ready", |s| s.stage = Stage::Ready(sample_plan())),
    ("ready-relay", |s| {
        s.role = Role::Relay;
        let notices = vec![
            setup::notice(About::Program, "Installs usbipd-win", "A free program that shares USB devices. Plugover needs it."),
            setup::notice(About::Firewall, "Lets your other computers in", "Opens the Windows firewall for Plugover, for your local network only."),
        ];
        s.stage = Stage::Ready(setup::Plan { notices, ..sample_plan() });
    }),
    ("remove", |s| {
        (s.role, s.purge) = (Role::Uninstall, true);
        let notices = vec![setup::notice(About::Removal, "Removes Plugover", "With its service, Start menu entry and firewall rules. The USB drivers it installed stay.")];
        s.stage = Stage::Ready(setup::Plan { notices, ..sample_plan() });
    }),
    ("working", |s| s.stage = Stage::Working(sample_plan().steps.into_iter().map(|(t, _)| t).collect(), 1)),
    ("relay-done", |s| {
        s.role = Role::Relay;
        s.stage = Stage::Done(Ending { code: Some(sample_code(872)), notes: vec!["Restart Windows once. The USB drivers start working after that.".into()] });
    }),
    ("relay-expired", |s| {
        s.role = Role::Relay;
        s.stage = Stage::Done(Ending { code: Some(sample_code(0)), notes: Vec::new() });
    }),
    ("relay-paired", |s| {
        s.role = Role::Relay;
        s.stage = Stage::Done(Ending { code: Some(Code { paired: Some("Desktop PC".into()), ..sample_code(500) }), notes: Vec::new() });
    }),
    ("host-done", |s| {
        s.found = Some(setup::Found { lines: Vec::new(), punktfunk: true, sunshine: Vec::new(), relay: None, host: None });
        s.stage = Stage::Done(Ending::default());
    }),
    ("failed", |s| s.stage = Stage::Failed("the installer of usbip-win2 failed (exit code: 5)\nPlugover 0.13.0 is back and runs again".into())),
];

#[cfg(any(test, debug_assertions))]
fn sample_code(left: u64) -> Code {
    Code { digits: "482915".into(), expires: state::now() + left, addresses: vec!["192.168.1.42".into()], paired: None }
}

#[cfg(any(test, debug_assertions))]
fn sample_plan() -> setup::Plan {
    setup::Plan {
        lines: Vec::new(),
        notices: vec![
            setup::notice(About::Program, "Installs the usbip-win2 driver", "With it, devices from the other computer work as if they were plugged in here."),
            setup::notice(About::Streams, "Adds a command to Sunshine's settings", "Devices then connect by themselves when a stream starts. Restart Sunshine afterwards."),
        ],
        steps: ["Installing usbip-win2 0.9.8.1", "Installing plugover 0.20.0", "Letting mDNS through the firewall", "Starting the receiver daemon", "Checking that the receiver daemon answers"].map(|t| (t.to_string(), Box::new(|| Ok(())) as setup::Action)).into(),
        root: true,
        after: Box::new(|| Ok(())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_screen_of_the_installer_draws() {
        for (name, scene) in SCENES {
            for dark in [true, false] {
                let mut s = Installer::new(None);
                scene(&mut s);
                let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: dark, scale: 1.0 });
                rt.frame(0.0);
                rt.frame(0.1);
                assert!(rt.find("title").is_some(), "{name}");
            }
        }
    }

    #[test]
    fn going_ahead_shows_the_steps_and_back_forgets_the_choice() {
        let start = |scene: &str| {
            let mut s = Installer::new(None);
            SCENES.iter().find(|(n, _)| *n == scene).unwrap().1(&mut s);
            let mut rt = rune::Runtime::new(s, view, SIZE, rune::Env { system_dark: true, scale: 1.0 });
            rt.frame(0.1);
            rt
        };
        let mut rt = start("ready");
        // With the keyboard alone, as Windows' own installers can be used.
        for key in [rune::Key::Tab, rune::Key::Tab, rune::Key::Tab, rune::Key::Enter] {
            rt.key(rune::KeyEvent { key, mods: Default::default() });
            rt.frame(0.1);
        }
        assert!(matches!(&rt.state.stage, Stage::Working(steps, 0) if steps.len() == 5));
        let mut rt = start("remove");
        rt.click("back");
        assert!(matches!(rt.state.stage, Stage::Choose) && !rt.state.purge);
    }
}
