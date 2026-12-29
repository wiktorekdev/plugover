//! What happened since the host daemon started, and narrowing it down.

use super::{App, Page, devices::port_label, icons, look::{self, Look, Tone, button, choice, notice}};
use crate::{catalog::Kind, hostd::Request, state};
use rune::{Cursor, El, Icon, TextEdit, Tx, col, el, icon, row, text};
use serde::Deserialize;
use std::{collections::HashMap, time::Duration};

const POLL: Duration = Duration::from_secs(2);
const KINDS: [(&str, &str, &Icon); 4] = [("device", "Devices", &icons::USB), ("relay", "Relays", &icons::SERVER), ("stream", "Streams", &icons::RADIO), ("error", "Errors", &icons::CIRCLE_ALERT)];
/// Time ranges: what they are called and how many seconds they are.
const PERIODS: [(&str, &str, u64); 4] = [("15m", "Last 15 minutes", 900), ("1h", "Last hour", 3600), ("24h", "Last 24 hours", 86_400), ("7d", "Last 7 days", 604_800)];

#[derive(Clone, PartialEq, Deserialize)]
pub struct Event {
    pub at: u64,
    pub kind: String,
    pub message: String,
    #[serde(default)]
    pub slot: Option<(String, String)>,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub relay: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    total: Option<u32>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    category: Option<Kind>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    scope: Option<String>,
}

impl Event {
    pub fn port(&self) -> Option<&str> {
        self.slot.as_ref().map(|(_, p)| p.as_str())
    }

    /// The same thing happening again.
    fn repeats(&self, o: &Event) -> bool {
        (&self.kind, &self.message, &self.slot, &self.device, &self.relay) == (&o.kind, &o.message, &o.slot, &o.device, &o.relay)
    }

    /// Everything a plain word is looked for in.
    pub fn words(&self) -> String {
        let opt = |s: &Option<String>| s.clone().unwrap_or_default();
        let all = [self.message.clone(), self.kind.clone(), opt(&self.device), opt(&self.relay), self.port().map(|p| format!("port {p}")).unwrap_or_default(), opt(&self.model), opt(&self.address), opt(&self.version), opt(&self.scope), self.sources.join(" ")];
        all.join(" ").to_lowercase()
    }
}

#[derive(Deserialize)]
struct Log {
    events: Vec<Event>,
}

#[derive(Default)]
pub struct State {
    pub events: Option<Vec<Event>>,
    error: Option<String>,
    /// Only the newest round of asking goes on.
    round: u64,
    search: TextEdit,
    only: Only,
}

/// What the list is narrowed to besides the words searched for. Each holds one value, so two can
/// never contradict each other.
#[derive(Clone, Default, PartialEq, Debug)]
struct Only {
    kind: Option<&'static str>,
    since: Option<&'static str>,
    relay: Option<String>,
    device: Option<String>,
    port: Option<String>,
}

impl Only {
    fn covers(&self, e: &Event, now: u64) -> bool {
        self.kind.is_none_or(|k| e.kind == k)
            && self.since.is_none_or(|p| PERIODS.iter().find(|(v, ..)| *v == p).is_none_or(|(.., secs)| now.saturating_sub(e.at) <= *secs))
            && self.relay.as_ref().is_none_or(|r| e.relay.as_ref() == Some(r))
            && self.device.as_ref().is_none_or(|d| e.device.as_ref() == Some(d))
            && self.port.as_deref().is_none_or(|p| e.port() == Some(p))
    }
}

impl State {
    /// The events that fit both the filters and every word searched for.
    fn shown(&self, now: u64) -> Vec<&Event> {
        let words: Vec<String> = self.search.text.split_whitespace().map(str::to_lowercase).collect();
        let fits = |e: &&Event| {
            self.only.covers(e, now) && {
                let all = e.words();
                words.iter().all(|w| all.contains(w))
            }
        };
        self.events.iter().flatten().filter(fits).collect()
    }

