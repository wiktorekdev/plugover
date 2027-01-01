//! Plugging a relay's device into this machine. Linux hands the authenticated socket straight to
//! the kernel's vhci_hcd. On Windows the usbip-win2 driver insists on opening the connection
//! itself, so it connects to a loopback proxy that does Plugover's handshake with the relay and
//! then only copies bytes. Bluetooth devices come as HID: Linux recreates them through uhid, and on
//! Windows the proxy answers the driver as a USB device made of them.

use crate::{catalog::Risk, state::PairedRelay};
use anyhow::Result;
use std::path::Path;

pub struct Attachment {
    /// Virtual hub port, as the OS numbers it; 0 for a Bluetooth device on Linux.
    pub port: u32,
    /// What vhci_hcd knows the device by (`ExportedDevice::devid`), to tell it from whatever
    /// takes the port after it.
    #[cfg(target_os = "linux")]
    pub devid: u32,
    /// A Bluetooth device, recreated through uhid instead of USB/IP, or one on the cable.
    #[cfg(target_os = "linux")]
    pub hid: Option<crate::hid::Link>,
    /// What its battery and force feedback were when last read.
    #[cfg(windows)]
    pub watch: crate::winhid::Watch,
    #[cfg(windows)]
    pub controls: crate::winpad::Controls,
    #[cfg(windows)]
    alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use crate::{host, net, proto, sysfs, tls, usbip};
    use anyhow::ensure;
    use std::{io::Write, os::fd::AsRawFd, thread};

    pub fn attach(sys: &Path, relay: &PairedRelay, busid: &str, vid: Option<u16>, risk: Option<Risk>) -> Result<Attachment> {
        let (id, key) = host::credentials(relay)?;
        let mut s = host::connect(&relay.address)?;
        ensure!(proto::valid_busid(busid), "{busid:?} is not a busid");
        let session = proto::open(&mut s, proto::DATA, &id, &key)?;
        let mut msg = session.sign(busid).to_vec();
        msg.extend(usbip::import_request(busid));
        s.write_all(&msg)?;
        // The relay's reply is the first encrypted record; one that arrives before this waits.
        if net::encrypt(&s, &session, false)? {
            let dev = usbip::read_import_reply(&mut s)?;
            same_device(&dev, busid, vid)?;
            net::tune(&s)?;
            // The kernel keeps its own reference; dropping our handle afterwards is fine.
            let port = sysfs::vhci_attach(sys, s.as_raw_fd(), dev.devid(), dev.speed)?;
            return Ok(Attachment { port, devid: dev.devid(), hid: None });
        }
        // This kernel cannot encrypt, so it gets one end of a local socket and Plugover encrypts
        // between the other end and the relay.
        let (mut r, w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, false);
        let dev = usbip::read_import_reply(&mut r)?;
        same_device(&dev, busid, vid)?;
        net::tune(&s)?;
        let mut port = 0;
        let ours = net::hand_over(|fd| sysfs::vhci_attach(sys, fd, dev.devid(), dev.speed).map(|p| port = p))?;
        // Ends when either side hangs up; the kernel then frees the port, which `alive` sees.
        thread::spawn(move || ours.pump(s, r, w, risk.is_none()));
        Ok(Attachment { port, devid: dev.devid(), hid: None })
    }

    pub fn alive(sys: &Path, a: &Attachment) -> bool {
        sysfs::vhci_holds(sys, a.port, a.devid)
    }

    pub fn detach(sys: &Path, a: &Attachment) -> Result<()> {
        Ok(sysfs::vhci_detach(sys, a.port, a.devid)?)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{hid, host, net, proto, tls, usbhid, usbip};
    use anyhow::{Context, bail, ensure};
    use std::{
        env, io,
        net::{TcpListener, TcpStream},
        os::windows::process::CommandExt,
        path::PathBuf,
        process::Command,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// usbip-win2's command-line tool.
    pub fn usbip_exe() -> PathBuf {
        if let Some(p) = env::var_os("PLUGOVER_USBIP") {
            return p.into();
        }
        let base = env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| r"C:\Program Files".into());
        base.join("USBip").join("usbip.exe")
    }

    fn usbip(args: &[&str]) -> Result<String> {
        let exe = usbip_exe();
        let out = Command::new(&exe)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .with_context(|| format!("running {} (is usbip-win2 installed?)", exe.display()))?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            bail!("usbip {}: {}", args.join(" "), text.trim());
        }
        Ok(text)
    }

