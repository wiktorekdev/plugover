//! How the Automations page looks: the list at the left, the canvas and its cards.

use super::{App, Hit, Load, Place, Pop, What, blocks, choose, plan::{self, ELSE, END, FOOT, GAP, GROUP, HEAD, PAD, ROW, WIDTH}};
use crate::{
    automations::{self as auto, Automation, Doing, Power, Step, When, Which},
    window::{devices::picture, icons, look::{self, Look, switch}},
};
use rune::{Color, Cursor, Drag, El, Icon, Key, KeyEvent, PixelsWrap, PointerPress, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Menu, MenuItem};
use std::sync::OnceLock;

const SIDE: f32 = 168.0;
const VALUE: TextStyle = TextStyle::new(13.5, 600.0);

/// The key of a value on a card, which its panel opens under.
pub fn value_key(p: &Pop) -> String {
    let place = p.place.as_ref().map(|p| p.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("."));
    let ask = if p.ask > 0 { format!("-and-{}", p.ask) } else { String::new() };
    format!("value-{}-{}{ask}{}", p.id, place.unwrap_or_else(|| "start".into()), if p.what == What::Back { "-back" } else { "" })
}

/// What a block is called in the list at the left.
pub fn name(load: &Load) -> &'static str {
    match load {
        Load::When(w) => match w {
            When::Running { game: true, .. } => "Playing",
            When::Running { game: false, .. } => "Program open",
            When::Streaming { .. } => "Streaming",
            When::Time { .. } => "Time of day",
            When::Plugged { .. } => "Plugged in",
            When::Unplugged { .. } => "Unplugged",
            When::Online { .. } => "Sender online",
            When::Offline { .. } => "Sender offline",
            When::Battery { .. } => "Low battery",
            When::Charging { .. } => "Charging",
            When::Script(_) => "Script",
            When::Shortcut { .. } => "Shortcut",
            When::Wake => "PC wakes up",
            When::Start => "Signing in",
        },
        Load::Step(s) => match s {
            Step::Connect { .. } => "Connect",
            Step::Disconnect { .. } => "Disconnect",
            Step::Reconnect { .. } => "Reconnect",
            Step::Open { .. } => "Open",
            Step::Close { .. } => "Close",
            Step::Script { .. } => "Run a script",
            Step::Volume { .. } => "Volume",
            Step::Output { .. } => "Sound output",
            Step::Power { .. } => "Lock or sleep",
            Step::Notify { .. } => "Notify",
            Step::Web { .. } => "Web request",
            Step::Wait { .. } => "Wait",
            Step::Until { .. } => "Wait until",
            Step::If { other: None, .. } => "If",
            Step::If { .. } => "If / else",
        },
        Load::Card(_) => "",
    }
}

pub fn sign(load: &Load) -> &'static Icon {
    match load {
        Load::When(w) => match w {
            When::Running { game: true, .. } => &icons::GAMEPAD,
            When::Running { .. } => &icons::APP_WINDOW,
            When::Streaming { .. } => &icons::RADIO,
            When::Time { .. } => &icons::CLOCK,
            When::Plugged { .. } => &icons::USB,
            When::Unplugged { .. } => &icons::UNPLUG,
            When::Online { .. } => &icons::SERVER,
            When::Offline { .. } => &icons::SERVER_OFF,
            When::Battery { .. } => &icons::BATTERY_LOW,
            When::Charging { .. } => &icons::BATTERY_CHARGING,
            When::Script(_) => &icons::TERMINAL,
            When::Shortcut { .. } => &icons::KEYBOARD,
            When::Wake => &icons::POWER,
            When::Start => &icons::MONITOR,
        },
        Load::Step(s) => match s {
            Step::Connect { .. } => &icons::USB,
            Step::Disconnect { .. } => &icons::UNPLUG,
            Step::Reconnect { .. } => &icons::REFRESH_CW,
            Step::Open { .. } => &icons::APP_WINDOW,
            Step::Close { .. } => &icons::X,
            Step::Script { .. } => &icons::TERMINAL,
            Step::Volume { .. } => &icons::VOLUME,
            Step::Output { .. } => &icons::HEADPHONES,
            Step::Power { .. } => &icons::MOON,
            Step::Notify { .. } => &icons::BELL,
            Step::Web { .. } => &icons::GLOBE,
            Step::Wait { .. } => &icons::CLOCK,
            Step::Until { .. } => &icons::HOURGLASS,
            Step::If { .. } => &icons::FORK,
        },
        Load::Card(_) => &icons::LIST,
    }
}

