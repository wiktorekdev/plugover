//! Battery levels seen while the window was open, for up to a week, and how long one may last.

use super::{curve, time::clock, look::{self, Look}};
use crate::{api::{DeviceStatus, Status}, state};
use rune::{El, LineCap, Shape, col, el, row, text};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf};

const KEEP: u64 = 7 * 86_400;
/// A level that does not change is noted this often, so a gap means nobody was looking.
const STEP: u64 = 300;
const GAP: u64 = 900;
const MOST: usize = 2500;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Charge {
    at: u64,
    percent: u8,
    charging: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    levels: HashMap<String, Vec<Charge>>,
}

fn file() -> PathBuf {
    crate::config_dir().join("battery.toml")
}

fn key(relay: &str, d: &DeviceStatus) -> String {
    format!("{relay}/{}/{}", d.info.id, d.naming.as_ref().and_then(|n| n.serial.as_deref()).unwrap_or(&d.info.busid))
}

impl State {
    pub fn load() -> Self {
        state::load(&file()).unwrap_or_default()
    }

    /// Notes what is new; says whether anything was.
    pub fn record(&mut self, status: &Status, at: u64) -> bool {
        let mut new = false;
        for r in status.relays.iter().filter(|r| r.online) {
            for d in &r.devices {
                let Some(b) = d.info.battery else { continue };
                let list = self.levels.entry(key(&r.id, d)).or_default();
                if list.last().is_some_and(|p| at < p.at + STEP && (p.percent, p.charging) == (b.percent, b.charging)) {
                    continue;
                }
                list.push(Charge { at, percent: b.percent, charging: b.charging });
                let old = list.iter().take_while(|p| p.at + KEEP < at).count().max(list.len().saturating_sub(MOST));
                list.drain(..old);
                new = true;
            }
        }
        if new {
            self.levels.retain(|_, list| list.last().is_some_and(|p| p.at + KEEP >= at));
        }
        new
    }

    pub fn save(&self) {
        // Only a convenience: without it the graph starts over.
        let _ = state::save(&file(), self);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn fill(&mut self, relay: &str, d: &DeviceStatus) {
        let now = state::now();
        self.levels.insert(key(relay, d), (0..24).map(|i| Charge { at: now - (24 - i) * 300, percent: 96 - (i as f32 * 0.75) as u8, charging: false }).collect());
    }
}

/// Minutes left at the pace of the current stretch without charging, once it says enough.
fn estimate(points: &[Charge]) -> Option<u64> {
    let last = points.last().filter(|p| !p.charging)?;
    let mut first = last;
    for p in points.iter().rev().skip(1) {
        if p.charging || p.percent < first.percent || first.at - p.at > GAP {
            break;
        }
        first = p;
    }
    let (drop, minutes) = (u64::from(first.percent - last.percent), (last.at - first.at) / 60);
    (drop >= 3 && minutes >= 10).then(|| minutes * u64::from(last.percent) / drop)
}

/// Where the level changed, and both ends: between two of those it went down or up evenly, though it
/// is only known in whole percents.
fn bends(run: &[Charge]) -> impl Iterator<Item = &Charge> {
    run.iter().enumerate().filter(|(i, p)| *i == 0 || i + 1 == run.len() || (run[i - 1].percent, run[i - 1].charging) != (p.percent, p.charging)).map(|(_, p)| p)
}

pub fn history(s: &State, l: &Look, relay: &str, d: &DeviceStatus) -> Option<El> {
    const SIZE: [f32; 2] = [300.0, 52.0];
    let now = d.info.battery?;
    let points = s.levels.get(&key(relay, d)).map(Vec::as_slice).unwrap_or_default();
    let left = if now.charging { " · Charging".into() } else { estimate(points).map(|m| format!(" · About {}h {}m left", m / 60, m % 60)).unwrap_or_default() };
    let mut out = col().key("charge").gap(6.0).child(text(format!("{}%{left}", now.percent)).key("now").font(look::BODY).color(l.ink));
    let (Some(first), Some(last)) = (points.first(), points.last().filter(|_| points.len() > 1)) else {
        return Some(out.child(text("Collecting battery history…").key("wait").font(look::SMALL).color(l.dim)));
    };
    let span = (last.at - first.at).max(1) as f32;
    let place = |p: &Charge| [(p.at - first.at) as f32 / span * SIZE[0], (1.0 - f32::from(p.percent.min(100)) / 100.0) * (SIZE[1] - 4.0) + 2.0];
    let mut shape = Shape::new();
    for y in [2.0, SIZE[1] / 2.0, SIZE[1] - 2.0] {
        shape = shape.line([0.0, y], [SIZE[0], y], 1.0, LineCap::Butt, l.line);
    }
    for run in points.chunk_by(|a, b| b.at - a.at < GAP).filter(|run| run.len() > 1) {
        shape = shape.stroke(curve::through(&bends(run).map(place).collect::<Vec<_>>()), 2.0, l.good);
    }
    let small = |key: &str, what: String| text(what).key(key).font(look::SMALL).color(l.dim);
    out = out
        .child(el().key("graph").role("img").label("Battery level history").size(SIZE[0], SIZE[1]).shape(shape))
        .child(row().key("times").w(SIZE[0]).justify_between().child(small("from", format!("{} {}", super::time::day(first.at), clock(first.at)))).child(small("to", "Now".into())));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_needs_a_steady_fall() {
        let at = |list: &[(u64, u8, bool)]| estimate(&list.iter().map(|&(m, percent, charging)| Charge { at: m * 60, percent, charging }).collect::<Vec<_>>());
        assert_eq!(at(&[(0, 60, false), (10, 55, false), (20, 50, false)]), Some(100));
        assert_eq!(at(&[(0, 52, false), (10, 50, false)]), None, "too small a drop");
        assert_eq!(at(&[(0, 90, false), (60, 60, false), (70, 50, false)]), Some(50), "only since the last gap");
        assert_eq!(at(&[(0, 60, false), (20, 50, true)]), None);
        assert_eq!(at(&[]), None);
    }

    #[test]
    fn levels_are_noted_when_they_change_and_forgotten_after_a_week() {
        let (mut s, mut status) = (State::default(), super::super::sample::status());
        assert!(s.record(&status, 1000));
        assert!(!s.record(&status, 1010));
        for d in &mut status.relays[0].devices {
            if let Some(b) = &mut d.info.battery {
                b.percent -= 1;
            }
        }
        assert!(s.record(&status, 1020) && s.levels.values().all(|l| l.len() == 2));
        assert!(s.record(&status, 1021 + KEEP) && s.levels.values().all(|l| l.len() == 1));
    }
}
