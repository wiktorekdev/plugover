//! The Android app's screens: one app for phones, tablets and televisions, by touch, with a remote or
//! with a gamepad. They show the relay in this process (`crate::android`) and ask it for everything.

mod devices;
mod home;
mod parts;
mod pictures;
mod receivers;
#[cfg(any(test, debug_assertions))]
mod sample;
mod settings;

use crate::{
    android::{self, Allowed, Settings, Theme, updates::Installing},
    icons,
    look::Look,
    relay::local::{Ask, Here},
    state,
};
use parts::{Room, Tone, button};
use rune::{App as RuneApp, AppHandle, AppSpec, Cx, Edge, El, Transition, Tx, col, el, icon, row, text};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Duration,
};

const POLL: Duration = Duration::from_millis(700);

/// What is open over the first screen; Back closes the last one.
#[derive(Clone, PartialEq, Debug)]
enum Page {
    Device { busid: String },
    Receiver { id: String },
    /// The code that pairs a receiver.
    Code,
    /// The code did its work, for this computer.
    Paired { name: String },
    Settings,
    Name,
    Log,
}

/// Asks before something that is not easily undone.
struct Question {
    title: String,
    detail: String,
    yes: &'static str,
    danger: bool,
    then: Box<dyn Fn(&mut App)>,
}

struct Note {
    id: u64,
    what: String,
    bad: bool,
}

/// Everything the screens show, as it is now.
#[derive(Clone, PartialEq)]
struct Now {
    here: Option<Here>,
    /// Devices the user has yet to allow, by busid.
    waiting: HashSet<String>,
    serving: bool,
    trouble: Option<String>,
    allowed: Option<Allowed>,
    settings: Settings,
    installing: Option<Installing>,
    /// The second it is, while a code runs out.
    clock: Option<u64>,
}

impl Now {
    fn look() -> Self {
        let here = android::relay().and_then(|r| r.look_here()).map_err(|e| eprintln!("{e:#}")).ok();
        let waiting = here.iter().flat_map(|h| &h.devices).map(|d| d.info.busid.clone()).filter(|b| android::usb::waiting(b).is_some()).collect();
        let (serving, trouble) = android::serving();
        let clock = here.as_ref().and_then(|h| h.pairing.as_ref()).map(|_| state::now());
        Self { here, waiting, serving, trouble, allowed: android::permissions(), settings: android::settings(), installing: android::updates::installer_said(), clock }
    }
}

pub struct App {
    /// None for the sample screens, which ask nobody.
    handle: Option<AppHandle<App>>,
    now: Now,
    /// What the device is called in Android's settings.
    own_name: String,
    tv: bool,
    /// Android lets apps use USB devices here.
    usb: bool,
    pages: Vec<Page>,
    question: Option<Question>,
    /// Switches pressed and not answered yet, and where they were put.
    turned: HashMap<String, bool>,
    notes: Vec<Note>,
    next_note: u64,
    settings: settings::State,
}

impl App {
    fn new(handle: Option<AppHandle<App>>) -> Self {
        let now = match &handle {
            Some(_) => Now::look(),
            None => Now { here: None, waiting: HashSet::new(), serving: true, trouble: None, allowed: None, settings: Settings::default(), installing: None, clock: None },
        };
        Self {
            usb: handle.is_none() || android::has_usb(),
            handle,
            now,
            own_name: android::own_name(),
            tv: android::television(),
            pages: Vec::new(),
            question: None,
            turned: HashMap::new(),
            notes: Vec::new(),
            next_note: 0,
            settings: settings::State::default(),
        }
    }

