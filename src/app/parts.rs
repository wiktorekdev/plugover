//! What the app's screens are made of. Bigger than the window's pieces: these are for fingers, and for
//! a remote from across the room.

use super::App;
use crate::{icons, look::Look};
use rune::{Color, El, GridTrack, Icon, Key, KeyEvent, ScrollSpec, Spring, TextEdit, TextStyle, Transition, Tx, col, el, icon, row, text};
use rune_kit::TextInput;

pub const HERO: TextStyle = TextStyle::new(28.0, 620.0).tracking(-0.6);
pub const TITLE: TextStyle = TextStyle::new(23.0, 610.0).tracking(-0.35);
pub const HEAD: TextStyle = TextStyle::new(18.0, 610.0).tracking(-0.1);
pub const NAME: TextStyle = TextStyle::new(16.5, 560.0).tracking(-0.1);
pub const BODY: TextStyle = TextStyle::new(15.5, 420.0);
pub const STRONG: TextStyle = TextStyle::new(15.5, 580.0);
pub const SMALL: TextStyle = TextStyle::new(14.5, 450.0);
pub const SNAP: Spring = Spring::new(0.28, 0.0);
/// For the light at the top, which comes and goes with sharing.
const DAWN: Spring = Spring::new(0.9, 0.0);
/// The least room a finger needs.
const TOUCH: f32 = 48.0;
/// Pages are no wider than this.
const WIDEST: f32 = 1080.0;
/// The corners of what lies on a page.
const CORNER: f32 = 16.0;

/// What the screens are drawn with, and where.
pub struct Room {
    pub l: Look,
    /// The same on the violet at the top, which is dark in both themes.
    pub bar: Look,
    /// What the clock, a camera or the edge of a television takes, from the top clockwise.
    pub edges: [f32; 4],
    /// Room for things side by side: a tablet, a television, or a phone on its side.
    pub wide: bool,
    /// Seen from across the room, so what a remote is on grows.
    pub tv: bool,
    /// Sharing is on, so there is light.
    pub lit: bool,
    /// Something is used right now, so there is more.
    pub busy: bool,
}

impl Room {
    /// Centres `e` with room at the sides.
    fn column(&self, key: &str, e: El) -> El {
        let [_, right, _, left] = self.edges;
        let side = if self.wide { 28.0 } else { 20.0 };
        col().key(key).w_full().items_center().pl(left + side).pr(right + side).child(e.key("in").w_full().max_w(WIDEST))
    }

    /// How wide what is on a page can be.
    pub fn inside(&self) -> f32 {
        let [_, right, _, left] = self.edges;
        (self.l.width - left - right - if self.wide { 56.0 } else { 40.0 }).min(WIDEST)
    }

    /// Two halves side by side, or one under the other.
    pub fn halves(&self, a: Vec<El>, b: Vec<El>) -> El {
        let half = |key: &str, all: Vec<El>| col().key(key).gap(24.0).children(all);
        if self.wide {
            row().key("halves").w_full().gap(28.0).items_start().child(half("a", a).grow(1.0).flex_basis(0.0).min_w(0.0)).child(half("b", b).grow(1.0).flex_basis(0.0).min_w(0.0))
        } else {
            col().key("halves").w_full().gap(24.0).child(half("a", a).w_full()).child(half("b", b).w_full())
        }
    }
}

/// A whole screen: `band` on the violet at the top, `body` on the page under it, which scrolls.
pub fn screen(r: &Room, band: El, body: El) -> El {
    let l = &r.l;
    let [frame, light] = l.frame;
    let [top, _, bottom, _] = r.edges;
    let glow = el().key("glow").w_full().h(320.0).absolute(0.0, 0.0).a11y_hidden()
        .radial_gradient([0.5, 0.0], [l.width.max(1.0) * if r.wide { 0.6 } else { 1.05 }, 300.0], [(0.0, light), (1.0, light.alpha(0.0))])
        .opacity(match (r.lit, r.busy) {
            (false, _) => 0.0,
            (true, false) => 0.62,
            (true, true) => 1.0,
        })
        .motion(DAWN);
    let corners = [20.0, 20.0, 0.0, 0.0];
    col().w_full().h_full().fill(if r.lit { frame } else { Color::srgb(0x24222b) }).motion(DAWN)
        .child(glow)
        .child(r.column("band", band).pt(top))
        .child(
            col().key("pane").w_full().grow(1.0).min_h(0.0).fill(l.base).corners(corners).clip_corners(corners).child(
                // What a remote goes to stops clear of the edges, and shows a little of what follows. It goes
                // through all of the page before it leaves for the band, also through what scrolled away.
                col().key("scroll").w_full().grow(1.0).min_h(0.0).directional_focus().scroll(ScrollSpec::default()).scroll_margin(bottom + 44.0)
                    .child(r.column("body", body).pt(26.0).pb(bottom + 28.0)),
            ),
        )
}

