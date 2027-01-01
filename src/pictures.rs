//! The pictures of devices and computers: one solid shape, with the accent on the part you hold or
//! move. Those that are not here are in `icons`.

use crate::{catalog::Kind, icons};
use rune::Icon;

/// The two versions of a drawing. Its colours are the shape, what is cut out of it, and the accent.
macro_rules! drawing {
    ($dark:ident $light:ident $name:literal |$ink:ident $cut:ident $hot:ident| $($part:tt)+) => {
        static $dark: Icon = { macro_rules! $ink { () => { "#f4f3fc" } } macro_rules! $cut { () => { "#191a22" } } macro_rules! $hot { () => { "#b59aff" } } Icon::svg(concat!($name, "-dark"), svg!($($part)+)) };
        static $light: Icon = { macro_rules! $ink { () => { "#191c2b" } } macro_rules! $cut { () => { "#ffffff" } } macro_rules! $hot { () => { "#633bce" } } Icon::svg(concat!($name, "-light"), svg!($($part)+)) };
    };
}
macro_rules! svg {
    ($($part:expr),+) => { concat!(r#"<svg viewBox="0 0 48 48" fill="none" stroke-linejoin="round" stroke-linecap="round">"#, $($part),+, "</svg>") };
}

drawing!(COMPUTER_DARK COMPUTER_LIGHT "computer" |ink cut hot|
    r#"<rect x="3" y="6" width="42" height="28" rx="5" fill=""#, ink!(), r#""/><rect x="8" y="11" width="32" height="18" rx="1.5" fill=""#, cut!(),
    r#""/><path d="M20 34h8l1.5 6h-11z" fill=""#, ink!(), r#""/><path d="M14 41.5h20" stroke=""#, ink!(), r#"" stroke-width="3.5"/><path d="M13 24.5h9" stroke=""#, hot!(), r#"" stroke-width="3.5"/>"#);
drawing!(DRIVE_DARK DRIVE_LIGHT "drive" |ink cut hot|
    r#"<g transform="rotate(45 24 24)"><rect x="16.5" y="1" width="15" height="13" rx="2" fill=""#, hot!(), r#""/><path d="M21.5 6v3M26.5 6v3" stroke=""#, cut!(),
    r#"" stroke-width="2.5"/><rect x="13" y="13" width="22" height="33" rx="5" fill=""#, ink!(), r#""/><circle cx="24" cy="39" r="2.5" fill=""#, cut!(), r#""/></g>"#);
drawing!(PLUG_DARK PLUG_LIGHT "plug" |ink cut hot|
    r#"<path d="M24 33v4a7 7 0 0 0 7 7h9" stroke=""#, ink!(), r#"" stroke-width="4"/><rect x="15" y="3" width="18" height="13" rx="2" fill=""#, hot!(), r#""/><path d="M21 8v3M27 8v3" stroke=""#, cut!(),
    r#"" stroke-width="2.5"/><path d="M11 15h26v11a8 8 0 0 1-8 8H19a8 8 0 0 1-8-8z" fill=""#, ink!(), r#""/>"#);
drawing!(CAMERA_DARK CAMERA_LIGHT "camera" |ink cut hot|
    r#"<path d="M24 34v6M13 43h22" stroke=""#, ink!(), r#"" stroke-width="4"/><circle cx="24" cy="20" r="16.5" fill=""#, ink!(), r#""/><circle cx="24" cy="20" r="9" fill=""#, cut!(), r#""/><circle cx="24" cy="20" r="5" fill=""#, hot!(), r#""/>"#);
drawing!(STICK_DARK STICK_LIGHT "stick" |ink cut hot|
    r#"<path d="M24 34V16" stroke=""#, ink!(), r#"" stroke-width="5"/><circle cx="24" cy="11" r="8" fill=""#, hot!(), r#""/><path d="M8 33h32a4 4 0 0 1 4 4v3a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4v-3a4 4 0 0 1 4-4z" fill=""#, ink!(),
    r#""/><circle cx="35" cy="38.5" r="2" fill=""#, cut!(), r#""/>"#);
drawing!(SHIFTER_DARK SHIFTER_LIGHT "shifter" |ink cut hot|
    r#"<rect x="4" y="22" width="40" height="23" rx="5" fill=""#, ink!(), r#""/><path d="M14 28v11M24 28v11M34 28v11M14 33.5h20" stroke=""#, cut!(), r#"" stroke-width="2.5"/><path d="M24 33V15" stroke=""#, ink!(),
    r#"" stroke-width="4"/><circle cx="24" cy="10" r="7.5" fill=""#, hot!(), r#""/>"#);
drawing!(RADIO_DARK RADIO_LIGHT "radio" |ink cut hot|
    r#"<rect x="9" y="3" width="30" height="42" rx="15" fill=""#, ink!(), r#""/><path d="m17 17 14 14-7 7V10l7 7-14 14" stroke=""#, hot!(), r#"" stroke-width="3"/><path d="M0 0" stroke=""#, cut!(), r#""/>"#);

pub fn computer(dark: bool) -> &'static Icon {
    if dark { &COMPUTER_DARK } else { &COMPUTER_LIGHT }
}

pub fn plug(dark: bool) -> &'static Icon {
    if dark { &PLUG_DARK } else { &PLUG_LIGHT }
}

/// The picture of a kind of device. A drive is one of no kind.
pub fn device(kind: Kind, drive: bool, dark: bool) -> &'static Icon {
    let (on_dark, on_light) = match kind {
        Kind::Other if drive => (&DRIVE_DARK, &DRIVE_LIGHT),
        Kind::Other => return plug(dark),
        Kind::Camera => (&CAMERA_DARK, &CAMERA_LIGHT),
        Kind::Joystick => (&STICK_DARK, &STICK_LIGHT),
        Kind::Shifter => (&SHIFTER_DARK, &SHIFTER_LIGHT),
        Kind::Bluetooth => (&RADIO_DARK, &RADIO_LIGHT),
        Kind::Wheel => (&icons::WHEEL_DARK, &icons::WHEEL_LIGHT),
        Kind::Pedals => (&icons::PEDALS_DARK, &icons::PEDALS_LIGHT),
        Kind::Gamepad => (&icons::PAD_DARK, &icons::PAD_LIGHT),
        Kind::Audio => (&icons::AUDIO_DARK, &icons::AUDIO_LIGHT),
        Kind::Keyboard => (&icons::KEYS_DARK, &icons::KEYS_LIGHT),
        Kind::Mouse => (&icons::MICE_DARK, &icons::MICE_LIGHT),
    };
    if dark { on_dark } else { on_light }
}
