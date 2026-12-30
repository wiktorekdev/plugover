//! What an automation asks of the computer itself: how loud it is, locking it, running a script.

#[cfg(target_os = "linux")]
#[path = "computer/linux.rs"]
mod os;
#[cfg(windows)]
#[path = "computer/windows.rs"]
mod os;

pub use os::{just_signed_in, outputs, power, script, set_output, set_volume, today, uptime, volume};
#[cfg(windows)]
pub use os::{open, wide};

/// How loud the default speakers are.
pub struct Volume {
    /// From 0 to 1. None leaves it as it is.
    pub level: Option<f32>,
    pub muted: bool,
}

/// Speakers, headphones or a screen that sound can go to.
#[derive(Debug, Clone)]
pub struct Output {
    /// Stays the same when it is unplugged and comes back.
    pub id: String,
    pub name: String,
    /// It is the default one.
    pub now: bool,
}

/// How a script ended.
pub struct Ended {
    pub good: bool,
    /// What it said about a failure.
    pub said: String,
}
