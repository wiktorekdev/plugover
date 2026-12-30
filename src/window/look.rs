//! Colours, type and the small pieces every screen is made of.

use super::{App, icons};
use std::rc::Rc;
use rune::{Color, Cursor, Effect, El, Icon, LoopSpec, Spring, TextEdit, TextStyle, Transition, Tx, col, el, icon, row, text};
use rune_kit::{Dialog, Kit, PaletteFocus, PaletteSeed, Select, SelectAppearance, TextInput};

pub const TITLE: TextStyle = TextStyle::new(21.0, 600.0).tracking(-0.3);
pub const HEAD: TextStyle = TextStyle::new(15.5, 600.0);
pub const NAME: TextStyle = TextStyle::new(14.0, 520.0);
pub const BODY: TextStyle = TextStyle::new(13.5, 400.0);
pub const STRONG: TextStyle = TextStyle::new(13.5, 570.0);
pub const SMALL: TextStyle = TextStyle::new(12.5, 450.0);
pub const SNAP: Spring = Spring::new(0.26, 0.0);

/// For what takes another's place: the old one is gone before the new one shows.
pub fn through() -> Transition {
    Transition {
        insertion: Effect { opacity: 0.0, opacity_window: (0.4, 1.0), ..Effect::IDENTITY },
        removal: Effect { opacity: 0.0, opacity_window: (0.4, 1.0), ..Effect::IDENTITY },
        ..Transition::opacity()
    }
}

/// For a row of a list, which takes its room with it when it goes.
pub fn leaving() -> Transition {
    Transition::opacity().hold_layout()
}

/// Words that change in place.
pub fn words(what: impl Into<String>) -> El {
    let what = what.into();
    text(what.clone()).key(what).transition(through())
}

pub struct Look {
    pub k: Kit,
    pub dark: bool,
    /// How wide the window is.
    pub width: f32,
    pub base: Color,
    pub surface: Color,
    pub raised: Color,
    pub line: Color,
    pub ink: Color,
    pub dim: Color,
    /// Violet to write with.
    pub violet: Color,
    /// Violet to fill with, under white.
    pub accent: Color,
    /// The window's frame, and the light at its top.
    pub frame: [Color; 2],
    pub good: Color,
    pub danger: Color,
    pub amber: Color,
    pub hover: Color,
    pub press: Color,
}

impl Look {
    pub fn new(dark: bool, width: f32) -> Self {
        let c = Color::srgb;
        let [base, ink, dim, violet, accent, good, danger, amber] = if dark {
            [0x131216, 0xededf0, 0xa29eab, 0xb596ff, 0x7c3aed, 0x48cf8f, 0xff8a8a, 0xefbe79]
        } else {
            [0xf5f3fa, 0x1b1922, 0x625d6e, 0x6a35d6, 0x7434e6, 0x0b7a55, 0xb3303a, 0x915607]
        }
        .map(c);
        let frame = if dark { [0x20163a, 0x5a2bc4] } else { [0x3b2180, 0x7a48f0] }.map(c);
        let wash = if dark { Color::WHITE } else { Color::BLACK };
        // Lighter or darker than whatever they lie on, the page or a dialog.
        let [raised, line] = if dark { [0.11, 0.09] } else { [0.075, 0.1] }.map(|a| wash.alpha(a));
        // On a light page a box is a white sheet with an edge; on a dark one it is only lighter.
        let surface = if dark { wash.alpha(0.045) } else { Color::WHITE };
        let k = Kit::from_palette_focus(PaletteSeed { bg: if dark { base } else { Color::WHITE }, fg: ink, accent: violet }, PaletteFocus::Accent);
        Self { k, dark, width, base, surface, raised, line, ink, dim, violet, accent, frame, good, danger, amber, hover: wash.alpha(0.05), press: wash.alpha(0.1) }
    }

    /// Around something that has to be seen as a field.
    pub fn edge(&self) -> Color {
        self.ink.alpha(0.2)
    }

    pub fn rule(&self, key: &str) -> El {
        el().key(key).w_full().h(1.0).fill(self.line).a11y_hidden()
    }