    fn clear(&mut self) {
        (self.search, self.only) = Default::default();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample_narrowed(&mut self) {
        self.only = Only { kind: Some("device"), relay: Some("Sim Rig".into()), port: Some("1-1".into()), ..Default::default() };
    }
}

impl App {
    pub fn load_activity(&mut self) {
        self.activity.round += 1;
        let round = self.activity.round;
        self.ask::<Log>(Request::Activity, move |s, answer, _| {
            if s.activity.round != round {
                return;
            }
            match answer {
                Ok(log) => (s.activity.events, s.activity.error) = (Some(log.events), None),
                Err(e) => s.activity.error = Some(e),
            }
            s.later(POLL, move |s, _| {
                if s.page == Page::Activity && s.activity.round == round {
                    s.load_activity();
                }
            });
        });
    }

    pub fn show_activity_of(&mut self, relay: &str, busid: &str) {
        self.activity.clear();
        (self.activity.only.relay, self.activity.only.port) = (Some(relay.into()), Some(busid.into()));
        self.go(Page::Activity);
    }
}

/// Year, month, day, hour, minute, second on this computer's clock.
fn local(at: u64) -> [i32; 6] {
    // SAFETY: both fill `tm`, plain integers (and a pointer nobody reads), from a valid time.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let at = at as libc::time_t;
        #[cfg(unix)]
        libc::localtime_r(&at, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &at);
        [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec]
    }
}

pub fn clock(at: u64) -> String {
    let [_, _, _, h, m, s] = local(at);
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn day(at: u64) -> String {
    let [y, m, d, ..] = local(at);
    let is = |at: u64| local(at)[..3] == [y, m, d];
    let now = state::now();
    if is(now) { "Today".into() } else if is(now.saturating_sub(86_400)) { "Yesterday".into() } else { format!("{y}-{m:02}-{d:02}") }
}

/// Something in a row that narrows the list to itself.
fn narrower(l: &Look, key: &str, value: &str, shown: &str, set: impl Fn(&mut Only, String) + 'static) -> El {
    let v = value.to_string();
    el().key(key).role("button").label(format!("Show only {value}")).focusable(true).cursor(Cursor::Pointer).h(24.0).px(9.0).center().radius(6.0).fill(l.raised).hover(l.hover).press(l.press)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            set(&mut s.activity.only, v.clone());
            // Pressed far down, it would leave one in the middle of another list.
            tx.scroll_to("activity", 0.0, 0.0);
        })
        .child(text(shown).key("text").font(look::SMALL).color(l.dim).max_w(220.0).truncate().a11y_hidden())
}

/// A filter that is on. Pressing it takes it off.
fn narrowed(l: &Look, key: &str, shown: &str, off: impl Fn(&mut Only) + 'static) -> El {
    row().key(key).transition(look::leaving()).role("button").label(format!("Stop showing only {shown}")).focusable(true).cursor(Cursor::Pointer).h(32.0).pl(12.0).pr(9.0).gap(7.0).center().radius(8.0)
        .fill(l.violet.alpha(0.14)).border(1.0, l.violet.alpha(0.5)).hover(l.hover)
        .on_press(move |s: &mut App| off(&mut s.activity.only))
        .child(text(shown).key("text").font(look::STRONG).color(l.ink).max_w(200.0).truncate().a11y_hidden())
        .child(icon(&icons::X, 13.0).key("off").color(l.dim))
}

