//! What an automation asks of the computer itself: the time, and running a script.

#[cfg(target_os = "linux")]
#[path = "computer/linux.rs"]
mod os;
#[cfg(windows)]
#[path = "computer/windows.rs"]
mod os;

pub use os::{script, today};
#[cfg(windows)]
pub use os::{open, wide};

/// How a script ended.
pub struct Ended {
    pub good: bool,
    /// What it said about a failure.
    pub said: String,
}
