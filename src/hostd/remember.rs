//! What is plugged in, written down so a restarted daemon takes it back instead of unplugging it.

use super::*;

/// What is plugged in, for a later run of the daemon (`Daemon::adopt`).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Remembered {
    /// The boot it was written in.
    #[serde(default)]
    pub(super) boot: String,
    #[serde(default)]
    pub(super) kept: Vec<Kept>,
}

#[cfg(windows)]
pub(super) fn boot_id() -> String {
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    // SystemBootEnvironmentInformation starts with this boot's GUID. A clock
    // adjustment can change an estimate made from uptime, even within a boot.
    let mut info = [0u64; 4];
    let mut n = 0;
    // SAFETY: aligned output of the stated size, and a writable length.
    let status = unsafe { NtQuerySystemInformation(90, info.as_mut_ptr().cast(), size_of_val(&info) as u32, &mut n) };
    if status < 0 || n < 16 || info[..2] == [0, 0] {
        return String::new();
    }
    format!("{:016x}{:016x}", info[0], info[1])
}

#[cfg(target_os = "linux")]
pub(super) fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_string()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub(super) relay: String,
    pub(super) busid: String,
    pub(super) port: u32,
    #[serde(default)]
    pub(super) devid: u32,
    pub(super) manual: bool,
    pub(super) always: bool,
    pub(super) id: String,
    pub(super) serial: Option<String>,
    #[serde(default)]
    pub(super) origin: Option<DeviceKey>,
}

impl Daemon {
    /// Where `remember` keeps what is plugged in, next to this daemon's config.
    pub(super) fn remembered_path(&self) -> PathBuf {
        self.config_path.with_extension("plugged.toml")
    }

    /// Notes what is plugged in, for `adopt`. The kernel keeps a device whose connection it holds
    /// (kTLS) when this daemon stops; one Plugover encrypts goes with it.
    pub(super) fn remember(&self) {
        let mut last = self.remembered.lock().unwrap();
        let kept = {
            let (attached, manual, tracks) = (self.attached.lock().unwrap(), self.manual.lock().unwrap(), self.tracks.lock().unwrap());
            let mut kept: Vec<Kept> = attached
                .iter()
                .filter(|(_, a)| {
                    #[cfg(windows)]
                    { let _ = a; true }
                    #[cfg(target_os = "linux")]
                    { a.hid.is_none() }
                })
                .map(|(slot, a)| {
                    let t = tracks.get(slot);
                    Kept {
                        relay: slot.0.clone(),
                        busid: slot.1.clone(),
                        port: a.port,
                        #[cfg(target_os = "linux")]
                        devid: a.devid,
                        #[cfg(windows)]
                        devid: 0,
                        manual: manual.contains(slot),
                        always: t.is_some_and(|t| t.always),
                        id: t.map(|t| t.id.clone()).unwrap_or_default(),
                        serial: t.and_then(|t| t.serial.clone()),
                        origin: t.and_then(|t| t.origin.clone()),
                    }
                })
                .collect();
            #[cfg(windows)]
            if self.quitting.load(Ordering::SeqCst) {
                kept.clear();
            } else {
                kept.extend(self.resuming.lock().unwrap().iter().filter(|k| !attached.contains_key(&(k.relay.clone(), k.busid.clone()))).cloned());
            }
            kept.sort_by(|a, b| (&a.relay, &a.busid).cmp(&(&b.relay, &b.busid)));
            Remembered { boot: boot_id(), kept }
        };
        if last.as_ref() == Some(&kept) {
            return;
        }
        match state::save(&self.remembered_path(), &kept) {
            Ok(()) => *last = Some(kept),
            Err(e) => eprintln!("could not note what is plugged in: {e:#}"),
        }
    }