pub fn back(b: Option<u32>) -> String {
    match b {
        None => "leave it as it is".into(),
        Some(0) => "undo right away".into(),
        Some(s) => format!("undo after {}", auto::long(s)),
    }
}

/// With a capital letter, where it begins something.
pub fn capital(words: &str) -> String {
    let mut rest = words.chars();
    rest.next().map(|c| c.to_uppercase().chain(rest).collect()).unwrap_or_default()
}

/// What undoing a step does; none when there is nothing to undo.
pub fn undoing(s: &Step) -> Option<String> {
    if !s.ready() {
        return None;
    }
    let value = step_value(s)?;
    Some(match s {
        Step::Connect { .. } => format!("Returns {value}"),
        Step::Disconnect { .. } => format!("Connects {value} again"),
        Step::Open { .. } => format!("Closes {value}"),
        Step::Close { .. } => format!("Opens {value} again"),
        Step::Volume { .. } => "Sets the volume as it was".into(),
        Step::Output { .. } => "Puts the sound back where it was".into(),
        Step::Script { then: Some(then), .. } if !then.path.is_empty() => format!("Runs {}", file(&then.path)),
        _ => return None,
    })
}

/// When what started a card is over.
pub fn over(when: &When) -> String {
    match when {
        When::Running { .. } => "When it closes".into(),
        When::Time { to, .. } => format!("At {}", auto::clock(*to)),
        When::Plugged { .. } => "When unplugged".into(),
        When::Unplugged { .. } => "When plugged in".into(),
        When::Online { .. } => "When it goes offline".into(),
        When::Offline { .. } => "When it is back".into(),
        When::Charging { .. } => "When charging ends".into(),
        _ => "When it ends".into(),
    }
}

/// A step's first word on a card.
fn word(s: &Step) -> &'static str {
    match s {
        Step::Script { .. } => "Run",
        Step::Web { .. } => "Call",
        Step::Output { .. } => "Sound to",
        Step::Power { .. } => "PC",
        Step::If { .. } => "If",
        s => name(&Load::Step(s.clone())),
    }
}

pub fn file(path: &str) -> &str {
    path.rsplit(if cfg!(windows) { &['/', '\\'][..] } else { &['/'] }).next().unwrap_or(path)
}

/// The value of a step as its card shows it; none while nothing is chosen.
fn step_value(s: &Step) -> Option<String> {
    let device = |d: &Option<Which>| d.as_ref().map(|d| d.title().to_string());
    match s {
        Step::Disconnect { device: Some(Which::Any) } => Some("every device".into()),
        Step::Connect { device: d } | Step::Disconnect { device: d } | Step::Reconnect { device: d } => device(d),
        Step::Open { program } | Step::Close { program } => program.as_ref().map(|p| p.name.clone()),
        Step::Script { script, .. } => (!script.path.is_empty()).then(|| file(&script.path).into()),
        Step::Output { speakers } => speakers.as_ref().map(|s| s.name.clone()),
        Step::Volume { percent: 0 } => Some("mute".into()),
        Step::Volume { percent } => Some(format!("{percent}%")),
        Step::Power { to } => Some(match to { Power::Lock => "Lock the screen", Power::Sleep => "Sleep", Power::Off => "Shut down" }.into()),
        Step::Notify { text } => (!text.is_empty()).then(|| text.clone()),
        Step::Web { url } => (!url.is_empty()).then(|| url.split_once("://").map_or(url.as_str(), |(_, u)| u).into()),
        Step::Wait { seconds } => Some(auto::long(*seconds)),
        // What it asks is on rows of its own.
        Step::If { .. } | Step::Until { .. } => None,
    }
}

