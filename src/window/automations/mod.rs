//! The Automations page: a free canvas of cards. Each card says what starts it and what is done
//! then, step by step. Everything is put there by dragging it from the list at the left; pressing
//! something in the list puts it on the card used last.

mod board;
mod choose;
mod plan;
#[cfg(any(test, debug_assertions))]
pub mod sample;

pub use board::page;

use super::{App, Page};
use crate::{
    cards,
    automations::{Ask, Automation, Doing, Script, Step, When},
    hostd::{self, Request},
};
use plan::{Hit, Place};
use rune::{Drag, Phase, Tx};
use serde::Deserialize;
use std::{collections::HashMap, time::Duration};

/// How long after the last change the automations are saved.
const SETTLE: Duration = Duration::from_millis(400);
/// How often a card that is tried says where it is.
const FOLLOW: Duration = Duration::from_millis(200);
/// How far the pointer goes before a press is a drag.
const SLOP: f32 = 4.0;
/// Where a new thing is held.
const GRIP: [f32; 2] = [24.0, 18.0];

#[derive(Default)]
pub struct State {
    list: Vec<Automation>,
    loaded: bool,
    /// The number of the change this list has (`Status::automations_changed`).
    has: u64,
    /// Counts changes, so only the last one is saved.
    edits: u64,
    /// The last of those that was saved.
    saved: u64,
    /// The lists before each change, to go back to.
    past: Vec<Vec<Automation>>,
    press: Option<Press>,
    moving: Option<Moving>,
    /// The canvas as it is seen, and where all of it begins, in the window.
    view: [f32; 4],
    origin: [f32; 2],
    /// The card used last, which gets what is only pressed.
    last: Option<u32>,
    following: bool,
    /// The value being chosen.
    pop: Option<Pop>,
    /// The menu of a card or a step, and where it is open.
    menu: Option<(u32, Option<Place>, [f32; 2])>,
    choose: choose::State,
}

/// The pointer went down on the canvas.
struct Press {
    id: Option<u32>,
    hit: Hit,
    /// How far the canvas was scrolled, or where the card was.
    from: [f32; 2],
}

/// Something under the pointer on its way.
struct Moving {
    load: Load,
    /// It comes from the list at the left, not from a card.
    fresh: bool,
    before: Vec<Automation>,
    /// Where it is held, from its corner.
    grip: [f32; 2],
    /// The pointer in the window.
    at: [f32; 2],
    /// The card and the place a step would land at.
    to: Option<(u32, Place)>,
}

#[derive(Clone)]
enum Load {
    Step(Step),
    When(When),
    Card(u32),
}

/// A value on a card: of a step, or without a place of what starts it.
#[derive(Clone, PartialEq)]
struct Pop {
    id: u32,
    place: Option<Place>,
    /// Which of the things a step asks.
    ask: usize,
    what: What,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Value,
    /// What an If asks about, before its own value.
    Question,
    /// When things are put back.
    Back,
    /// The script for when it is over.
    Then,
}

#[derive(Deserialize)]
struct Saved {
    automations: Vec<Automation>,
    #[serde(default)]
    changed: u64,
}

impl State {
    /// Nothing is being changed, and everything that was is saved.
    fn settled(&self) -> bool {
        self.edits == self.saved && self.moving.is_none() && self.pop.is_none()
    }
}

