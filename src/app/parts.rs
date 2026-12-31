//! What the app's screens are made of. Bigger than the window's pieces: these are for fingers, and for
//! a remote from across the room.

use super::App;
use crate::{icons, look::Look};
use rune::{Color, El, Icon, Key, KeyEvent, Spring, TextEdit, TextStyle, Transition, Tx, col, el, icon, row, text};
use rune_kit::TextInput;

pub const TITLE: TextStyle = TextStyle::new(26.0, 640.0).tracking(-0.4);
pub const HEAD: TextStyle = TextStyle::new(18.0, 620.0).tracking(-0.1);
pub const NAME: TextStyle = TextStyle::new(16.5, 540.0);
pub const BODY: TextStyle = TextStyle::new(15.5, 420.0);
pub const STRONG: TextStyle = TextStyle::new(15.5, 590.0);
pub const SMALL: TextStyle = TextStyle::new(14.0, 440.0);
pub const TAB: TextStyle = TextStyle::new(12.5, 560.0);
pub const SNAP: Spring = Spring::new(0.28, 0.0);
/// The least room a finger needs.
const TOUCH: f32 = 48.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Main,
    Plain,
    Danger,
}

/// Something that can be pressed and focused, whatever it looks like.
fn pressable(key: &str, role: &'static str, label: &str, e: El) -> El {
    e.key(key).role(role).label(label).focusable(true)
}

pub fn button(l: &Look, key: &str, label: &str, lead: Option<&'static Icon>, tone: Tone) -> El {
    let (fill, ink) = match tone {
        Tone::Main => (l.accent, Color::WHITE),
        Tone::Plain => (l.raised, l.ink),
        Tone::Danger => (l.danger.alpha(0.14), l.danger),
    };
    pressable(key, "button", label, row())
        .min_h(TOUCH)
        .px(20.0)
        .gap(9.0)
        .center()
        .radius(TOUCH / 2.0)
        .fill(fill)
        .hover(l.hover)
        .press(l.press)
        .children(lead.map(|i| icon(i, 19.0).key("icon").color(ink)))
        .child(text(label).key("text").font(STRONG).color(ink).a11y_hidden())
}

/// A round button that only shows an icon.
pub fn quiet(l: &Look, key: &str, label: &str, glyph: &'static Icon) -> El {
    pressable(key, "button", label, el()).size(TOUCH, TOUCH).center().radius(TOUCH / 2.0).hover(l.hover).press(l.press).child(icon(glyph, 23.0).key("icon").color(l.ink))
}

/// Turned off: it says so and does nothing.
pub fn off(e: El) -> El {
    e.opacity(0.45).focusable(false).aria_disabled(true)
}

pub fn switch(l: &Look, key: &str, label: &str, on: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let (w, h, k) = (52.0, 32.0, 24.0);
    let track = el()
        .key("track")
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { l.accent } else { l.dim.alpha(0.34) })
        .motion(SNAP)
        .child(el().key("knob").size(k, k).radius(k / 2.0).fill(Color::WHITE).absolute(if on { w - k - 4.0 } else { 4.0 }, 4.0));
    // The track is smaller than what a finger hits.
    pressable(key, "switch", label, el()).checked(on).size(w + 8.0, TOUCH).center().radius(TOUCH / 2.0).on_press(f).child(track)
}

/// A box for rows.
pub fn panel(l: &Look, key: &str) -> El {
    let p = col().key(key).w_full().radius(18.0).fill(l.surface);
    if l.dark { p } else { p.border(1.0, l.line) }
}

/// What stands above a panel.
pub fn heading(l: &Look, key: &str, what: &str) -> El {
    el().key(key).w_full().px(6.0).child(text(what).key("text").font(STRONG).color(l.dim))
}

/// One row of a panel: a picture, what it is and what about it, and what to do with it.
pub fn line(l: &Look, key: &str, lead: Option<El>, title: &str, detail: &str, end: Option<El>) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(68.0)
        .pl(18.0)
        .pr(if end.is_some() { 12.0 } else { 18.0 })
        .py(12.0)
        .gap(16.0)
        .center_y()
        .children(lead)
        .child(
            col().key("text").grow(1.0).shrink().gap(3.0)
                .child(text(title).key("title").font(NAME).color(l.ink).wrap())
                .children((!detail.is_empty()).then(|| text(detail).key("detail").font(SMALL).color(l.dim).wrap())),
        )
        .children(end)
}

/// A [`line`] that opens something.
pub fn link(l: &Look, key: &str, lead: Option<El>, title: &str, detail: &str, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let label = if detail.is_empty() { title.to_string() } else { format!("{title}, {detail}") };
    pressable(key, "button", &label, line(l, key, lead, title, detail, Some(go(l)))).hover(l.hover).press(l.press).radius(18.0).on_press(f)
}