/// What is asked, as a card shows it: a device's name may be cut short, what is asked about it not.
fn asked(when: &When) -> Option<(String, String)> {
    let whole = |s: String| (s, String::new());
    when.ready().then(|| match when {
        When::Running { program: Some(p), .. } => (p.name.clone(), "is open".into()),
        When::Streaming { source: None } => whole("something streams".into()),
        When::Streaming { source: Some(s) } => whole(format!("{s} streams")),
        When::Time { from, to, days } => whole(format!("{} to {}{}", auto::clock(*from), auto::clock(*to), if *days == [true; 7] { String::new() } else { format!(", {}", auto::days(days)) })),
        When::Script(s) => (file(&s.path).into(), "succeeds".into()),
        When::Battery { device: Some(d), under } => (d.title().into(), format!("under {under}%")),
        When::Online { sender: Some(s) } => (s.name.clone(), "is online".into()),
        When::Offline { sender: Some(s) } => (s.name.clone(), "is offline".into()),
        When::Unplugged { device: Some(d) } => (d.title().into(), "is unplugged".into()),
        when => match when.device() {
            Some(d) => (d.title().into(), when.to_string().strip_prefix(d.title()).unwrap_or_default().trim_start().into()),
            None => whole(when.to_string()),
        },
    })
}

/// The value of what starts a card, and the smaller words under it.
fn start_value(w: &When) -> (Option<String>, String) {
    let device = |d: &Option<Which>| d.as_ref().map(|d| d.title().to_string());
    let under = name(&Load::When(w.clone())).to_string();
    match w {
        When::Running { program, .. } => (program.as_ref().map(|p| p.name.clone()), under),
        When::Streaming { source } => (Some(source.clone().unwrap_or_else(|| "Any app".into())), under),
        When::Time { from, to, days } => (Some(format!("{} to {}", auto::clock(*from), auto::clock(*to))), format!("{under}, {}", auto::days(days))),
        When::Plugged { device: d } | When::Unplugged { device: d } | When::Charging { device: d } => (device(d), under),
        When::Online { sender } | When::Offline { sender } => (sender.as_ref().map(|s| s.name.clone()), under),
        When::Battery { device: d, under: level } => (device(d), format!("Under {level}%")),
        When::Shortcut { keys } => ((!keys.is_empty()).then(|| auto::keys(keys)), under),
        When::Script(s) => ((!s.path.is_empty()).then(|| file(&s.path).into()), under),
        When::Wake | When::Start => (None, "Power".into()),
    }
}

impl App {
    /// Something here streams, or did lately.
    pub fn streams(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.session || s.watching)
            || self.automations.list.iter().any(|a| matches!(a.when, Some(When::Streaming { .. })))
    }

    /// Streaming apps by the name their streams are reported under.
    pub fn stream_sources(&self) -> Vec<(String, String)> {
        let mut known: Vec<(String, String)> = self.settings.sources();
        for s in self.status.iter().flat_map(|s| &s.sessions) {
            if !known.iter().any(|(id, _)| id == s) {
                known.push((s.clone(), s.clone()));
            }
        }
        known
    }
}

pub fn page(s: &App, l: &Look, layer: &mut Vec<El>) -> El {
    if s.automations.moving.is_none() {
        choose::overlay(s, l, layer);
        menu(s, l, layer);
    }
    // It is above everything while it moves, so it can also go over the list at the left.
    if let Some(m) = &s.automations.moving {
        let what = match m.load {
            Load::Card(id) => s.card(id).map(|a| card(s, l, a).shadow(14.0, 34.0, Color::BLACK.alpha(if l.dark { 0.55 } else { 0.2 })).cursor(Cursor::Grabbing)),
            _ => Some(carried(s, l, &m.load)),
        };
        let gone = !m.fresh && s.over_list(m.at);
        layer.extend(what.map(|e| e.absolute(m.at[0] - m.grip[0], m.at[1] - m.grip[1])).map(|e| if gone { e.border(1.5, l.danger) } else { e }));
    }
    row().key("editor").w_full().h_full().min_h(0.0)
        .key_layer(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let undo = s.automations.pop.is_none() && s.automations.moving.is_none() && ev.key == Key::Command('z') && !ev.mods.shift && s.undo();
            if undo {
                tx.instant();
            }
            undo
        })
        .child(side(s, l))
        .child(canvas(s, l))
}