/// The top of a page that was opened: the way back, and what the page is about.
pub fn band(r: &Room, title: &str, lead: Option<El>, about: Option<(&str, Color)>, end: Option<El>) -> El {
    let l = &r.bar;
    let back = quiet(l, "back", "Back", &icons::ARROW_LEFT).on_press(|s: &mut App, tx: &mut Tx| s.back(tx));
    let words = |font: TextStyle| {
        col().key("words").grow(1.0).shrink().gap(3.0)
            .child(text(title).key("title").role("heading").font(font).color(l.ink).wrap())
            .children(about.map(|(what, ink)| text(what).key("about").font(BODY).color(ink).wrap()))
    };
    // The arrow stands on the line of what is under it, not its box.
    let back = el().key("back-at").w(TOUCH - 12.0).child(back.offset(-12.0, 0.0));
    if lead.is_none() || r.wide {
        return row().py(if lead.is_some() { 16.0 } else { 10.0 }).gap(if lead.is_some() { 18.0 } else { 8.0 }).min_h(68.0).center_y().child(back).children(lead).child(words(TITLE)).children(end);
    }
    col().pt(8.0).pb(24.0).gap(10.0).child(back)
        .child(row().key("about-row").w_full().gap(18.0).center_y().children(lead).child(words(TITLE)))
        .children(end.map(|e| col().key("end").w_full().pt(10.0).child(e.w_full())))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Main,
    Plain,
    Danger,
}

/// Something that can be pressed and focused, whatever it looks like.
pub fn pressable(key: &str, role: &'static str, label: &str, e: El) -> El {
    e.key(key).role(role).label(label).focusable(true)
}

pub fn button(l: &Look, key: &str, label: &str, lead: Option<&'static Icon>, tone: Tone) -> El {
    let (fill, ink) = match tone {
        Tone::Main => (l.accent, Color::WHITE),
        Tone::Plain => (l.raised, l.ink),
        Tone::Danger => (l.danger.alpha(0.16), l.danger),
    };
    pressable(key, "button", label, row())
        .min_h(TOUCH)
        .px(20.0)
        .gap(9.0)
        .center()
        .radius(12.0)
        .fill(fill)
        .hover(l.hover)
        .press(l.press)
        .press_scale(0.97)
        .children(lead.map(|i| icon(i, 19.0).key("icon").color(ink)))
        .child(text(label).key("text").font(STRONG).color(ink).a11y_hidden())
}

/// A button that only shows an icon.
pub fn quiet(l: &Look, key: &str, label: &str, glyph: &'static Icon) -> El {
    pressable(key, "button", label, el()).size(TOUCH, TOUCH).center().radius(12.0).hover(l.hover).press(l.press).child(icon(glyph, 23.0).key("icon").color(l.ink))
}

/// Turned off: it says so and does nothing.
pub fn off(e: El) -> El {
    e.opacity(0.45).focusable(false).aria_disabled(true)
}

/// The part of a switch that moves.
fn track(rest: Color, on: bool, fill: Color, knob: Color) -> El {
    // The shape of the window's switches, for a finger.
    let (w, h, k) = (46.0, 27.0, 19.0);
    el().key("track").size(w, h).radius(h / 2.0).fill(if on { fill } else { rest }).motion(SNAP)
        .child(el().key("knob").size(k, k).radius(k / 2.0).fill(if on { knob } else { Color::WHITE }).absolute(if on { w - k - 4.0 } else { 4.0 }, 4.0))
}

