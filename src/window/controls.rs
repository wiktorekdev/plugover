//! The control test: what a wheel or pad plugged in here reads right now, and how well.

use super::{App, Sheet, icons, look::{self, Look, Tone, button, dialog, ghost, notice, quiet, when}};
use crate::{api::{Axis, DeviceStatus, InputNode}, catalog::{self, Kind, PadFamily}, hostd::{self, Request}};
use rune::{Color, El, LineCap, Path, Shape, col, el, row, text};
use rune_kit::{LineChart, SegmentedControl, Slider};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, f32::consts::{PI, TAU}, sync::Arc, thread, time::{Duration, Instant}};

const READ: Duration = Duration::from_millis(40);
const IDLE: Duration = Duration::from_millis(750);
const DRIFT: Duration = Duration::from_secs(3);
const CIRCLES: Duration = Duration::from_secs(20);
const SECTORS: usize = 36;
/// Milliseconds without a report after which a control counts as resting.
const PAUSE: f32 = 100.0;
/// Report rate readings kept for the graph.
const TRAIL: usize = 100;

// Linux button codes (linux/input-event-codes.h).
const SOUTH: u16 = 0x130;
const EAST: u16 = 0x131;
const NORTH: u16 = 0x133;
const WEST: u16 = 0x134;
const L1: u16 = 0x136;
const L2: u16 = 0x138;
const SELECT: u16 = 0x13a;
const HOME: u16 = 0x13c;
const L3: u16 = 0x13d;
/// The D-pad's up, right, down, left.
const ARROWS: [u16; 4] = [0x220, 0x223, 0x221, 0x222];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Drift,
    Circularity,
    Rate,
    Feedback,
}

#[derive(Deserialize)]
struct Gaps {
    gaps: Vec<f32>,
}

/// The report rate, going on while its tool is open.
#[derive(Default)]
struct Rate {
    now: f32,
    jitter: f32,
    peak: f32,
    /// Time and count of every gap so far.
    total: (f32, u32),
    trail: Vec<f32>,
}

impl Rate {
    /// Takes the next gaps in milliseconds. Longer ones are the control resting, not its rate.
    fn take(&mut self, gaps: &[f32]) {
        let gaps: Vec<f32> = gaps.iter().copied().filter(|g| *g < PAUSE).collect();
        let (sum, n) = (gaps.iter().sum::<f32>(), gaps.len() as f32);
        if gaps.len() < 2 || sum <= 0.0 {
            return;
        }
        let mean = sum / n;
        self.now = 1000.0 / mean;
        self.jitter = (gaps.iter().map(|g| (g - mean).powi(2)).sum::<f32>() / n).sqrt();
        self.peak = self.peak.max(self.now);
        self.total = (self.total.0 + sum, self.total.1 + gaps.len() as u32);
        if self.trail.len() == TRAIL {
            self.trail.remove(0);
        }
        self.trail.push(self.now);
    }

    fn average(&self) -> f32 {
        1000.0 * self.total.1 as f32 / self.total.0
    }
}

/// One node's tests.
struct Lab {
    tool: Option<Tool>,
    /// The sticks' traces, left and right.
    trace: [Vec<[f32; 2]>; 2],
    until: Option<Instant>,
    waiting: bool,
    rate: Rate,
    /// Measuring the report rate goes on while this is held.
    measuring: Option<Arc<()>>,
    level: f32,
    zone: f32,
    said: Option<String>,
    error: Option<String>,
    seen: HashSet<u16>,
}

impl Lab {
    /// The tool shown: the one picked, or the first there is.
    fn open(&self, n: &InputNode, pad: bool) -> Tool {
        self.tool.unwrap_or_else(|| tools(n, pad)[0].0)
    }
}

fn tools(n: &InputNode, pad: bool) -> Vec<(Tool, &'static str)> {
    let mut tools = Vec::new();
    if pad {
        tools.extend([(Tool::Drift, "Drift"), (Tool::Circularity, "Circularity")]);
    }
    tools.push((Tool::Rate, "Report rate"));
    if n.feedback.is_some() {
        tools.push((Tool::Feedback, "Feedback"));
    }
    tools
}

/// Whether the node is drawn as a pad. `wheel`: it belongs to one.
fn is_pad(n: &InputNode, wheel: bool) -> bool {
    !wheel && n.buttons.contains(&SOUTH) && stick(n, 0).is_some()
}

impl Default for Lab {
    fn default() -> Self {
        Self { tool: None, trace: Default::default(), until: None, waiting: false, rate: Rate::default(), measuring: None, level: 5.0, zone: 5.0, said: None, error: None, seen: HashSet::new() }
    }
}

#[derive(Default)]
pub struct State {
    /// Reading goes on while this is held; closing the sheet drops it.
    _reading: Option<Arc<()>>,
    nodes: Option<Vec<InputNode>>,
    /// The device is a wheel.
    wheel: bool,
    error: Option<String>,
    labs: HashMap<usize, Lab>,
    /// The numbers of every axis are listed too.
    axes: bool,
}

#[derive(Deserialize)]
struct Inputs {
    nodes: Vec<InputNode>,
}

/// Where an axis is between its ends, 0 to 1.
fn share(a: &Axis) -> f32 {
    if a.max <= a.min { 0.5 } else { ((f64::from(a.value) - f64::from(a.min)) / (f64::from(a.max) - f64::from(a.min))).clamp(0.0, 1.0) as f32 }
}