impl App {
    /// Whether this computer runs automations.
    pub fn automates(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.automations.is_some())
    }

    pub fn load_automations(&mut self) {
        self.load_lists();
        if !self.automations.loaded {
            self.read_automations();
        }
    }

    fn read_automations(&mut self) {
        self.ask::<Saved>(Request::Automations { set: None }, |s, answer, tx| {
            tx.instant();
            match answer {
                Ok(saved) => s.take_automations(saved),
                Err(e) => s.problem("The automations were not read", e),
            }
        });
    }

    fn take_automations(&mut self, saved: Saved) {
        let a = &mut self.automations;
        if a.loaded && !a.settled() {
            return;
        }
        (a.has, a.loaded) = (saved.changed, true);
        if a.list != saved.automations {
            a.list = saved.automations;
            // Going back would undo what someone else did.
            a.past.clear();
            a.menu = None;
        }
    }

    /// Reads them again after someone changed them elsewhere, such as with `plugover automations
    /// import`. What is saved here would otherwise undo that.
    pub fn automations_follow(&mut self) {
        let a = &self.automations;
        if a.loaded && a.settled() && self.status.as_ref().is_some_and(|s| s.automations_changed != a.has) {
            self.read_automations();
        }
    }

    fn card_doing(&self, id: u32) -> Option<&Doing> {
        self.status.as_ref()?.automations.as_ref()?.iter().find(|d| d.id == id)
    }

    /// Changes the automations and saves them a moment later.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Automation>)) {
        let before = self.automations.list.clone();
        change(&mut self.automations.list);
        self.changed(before);
    }

    fn changed(&mut self, before: Vec<Automation>) {
        let a = &mut self.automations;
        if a.list == before {
            return;
        }
        a.past.push(before);
        if a.past.len() > 100 {
            a.past.remove(0);
        }
        self.save_soon();
    }

    fn save_soon(&mut self) {
        self.automations.edits += 1;
        let edits = self.automations.edits;
        self.later(SETTLE, move |s, tx| {
            tx.instant();
            if s.automations.edits == edits {
                s.save_automations(None);
            }
        });
    }

    /// Saves the automations now, and then asks for `more`.
    fn save_automations(&mut self, more: Option<Request>) {
        // What was never read would be lost under this.
        let Some((socket, _)) = self.api.clone().filter(|_| self.automations.loaded) else { return };
        self.automations.edits += 1;
        let edits = self.automations.edits;
        let set = Request::Automations { set: Some(self.automations.list.clone()) };
        let work = move || {
            let saved = hostd::ask::<Saved>(&socket, &set)?;
            let more = more.map_or(Ok(()), |more| hostd::call(&socket, &more).map(drop));
            Ok((saved.changed, more.map_err(|e| format!("{e:#}"))))
        };
        self.aside(work, move |s, answer, _| {
            let failed = match answer {
                Ok((changed, more)) => {
                    (s.automations.has, s.automations.saved) = (changed, edits);
                    more.err()
                }
                Err(e) => Some(e),
            };
            if let Some(e) = failed {
                s.problem("That did not work", e);
            }
            s.refresh(|_| {});
            s.follow_automations();
        });
    }

    fn undo(&mut self) -> bool {
        let Some(before) = self.automations.past.pop() else { return false };
        self.automations.list = before;
        self.automations.pop = None;
        self.save_soon();
        true
    }

    /// Starts a card to see what it does, or ends it.
    fn try_out(&mut self, id: u32) {
        let running = self.card_doing(id).is_some_and(|d| d.running);
        self.save_automations(Some(Request::Automation { id, on: !running, trial: true }));
    }

    /// Looks more often while something runs, so each step lights up as it is done.
    fn follow_automations(&mut self) {
        if std::mem::replace(&mut self.automations.following, true) {
            return;
        }
        self.later(FOLLOW, |s, tx| {
            tx.instant();
            s.automations.following = false;
            let on = s.page == Page::Automations && s.status.as_ref().and_then(|s| s.automations.as_ref()).is_some_and(|a| a.iter().any(|d| d.running && d.step.is_some()));
            s.refresh(move |s| {
                if on {
                    s.follow_automations();
                }
            });
        });
    }

    fn card(&self, id: u32) -> Option<&Automation> {
        self.automations.list.iter().find(|a| a.id == id)
    }

    /// The pointer on the canvas.
    fn on_canvas(&self, at: [f32; 2]) -> [f32; 2] {
        [at[0] - self.automations.origin[0], at[1] - self.automations.origin[1]]
    }

    fn over_canvas(&self, [x, y]: [f32; 2]) -> bool {
        let [vx, vy, w, h] = self.automations.view;
        x >= vx && y >= vy && x < vx + w && y < vy + h
    }

    /// Over the list at the left, where things are let go to delete them.
    fn over_list(&self, [x, y]: [f32; 2]) -> bool {
        let [vx, vy, ..] = self.automations.view;
        x < vx && y >= vy
    }

    /// The card at a point of the canvas, the one on top first, and how far below its top that is.
    fn card_at(&self, [x, y]: [f32; 2]) -> Option<(&Automation, f32)> {
        self.automations.list.iter().rev().find(|a| x >= a.at[0] && x < a.at[0] + plan::WIDTH && y >= a.at[1] && y < a.at[1] + plan::card_height(a)).map(|a| (a, y - a.at[1]))
    }

    fn drag_canvas(&mut self, d: &Drag, tx: &mut Tx) {
        let at = d.window_point();
        match d.phase {
            Phase::Down => {
                let found = self.card_at(self.on_canvas(at)).map(|(a, y)| (a.id, plan::hit(a, y), a.at));
                let [vx, vy, ..] = self.automations.view;
                let scrolled = [vx - self.automations.origin[0], vy - self.automations.origin[1]];
                self.automations.press = Some(match found {
                    Some((id, hit, from)) => Press { id: Some(id), hit, from },
                    None => Press { id: None, hit: Hit::Card, from: scrolled },
                });
            }
            Phase::Move => {
                if self.automations.moving.is_none() && d.dx.abs().max(d.dy.abs()) > SLOP {
                    let began = [at[0] - d.dx, at[1] - d.dy];
                    match self.automations.press.take() {
                        Some(Press { id: Some(id), hit, from }) => self.lift(id, hit, from, began),
                        other => self.automations.press = other,
                    }
                }
                if self.automations.moving.is_some() {
                    self.carry(at);
                } else if let Some(Press { id: None, from, .. }) = &self.automations.press {
                    tx.scroll_to_instant("canvas", (from[0] - d.dx).max(0.0), (from[1] - d.dy).max(0.0));
                }
            }
            Phase::Up => {
                if let Some(Press { id: Some(id), .. }) = self.automations.press.take() {
                    self.automations.last = Some(id);
                }
                self.let_go(d.cancelled());
            }
        }
    }

    /// Takes a step or a whole card off the canvas. `from` is the card's corner on it.
    fn lift(&mut self, id: u32, hit: Hit, from: [f32; 2], at: [f32; 2]) {
        let before = self.automations.list.clone();
        let on = self.on_canvas(at);
        let Some(i) = self.automations.list.iter().position(|a| a.id == id) else { return };
        self.automations.last = Some(id);
        // It lies on top of the others from now on.
        let card = self.automations.list.remove(i);
        self.automations.list.push(card);
        let card = self.automations.list.last_mut().expect("just added");
        // A card that is nothing but this one step moves as a card.
        let whole = card.when.is_none() && card.steps.len() == 1 && hit == Hit::Step(vec![0]);
        let (load, grip) = match hit {
            Hit::Step(place) if !whole => match plan::take(&mut card.steps, &place) {
                Some(step) => (Load::Step(step), GRIP),
                None => return,
            },
            _ => (Load::Card(id), [on[0] - from[0], on[1] - from[1]]),
        };
        self.automations.moving = Some(Moving { load, fresh: false, before, grip, at, to: None });
    }

    fn drag_new(&mut self, load: &Load, d: &Drag) {
        let at = d.window_point();
        match d.phase {
            Phase::Down => {}
            Phase::Move => {
                if self.automations.moving.is_none() && d.dx.abs().max(d.dy.abs()) > SLOP {
                    self.automations.moving = Some(Moving { load: load.clone(), fresh: true, before: self.automations.list.clone(), grip: GRIP, at, to: None });
                }
                self.carry(at);
            }
            Phase::Up if self.automations.moving.is_some() => self.let_go(d.cancelled()),
            Phase::Up => {}
        }
    }

    fn carry(&mut self, at: [f32; 2]) {
        let on = self.on_canvas(at);
        let to = self.card_at(on).map(|(a, y)| (a.id, plan::landing(a, y))).filter(|_| self.over_canvas(at));
        let Some(m) = &mut self.automations.moving else { return };
        m.at = at;
        match m.load {
            Load::Card(id) => {
                let grip = m.grip;
                if let Some(a) = self.automations.list.iter_mut().find(|a| a.id == id) {
                    a.at = [(on[0] - grip[0]).max(0.0), (on[1] - grip[1]).max(0.0)];
                }
            }
            Load::Step(_) => m.to = to,
            Load::When(_) => m.to = to.map(|(id, _)| (id, Vec::new())),
        }
    }

    fn let_go(&mut self, cancelled: bool) {
        let Some(m) = self.automations.moving.take() else { return };
        if cancelled {
            self.automations.list = m.before;
            return;
        }
        // Anywhere else outside the canvas, such as on the top bar, a step goes back to its place.
        if !self.over_canvas(m.at) && !self.over_list(m.at) && !matches!(m.load, Load::Card(_)) {
            self.automations.list = m.before;
            return;
        }
        let gone = self.over_list(m.at);
        let on = self.on_canvas(m.at);
        let corner = [(on[0] - m.grip[0]).max(0.0), (on[1] - m.grip[1]).max(0.0)];
        let mut placed = None;
        match m.load {
            // Let go over the list at the left, it is gone.
            Load::Card(id) if gone => self.automations.list.retain(|a| a.id != id),
            _ if gone => {}
            Load::Card(_) => {}
            Load::Step(step) => {
                let (id, place) = m.to.unwrap_or_else(|| (self.add_card(None, corner), vec![0]));
                placed = Some((id, Some(place.clone())));
                if let Some(a) = self.automations.list.iter_mut().find(|a| a.id == id) {
                    plan::put(&mut a.steps, &place, step);
                }
            }
            Load::When(when) => {
                let id = match m.to {
                    Some((id, _)) => id,
                    None => self.add_card(None, corner),
                };
                self.set_when(id, when);
                placed = Some((id, None));
            }
        }
        if let Some((id, place)) = placed {
            self.automations.last = Some(id);
            if m.fresh {
                self.ask_value(id, place);
            }
        }
        // Nothing stays of a card that lost its only step.
        self.automations.list.retain(|a| a.when.is_some() || !a.steps.is_empty());
        self.changed(m.before);
    }

    fn add_card(&mut self, when: Option<When>, at: [f32; 2]) -> u32 {
        let list = &mut self.automations.list;
        let id = list.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        list.push(Automation { id, on: true, at, when, back: None, steps: Vec::new() });
        id
    }

    fn set_when(&mut self, id: u32, when: When) {
        if let Some(a) = self.automations.list.iter_mut().find(|a| a.id == id) {
            a.when = Some(when);
        }
    }

    /// Something in the list at the left was pressed, not dragged.
    fn add(&mut self, load: &Load) {
        let before = self.automations.list.clone();
        let [vx, vy, w, _] = self.automations.view;
        let corner = [vx - self.automations.origin[0], vy - self.automations.origin[1]];
        let last = self.automations.last.filter(|id| self.card(*id).is_some());
        let spot = |s: &App, height| plan::free_spot(&s.automations.list, corner, w, height);
        let (id, place) = match load {
            Load::When(when) => {
                let at = spot(self, plan::HEAD + plan::EMPTY + plan::FOOT);
                (self.add_card(Some(when.clone()), at), None)
            }
            Load::Step(step) => {
                let id = match last {
                    Some(id) => id,
                    None => {
                        let at = spot(self, plan::step_height(step) + plan::PAD * 2.0);
                        self.add_card(None, at)
                    }
                };
                let steps = &mut self.automations.list.iter_mut().find(|a| a.id == id).expect("found above").steps;
                steps.push(step.clone());
                (id, Some(vec![steps.len() - 1]))
            }
            Load::Card(_) => return,
        };
        self.automations.last = Some(id);
        self.changed(before);
        self.ask_value(id, place);
    }

    /// Opens the choice of what a new thing is about, when it has to be chosen.
    fn ask_value(&mut self, id: u32, place: Option<Place>) {
        let Some(a) = self.card(id) else { return };
        let what = match &place {
            None => match &a.when {
                Some(w) if !w.ready() => What::Value,
                _ => return,
            },
            Some(place) => match plan::step(&a.steps, place) {
                None => return,
                Some(s) if s.ask().is_some() => What::Question,
                Some(s) if !s.ready() => What::Value,
                Some(_) => return,
            },
        };
        self.open_value(Pop { id, place, ask: 0, what });
    }

    fn remove(&mut self, id: u32, place: Option<&Place>) {
        self.change(|list| {
            match place {
                None => list.retain(|a| a.id != id),
                Some(place) => {
                    if let Some(a) = list.iter_mut().find(|a| a.id == id) {
                        plan::take(&mut a.steps, place);
                    }
                }
            }
            list.retain(|a| a.when.is_some() || !a.steps.is_empty());
        });
    }

    /// What names in a text mean here.
    fn known(&self) -> cards::Known {
        let programs = self.automations.choose.games.iter().chain(&self.automations.choose.apps).map(|c| c.program.clone()).collect();
        self.status.as_ref().map(|s| cards::Known::new(s, programs, &self.automations.list)).unwrap_or_default()
    }

    /// A card as a text to keep, send to someone or have an AI change.
    fn copy_card(&mut self, id: u32, tx: &mut Tx) {
        let Some(a) = self.card(id) else { return };
        match cards::write(std::slice::from_ref(a), &self.known()) {
            Ok(text) => {
                tx.copy(text);
                self.note("Copied as text", Some("Change it anywhere, then paste it here with Ctrl+V.".into()));
            }
            Err(e) => self.problem("This card was not copied", format!("{e:#}")),
        }
    }

    /// Puts cards from such a text on the canvas.
    pub fn paste(&mut self, text: &str) {
        // An answer of an AI often has the text between lines such as ```toml.
        let text = match text.split_once("```") {
            Some((_, rest)) => rest.split_once('\n').map_or("", |(_, t)| t).split("```").next().unwrap_or_default(),
            None => text,
        };
        if !text.contains("[[automation]]") {
            return;
        }
        match cards::read(text, &self.known()) {
            Ok(new) => {
                let before = self.automations.list.clone();
                let [vx, vy, w, _] = self.automations.view;
                let corner = [vx - self.automations.origin[0], vy - self.automations.origin[1]];
                for a in new {
                    let list = &mut self.automations.list;
                    let id = list.iter().map(|a| a.id).max().unwrap_or(0) + 1;
                    let at = plan::free_spot(list, corner, w, plan::card_height(&a));
                    list.push(Automation { id, at, ..a });
                    self.automations.last = Some(id);
                }
                self.changed(before);
            }
            Err(e) => self.problem("This text has a mistake", format!("{e:#}")),
        }
    }

    fn duplicate(&mut self, id: u32, place: Option<&Place>) {
        self.change(|list| {
            let next = list.iter().map(|a| a.id).max().unwrap_or(0) + 1;
            let Some(a) = list.iter_mut().find(|a| a.id == id) else { return };
            match place {
                Some(place) => {
                    if let Some(step) = plan::step(&a.steps, place).cloned() {
                        let mut after = place.clone();
                        *after.last_mut().expect("a place is never empty") += 1;
                        plan::put(&mut a.steps, &after, step);
                    }
                }
                None => {
                    let at = [a.at[0] + 24.0, a.at[1] + 24.0];
                    // Two that start alike would do everything twice until one is changed.
                    let copy = Automation { id: next, at, on: false, ..a.clone() };
                    list.push(copy);
                }
            }
        });
    }
}