    /// Takes back what an earlier run of this daemon left plugged in (it restarted, or was
    /// updated), so it can still be unplugged, by hand or when the stream ends.
    pub(super) fn adopt(&self) {
        let Ok(Remembered { boot, kept }) = state::load::<Remembered>(&self.remembered_path()) else { return };
        // Nothing survives a reboot.
        let kept = if !boot.is_empty() && boot == boot_id() { kept } else { Vec::new() };
        let paired: Vec<String> = self.cfg.lock().unwrap().relay.iter().map(|r| r.id.clone()).collect();
        #[cfg(windows)]
        {
            // usbip-win2 connects through this process. A saved port may belong to
            // another client now, so never detach or adopt it by number.
            *self.resuming.lock().unwrap() = kept.into_iter().filter(|k| paired.contains(&k.relay) && !k.id.is_empty()).collect();
        }
        #[cfg(target_os = "linux")]
        for k in kept {
            if !paired.contains(&k.relay) || !crate::sysfs::vhci_holds(&self.sys, k.port, k.devid) {
                continue;
            }
            eprintln!("{} is still plugged in (port {}) from before a restart", k.busid, k.port);
            let slot = (k.relay, k.busid);
            self.plugged(&slot, &k.id, k.serial, None, k.always);
            if let Some(t) = self.tracks.lock().unwrap().get_mut(&slot) {
                t.origin = k.origin;
            }
            if k.manual {
                self.manual.lock().unwrap().insert(slot.clone());
            }
            self.attached.lock().unwrap().insert(slot, vhci::Attachment { port: k.port, devid: k.devid, hid: None });
        }
        self.remember();
    }

    /// Consume each request on the first snapshot. Never wait for another owner to
    /// return a device or for a replacement to arrive on a now empty port.
    #[cfg(windows)]
    pub(super) fn resume(&self) {
        let mut ready = Vec::new();
        {
            let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
            self.resuming.lock().unwrap().retain(|k| {
                let Some(relay) = cfg.relay.iter().find(|r| r.id == k.relay) else { return false };
                let Some(snap) = live.get(&k.relay) else { return true };
                if let Some(d) = snap.devices.iter().find(|d| d.busid == k.busid)
                    && d.lent_to.is_none() && d.identity.blocked.is_none()
                    && d.id == k.id && unique_serial(d, &snap.devices) == k.serial
                    && (k.serial.is_some() || crate::hid::is_bluetooth(&k.busid))
                {
                    ready.push((relay.clone(), k.clone(), d.identity.kind));
                }
                false
            });
        }
        for (relay, k, kind) in ready {
            let slot = (k.relay, k.busid);
            if self.attached.lock().unwrap().contains_key(&slot) { continue; }
            let Some(ids) = crate::winhid::numbers(&k.id) else { continue };
            match vhci::restore(&relay, &slot.1, ids) {
                Ok(a) => {
                    self.plugged(&slot, &k.id, k.serial, Some(kind), k.always);
                    if let Some(t) = self.tracks.lock().unwrap().get_mut(&slot) { t.origin = k.origin; }
                    if k.manual { self.manual.lock().unwrap().insert(slot.clone()); }
                    self.attached.lock().unwrap().insert(slot, a);
                }
                Err(e) => eprintln!("could not reconnect {} from {}: {e:#}", slot.1, relay.name),
            }
        }
    }
}

#[cfg(all(test, windows))]
impl Daemon {
    pub(crate) fn check_restart(root: &Path, relay: &PairedRelay, busid: &str) {
        let config = root.join("host.toml");
        let slot = (relay.id.clone(), busid.to_owned());
        let d = Daemon::open(root.into(), config.clone()).unwrap();
        d.cfg.lock().unwrap().relay.push(relay.clone());
        state::save(&config, &*d.cfg.lock().unwrap()).unwrap();
        host::watch(relay, |snap| {
            d.live.lock().unwrap().insert(relay.id.clone(), snap);
            false
        }, |_| {}).unwrap();
        d.handle(Request::Attach { relay: None, busid: busid.into(), take: false, expected_owner: None }).unwrap();
        let origin = DeviceKey { model: "1209:0002".into(), serial: None };
        d.tracks.lock().unwrap().get_mut(&slot).unwrap().origin = Some(origin.clone());
        d.remember();
        // End the proxy without recording a Return.
        d.unplug(|_| true);
        drop(d);
        let d = Daemon::open(root.into(), config).unwrap();
        d.adopt();
        assert_eq!(d.resuming.lock().unwrap().len(), 1);
        host::watch(relay, |snap| {
            if snap.devices.iter().any(|dev| dev.busid == busid && dev.lent_to.is_none()) {
                d.live.lock().unwrap().insert(relay.id.clone(), snap);
                return false;
            }
            true
        }, |_| {}).unwrap();
        d.reconcile();
        assert!(d.manual.lock().unwrap().contains(&slot));
        assert_eq!(d.tracks.lock().unwrap()[&slot].origin, Some(origin));
        assert!(vhci::alive(root, &d.attached.lock().unwrap()[&slot]));
        d.return_all().unwrap();
        assert!(state::load::<Remembered>(&d.remembered_path()).unwrap().kept.is_empty());
    }
}
