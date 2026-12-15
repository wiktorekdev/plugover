//! An optional desktop client. No display server is required by either service.
use crate::{
    api, endpoint,
    hostd::{self, Request},
};
use anyhow::Result;
use trayicon::{MenuBuilder, TrayIconBuilder};

#[derive(Clone, PartialEq)]
enum Action {
    Open,
    Return,
    Quit,
}

fn return_devices() -> Result<()> {
    let path = endpoint();
    let status = hostd::ask::<api::Status>(&path, &Request::Status)?;
    for r in status.relays {
        for d in r.devices {
            if matches!(d.state, api::DeviceState::Here) {
                let req = Request::Detach {
                    relay: Some(r.id.clone()),
                    busid: d.info.busid,
                };
                if let Err(e) = hostd::call(&path, &req) {
                    eprintln!("{e:#}");
                }
            }
        }
    }
    Ok(())
}

pub fn run() -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let menu = MenuBuilder::new()
        .item("Open Plugover", Action::Open)
        .item("Return connected devices", Action::Return)
        .separator()
        .item("Quit tray", Action::Quit);
    let _tray = TrayIconBuilder::new()
        .sender(move |event: &Action| {
            let _ = tx.send(event.clone());
        })
        .tooltip("Plugover")
        .icon_from_buffer(include_bytes!("../data/plugover.ico"))
        .on_click(Action::Open)
        .menu(menu)
        .build()
        .map_err(|e| anyhow::anyhow!("Could not start tray: {e:?}"))?;
    loop {
        #[cfg(windows)]
        let action = {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, GetMessageW, MSG, TranslateMessage,
            };
            // The thread that owns the tray window must also dispatch its messages.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let Ok(a) = rx.try_recv() else { continue };
            a
        };
        #[cfg(not(windows))]
        let action = rx.recv()?;
        match action {
            Action::Open => {
                let exe = std::env::current_exe()?;
                std::thread::spawn(move || {
                    if let Err(e) = std::process::Command::new(exe).arg("ui").status() {
                        eprintln!("{e}");
                    }
                });
            }
            Action::Return => {
                std::thread::spawn(|| {
                    if let Err(e) = return_devices() {
                        eprintln!("{e:#}");
                    }
                });
            }
            Action::Quit => break,
        }
    }
    Ok(())
}
