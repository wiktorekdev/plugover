//! The Android app's screens: one app for phones, tablets and televisions, by touch, with a remote or
//! with a gamepad. They show the relay in this process (`crate::android`) and ask it for everything.

mod devices;
mod parts;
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
use parts::{Tone, button, quiet};
use rune::{App as RuneApp, AppHandle, AppSpec, Cx, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};
use std::{
    collections::{HashMap, HashSet},
    thread,
    time::Duration,
};

const POLL: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Tab {
    #[default]
    Devices,
    Receivers,
    Settings,
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Devices => "Devices",
            Tab::Receivers => "Receivers",
            Tab::Settings => "Settings",
        }
    }
}

/// What is open over the tabs; Back closes the last one.
#[derive(Clone, PartialEq, Debug)]
enum Page {
    Device { busid: String },
    Receiver { id: String },
    /// The code that pairs a receiver.
    Code,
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
    tab: Tab,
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
            tab: Tab::default(),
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

    /// Keeps the screens true for as long as the app lives.
    fn follow(handle: AppHandle<App>) {
        if android::television() {
            // With a remote it has to be seen from the start.
            handle.update(|_, tx| tx.focus_when_shown(Tab::Devices.name(), true));
        }
        thread::spawn(move || {
            let mut shown = None;
            loop {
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
            self.pages.retain(|p| *p != Page::Code);
            self.note(format!("Paired with {name}"));
        }
        if self.pages.len() < open {
            // What opened it is mostly gone too, and the nearest thing left could be anything.
            tx.focus_when_shown(self.tab.name(), self.tv);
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
        if self.pages.pop() == Some(Page::Name) {
            // Typing hides the ring, and with a remote it has to be seen again.
            tx.focus_when_shown("rename", self.tv);
        }
    }

    fn sharing(&self) -> bool {
        self.placed("sharing", self.now.settings.sharing)
    }
}

/// Pages are no wider than this, so their lines stay readable.
const COLUMN: f32 = 640.0;

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = match s.now.settings.theme {
        Theme::System => cx.system_dark() || s.tv,
        Theme::Light => false,
        Theme::Dark => true,
    };
    let l = &Look::new(dark, cx.window_size().0);
    cx.focus_ring(3.0, 2.0, l.violet);
    cx.press_on_return();
    let [top, right, bottom, left] = cx.safe_area();
    // Televisions may cut off the edges of the picture.
    let (side, end) = if s.tv { (48.0, 27.0) } else { (0.0, 0.0) };
    let edges = [top.max(end), right.max(side), bottom.max(end).max(cx.keyboard_inset()), left.max(side)];

    let (name, body) = match s.tab {
        Tab::Devices => ("devices", devices::tab(s, l)),
        Tab::Receivers => ("receivers", receivers::tab(s, l)),
        Tab::Settings => ("settings", settings::tab(s, l)),
    };
    // Room for two columns: a tablet, a television, or a phone on its side.
    let wide = l.width >= 640.0;
    let page = scrolling(name, [edges[0], if wide { edges[1] } else { 0.0 }, if wide { edges[2] } else { 0.0 }, 0.0], body);
    let base = if wide {
        row().key("base").w_full().h_full().child(rail(s, l, edges)).child(page.grow(1.0).shrink().h_full())
    } else {
        col().key("base").w_full().h_full().child(page.w_full().grow(1.0).min_h(0.0)).child(bar(s, l, edges))
    };

    let mut root = el().key("root").w_full().h_full().fill(l.base).directional_focus()
        .child(base)
        // Behind the clock, which what scrolls under it would make unreadable.
        .child(el().key("clock").absolute(0.0, 0.0).w_full().h(top).fill(l.base.alpha(0.92)).a11y_hidden());
    if s.tab != Tab::Devices {
        // Back leads to the first tab before it leaves the app.
        root = root.on_escape(|s: &mut App, tx: &mut Tx| {
            s.tab = Tab::Devices;
            tx.focus(s.tab.name(), s.tv);
        });
    }
    for (i, p) in s.pages.iter().enumerate() {
        root = root.child(open(s, l, i, p, edges));
    }
    if let Some(q) = &s.question {
        root = root.child(question(l, q, edges));
    }
    for n in &s.notes {
        root = root.child(note(l, n, edges, if wide || !s.pages.is_empty() { 0.0 } else { BAR }));
    }
    root
}

/// A page that scrolls under the edges of the screen, with room at them. What a remote goes to stops
/// clear of the edges, and shows a little of what follows.
fn scrolling(key: &str, [top, right, bottom, left]: [f32; 4], body: El) -> El {
    col().key(key.to_string()).items_center().scroll(ScrollSpec::default()).scroll_margin(top.max(bottom) + 40.0).transition(parts::arriving()).child(
        col().key("inner").w_full().max_w(COLUMN + left + right + 32.0).pt(top + 16.0).pb(bottom + 28.0).pl(left + 16.0).pr(right + 16.0).gap(22.0).child(body),
    )
}

const TABS: [(Tab, &Icon); 3] = [(Tab::Devices, &icons::USB), (Tab::Receivers, &icons::MONITOR), (Tab::Settings, &icons::SLIDERS)];

fn tab(s: &App, l: &Look, (tab, glyph): (Tab, &'static Icon)) -> El {
    let name = tab.name();
    let on = s.tab == tab;
    let ink = if on { l.ink } else { l.dim };
    let mark = el().key("mark").size(60.0, 32.0).center().radius(16.0).fill(if on { l.violet.alpha(0.2) } else { rune::Color::TRANSPARENT }).motion(parts::SNAP)
        .child(icon(glyph, 22.0).key("icon").color(if on { l.violet } else { l.dim }));
    let mark = if tab == Tab::Settings && s.settings.newer.is_some() { mark.child(el().key("dot").size(8.0, 8.0).radius(4.0).fill(l.violet).absolute(39.0, 4.0)) } else { mark };
    let e = col().key(name).role("tab").label(name).checked(on).focusable(true).press(l.press).radius(18.0).items_center().justify_center().gap(4.0)
        .on_press(move |s: &mut App| s.tab = tab)
        .child(mark)
        .child(text(name).key("name").font(parts::TAB).color(ink).a11y_hidden());
    if on { e.autofocus() } else { e }
}

/// How high [`bar`] is.
const BAR: f32 = 73.0;

/// The tabs along the bottom, on a phone.
fn bar(s: &App, l: &Look, [_, right, bottom, left]: [f32; 4]) -> El {
    col().key("bar").role("tablist").label("Pages").w_full().fill(l.base).child(el().key("edge").w_full().h(1.0).fill(l.line).a11y_hidden()).child(
        row().key("tabs").w_full().pl(left + 8.0).pr(right + 8.0).pt(6.0).pb(bottom + 6.0).gap(4.0).children(TABS.map(|t| tab(s, l, t).grow(1.0).flex_basis(0.0).h(60.0))),
    )
}

/// The tabs along the side, where there is room.
fn rail(s: &App, l: &Look, [top, _, bottom, left]: [f32; 4]) -> El {
    col().key("rail").role("tablist").label("Pages").h_full().pl(left + 12.0).pr(12.0).pt(top + 18.0).pb(bottom + 12.0).gap(8.0).items_center()
        .child(icon(&icons::MARK, 40.0).key("mark").a11y_hidden())
        .child(el().key("space").h(8.0))
        .children(TABS.map(|t| tab(s, l, t).size(88.0, 64.0)))
}

/// What a tab is about.
fn header(l: &Look, title: &str, about: &str, end: Option<El>) -> El {
    row().key("header").w_full().min_h(56.0).px(6.0).gap(12.0).center_y()
        .child(
            col().key("words").grow(1.0).shrink().gap(2.0)
                .child(text(title).key("title").role("heading").font(parts::TITLE).color(l.ink).wrap())
                .children((!about.is_empty()).then(|| text(about).key("about").font(parts::SMALL).color(l.dim).wrap())),
        )
        .children(end)
}

/// A page over the tabs. The focus stays in it, and goes back to what opened it.
fn open(s: &App, l: &Look, i: usize, p: &Page, edges: [f32; 4]) -> El {
    let (title, body) = match p {
        Page::Device { busid } => devices::page(s, l, busid),
        Page::Receiver { id } => receivers::page(s, l, id),
        Page::Code => receivers::code(s, l),
        Page::Name => settings::name(s, l),
        Page::Log => settings::log(s, l),
    };
    let [top, right, bottom, left] = edges;
    let head = row().key("head").w_full().max_w(COLUMN + left + right + 32.0).pt(top + 8.0).pb(4.0).pl(left + 8.0).pr(right + 16.0).gap(12.0).center_y()
        .child(quiet(l, "back", "Back", &icons::ARROW_LEFT).on_press(|s: &mut App, tx: &mut Tx| s.back(tx)))
        .child(text(title.clone()).key("title").role("heading").font(parts::HEAD).color(l.ink).grow(1.0).shrink().truncate());
    col().key(format!("page{i}")).role("dialog").label(title).absolute(0.0, 0.0).w_full().h_full().fill(l.base).items_center().directional_focus().transition(parts::arriving())
        .modal_tx(false, |s: &mut App, tx: &mut Tx| s.back(tx))
        .child(head)
        .child(scrolling("page", [0.0, right, bottom, left], body).w_full().grow(1.0).min_h(0.0))
}

fn question(l: &Look, q: &Question, [top, right, bottom, left]: [f32; 4]) -> El {
    let actions = row().key("actions").w_full().pt(8.0).gap(10.0).justify_end().flex_wrap()
        .child(button(l, "no", "Cancel", None, Tone::Plain).autofocus().on_press(|s: &mut App| s.question = None))
        .child(button(l, "yes", q.yes, None, if q.danger { Tone::Danger } else { Tone::Main }).on_press(|s: &mut App| {
            if let Some(q) = s.question.take() {
                (q.then)(s);
            }
        }));
    let card = col().key("card").w_full().max_w(440.0).padding(24.0).gap(10.0).radius(26.0).fill(if l.dark { rune::Color::srgb(0x24212b) } else { rune::Color::WHITE })
        .child(text(q.title.clone()).key("title").font(parts::HEAD).color(l.ink).wrap())
        .child(text(q.detail.clone()).key("detail").font(parts::BODY).color(l.dim).wrap())
        .child(actions);
    col().key("question").role("alertdialog").label(q.title.clone()).absolute(0.0, 0.0).w_full().h_full().center().fill(rune::Color::BLACK.alpha(0.55)).directional_focus().transition(parts::arriving())
        .pt(top + 20.0).pr(right + 20.0).pb(bottom + 20.0).pl(left + 20.0)
        .modal(true, |s: &mut App| s.question = None)
        .child(card)
}

/// Says how something went, above the tabs, for a moment.
fn note(l: &Look, n: &Note, [_, right, bottom, left]: [f32; 4], above: f32) -> El {
    let id = n.id;
    let body = row().key("note").role(if n.bad { "alert" } else { "status" }).max_w(COLUMN).min_h(52.0).px(18.0).py(12.0).gap(12.0).center_y().radius(16.0)
        .fill(if l.dark { rune::Color::srgb(0x302c39) } else { rune::Color::srgb(0x2a2733) })
        .on_press(move |s: &mut App| s.notes.retain(|n| n.id != id))
        .focusable(false)
        .child(icon(if n.bad { &icons::CIRCLE_ALERT } else { &icons::CHECK }, 21.0).key("icon").color(rune::Color::srgb(if n.bad { 0xff9c9c } else { 0x5fdca0 })))
        .child(text(n.what.clone()).key("what").font(parts::BODY).color(rune::Color::srgb(0xf2f0f6)).shrink().wrap());
    col().key(format!("note{id}")).absolute(0.0, 0.0).w_full().h_full().justify_end().items_center().transition(parts::arriving())
        .pl(left + 16.0).pr(right + 16.0).pb(bottom + above + 16.0).child(body)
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
