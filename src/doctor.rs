//! `plugover doctor`: checks whatever role this machine has and says what to fix.

#[cfg(not(windows))]
use crate::SYS;
use crate::{
    api::{RelayStatus, Status},
    hostd, proto,
    state::{self, PairingWindow, RelayState},
    term::{BAD, BOLD, DIM, GOOD, cmd, fail, fixable, ok, paint, warn},
};
use anstream::println;
use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

/// Returns false if something is broken.
pub fn run(endpoint: &Path, host_config: &Path, relay_state: &Path) -> bool {
    println!(
        "{} {}",
        paint(crate::term::brand().bold(), "◆ plugover"),
        paint(DIM, format!("{} · {}", proto::VERSION, state::hostname()))
    );
    checks(endpoint, host_config, relay_state)
}

/// The checks without the header, for the end of `plugover setup`.
pub fn checks(endpoint: &Path, host_config: &Path, relay_state: &Path) -> bool {
    let (host, relay) = crate::roles_with(endpoint, host_config, relay_state);
    if !host && !relay {
        println!("\nPlugover is not set up here yet. Run {}, which asks whether this computer is the sender or", cmd("plugover setup"));
        println!("the receiver.");
        return false;
    }
    let mut healthy = true;
    if relay {
        println!("\n{}", paint(BOLD, "Sender"));
        healthy &= check_relay(relay_state);
    }
    if host {
        println!("\n{}", paint(BOLD, "Receiver"));
        healthy &= check_host(endpoint);
    }
    println!();
    let warnings = crate::term::WARNINGS.load(std::sync::atomic::Ordering::Relaxed);
    match (healthy, warnings) {
        (true, 0) => println!("{}", paint(GOOD, "Everything looks fine.")),
        (true, _) => println!("{}", paint(DIM, "Nothing is broken; the warnings above are worth a look.")),
        (false, _) => println!("{}", paint(BAD, "Fix the ✗ lines above, then run plugover doctor again.")),
    }
    if warnings > 0 || !healthy {
        println!("{}", paint(DIM, format!("More help: {}troubleshooting.html", crate::DOCS)));
    }
    healthy
}

fn check_relay(state_path: &Path) -> bool {
    let mut healthy = true;
    // Without sudo the state cannot be read; the service runs on the default port anyway.
    let port = state::load::<RelayState>(state_path).ok().and_then(|s| s.port).unwrap_or(proto::DEFAULT_PORT);
    let local = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if TcpStream::connect_timeout(&local, Duration::from_secs(1)).is_ok() {
        ok("Sender service", format!("listening on port {port}"));
    } else {
        healthy = false;
        let hint = if cfg!(windows) { "Get-ScheduledTask 'Plugover relay' (or run the installer again)" } else { "systemctl status plugover-relay" };
        fail("Sender service", format!("not listening on port {port}"), Some(hint));
        fixable("relay");
    }

    #[cfg(windows)]
    if crate::usbipd::exe().exists() {
        ok("usbipd-win", "installed");
    } else {
        healthy = false;
        fail("usbipd-win", "not found", Some("run the installer again"));
        fixable("usbipd");
    }
    #[cfg(not(windows))]
    kernel_tls();
    #[cfg(not(windows))]
    if crate::sysfs::export_available(SYS.as_ref()) {
        ok("usbip-host", "loaded");
    } else {
        healthy = false;
        fail("usbip-host", "kernel module not loaded", Some("sudo modprobe usbip-host"));
        fixable("usbip-host");
    }

    match state::load::<RelayState>(state_path) {
        Ok(st) => {
            let names: Vec<&str> = st.hosts.iter().map(|h| h.name.as_str()).collect();
            if names.is_empty() {
                warn("Paired receivers", "none yet", Some(&format!("{} and type the code on the receiver", cmd(&sudo("plugover code")))));
            } else {
                ok("Paired receivers", names.join(", "));
            }
            match &st.share {
                None if st.unshared.is_empty() => ok("Sharing", "every device except storage and network adapters"),
                None => ok("Sharing", format!("every device except {}, storage and network adapters", st.unshared.join(", "))),
                Some(l) if l.is_empty() => warn("Sharing", "nothing", Some(&format!("{} to share a device", cmd(&sudo("plugover share <id> on"))))),
                Some(l) => ok("Sharing", format!("only {}", l.join(", "))),
            }
        }
        Err(_) => warn("Paired receivers", "cannot read the sender's settings", Some(&format!("{} to see them", cmd(&sudo("plugover doctor"))))),
    }
    if let Ok(w) = state::load::<PairingWindow>(&PairingWindow::path(state_path))
        && w.is_open()
    {
        let left = w.expires.saturating_sub(state::now()).div_ceil(60);
        let open = format!("open for {left} more min, {} tries left", w.attempts);
        if w.anywhere {
            warn("Pairing", format!("{open}, also to receivers on the internet"), Some(&format!("{} closes it to them", cmd(&sudo("plugover code")))));
        } else {
            ok("Pairing", open);
        }
    }
    #[cfg(not(windows))]
    if crate::setup::Opened::read().is_some_and(|o| o.to_all()) {
        warn(
            "Firewall",
            format!("TCP {port} is open to every address"),
            Some(&format!("only pairing keeps others out; a VPN such as Tailscale is safer ({}remote.html)", crate::DOCS)),
        );
    }
    healthy
}

