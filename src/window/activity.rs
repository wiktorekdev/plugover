//! What happened since the host daemon started, and narrowing it down.

use super::{App, Page, filter::{self, Field, Suggestions}, icons, look::{self, Look, Tone, button, choice, notice}};
use crate::{catalog::Kind, hostd::Request, state};
use rune::{Cursor, El, Icon, Key, KeyEvent, Span, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{Placement, popover};
use serde::Deserialize;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(2);
const KINDS: [(&str, &str, &Icon); 4] = [("device", "Devices", &icons::USB), ("relay", "Relays", &icons::SERVER), ("stream", "Streams", &icons::RADIO), ("error", "Errors", &icons::CIRCLE_ALERT)];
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
    paused: bool,
    /// Only the newest round of asking goes on.
    round: u64,
    search: TextEdit,
    /// Suggestions under the search field are open, with this one marked.
    suggesting: bool,
    marked: usize,
}

impl State {
    fn set(&mut self, query: String) {
        self.search = TextEdit::new(query);
        self.search.set_caret(self.search.text.len());
        self.suggesting = false;
    }

    fn narrow(&mut self, field: Field, value: Option<&str>) {
        self.set(filter::with(&self.search.text, field, value));
    }

    fn suggestions(&self) -> Suggestions {
        filter::suggest(&self.search.text, self.search.focus, self.events.as_deref().unwrap_or_default())
    }

    fn complete(&mut self, option: &str) {
        let s = self.suggestions();
        let (query, caret) = filter::complete(&self.search.text, &s, option);
        self.search = TextEdit::new(query);
        self.search.set_caret(caret);
        // A chosen field goes on to its values.
        (self.suggesting, self.marked) = (s.field.is_none(), 0);
    }

    /// Arrows and Enter choose a suggestion, Escape closes them.
    fn key(&mut self, key: &Key) -> bool {
        let n = self.suggestions().options.len();
        match key {
            Key::Down | Key::Up if n > 0 => {
                let step = if *key == Key::Down { 1 } else { n - 1 };
                self.marked = if self.suggesting { (self.marked + step) % n } else { 0 };
                self.suggesting = true;
            }
            Key::Enter if self.suggesting && n > 0 => {
                let option = self.suggestions().options.swap_remove(self.marked.min(n - 1));
                self.complete(&option);
            }
            Key::Escape if self.suggesting => self.suggesting = false,
            _ => return false,
        }
        true
    }

    #[cfg(test)]
    pub fn query(&self) -> &str {
        &self.search.text
    }

