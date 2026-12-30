//! Choosing the value of something on a card, in a small panel under it.

use super::{App, Load, Pictures, Pop, What, plan};
use crate::{
    automations::{self as auto, Device, Named, Power, Program, Script, Step, When, Which},
    window::{devices::picture, icons, look::{self, Look, Tone, button, input, switch}},
};
use rune::{Cursor, El, FileDialogOptions, Icon, Key, KeyEvent, ScrollSpec, SurfaceFit, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Popover, TextInput};
use std::sync::Arc;

/// A game or program to choose.
pub struct Choice {
    pub program: Program,
    pub from: &'static str,
}

#[derive(Default)]
pub struct State {
    pub games: Vec<Choice>,
    pub apps: Vec<Choice>,
    pub speakers: Vec<Named>,
    pub listed: bool,
    listing: bool,
    pictures: Pictures,
    /// Pictures are gone when nothing holds these.
    _images: Vec<rune::Image>,
    find: TextEdit,
    /// What is typed: words, an address, how long, or the first of two times.
    text: TextEdit,
    until: TextEdit,
}

const WAITS: [u32; 8] = [5, 10, 30, 60, 300, 900, 1800, 3600];
const BACKS: [u32; 5] = [0, 30, 120, 600, 3600];

impl App {
    /// Looks up the games and programs here, once for each time the page is opened.
    pub fn load_lists(&mut self) {
        let Some((_, handle)) = self.api.clone() else { return };
        if std::mem::replace(&mut self.automations.choose.listing, true) {
            return;
        }
        self.aside(|| Ok(lists()), move |s, answer, tx| {
            tx.instant();
            let c = &mut s.automations.choose;
            c.listing = false;
            let Ok((games, apps, speakers, pictures)) = answer else { return };
            (c.games, c.apps, c.speakers, c.listed) = (games, apps, speakers, true);
            if c.pictures.is_empty() {
                let cache = rune::ImageCache::new(Arc::new(move || handle.update(|_: &mut App, tx| tx.instant())));
                for (id, picture) in pictures {
                    let pixels = match picture {
                        Picture::File(file) => {
                            let image = cache.file(file, 40.0, 2.0);
                            let pixels = image.pixels().clone();
                            c._images.push(image);
                            pixels
                        }
                        Picture::Drawn(w, h, colors) => rune::Pixels::from_rgba(w, h, colors),
                    };
                    c.pictures.insert(id, pixels);
                }
            }
        });
    }

    fn value_step(&self) -> Option<&Step> {
        let p = self.automations.pop.as_ref()?;
        plan::step(&self.card(p.id)?.steps, p.place.as_ref()?)
    }

    fn value_when(&self) -> Option<&When> {
        let p = self.automations.pop.as_ref()?;
        match &p.place {
            None => self.card(p.id)?.when.as_ref(),
            Some(_) => self.value_step()?.ask()?.all().nth(p.ask),
        }
    }

    fn set_step(&mut self, pop: &Pop, change: impl FnOnce(&mut Step)) {
        self.change(|list| {
            if let (Some(a), Some(place)) = (list.iter_mut().find(|a| a.id == pop.id), &pop.place)
                && let Some(step) = plan::step_mut(&mut a.steps, place)
            {
                change(step);
            }
        });
    }

    fn change_when(&mut self, pop: &Pop, change: impl FnOnce(&mut When)) {
        if pop.place.is_some() {
            return self.set_step(pop, |s| if let Some(when) = s.ask_mut().and_then(|a| a.get_mut(pop.ask)) { change(when) });
        }
        self.change(|list| {
            if let Some(when) = list.iter_mut().find(|a| a.id == pop.id).and_then(|a| a.when.as_mut()) {
                change(when);
            }
        });
    }

    /// The device, or the program, this value is about.
    fn put_device(&mut self, pop: &Pop, d: Which) {
        let put = |to: &mut When| if let When::Plugged { device } | When::Unplugged { device } | When::Battery { device, .. } | When::Charging { device } = to { *device = Some(d.clone()) };
        if self.value_when().is_some() {
            return self.change_when(pop, put);
        }
        self.set_step(pop, |s| if let Step::Connect { device } | Step::Disconnect { device } | Step::Reconnect { device } = s { *device = Some(d) });
    }

    /// Closes the panel, unless a level is to be chosen next to the device.
    fn device_chosen(&mut self, batteries: bool) {
        if !batteries || !matches!(self.value_when(), Some(When::Battery { .. })) {
            self.automations.pop = None;
        }
    }

    fn put_program(&mut self, pop: &Pop, p: Program) {
        if self.value_when().is_some() {
            return self.change_when(pop, |w| if let When::Running { program, .. } = w { *program = Some(p) });
        }
        self.set_step(pop, |s| if let Step::Open { program } | Step::Close { program } = s { *program = Some(p) });
    }

    pub(super) fn open_value(&mut self, pop: Pop) {
        self.automations.last = Some(pop.id);
        self.automations.pop = Some(pop);
        let text = match (self.value_step(), self.value_when()) {
            (Some(Step::Notify { text }), _) => text.clone(),
            (Some(Step::Web { url }), _) => url.clone(),
            (Some(Step::Wait { seconds }), _) => auto::long(*seconds),
            (Some(Step::Script { script, .. }), _) | (_, Some(When::Script(script))) => script.args.clone(),
            (_, Some(When::Time { from, .. })) => auto::clock(*from),
            _ => String::new(),
        };
        let until = match (self.value_step(), self.value_when()) {
            (Some(Step::Script { then: Some(then), .. }), _) => then.args.clone(),
            (_, Some(When::Time { to, .. })) => auto::clock(*to),
            _ => String::new(),
        };
        let c = &mut self.automations.choose;
        (c.find, c.text, c.until) = (TextEdit::default(), TextEdit::new(text), TextEdit::new(until));
    }