fn check_host(endpoint: &Path) -> bool {
    let mut healthy = true;
    #[cfg(not(windows))]
    if crate::setup::cable() {
        match crate::cable::port() {
            Ok(port) => ok("USB port for the cable", port),
            Err(e) => {
                healthy = false;
                fail("USB port for the cable", "not there", Some(&e.to_string()));
            }
        }
    } else {
        let sys: &Path = SYS.as_ref();
        match crate::sysfs::vhci_free(sys) {
            Ok((usb2, usb3)) => ok("Virtual USB ports", format!("ready, {usb2} for USB 2 and {usb3} for USB 3 free")),
            Err(_) => {
                healthy = false;
                fail("vhci-hcd", "kernel module not loaded", Some("sudo modprobe vhci-hcd"));
                fixable("vhci-hcd");
            }
        }
        kernel_tls();
        if std::fs::OpenOptions::new().write(true).open("/dev/uhid").is_ok() {
            ok("Bluetooth devices", "can be recreated here (/dev/uhid)");
        } else {
            warn("Bluetooth devices", "a sender's Bluetooth devices cannot connect: /dev/uhid is not writable for you", Some(&format!("{} adds a udev rule", cmd("plugover setup --receiver"))));
            fixable("uhid");
        }
        if crate::setup::input_readable() {
            ok("Keyboards and mice", "can go into a stream's own screen (gamescope) while it runs");
        } else {
            warn(
                "Keyboards and mice",
                "stay with the desktop when a stream runs the game on its own screen (gamescope)",
                Some(&format!("{} adds a udev rule", cmd("plugover setup --receiver"))),
            );
            fixable("input");
        }
        if crate::sysfs::vhci_writable(sys) {
            ok("Plugging devices in", "allowed for this user");
        } else {
            healthy = false;
            fail("Plugging devices in", "not allowed for this user", Some(&format!("{} sets it up; then log in again", cmd("plugover setup --receiver"))));
            fixable("plug-in");
        }
        if crate::setup::punktfunk_lacks_plugin() {
            warn("punktfunk", "has no Plugover plugin, so its streams go unseen", Some(&format!("{} adds it", cmd("plugover setup --receiver"))));
            fixable("punktfunk");
        }
    }
    #[cfg(windows)]
    match crate::setup::usbip_version() {
        Some(v) if crate::setup::usbip_postponed() => warn("usbip-win2", format!("{v}, with an update waiting"), Some("restart Windows to finish it")),
        Some(v) if crate::setup::usbip_outdated(&v) => warn("usbip-win2", format!("{v}, an older driver than this Plugover expects"), Some(&format!("{} updates it", cmd("plugover setup --receiver")))),
        Some(v) => ok("usbip-win2", v),
        None => {
            healthy = false;
            fail("usbip-win2", "not found", Some("run the installer again"));
            fixable("usbip");
        }
    }

    let status: Status = match hostd::ask(endpoint, &hostd::Request::Status) {
        Ok(v) => v,
        Err(e) => {
            let hint = if cfg!(windows) { "Get-ScheduledTask 'Plugover host' (or run the installer again)" } else { "systemctl --user status plugover-host" };
            // Then the error says what to do.
            fail("Receiver daemon", format!("{e:#}"), (!crate::hidden(endpoint)).then_some(hint));
            return false;
        }
    };
    let daemon = (!status.version.is_empty()).then_some(status.version.as_str());
    if let Some(v) = &status.update {
        warn("Plugover", format!("{v} is out, this receiver runs {}", proto::VERSION), Some(&format!("{} here and on the sender", cmd("plugover update"))));
    }
    if daemon == Some(proto::VERSION) {
        let stream = match status.sessions.as_slice() {
            [] if status.session => "running, a stream is on".to_string(),
            [] => "running, no stream".to_string(),
            from => format!("running, a stream is on ({})", from.join(", ")),
        };
        ok("Receiver daemon", stream);
    } else {
        let hint = if cfg!(windows) {
            "run the installer again to update it (or restart the 'Plugover host' scheduled task)"
        } else {
            "run the installer again to update it (or systemctl --user restart plugover-host)"
        };
        warn("Receiver daemon", format!("runs Plugover {}, this command {}", daemon.unwrap_or("an unknown version"), proto::VERSION), Some(hint));
    }
    #[cfg(not(windows))]
    {
        healthy &= vhci_others(SYS.as_ref(), &status.ports);
    }
    for h in crate::sunshine::find() {
        let what = format!("{} streams", h.title());
        match std::fs::read_to_string(&h.config) {
            Ok(conf) if crate::sunshine::hooked(&conf) => ok(&what, format!("followed, through its prep commands ({})", h.config.display())),
            Ok(_) => warn(&what, "not followed: its prep commands do not tell Plugover", Some(&format!("{} adds it", cmd("plugover setup --receiver")))),
            Err(e) => warn(&what, format!("cannot read {}: {e}", h.config.display()), None),
        }
    }
    for mut app in crate::follow::find() {
        let what = format!("{} streams", app.title());
        match app.poll() {
            None => warn(&what, format!("not followed: cannot read {}", app.path.display()), None),
            Some(_) => ok(&what, format!("followed, through its log ({}); experimental", app.path.display())),
        }
    }
    if status.relays.is_empty() {
        warn("Senders", "none paired", Some(&format!("{}, or Add sender in Plugover", cmd("plugover pair"))));
    }
    for r in &status.relays {
        healthy &= check_paired(r, daemon);
    }
    healthy
}

