//! Plugging devices in and out: what the rules and streams want, against what is plugged in.

use super::*;

impl Daemon {
    /// Notes that the device on `slot` is plugged in here as `id`, to stay outside streams too
    /// with `always`.
    pub(super) fn plugged(&self, slot: &Slot, id: &str, serial: Option<String>, kind: Option<catalog::Kind>, always: bool) {
        let mut tracks = self.tracks.lock().unwrap();
        let t = tracks.entry(slot.clone()).or_default();
        // An id not known yet (the relay's list lags a device that just came back) keeps the old one.
        if !id.is_empty() {
            if kind.is_some_and(|k| t.switched_to(id, serial.as_deref(), k)) {
                eprintln!("{} came back as {id}; following it", slot.1);
                if t.origin.is_none() {
                    t.origin = Some(t.key());
                }
            } else if !t.is(&DeviceKey { model: id.to_string(), serial: serial.clone() }) {
                t.origin = None;
            }
            t.id = id.to_string();
            t.serial = serial;
            t.kind = kind;
        }
        (t.dropped, t.always) = (None, always);
    }

    /// Whether the attached device on `slot` stays when no stream runs: by its rule, or, without
    /// one, by how it was plugged in (a device that followed one, say). Never one plugged in by hand.
    pub(super) fn stays(&self, slot: &Slot, watching: bool) -> bool {
        if self.manual.lock().unwrap().contains(slot) {
            return false;
        }
        let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
        let devices = live.get(&slot.0).map_or(&[][..], |s| &s.devices[..]);
        let tracks = self.tracks.lock().unwrap();
        let track = tracks.get(slot);
        let Some(key) = DeviceKey::attached(slot, devices, track) else { return false };
        key.active_rule(slot, &self.rules(&cfg), track).map_or_else(|| track.is_some_and(|t| t.always), |a| a.always(watching))
    }

    /// Lets `key` on `slot` connect again after Return, also under the id it was chosen by.
    pub(super) fn release(&self, slot: &Slot, key: &DeviceKey) {
        let mut held = self.held.lock().unwrap();
        held.remove(&key.instance(slot));
        if let Some(origin) = self.tracks.lock().unwrap().get(slot).and_then(|t| t.origin_of(key)) {
            held.remove(&origin.instance(slot));
        }
    }

    /// Return and Return all remember the device, even if it moves to another port.
    pub(super) fn hold(&self, slots: &[Slot]) {
        let live = self.live.lock().unwrap();
        let mut held = self.held.lock().unwrap();
        let tracks = self.tracks.lock().unwrap();
        for slot in slots {
            let devices = live.get(&slot.0).map_or(&[][..], |s| &s.devices[..]);
            let track = tracks.get(slot);
            if let Some(key) = DeviceKey::attached(slot, devices, track) {
                held.insert(key.instance(slot));
            }
            if let Some(origin) = track.and_then(|t| t.origin.as_ref()) {
                held.insert(origin.instance(slot));
            }
        }
    }

    /// Makes reality match the plan: forgets devices the kernel dropped, unplugs devices whose
    /// rule does not want them now, and plugs in every chosen device that is available and
    /// wanted now (always, or while a stream runs).
    pub(super) fn reconcile(&self) {
        let Ok(pass) = self.reconciling.try_lock() else { return };
        self.reconcile_locked(pass);
    }