    /// A box for rows.
    pub fn panel(&self, key: &str) -> El {
        let panel = col().key(key).w_full().radius(12.0).fill(self.surface);
        if self.dark { panel } else { panel.border(1.0, self.line) }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// The one thing to do here.
    Main,
    /// A choice that is on, or one of several things to do.
    Tint,
    Plain,
    Danger,
}

/// How long the arrows of [`refresh`] and the ring of [`spinner`] take to go round.
pub const TURN: f64 = 0.9;

pub fn button(l: &Look, key: &str, label: &str, lead: Option<&'static Icon>, tone: Tone) -> El {
    button_with(l, key, label, |ink| lead.map(|i| icon(i, 16.0).key("icon").color(ink)), tone)
}

/// A button that looks something up again. Its arrows go round while it does.
pub fn refresh(l: &Look, key: &str, label: &str, busy: bool) -> El {
    button_with(l, key, label, |ink| {
        // An icon that turns by itself would jump back at the end; its box comes to rest.
        let arrows = el().key("turn").child(icon(&icons::REFRESH_CW, 16.0).key("icon").color(ink));
        Some(if busy { arrows.looping(LoopSpec::rotation(TURN).essential(true)) } else { arrows })
    }, Tone::Plain)
}

/// A button whose work goes on, with a ring where its icon was.
pub fn working(l: &Look, key: &str, label: &str, tone: Tone) -> El {
    button_with(l, key, label, |ink| Some(ring(l, 16.0, ink).key("ring")), tone)
}

fn button_with(l: &Look, key: &str, label: &str, lead: impl FnOnce(Color) -> Option<El>, tone: Tone) -> El {
    let (fill, ink) = match tone {
        Tone::Main => (l.accent, Color::WHITE),
        Tone::Tint => (l.violet.alpha(0.14), l.violet),
        Tone::Plain => (l.raised, l.ink),
        Tone::Danger => (l.danger.alpha(0.14), l.danger),
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(32.0)
        .px(14.0)
        .gap(7.0)
        .center()
        .radius(8.0)
        .fill(fill)
        .hover(l.hover)
        .press(l.press)
        .children(lead(ink))
        .child(words(label).font(STRONG).color(ink).a11y_hidden())
}

/// A button without a box, for what is needed less often.
pub fn ghost(l: &Look, key: &str, label: &str, lead: &'static Icon) -> El {
    row().key(key).role("button").label(label).focusable(true).cursor(Cursor::Pointer).h(32.0).px(10.0).gap(7.0).center().radius(8.0).hover(l.hover).press(l.press)
        .child(icon(lead, 16.0).key("icon").color(l.dim))
        .child(text(label).key("text").font(STRONG).color(l.dim).a11y_hidden())
}

/// A button that only shows an icon.
pub fn quiet(l: &Look, key: &str, label: &str, glyph: &'static Icon) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(34.0, 34.0)
        .center()
        .radius(8.0)
        .hover(l.hover)
        .press(l.press)
        .child(icon(glyph, 17.0).key("icon").color(l.dim))
}

/// A button that cannot be pressed now. Its handler goes with it.
pub fn off(b: El) -> El {
    b.opacity(0.45).focusable(false).aria_disabled(true).cursor(Cursor::Default)
}

/// `b` doing `f`, or turned off.
pub fn when(on: bool, b: El, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    if on { b.on_press(f) } else { off(b) }
}

pub fn switch(l: &Look, key: &str, label: &str, on: bool, enabled: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    switch_in(l, key, label, on, enabled, f)
}

/// [`switch`] in a window of another kind, like the installer's.
pub fn switch_in<S: 'static>(l: &Look, key: &str, label: &str, on: bool, enabled: bool, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    let (w, h, k) = (34.0, 20.0, 14.0);
    let s = el()
        .key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { l.accent } else { l.dim.alpha(0.32) })
        .motion(SNAP)
        .child(el().key("knob").size(k, k).radius(k / 2.0).fill(if on || !l.dark { Color::WHITE } else { Color::srgb(0xd9d7de) }).absolute(if on { w - k - 3.0 } else { 3.0 }, 3.0));
    if enabled { s.cursor(Cursor::Pointer).on_press(f) } else { off(s) }
}