    /// Asks for the value of a row that was pressed.
    pub(super) fn open_row(&mut self, pop: Pop) {
        let step = pop.place.as_ref().and_then(|place| plan::step(&self.card(pop.id)?.steps, place));
        // What is asked is first chosen, and then what it is about.
        let unasked = step.and_then(Step::ask).and_then(|a| a.all().nth(pop.ask)).is_some_and(|w| !w.ready());
        self.open_value(Pop { what: if unasked { What::Question } else { pop.what }, ..pop });
    }

    /// Closes the panel, keeping what was typed in it. Nothing stays of one more question that was
    /// not finished.
    pub fn close_value(&mut self) {
        let added = self.automations.pop.clone().filter(|p| p.ask > 0 && self.value_when().is_some_and(|w| !w.ready()));
        self.keep_value();
        if let Some(pop) = added {
            self.set_step(&pop, |s| if let Some(a) = s.ask_mut() { a.remove(pop.ask) });
        }
    }

    fn keep_value(&mut self) {
        let Some(pop) = self.automations.pop.clone() else { return };
        let typed = self.automations.choose.text.text.trim().to_string();
        let until = self.automations.choose.until.text.clone();
        match self.value_step() {
            Some(Step::Notify { .. }) => self.set_step(&pop, |s| if let Step::Notify { text } = s { *text = typed.clone() }),
            Some(Step::Web { .. }) => {
                let whole = if typed.is_empty() || typed.contains("://") { typed.clone() } else { format!("http://{typed}") };
                self.set_step(&pop, |s| if let Step::Web { url } = s { *url = whole });
            }
            Some(Step::Wait { .. }) => {
                if let Some(n) = auto::seconds(&typed) {
                    self.set_step(&pop, |s| if let Step::Wait { seconds } = s { *seconds = n });
                }
            }
            Some(Step::Script { .. }) => self.set_step(&pop, |s| if let Step::Script { script, then } = s {
                script.args = typed.clone();
                then.iter_mut().for_each(|t| t.args = until.trim().into());
            }),
            _ => {}
        }
        if let Some(When::Script(_)) = self.value_when() && pop.what == What::Value {
            self.change_when(&pop, |w| if let When::Script(s) = w { s.args = typed.clone() });
        }
        if let Some(When::Time { .. }) = self.value_when() && pop.what == What::Value {
            self.change_when(&pop, |w| if let When::Time { from, to, .. } = w {
                *from = auto::minutes(&typed).unwrap_or(*from);
                *to = auto::minutes(&until).unwrap_or(*to);
            });
        }
        self.automations.pop = None;
    }

    /// Chooses a file: a script, or a program that is not in the list.
    pub(super) fn choose_file(&mut self, pop: Pop, tx: &mut Tx) {
        let is_script = matches!(self.value_step(), Some(Step::Script { .. })) || matches!(self.value_when(), Some(When::Script(_)));
        self.keep_value();
        let title = if is_script { "Choose a script" } else { "Choose a program" };
        let options = FileDialogOptions { title: title.into(), ..Default::default() };
        tx.open_file(options, move |s: &mut App, answer, _| match answer {
            Ok(Some(file)) => {
                let path = file.to_string_lossy().into_owned();
                s.automations.pop = Some(pop.clone());
                if is_script {
                    s.set_step(&pop, |step| match step {
                        Step::Script { then: Some(then), .. } if pop.what == What::Then => then.path = path,
                        Step::Script { script, .. } => script.path = path,
                        step => if let Some(When::Script(script)) = step.ask_mut().and_then(|a| a.get_mut(pop.ask)) { script.path = path },
                    });
                } else {
                    let name = file.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                    s.put_program(&pop, Program { id: format!("program:{path}"), name });
                }
                s.automations.pop = None;
                // There may be more to set.
                if is_script {
                    s.open_value(Pop { what: What::Value, ..pop.clone() });
                }
            }
            Ok(None) => {}
            Err(e) => s.problem("The file dialog did not open", e.to_string()),
        });
    }
}

/// The picture of a program, when it has one.
pub fn program_picture(s: &App, id: &str, size: f32) -> Option<El> {
    let p = s.automations.choose.pictures.get(id)?;
    // Covers are tall and fill their box; icons are drawn whole.
    let fit = if id.starts_with("steam:") { SurfaceFit::Fill } else { SurfaceFit::Fit };
    Some(el().key("picture").size(size, size).radius(if fit == SurfaceFit::Fill { size * 0.2 } else { 0.0 }).pixels_fit(p, fit).a11y_hidden())
}