    /// Rule edits already hold this lock. Finish their pass before the window asks for status.
    pub(super) fn reconcile_locked(&self, _pass: std::sync::MutexGuard<'_, ()>) {
        if self.quitting.load(Ordering::SeqCst) {
            return;
        }
        // A lease that ran out ends the stream like a stop would.
        self.apply_session();
        let mut dropped = Vec::new();
        self.attached.lock().unwrap().retain(|slot, a| {
            let alive = vhci::alive(&self.sys, a);
            if !alive {
                dropped.push(slot.clone());
            }
            alive
        });
        for slot in dropped {
            eprintln!("{} dropped out", slot.1);
            if self.manual.lock().unwrap().remove(&slot) {
                self.missed.lock().unwrap().insert(slot.clone(), None);
            }
            let mut tracks = self.tracks.lock().unwrap();
            let t = tracks.entry(slot).or_default();
            t.dropped = Some(Instant::now());
            t.history.drops += 1;
            t.history.last_drop = Some(state::now());
        }
        let (session, watching) = (self.session.load(Ordering::SeqCst), self.watching());
        // A rule that now wants its device only during streams (its mode changed, or a source
        // started watching) gives it back.
        let unwanted: Vec<Slot> = if session {
            Vec::new()
        } else {
            let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
            let (attached, manual) = (self.attached.lock().unwrap(), self.manual.lock().unwrap());
            let tracks = self.tracks.lock().unwrap();
            let rules = self.rules(&cfg);
            attached.keys().filter(|slot| {
                if manual.contains(*slot) { return false; }
                let devices = live.get(&slot.0).map_or(&[][..], |s| &s.devices[..]);
                let track = tracks.get(*slot);
                DeviceKey::attached(slot, devices, track)
                    .and_then(|key| key.active_rule(slot, &rules, track))
                    .is_some_and(|a| !a.always(watching))
            }).cloned().collect()
        };
        if !unwanted.is_empty() {
            self.unplug(|slot| unwanted.contains(slot));
        }
        #[cfg(windows)]
        self.resume();
        self.heed_recalls();
        let back = self.missing_back();
        let todo: Vec<Plug> = {
            let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
            let (attached, held, failed) = (self.attached.lock().unwrap(), self.held.lock().unwrap(), self.failed.lock().unwrap());
            let tracks = self.tracks.lock().unwrap();
            let rules = self.rules(&cfg);
            let mut todo = Vec::new();
            for relay in &cfg.relay {
                let Some(snap) = live.get(&relay.id) else { continue };
                for d in &snap.devices {
                    let slot = (relay.id.clone(), d.busid.clone());
                    if d.identity.blocked.is_some() || d.lent_to.is_some() || attached.contains_key(&slot)
                        || failed.get(&slot).is_some_and(|(_, at)| at.elapsed() < RETRY) {
                        continue;
                    }
                    let key = DeviceKey::seen(d, &snap.devices);
                    if held.contains(&key.instance(&slot)) { continue; }
                    let always = wanted(&rules, &slot, &key, d, tracks.get(&slot), session, watching);
                    if always.is_some() || back.contains(&slot) {
                        let (always, by_hand) = (always.unwrap_or(false), always.is_none());
                        todo.push(Plug { relay: relay.clone(), busid: slot.1, key, kind: d.identity.kind, risk: d.risk, always, by_hand });
                    }
                }
            }
            todo
        };
        // Each relay's devices in turn, relays side by side: one that answers slowly (a weak
        // Wi-Fi link, say) does not hold up the devices of another.
        let mut by_relay: Vec<Vec<Plug>> = Vec::new();
        for p in todo {
            match by_relay.iter_mut().find(|g| g[0].relay.id == p.relay.id) {
                Some(g) => g.push(p),
                None => by_relay.push(vec![p]),
            }
        }
        match by_relay.len() {
            0 => {}
            1 => by_relay.remove(0).into_iter().for_each(|p| self.plug_in(p)),
            _ => thread::scope(|scope| {
                for group in by_relay {
                    scope.spawn(move || group.into_iter().for_each(|p| self.plug_in(p)));
                }
            }),
        }
        #[cfg(target_os = "linux")]
        self.route();
        #[cfg(any(target_os = "linux", windows))]
        self.remember();
    }

    /// A device taken back at its sender counts as returned here: it stays there until the next
    /// stream, or until someone connects it again.
    fn heed_recalls(&self) {
        let (live, mut held, mut tracks) = (self.live.lock().unwrap(), self.held.lock().unwrap(), self.tracks.lock().unwrap());
        for (relay, snap) in live.iter() {
            for d in &snap.devices {
                let slot = (relay.clone(), d.busid.clone());
                if !d.recalled && !tracks.contains_key(&slot) {
                    continue;
                }
                let t = tracks.entry(slot.clone()).or_default();
                if std::mem::replace(&mut t.recalled, d.recalled) || !d.recalled {
                    continue;
                }
                let key = DeviceKey::seen(d, &snap.devices);
                if let Some(origin) = t.origin_of(&key) {
                    held.insert(origin.instance(&slot));
                }
                held.insert(key.instance(&slot));
            }
        }
    }