/// A list to choose from. `options` are values and what they are called.
pub fn choice(s: &App, l: &Look, key: &str, label: &str, options: &[(&str, &str)], current: &str, width: f32, layer: &mut Vec<El>, f: impl Fn(&mut App, &str, &mut Tx) + 'static) -> El {
    let f = Rc::new(f);
    let names: Vec<&str> = options.iter().map(|(_, name)| *name).collect();
    let now = options.iter().find(|(v, _)| *v == current).map(|(_, name)| *name);
    let values: Vec<(String, String)> = options.iter().map(|(v, n)| (v.to_string(), n.to_string())).collect();
    let (toggle, id) = (key.to_string(), key.to_string());
    let select = Select::new(id, &names)
        .label(label)
        .appearance(SelectAppearance::Field)
        .current(now)
        .open(s.menu.as_deref() == Some(key))
        .on_toggle(move |s: &mut App| s.menu = if s.menu.as_deref() == Some(&toggle) { None } else { Some(toggle.clone()) })
        .on_close(|s: &mut App| s.menu = None)
        .on_choose(move |s: &mut App, name: &str, tx: &mut Tx| {
            s.menu = None;
            if let Some((v, _)) = values.iter().find(|(_, n)| n == name) {
                f(s, v, tx);
            }
        })
        .build(&l.k, layer);
    col().key(format!("{key}-box")).w(width).child(select.w_full())
}

pub fn input(l: &Look, key: &str, label: &str, hint: &str, edit: &TextEdit, width: Option<f32>, access: impl Fn(&mut App) -> &mut TextEdit + 'static, submit: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    TextInput::new(edit)
        .label(label)
        .placeholder(hint)
        .large()
        .width(width)
        .on_edit(access)
        .on_submit(move |s: &mut App, tx: &mut Tx| submit(s, tx))
        .build(&l.k)
        .key(key)
        .border(1.0, l.edge())
}

pub fn notice(l: &Look, key: &str, what: &str) -> El {
    notice_in(l, key, what, l.danger)
}

/// [`notice`] in another colour, for what is not an error.
pub fn notice_in(l: &Look, key: &str, what: &str, ink: Color) -> El {
    row()
        .key(key)
        .role("alert")
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .fill(ink.alpha(0.08))
        .border(1.0, ink.alpha(0.35))
        .child(icon(&icons::CIRCLE_ALERT, 17.0).key("icon").color(ink))
        .child(text(what).key("text").font(BODY).color(l.ink).grow(1.0).wrap_anywhere().selectable(true))
}

/// A row of a settings panel: an icon, what it is and what it does, and the control.
pub fn line(l: &Look, key: &str, glyph: &'static Icon, title: &str, detail: &str, control: El) -> El {
    line_with(l, key, icon(glyph, 20.0).key("icon").color(l.dim), title, detail, control)
}

/// [`line`] with something else in the icon's place.
pub fn line_with(l: &Look, key: &str, lead: El, title: &str, detail: &str, control: El) -> El {
    let words_only = detail.is_empty();
    row()
        .key(key)
        .w_full()
        .min_h(if words_only { 54.0 } else { 66.0 })
        .px(18.0)
        .py(12.0)
        .gap(16.0)
        .center_y()
        .child(lead)
        .child(
            col().key("text").grow(1.0).shrink().gap(2.0)
                .child(words(title).font(STRONG).color(l.ink).truncate())
                .children((!words_only).then(|| words(detail).key("detail").font(SMALL).color(l.dim).wrap())),
        )
        .child(control)
}

/// Rows with a line between them.
pub fn rows(l: &Look, panel: El, rows: impl IntoIterator<Item = El>) -> El {
    rows.into_iter().enumerate().fold(panel, |panel, (i, r)| if i == 0 { panel.child(r) } else { panel.child(l.rule(&format!("rule{i}"))).child(r) })
}

pub fn dialog(key: &str, title: &str, subtitle: &str, width: f32) -> Dialog {
    Dialog::new(key, title).description(subtitle).width(width).fit().open(true).on_close(|s: &mut App| s.close())
}

/// What a dialog holds: as wide as its title, and scrolling when the window is too low for it.
pub fn inside(body: El) -> El {
    el().key("inside").w_full().shrink().min_h(0.0).scroll(rune::ScrollSpec::default()).child(el().key("pad").w_full().px(16.0).pt(4.0).pb(18.0).child(body))
}