    /// Does `work` off the screen's thread and hands the answer to `then`.
    fn aside<T: Send + 'static>(&self, work: impl FnOnce() -> anyhow::Result<T> + Send + 'static, then: impl FnOnce(&mut App, Result<T, String>, &mut Tx) + Send + 'static) {
        let Some(handle) = self.handle.clone() else { return };
        thread::spawn(move || {
            let answer = work().map_err(|e| format!("{e:#}"));
            handle.update(move |s, tx| {
                tx.animated();
                then(s, answer, tx);
            });
        });
    }

    fn later(&self, wait: Duration, then: impl FnOnce(&mut App) + Send + 'static) {
        self.aside(move || { thread::sleep(wait); Ok(()) }, move |s, _, _| then(s));
    }

    /// Keeps the screens true until the app is opened anew: Android closes the screens with Back
    /// while the process goes on sharing.
    fn follow(handle: AppHandle<App>) {
        static OPENED: AtomicUsize = AtomicUsize::new(0);
        let nth = OPENED.fetch_add(1, Ordering::SeqCst) + 1;
        if android::television() {
            // With a remote it has to be seen from the start.
            handle.update(|s, tx| tx.focus_when_shown(home::start(s), true));
        }
        thread::spawn(move || {
            let mut shown = None;
            while OPENED.load(Ordering::SeqCst) == nth {
                if android::visible() {
                    let now = Now::look();
                    if shown.as_ref() != Some(&now) {
                        shown = Some(now.clone());
                        handle.update(move |s, tx| {
                            tx.animated();
                            s.take(now, tx);
                        });
                    }
                }
                thread::sleep(POLL);
            }
        });
    }

    fn take(&mut self, now: Now, tx: &mut Tx) {
        let before = std::mem::replace(&mut self.now, now);
        let (Some(old), Some(new)) = (&before.here, &self.now.here) else { return };
        let paired: Vec<String> = new.computers.iter().filter(|c| !old.computers.iter().any(|o| o.id == c.id)).map(|c| c.name.clone()).collect();
        // What a page was about may be gone.
        let there = |p: &Page| match p {
            Page::Device { busid } => new.devices.iter().any(|d| d.info.busid == *busid),
            Page::Receiver { id } => new.computers.iter().any(|c| c.id == *id),
            _ => true,
        };
        let open = self.pages.len();
        self.pages.retain(there);
        // What it is for makes sense from the first receiver on. Televisions show no notifications.
        if !paired.is_empty() && !self.tv && !self.now.settings.asked && self.now.allowed.is_some_and(|a| !a.notifications) {
            self.set(None, |s| s.asked = true);
            self.system(android::Ask::Notifications);
        }
        for name in paired {
            match self.pages.iter_mut().find(|p| **p == Page::Code) {
                Some(p) => *p = Page::Paired { name },
                None => self.note(format!("Paired with {name}")),
            }
        }
        if self.pages.len() < open {
            // What opened it is mostly gone too, and the nearest thing left could be anything.
            tx.focus_when_shown(home::start(self), self.tv);
        }
        if self.now.installing != before.installing {
            settings::installing(self);
        }
    }

    /// Has something changed, and looks at how it is then. `on` is the switch that moved, and where to.
    fn change(&mut self, on: Option<(String, bool)>, work: impl FnOnce() -> anyhow::Result<()> + Send + 'static) {
        if let Some((key, to)) = &on {
            self.turned.insert(key.clone(), *to);
        }
        self.aside(
            move || {
                let done = work();
                Ok((done.map_err(|e| format!("{e:#}")), Now::look()))
            },
            move |s, answer, tx| {
                if let Ok((done, now)) = answer {
                    s.take(now, tx);
                    if let Err(why) = done {
                        s.problem(why);
                    }
                }
                if let Some((key, _)) = on {
                    s.turned.remove(&key);
                }
            },
        );
    }

    fn tell(&mut self, on: Option<(String, bool)>, ask: Ask) {
        self.change(on, move || android::relay()?.do_here(ask).map(drop));
    }

    fn set(&mut self, on: Option<(String, bool)>, change: impl FnOnce(&mut Settings) + Send + 'static) {
        self.change(on, move || android::set(change).map(drop));
    }

    /// Where a switch is: where it was just put, or else as saved.
    fn placed(&self, key: &str, saved: bool) -> bool {
        self.turned.get(key).copied().unwrap_or(saved)
    }

    fn ask(&mut self, title: impl Into<String>, detail: impl Into<String>, yes: &'static str, danger: bool, then: impl Fn(&mut App) + 'static) {
        self.question = Some(Question { title: title.into(), detail: detail.into(), yes, danger, then: Box::new(then) });
    }

    fn note(&mut self, what: impl Into<String>) {
        self.show(what.into(), false);
    }

    fn problem(&mut self, what: impl Into<String>) {
        self.show(what.into(), true);
    }

    fn show(&mut self, what: String, bad: bool) {
        self.next_note += 1;
        let id = self.next_note;
        self.notes = vec![Note { id, what, bad }];
        self.later(Duration::from_secs(if bad { 8 } else { 4 }), move |s| s.notes.retain(|n| n.id != id));
    }

    fn open(&mut self, page: Page) {
        if self.pages.last() != Some(&page) {
            self.pages.push(page);
        }
    }

    fn back(&mut self, tx: &mut Tx) {
        match self.pages.pop() {
            // Typing hides the ring, and with a remote it has to be seen again.
            Some(Page::Name) => tx.focus_when_shown("rename", self.tv),
            // The button that led here made room for the new receiver.
            Some(Page::Paired { .. }) => tx.focus_when_shown("add", self.tv),
            _ => {}
        }
    }

    fn sharing(&self) -> bool {
        self.placed("sharing", self.now.settings.sharing)
    }
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = match s.now.settings.theme {
        Theme::System => cx.system_dark() || s.tv,
        Theme::Light => false,
        Theme::Dark => true,
    };
    let width = cx.window_size().0;
    let l = Look::new(dark, width);
    cx.focus_ring(3.0, 2.0, if s.pages.is_empty() && dark { rune::Color::srgb(0xcdb8ff) } else { l.violet });
    cx.press_on_return();
    let [top, right, bottom, left] = cx.safe_area();
    // Televisions may cut off the edges of the picture.
    let (side, end) = if s.tv { (24.0, 27.0) } else { (0.0, 0.0) };
    let r = &Room {
        l,
        bar: Look { dim: rune::Color::srgb(0xc3b9da), ..Look::new(true, width) },
        edges: [top.max(end), right.max(side), bottom.max(end).max(cx.keyboard_inset()), left.max(side)],
        wide: width >= 640.0,
        tv: s.tv,
        lit: s.sharing() && s.now.trouble.is_none(),
        busy: s.now.here.iter().flat_map(|h| &h.devices).any(|d| d.info.lent_to.is_some() && !d.info.reserved),
    };

    let mut root = el().key("root").w_full().h_full().fill(r.l.base).directional_focus().child(home::view(s, r).key("home"));
    for (i, p) in s.pages.iter().enumerate() {
        let (title, page) = match p {
            Page::Device { busid } => ("Device", devices::page(s, r, busid)),
            Page::Receiver { id } => ("Receiver", receivers::page(s, r, id)),
            Page::Code => ("Add receiver", receivers::code(s, r)),
            Page::Paired { name } => ("Paired", receivers::paired(r, name)),
            Page::Settings => ("Settings", settings::page(s, r)),
            Page::Name => ("Name", settings::name(s, r)),
            Page::Log => ("Log", settings::log(s, r)),
        };
        // The focus stays in it, and goes back to what opened it.
        root = root.child(
            page.key(format!("page{i}-{title}")).role("dialog").label(title).absolute(0.0, 0.0).directional_focus().transition(parts::arriving()).modal_tx(false, |s: &mut App, tx: &mut Tx| s.back(tx)),
        );
    }
    if let Some(q) = &s.question {
        root = root.child(question(r, q));
    }
    for n in &s.notes {
        root = root.child(note(r, n));
    }
    root
}