    /// Serves the driver's connection: Plugover's handshake upstream, then a byte pipe that
    /// encrypts towards the relay.
    fn proxy(mut driver: TcpStream, relay: &PairedRelay, busid: &str, vid: Option<u16>, pid: Option<u16>, input: bool) -> Result<()> {
        driver.set_read_timeout(Some(net::HANDSHAKE_TIMEOUT))?;
        let asked = usbip::read_import_request(&mut driver)?;
        ensure!(asked == busid, "the driver asked for {asked} instead of {busid}");
        let (id, key) = host::credentials(relay)?;
        let mut up = host::connect(&relay.address)?;
        ensure!(proto::valid_busid(busid), "{busid:?} is not a busid");
        let session = proto::open(&mut up, proto::DATA, &id, &key)?;
        let mut msg = session.sign(busid).to_vec();
        msg.extend(usbip::import_request(busid));
        io::Write::write_all(&mut up, &msg)?;
        net::tune(&up)?;
        net::tune(&driver)?;
        // The relay's answer goes to the driver only once it is the device that was asked for.
        let mut answer = |mut from_relay: &mut dyn io::Read| -> Result<()> {
            let dev = usbip::read_import_reply(&mut from_relay);
            let dev = dev.map_err(anyhow::Error::from).and_then(|d| {
                same_device(&d, busid, vid)?;
                ensure!(pid.is_none_or(|p| p == d.pid), "the device at {busid} changed");
                Ok(d)
            });
            usbip::write_import_reply(&mut driver, dev.as_ref().ok())?;
            dev.map(drop)
        };
        let (mut r, w) = tls::wrap(up.try_clone()?, up.try_clone()?, &session, false);
        answer(&mut r)?;
        net::pump(usbip::Driver::new(driver), up, r, w, input)?;
        Ok(())
    }

    pub fn attach(_sys: &Path, relay: &PairedRelay, busid: &str, vid: Option<u16>, risk: Option<Risk>) -> Result<Attachment> {
        attach_checked(relay, busid, vid, None, risk)
    }

    pub fn attach_checked(relay: &PairedRelay, busid: &str, vid: Option<u16>, pid: Option<u16>, risk: Option<Risk>) -> Result<Attachment> {
        let (relay2, busid2) = (relay.clone(), busid.to_string());
        if hid::is_bluetooth(busid) {
            let lent = hid::borrow(relay, busid)?;
            ensure!(pid.is_none_or(|p| p == lent.info.pid && vid == Some(lent.info.vid)), "the device at {busid} changed");
            return plug_in(relay, busid, risk, move |mut driver| {
                driver.set_read_timeout(Some(net::HANDSHAKE_TIMEOUT))?;
                let asked = usbip::read_import_request(&mut driver)?;
                ensure!(asked == busid2, "the driver asked for {asked} instead of {busid2}");
                net::tune(&driver)?;
                Ok(usbhid::serve(&busid2, driver, &lent.info, lent.from_relay, lent.to_relay, lent.stream)?)
            });
        }
        plug_in(relay, busid, risk, move |driver| proxy(driver, &relay2, &busid2, vid, pid, risk.is_none()))
    }

    /// Has the driver plug in `busid` and `serve` its connection.
    fn plug_in(relay: &PairedRelay, busid: &str, risk: Option<Risk>, serve: impl FnOnce(TcpStream) -> Result<()> + Send + 'static) -> Result<Attachment> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let local = listener.local_addr()?.port().to_string();
        let alive = Arc::new(AtomicBool::new(true));
        let (name, busid2, alive2) = (relay.name.clone(), busid.to_string(), alive.clone());
        let (failed, why) = std::sync::mpsc::channel();
        thread::spawn(move || {
            // `--once` means the driver connects a single time; the listener goes with this thread.
            if let Ok((driver, _)) = listener.accept()
                && alive2.load(Ordering::SeqCst)
                && let Err(e) = serve(driver)
            {
                eprintln!("{busid2} from {name}: {e:#}");
                let _ = failed.send(e);
            }
            alive2.store(false, Ordering::SeqCst);
        });
        let out = usbip(&[
            "--tcp-port",
            &local,
            "attach",
            "-r",
            "127.0.0.1",
            "-b",
            busid,
            "--terse",
            "--once",
            "--receive-mode",
            // Measured through the driver: drives are 9 % faster without the copy, where the network
            // lets them, and small devices answer more evenly with it.
            if risk.is_some() { "zero-copy" } else { "low-latency" },
        ]);
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                // The sender's own words say more than the driver's, if it came to asking the sender.
                let why = why.recv_timeout(Duration::from_secs(1)).unwrap_or(e);
                // Unblock the proxy thread, which still waits in accept() if it did not.
                alive.store(false, Ordering::SeqCst);
                let _ = TcpStream::connect_timeout(&format!("127.0.0.1:{local}").parse()?, Duration::from_secs(1));
                return Err(why);
            }
        };
        let port = out
            .lines()
            .rev()
            .find_map(|l| l.trim().parse().ok())
            .with_context(|| format!("usbip attach printed no port: {}", out.trim()))?;
        Ok(Attachment { port, watch: Default::default(), controls: Default::default(), alive })
    }

    pub fn alive(_sys: &Path, a: &Attachment) -> bool {
        a.alive.load(Ordering::SeqCst)
    }

    pub fn detach(_sys: &Path, a: &Attachment) -> Result<()> {
        usbip(&["detach", "-p", &a.port.to_string()]).map(|_| ())
    }
}