/// The vhci ports other programs hold (punktfunk's virtual pads, usbip, another USB/IP client),
/// given those of the host daemon's own devices. False when they leave Plugover no port.
#[cfg(not(windows))]
fn vhci_others(sys: &Path, ours: &[u32]) -> bool {
    // vhci-hcd's own line above already says when it cannot be read.
    let (Ok(used), Ok((usb2, usb3))) = (crate::sysfs::vhci_in_use(sys), crate::sysfs::vhci_free(sys)) else { return true };
    let mut names = std::collections::BTreeMap::<String, usize>::new();
    for (_, name) in used.into_iter().filter(|(p, _)| !ours.contains(p)) {
        *names.entry(name.unwrap_or_else(|| "a device still connecting".into())).or_default() += 1;
    }
    if names.is_empty() {
        return true;
    }
    let held = names.into_iter().map(|(n, c)| if c > 1 { format!("{n} ×{c}") } else { n }).collect::<Vec<_>>().join(", ");
    if usb2 == 0 || usb3 == 0 {
        let full = if usb2 == 0 { "USB 2" } else { "USB 3" };
        fail(
            "Virtual USB ports",
            format!("every {full} port is in use, some by other programs: {held}"),
            Some("unplug those in the program that plugged them in, or give vhci-hcd more ports (vhci_hcd.num_controllers=2)"),
        );
        return false;
    }
    ok("Virtual USB ports", format!("other programs hold some: {held}"));
    true
}

