//! Terminal output. Print through `anstream`'s `println!` so colors appear only on a terminal and
//! respect NO_COLOR and CLICOLOR.

use anstream::println;
use anstyle::{Ansi256Color, AnsiColor, Color, RgbColor, Style};
use std::{
    fmt::Display,
    sync::{Mutex, atomic::{AtomicUsize, Ordering}},
};

/// How many `warn` lines were printed.
pub static WARNINGS: AtomicUsize = AtomicUsize::new(0);

/// The same warnings as plain text, for the installer's window.
pub static WARNED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub const BOLD: Style = Style::new().bold();
pub const DIM: Style = Style::new().dimmed();
pub const GOOD: Style = AnsiColor::Green.on_default();
pub const WARN: Style = AnsiColor::Yellow.on_default();
pub const BAD: Style = AnsiColor::Red.on_default();
/// Violet, like the punktfunk console and the installer.
pub const ACCENT: Style = Style::new().fg_color(Some(Color::Ansi256(Ansi256Color(141))));

/// Plugover's violet (#8B3DFF), or the nearest of 256 colors where truecolor is not known to work.
pub fn brand() -> Style {
    let truecolor = matches!(std::env::var("COLORTERM").as_deref(), Ok("truecolor" | "24bit")) || std::env::var_os("WT_SESSION").is_some();
    Style::new().fg_color(Some(if truecolor { RgbColor(0x8b, 0x3d, 0xff).into() } else { Ansi256Color(99).into() }))
}

/// The mark, drawn from its SVG with quarter blocks.
const MARK: [&str; 4] = ["  ▟█████", " ▟██▘▗▄▄", " ▀▀▘▗██▛", " █████▛ "];

/// The mark with a line of text beside each of its rows. The old Windows console's fonts have no
/// quarter blocks, so there it is a diamond and the lines alone.
pub fn logo(beside: [String; 4]) {
    println!();
    if cfg!(windows) && std::env::var_os("WT_SESSION").is_none() {
        for (i, text) in beside.iter().filter(|t| !t.is_empty()).enumerate() {
            println!("  {} {text}", if i == 0 { paint(brand(), "◆") } else { " ".into() });
        }
    } else {
        for (row, text) in MARK.iter().zip(beside) {
            println!("{}", format!("  {}   {text}", paint(brand(), row)).trim_end());
        }
    }
    println!();
}

pub const CLAP: clap::builder::Styles = clap::builder::Styles::styled()
    .header(BOLD.underline())
    .usage(BOLD.underline())
    .literal(ACCENT.bold())
    .placeholder(ACCENT)
    .error(BAD.bold())
    .valid(GOOD)
    .invalid(WARN);

pub fn paint(style: Style, text: impl Display) -> String {
    format!("{style}{text}{style:#}")
}

/// Pads to `width` columns before painting, so escape codes do not throw columns off.
pub fn cell(style: Style, text: &str, width: usize) -> String {
    format!("{}{}", paint(style, text), " ".repeat(width.saturating_sub(text.chars().count())))
}

pub fn widest<'a>(texts: impl IntoIterator<Item = &'a str>) -> usize {
    texts.into_iter().map(|t| t.chars().count()).max().unwrap_or(0)
}

pub fn ok(what: &str, detail: impl Display) {
    println!("  {} {what}{}", paint(GOOD.bold(), "✓"), told(DIM, detail));
}

/// " detail", painted, or nothing for an empty detail.
pub fn after(style: Style, detail: impl Display) -> String {
    let d = detail.to_string();
    if d.is_empty() { d } else { format!(" {}", paint(style, d)) }
}

/// [`after`], parted by a tab for the window, which shows the two on lines of their own.
fn told(style: Style, detail: impl Display) -> String {
    let said = after(style, detail);
    if for_window() { said.replacen(' ', "\t", 1) } else { said }
}

fn for_window() -> bool {
    std::env::var_os("PLUGOVER_FIXES").is_some()
}

pub fn warn(what: &str, detail: impl Display, hint: Option<&str>) {
    WARNINGS.fetch_add(1, Ordering::Relaxed);
    let detail = detail.to_string();
    let said: Vec<&str> = [what, &detail, hint.unwrap_or_default()].into_iter().filter(|t| !t.is_empty()).collect();
    WARNED.lock().unwrap().push(anstream::adapter::strip_str(&said.join(". ")).to_string());
    println!("  {} {what}{}", paint(WARN.bold(), "!"), told(WARN, detail));
    hint_line(hint);
}

pub fn fail(what: &str, detail: impl Display, hint: Option<&str>) {
    println!("  {} {what}{}", paint(BAD.bold(), "✗"), told(BAD, detail));
    hint_line(hint);
}

/// Tells the window that it can put right what the line before says (`setup::fix`). Nobody else
/// sees it.
pub fn fixable(what: &str) {
    if for_window() {
        println!("    ⇒ {what}");
    }
}

fn hint_line(hint: Option<&str>) {
    if let Some(h) = hint {
        println!("    {} {h}", paint(DIM, "→"));
    }
}

/// A command, styled like the ones in clap's help.
pub fn cmd(c: &str) -> String {
    paint(ACCENT, c)
}