/// Asks before something that is not easily undone.
pub fn ask(l: &Look, key: &str, title: &str, subtitle: &str, yes: &str, tone: Tone, layer: &mut Vec<El>, f: impl Fn(&mut App, &mut Tx) + 'static) {
    let actions = row()
        .key("actions")
        .w_full()
        .gap(10.0)
        .justify_end()
        .child(button(l, "no", "Cancel", None, Tone::Plain).on_press(|s: &mut App| s.close()))
        .child(button(l, "yes", yes, None, tone).on_press(move |s: &mut App, tx: &mut Tx| {
            s.close();
            f(s, tx);
        }));
    dialog(key, title, subtitle, 440.0).child(inside(actions)).build(&l.k, layer);
}

/// A name and its value, for lists of facts.
pub fn fact(l: &Look, name: &str, value: impl Into<String>) -> El {
    fact_el(l, name, text(value.into()).key("value").font(BODY).color(l.ink).wrap_anywhere().selectable(true))
}

pub fn fact_el(l: &Look, name: &str, value: El) -> El {
    row()
        .key(format!("fact-{name}"))
        .w_full()
        .gap(16.0)
        .items_start()
        .child(text(name).key("name").font(SMALL).color(l.dim).w(130.0).pt(1.0))
        .child(col().key("cell").grow(1.0).shrink().child(value))
}

/// A pairing code, big enough to read from across the room, and how long it still works.
/// `expires` is in Unix seconds.
pub fn pairing_code(l: &Look, code: &str, expires: u64) -> El {
    let left = expires.saturating_sub(crate::state::now());
    let ink = if left < 60 { l.amber } else { l.dim };
    col().key("box").w_full().py(24.0).gap(10.0).items_center().radius(12.0).fill(l.surface).border(1.0, l.edge())
        .child(text(code).key("code").font(TextStyle::new(46.0, 600.0).mono().tracking(12.0)).color(if left == 0 { l.dim } else { l.ink }).selectable(true))
        .child(text(if left == 0 { "This code expired".into() } else { format!("Expires in {}:{:02}", left / 60, left % 60) }).key("left").font(BODY).color(ink))
}

/// A command to run in a terminal, in a field of its own with a button that copies it. `copied` hears
/// of that.
pub fn copyable<S: 'static>(l: &Look, key: &str, value: &str, copied: impl Fn(&mut S) + 'static) -> El {
    let text_ = value.to_string();
    row().key(key).w_full().h(44.0).pl(14.0).pr(6.0).center_y().justify_between().radius(8.0).fill(l.surface).border(1.0, l.edge())
        .child(text(value).key("value").font(TextStyle::new(14.5, 500.0).mono()).color(l.ink).selectable(true))
        .child(quiet(l, "copy", &format!("Copy {value}"), &icons::COPY).on_press(move |s: &mut S, tx: &mut Tx| {
            tx.copy(text_.clone());
            copied(s);
        }))
}

/// Where this relay is, for a computer that does not find it by itself. It is typed on that
/// computer, so there is nothing to copy it for here.
pub fn relay_addresses(l: &Look, addresses: &[String]) -> El {
    col().key("addresses").w_full().gap(8.0).items_center()
        .child(text(if addresses.len() > 1 { "Sender not on the list there? Type one of these addresses:" } else { "Sender not on the list there? Type this address:" }).key("how").font(BODY).color(l.dim).wrap())
        .children(addresses.iter().map(|a| text(a).key(a.as_str()).font(TextStyle::new(19.0, 600.0).mono()).color(l.ink).selectable(true)))
}

/// A tick and what is done. The tick's shape sits high in its box, so it is let down to the
/// middle of the letters.
pub fn done(l: &Look, key: &str, what: &str, style: TextStyle) -> El {
    row().key(key).gap(6.0).center_y()
        .child(el().key("tick").pt(1.5).child(icon(&icons::CHECK, 16.0).key("icon").color(l.good)))
        .child(text(what).key("text").font(style).color(l.good))
}

pub fn spinner(l: &Look) -> El {
    ring(l, 16.0, l.dim).key("spinner")
}

/// Work that goes on: a ring that a part of goes round.
pub fn ring(l: &Look, size: f32, ink: Color) -> El {
    rune_kit::Loader::new().size(size).color(ink).period(TURN).fps(60.0).essential(true).build(&l.k)
}