    /// Devices connected by hand that their sender has again after the connection broke. One that
    /// was unplugged there, taken back or taken by someone else is not waited for any more.
    fn missing_back(&self) -> Vec<Slot> {
        if !self.reconnects() {
            self.missed.lock().unwrap().clear();
            return Vec::new();
        }
        let live = self.live.lock().unwrap();
        let tracks = self.tracks.lock().unwrap();
        let mut back = Vec::new();
        self.missed.lock().unwrap().retain(|slot, gone| {
            let Some(snap) = live.get(&slot.0) else {
                *gone = None;
                return true;
            };
            let Some(d) = snap.devices.iter().find(|d| d.busid == slot.1) else {
                return gone.get_or_insert_with(Instant::now).elapsed() < FOLLOW;
            };
            *gone = None;
            let key = DeviceKey::seen(d, &snap.devices);
            if d.recalled || !tracks.get(slot).is_some_and(|t| t.is(&key) || t.follows(d)) {
                return false;
            }
            match &d.lent_to {
                // The sender has yet to notice that the connection broke.
                Some(owner) => *owner == self.name || owner == proto::OTHER_CLIENT,
                None => {
                    back.push(slot.clone());
                    true
                }
            }
        });
        back
    }

    /// Plugs one device in for `reconcile`, and notes how that went.
    pub(super) fn plug_in(&self, Plug { relay, busid, key, kind, risk, always, by_hand }: Plug) {
        let slot = (relay.id.clone(), busid);
        match vhci::attach(&self.sys, &relay, &slot.1, vhci::vendor(&key.model), risk) {
            Ok(a) => {
                eprintln!("plugged in {} from {} (port {})", slot.1, relay.name, a.port);
                self.plugged(&slot, &key.model, key.serial, Some(kind), always);
                self.missed.lock().unwrap().remove(&slot);
                let mut manual = self.manual.lock().unwrap();
                if by_hand { manual.insert(slot.clone()); } else { manual.remove(&slot); }
                drop(manual);
                self.failed.lock().unwrap().remove(&slot);
                self.attached.lock().unwrap().insert(slot, a);
            }
            Err(e) => {
                let why = format!("{e:#}");
                let mut failed = self.failed.lock().unwrap();
                // Said once, not on every retry.
                if failed.get(&slot).is_none_or(|(old, _)| *old != why) {
                    eprintln!("could not plug in {} from {}: {why}", slot.1, relay.name);
                }
                let mut tracks = self.tracks.lock().unwrap();
                let h = &mut tracks.entry(slot.clone()).or_default().history;
                (h.last_error, h.last_error_at) = (Some(why.clone()), Some(state::now()));
                failed.insert(slot, (why, Instant::now()));
            }
        }
    }

    /// The device was unplugged here a moment ago and its relay has yet to notice.
    pub(super) fn leaving(&self, slot: &Slot, d: &proto::DeviceInfo) -> bool {
        !d.reserved && d.lent_to.as_deref().is_some_and(|o| o == self.name || o == proto::OTHER_CLIENT)
            && self.left.lock().unwrap().get(slot).is_some_and(|at| at.elapsed() < LEAVING)
    }

    /// Unplugs the attached devices `which` picks. One that will not unplug stays tracked, so it
    /// still shows and can be unplugged again.
    pub(super) fn unplug(&self, which: impl Fn(&Slot) -> bool) {
        self.attached.lock().unwrap().retain(|slot, a| {
            if !which(slot) {
                return true;
            }
            match vhci::detach(&self.sys, a) {
                Ok(()) => {
                    eprintln!("unplugged {}", slot.1);
                    self.left.lock().unwrap().insert(slot.clone(), Instant::now());
                    self.manual.lock().unwrap().remove(slot);
                    false
                }
                Err(e) => {
                    eprintln!("could not unplug {}: {e:#}", slot.1);
                    true
                }
            }
        });
    }
}