/// What can be dragged from the list at the left. `streams` when something here streams.
fn blocks(streams: bool) -> Vec<(&'static str, Vec<Load>)> {
    let mut starts = vec![
        When::Plugged { device: None },
        When::Unplugged { device: None },
        When::Running { program: None },
        When::Battery { device: None, under: 15 },
        When::Charging { device: None },
        When::Time { from: 18 * 60, to: 23 * 60, days: [true; 7] },
    ];
    if streams {
        starts.insert(3, When::Streaming { source: None });
    }
    let ask = Ask::one(When::Plugged { device: None });
    let steps = |list: Vec<Step>| list.into_iter().map(Load::Step).collect();
    vec![
        ("Starts when", starts.into_iter().map(Load::When).collect()),
        ("Devices", steps(vec![Step::Connect { device: None }, Step::Disconnect { device: None }, Step::Reconnect { device: None }])),
        ("Logic", steps(vec![Step::If { ask: ask.clone(), then: vec![], other: None }, Step::If { ask: ask.clone(), then: vec![], other: Some(vec![]) }, Step::Wait { seconds: 5 }, Step::Until { ask, limit: Some(300) }])),
        ("Computer", steps(vec![
            Step::Open { program: None },
            Step::Close { program: None },
            Step::Script { script: Script::default(), then: None },
            Step::Notify { text: String::new() },
            Step::Web { url: String::new() },
        ])),
    ]
}