pub fn page(s: &App, l: &Look, layer: &mut Vec<El>) -> El {
    let a = &s.activity;
    let now = state::now();
    let all = a.events.as_deref().unwrap_or_default();
    let shown = a.shown(now);
    let any = !a.search.text.trim().is_empty() || a.only != Only::default();

    let search = rune_kit::TextInput::new(&a.search)
        .label("Search activity")
        .placeholder("Search")
        .large()
        .width(None)
        .leading_icon(&icons::SEARCH)
        .on_edit(|s: &mut App| &mut s.activity.search)
        // The list keeps up with typing instead of moving after every letter.
        .on_change(|_: &mut App, tx: &mut Tx| tx.instant())
        .on_action(|s: &mut App, _: &mut Tx| s.activity.search = TextEdit::default());
    let search = if a.search.text.is_empty() { search } else { search.clear_button() }.build(&l.k).key("search").border(1.0, l.edge());
    let mut periods = vec![("all", "All time")];
    periods.extend(PERIODS.iter().map(|(v, n, _)| (*v, *n)));
    let tools = row().key("tools").w_full().gap(10.0).center_y()
        .child(el().key("search-box").grow(1.0).child(search))
        .child(choice(s, l, "period", "Time range", &periods, a.only.since.unwrap_or("all"), 170.0, layer, |s, v, _| s.activity.only.since = PERIODS.iter().map(|p| p.0).find(|p| *p == v)));

    let mut kinds = row().key("kinds").w_full().gap(8.0).center_y();
    for (kind, title, glyph) in KINDS {
        let on = a.only.kind == Some(kind);
        let n = all.iter().filter(|e| e.kind == kind).count();
        kinds = kinds.child(
            row().key(kind).role("button").label(format!("{title}, {n}")).checked(on).focusable(true).cursor(Cursor::Pointer).h(32.0).px(12.0).gap(8.0).center().radius(8.0)
                .fill(if on { l.violet.alpha(0.14) } else { l.surface }).border(1.0, if on { l.violet.alpha(0.5) } else { l.line }).hover(l.hover)
                .on_press(move |s: &mut App| s.activity.only.kind = (!on).then_some(kind))
                .child(icon(glyph, 15.0).key("icon").color(if on { l.violet } else { l.dim }))
                .child(text(title).key("title").font(look::STRONG).color(l.ink).a11y_hidden())
                .child(text(n.to_string()).key("count").font(look::SMALL).color(l.dim).a11y_hidden()),
        );
    }
    let count = if any { format!("{} of {}", shown.len(), all.len()) } else { String::new() };
    if let Some(r) = &a.only.relay {
        kinds = kinds.child(narrowed(l, "only-relay", r, |o| o.relay = None));
    }
    if let Some(d) = &a.only.device {
        kinds = kinds.child(narrowed(l, "only-device", d, |o| o.device = None));
    }
    if let Some(p) = &a.only.port {
        kinds = kinds.child(narrowed(l, "only-port", &port_label(p), |o| o.port = None));
    }
    kinds = kinds.child(el().key("gap").grow(1.0)).child(look::words(count).font(look::SMALL).color(l.dim));

    let out = col().key("log").w_full().gap(16.0).child(tools).child(kinds);
    let out = match &a.error {
        Some(e) => out.child(notice(l, "error", e)),
        None => out,
    };
    if a.events.is_none() {
        return if a.error.is_none() { out.child(row().key("loading").w_full().h(120.0).center().child(look::spinner(l))) } else { out };
    }
    // Another filter is another list, which takes the old one's place as a whole. Dozens of rows
    // folding up one by one would only be a mess. New events still slide in by themselves.
    let mut list = col().key(format!("list-{:?}", a.only)).w_full().gap(16.0).transition(look::through());
    if shown.is_empty() {
        let mut none = col().key("none").w_full().h(160.0).center().gap(12.0).child(text(if any { "No events match these filters." } else { "No activity since Plugover started." }).key("text").font(look::BODY).color(l.dim));
        if any {
            none = none.child(button(l, "clear", "Clear filters", None, Tone::Tint).on_press(|s: &mut App| s.activity.clear()));
        }
        return out.child(list.child(none));
    }
    let mut start = 0;
    while start < shown.len() {
        let today = day(shown[start].at);
        let n = shown[start..].iter().take_while(|e| day(e.at) == today).count();
        list = list
            .child(text(today.clone()).key(format!("day-{today}")).font(look::HEAD).color(l.ink).pt(6.0))
            .child(look::rows(l, l.panel(&format!("list-{today}")), runs(&shown[start..start + n]).into_iter().map(|(key, run)| event(l, key, run))));
        start += n;
    }
    out.child(list)
}