/// What can be put on the canvas.
fn side(s: &App, l: &Look) -> El {
    let mut list = col().key("blocks").w_full().px(8.0).pt(14.0).pb(24.0).gap(1.0);
    for (i, (title, of)) in blocks(s.streams()).into_iter().enumerate() {
        list = list.child(text(title).key(title).font(look::SMALL).color(l.dim).pl(8.0).pb(5.0).pt(if i == 0 { 0.0 } else { 14.0 }));
        list = list.children(of.into_iter().map(|load| {
            let what = name(&load);
            let (drag, press) = (load.clone(), load.clone());
            row().key(format!("new-{title}-{what}")).role("button").label(what).focusable(true).cursor(Cursor::Grab).w_full().h(32.0).px(8.0).gap(10.0).center_y().radius(8.0).hover(l.hover)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    tx.instant();
                    s.drag_new(&drag, d);
                })
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    tx.instant();
                    s.add(&press);
                })
                .child(icon(sign(&load), 17.0).key("icon").color(l.dim))
                .child(text(what).key("name").font(look::STRONG).color(l.ink).a11y_hidden())
        }));
    }
    let moving = s.automations.moving.as_ref().filter(|m| !m.fresh);
    let mut side = el().key("side").w(SIDE).h_full().child(col().key("scroll").w_full().h_full().scroll(ScrollSpec::default()).scroll_edge_fade(28.0).opacity(if moving.is_some() { 0.0 } else { 1.0 }).child(list));
    if let Some(m) = moving {
        let over = s.over_list(m.at);
        let (near, ink) = (l.danger.alpha(if over { 0.26 } else { 0.12 }), l.danger.alpha(if over { 1.0 } else { 0.8 }));
        side = side.child(
            // It fades out towards the canvas, where nothing is deleted.
            col().key("trash").absolute(0.0, 0.0).w_full().h_full().center().gap(8.0).linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, near), (1.0, l.danger.alpha(0.0))])
                .child(icon(&icons::TRASH_2, 20.0).key("icon").color(ink))
                .child(text("Drop to delete").key("text").font(look::STRONG).color(ink)),
        );
    }
    side
}

/// A small dot in each corner of a square, for the whole canvas.
fn dots(l: &Look) -> &'static rune::Pixels {
    static DOTS: OnceLock<[rune::Pixels; 2]> = OnceLock::new();
    let both = DOTS.get_or_init(|| {
        [255u8, 0].map(|ink| {
            const N: usize = 40;
            let mut rgba = Vec::with_capacity(N * N * 4);
            for y in 0..N {
                for x in 0..N {
                    let from = |v: usize| (v as f32 + 0.5 - N as f32 / 2.0).powi(2);
                    let near = (2.6 - (from(x) + from(y)).sqrt()).clamp(0.0, 1.0);
                    rgba.extend([ink, ink, ink, (near * if ink > 0 { 20.0 } else { 26.0 }) as u8]);
                }
            }
            rune::Pixels::from_rgba(N as u32, N as u32, rgba)
        })
    });
    &both[usize::from(!l.dark)]
}

