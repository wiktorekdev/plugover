//! The colours of Plugover's screens, in the window and in the Android app.

use rune::{Color, El, TextStyle, col, el};
use rune_kit::{DialogMetrics, Kit, PaletteFocus, PaletteSeed};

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
        let mut k = Kit::from_palette_focus(PaletteSeed { bg: if dark { base } else { Color::WHITE }, fg: ink, accent: violet }, PaletteFocus::Accent);
        // Rounder than the boxes in it, and its title is larger than the headings under it.
        k.metrics.dialog = Some(DialogMetrics { radius: 16.0, padding: 20.0, title: Some(TextStyle::new(18.0, 600.0).tracking(-0.2).lh(24.0)), ..DialogMetrics::kit(&k) });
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