/// Events, newest first, as rows: the same thing over and over is one. Each has a key that stays
/// its own whatever else is shown, so an event that remains when others go is still the same row.
fn runs<'a, 'e>(events: &'a [&'e Event]) -> Vec<(String, &'a [&'e Event])> {
    let mut seen = HashMap::new();
    let mut out: Vec<_> = events.chunk_by(|a, b| a.repeats(b)).rev().map(|run| {
        // The first time names the row, so it stays the same one when that happens again.
        let e = run[run.len() - 1];
        let id = format!("{}-{}-{}-{}", e.at, e.kind, e.port().unwrap_or_default(), e.message);
        let nth = seen.entry(id.clone()).and_modify(|n| *n += 1).or_insert(0);
        (format!("{id}#{nth}"), run)
    }).collect();
    out.reverse();
    out
}

/// One row, for something that happened once or several times in a row (newest first).
fn event(l: &Look, key: String, run: &[&Event]) -> El {
    let (e, times) = (run[0], run.len());
    // The device itself says more than that it is one.
    let device = e.category.filter(|_| e.kind == "device");
    let glyph = KINDS.iter().find(|k| k.0 == e.kind).map_or(&icons::USB, |k| k.2);
    let named = e.kind == "device" && e.device.is_some();
    let title = if named { e.device.clone().unwrap_or_default() } else { e.message.clone() };
    let mut about = Vec::new();
    if named {
        about.push(e.message.clone());
    }
    about.extend(e.total.map(|t| format!("{t} devices")));
    if times > 1 {
        about.push(format!("{times} times"));
    }
    let mut names = col().key("text").grow(1.0).shrink().gap(2.0).child(text(title).key("title").selectable(e.kind == "error").font(look::STRONG).color(if e.kind == "error" { l.danger } else { l.ink }).wrap());
    if !about.is_empty() {
        names = names.child(text(about.join(" · ")).key("about").font(look::SMALL).color(l.dim).truncate());
    }
    let mut tags = row().key("tags").gap(6.0).center_y();
    if let Some(d) = e.device.as_ref().filter(|d| !named && !e.message.contains(*d)) {
        tags = tags.child(narrower(l, "device", d, d, |o, v| o.device = Some(v)));
    }
    if let Some(r) = &e.relay {
        tags = tags.child(narrower(l, "relay", r, r, |o, v| o.relay = Some(v)));
    }
    if let Some(p) = e.port() {
        tags = tags.child(narrower(l, "port", p, if p.starts_with("bt-") { "Bluetooth" } else { p }, |o, v| o.port = Some(v)));
    }
    row().key(key).transition(look::leaving()).w_full().min_h(56.0).px(18.0).py(9.0).gap(16.0).center_y()
        .child(text(clock(e.at)).key("time").font(look::SMALL).color(l.dim).w(64.0))
        .child(el().key("lead").size(28.0, 28.0).center().child(match device {
            Some(kind) => super::devices::picture(l, kind, 26.0),
            None => icon(glyph, 18.0).key("icon").color(if e.kind == "error" { l.danger } else { l.dim }),
        }))
        .child(names)
        .child(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_one_row_that_keeps_its_key() {
        let e = |at: u64, message: &str| serde_json::from_value::<Event>(serde_json::json!({"at":at,"kind":"error","message":message})).unwrap();
        let all = [e(9, "a"), e(8, "a"), e(7, "b"), e(7, "a"), e(7, "b"), e(1, "a")];
        let of = |events: &[Event]| runs(&events.iter().collect::<Vec<_>>()).into_iter().map(|(key, run)| (key, run.len())).collect::<Vec<_>>();
        let rows = of(&all);
        assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [2, 1, 1, 1, 1]);
        assert_eq!(rows.iter().map(|r| &r.0).collect::<std::collections::HashSet<_>>().len(), 5, "same second, same words, still two rows");
        // It happens again, and older ones are dropped.
        let mut next = vec![e(10, "a")];
        next.extend_from_slice(&all[..5]);
        assert_eq!(of(&next)[0], (rows[0].0.clone(), 3));
        assert_eq!(of(&next)[1..], rows[1..4]);
    }
}