pub fn overlay(s: &App, l: &Look, layer: &mut Vec<El>) {
    let Some(pop) = s.automations.pop.clone() else { return };
    let Some((body, width)) = body(s, l, &pop) else { return };
    // As round as the rows inside it need.
    let mut kit = l.k.clone();
    kit.radius.md = 12.0;
    Popover::new("value")
        .anchor_key(super::board::value_key(&pop))
        .label("Choose")
        .open(true)
        .placement(rune_kit::Placement::BottomStart)
        .padding(6.0)
        .width(width)
        .on_close(|s: &mut App| s.close_value())
        .child(body.key("choices").w_full().shrink().min_h(0.0))
        .build_overlay(&kit, layer);
}

/// One thing to choose.
fn option(l: &Look, key: String, lead: Option<El>, title: &str, note: &str, on: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let mut r = row().key(key).role("option").label(title).checked(on).focusable(true).cursor(Cursor::Pointer).w_full().h(34.0).px(8.0).gap(10.0).center_y().radius(8.0)
        .fill(if on { l.violet.alpha(0.14) } else { rune::Color::TRANSPARENT }).hover(l.hover).press(l.press).on_press(f);
    if let Some(lead) = lead {
        r = r.child(el().key("lead").size(22.0, 22.0).center().child(lead));
    }
    r = r.child(text(title).key("title").font(look::STRONG).color(if on { l.violet } else { l.ink }).grow(1.0).shrink().truncate().a11y_hidden());
    if !note.is_empty() {
        r = r.child(text(note).key("note").font(look::SMALL).color(l.dim).a11y_hidden());
    }
    r
}

fn glyph(l: &Look, i: &'static Icon) -> El {
    icon(i, 17.0).key("icon").color(l.dim)
}

fn note(l: &Look, what: &str) -> El {
    text(what).key("note").font(look::SMALL).color(l.dim).wrap().px(8.0).py(8.0)
}

fn body(s: &App, l: &Look, pop: &Pop) -> Option<(El, f32)> {
    match pop.what {
        What::Back => Some((backs(s, l, pop), 280.0)),
        What::Question => Some((questions(s, l, pop), 230.0)),
        What::Value | What::Then => match s.value_step() {
            Some(Step::If { .. } | Step::Until { .. }) | None => {
                let when = s.value_when()?;
                let (inside, width) = state(s, l, pop, when)?;
                // Back to what is asked about.
                let whole = if pop.place.is_some() {
                    let back = pop.clone();
                    let name = super::board::name(&Load::When(when.clone()));
                    col().gap(4.0).child(row().key("kind").role("button").label("Ask about something else").focusable(true).cursor(Cursor::Pointer).w_full().h(32.0).px(8.0).gap(8.0).center_y().radius(8.0).hover(l.hover).press(l.press)
                        .on_press(move |s: &mut App| {
                            s.keep_value();
                            s.open_value(Pop { what: What::Question, ..back.clone() });
                        })
                        .child(icon(&icons::ARROW_LEFT, 15.0).key("icon").color(l.dim))
                        .child(text(name).key("name").font(look::STRONG).color(l.dim).a11y_hidden()))
                        .child(inside.key("inside").w_full().shrink().min_h(0.0))
                        .child(asking(s, l, pop))
                } else {
                    inside
                };
                Some((whole, width))
            }
            Some(step) => value(s, l, pop, step),
        },
    }
}

fn value(s: &App, l: &Look, pop: &Pop, step: &Step) -> Option<(El, f32)> {
    Some(match step {
        Step::Connect { device } | Step::Disconnect { device } | Step::Reconnect { device } => {
            let every = matches!(step, Step::Disconnect { .. }).then_some("Every device");
            (devices(s, l, pop, device.as_ref(), false, every), 290.0)
        }
        Step::Open { program } | Step::Close { program } => (programs(s, l, pop, program.as_ref(), false), 320.0),
        Step::Notify { .. } => (typed(s, l, pop, "What it says", "Time to charge the pad"), 320.0),
        Step::Web { .. } => (typed(s, l, pop, "Address", "http://192.168.1.20/on"), 340.0),
        Step::Wait { seconds } => {
            let list = WAITS.iter().map(|&n| {
                let to = pop.clone();
                option(l, format!("wait-{n}"), None, &auto::long(n), "", n == *seconds, move |s, _| {
                    s.set_step(&to, |step| if let Step::Wait { seconds } = step { *seconds = n });
                    s.automations.pop = None;
                })
            });
            (col().gap(6.0).child(field(l, "how-long", "How long", "45 s", &s.automations.choose.text, |s| &mut s.automations.choose.text)).child(col().key("list").w_full().gap(2.0).children(list)), 170.0)
        }
        Step::Volume { percent } => {
            let list = [0u8, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100].map(|n| {
                let to = pop.clone();
                option(l, format!("volume-{n}"), None, &if n == 0 { "Mute".into() } else { format!("{n}%") }, "", n == *percent, move |s, _| {
                    s.set_step(&to, |step| if let Step::Volume { percent } = step { *percent = n });
                    s.automations.pop = None;
                })
            });
            (scrolled(col().key("list").w_full().gap(2.0).children(list)), 130.0)
        }
        Step::Output { speakers } => {
            let c = &s.automations.choose;
            let empty = if c.listed { "No speakers were found here." } else { "Looking…" };
            (named(l, &c.speakers, speakers.as_ref(), &icons::HEADPHONES, empty, pop, |s, pop, one| s.set_step(pop, |step| if let Step::Output { speakers } = step { *speakers = Some(one) })), 340.0)
        }
        Step::Power { to: now } => {
            let list = [(Power::Lock, "Lock the screen", &icons::LOCK), (Power::Sleep, "Sleep", &icons::MOON), (Power::Off, "Shut down", &icons::POWER)].map(|(p, name, i)| {
                let to = pop.clone();
                option(l, name.into(), Some(glyph(l, i)), name, "", p == *now, move |s, _| {
                    s.set_step(&to, |step| if let Step::Power { to } = step { *to = p });
                    s.automations.pop = None;
                })
            });
            (col().gap(2.0).children(list), 200.0)
        }
        Step::Script { script, then } => {
            let when = s.card(pop.id)?.when.as_ref().filter(|w| w.lasts()).map(super::board::over);
            (run(s, l, pop, script, then.as_ref(), when), 320.0)
        }
        Step::If { .. } | Step::Until { .. } => return None,
    })
}