/// On a phone it comes up from below, where the thumb is.
fn question(r: &Room, q: &Question) -> El {
    let (l, [top, right, bottom, left]) = (&r.l, r.edges);
    let no = button(l, "no", "Cancel", None, Tone::Plain).autofocus().on_press(|s: &mut App| s.question = None);
    let yes = button(l, "yes", q.yes, None, if q.danger { Tone::Danger } else { Tone::Main }).on_press(|s: &mut App| {
        if let Some(q) = s.question.take() {
            (q.then)(s);
        }
    });
    let actions = if r.wide { row().justify_end().child(no).child(yes) } else { row().child(no.grow(1.0).flex_basis(0.0)).child(yes.grow(1.0).flex_basis(0.0)) };
    let card = col().key("card").w_full().gap(8.0).fill(if l.dark { rune::Color::srgb(0x232128) } else { rune::Color::WHITE })
        .child(text(q.title.clone()).key("title").font(parts::TITLE).color(l.ink).wrap())
        .child(text(q.detail.clone()).key("detail").font(parts::BODY).color(l.dim).wrap())
        .child(actions.key("actions").w_full().pt(16.0).gap(10.0));
    let under = col().key("question").role("alertdialog").label(q.title.clone()).absolute(0.0, 0.0).w_full().h_full().items_center().fill(rune::Color::BLACK.alpha(0.6)).directional_focus()
        .modal(true, |s: &mut App| s.question = None);
    if r.wide {
        under.justify_center().pt(top + 20.0).pr(right + 20.0).pb(bottom + 20.0).pl(left + 20.0).child(card.max_w(460.0).padding(26.0).radius(20.0).transition(Transition::scale(0.95)))
    } else {
        under.justify_end().pt(top + 40.0).child(card.pt(26.0).px(22.0).pb(bottom + 22.0).corners([20.0, 20.0, 0.0, 0.0]).transition(Transition::move_edge(Edge::Bottom)))
    }
}