fn axis(n: &InputNode, code: u16) -> Option<&Axis> {
    n.axes.iter().find(|a| a.code == code)
}

fn unit(n: &InputNode, code: u16) -> f32 {
    axis(n, code).map_or(0.5, share)
}

/// A stick's place, from -1 to 1 both ways.
fn stick(n: &InputNode, code: u16) -> Option<[f32; 2]> {
    Some([share(axis(n, code)?) * 2.0 - 1.0, share(axis(n, code + 1)?) * 2.0 - 1.0])
}

#[derive(Debug, PartialEq)]
struct Stats {
    mean: f32,
    peak: f32,
    /// The furthest reach in each tenth-of-a-turn sector of the rim, or none.
    sectors: [f32; SECTORS],
    /// How far the outline is from a circle, once every sector was reached.
    error: Option<f32>,
}

fn stats(points: &[[f32; 2]]) -> Stats {
    let (mut sum, mut peak, mut sectors) = (0.0, 0f32, [0f32; SECTORS]);
    for [x, y] in points {
        let r = x.hypot(*y);
        sum += r;
        peak = peak.max(r);
        // Closer in, the direction means little and the edge was not being traced.
        if r >= 0.5 {
            let i = (y.atan2(*x).rem_euclid(TAU) / TAU * SECTORS as f32) as usize % SECTORS;
            sectors[i] = sectors[i].max(r);
        }
    }
    let error = sectors.iter().all(|r| *r > 0.0).then(|| (sectors.iter().map(|r| (r - 1.0).powi(2)).sum::<f32>() / SECTORS as f32).sqrt());
    Stats { mean: sum / points.len().max(1) as f32, peak, sectors, error }
}