/// The relay's answer is for the device asked for: the same busid and, when `vid` says which
/// maker's device was there when it was chosen, still that maker's. Another device may have been
/// plugged into the port since; a wheel switching modes keeps its maker.
pub(crate) fn same_device(dev: &crate::usbip::ExportedDevice, busid: &str, vid: Option<u16>) -> Result<()> {
    anyhow::ensure!(dev.busid == busid, "the sender answered for {} instead of {busid}", dev.busid);
    anyhow::ensure!(
        vid.is_none_or(|v| v == dev.vid),
        "another device ({:04x}:{:04x}) is at {busid} on the sender now",
        dev.vid,
        dev.pid
    );
    Ok(())
}

#[cfg(windows)]
pub fn restore(relay: &PairedRelay, busid: &str, (vid, pid): (u16, u16), risk: Option<Risk>) -> Result<Attachment> {
    imp::attach_checked(relay, busid, Some(vid), Some(pid), risk)
}

/// The vendor half of a `vendor:product` id.
pub fn vendor(id: &str) -> Option<u16> {
    u16::from_str_radix(id.get(..4)?, 16).ok()
}

/// Plugs the relay's device at `busid` in here: on Linux USB/IP for USB devices and uhid for
/// Bluetooth ones.
/// `vid` is the maker of the device chosen, when known (see `same_device`). `risk` tells drives and
/// network adapters, which move a lot of data, from the rest.
pub fn attach(sys: &Path, relay: &PairedRelay, busid: &str, vid: Option<u16>, risk: Option<Risk>) -> Result<Attachment> {
    #[cfg(target_os = "linux")]
    if crate::cable::on() {
        return Ok(Attachment { port: 0, devid: 0, hid: Some(crate::cable::attach(relay, busid, vid)?) });
    }
    #[cfg(target_os = "linux")]
    if crate::hid::is_bluetooth(busid) {
        return Ok(Attachment { port: 0, devid: 0, hid: Some(crate::hid::attach(relay, busid)?) });
    }
    imp::attach(sys, relay, busid, vid, risk)
}

pub fn alive(sys: &Path, a: &Attachment) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(h) = &a.hid {
        return h.alive();
    }
    imp::alive(sys, a)
}

pub fn detach(sys: &Path, a: &Attachment) -> Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(h) = &a.hid {
        h.close();
        return Ok(());
    }
    imp::detach(sys, a)
}
#[cfg(windows)]
pub use imp::usbip_exe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_device_that_was_chosen_is_plugged_in() {
        let dev = |vid: u16, pid: u16| crate::usbip::ExportedDevice {
            path: String::new(),
            busid: "1-2".into(),
            busnum: 1,
            devnum: 5,
            speed: 2,
            vid,
            pid,
            bcd_device: 0,
            class: 0,
            subclass: 0,
            protocol: 0,
            config_value: 1,
            num_configs: 1,
            num_interfaces: 1,
        };
        assert_eq!(vendor("046d:c24f"), Some(0x046d));
        assert_eq!(vendor(""), None);
        assert!(same_device(&dev(0x046d, 0xc24f), "1-2", vendor("046d:c294")).is_ok(), "a wheel in another mode");
        assert!(same_device(&dev(0x046d, 0xc24f), "1-2", None).is_ok());
        let err = same_device(&dev(0x045e, 0x028e), "1-2", vendor("046d:c24f")).unwrap_err();
        assert!(err.to_string().contains("045e:028e"), "{err}");
        assert!(same_device(&dev(0x046d, 0xc24f), "1-3", None).is_err());
    }
}