fn canvas(s: &App, l: &Look) -> El {
    let a = &s.automations;
    let far = |f: fn(&Automation) -> f32| a.list.iter().map(f).fold(0.0, f32::max);
    let (right, bottom) = (far(|a| a.at[0] + WIDTH), far(|a| a.at[1] + plan::card_height(a)));
    // While something is moved, there is room to move it further.
    let room = if a.moving.is_some() { 400.0 } else { 24.0 };
    let (w, h) = ((right + room).max(a.view[2]), (bottom + room).max(a.view[3]));
    let drag = |s: &mut App, d: &mut Drag, tx: &mut Tx| {
        tx.instant();
        s.drag_canvas(d, tx);
    };
    let mut all = el().key("all").size(w, h).cursor(Cursor::Grab)
        .pixels_wrap(dots(l), [0.0, 0.0, 20.0, 20.0], PixelsWrap::Repeat)
        .on_layout_tx(|s: &mut App, [x, y, _, _], tx| {
            tx.instant();
            s.automations.origin = [x, y];
        })
        .on_drag(drag).claims_drag_axis(true)
        .on_secondary_press(|s: &mut App, p: PointerPress, _: &mut Tx| {
            let at = [p.x, p.y];
            let found = s.card_at(s.on_canvas(at)).map(|(a, y)| (a.id, plan::hit(a, y)));
            s.automations.menu = found.map(|(id, hit)| (id, if let Hit::Step(place) = hit { Some(place) } else { None }, at));
        });
    let carried = a.moving.as_ref().and_then(|m| if let Load::Card(id) = m.load { Some(id) } else { None });
    for card in a.list.iter().filter(|a| Some(a.id) != carried) {
        all = all.child(self::card(s, l, card));
    }
    let empty = a.list.is_empty() && a.loaded && a.moving.is_none();
    el().key("board").grow(1.0).min_w(0.0).h_full()
        .on_layout_tx(|s: &mut App, r, tx| {
            tx.instant();
            s.automations.view = r;
        })
        .child(el().key("canvas").w_full().h_full().scroll_xy()
            // A row is pressed, or dragged once the pointer moves. One element can only take a drag
            // over from it when it goes sideways, so another takes those up and down.
            .child(el().key("upright").size(w, h).on_drag(drag).claims_drag_axis(false).child(all)))
        .children(empty.then(|| {
            col().key("empty").absolute(0.0, 0.0).w_full().h_full().center().gap(5.0)
                .child(text("Nothing happens by itself yet").key("title").font(look::HEAD).color(l.ink))
                .children(["Drag something from Starts when to here,", "then what should be done under it."].map(|line| text(line).key(line).font(look::BODY).color(l.dim)))
        }))
}

fn sheet(l: &Look) -> Color {
    if l.dark { Color::srgb(0x1f1d24) } else { Color::WHITE }
}

fn card(s: &App, l: &Look, a: &Automation) -> El {
    let doing = s.card_doing(a.id);
    let running = doing.is_some_and(|d| d.running);
    let to = s.automations.moving.as_ref().and_then(|m| m.to.as_ref()).filter(|(id, _)| *id == a.id);
    let step_to = to.filter(|_| matches!(s.automations.moving.as_ref().map(|m| &m.load), Some(Load::Step(_)))).map(|(_, p)| p.as_slice());
    let loose = a.when.is_none();
    let steps = list(s, l, a, &a.steps, &mut Vec::new(), step_to, doing);
    let mut c = col().key(format!("card-{}", a.id)).absolute(a.at[0], a.at[1]).w(WIDTH).radius(12.0).fill(sheet(l));
    c = if loose {
        c.border(1.0, l.ink.alpha(0.2)).border_dash(4.0, 4.0)
    } else if to.is_some() && step_to.is_none() {
        c.border(1.5, l.violet)
    } else if running {
        c.border(1.0, l.violet.alpha(0.6))
    } else {
        c.border(1.0, l.line)
    };
    // It is read and pressed the same when it is off, only fainter.
    let faint = if a.on || loose { 1.0 } else { 0.45 };
    if let Some(when) = &a.when {
        c = c.child(head(s, l, a, when, doing, faint)).child(l.rule("rule"));
    }
    c = c.child(steps.key("steps").px(PAD).py(PAD).opacity(faint));
    if plan::has_foot(a) {
        let pop = Pop { id: a.id, place: None, ask: 0, what: What::Back };
        c = c.child(l.rule("foot-rule")).child(
            row().key("foot").w_full().h(FOOT - 1.0).px(PAD).center_y().opacity(faint).child(opens(l, row().w_full().h(FOOT - 9.0).pl(8.0).pr(10.0).gap(8.0).center_y()
                .child(el().key("sign").size(20.0, 20.0).center().child(icon(&icons::ROTATE_CCW, 15.0).key("icon").color(l.dim)))
                .child(row().key("words").grow(1.0).center_y().gap(6.0).shrink().min_w(0.0)
                    .child(text(a.when.as_ref().map(over).unwrap_or_default()).key("text").font(look::SMALL).color(l.dim))
                    .child(value(l, Some((back(a.back), String::new())), look::SMALL))), pop, "When it is over".into()).help("Undoing gives connected devices back, closes the programs it opened and sets the volume as it was.")),
        );
    }
    c
}