/// A [`line`] that is a switch all over, so there is one thing to reach with a remote.
pub fn toggle(l: &Look, key: &str, lead: Option<El>, title: &str, detail: &str, on: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let (w, h, k) = (52.0, 32.0, 24.0);
    let track = el().key("track").size(w, h).radius(h / 2.0).fill(if on { l.accent } else { l.dim.alpha(0.34) }).motion(SNAP)
        .child(el().key("knob").size(k, k).radius(k / 2.0).fill(Color::WHITE).absolute(if on { w - k - 4.0 } else { 4.0 }, 4.0));
    pressable(key, "switch", title, line(l, key, lead, title, detail, Some(el().key("end").pr(6.0).child(track)))).checked(on).hover(l.hover).press(l.press).radius(18.0).on_press(f)
}

/// Says that a row opens something.
fn go(l: &Look) -> El {
    el().key("go").size(24.0, 24.0).center().a11y_hidden().child(icon(&icons::CHEVRON_DOWN, 20.0).key("icon").color(l.dim).rotate(-std::f32::consts::FRAC_PI_2))
}

pub fn glyph(l: &Look, i: &'static Icon) -> El {
    icon(i, 23.0).key("lead").color(l.dim).a11y_hidden()
}

/// Rows with a line between them.
pub fn rows(l: &Look, panel: El, rows: impl IntoIterator<Item = El>) -> El {
    rows.into_iter().enumerate().fold(panel, |panel, (i, r)| {
        let panel = if i == 0 { panel } else { panel.child(el().key(format!("rule{i}")).w_full().px(18.0).child(el().key("rule").w_full().h(1.0).fill(l.line).a11y_hidden())) };
        panel.child(r)
    })
}

/// Something to know, and what can be done about it.
pub fn card(l: &Look, key: &str, glyph: &'static Icon, ink: Color, title: &str, detail: &str, actions: Vec<El>) -> El {
    let mut words = col().key("words").grow(1.0).shrink().gap(4.0)
        .child(text(title).key("title").font(HEAD).color(l.ink).wrap())
        .child(text(detail).key("detail").font(BODY).color(l.dim).wrap());
    if !actions.is_empty() {
        words = words.child(row().key("actions").w_full().pt(12.0).gap(10.0).flex_wrap().children(actions));
    }
    row().key(key).w_full().padding(20.0).gap(16.0).items_start().radius(18.0).fill(ink.alpha(if l.dark { 0.13 } else { 0.08 }))
        .child(icon(glyph, 24.0).key("icon").color(ink).a11y_hidden())
        .child(words)
}

/// A name and its value.
pub fn fact(l: &Look, name: &str, value: &str) -> El {
    row().key(format!("fact-{name}")).w_full().min_h(48.0).px(18.0).py(12.0).gap(16.0).items_start()
        .child(text(name).key("name").font(BODY).color(l.dim).w(118.0))
        .child(col().key("cell").grow(1.0).shrink().child(text(value).key("value").font(BODY).color(l.ink).wrap_anywhere()))
}

/// A field for one line, between the buttons `above` and `below`: it takes the arrows for itself, and
/// with a remote there would be no way out.
pub fn input(l: &Look, key: &str, label: &str, edit: &TextEdit, [above, below]: [&'static str; 2], access: impl Fn(&mut App) -> &mut TextEdit + 'static, submit: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    TextInput::new(edit)
        .label(label)
        .placeholder(label)
        .text_style(TextStyle::new(17.0, 420.0).lh(24.0))
        .height(54.0)
        .width(None)
        .on_edit(access)
        .on_key_preview(move |_: &mut App, e: &KeyEvent, tx: &mut Tx| {
            let to = match e.key {
                Key::Up => above,
                Key::Down => below,
                _ => return false,
            };
            tx.focus(to, true);
            true
        })
        .on_submit(move |s: &mut App, tx: &mut Tx| submit(s, tx))
        .build(&l.k)
        .key(key)
        .w_full()
        .radius(14.0)
        .border(1.0, l.edge())
}

/// One of a few, side by side.
pub fn choice<T: Copy + PartialEq + 'static>(l: &Look, key: &str, label: &str, options: &[(T, &str)], now: T, f: impl Fn(&mut App, T) + Clone + 'static) -> El {
    row().key(key).role("radiogroup").label(label).w_full().padding(4.0).gap(4.0).radius(26.0).fill(l.raised).children(options.iter().map(|&(value, name)| {
        let (on, f) = (value == now, f.clone());
        pressable(name, "radio", name, el()).checked(on).grow(1.0).flex_basis(0.0).min_h(44.0).center().radius(22.0)
            .fill(if on { if l.dark { l.ink.alpha(0.18) } else { Color::WHITE } } else { Color::TRANSPARENT })
            .press(l.press)
            .on_press(move |s: &mut App| f(s, value))
            .child(text(name).key("text").font(STRONG).color(if on { l.ink } else { l.dim }).a11y_hidden())
    }))
}

/// A page in the place of another.
pub fn arriving() -> Transition {
    Transition::opacity()
}