/// What an If or a start is about.
fn state(s: &App, l: &Look, pop: &Pop, when: &When) -> Option<(El, f32)> {
    Some(match when {
        When::Plugged { device } => (devices(s, l, pop, device.as_ref(), false, ANY), 290.0),
        When::Unplugged { device } => (devices(s, l, pop, device.as_ref(), false, ANY.filter(|_| pop.place.is_none())), 290.0),
        When::Charging { device } => (devices(s, l, pop, device.as_ref(), true, ANY), 290.0),
        When::Battery { device, under } => {
            let levels = row().key("levels").w_full().px(2.0).gap(4.0).children([5u8, 10, 15, 20, 30, 50].map(|n| {
                let to = pop.clone();
                chip(l, format!("{n}%"), n == *under).label(format!("Under {n}%")).on_press(move |s: &mut App| s.change_when(&to, |w| if let When::Battery { under, .. } = w { *under = n }))
            }));
            (col().gap(8.0).child(devices(s, l, pop, device.as_ref(), true, ANY).key("devices").w_full().shrink().min_h(0.0)).child(levels), 300.0)
        }
        When::Online { sender } | When::Offline { sender } => {
            let all: Vec<Named> = s.status.iter().flat_map(|s| &s.relays).map(|r| Named { id: r.id.clone(), name: r.name.clone() }).collect();
            (named(l, &all, sender.as_ref(), &icons::SERVER, "Add a sender first.", pop, |s, pop, one| s.change_when(pop, |w| if let When::Online { sender } | When::Offline { sender } = w { *sender = Some(one) })), 240.0)
        }
        When::Running { program, game } => (programs(s, l, pop, program.as_ref(), *game), 320.0),
        When::Streaming { source } => {
            let known = s.stream_sources();
            let list = std::iter::once((None, "Any app".to_string(), &icons::RADIO)).chain(known.into_iter().map(|(id, name)| (Some(id.clone()), name, icons::app(&id)))).map(|(id, name, i)| {
                let (to, on) = (pop.clone(), *source == id);
                option(l, name.clone(), Some(icon(i, 18.0).key("icon").color(l.dim)), &name, "", on, move |s, _| {
                    let id = id.clone();
                    s.change_when(&to, |w| if let When::Streaming { source } = w { *source = id });
                    s.automations.pop = None;
                })
            });
            (col().gap(2.0).children(list), 210.0)
        }
        When::Time { days, .. } => {
            let c = &s.automations.choose;
            let times = row().key("times").w_full().gap(8.0).center_y()
                .child(el().key("from").grow(1.0).flex_basis(0.0).child(field(l, "time-from", "From", "18:00", &c.text, |s| &mut s.automations.choose.text)))
                .child(text("to").key("to").font(look::BODY).color(l.dim))
                .child(el().key("until").grow(1.0).flex_basis(0.0).child(field(l, "time-to", "To", "23:00", &c.until, |s| &mut s.automations.choose.until)));
            const NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
            let week = row().key("days").w_full().gap(4.0).children(NAMES.iter().enumerate().map(|(i, name)| {
                let to = pop.clone();
                chip(l, name[..2].into(), days[i]).label(*name).on_press(move |s: &mut App| s.change_when(&to, |w| if let When::Time { days, .. } = w { days[i] = !days[i] }))
            }));
            (col().gap(10.0).padding(4.0).child(times).child(week), 290.0)
        }
        When::Shortcut { keys } => (shortcut(l, pop, keys), 270.0),
        When::Script(script) => {
            let (yes, no) = match s.value_step() {
                Some(Step::Until { .. }) => ("the next steps are done", "it is run again 5 seconds later"),
                Some(Step::If { other: Some(_), .. }) => ("the steps inside are done", "the steps under else are done"),
                _ => ("the steps inside are done", "they are skipped"),
            };
            (col().gap(8.0).child(script_file(s, l, pop, script)).child(l.rule("rule")).child(answers(l, yes, no)), 310.0)
        }
        When::Wake | When::Start => return None,
    })
}

/// The file of a script, and once it is chosen its arguments.
fn script_file(s: &App, l: &Look, pop: &Pop, script: &Script) -> El {
    let to = pop.clone();
    let (name, change) = if script.path.is_empty() { ("Choose a file…", "") } else { (super::board::file(&script.path), "Change") };
    let c = col().w_full().gap(6.0).child(option(l, "file".into(), Some(glyph(l, &icons::FILE)), name, change, false, move |s, tx| s.choose_file(to.clone(), tx)));
    if script.path.is_empty() {
        return c;
    }
    let (edit, access): (_, fn(&mut App) -> &mut TextEdit) = if pop.what == What::Then {
        (&s.automations.choose.until, |s| &mut s.automations.choose.until)
    } else {
        (&s.automations.choose.text, |s| &mut s.automations.choose.text)
    };
    c.child(col().key("args").w_full().px(4.0).pb(4.0).gap(6.0).child(field(l, "args-field", "Arguments", "Arguments, if it takes any", edit, access)).children(braces(s, l, pop, true, access)))
}