/// A whole row that opens the choice of its value. All of it lights up, so every row looks alike
/// however long its words are, and the arrows are under each other.
fn opens(l: &Look, r: El, pop: Pop, label: String) -> El {
    r.key(value_key(&pop)).role("button").label(label).focusable(true).cursor(Cursor::Pointer).radius(8.0).hover(l.hover)
        .on_press(move |s: &mut App| s.open_row(pop.clone()))
        .child(icon(&icons::CHEVRON_DOWN, 12.0).key("arrow").color(l.dim.alpha(0.7)))
}

/// A value, and what follows it that is not cut short.
fn value(l: &Look, now: Option<(String, String)>, font: TextStyle) -> El {
    let ink = if now.is_some() { l.ink } else { l.violet };
    let (shown, rest) = now.unwrap_or_else(|| ("Choose".into(), String::new()));
    row().key("value").center_y().gap(5.0).shrink().min_w(0.0)
        .child(text(shown).key("text").font(font).color(ink).shrink().min_w(0.0).truncate())
        .children((!rest.is_empty()).then(|| text(rest).key("rest").font(font).color(ink)))
}

fn head(s: &App, l: &Look, a: &Automation, when: &When, doing: Option<&Doing>, faint: f32) -> El {
    let (now, under) = start_value(when);
    let now = now.map(|n| if matches!(when.device(), Some(Which::Any)) || matches!(when, When::Running { .. }) { capital(&n) } else { n });
    let load = Load::When(when.clone());
    let own = match when {
        When::Running { program: Some(p), .. } => choose::program_picture(s, &p.id, if p.id.starts_with("steam:") { 36.0 } else { 26.0 }),
        When::Plugged { device: Some(Which::One(d)) } | When::Unplugged { device: Some(Which::One(d)) } | When::Battery { device: Some(Which::One(d)), .. } | When::Charging { device: Some(Which::One(d)) } => Some(picture(l, d.kind, 26.0)),
        When::Streaming { source: Some(source) } => Some(icon(icons::app(source), 24.0).key("app").color(l.ink)),
        _ => None,
    };
    let cover = el().key("cover").size(36.0, 36.0).radius(8.0).center().fill(l.violet.alpha(0.13)).opacity(faint).child(own.unwrap_or_else(|| icon(sign(&load), 19.0).key("icon").color(l.violet)));
    let problem = doing.and_then(|d| d.problems.iter().find(|(place, _)| place.is_empty())).map(|(_, why)| why.clone());
    let running = doing.is_some_and(|d| d.running);
    let title = match when {
        When::Wake => text("This PC wakes up").key("title").font(VALUE).color(l.ink),
        When::Start => text("You sign in").key("title").font(VALUE).color(l.ink),
        _ => value(l, now.map(|n| (n, String::new())), VALUE),
    };
    let (note, ink) = match (&problem, running) {
        (Some(why), _) => (why.clone(), l.danger),
        (None, true) => ("Running".into(), l.good),
        (None, false) => (under, l.dim),
    };
    let mut note = text(note).key("under").font(look::SMALL).color(ink).truncate();
    if let Some(why) = problem {
        note = note.hit().help(why);
    }
    let id = a.id;
    let mut buttons = row().key("buttons").gap(6.0).center_y();
    if !a.steps.is_empty() {
        let (what, i) = if running { ("Stop", &icons::SQUARE) } else { ("Try it", &icons::PLAY) };
        buttons = buttons.child(
            el().key("try").role("button").label(what).help(what).focusable(true).cursor(Cursor::Pointer).size(26.0, 28.0).center().radius(8.0).hover(l.press)
                .on_press(move |s: &mut App| s.try_out(id))
                .child(icon(i, 14.0).key("icon").color(l.dim)),
        );
    }
    buttons = buttons.child(switch(l, "on", if a.on { "Turn off" } else { "Turn on" }, a.on, true, move |s, _| s.change(|list| if let Some(a) = list.iter_mut().find(|a| a.id == id) { a.on = !a.on })));
    let about = row().grow(1.0).shrink().min_w(0.0).h(HEAD - 11.0).pl(4.0).pr(8.0).gap(10.0).center_y()
        .child(cover)
        .child(col().key("words").grow(1.0).shrink().min_w(0.0).gap(1.0).opacity(faint).child(row().key("line").w_full().min_w(0.0).child(title)).child(note));
    let about = if matches!(when, When::Wake | When::Start) { about.key("about") } else { opens(l, about, Pop { id, place: None, ask: 0, what: What::Value }, name(&load).into()) };
    row().key("head").w_full().h(HEAD - 1.0).pl(5.0).pr(11.0).gap(6.0).center_y().child(about).child(buttons)
}

