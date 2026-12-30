//! How steady the link to each relay is, as far back as the window has been open.

use super::{App, curve::{PIECES, smooth}, look::{self, Look}};
use crate::{api::Status, state};
use rune::{El, col, row, text};
use rune_kit::{LineChart, SegmentedControl};
use std::collections::{HashMap, VecDeque};

const RANGES: [(&str, u64); 4] = [("1m", 60), ("5m", 300), ("15m", 900), ("1h", 3600)];
/// Points drawn at most; longer ranges show the worst of each stretch.
const POINTS: u64 = 60;

struct Sample {
    at: u64,
    /// The average, and the slowest.
    latency: Option<(f32, f32)>,
    online: bool,
    /// What dropped out: devices, or the relay. Not what was returned.
    lost: Vec<String>,
    /// How often each device has dropped out so far, by port.
    drops: Vec<(String, u32)>,
}

#[derive(Default)]
pub struct State {
    range: usize,
    samples: HashMap<String, VecDeque<Sample>>,
    hover: Option<(String, usize)>,
}

pub fn ms(n: f64) -> String {
    if n < 10.0 { format!("{n:.1} ms") } else { format!("{n:.0} ms") }
}

impl State {
    pub fn record(&mut self, status: &Status) {
        let at = state::now();
        self.samples.retain(|id, _| status.relays.iter().any(|r| r.id == *id));
        for r in &status.relays {
            let list = self.samples.entry(r.id.clone()).or_default();
            let lost = match list.back() {
                Some(p) if p.online && !r.online => vec![r.name.clone()],
                Some(p) => r.devices.iter().filter(|d| p.drops.iter().any(|(busid, n)| *busid == d.info.busid && *n < d.history.drops)).map(|d| d.info.identity.title.clone()).collect(),
                None => Vec::new(),
            };
            let latency = r.latency.filter(|_| r.online).map(|l| (l.average as f32, l.slowest.max(l.average) as f32));
            let drops = r.devices.iter().map(|d| (d.info.busid.clone(), d.history.drops)).collect();
            list.push_back(Sample { at, latency, online: r.online, lost, drops });
            while list.front().is_some_and(|s| s.at + 3600 < at) {
                list.pop_front();
            }
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn fill(&mut self, relay: &str) {
        let now = state::now();
        let list = self.samples.entry(relay.into()).or_default();
        list.clear();
        for i in 0..60u64 {
            let wave = ((i / 7 * 7919) % 13) as f32 / 13.0;
            let spike = if (31..41).contains(&i) { 2.4 } else { 0.0 };
            list.push_back(Sample { at: now - 60 + i, latency: Some((1.2 + wave * 0.4 + spike * 0.1, 1.5 + wave * 0.7 + spike)), online: true, lost: Vec::new(), drops: Vec::new() });
        }
    }
}

/// The worst of each stretch, so a spike stays visible however long the range, and when it began.
/// Not a number where the relay did not answer, which leaves a gap. Stretches begin at the same
/// times whenever this is asked, or the lines would tremble as time goes on.
fn thin(samples: &[&Sample], stretch: u64) -> Vec<(u64, f32, f32)> {
    let worst = |part: &[&Sample], pick: fn((f32, f32)) -> f32| part.iter().filter_map(|p| p.latency).map(pick).fold(f32::NAN, f32::max);
    samples.chunk_by(|a, b| a.at / stretch == b.at / stretch).map(|part| (part[0].at, worst(part, |l| l.0), worst(part, |l| l.1))).collect()
}

pub fn graphs(s: &App, l: &Look, relay: &str) -> El {
    let names: Vec<&str> = RANGES.iter().map(|(n, _)| *n).collect();
    let length = RANGES[s.network.range].1;
    let since = state::now().saturating_sub(length);
    let samples: Vec<&Sample> = s.network.samples.get(relay).into_iter().flatten().filter(|p| p.at >= since).collect();
    let drops: Vec<(u64, &String)> = samples.iter().flat_map(|p| p.lost.iter().map(|what| (p.at, what))).collect();
    let lost = drops.len();
    let mut title = row().key("title").gap(12.0).center_y().child(text("Network").key("text").font(look::HEAD).color(l.ink));
    if lost > 0 {
        title = title.child(text(format!("{lost} dropout{}", if lost == 1 { "" } else { "s" })).key("lost").font(look::SMALL).color(l.danger));
    }
    let range = SegmentedControl::new(&names, Some(s.network.range)).label("Time range").on_pick(|s: &mut App, i, _| s.network.range = i).build(&l.k);
    let points = thin(&samples, length / POINTS);
    let top = points.iter().map(|p| p.2).fold(1.0, f32::max) * 1.15;
    let [average, slowest] = [|p: &(u64, f32, f32)| p.1, |p: &(u64, f32, f32)| p.2].map(|pick| smooth(&points.iter().map(pick).collect::<Vec<_>>()));
    let times: Vec<String> = (0..average.len()).map(|i| super::time::clock(points[i / PIECES].0)).collect();
    let id = relay.to_string();
    let chart = LineChart::new(format!("chart-{relay}"))
        .label("How long a trip there and back takes, in milliseconds")
        .labels(times)
        .max_x_labels(5)
        .series_colored("Slowest", slowest, l.dim.alpha(0.55))
        .series_colored("Average", average, l.violet)
        .range(0.0, top)
        .height(110.0)
        .format(|v| if v == 0.0 { "0".into() } else { format!("{v:.1} ms") })
        .hovered(s.network.hover.as_ref().filter(|(r, _)| r == relay).map(|(_, i)| *i))
        // Only what was measured, not the line between.
        .on_hover(move |s: &mut App, i| s.network.hover = i.map(|i| (id.clone(), (i + PIECES / 2) / PIECES * PIECES)))
        .build(&l.k);
    let when = drops.iter().rev().take(3).map(|(at, what)| format!("{what} at {}", super::time::clock(*at))).collect::<Vec<_>>().join(" · ");
    let out = col().key("network").w_full().gap(14.0).pt(14.0).pb(12.0)
        .child(row().key("head").w_full().center_y().justify_between().child(title).child(range))
        .child(chart);
    if when.is_empty() { out } else { out.child(text(format!("Dropped out: {when}")).key("when").font(look::SMALL).color(l.danger).wrap()) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spikes_survive_thinning() {
        let mut all: Vec<super::Sample> = (0..3600).map(|at| super::Sample { at, latency: Some((1.0, 2.0)), online: true, lost: Vec::new(), drops: Vec::new() }).collect();
        all[1234].latency = Some((9.0, 90.0));
        all[60..120].iter_mut().for_each(|p| p.latency = None);
        let thin = |from: usize| super::thin(&all[from..].iter().collect::<Vec<_>>(), 60);
        let points = thin(0);
        assert_eq!((points.len(), points[20]), (60, (1200, 9.0, 90.0)));
        assert!(points[1].1.is_nan() && points[2].1 == 1.0, "a gap stays one");
        assert_eq!(thin(7)[2..], points[2..], "they do not move with time");
    }

    #[test]
    fn a_dropout_is_counted_once_and_a_return_is_not() {
        let mut s = super::State::default();
        let mut status = super::super::sample::status();
        s.record(&status);
        let devices = &mut status.relays[0].devices;
        devices.iter_mut().find(|d| d.info.busid == "1-1").unwrap().history.drops += 1;
        devices.iter_mut().find(|d| d.info.busid == "1-2").unwrap().state = crate::api::DeviceState::Free;
        s.record(&status);
        s.record(&status);
        let lost: Vec<&String> = s.samples["sim-rig"].iter().flat_map(|p| &p.lost).collect();
        assert_eq!(lost, ["Logitech G29 Driving Force"]);
    }
}