/// What comes of how a script ends.
fn answers(l: &Look, yes: &str, no: &str) -> El {
    let line = |key: &'static str, sign: &'static Icon, says: String| {
        row().key(key).w_full().gap(8.0).center_y()
            .child(icon(sign, 15.0).key("icon").color(l.dim))
            .child(text(says).key("says").font(look::SMALL).color(l.ink).grow(1.0).shrink().wrap())
    };
    col().key("answers").w_full().px(8.0).pt(2.0).pb(6.0).gap(7.0)
        .child(line("yes", &icons::CHECK, format!("If it succeeds, {yes}")))
        .child(line("no", &icons::X, format!("If it fails, {no}")))
        .child(text("It fails when it ends with an error, such as exit 1. It has 10 seconds to answer.").key("more").font(look::SMALL).color(l.dim).wrap())
}

/// A script that is run, and for a card that lasts until `over`, another one for then.
fn run(s: &App, l: &Look, pop: &Pop, script: &Script, then: Option<&Script>, over: Option<String>) -> El {
    let c = col().gap(6.0).child(script_file(s, l, pop, script));
    let Some(over) = over else { return c };
    let label = format!("{over}, run another");
    let to = pop.clone();
    let c = c.child(l.rule("rule")).child(
        row().key("then-row").w_full().h(32.0).px(8.0).gap(10.0).center_y()
            .child(text(label.clone()).key("label").font(look::STRONG).color(l.ink).grow(1.0).shrink().truncate().a11y_hidden())
            .child(switch(l, "then", &label, then.is_some(), true, move |s, _| {
                s.set_step(&to, |step| if let Step::Script { then, .. } = step { *then = if then.is_some() { None } else { Some(Script::default()) } });
            })),
    );
    let end = Pop { what: What::Then, ..pop.clone() };
    c.children(then.map(|then| script_file(s, l, &end, then).key("then-file")))
}

fn chip(l: &Look, name: String, on: bool) -> El {
    row().key(name.clone()).role("checkbox").checked(on).focusable(true).cursor(Cursor::Pointer).grow(1.0).flex_basis(0.0).h(30.0).center().radius(8.0)
        .fill(if on { l.violet.alpha(0.2) } else { l.raised }).hover(l.hover)
        .child(text(name).key("name").font(look::STRONG).color(if on { l.violet } else { l.dim }).a11y_hidden())
}

fn scrolled(list: El) -> El {
    el().w_full().max_h(330.0).scroll(ScrollSpec::default()).child(list)
}

fn field(l: &Look, key: &str, label: &str, hint: &str, edit: &TextEdit, access: impl Fn(&mut App) -> &mut TextEdit + 'static) -> El {
    input(l, key, label, hint, edit, None, access, |s, _| s.close_value()).w_full()
}

fn typed(s: &App, l: &Look, pop: &Pop, label: &str, hint: &str) -> El {
    col().padding(4.0).gap(8.0)
        .child(row().key("line").w_full().gap(8.0).center_y()
            .child(el().key("field").grow(1.0).child(field(l, "typed", label, hint, &s.automations.choose.text, |s| &mut s.automations.choose.text)))
            .child(button(l, "done", "Done", None, Tone::Main).on_press(|s: &mut App| s.close_value())))
        .children(braces(s, l, pop, false, |s| &mut s.automations.choose.text))
}

/// What Plugover can fill in, to put into a field by pressing it.
fn braces(s: &App, l: &Look, pop: &Pop, apart: bool, access: fn(&mut App) -> &mut TextEdit) -> Option<El> {
    let words = auto::words_for(s.card(pop.id)?.when.as_ref());
    (!words.is_empty()).then(|| {
        row().key("braces").w_full().gap(4.0).children(words.iter().map(|word| {
            row().key(*word).role("button").label(format!("Insert {word}")).focusable(true).cursor(Cursor::Pointer).h(24.0).px(7.0).center_y().radius(6.0).fill(l.raised).hover(l.press)
                .on_press(move |s: &mut App| {
                    let edit = access(s);
                    let before = &edit.text[..edit.anchor.min(edit.focus)];
                    let quoted = before.matches('"').count() % 2 == 1;
                    let gap = if apart && !quoted && !before.is_empty() && !before.ends_with([' ', '=']) { " " } else { "" };
                    edit.insert(&format!("{gap}{{{word}}}"));
                })
                .child(text(format!("{{{word}}}")).key("word").font(TextStyle::new(11.5, 500.0).mono()).color(l.violet).a11y_hidden())
        }))
    })
}

const ANY: Option<&str> = Some("Any device");