fn slot(l: &Look) -> El {
    el().key("slot").w_full().h(ROW - 2.0).my(1.0).radius(8.0).fill(l.accent.alpha(if l.dark { 0.22 } else { 0.12 })).border(1.5, l.violet.alpha(0.6))
}

/// The steps of a list, and the room for one that would land in it.
fn list(s: &App, l: &Look, a: &Automation, steps: &[Step], place: &mut Place, to: Option<&[usize]>, doing: Option<&Doing>) -> El {
    // It lands here when only its number in this list is left.
    let here = to.and_then(|to| if let [n] = to { Some(*n) } else { None });
    let mut c = col().w_full();
    if steps.is_empty() && here.is_none() {
        return c.child(row().key("none").h(ROW).px(9.0).center_y().child(text("Drop something here").key("text").font(look::SMALL).color(l.dim.alpha(0.75))));
    }
    for (i, step) in steps.iter().enumerate() {
        if here == Some(i) {
            c = c.child(slot(l));
        }
        place.push(i);
        let inside = to.and_then(|to| match to {
            [n, rest @ ..] if *n == i && !rest.is_empty() => Some(rest),
            _ => None,
        });
        c = c.child(self::step(s, l, a, step, place, inside, doing));
        place.pop();
    }
    if here.is_some_and(|n| n >= steps.len()) {
        c = c.child(slot(l));
    }
    c
}

/// The first row of a step: its sign, its word and its value.
fn line(s: &App, l: &Look, step: &Step, pop: Option<Pop>, problem: Option<String>) -> El {
    let (group, ask) = (matches!(step, Step::If { .. }), step.ask());
    let own = match step {
        Step::Connect { device: Some(Which::One(d)) } | Step::Disconnect { device: Some(Which::One(d)) } | Step::Reconnect { device: Some(Which::One(d)) } => Some(picture(l, d.kind, 20.0)),
        Step::Open { program: Some(p) } | Step::Close { program: Some(p) } => choose::program_picture(s, &p.id, 20.0),
        _ => None,
    };
    let sign = own.unwrap_or_else(|| icon(sign(&Load::Step(step.clone())), 17.0).key("icon").color(if group { l.violet } else { l.dim }));
    let now = ask.map_or_else(|| step_value(step).map(|n| (n, String::new())), |a| asked(&a.when));
    let mut r = row().key("line").w_full().h(if group { GROUP } else { ROW }).pl(8.0).pr(10.0).gap(8.0).center_y()
        .child(el().key("sign").size(20.0, 20.0).center().child(sign))
        .child(row().key("words").grow(1.0).shrink().min_w(0.0).gap(6.0).center_y()
            .child(text(word(step)).key("word").font(look::BODY).color(l.dim))
            .child(value(l, now, VALUE)));
    if let Some(why) = problem {
        r = r.child(el().key("problem").size(24.0, 24.0).center().hit().label(why.clone()).help(why).child(icon(&icons::CIRCLE_ALERT, 16.0).key("icon").color(l.danger)));
    }
    match pop {
        Some(pop) => opens(l, r, pop, word(step).into()),
        None => r,
    }
}

/// The rows for what else a step asks.
fn more(l: &Look, step: &Step, pop: &Pop) -> Vec<El> {
    let Some(ask) = step.ask() else { return Vec::new() };
    let word = if ask.any { "or" } else { "and" };
    ask.also.iter().enumerate().map(|(n, when)| {
        let r = row().w_full().h(ROW).pl(8.0).pr(10.0).gap(8.0).center_y()
            .child(el().key("sign").size(20.0, 20.0))
            .child(row().key("words").grow(1.0).shrink().min_w(0.0).gap(6.0).center_y()
                .child(text(word).key("word").font(look::BODY).color(l.dim))
                .child(value(l, asked(when), VALUE)));
        opens(l, r, Pop { ask: n + 1, ..pop.clone() }, word.into())
    }).collect()
}

