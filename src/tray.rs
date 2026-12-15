//! The icon in the notification area: what Plugover is doing, and the way to open it, return the
//! devices and quit. It belongs to the host daemon's own process, so while the icon is there
//! Plugover runs. Without a desktop the daemon runs just the same.

use crate::{hostd::Daemon, setup};
use anyhow::Result;
use std::{sync::{Arc, mpsc}, thread, time::Duration};
use trayicon::{MenuBuilder, MenuItem, TrayIcon, TrayIconBuilder};

/// How often the menu catches up with the devices, and a panel that came late or restarted is
/// noticed.
const TICK: Duration = Duration::from_secs(2);

#[derive(Clone, PartialEq, Debug)]
enum Action {
    Nothing,
    Open,
    Return,
    Autostart,
    Quit,
}

pub fn start(d: Arc<Daemon>) {
    thread::spawn(move || {
        if let Err(e) = run(&d) {
            eprintln!("no icon in the notification area: {e:#}");
        }
    });
}

fn summary(connected: usize, streaming: bool) -> String {
    let devices = match connected {
        0 => "No devices connected".into(),
        1 => "1 device connected".into(),
        n => format!("{n} devices connected"),
    };
    if streaming { format!("{devices} · Streaming") } else { devices }
}

fn menu(d: &Daemon) -> MenuBuilder<Action> {
    let (connected, streaming) = d.summary();
    let line = |name: &str, disabled, id| MenuItem::Item { name: name.into(), disabled, id, icon: None };
    let menu = MenuBuilder::new()
        .with(line(&summary(connected, streaming), true, Action::Nothing))
        .separator()
        .item("Open Plugover", Action::Open)
        .with(line("Return all devices", connected == 0, Action::Return));
    match setup::autostart() {
        Some(on) => menu.checkable("Start at login", on, Action::Autostart),
        None => menu,
    }
    .separator()
    .item("Quit Plugover", Action::Quit)
}

fn icon(d: &Daemon, tx: mpsc::Sender<Action>) -> Result<TrayIcon<Action>> {
    TrayIconBuilder::new()
        .sender(move |event: &Action| drop(tx.send(event.clone())))
        .title("Plugover")
        .tooltip("Plugover")
        .icon_from_buffer(include_bytes!("../data/plugover.ico"))
        .on_click(Action::Open)
        .menu(menu(d))
        .build()
        .map_err(|e| anyhow::anyhow!("{e:?}"))
}

fn act(d: &Arc<Daemon>, action: Action) {
    let d = d.clone();
    // Returning devices waits for the kernel; the menu must not.
    thread::spawn(move || {
        let done = match action {
            Action::Nothing => Ok(()),
            Action::Open => setup::open_window(),
            Action::Return => d.return_all(),
            Action::Autostart => setup::set_autostart(setup::autostart() != Some(true)),
            Action::Quit => d.quit(),
        };
        if let Err(e) = done {
            eprintln!("{e:#}");
        }
    });
}

#[cfg(target_os = "linux")]
fn run(d: &Arc<Daemon>) -> Result<()> {
    const PANEL: &str = "org.kde.StatusNotifierWatcher";
    let (tx, rx) = mpsc::channel();
    let mut bus = None;
    let mut shown: Option<TrayIcon<Action>> = None;
    let mut registered = None;
    loop {
        // The daemon often starts before the desktop, and a panel may restart: the icon goes to
        // whichever panel is there now.
        if bus.is_none() {
            bus = zbus::block_on(zbus::Connection::session()).ok();
        }
        let panel = bus.as_ref().and_then(|bus| {
            let reply = zbus::block_on(bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetNameOwner", &PANEL)).ok()?;
            reply.body().deserialize::<String>().ok()
        });
        if panel.is_some() && panel != registered {
            match &shown {
                None => shown = Some(icon(d, tx.clone())?),
                Some(_) => {
                    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
                    if let Some(bus) = &bus {
                        let _ = zbus::block_on(bus.call_method(Some(PANEL), "/StatusNotifierWatcher", Some(PANEL), "RegisterStatusNotifierItem", &name));
                    }
                }
            }
        }
        registered = panel;
        if let Some(icon) = &mut shown {
            let _ = icon.set_menu(&menu(d));
            let (connected, streaming) = d.summary();
            let _ = icon.set_tooltip(&format!("Plugover · {}", summary(connected, streaming)));
        }
        if let Ok(action) = rx.recv_timeout(TICK) {
            act(d, action);
        }
    }
}

#[cfg(windows)]
fn run(d: &Arc<Daemon>) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
    };
    let (tx, rx) = mpsc::channel();
    let mut shown = icon(d, tx)?;
    loop {
        // SAFETY: plain message loop calls with a message this frame owns. The thread that owns
        // the icon's hidden window must also dispatch its messages.
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, TICK.as_millis() as u32, QS_ALLINPUT);
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        rx.try_iter().for_each(|action| act(d, action));
        let _ = shown.set_menu(&menu(d));
        let (connected, streaming) = d.summary();
        let _ = shown.set_tooltip(&format!("Plugover · {}", summary(connected, streaming)));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_line_says_what_runs() {
        assert_eq!(super::summary(0, false), "No devices connected");
        assert_eq!(super::summary(1, false), "1 device connected");
        assert_eq!(super::summary(2, true), "2 devices connected · Streaming");
    }
}