/// The devices to choose from, after what is not one device: `any`, when that makes sense here, and
/// inside a card that any device starts, the one that did.
fn devices(s: &App, l: &Look, pop: &Pop, now: Option<&Which>, batteries: bool, any_name: Option<&str>) -> El {
    let mut list = col().key("list").w_full().gap(2.0);
    let started = pop.place.is_some() && s.card(pop.id).and_then(|a| a.when.as_ref()?.device()) == Some(&Which::Any);
    let general = [(any_name, "", Which::Any), (started.then_some("The same device"), "That started this", Which::Same)];
    for (name, note, which) in general.into_iter().filter_map(|(name, note, which)| Some((name?, note, which))) {
        let to = pop.clone();
        list = list.child(option(l, name.into(), Some(glyph(l, &icons::USB)), name, note, now == Some(&which), move |s, _| {
            s.put_device(&to, which.clone());
            s.device_chosen(batteries);
        }));
    }
    let now = now.and_then(|n| if let Which::One(d) = n { Some(d) } else { None });
    let mut any = false;
    let mut known = false;
    for r in s.status.iter().flat_map(|s| &s.relays) {
        for d in r.devices.iter().filter(|d| d.available_or_connected() && (!batteries || d.info.battery.is_some())) {
            any = true;
            let twin = r.devices.iter().any(|o| o.info.busid != d.info.busid && o.info.id == d.info.id);
            let (port, serial) = if twin { d.only_this() } else { (None, None) };
            let chosen = Device { relay: r.id.clone(), device: d.info.id.clone(), title: d.info.identity.title.clone(), kind: d.info.identity.kind, port: port.clone(), serial: serial.clone() };
            let on = now.is_some_and(|n| (&n.relay, &n.device, &n.port, &n.serial) == (&chosen.relay, &chosen.device, &port, &serial));
            known |= on;
            let to = pop.clone();
            let place = if twin { d.info.busid.clone() } else if s.status.as_ref().is_some_and(|s| s.relays.len() > 1) { r.name.clone() } else { String::new() };
            list = list.child(option(l, format!("{}/{}", r.id, d.info.busid), Some(picture(l, chosen.kind, 20.0)), &chosen.title.clone(), &place, on, move |s, _| {
                s.put_device(&to, Which::One(chosen.clone()));
                s.device_chosen(batteries);
            }));
        }
    }
    if let Some(n) = now.filter(|_| !known) {
        any = true;
        list = list.child(option(l, "gone".into(), Some(picture(l, n.kind, 20.0)), &n.title, "Not here now", true, |s, _| s.automations.pop = None));
    }
    if !any {
        list = list.child(note(l, if batteries { "No device here says how full its battery is." } else { "Plug a device into a sender first." }));
    }
    scrolled(list)
}

/// The senders or the speakers to choose from.
fn named(l: &Look, all: &[Named], now: Option<&Named>, sign: &'static Icon, empty: &str, pop: &Pop, put: fn(&mut App, &Pop, Named)) -> El {
    let gone = now.filter(|n| !all.iter().any(|o| o.id == n.id));
    let list = all.iter().map(|o| (o, "")).chain(gone.map(|n| (n, "Not here now"))).map(|(one, note)| {
        let (to, chosen) = (pop.clone(), one.clone());
        option(l, one.id.clone(), Some(glyph(l, sign)), &one.name, note, now.is_some_and(|n| n.id == one.id), move |s, _| {
            put(s, &to, chosen.clone());
            s.automations.pop = None;
        })
    });
    let none = all.is_empty() && now.is_none();
    scrolled(col().key("list").w_full().gap(2.0).children(list).children(none.then(|| self::note(l, empty))))
}

fn programs(s: &App, l: &Look, pop: &Pop, now: Option<&Program>, games: bool) -> El {
    let c = &s.automations.choose;
    let find = c.find.text.trim().to_lowercase();
    let all = if games { &c.games } else { &c.apps };
    let mut found: Vec<&Choice> = all.iter().filter(|p| p.program.name.to_lowercase().contains(&find)).collect();
    // What starts with the words first.
    found.sort_by_key(|p| !p.program.name.to_lowercase().starts_with(&find));
    let mut list = col().key("list").w_full().gap(2.0);
    if games && "any game".contains(&find) {
        let to = pop.clone();
        list = list.child(option(l, "any-game".into(), Some(glyph(l, &icons::GAMEPAD)), "Any game", if cfg!(windows) { "Steam and other stores" } else { "Steam, Heroic, Lutris" }, now.is_some_and(|n| n.id == Program::ANY), move |s, _| {
            s.put_program(&to, Program { id: Program::ANY.into(), name: "any game".into() });
            s.automations.pop = None;
        }));
    }
    if let Some(n) = now.filter(|n| find.is_empty() && n.id != Program::ANY && !all.iter().any(|p| p.program.id == n.id)) {
        list = list.child(option(l, "chosen".into(), Some(glyph(l, &icons::APP_WINDOW)), &n.name, "", true, |s, _| s.automations.pop = None));
    }
    for p in found.iter().take(60) {
        let (to, program) = (pop.clone(), p.program.clone());
        let lead = program_picture(s, &p.program.id, 20.0).unwrap_or_else(|| glyph(l, if games { &icons::GAMEPAD } else { &icons::APP_WINDOW }));
        list = list.child(option(l, p.program.id.clone(), Some(lead), &p.program.name, p.from, now.is_some_and(|n| n.id == p.program.id), move |s, _| {
            s.put_program(&to, program.clone());
            s.automations.pop = None;
        }));
    }
    if found.is_empty() {
        list = list.child(note(l, if !c.listed { "Looking…" } else if find.is_empty() { "No games were found here." } else { "Nothing is called that." }));
    }
    let to = pop.clone();
    let search = TextInput::new(&c.find).label("Search").placeholder(if games { "Search games" } else { "Search programs" }).large().on_edit(|s: &mut App| &mut s.automations.choose.find).build(&l.k).key("find").w_full().border(1.0, l.edge());
    col().gap(6.0).child(search)
        .child(scrolled(list).key("found").shrink())
        .child(l.rule("rule"))
        .child(option(l, "file".into(), Some(glyph(l, &icons::FILE)), "Choose a file…", "", false, move |s, tx| s.choose_file(to.clone(), tx)))
}