/// Pictures of programs, by the name or the file they were asked for by.
type Pictures = HashMap<String, rune::Pixels>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::view;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn window(fill: fn(&mut App)) -> Runtime<App> {
        let mut s = App::new(None, (true, false));
        crate::window::sample::scene(&mut s, "devices");
        fill(&mut s);
        let mut rt = Runtime::new(s, view, (1040.0, 700.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.1);
        rt.frame(0.1);
        rt
    }

    /// A point of the canvas in the window.
    fn at(rt: &Runtime<App>, x: f32, y: f32) -> [f32; 2] {
        let [ox, oy] = rt.state.automations.origin;
        assert!(ox > 100.0 && oy > 40.0, "the canvas knows where it is");
        [ox + x, oy + y]
    }

    fn drag(rt: &mut Runtime<App>, from: [f32; 2], to: [f32; 2]) {
        rt.pointer_move(from[0], from[1]);
        rt.pointer_down(from[0], from[1]);
        for part in [0.2, 0.6, 1.0] {
            rt.pointer_move(from[0] + (to[0] - from[0]) * part, from[1] + (to[1] - from[1]) * part);
            rt.frame(0.05);
        }
        rt.pointer_up(to[0], to[1]);
        rt.frame(0.3);
        rt.frame(0.3);
    }

    fn middle(rt: &Runtime<App>, key: &str) -> [f32; 2] {
        rt.find(key).unwrap_or_else(|| panic!("no {key}")).into()
    }

    fn words(rt: &Runtime<App>, id: u32) -> Vec<&'static str> {
        rt.state.card(id).map_or_else(Vec::new, |a| a.steps.iter().map(|s| board::name(&Load::Step(s.clone()))).collect())
    }

    /// The middle of a row of the first card, on the canvas.
    const fn row(n: usize) -> f32 {
        16.0 + plan::HEAD + plan::PAD + plan::ROW * (n as f32 + 0.5)
    }

    #[test]
    fn a_step_goes_where_it_is_dragged_and_comes_back() {
        let mut rt = window(sample::fill);
        let before = rt.state.automations.list.clone();
        // From the first card into the second one's "else".
        let (from, to) = (at(&rt, 40.0, row(2)), at(&rt, 420.0, 16.0 + plan::HEAD + plan::PAD + plan::GAP + plan::GROUP + plan::ROW + plan::ELSE + 4.0));
        drag(&mut rt, from, to);
        assert_eq!(words(&rt, 1), ["Connect", "Connect", "Wait", "Run a script"]);
        let Step::If { other: Some(other), .. } = &rt.state.card(2).unwrap().steps[0] else { panic!() };
        assert!(matches!(other[0], Step::Open { .. }) && other.len() == 3, "{other:?}");
        assert!(rt.state.automations.moving.is_none() && rt.state.automations.pop.is_none());

        rt.key(KeyEvent { key: Key::Command('z'), mods: Mods { ctrl: true, cmd: true, ..Mods::default() } });
        rt.frame(0.1);
        assert_eq!(rt.state.automations.list, before);

        // In its own card, to the top.
        let (from, to) = (at(&rt, 40.0, row(3)), at(&rt, 60.0, row(0) - 10.0));
        drag(&mut rt, from, to);
        assert_eq!(words(&rt, 1), ["Wait", "Connect", "Connect", "Open", "Run a script"]);

        // Over nothing it gets a card of its own, which nothing starts.
        let (from, to) = (at(&rt, 40.0, row(0)), at(&rt, 700.0, 500.0));
        drag(&mut rt, from, to);
        let new = rt.state.automations.list.last().unwrap();
        assert!(new.when.is_none() && new.id == 5 && matches!(new.steps[..], [Step::Wait { .. }]));
        // That one step takes its card along, back to the first.
        let (from, to) = (at(&rt, 690.0, 500.0), at(&rt, 720.0, 420.0));
        drag(&mut rt, from, to);
        assert_eq!(rt.state.automations.list.len(), 5);
        assert_eq!(words(&rt, 5), ["Wait"]);
    }

    #[test]
    fn what_is_let_go_over_the_list_is_gone() {
        let mut rt = window(sample::fill);
        let (from, away) = (at(&rt, 40.0, row(0)), [60.0, 300.0]);
        drag(&mut rt, from, away);
        assert_eq!(words(&rt, 1), ["Connect", "Open", "Wait", "Run a script"]);
        let head = at(&rt, 30.0, 26.0);
        drag(&mut rt, head, away);
        assert!(rt.state.card(1).is_none());
        assert_eq!(rt.state.automations.list.len(), 3);
        // The top bar deletes nothing.
        let mut rt = window(sample::fill);
        let (step, head) = (at(&rt, 40.0, row(0)), at(&rt, 340.0, 26.0));
        drag(&mut rt, step, [500.0, 20.0]);
        assert_eq!(words(&rt, 1).len(), 5);
        drag(&mut rt, head, [500.0, 20.0]);
        assert_eq!(rt.state.card(2).unwrap().at[1], 0.0);
        let mut rt = window(sample::fill);
        // On its way it is where the pointer is, also over the list.
        let head = at(&rt, 30.0, 26.0);
        rt.pointer_move(head[0], head[1]);
        rt.pointer_down(head[0], head[1]);
        rt.pointer_move(60.0, 300.0);
        rt.frame(0.1);
        rt.frame(0.1);
        let x = middle(&rt, "card-1")[0];
        assert!((x - (60.0 - 14.0 + plan::WIDTH / 2.0)).abs() < 1.0, "{x}");
        rt.pointer_up(60.0, 300.0);
        rt.frame(0.1);
        assert_eq!(rt.state.automations.list.len(), 3);
        // A new thing that never got to the canvas leaves nothing behind.
        let from = middle(&rt, "new-Devices-Connect");
        drag(&mut rt, from, [60.0, 200.0]);
        assert_eq!(rt.state.automations.list.len(), 3);
    }

    #[test]
    fn a_card_moves_by_its_head_and_an_empty_place_moves_the_canvas() {
        let mut rt = window(sample::fill);
        let (from, to) = (at(&rt, 30.0, 26.0), at(&rt, 730.0, 226.0));
        drag(&mut rt, from, to);
        assert_eq!(rt.state.card(1).unwrap().at, [716.0, 216.0]);
        // It now reaches further than the window.
        rt.frame(0.1);
        let (from, to) = (at(&rt, 640.0, 560.0), at(&rt, 540.0, 560.0));
        let before = rt.state.automations.origin;
        drag(&mut rt, from, to);
        assert!(rt.state.automations.origin[0] < before[0], "{before:?} {:?}", rt.state.automations.origin);
        assert_eq!(rt.state.card(1).unwrap().at, [716.0, 216.0]);
    }

    #[test]
    fn an_automation_is_put_together_from_the_list() {
        let mut rt = window(sample::empty);
        rt.update(|s, _| {
            s.page = Page::Automations;
            s.status.as_mut().unwrap().automations = Some(Vec::new());
        });
        rt.frame(0.1);
        rt.frame(0.1);
        let from = middle(&rt, "new-Starts when-Plugged in");
        let to = at(&rt, 200.0, 100.0);
        drag(&mut rt, from, to);
        assert!(matches!(rt.state.automations.list[..], [Automation { on: true, when: Some(When::Plugged { device: None }), .. }]));
        assert!(rt.find("choices").is_some(), "it asks which device at once");
        rt.update(|s, _| s.close_value());
        rt.frame(0.3);
        let from = middle(&rt, "new-Devices-Disconnect");
        let to = at(&rt, 260.0, 180.0);
        drag(&mut rt, from, to);
        assert_eq!(words(&rt, 1), ["Disconnect"]);
        rt.update(|s, _| s.close_value());
        rt.frame(0.3);
        // Pressed, it goes under the last one.
        rt.click("new-Devices-Connect");
        rt.frame(0.1);
        assert_eq!(words(&rt, 1), ["Disconnect", "Connect"]);
        assert!(rt.state.automations.pop.is_some());
    }

    #[test]
    fn buttons_on_a_card_are_pressed_and_not_dragged() {
        let mut rt = window(sample::fill);
        let before = rt.state.automations.list.clone();
        for on in [false, true] {
            let [x, y] = middle(&rt, "on");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            let turned = rt.state.automations.list.iter().zip(&before).filter(|(now, was)| now.on != was.on).count();
            assert_eq!(turned, usize::from(!on));
        }
        let value = board::value_key(&Pop { id: 1, place: Some(vec![3]), ask: 0, what: What::Value });
        let [x, y] = middle(&rt, &value);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.3);
        assert!(rt.state.automations.pop.as_ref().is_some_and(|p| p.id == 1 && p.place == Some(vec![3])));
        rt.click("wait-60");
        rt.frame(0.3);
        // The last step of a card can be dragged by its words too.
        let (from, to) = (at(&rt, 120.0, row(4)), at(&rt, 60.0, row(0) - 10.0));
        drag(&mut rt, from, to);
        assert_eq!(words(&rt, 1), ["Run a script", "Connect", "Connect", "Open", "Wait"]);
        rt.key(KeyEvent { key: Key::Command('z'), mods: Mods { ctrl: true, cmd: true, ..Mods::default() } });
        rt.frame(0.1);
        assert_eq!(rt.state.card(1).unwrap().steps[3], Step::Wait { seconds: 60 });
        assert!(rt.state.automations.pop.is_none());
    }

    #[test]
    fn undoing_is_chosen_first_and_then_when() {
        let mut rt = window(sample::fill);
        let back = |rt: &Runtime<App>| rt.state.card(1).unwrap().back;
        for (open, want) in [("leave", None), ("undo", Some(0))] {
            rt.click(&board::value_key(&Pop { id: 1, place: None, ask: 0, what: What::Back }));
            rt.frame(0.3);
            rt.click(open);
            rt.frame(0.3);
            assert_eq!(back(&rt), want);
        }
        assert!(rt.find("undo-2").is_some() && rt.find("undo-3").is_none(), "it says what the three steps that can be undone come to");
        rt.click("2 min");
        rt.frame(0.3);
        assert_eq!(back(&rt), Some(120));
        assert!(rt.state.automations.pop.is_some());
        rt.update(|s, _| s.close_value());
        rt.frame(0.3);
        rt.click(&board::value_key(&Pop { id: 1, place: Some(vec![4]), ask: 0, what: What::Value }));
        rt.frame(0.3);
        assert!(rt.find("then-file").is_none());
        rt.click("then");
        rt.frame(0.3);
        assert!(rt.find("then-file").is_some() && matches!(rt.state.card(1).unwrap().steps[4], Step::Script { then: Some(_), .. }));
        // What can be filled in goes where the arguments are, apart from what is there.
        rt.click("program");
        rt.frame(0.1);
        rt.update(|s, _| s.close_value());
        let Step::Script { script, .. } = &rt.state.card(1).unwrap().steps[4] else { panic!() };
        assert_eq!(script.args, "--fast \"{program}\" {program}");
    }

    #[test]
    fn a_step_can_ask_more_than_one_thing() {
        let mut rt = window(sample::fill);
        let row = |ask| board::value_key(&Pop { id: 2, place: Some(vec![0]), ask, what: What::Value });
        let asked = |rt: &Runtime<App>| rt.state.card(2).unwrap().steps[0].ask().unwrap().clone();
        let before = asked(&rt);
        for keep in [false, true] {
            rt.click(&row(0));
            rt.frame(0.3);
            rt.click("more");
            rt.frame(0.3);
            assert_eq!(asked(&rt).also.len(), 1);
            if keep {
                rt.click("Time of day-kind");
                rt.frame(0.3);
            }
            rt.update(|s, _| s.close_value());
            rt.frame(0.3);
            assert_eq!(asked(&rt).also.len(), usize::from(keep), "nothing stays of one that was not chosen");
        }
        rt.click(&row(1));
        rt.frame(0.3);
        rt.click("any");
        rt.frame(0.3);
        assert!(asked(&rt).any);
        rt.click("remove");
        rt.frame(0.3);
        assert_eq!(asked(&rt).all().count(), 1);
        assert_eq!(asked(&rt).when, before.when);
    }

    #[test]
    fn what_was_changed_elsewhere_is_shown_unless_something_is_being_changed_here() {
        let mut rt = window(sample::fill);
        let others = |n: u32| Saved { automations: vec![Automation { id: n, on: true, at: [0.0; 2], when: None, back: None, steps: vec![Step::Wait { seconds: n }] }], changed: u64::from(n) };
        rt.update(|s, _| s.take_automations(others(7)));
        assert_eq!((words(&rt, 7), rt.state.automations.has), (vec!["Wait"], 7));
        rt.update(|s, _| s.change(|list| list[0].on = false));
        rt.update(|s, _| s.take_automations(others(8)));
        assert!(rt.state.card(8).is_none() && !rt.state.card(7).unwrap().on, "this is not saved yet");
        rt.update(|s, _| {
            s.automations.saved = s.automations.edits;
            s.take_automations(others(8));
        });
        assert!(rt.state.card(7).is_none() && rt.state.card(8).is_some());
        assert!(rt.state.automations.past.is_empty());
    }

    #[test]
    fn a_card_can_be_pasted_from_a_text() {
        let mut rt = window(sample::fill);
        let before = rt.state.automations.list.clone();
        let text = cards::write(&before[..1], &rt.state.known()).unwrap();
        rt.paste(format!("Here it is:\n```toml\n{text}```\nEnjoy!"));
        rt.frame(0.1);
        let list = &rt.state.automations.list;
        assert_eq!(list.len(), before.len() + 1);
        let new = list.last().unwrap();
        assert_eq!((&new.when, &new.steps), (&before[0].when, &before[0].steps));
        assert!(new.at != before[0].at && !before.iter().any(|a| a.id == new.id));
        // Anything else that is pasted is no business of this page, and a mistake adds nothing.
        rt.paste("hello");
        rt.paste("[[automation]]\nsteps = [{ do = \"dance\" }]");
        rt.frame(0.1);
        assert_eq!(rt.state.automations.list.len(), before.len() + 1);
        assert!(rt.state.notes.iter().any(|n| n.detail.as_deref().is_some_and(|d| d.contains("step 1: unknown variant `dance`"))));
    }
}