fn step(s: &App, l: &Look, a: &Automation, step: &Step, place: &mut Place, to: Option<&[usize]>, doing: Option<&Doing>) -> El {
    let pop = Pop { id: a.id, place: Some(place.clone()), ask: 0, what: What::Value };
    let problem = doing.and_then(|d| d.problems.iter().find(|(p, _)| p == place)).map(|(_, why)| why.clone());
    let now = doing.is_some_and(|d| d.step.as_ref() == Some(place));
    let lit = l.accent.alpha(if l.dark { 0.25 } else { 0.12 });
    let more = more(l, step, &pop);
    let line = line(s, l, step, Some(pop), problem);
    let key = format!("step-{}", place.last().copied().unwrap_or(0));
    let parts = step.parts();
    if parts.is_empty() {
        let e = col().key(key).w_full().radius(8.0).child(line).children(more);
        return if now { e.fill(lit).border(1.5, l.violet) } else { e };
    }
    let mut c = col().key("group").w_full().radius(10.0).fill(if now { lit } else { l.ink.alpha(0.045) }).pb(END).child(line).children(more);
    for (n, part) in parts.into_iter().enumerate() {
        if n > 0 {
            c = c.child(row().key("else").h(ELSE).pl(38.0).center_y().child(text("else").key("text").font(look::BODY).color(l.dim)));
        }
        place.push(n);
        let inside = to.and_then(|to| match to {
            [p, rest @ ..] if *p == n => Some(rest),
            _ => None,
        });
        c = c.child(row().key(format!("part-{n}")).w_full().pl(17.0).pr(PAD)
            .child(el().key("rail").w(1.5).fill(l.violet.alpha(0.4)))
            .child(list(s, l, a, part, place, inside, doing).key("list").grow(1.0).shrink().min_w(0.0).pl(7.0)));
        place.pop();
    }
    el().key(key).w_full().py(GAP).child(c)
}

/// What is under the pointer on its way to a card.
fn carried(s: &App, l: &Look, load: &Load) -> El {
    let inside = match load {
        Load::Step(step) => line(s, l, step, None, None),
        load => row().h(ROW).pl(8.0).pr(14.0).gap(10.0).center_y()
            .child(icon(sign(load), 17.0).key("icon").color(l.violet))
            .child(text(name(load)).key("name").font(VALUE).color(l.ink)),
    };
    el().key("carried").w(240.0).radius(10.0).fill(if l.dark { Color::srgb(0x2a2732) } else { Color::WHITE }).border(1.0, l.line).shadow(14.0, 34.0, Color::BLACK.alpha(if l.dark { 0.55 } else { 0.2 })).cursor(Cursor::Grabbing).child(inside)
}

/// The menu of a card or a step.
fn menu(s: &App, l: &Look, layer: &mut Vec<El>) {
    let Some((id, place, at)) = s.automations.menu.clone() else { return };
    let (p1, p2) = (place.clone(), place.clone());
    let what = if place.is_some() { "step" } else { "card" };
    let mut menu = Menu::new("block-menu").label(format!("Options for this {what}")).at(at[0], at[1]).open(true)
        .on_close(|s: &mut App| s.automations.menu = None)
        .item(MenuItem::new("Duplicate").icon(&icons::COPY).on_select(move |s: &mut App| {
            s.automations.menu = None;
            s.duplicate(id, p1.as_ref());
        }));
    if place.is_none() {
        menu = menu.item(MenuItem::new("Copy as text").icon(&icons::FILE).on_select_tx(move |s: &mut App, tx: &mut Tx| {
            s.automations.menu = None;
            s.copy_card(id, tx);
        }));
    }
    menu.item(MenuItem::new("Delete").icon(&icons::TRASH_2).danger(true).on_select(move |s: &mut App| {
            s.automations.menu = None;
            s.remove(id, p2.as_ref());
        }))
        .build_overlay(&l.k, layer);
}