/// Under what is asked: more of it, and for a step that waits, for how long.
fn asking(s: &App, l: &Look, pop: &Pop) -> El {
    let mut c = col().key("asking").w_full().gap(4.0).child(l.rule("rule"));
    let Some(step) = s.value_step() else { return c };
    if let Step::Until { limit, .. } = step {
        let chips = [Some(60), Some(300), Some(1800), None].map(|n| {
            let to = pop.clone();
            let (name, label) = n.map_or(("No limit".to_string(), "Wait without a limit".to_string()), |n| (auto::long(n), format!("Wait at most {}", auto::long(n))));
            chip(l, name, *limit == n).label(label).on_press(move |s: &mut App| s.set_step(&to, |step| if let Step::Until { limit, .. } = step { *limit = n }))
        });
        c = c.child(text("Wait at most").key("limit").font(look::SMALL).color(l.dim).px(8.0).pt(4.0))
            .child(row().key("limits").w_full().px(4.0).gap(4.0).children(chips))
            .child(text(if limit.is_some() { "After that, the next steps are not done." } else { "It waits for as long as it takes." }).key("after").font(look::SMALL).color(l.dim).px(8.0).pt(2.0).pb(4.0).wrap())
            .child(l.rule("limit-rule"));
    }
    let Some(ask) = step.ask() else { return c };
    if !ask.also.is_empty() {
        let both = [(false, "all", "All of these"), (true, "any", "One is enough")].map(|(any, key, name)| {
            let to = pop.clone();
            chip(l, name.into(), ask.any == any).key(key).on_press(move |s: &mut App| s.set_step(&to, |step| if let Some(a) = step.ask_mut() { a.any = any }))
        });
        c = c.child(row().key("both").w_full().px(4.0).pt(2.0).gap(4.0).children(both));
    }
    let (add, remove) = (pop.clone(), pop.clone());
    c = c.child(option(l, "more".into(), Some(glyph(l, &icons::PLUS)), "Ask one more thing", "", false, move |s, _| {
        s.keep_value();
        let mut n = 0;
        s.set_step(&add, |step| if let Some(a) = step.ask_mut() {
            a.also.push(When::Plugged { device: None });
            n = a.also.len();
        });
        s.open_value(Pop { ask: n, what: What::Question, ..add.clone() });
    }));
    c.children((!ask.also.is_empty()).then(|| {
        option(l, "remove".into(), Some(glyph(l, &icons::TRASH_2)), "Remove this one", "", false, move |s, _| {
            s.automations.pop = None;
            s.set_step(&remove, |step| if let Some(a) = step.ask_mut() { a.remove(remove.ask) });
        })
    }))
}

fn questions(s: &App, l: &Look, pop: &Pop) -> El {
    let now = s.value_when().cloned();
    let mut kinds = vec![
        When::Plugged { device: None },
        When::Unplugged { device: None },
        When::Online { sender: None },
        When::Offline { sender: None },
        When::Charging { device: None },
        When::Battery { device: None, under: 15 },
        When::Running { program: None, game: true },
        When::Running { program: None, game: false },
        When::Time { from: 18 * 60, to: 23 * 60, days: [true; 7] },
        When::Script(Script::default()),
    ];
    if s.streams() {
        kinds.insert(8, When::Streaming { source: None });
    }
    col().gap(2.0).children(kinds.into_iter().map(|kind| {
        let load = Load::When(kind.clone());
        let name = if matches!(kind, When::Script(_)) { "A script succeeds" } else { super::board::name(&load) };
        let same = now.as_ref().is_some_and(|n| std::mem::discriminant(n) == std::mem::discriminant(&kind) && !matches!((n, &kind), (When::Running { game: a, .. }, When::Running { game: b, .. }) if a != b));
        let to = pop.clone();
        let ready = now.as_ref().is_some_and(When::ready);
        option(l, format!("{name}-kind"), Some(glyph(l, super::board::sign(&load))), name, "", same && ready, move |s, _| {
            if !same {
                let kind = kind.clone();
                s.change_when(&to, |w| *w = kind);
            }
            let next = Pop { what: What::Value, ..to.clone() };
            s.open_value(next);
        })
    }))
}

/// How many of the things that are undone are written out.
const MOST: usize = 7;