/// Says how something went, for a moment.
fn note(r: &Room, n: &Note) -> El {
    let (id, [_, right, bottom, left]) = (n.id, r.edges);
    let body = row().key("note").role(if n.bad { "alert" } else { "status" }).max_w(560.0).min_h(52.0).px(18.0).py(12.0).gap(12.0).center_y().radius(14.0)
        .fill(if r.l.dark { rune::Color::srgb(0x34313b) } else { rune::Color::srgb(0x2a2733) })
        .on_press(move |s: &mut App| s.notes.retain(|n| n.id != id))
        .focusable(false)
        .child(icon(if n.bad { &icons::CIRCLE_ALERT } else { &icons::CHECK }, 21.0).key("icon").color(rune::Color::srgb(if n.bad { 0xff9c9c } else { 0x5fdca0 })))
        .child(text(n.what.clone()).key("what").font(parts::BODY).color(rune::Color::srgb(0xf2f0f6)).shrink().wrap());
    col().key(format!("note{id}")).absolute(0.0, 0.0).w_full().h_full().justify_end().items_center().transition(Transition::offset(0.0, 24.0).combined(Transition::opacity()))
        .pl(left + 16.0).pr(right + 16.0).pb(bottom + 16.0).child(body)
}

fn spec() -> AppSpec<App> {
    AppSpec {
        fonts: &[include_bytes!("../../data/fonts/geist.ttf")],
        families: ("Geist", "ui-monospace"),
        #[cfg(debug_assertions)]
        scenes: sample::SCENES,
        ..AppSpec::new("Plugover", (412.0, 892.0), || App::new(None), view)
    }
}

/// The app, on Android.
pub fn start() {
    android::wake();
    let app = RuneApp::new(spec());
    let handle = app.handle();
    let follow = handle.clone();
    app.init(move || {
        App::follow(follow.clone());
        let mut s = App::new(Some(handle.clone()));
        settings::look_for_update(&mut s, false);
        s
    })
    .run();
}

/// Shows the sample screens, for pictures: `--snap out.png --scene devices --size 412x892`.
#[cfg(all(debug_assertions, not(target_os = "android")))]
pub fn show_samples() {
    rune::run(spec());
}
