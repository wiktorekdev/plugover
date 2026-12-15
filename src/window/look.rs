//! Colours, type and the small pieces every screen is made of.

use super::{App, icons};
use std::rc::Rc;
use rune::{Color, Cursor, El, Icon, Spring, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Dialog, Kit, PaletteSeed, Select, SelectAppearance, TextInput};

const GROTESK: rune::Family = rune::Family::Named("Space Grotesk");
pub const LOGO: TextStyle = TextStyle::new(22.0, 600.0).family(GROTESK).tracking(-0.6);
pub const TITLE: TextStyle = TextStyle::new(28.0, 650.0).family(GROTESK).tracking(-0.8);
pub const HEAD: TextStyle = TextStyle::new(16.0, 600.0);
pub const NAME: TextStyle = TextStyle::new(15.0, 570.0);
pub const BODY: TextStyle = TextStyle::new(13.5, 400.0);
pub const STRONG: TextStyle = TextStyle::new(13.5, 570.0);
pub const SMALL: TextStyle = TextStyle::new(12.5, 450.0);
pub const SNAP: Spring = Spring::new(0.26, 0.0);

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
    pub violet: Color,
    pub good: Color,
    pub danger: Color,
    pub amber: Color,
    pub hover: Color,
    pub press: Color,
}

impl Look {
    pub fn new(dark: bool, width: f32) -> Self {
        let c = Color::srgb;
        let [base, surface, raised, line, ink, dim, violet, good, danger, amber] = if dark {
            [0x101116, 0x191a22, 0x23252f, 0x30313e, 0xf4f3fc, 0xa1a3b6, 0xb59aff, 0x5bd9b2, 0xff9494, 0xefbe79]
        } else {
            [0xf8f9fc, 0xffffff, 0xf0f1f6, 0xdfe2ea, 0x191c2b, 0x606778, 0x633bce, 0x08745f, 0xaa3333, 0x915607]
        }
        .map(c);
        let wash = if dark { Color::WHITE } else { Color::BLACK };
        let k = Kit::from_palette(PaletteSeed { bg: base, fg: ink, accent: violet });
        Self { k, dark, width, base, surface, raised, line, ink, dim, violet, good, danger, amber, hover: wash.alpha(0.05), press: wash.alpha(0.1) }
    }

    pub fn rule(&self, key: &str) -> El {
        el().key(key).w_full().h(1.0).fill(self.line).a11y_hidden()
    }

    /// A bordered box for rows.
    pub fn panel(&self, key: &str) -> El {
        col().key(key).w_full().radius(12.0).fill(self.surface).border(1.0, self.line)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// The one thing to do here.
    Main,
    /// Connects something.
    Tint,
    Plain,
    Danger,
}

pub fn button(l: &Look, key: &str, label: &str, lead: Option<&'static Icon>, tone: Tone) -> El {
    let (fill, ink, edge) = match tone {
        Tone::Main => (Color::srgb(0x7445dd), Color::WHITE, Color::TRANSPARENT),
        Tone::Tint => (l.violet.alpha(0.14), l.violet, Color::TRANSPARENT),
        Tone::Plain => (Color::TRANSPARENT, l.ink, l.line),
        Tone::Danger => (l.danger.alpha(0.14), l.danger, Color::TRANSPARENT),
    };
    let mut b = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(34.0)
        .px(14.0)
        .gap(7.0)
        .center()
        .radius(8.0)
        .fill(fill)
        .border(1.0, edge)
        .hover(l.hover)
        .press(l.press);
    if let Some(i) = lead {
        b = b.child(icon(i, 16.0).key("icon").color(ink));
    }
    b.child(text(label).key("text").font(STRONG).color(ink).a11y_hidden())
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
    let (w, h, k) = (34.0, 20.0, 14.0);
    let s = el()
        .key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { l.violet } else { l.raised })
        .border(1.0, if on { l.violet } else { l.dim.alpha(0.5) })
        .motion(SNAP)
        .child(el().key("knob").size(k, k).radius(k / 2.0).fill(if on { l.base } else { l.dim }).absolute(if on { w - k - 3.0 } else { 3.0 }, 3.0));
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
}

pub fn notice(l: &Look, key: &str, what: &str) -> El {
    row()
        .key(key)
        .role("alert")
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .fill(l.danger.alpha(0.08))
        .border(1.0, l.danger.alpha(0.35))
        .child(icon(&icons::CIRCLE_ALERT, 17.0).key("icon").color(l.danger))
        .child(text(what).key("text").font(BODY).color(l.ink).grow(1.0).wrap_anywhere().selectable(true))
}

/// A row of a settings panel: an icon, what it is and what it does, and the control.
pub fn line(l: &Look, key: &str, glyph: &'static Icon, title: &str, detail: &str, control: El) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(66.0)
        .px(18.0)
        .py(12.0)
        .gap(16.0)
        .center_y()
        .child(icon(glyph, 20.0).key("icon").color(l.dim))
        .child(
            col().key("text").grow(1.0).shrink().gap(2.0)
                .child(text(title).key("title").font(STRONG).color(l.ink).truncate())
                .child(text(detail).key("detail").font(SMALL).color(l.dim).wrap()),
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

/// A tick and what is done. The tick's shape sits high in its box, so it is let down to the
/// middle of the letters.
pub fn done(l: &Look, key: &str, what: &str, style: TextStyle) -> El {
    row().key(key).gap(6.0).center_y()
        .child(el().key("tick").pt(1.5).child(icon(&icons::CHECK, 16.0).key("icon").color(l.good)))
        .child(text(what).key("text").font(style).color(l.good))
}

pub fn tag(l: &Look, what: &str) -> El {
    el().key("tag").h(24.0).px(9.0).center().radius(6.0).fill(l.raised).child(text(what).key("text").font(SMALL).color(l.dim))
}

pub fn spinner(l: &Look) -> El {
    rune_kit::Spinner::new().size(15.0).build(&l.k).key("spinner")
}