fn check_paired(r: &RelayStatus, ours: Option<&str>) -> bool {
    let name = format!("Sender {}", r.name);
    if !r.online {
        let said = r.trouble.map(|t| t.says());
        let why = said.map_or_else(|| r.error.as_deref().unwrap_or("no answer yet"), |(what, _)| what);
        let hint = if r.pairing_required {
            format!("{} on the sender, then {} here", cmd(&sudo("plugover code")), cmd("plugover pair"))
        } else if r.hung_up {
            format!("{} on {}, or click Update in the window here", cmd("plugover update"), r.name)
        } else if let Some((_, how)) = said {
            how.to_string()
        } else {
            let port = crate::host::split(&r.address).1;
            format!("check that it runs ({} on it) and that TCP {port} is open to this machine", cmd("plugover doctor"))
        };
        fail(&name, format!("offline at {}: {why}", r.address), Some(&hint));
        return false;
    }
    let at = match r.latency {
        Some(l) => format!("online at {}, {:.1} ms", r.address, l.average),
        None => format!("online at {}", r.address),
    };
    match (r.version.as_deref(), ours) {
        (Some(theirs), Some(ours)) if theirs != ours => warn(
            &name,
            format!("{at}, but runs Plugover {theirs} and this receiver {ours}"),
            Some(&if crate::setup::newer(theirs, ours) {
                format!("{} here", cmd("plugover update"))
            } else {
                format!("{} on {}", cmd("plugover update"), r.name)
            }),
        ),
        _ => ok(&name, at),
    }
    if let Some(l) = r.latency.filter(|l| !l.good()) {
        warn(
            "Network",
            format!("{:.1} ms on average, varying by {:.1} ms", l.average, l.jitter),
            Some("force feedback needs a steady link; connect both computers by cable"),
        );
    }
    let mut healthy = true;
    for d in r.devices.iter().filter(|d| d.history.drops > 0) {
        warn(&d.info.identity.title, format!("dropped out {} since the receiver daemon started", times(d.history.drops)), Some("usually the network; see the latency above"));
    }
    for d in r.devices.iter() {
        if let Some(ff) = &d.no_force_feedback {
            warn(&d.info.identity.title, "no force feedback on this computer", Some(&ff.advice));
        }
    }
    for d in r.devices.iter().filter(|d| d.error.is_some()) {
        healthy = false;
        fail(&d.info.identity.title, format!("could not connect: {}", d.error.as_deref().unwrap_or_default()), None);
    }
    let waiting: Vec<&str> = r.missing.iter().map(|m| m.title.as_str()).collect();
    if !waiting.is_empty() {
        warn("Auto-connect", format!("not plugged into the sender: {}", waiting.join(", ")), None);
    }
    healthy
}

/// Where USB traffic gets encrypted; either way it is, the kernel is only quicker.
#[cfg(not(windows))]
fn kernel_tls() {
    if crate::net::kernel_encrypts() {
        ok("Encryption", "in the kernel");
    } else {
        warn("Encryption", "by Plugover, as the kernel's tls module is not loaded", Some("sudo modprobe tls, for a little less delay"));
        fixable("tls");
    }
}

fn times(n: u32) -> String {
    if n == 1 { "once".into() } else { format!("{n} times") }
}

fn sudo(c: &str) -> String {
    if cfg!(windows) { c.to_string() } else { format!("sudo {c}") }
}
