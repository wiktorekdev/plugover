//! How steady the link to each relay is, as far back as the window has been open.

use super::{App, look::{self, Look}};
use crate::{api::Status, state};
use rune::{El, col, el, row, text};
use rune_kit::{LineChart, SegmentedControl};
use std::collections::{HashMap, VecDeque};

const RANGES: [(&str, u64); 4] = [("1m", 60), ("5m", 300), ("15m", 900), ("1h", 3600)];
/// Points drawn at most; longer ranges show the worst of each stretch.
const POINTS: usize = 120;

struct Sample {
    at: u64,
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
            let latency = r.latency.filter(|_| r.online).map(|l| (l.average as f32, l.jitter as f32));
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
            let wave = ((i * 7919) % 13) as f32 / 13.0;
            list.push_back(Sample { at: now - 60 + i, latency: Some((1.2 + wave, 0.2 + wave * 0.5)), online: true, lost: Vec::new(), drops: Vec::new() });
        }
    }
}

/// The worst of each stretch, so a spike stays visible however long the range. Not a number where
/// the relay did not answer, which leaves a gap.
fn thin(values: &[f32]) -> Vec<f32> {
    let step = values.len().div_ceil(POINTS).max(1);
    values.chunks(step).map(|c| c.iter().copied().fold(f32::NAN, f32::max)).collect()
}

fn percentile(values: &[f32], p: f32) -> f32 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted.get(((p * sorted.len() as f32).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0.0)
}

pub fn graphs(s: &App, l: &Look, relay: &str) -> El {
    let names: Vec<&str> = RANGES.iter().map(|(n, _)| *n).collect();
    let since = state::now().saturating_sub(RANGES[s.network.range].1);
    let samples: Vec<&Sample> = s.network.samples.get(relay).into_iter().flatten().filter(|p| p.at >= since).collect();
    let drops: Vec<(u64, &String)> = samples.iter().flat_map(|p| p.lost.iter().map(|what| (p.at, what))).collect();
    let lost = drops.len();
    let mut title = row().key("title").gap(12.0).center_y().child(text("Network").key("text").font(look::HEAD).color(l.ink));
    if lost > 0 {
        title = title.child(text(format!("{lost} dropout{}", if lost == 1 { "" } else { "s" })).key("lost").font(look::SMALL).color(l.danger));
    }
    let range = SegmentedControl::new(&names, Some(s.network.range)).label("Time range").on_pick(|s: &mut App, i, _| s.network.range = i).build(&l.k);
    let plot = |name: &str, jitter: bool| {
        let pick = |(a, j): (f32, f32)| if jitter { j } else { a };
        let values: Vec<f32> = samples.iter().filter_map(|p| p.latency).map(pick).collect();
        let line: Vec<f32> = samples.iter().map(|p| p.latency.map_or(f32::NAN, pick)).collect();
        let step = line.len().div_ceil(POINTS).max(1);
        let times: Vec<String> = samples.chunks(step).map(|c| super::activity::clock(c[0].at)).collect();
        let now = values.last().map_or("Measuring…".into(), |v| format!("{v:.1} ms"));
        let stats = if values.is_empty() { String::new() } else { format!("P50 {:.1} · P95 {:.1} · Max {:.1} ms", percentile(&values, 0.5), percentile(&values, 0.95), percentile(&values, 1.0)) };
        let top = percentile(&values, 1.0).max(1.0) * 1.15;
        let hover = s.network.hover.as_ref().filter(|(r, _)| r == relay).map(|(_, i)| *i);
        let id = relay.to_string();
        col().key(name).grow(1.0).shrink().gap(8.0)
            .child(
                row().key("reading").w_full().center_y().justify_between()
                    .child(row().key("now").gap(10.0).center_y().child(text(name).key("name").font(look::STRONG).color(l.ink)).child(text(now).key("value").font(look::HEAD).color(l.violet)))
                    .child(text(stats).key("stats").font(look::SMALL).color(l.dim)),
            )
            .child(if values.is_empty() {
                el().key("empty").w_full().h(110.0)
            } else {
                LineChart::new(format!("chart-{jitter}-{relay}"))
                    .label(format!("{name} in milliseconds"))
                    .labels(times)
                    .max_x_labels(3)
                    .series_colored(name, thin(&line), l.violet)
                    .range(0.0, top)
                    .height(110.0)
                    .format(|v| format!("{v:.1}"))
                    .hovered(hover)
                    .on_hover(move |s: &mut App, i| s.network.hover = i.map(|i| (id.clone(), i)))
                    .build(&l.k)
            })
    };
    let when = drops.iter().rev().take(3).map(|(at, what)| format!("{what} at {}", super::activity::clock(*at))).collect::<Vec<_>>().join(" · ");
    let out = col().key("network").w_full().gap(14.0).pt(14.0)
        .child(row().key("head").w_full().center_y().justify_between().child(title).child(range))
        .child(row().key("plots").w_full().gap(36.0).items_start().child(plot("Round trip", false)).child(plot("Jitter", true)));
    if when.is_empty() { out } else { out.child(text(format!("Dropped out: {when}")).key("when").font(look::SMALL).color(l.danger).wrap()) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spikes_survive_thinning() {
        let mut values = vec![1.0; 3600];
        values[1234] = 90.0;
        let thin = super::thin(&values);
        assert!(thin.len() <= super::POINTS && thin.contains(&90.0));
        assert_eq!(super::percentile(&values, 0.95), 1.0);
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