/// The switch for everything, on the violet. It stands out from every other one.
pub fn master(r: &Room, label: &str, detail: &str, on: bool) -> El {
    let l = &r.bar;
    pressable("sharing", "switch", label, row()).checked(on).min_h(if r.wide { 56.0 } else { 68.0 }).pl(20.0).pr(14.0).gap(18.0).center_y().radius(CORNER)
        .fill(Color::WHITE.alpha(0.1)).hover(l.hover).press(l.press).press_scale(0.985)
        .child(
            col().key("words").grow(1.0).shrink().gap(1.0)
                .child(text(label).key("text").font(NAME).color(l.ink))
                .children((!detail.is_empty()).then(|| text(detail).key("detail").font(SMALL).color(l.dim).wrap()))
                .a11y_hidden(),
        )
        .child(track(Color::WHITE.alpha(0.24), on, Color::WHITE, r.l.frame[1]))
}

/// How much a tile stands out.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Weight {
    /// In use right now.
    Bright,
    /// Waits for you.
    Asks,
    Calm,
    /// Of no use to anybody now.
    Faint,
}

/// A thing on the first screen: its picture, its name and how it is. `long` when it has the row for itself.
pub fn tile(l: &Look, key: &str, picture: El, title: &str, about: &str, weight: Weight, long: bool) -> El {
    let fill = match weight {
        Weight::Bright => Color::srgb(if l.dark { 0x35235f } else { 0xe5dbff }),
        _ if l.dark => l.surface.alpha(0.065),
        _ => l.surface,
    };
    let ink = match weight {
        Weight::Bright => Color::srgb(if l.dark { 0xcdb8ff } else { 0x5a27c4 }),
        Weight::Asks => l.amber,
        _ => l.dim,
    };
    let words = col().key("words").gap(3.0)
        .child(text(title).key("title").font(NAME).color(if weight == Weight::Faint { l.dim } else { l.ink }).wrap().max_lines(3))
        .children((!about.is_empty()).then(|| text(about).key("about").font(SMALL).color(ink).wrap()));
    let picture = picture.opacity(if weight == Weight::Faint { 0.5 } else { 1.0 });
    let e = if long {
        row().min_h(96.0).px(16.0).py(16.0).gap(14.0).center_y().child(picture).child(words.grow(1.0).shrink())
    } else {
        col().min_h(152.0).padding(18.0).gap(16.0).justify_between().child(picture).child(words.w_full())
    };
    pressable(key, "button", &if about.is_empty() { title.to_string() } else { format!("{title}, {about}") }, e)
        .w_full().radius(CORNER).fill(fill).motion(SNAP).hover(l.hover).press(l.press).press_scale(0.975)
        .transition(Transition::scale(0.92))
}

/// Tiles beside each other, as many as fit.
pub fn tiles(r: &Room, key: &str, all: Vec<El>) -> El {
    let columns = ((r.inside() + 14.0) / if r.wide { 208.0 } else { 150.0 }).floor().clamp(1.0, 5.0) as usize;
    el().key(key).w_full().grid_columns(&vec![GridTrack::new(0.0, 1.0); columns]).gap(14.0).children(all.into_iter().map(|e| if r.tv { e.hover_scale(1.04) } else { e }))
}

/// A part of a page and what it is called.
pub fn section(l: &Look, key: &str, what: &str, e: El) -> El {
    col().key(key).w_full().gap(12.0).child(el().key("name").child(text(what).key("text").role("heading").font(HEAD).color(l.ink))).child(e)
}

/// A box for rows.
pub fn panel(l: &Look, key: &str) -> El {
    col().key(key).w_full().radius(CORNER).fill(l.surface)
}

/// One row of a panel: a picture, what it is and what about it, and what to do with it.
pub fn line(l: &Look, key: &str, lead: Option<El>, title: &str, detail: &str, end: Option<El>) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(66.0)
        .pl(20.0)
        .pr(if end.is_some() { 14.0 } else { 20.0 })
        .py(12.0)
        .gap(16.0)
        .center_y()
        .children(lead)
        .child(
            col().key("text").grow(1.0).shrink().gap(2.0)
                .child(text(title).key("title").font(NAME).color(l.ink).wrap())
                .children((!detail.is_empty()).then(|| text(detail).key("detail").font(SMALL).color(l.dim).wrap())),
        )
        .children(end)
}