fn backs(s: &App, l: &Look, pop: &Pop) -> El {
    let now = s.card(pop.id).and_then(|a| a.back);
    // What it comes to on this very card, in the order it is done.
    fn all(steps: &[Step], found: &mut Vec<(&'static Icon, String)>) {
        for s in steps.iter().rev() {
            s.parts().into_iter().for_each(|part| all(part, found));
            found.extend(super::board::undoing(s).map(|what| (super::board::sign(&Load::Step(s.clone())), what)));
        }
    }
    let mut found = Vec::new();
    all(s.card(pop.id).map_or(&[][..], |a| &a.steps), &mut found);
    let set = |back: Option<u32>| {
        let id = pop.id;
        move |s: &mut App| s.change(|list| if let Some(a) = list.iter_mut().find(|a| a.id == id) { a.back = back })
    };
    let (leave, undo) = (set(None), set(now.or(Some(0))));
    let mut c = col().gap(2.0)
        .child(option(l, "leave".into(), None, "Leave it as it is", "", now.is_none(), move |s, _| {
            leave(s);
            s.automations.pop = None;
        }))
        .child(option(l, "undo".into(), None, "Undo it", "", now.is_some(), move |s, _| undo(s)));
    if now.is_some() {
        let more = found.len().saturating_sub(MOST);
        c = c.child(row().key("after").w_full().px(2.0).pt(4.0).gap(4.0).children(BACKS.map(|n| {
                let name = if n == 0 { "Now".to_string() } else { auto::long(n) };
                chip(l, name, now == Some(n)).label(super::board::capital(&super::board::back(Some(n)))).on_press(set(Some(n)))
            })))
            .child(l.rule("rule").mt(8.0))
            .child(col().key("undoing").w_full().px(8.0).pt(6.0).pb(6.0).gap(7.0)
                .children(found.into_iter().take(MOST).enumerate().map(|(i, (sign, what))| {
                    row().key(format!("undo-{i}")).w_full().gap(8.0).center_y()
                        .child(el().key("sign").size(18.0, 16.0).center().child(icon(sign, 15.0).key("icon").color(l.dim)))
                        .child(text(what).key("what").font(look::SMALL).color(l.ink).shrink().truncate())
                }))
                .children((more > 0).then(|| text(format!("and {more} more")).key("more").font(look::SMALL).color(l.dim)))
                .child(text("What was connected or open before stays.").key("only").font(look::SMALL).color(l.dim).wrap()));
    }
    c
}

fn shortcut(l: &Look, pop: &Pop, keys: &str) -> El {
    let to = pop.clone();
    col().padding(4.0).gap(8.0)
        .child(
            row().key("keys").role("textbox").label("Press the keys").focusable(true).autofocus().w_full().h(52.0).center().radius(10.0).fill(l.raised).border(1.0, l.violet)
                .on_key(move |s: &mut App, ev: &KeyEvent, _: &mut Tx| match chord(ev) {
                    Some(keys) => {
                        s.change_when(&to, |w| if let When::Shortcut { keys: k } = w { *k = keys });
                        s.automations.pop = None;
                        true
                    }
                    None => false,
                })
                .child(text(if keys.is_empty() { "Press the keys".into() } else { auto::keys(keys) }).key("now").font(look::HEAD).color(if keys.is_empty() { l.dim } else { l.ink }).a11y_hidden()),
        )
        .child(text(if cfg!(windows) { "With Ctrl, Alt or the Windows key, or one of F1 to F24." } else { "With Ctrl, Alt or Super, or one of F1 to F24. Your desktop may ask whether Plugover can have them." }).key("how").font(look::SMALL).color(l.dim).wrap())
}

/// The keys as an automation keeps them, when they make a shortcut that disturbs nobody's typing.
pub fn chord(ev: &KeyEvent) -> Option<String> {
    let name = match &ev.key {
        Key::Command(' ') => "space".to_string(),
        Key::Command(c) => c.to_lowercase().to_string(),
        Key::Text(t) if t == " " => "space".into(),
        Key::Text(t) if t.chars().count() == 1 => t.to_lowercase(),
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Insert => "insert".into(),
        Key::Delete => "delete".into(),
        _ => return None,
    };
    let m = ev.mods;
    if name == "+" || !(m.ctrl || m.alt || m.logo || matches!(ev.key, Key::Function(_))) {
        return None;
    }
    let held = [(m.ctrl, "ctrl"), (m.alt, "alt"), (m.shift, "shift"), (m.logo, "super")];
    Some(held.iter().filter(|(on, _)| *on).map(|(_, n)| *n).chain([name.as_str()]).collect::<Vec<_>>().join("+"))
}

/// The games, the programs, where sound can go, and the pictures of the first two.
type Lists = (Vec<Choice>, Vec<Choice>, Vec<Named>, Vec<(String, Picture)>);

enum Picture {
    File(std::path::PathBuf),
    #[cfg_attr(not(windows), allow(dead_code))]
    Drawn(u32, u32, Vec<u8>),
}

#[cfg(any(target_os = "linux", windows))]
fn lists() -> Lists {
    use crate::games::{self, Game};
    let (games, apps) = (games::installed(), games::apps());
    #[cfg(target_os = "linux")]
    let drawn = |_: &Game| None;
    #[cfg(windows)]
    let drawn = |g: &Game| games::icon(g).map(|(w, h, colors)| Picture::Drawn(w, h, colors));
    let pictures = games.iter().chain(&apps).filter_map(|g| Some((g.id.clone(), games::picture(g).map(Picture::File).or_else(|| drawn(g))?))).collect();
    let choices = |list: Vec<Game>, source: bool| list.into_iter().map(|g| Choice { from: if source { g.source() } else { "" }, program: Program { id: g.id, name: g.name } }).collect();
    (choices(games, true), choices(apps, false), crate::cli::speakers(), pictures)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn lists() -> Lists {
    Default::default()
}
