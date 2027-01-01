//! What Plugover for Android is made of: the relay, the screens and what talks to Android. The other
//! systems have the program in main.rs, with nothing here.
#![cfg(target_os = "android")]
// The host's half of the shared modules is not used here.
#![allow(dead_code)]

pub mod android;
pub mod app;
mod auth;
mod bluetooth;
mod catalog;
mod discovery;
mod hid;
mod host;
mod icons;
mod look;
mod net;
mod pictures;
mod proto;
mod relay;
mod release;
mod state;
mod sysfs;
mod tls;
mod usbfs;
mod usbip;
mod usbipd;