impl State {
    fn take(&mut self, nodes: Vec<InputNode>) {
        for (i, n) in nodes.iter().enumerate() {
            let lab = self.labs.entry(i).or_default();
            lab.seen.extend(&n.pressed);
            match lab.until {
                Some(end) if Instant::now() < end => {
                    for (trace, code) in lab.trace.iter_mut().zip([0, 3]) {
                        trace.extend(stick(n, code));
                    }
                }
                _ => lab.until = None,
            }
        }
        self.nodes = Some(nodes);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample_rate(&mut self) {
        let lab = self.labs.entry(0).or_default();
        lab.tool = Some(Tool::Rate);
        (0..60).for_each(|i| lab.rate.take(&[2.0, 2.0 + (i % 7) as f32 * 0.05]));
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample(&mut self, node: InputNode, circles: bool) {
        let before: Vec<u16> = node.buttons.iter().step_by(2).copied().collect();
        self.take(vec![node]);
        self.labs.entry(0).or_default().seen.extend(before);
        if circles {
            let lab = self.labs.entry(0).or_default();
            lab.tool = Some(Tool::Circularity);
            for (i, t) in lab.trace.iter_mut().enumerate() {
                *t = (0..120 - i * 40).map(|a| (a as f32 / 120.0 * TAU).sin_cos()).map(|(y, x)| [x, y * 0.94]).collect();
            }
        }
    }
}

impl App {
    pub fn test_controls(&mut self, relay: &str, busid: &str) {
        let alive = Arc::new(());
        let watch = Arc::downgrade(&alive);
        let wheel = self.relay(relay).is_some_and(|r| r.devices.iter().any(|d| d.info.busid == busid && d.info.identity.kind == Kind::Wheel));
        self.controls = State { _reading: Some(alive), wheel, ..State::default() };
        if !self.sheets.iter().any(|x| matches!(x, Sheet::Controls { .. })) {
            self.open(Sheet::Controls { relay: relay.into(), busid: busid.into() });
        }
        let Some((socket, handle)) = self.api.clone() else { return };
        let (relay, busid) = (relay.to_string(), busid.to_string());
        thread::spawn(move || {
            while watch.strong_count() > 0 {
                let answer = hostd::ask::<Inputs>(&socket, &Request::Inputs { relay: Some(relay.clone()), busid: busid.clone() }).map_err(|e| format!("{e:#}"));
                let wait = match &answer {
                    Ok(i) if !i.nodes.is_empty() => READ,
                    _ => IDLE,
                };
                let (failed, held) = (answer.is_err(), watch.clone());
                let (relay, busid) = (relay.clone(), busid.clone());
                handle.update(move |s, _| {
                    // This may be another device's test by now.
                    if held.strong_count() == 0 {
                        return;
                    }
                    match answer {
                        Ok(i) => {
                            s.controls.take(i.nodes);
                            s.measure_rates(&relay, &busid);
                        }
                        Err(e) => s.controls.error = Some(e),
                    }
                });
                if failed {
                    return;
                }
                thread::sleep(wait);
            }
        });
    }

    /// Starts measuring where the report rate is open and nothing measures it yet.
    fn measure_rates(&mut self, relay: &str, busid: &str) {
        let Some((socket, handle)) = self.api.clone() else { return };
        let wheel = self.controls.wheel;
        let nodes = self.controls.nodes.iter().flatten().enumerate();
        for (node, n) in nodes {
            let lab = self.controls.labs.entry(node).or_default();
            if lab.measuring.is_some() || lab.open(n, is_pad(n, wheel)) != Tool::Rate {
                continue;
            }
            let alive = Arc::new(());
            let watch = Arc::downgrade(&alive);
            lab.measuring = Some(alive);
            let (socket, handle) = (socket.clone(), handle.clone());
            let request = Request::Measure { relay: relay.into(), busid: busid.into(), node };
            thread::spawn(move || {
                while watch.strong_count() > 0 {
                    let answer = hostd::ask::<Gaps>(&socket, &request).map_err(|e| format!("{e:#}"));
                    let (failed, held) = (answer.is_err(), watch.clone());
                    handle.update(move |s, _| {
                        let Some(lab) = s.controls.labs.get_mut(&node).filter(|_| held.strong_count() > 0) else { return };
                        match answer {
                            Ok(r) => lab.rate.take(&r.gaps),
                            Err(e) => lab.error = Some(e),
                        }
                    });
                    if failed {
                        return;
                    }
                }
            });
        }
    }

    fn run_tool(&mut self, relay: &str, busid: &str, node: usize, tool: Tool) {
        let lab = self.controls.labs.entry(node).or_default();
        (lab.error, lab.said) = (None, None);
        match tool {
            Tool::Drift | Tool::Circularity => {
                lab.trace = Default::default();
                lab.until = if lab.until.is_some() { None } else { Some(Instant::now() + if tool == Tool::Drift { DRIFT } else { CIRCLES }) };
            }
            // Runs by itself; this is the retry.
            Tool::Rate => lab.measuring = None,
            Tool::Feedback => {
                lab.waiting = true;
                let body = json!({"relay":relay,"busid":busid,"node":node,"level":lab.level as u8,"confirm":true});
                self.app_action::<Value>("pulse", body, move |s, answer, _| {
                    let Some(lab) = s.controls.labs.get_mut(&node) else { return };
                    lab.waiting = false;
                    match answer {
                        Ok(_) => lab.said = Some("Pulse sent".into()),
                        Err(e) => lab.error = Some(e),
                    }
                });
            }
        }
    }
}

pub fn sheet(s: &App, l: &Look, relay: &str, busid: &str, layer: &mut Vec<El>) {
    let Some(d) = s.relay(relay).and_then(|r| r.devices.iter().find(|d| d.info.busid == busid)) else { return };
    let c = &s.controls;
    let mut body = col().key("controls").w_full().gap(20.0);
    if let Some(e) = &c.error {
        let (relay, busid) = (relay.to_string(), busid.to_string());
        body = body.child(notice(l, "error", e)).child(button(l, "retry", "Retry", Some(&icons::REFRESH_CW), Tone::Plain).on_press(move |s: &mut App| s.test_controls(&relay, &busid)));
    } else if let Some(nodes) = &c.nodes {
        if nodes.is_empty() {
            body = body.child(text("No game controls detected. Check the connection on this PC.").key("none").font(look::BODY).color(l.dim).wrap());
        }
        for (i, n) in nodes.iter().enumerate() {
            if nodes.len() > 1 {
                body = body.child(text(n.name.clone()).key(format!("node-name{i}")).font(look::HEAD).color(l.ink));
            }
            body = body.child(node(c, l, relay, busid, i, n, d));
        }
    } else {
        body = body.child(row().key("wait").w_full().h(120.0).center().child(look::spinner(l)));
    }
    dialog("controls-dialog", &d.info.identity.title, "Input test", 1040.0).child(look::inside(body)).build(&l.k, layer);
}

/// What is printed on a pad's buttons: the face ones up, right, down, left, and the rest from the
/// left bumper on, in Linux's order. Sony calls Share Create since the PS5.
fn printed(family: Option<PadFamily>, ps5: bool) -> ([&'static str; 4], [&'static str; 9]) {
    match family {
        Some(PadFamily::Xbox) => (["Y", "B", "A", "X"], ["LB", "RB", "LT", "RT", "View", "Menu", "Xbox", "LS", "RS"]),
        Some(PadFamily::Playstation) => (["△", "○", "✕", "□"], ["L1", "R1", "L2", "R2", if ps5 { "Create" } else { "Share" }, "Options", "PS", "L3", "R3"]),
        Some(PadFamily::Nintendo) => (["X", "A", "B", "Y"], ["L", "R", "ZL", "ZR", "−", "+", "Home", "LS", "RS"]),
        None => (["N", "E", "S", "W"], ["LB", "RB", "LT", "RT", "Select", "Start", "Home", "L3", "R3"]),
    }
}

/// The pedals of a wheel as they stand on the floor.
const PEDALS: [&str; 3] = ["Clutch", "Brake", "Gas"];

/// The axes of [`PEDALS`] on wheels whose order is known, and whether they are at their highest while
/// the pedals are not pressed. From https://github.com/berarma/oversteer, which supports them all.
fn pedals_of(id: &str) -> Option<([u16; 3], bool)> {
    Some(match id {
        // Logitech G25, G27, G29, G923 for PlayStation
        "046d:c299" | "046d:c29b" | "046d:c24f" | "046d:c266" => ([1, 5, 2], true),
        // Logitech G920, G923 for Xbox
        "046d:c262" | "046d:c26e" => ([5, 2, 1], true),
        // Logitech G PRO
        "046d:c268" | "046d:c272" => ([5, 4, 3], false),
        // Thrustmaster T150, TMX, T248
        "044f:b677" | "044f:b67f" | "044f:b696" => ([6, 1, 5], true),
        _ => return None,
    })
}

fn axis_name(code: u16) -> String {
    const NAMES: [&str; 11] = ["X", "Y", "Z", "RX", "RY", "RZ", "Throttle", "Rudder", "Wheel", "Gas", "Brake"];
    match code {
        16..=23 => format!("Hat {} {}", 1 + (code - 16) / 2, if code.is_multiple_of(2) { "X" } else { "Y" }),
        _ => NAMES.get(usize::from(code)).map_or(format!("Axis {code}"), |n| n.to_string()),
    }
}

fn node(c: &State, l: &Look, relay: &str, busid: &str, i: usize, n: &InputNode, d: &DeviceStatus) -> El {
    let (kind, family) = (d.info.identity.kind, d.pad);
    let none = Lab::default();
    let lab = c.labs.get(&i).unwrap_or(&none);
    let pad = is_pad(n, kind == Kind::Wheel);
    let wheel = (kind == Kind::Wheel).then(|| axis(n, 8).or_else(|| axis(n, 0))).flatten();
    let (face, rest) = printed(family, catalog::is_ps5_pad(&d.info.id));
    let known = wheel.and_then(|_| pedals_of(&d.info.id));
    // The sheet is 1040 wide where it fits.
    let narrow = l.width < 1090.0;
    let zoom = if narrow { 0.635 } else { 1.0 };

    let mut head = row().key("live").w_full().h(34.0).center_y().justify_between().child(
        row().key("say").gap(8.0).center_y().child(el().key("dot").size(7.0, 7.0).radius(3.5).fill(l.violet)).child(text("Live input").key("text").font(look::STRONG).color(l.ink)),
    );
    if !n.buttons.is_empty() {
        head = head.child(
            row().key("tested").gap(6.0).center_y()
                .child(text(format!("{} / {} buttons tested", lab.seen.len(), n.buttons.len())).key("count").font(look::SMALL).color(l.dim))
                .child(quiet(l, "reset", "Reset tested buttons", &icons::ROTATE_CCW).on_press(move |s: &mut App| {
                    if let Some(lab) = s.controls.labs.get_mut(&i) {
                        lab.seen.clear();
                    }
                })),
        );
    }
    let mut out = col().key("controls").w(520.0 * zoom).gap(16.0).child(head);
    if pad {
        out = out.child(triggers(l, n, rest, &lab.seen)).child(row().key("pad-row").w_full().justify_center().child(
            el().key("pad-box").size(520.0 * zoom, 317.0 * zoom).child(gamepad(n, &lab.seen, face, rest, family).absolute(0.0, 0.0).origin(0.0, 0.0).scale(zoom)),
        ));
    }
    if wheel.is_some() || kind == Kind::Pedals {
        let mut bank = row().key("drive").w_full().flex_wrap().gap(32.0 * zoom).center();
        if let Some(w) = wheel {
            bank = bank.child(steering(l, share(w), zoom));
        }
        let pedals: Vec<El> = match known {
            Some((codes, up)) => codes.iter().zip(PEDALS).filter_map(|(code, name)| axis(n, *code).map(|a| pedal(l, a, name, up))).collect(),
            None => n.axes.iter().filter(|a| wheel.is_none_or(|w| w.code != a.code) && a.code < 16).map(|a| pedal(l, a, &axis_name(a.code), false)).collect(),
        };
        out = out.child(bank.child(row().key("pedals").gap(22.0).items_end().children(pedals)));
    }

    let name = |a: &Axis| match a.code {
        _ if wheel.is_some_and(|w| w.code == a.code) => "Steering".into(),
        code if known.is_some_and(|(codes, _)| codes.contains(&code)) => PEDALS[known.unwrap().0.iter().position(|x| *x == code).unwrap()].into(),
        0 if pad => "Left X".into(),
        1 if pad => "Left Y".into(),
        3 if pad => "Right X".into(),
        4 if pad => "Right Y".into(),
        2 if pad => rest[2].into(),
        5 if pad => rest[3].into(),
        code => axis_name(code),
    };
    let axes = n.axes.iter().map(|a| {
        row().key(format!("axis{}", a.code)).w(if narrow { 330.0 } else { 252.0 }).gap(10.0).center_y()
            .child(text(name(a)).key("name").font(look::SMALL).color(l.dim).w(54.0))
            .child(bar(l, share(a)))
            .child(text(a.value.to_string()).key("value").font(look::SMALL).color(l.ink).w(46.0))
    });
    // A pad, a wheel and pedals are drawn above; anything else has only this list.
    let drawn = pad || wheel.is_some() || kind == Kind::Pedals;
    if drawn && !n.axes.is_empty() {
        let toggle = ghost(l, "all-axes", if c.axes { "Hide axis values" } else { "Show axis values" }, &icons::LIST);
        out = out.child(row().key("more").w_full().child(toggle.expanded(c.axes).on_press(|s: &mut App| s.controls.axes ^= true)));
    }
    if !drawn || c.axes {
        out = out.child(row().key("axes").w_full().flex_wrap().gap(if narrow { 6.0 } else { 16.0 }).children(axes));
    }
    // The picture of a pad shows its usual buttons, so only those it has besides are listed.
    let drawn = |b: &u16| pad && ([NORTH, EAST, SOUTH, WEST].contains(b) || ARROWS.contains(b) || (L1..=L3 + 1).contains(b));
    let keys: Vec<El> = n.buttons.iter().enumerate().filter(|(_, b)| !drawn(b)).map(|(at, b)| {
        let label = if pad { format!("B{}", at + 1) } else { (at + 1).to_string() };
        let (down, seen) = (n.pressed.contains(b), lab.seen.contains(b));
        el().key(format!("key{b}")).h(28.0).min_w(34.0).px(9.0).center().radius(6.0)
            .fill(if down { l.violet } else if seen { l.violet.alpha(0.16) } else { l.raised })
            .child(text(label).key("text").font(look::SMALL).color(if down { l.base } else if seen { l.violet } else { l.dim }))
    }).collect();
    if !keys.is_empty() {
        out = out.child(row().key("keys").w_full().flex_wrap().gap(6.0).children(keys));
    }
    // Side by side, so both fit on the screen.
    row().key(format!("node{i}")).w_full().flex_wrap().items_start().gap(28.0).child(out).child(laboratory(l, lab, relay, busid, i, n, pad))
}

fn bar(l: &Look, value: f32) -> El {
    el().key("bar").h(6.0).grow(1.0).radius(3.0).fill(l.raised).child(el().key("level").h_full().w_frac(value.clamp(0.0, 1.0)).radius(3.0).fill(l.violet))
}

fn triggers(l: &Look, n: &InputNode, rest: [&'static str; 9], seen: &HashSet<u16>) -> El {
    let sides = [(2, 0), (5, 1)].into_iter().filter_map(|(code, i)| {
        let button = L2 + i;
        let down = n.pressed.contains(&button);
        if axis(n, code).is_none() && !n.buttons.contains(&button) {
            return None;
        }
        let value = axis(n, code).map_or(f32::from(u8::from(down)), share);
        Some(
            row().key(format!("trigger{i}")).grow(1.0).gap(12.0).center_y()
                .child(text(rest[2 + usize::from(i)]).key("name").font(look::STRONG).color(if down { l.violet } else if seen.contains(&button) { l.ink } else { l.dim }).w(28.0))
                .child(bar(l, value))
                .child(text(format!("{:.0}%", value * 100.0)).key("value").font(look::SMALL).color(l.dim).w(40.0)),
        )
    });
    row().key("triggers").w_full().gap(32.0).children(sides)
}

fn disc(s: Shape, [x, y]: [f32; 2], r: f32, color: Color) -> Shape {
    s.rounded_rect([x - r, y - r, r * 2.0, r * 2.0], r, color)
}

fn ring(s: Shape, at: [f32; 2], r: f32, width: f32, color: Color) -> Shape {
    s.stroke_path(&Path::arc(at, r, 0.0, TAU), width, LineCap::Butt, color)
}

/// A pad seen from above, in a 520 by 317 space. What was pressed since the test began has a violet edge.
fn gamepad(n: &InputNode, seen: &HashSet<u16>, face: [&'static str; 4], rest: [&'static str; 9], family: Option<PadFamily>) -> El {
    const BODY: &str = "M166 42 Q115 24 83 54 C40 93 20 227 24 265 C28 305 59 309 84 279 L142 206 Q153 193 169 206 Q194 222 221 202 H299 Q326 222 351 206 Q367 193 378 206 L436 279 C461 309 492 305 496 265 C500 227 480 93 437 54 Q405 24 354 42 Q260 37 166 42Z";
    let c = Color::srgb;
    let even = family == Some(PadFamily::Playstation);
    let (shell, edge, well, part, rim) = if even { (c(0xdfe1ee), c(0x9699b4), c(0x2a2b36), c(0x3b3c49), c(0x686a7c)) } else { (c(0x3b3d4e), c(0x767a93), c(0x14151d), c(0x30313d), c(0x68697c)) };
    let lit = c(0xa77cff);
    let down = |b: u16| n.pressed.contains(&b);
    let on = |b: u16, off: Color| if down(b) { lit } else { off };
    let tested = c(0x7a5cc4);
    let edge_of = |b: u16| if seen.contains(&b) { (2.0, tested) } else { (1.5, rim) };
    // A box with that edge.
    let key = |s: Shape, [x, y, w, h]: [f32; 4], r: f32, b: u16| {
        let s = if seen.contains(&b) { s.rounded_rect([x - 2.0, y - 2.0, w + 4.0, h + 4.0], r + 2.0, tested) } else { s };
        s.rounded_rect([x, y, w, h], r, on(b, part))
    };

    let mut s = Shape::new();
    for (i, x) in [(0, 92.0), (1, 350.0)] {
        s = key(s, [x, 10.0, 78.0, 44.0], 14.0, L1 + i);
    }
    s = s.fill_svg(BODY, shell).stroke_svg(BODY, 1.6, LineCap::Round, edge);
    if even {
        s = s.rounded_rect([182.0, 46.0, 156.0, 70.0], 10.0, c(0xc9ccdd));
    }
    for (i, x) in [(0, 153.0), (1, 367.0)] {
        s = key(s, [x - 6.0, 54.0, 12.0, 25.0], 6.0, SELECT + i);
    }
    let home = [260.0, if even { 162.0 } else { 88.0 }];
    let (width, color) = edge_of(HOME);
    s = ring(disc(s, home, 14.0, on(HOME, well)), home, 14.0, width, color);

    let mut pads = vec![(if even { [189.0, 171.0] } else { [113.0, 114.0] }, 0, L3)];
    if stick(n, 3).is_some() {
        pads.push(([331.0, 171.0], 3, L3 + 1));
    }
    for (at, code, button) in pads {
        let [x, y] = stick(n, code).unwrap_or_default();
        let cap = [at[0] + x * 11.0, at[1] + y * 11.0];
        s = ring(disc(s, at, 38.0, well), at, 38.0, 1.5, rim);
        // It moves all the time, so it stays calm: only its ring lights up, and only while pressed in.
        s = ring(disc(s, cap, 25.0, part), cap, 25.0, 1.5, rim);
        s = if down(button) { ring(s, cap, 16.0, 3.0, lit) } else { ring(s, cap, 18.0, 1.0, rim) };
    }

    let cross = if even { [111.0, 115.0] } else { [189.0, 171.0] };
    s = ring(disc(s, cross, 38.0, well), cross, 38.0, 1.5, rim);
    let hat = [unit(n, 16), unit(n, 17)];
    for (i, button) in ARROWS.into_iter().enumerate() {
        // Up, right, down, left; hats report them as an axis at its end.
        let held = down(button) || (axis(n, 16).is_some() && [hat[1] < 0.2, hat[0] > 0.8, hat[1] > 0.8, hat[0] < 0.2][i]);
        let (sin, cos) = (i as f32 * PI / 2.0).sin_cos();
        let spin = |[x, y]: [f32; 2]| [cross[0] + x * cos - y * sin, cross[1] + x * sin + y * cos];
        let arm: Vec<[f32; 2]> = [[0.0, -3.0], [-11.0, -13.0], [-11.0, -33.0], [11.0, -33.0], [11.0, -13.0]].map(spin).to_vec();
        s = s.fill(arm, if held { lit } else if seen.contains(&button) { c(0x564684) } else { part });
    }
    let mut out = el().key("pad").role("img").label("Stick positions, D-pad and face buttons").size(520.0, 317.0);
    let colors = if even { [0x60dec8, 0xff9099, 0x96bbff, 0xeda3ed] } else { [0xffd06b, 0xff8579, 0x7de698, 0x85bfff] }.map(c);
    let mut words = Vec::new();
    for (i, (button, [dx, dy])) in [NORTH, EAST, SOUTH, WEST].into_iter().zip([[0.0, -32.0], [32.0, 0.0], [0.0, 32.0], [-32.0, 0.0]]).enumerate() {
        let at = [409.0 + dx, 115.0 + dy];
        let (width, color) = edge_of(button);
        s = ring(disc(s, at, 17.0, if down(button) { lit } else { well }), at, 17.0, width, color);
        words.push((face[i], at, 34.0, if down(button) { c(0x13121e) } else { colors[i] }, 16.0));
    }
    for (i, x) in [(0, 131.0), (1, 389.0)] {
        words.push((rest[usize::from(i as u8)], [x, 24.0], 78.0, if down(L1 + i) { c(0x150e2c) } else { Color::WHITE }, 12.5));
    }
    out = out.shape(s);
    for (i, (word, [x, y], w, color, size)) in words.into_iter().enumerate() {
        out = out.child(el().key(format!("word{i}")).absolute(x - w / 2.0, y - 14.0).size(w, 28.0).center().a11y_hidden().child(text(word).key("text").font(rune::TextStyle::new(size, 600.0)).color(color)));
    }
    out
}

fn steering(l: &Look, at: f32, zoom: f32) -> El {
    let c = Color::srgb;
    let mid = [110.0, 110.0];
    let mut s = Shape::new().fill_svg("M18 92L110 104L202 92V116L136 130L121 204H99L84 130L18 116Z", c(0x9496a6));
    s = ring(ring(s, mid, 94.0, 27.0, c(0x0d0e15)), mid, 94.0, 22.0, c(0x353745));
    s = s.stroke_path(&Path::arc(mid, 94.0, -PI / 2.0 - 0.1, -PI / 2.0 + 0.1), 23.0, LineCap::Butt, c(0xb09bff));
    s = ring(disc(s, mid, 38.0, c(0x11111a)), mid, 38.0, 6.0, c(0x34354a));
    col().key("steering").items_center().gap(12.0)
        .child(el().key("wheel-box").size(220.0 * zoom, 220.0 * zoom).child(el().key("wheel").role("img").label("Steering position").size(220.0, 220.0).absolute(110.0 * (zoom - 1.0), 110.0 * (zoom - 1.0)).shape(s).rotate((at - 0.5) * 300f32.to_radians()).scale(zoom)))
        .child(text(format!("{:.0}%", (at - 0.5) * 200.0)).key("value").font(look::HEAD).color(l.ink))
}

/// How far a pedal is down. `up` is an axis at its highest while it is not pressed.
fn pressed(a: &Axis, up: bool) -> f32 {
    if up { 1.0 - share(a) } else { share(a) }
}

fn pedal(l: &Look, a: &Axis, name: &str, up: bool) -> El {
    let v = pressed(a, up);
    col().key(format!("pedal{}", a.code)).items_center().gap(6.0)
        .child(col().key("travel").size(34.0, 150.0).justify_end().radius(7.0).fill(l.raised).child(el().key("level").w_full().h(150.0 * v).radius(7.0).fill(l.violet)))
        .child(text(name).key("name").font(look::STRONG).color(l.ink))
        .child(text(format!("{:.0}%", v * 100.0)).key("value").font(look::SMALL).color(l.dim))
}

fn laboratory(l: &Look, lab: &Lab, relay: &str, busid: &str, i: usize, n: &InputNode, pad: bool) -> El {
    let open = lab.open(n, pad);
    let (kinds, names): (Vec<Tool>, Vec<&str>) = tools(n, pad).into_iter().unzip();
    let now = kinds.iter().position(|k| *k == open);
    let mut picks = SegmentedControl::new(&names, now).label("Test").fit();
    if !lab.waiting {
        picks = picks.on_pick(move |s: &mut App, at, _| {
            if let Some(lab) = s.controls.labs.get_mut(&i) {
                (lab.until, lab.error, lab.said, lab.trace) = (None, None, None, Default::default());
                (lab.measuring, lab.rate) = (None, Rate::default());
                lab.tool = Some(kinds[at]);
            }
        });
    }
    let out = col().key("lab").grow(1.0).flex_basis(400.0).min_w(0.0).gap(14.0).child(row().key("tools").child(picks.build(&l.k)));
    let tool = open;

    let how = match tool {
        Tool::Drift => "Release both sticks for 3 seconds.",
        Tool::Circularity => "Slowly trace the outer edge until all sectors light up.",
        Tool::Rate => "",
        Tool::Feedback if n.feedback.as_deref() == Some("constant") => "The wheel will turn. Keep hands clear. One 180 ms pulse.",
        Tool::Feedback => "One 180 ms vibration.",
    };
    let go = match tool {
        _ if lab.waiting => "Working…",
        _ if lab.until.is_some() => "Stop",
        Tool::Feedback => "Send pulse",
        Tool::Rate => "Retry",
        _ => "Start",
    };
    let (relay, busid) = (relay.to_string(), busid.to_string());
    let command = row().key("command").w_full().gap(16.0).center_y().child(text(how).key("how").font(look::BODY).color(l.dim).grow(1.0).shrink().wrap())
        .child(when(!lab.waiting, button(l, "go", go, None, Tone::Main), move |s, _| s.run_tool(&relay, &busid, i, tool)));
    let mut body = l.panel("body").padding(16.0).gap(14.0);
    if tool != Tool::Rate || lab.error.is_some() {
        body = body.child(command);
    }
    let slide = |key: &str, name: &str, value: f32, range: std::ops::RangeInclusive<f32>, set: fn(&mut Lab, f32)| {
        row().key(format!("{key}-row")).gap(12.0).center_y()
            .child(text(name).key("name").font(look::BODY).color(l.ink))
            .child(Slider::new(key, value).range(range).step(1.0).label(name).hide_label().width(180.0).on_change(move |s: &mut App, v, _| {
                if let Some(lab) = s.controls.labs.get_mut(&i) {
                    set(lab, v);
                }
            }).build(&l.k))
            .child(text(format!("{value:.0}%")).key("value").font(look::STRONG).color(l.ink))
    };
    match tool {
        Tool::Drift => body = body.child(slide("zone", "Dead zone", lab.zone, 0.0..=20.0, |lab, v| lab.zone = v)),
        Tool::Feedback => body = body.child(slide("level", "Strength", lab.level, 1.0..=15.0, |lab, v| lab.level = v)),
        _ => {}
    }
    if matches!(tool, Tool::Drift | Tool::Circularity) {
        let scopes = [(0, "Left stick"), (3, "Right stick")].into_iter().zip(&lab.trace).filter(|((code, _), _)| stick(n, *code).is_some());
        body = body.child(row().key("scopes").w_full().justify_center().gap(32.0).children(scopes.map(|((_, name), trace)| scope(l, name, trace, tool == Tool::Drift, lab.zone))));
    }
    if tool == Tool::Rate {
        let r = &lab.rate;
        let some = !r.trail.is_empty();
        let say = |v: f32, unit: &str, digits: usize| if some { format!("{v:.digits$} {unit}") } else { "-".into() };
        let facts = [("Average", say(r.average(), "Hz", 0)), ("Highest", say(r.peak, "Hz", 0)), ("Interval", say(1000.0 / r.now, "ms", 2)), ("Jitter", say(r.jitter, "ms", 2))];
        body = body
            .child(text(say(r.now, "Hz", 0)).key("rate").font(rune::TextStyle::new(34.0, 600.0)).color(if some { l.violet } else { l.dim }))
            .child(row().key("rates").w_full().justify_between().children(facts.map(|(name, value)| {
                col().key(name).gap(3.0).child(text(name).key("name").font(look::SMALL).color(l.dim)).child(text(value).key("value").font(look::STRONG).color(l.ink))
            })));
        if r.trail.len() > 1 {
            body = body.child(LineChart::new(format!("rate-chart{i}")).label("Report rate in hertz").series_colored("Report rate", super::curve::smooth(&r.trail), l.violet).range(0.0, r.peak * 1.15).height(120.0).format(|v| format!("{v:.0}")).build(&l.k));
        }
    }
    if let Some(said) = &lab.said {
        body = body.child(look::done(l, "said", said, look::BODY));
    }
    if let Some(e) = &lab.error {
        body = body.child(notice(l, "error", e));
    }
    out.child(body)
}

fn scope(l: &Look, name: &str, trace: &[[f32; 2]], drift: bool, zone: f32) -> El {
    let st = stats(trace);
    // A drifting stick moves so little that it has to be magnified to show.
    let zoom = if drift && st.peak <= 0.24 { 5.0 } else { 1.0 };
    let (mid, r) = ([90.0, 90.0], 64.0);
    let place = |[x, y]: [f32; 2]| [mid[0] + (x * r * zoom).clamp(-85.0, 85.0), mid[1] + (y * r * zoom).clamp(-85.0, 85.0)];
    let mut s = ring(disc(Shape::new(), mid, r, l.base), mid, r, 1.0, l.line);
    s = ring(s, mid, r / 2.0, 1.0, l.line);
    s = s.line([6.0, 90.0], [174.0, 90.0], 1.0, LineCap::Butt, l.line).line([90.0, 6.0], [90.0, 174.0], 1.0, LineCap::Butt, l.line);
    if drift {
        let z = (zone / 100.0 * r * zoom).min(r);
        s = ring(disc(s, mid, z, l.violet.alpha(0.12)), mid, z, 1.0, l.violet);
    } else {
        for (i, reach) in st.sectors.iter().enumerate() {
            let (sin, cos) = ((i as f32 + 0.5) / SECTORS as f32 * TAU).sin_cos();
            let at = |d: f32| [mid[0] + cos * d, mid[1] + sin * d];
            s = s.line(at(72.0), at(78.0), 4.0, LineCap::Butt, if *reach > 0.0 { l.violet } else { l.line });
        }
    }
    if trace.len() > 1 {
        s = s.stroke(trace.iter().copied().map(place).collect::<Vec<_>>(), 1.6, l.violet);
    }
    if let Some(last) = trace.last() {
        s = disc(s, place(*last), 3.5, l.ink);
    }
    let pct = |v: f32| if trace.is_empty() { "-".to_string() } else { format!("{:.1}%", v * 100.0) };
    let covered = st.sectors.iter().filter(|r| **r > 0.0).count();
    let outside = st.peak * 100.0 > zone;
    let (main, more) = if drift {
        (format!("Average {}", pct(st.mean)), format!("Peak {}", pct(st.peak)))
    } else {
        (st.error.map_or(format!("{covered} / {SECTORS} sectors"), |e| format!("Error {}", pct(e))), format!("Peak radius {}", pct(st.peak)))
    };
    let mut out = col().key(name).items_center().gap(6.0)
        .child(text(name).key("name").font(look::STRONG).color(l.ink))
        .child(el().key("trace").role("img").label(format!("{name} trace")).size(180.0, 180.0).shape(s));
    if drift && !trace.is_empty() {
        out = out.child(text(if outside { "Outside dead zone" } else { "Inside dead zone" }).key("verdict").font(look::SMALL).color(if outside { l.danger } else { l.dim }));
    }
    out.child(text(main).key("main").font(look::STRONG).color(l.ink)).child(text(more).key("more").font(look::SMALL).color(l.dim))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_round_is_measured_against_a_circle() {
        let round = |r: f32, n: usize| -> Vec<[f32; 2]> { (0..n).map(|i| (i as f32 / 360.0 * TAU).sin_cos()).map(|(y, x)| [x * r, y * r]).collect() };
        let perfect = stats(&round(1.0, 360));
        assert!(perfect.error.unwrap() < 0.001 && (perfect.peak - 1.0).abs() < 0.001);
        assert!((stats(&round(0.9, 360)).error.unwrap() - 0.1).abs() < 0.001);
        let half = stats(&round(1.0, 180));
        assert_eq!((half.error, half.sectors.iter().filter(|r| **r > 0.0).count()), (None, 18));
        let rest = stats(&[[0.02, 0.0], [0.0, -0.04]]);
        assert!((rest.mean - 0.03).abs() < 0.001 && (rest.peak - 0.04).abs() < 0.001 && rest.sectors.iter().all(|r| *r == 0.0));
        assert_eq!(stats(&[]).mean, 0.0);
    }

    #[test]
    fn the_rate_is_there_at_once_and_resting_does_not_change_it() {
        let mut r = Rate::default();
        r.take(&[4.0, 4.0, 4.0]);
        assert_eq!((r.now, r.average(), r.jitter), (250.0, 250.0, 0.0));
        r.take(&[900.0]);
        r.take(&[]);
        assert_eq!((r.now, r.trail.len()), (250.0, 1));
        r.take(&[2.0, 150.0, 2.0]);
        assert_eq!((r.now, r.peak, r.average()), (500.0, 500.0, 312.5));
        (0..TRAIL).for_each(|_| r.take(&[1.0, 3.0]));
        assert_eq!((r.trail.len(), r.jitter), (TRAIL, 1.0));
    }

    #[test]
    fn the_pedals_of_known_wheels_have_names_and_rest_at_nothing() {
        let ([clutch, brake, gas], up) = pedals_of("046d:c24f").unwrap();
        assert_eq!((clutch, brake, gas, up), (1, 5, 2, true));
        assert!(pedals_of("046d:c21d").is_none(), "a pad");
        let at = |value: i32| pressed(&Axis { code: gas, value, min: 0, max: 255 }, up);
        assert_eq!((at(255), at(0)), (0.0, 1.0));
    }

    #[test]
    fn an_axis_without_a_range_reads_as_centered() {
        let a = |value, min, max| share(&Axis { code: 0, value, min, max });
        assert_eq!([a(0, 0, 0), a(0, -32768, 32767).round(), a(255, 0, 255), a(i32::MAX, i32::MIN, i32::MAX)], [0.5, 1.0, 1.0, 1.0]);
    }
}