    #[cfg(any(test, debug_assertions))]
    pub fn type_in(&mut self, query: &str) {
        self.set(query.into());
        self.suggesting = true;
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
                if s.page == Page::Activity && !s.activity.paused && s.activity.round == round {
                    s.load_activity();
                }
            });
        });
    }

    pub fn show_activity_of(&mut self, relay: &str, busid: &str) {
        self.activity.set(format!("{} {}", filter::pair(Field::Relay, relay), filter::pair(Field::Port, busid)));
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
fn narrower(l: &Look, key: &str, field: Field, value: &str, shown: &str) -> El {
    let v = value.to_string();
    el().key(key).role("button").label(format!("Show only {value}")).focusable(true).cursor(Cursor::Pointer).h(24.0).px(9.0).center().radius(6.0).fill(l.raised).hover(l.hover).press(l.press)
        .on_press(move |s: &mut App| s.activity.narrow(field, Some(&v)))
        .child(text(shown).key("text").font(look::SMALL).color(l.dim).max_w(220.0).truncate().a11y_hidden())
}

pub fn page(s: &App, l: &Look, layer: &mut Vec<El>) -> El {
    let a = &s.activity;
    let now = state::now();
    let parts = filter::tokens(&a.search.text);
    let all = a.events.as_deref().unwrap_or_default();
    let shown: Vec<&Event> = all.iter().filter(|e| filter::matches(&parts, e, now)).collect();

    // Filters stand out from plain words; one that cannot match yet is amber.
    let spans: Vec<Span> = parts.iter().filter(|t| t.field.is_some()).map(|t| Span::new(t.start, t.end).color(if t.valid { l.violet } else { l.amber })).collect();
    let search = rune_kit::TextInput::new(&a.search)
        .label("Search activity")
        .placeholder("Search events or add a filter…")
        .large()
        .width(None)
        .leading_icon(&icons::SEARCH)
        .spans(spans)
        .on_edit(|s: &mut App| &mut s.activity.search)
        .on_change(|s: &mut App, _: &mut Tx| (s.activity.suggesting, s.activity.marked) = (true, 0))
        .on_focus_change(|s: &mut App, on, _: &mut Tx| {
            s.activity.marked = 0;
            if on {
                s.activity.suggesting = true;
            } else {
                // A press on a suggestion takes the focus first, and gives it back.
                s.later(Duration::from_millis(250), |s, tx| {
                    if !tx.focus_within("search-box") {
                        s.activity.suggesting = false;
                    }
                });
            }
        })
        .on_key_preview(|s: &mut App, e: &KeyEvent, _: &mut Tx| s.activity.key(&e.key))
        .on_action(|s: &mut App, _: &mut Tx| s.activity.set(String::new()));
    let search = if a.search.text.is_empty() { search } else { search.clear_button() }.build(&l.k).key("search");
    if a.suggesting {
        suggestions(l, a, layer);
    }
    let mut periods = vec![("all", "All time")];
    periods.extend(filter::PERIODS.iter().map(|(v, n, _)| (*v, *n)));
    let period = filter::value(&a.search.text, Field::Since).unwrap_or("all".into());
    let paused = a.paused;
    let tools = row().key("tools").w_full().gap(10.0).center_y()
        .child(el().key("search-box").grow(1.0).child(search))
        .child(choice(s, l, "period", "Time range", &periods, &period, 170.0, layer, |s, v, _| s.activity.narrow(Field::Since, Some(v).filter(|v| *v != "all"))))
        .child(button(l, "pause", if paused { "Resume" } else { "Pause" }, Some(if paused { &icons::PLAY } else { &icons::PAUSE }), Tone::Plain).on_press(move |s: &mut App| {
            s.activity.paused = !paused;
            if paused {
                s.load_activity();
            }
        }));

    let mut kinds = row().key("kinds").w_full().gap(8.0).center_y();
    let kind_now = filter::value(&a.search.text, Field::Type);
    for (kind, title, glyph) in KINDS {
        let on = kind_now.as_deref() == Some(kind);
        let n = all.iter().filter(|e| e.kind == kind).count();
        kinds = kinds.child(
            row().key(kind).role("button").label(format!("{title}, {n}")).checked(on).focusable(true).cursor(Cursor::Pointer).h(32.0).px(12.0).gap(8.0).center().radius(8.0)
                .fill(if on { l.violet.alpha(0.14) } else { l.surface }).border(1.0, if on { l.violet.alpha(0.5) } else { l.line }).hover(l.hover)
                .on_press(move |s: &mut App| s.activity.narrow(Field::Type, (!on).then_some(kind)))
                .child(icon(glyph, 15.0).key("icon").color(if on { l.violet } else { l.dim }))
                .child(text(title).key("title").font(look::STRONG).color(l.ink).a11y_hidden())
                .child(text(n.to_string()).key("count").font(look::SMALL).color(l.dim).a11y_hidden()),
        );
    }
    let count = if a.events.is_none() { String::new() } else { format!("{} · {} of {}", if paused { "Paused" } else { "Live" }, shown.len(), all.len()) };
    kinds = kinds.child(el().key("gap").grow(1.0)).child(text(count).key("count").font(look::SMALL).color(l.dim));

    let mut out = col().key("log").w_full().gap(16.0).child(tools).child(kinds);
    if let Some(e) = &a.error {
        out = out.child(notice(l, "error", e));
    }
    if a.events.is_none() {
        return if a.error.is_none() { out.child(row().key("loading").w_full().h(120.0).center().child(look::spinner(l))) } else { out };
    }
    if shown.is_empty() {
        let mut none = col().key("none").w_full().h(160.0).center().gap(12.0).child(text(if !parts.is_empty() { "No events match these filters." } else { "No activity since Plugover started." }).key("text").font(look::BODY).color(l.dim));
        if !parts.is_empty() {
            none = none.child(button(l, "clear", "Clear filters", None, Tone::Tint).on_press(|s: &mut App| s.activity.set(String::new())));
        }
        return out.child(none);
    }
    let mut start = 0;
    while start < shown.len() {
        let today = day(shown[start].at);
        let n = shown[start..].iter().take_while(|e| day(e.at) == today).count();
        // Newest first: the same thing over and over is one row with the newest time.
        let of_day = &shown[start..start + n];
        let runs = of_day.chunk_by(|a, b| a.repeats(b)).scan(0, |at, run| {
            *at += run.len();
            Some((shown.len() - start - *at, run))
        });
        out = out
            .child(text(today.clone()).key(format!("day-{today}")).font(look::HEAD).color(l.ink).pt(6.0))
            .child(look::rows(l, l.panel(&format!("list-{today}")), runs.map(|(id, run)| event(l, id, run[0], run.len()))));
        start += n;
    }
    out
}

fn suggestions(l: &Look, a: &State, layer: &mut Vec<El>) {
    let s = a.suggestions();
    if s.options.is_empty() {
        return;
    }
    let marked = a.marked.min(s.options.len() - 1);
    let mut list = col().key("suggestions").role("listbox").label("Search suggestions").w(340.0).padding(6.0).gap(1.0)
        .child(text(s.field.map_or("Filter by", Field::title)).key("what").font(look::SMALL).color(l.dim).px(10.0).py(5.0));
    for (i, option) in s.options.iter().enumerate() {
        let (value, hint) = match s.field {
            Some(Field::Since) => (option.clone(), filter::PERIODS.iter().find(|p| p.0 == option).map_or("", |p| p.1)),
            Some(_) => (option.clone(), ""),
            None => (format!("{option}:"), filter::FIELDS.iter().find(|f| f.1 == option).map_or("", |f| f.2)),
        };
        let choose = option.clone();
        list = list.child(
            row().key(format!("option{i}")).role("option").label(value.clone()).checked(i == marked).w_full().h(32.0).px(10.0).gap(12.0).center_y().radius(7.0).cursor(Cursor::Pointer)
                .fill(if i == marked { l.violet.alpha(0.14) } else { rune::Color::TRANSPARENT }).hover(l.hover)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.activity.complete(&choose);
                    tx.focus("search", false);
                })
                .child(text(value).key("value").font(look::STRONG).color(if i == marked { l.violet } else { l.ink }).shrink().truncate().a11y_hidden())
                .child(text(hint).key("hint").font(look::SMALL).color(l.dim).a11y_hidden()),
        );
    }
    layer.push(popover::anchored(&l.k, popover::raised(&l.k, list, 10.0), "search-box", Placement::BottomStart, 6.0));
}

/// One row; `n` tells it from the others, and `times` is how often it happened in a row.
fn event(l: &Look, n: usize, e: &Event, times: usize) -> El {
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
        tags = tags.child(narrower(l, "device", Field::Device, d, d));
    }
    if let Some(r) = &e.relay {
        tags = tags.child(narrower(l, "relay", Field::Relay, r, r));
    }
    if let Some(p) = e.port() {
        tags = tags.child(narrower(l, "port", Field::Port, p, if p.starts_with("bt-") { "Bluetooth" } else { p }));
    }
    row().key(format!("event{n}")).transition(look::leaving()).w_full().min_h(56.0).px(18.0).py(9.0).gap(16.0).center_y()
        .child(text(clock(e.at)).key("time").font(look::SMALL).color(l.dim).w(64.0))
        .child(el().key("lead").size(28.0, 28.0).center().child(match device {
            Some(kind) => super::devices::picture(l, kind, 26.0),
            None => icon(glyph, 18.0).key("icon").color(if e.kind == "error" { l.danger } else { l.dim }),
        }))
        .child(names)
        .child(tags)
}
