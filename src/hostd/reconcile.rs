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
            if t.dropped.is_some() && t.id != id && !t.id.is_empty() {
                eprintln!("{} came back as {id}; following it", slot.1);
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
        let Some(d) = live.get(&slot.0).and_then(|s| s.devices.iter().find(|d| d.busid == slot.1)) else { return false };
        let rules: Vec<&AutoRule> = cfg.auto.iter().filter(|a| a.matches(&slot.0, d)).collect();
        if rules.is_empty() {
            return self.tracks.lock().unwrap().get(slot).is_some_and(|t| t.always);
        }
        rules.iter().any(|a| a.always(watching))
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
            self.record("error","Device disconnected unexpectedly",Some(&slot));
            eprintln!("{} dropped out", slot.1);
            self.manual.lock().unwrap().remove(&slot);
            let mut tracks = self.tracks.lock().unwrap();
            let t = tracks.entry(slot).or_default();
            t.dropped = Some(Instant::now());
            t.history.drops += 1;
            t.history.last_drop = Some(state::now());
        }
        let (session, watching) = (self.session.load(Ordering::SeqCst), self.watching());
        // A rule that now wants its device only during streams (its mode changed, or a source
        // started watching) gives it back.
        let unwanted: Vec<Slot> = {
            let (attached, manual) = (self.attached.lock().unwrap(), self.manual.lock().unwrap());
            let candidates: Vec<Slot> = attached.keys().filter(|s| !manual.contains(*s)).cloned().collect();
            drop((attached, manual));
            let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
            candidates
                .into_iter()
                .filter(|(r, busid)| {
                    let Some(d) = live.get(r).and_then(|s| s.devices.iter().find(|d| d.busid == *busid)) else { return false };
                    let rules: Vec<&AutoRule> = cfg.auto.iter().filter(|a| a.matches(r, d)).collect();
                    !session && !rules.is_empty() && !rules.iter().any(|a| a.always(watching))
                })
                .collect()
        };
        if !unwanted.is_empty() {
            self.unplug(|slot| unwanted.contains(slot));
        }
        let todo: Vec<Plug> = {
            let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
            let (attached, held, failed) = (self.attached.lock().unwrap(), self.held.lock().unwrap(), self.failed.lock().unwrap());
            let tracks = self.tracks.lock().unwrap();
            cfg.relay
                .iter()
                .filter_map(|r| Some((r, live.get(&r.id)?)))
                .flat_map(|(relay, snap)| {
                    snap.devices
                        .iter()
                        .filter(|d| {
                            let slot = (relay.id.clone(), d.busid.clone());
                            wanted(&cfg.auto, &relay.id, d, tracks.get(&slot), session, watching).is_some()
                                && d.identity.blocked.is_none()
                                && d.lent_to.is_none()
                                && !attached.contains_key(&slot)
                                && !held.contains(&slot)
                                && failed.get(&slot).is_none_or(|(_, at)| at.elapsed() >= RETRY)
                        })
                        .filter_map(|d| {
                            let always = wanted(&cfg.auto, &relay.id, d, tracks.get(&(relay.id.clone(), d.busid.clone())), session, watching)?;
                            Some((relay.clone(), d.busid.clone(), d.id.clone(), d.serial.clone(), d.identity.kind, always))
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        // Each relay's devices in turn, relays side by side: one that answers slowly (a weak
        // Wi-Fi link, say) does not hold up the devices of another.
        let mut by_relay: Vec<Vec<Plug>> = Vec::new();
        for p in todo {
            match by_relay.iter_mut().find(|g| g[0].0.id == p.0.id) {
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
        {
            self.route();
            self.remember();
        }
    }

    /// Plugs one device in for `reconcile`, and notes how that went.
    pub(super) fn plug_in(&self, (relay, busid, id, serial, kind, always): Plug) {
        let slot = (relay.id.clone(), busid);
        match vhci::attach(&self.sys, &relay, &slot.1, vhci::vendor(&id)) {
            Ok(a) => {
                eprintln!("plugged in {} from {} (port {})", slot.1, relay.name, a.port);
                self.plugged(&slot, &id, serial, Some(kind), always);
                self.record("device", "Connected automatically", Some(&slot));
                self.manual.lock().unwrap().remove(&slot);
                self.failed.lock().unwrap().remove(&slot);
                self.attached.lock().unwrap().insert(slot, a);
            }
            Err(e) => {
                let why = format!("{e:#}");
                let mut failed = self.failed.lock().unwrap();
                // Said once, not on every retry.
                if failed.get(&slot).is_none_or(|(old, _)| *old != why) {
                    self.record("error", format!("Auto-connect failed · {why}"), Some(&slot));
                    eprintln!("could not plug in {} from {}: {why}", slot.1, relay.name);
                }
                let mut tracks = self.tracks.lock().unwrap();
                let h = &mut tracks.entry(slot.clone()).or_default().history;
                (h.last_error, h.last_error_at) = (Some(why.clone()), Some(state::now()));
                failed.insert(slot, (why, Instant::now()));
            }
        }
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
                    self.record("device", "Returned automatically", Some(slot));
                    self.manual.lock().unwrap().remove(slot);
                    false
                }
                Err(e) => {
                    self.record("error",format!("Could not return device: {e:#}"),Some(slot));
                    eprintln!("could not unplug {}: {e:#}", slot.1);
                    true
                }
            }
        });
    }
}