/// A [`line`] that opens something.
pub fn link(l: &Look, key: &str, title: &str, detail: &str, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let label = if detail.is_empty() { title.to_string() } else { format!("{title}, {detail}") };
    let go = el().key("go").size(24.0, 24.0).center().a11y_hidden().child(icon(&icons::CHEVRON_DOWN, 20.0).key("icon").color(l.dim).rotate(-std::f32::consts::FRAC_PI_2));
    pressable(key, "button", &label, line(l, key, None, title, detail, Some(go))).hover(l.hover).press(l.press).radius(CORNER).on_press(f)
}

/// A [`line`] that is a switch all over, so there is one thing to reach with a remote.
pub fn toggle(l: &Look, key: &str, lead: Option<El>, title: &str, detail: &str, on: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let end = track(l.dim.alpha(0.34), on, l.accent, Color::WHITE);
    pressable(key, "switch", title, line(l, key, lead, title, detail, Some(end))).checked(on).hover(l.hover).press(l.press).radius(CORNER).on_press(f)
}

/// Rows in a box, with a line between them.
pub fn rows(l: &Look, key: &str, rows: impl IntoIterator<Item = El>) -> El {
    rows.into_iter().enumerate().fold(panel(l, key), |panel, (i, r)| {
        let panel = if i == 0 { panel } else { panel.child(el().key(format!("rule{i}")).w_full().px(20.0).child(el().key("rule").w_full().h(1.0).fill(l.line).a11y_hidden())) };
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
    row().key(key).w_full().padding(20.0).gap(16.0).items_start().radius(CORNER).fill(ink.alpha(if l.dark { 0.13 } else { 0.1 }))
        .child(icon(glyph, 24.0).key("icon").color(ink).a11y_hidden())
        .child(words)
}

/// A name and its value.
pub fn fact(l: &Look, name: &str, value: &str) -> El {
    row().key(format!("fact-{name}")).w_full().min_h(52.0).px(20.0).py(12.0).gap(16.0).center_y()
        .child(text(name).key("name").font(BODY).color(l.dim))
        .child(col().key("cell").grow(1.0).shrink().items_end().child(text(value).key("value").font(BODY).color(l.ink).align(rune::Align::End).wrap_anywhere()))
}

/// A field for one line, between the buttons `above` and `below`: it takes the arrows for itself, and
/// with a remote there would be no way out.
pub fn input(l: &Look, key: &str, label: &str, edit: &TextEdit, [above, below]: [&'static str; 2], access: impl Fn(&mut App) -> &mut TextEdit + 'static, submit: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    TextInput::new(edit)
        .label(label)
        .placeholder(label)
        .text_style(TextStyle::new(17.0, 420.0).lh(24.0))
        .height(56.0)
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
        .px(5.0)
        .radius(12.0)
        .border(1.0, l.edge())
}

/// One of a few, side by side.
pub fn choice<T: Copy + PartialEq + 'static>(l: &Look, key: &str, label: &str, options: &[(T, &str)], now: T, f: impl Fn(&mut App, T) + Clone + 'static) -> El {
    row().key(key).role("radiogroup").label(label).w_full().padding(5.0).gap(4.0).radius(CORNER).fill(l.surface).children(options.iter().map(|&(value, name)| {
        let (on, f) = (value == now, f.clone());
        pressable(name, "radio", name, el()).checked(on).grow(1.0).flex_basis(0.0).min_h(TOUCH).center().radius(CORNER - 5.0)
            .fill(if on { l.accent } else { Color::TRANSPARENT }).motion(SNAP)
            .press(l.press)
            .on_press(move |s: &mut App| f(s, value))
            .child(text(name).key("text").font(STRONG).color(if on { Color::WHITE } else { l.dim }).a11y_hidden())
    }))
}

/// A page over another comes in from the side it will leave to. It covers what is under it at once, or
/// the words of both would be read at the same time.
pub fn arriving() -> Transition {
    let mut t = Transition::offset(36.0, 0.0).combined(Transition::opacity());
    t.insertion.opacity_window = (0.0, 0.3);
    t.removal.opacity_window = (0.7, 1.0);
    t
}
