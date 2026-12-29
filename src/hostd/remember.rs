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

pub(super) fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_string()
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub(super) relay: String,
    pub(super) busid: String,
    pub(super) port: u32,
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
        let kept = {
            let (attached, manual, tracks) = (self.attached.lock().unwrap(), self.manual.lock().unwrap(), self.tracks.lock().unwrap());
            let mut kept: Vec<Kept> = attached
                .iter()
                .filter(|(_, a)| a.hid.is_none())
                .map(|(slot, a)| {
                    let t = tracks.get(slot);
                    Kept {
                        relay: slot.0.clone(),
                        busid: slot.1.clone(),
                        port: a.port,
                        devid: a.devid,
                        manual: manual.contains(slot),
                        always: t.is_some_and(|t| t.always),
                        id: t.map(|t| t.id.clone()).unwrap_or_default(),
                        serial: t.and_then(|t| t.serial.clone()),
                        origin: t.and_then(|t| t.origin.clone()),
                    }
                })
                .collect();
            kept.sort_by(|a, b| (&a.relay, &a.busid).cmp(&(&b.relay, &b.busid)));
            Remembered { boot: boot_id(), kept }
        };
        let mut last = self.remembered.lock().unwrap();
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
        let kept = if boot == boot_id() { kept } else { Vec::new() };
        let paired: Vec<String> = self.cfg.lock().unwrap().relay.iter().map(|r| r.id.clone()).collect();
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
            self.record("device", "Restored after host restart", Some(&slot));
            if k.manual {
                self.manual.lock().unwrap().insert(slot.clone());
            }
            self.attached.lock().unwrap().insert(slot, vhci::Attachment { port: k.port, devid: k.devid, hid: None });
        }
        self.remember();
    }
}
