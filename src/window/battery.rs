//! Battery levels seen while the window was open, for up to a week, and how long one may last.

use crate::{api::{DeviceStatus, Status}, state};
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
        // Only a convenience: without it the guesses start over.
        let _ = state::save(&file(), self);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn fill(&mut self, relay: &str, d: &DeviceStatus) {
        let now = state::now();
        self.levels.insert(key(relay, d), (0..24).map(|i| Charge { at: now - (24 - i) * 300, percent: 96 - (i as f32 * 0.75) as u8, charging: false }).collect());
    }
}

/// Stretches in which the level only fell, with nobody looking away for long.
fn falls(points: &[Charge]) -> impl DoubleEndedIterator<Item = (u64, u64)> {
    points.chunk_by(|a, b| !a.charging && !b.charging && b.percent <= a.percent && b.at - a.at < GAP)
        .filter(|run| run.len() > 1)
        .map(|run| (u64::from(run[0].percent - run[run.len() - 1].percent), (run[run.len() - 1].at - run[0].at) / 60))
}

/// Minutes left at the pace of the current stretch or, until that says enough, of the whole week.
fn estimate(points: &[Charge]) -> Option<u64> {
    let last = points.last().filter(|p| !p.charging)?;
    let enough = |&(drop, minutes): &(u64, u64)| drop >= 3 && minutes >= 10;
    let now = falls(points).next_back().filter(enough);
    let week = || Some(falls(points).fold((0, 0), |(d, m), (drop, minutes)| (d + drop, m + minutes))).filter(enough);
    now.or_else(week).map(|(drop, minutes)| minutes * u64::from(last.percent) / drop)
}

/// How long it lasts, for under the pointer. As exact as such a guess can be.
pub fn left(s: &State, relay: &str, d: &DeviceStatus) -> Option<String> {
    let now = d.info.battery?;
    if now.charging {
        return None;
    }
    Some(match s.levels.get(&key(relay, d)).and_then(|points| estimate(points)) {
        None => "Time left shows after some use".into(),
        Some(m) if m < 60 => format!("About {} min left", (m / 5 * 5).max(5)),
        Some(m) if m < 90 => "About an hour left".into(),
        Some(m) => format!("About {} hours left", (m + 30) / 60),
    })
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
        assert_eq!(at(&[(0, 90, false), (10, 85, false), (20, 80, false), (600, 50, false)]), Some(100), "at the pace of before, when just opened");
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
