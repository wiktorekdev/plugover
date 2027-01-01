//! Answers to the CLI, the window and the punktfunk plugin.

use super::*;

impl Daemon {
    #[cfg(target_os = "linux")]
    pub(crate) fn pulse(&self, relay: &str, busid: &str, node: usize, level: u8) -> Result<()> {
        let (port, devid) = self.attached.lock().unwrap().get(&(relay.to_owned(), busid.to_owned())).map(|a| (a.port, a.devid)).context("Connect the device first")?;
        crate::inputs::pulse(&self.sys, busid, port, devid, node, level)
    }

    #[cfg(windows)]
    pub(crate) fn pulse(&self, relay: &str, busid: &str, node: usize, level: u8) -> Result<()> {
        let (controls, port, id) = self.controls(&(relay.to_owned(), busid.to_owned()))?;
        controls.pulse(port, id, node, level)
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    pub(crate) fn pulse(&self, _: &str, _: &str, _: usize, _: u8) -> Result<()> {
        bail!("the input test works on Linux and Windows receivers")
    }

    /// The input test of a device plugged in here, its port and its vendor and product.
    #[cfg(windows)]
    fn controls(&self, slot: &(String, String)) -> Result<(crate::winpad::Controls, u32, (u16, u16))> {
        let id = self.live.lock().unwrap().get(&slot.0).and_then(|s| s.devices.iter().find(|d| d.busid == slot.1).map(|d| d.id.clone())).context("the sender does not list that device")?;
        let (controls, port) = self.attached.lock().unwrap().get(slot).map(|a| (a.controls.clone(), a.port)).context("Connect the device first")?;
        Ok((controls, port, crate::winhid::numbers(&id).context("the device has no USB ids")?))
    }

    pub fn handle(self: &Arc<Self>, req: Request) -> Result<Value> {
        // Sampling a controller several times a second never changes the attachment list.
        if matches!(req, Request::Inputs { .. } | Request::Measure { .. }) {
            return self.handle_request(req);
        }
        let reply = self.handle_request(req);
        #[cfg(any(target_os = "linux", windows))]
        self.remember();
        reply
    }

    /// Makes or removes the rule that connects a device by itself, for a model or, with `port` or
    /// `serial`, one device of it.
    fn set_auto(&self, relay: Option<&str>, device: &str, on: bool, port: Option<String>, serial: Option<String>, mode: Option<state::Mode>) -> Result<()> {
        let (relay, device) = (self.pick(relay)?.id, state::device_id(device)?);
        let serial = serial.map(|s| crate::sysfs::real_serial(&s).context("that is not a serial number")).transpose()?;
        anyhow::ensure!(port.is_none() || serial.is_none(), "a rule is for one port or one serial number, not both");
        let pass = self.reconciling.lock().unwrap();
        let mut current = self.cfg.lock().unwrap();
        let mut cfg = current.clone();
        anyhow::ensure!(cfg.relay.iter().any(|r| r.id == relay), "sender is no longer paired");
        let live = self.live.lock().unwrap();
        let devices = live.get(&relay).map_or(&[][..], |s| &s.devices[..]);
        let one = AutoRule { relay: relay.clone(), device: device.clone(), title: None, port: port.clone(), serial: serial.clone(), mode: state::Mode::Auto };
        if on && let Some(sn) = &serial {
            anyhow::ensure!(devices.iter().filter(|d| d.id == device && d.serial.as_deref().is_some_and(|s| s.trim() == sn)).count() < 2,
                "Several devices have that serial number. Choose a port instead.");
        }
        let targets: Vec<_> = {
            let tracks = self.tracks.lock().unwrap();
            devices.iter().filter_map(|d| {
                let slot = (relay.clone(), d.busid.clone());
                let key = DeviceKey::seen(d, devices);
                let origin = tracks.get(&slot).and_then(|t| t.origin_of(&key));
                (key.matches(&slot, &one) || origin.is_some_and(|o| o.matches(&slot, &one)))
                    .then(|| (slot, key, d.identity.title.clone()))
            }).collect()
        };
        let title = targets.first().map(|(_, _, title)| title.clone());
        let same_model = cfg.auto.iter().filter(|a| a.relay == relay && a.device == device);
        anyhow::ensure!(
            on || !one.narrow() || !same_model.clone().any(|a| !a.narrow()),
            "auto-connect covers all ports for this model; turn off the all-ports rule or narrow it first"
        );
        let mode = mode
            .or_else(|| {
                same_model.clone().find(|a| (&a.port, &a.serial) == (&port, &serial))
                    .or_else(|| same_model.clone().find(|a| !a.narrow() || !one.narrow()))
                    .map(|a| a.mode)
            })
            .unwrap_or_default();
        let named = match (&title, &port) {
            (Some(title), Some(port)) => format!("{title} on port {port}"),
            (Some(title), None) => title.clone(),
            (None, _) => device.clone(),
        };
        state::set_auto(&mut cfg.auto, AutoRule { title, mode, ..one }, on);
        let lost_rule = |slot: &Slot, key: &DeviceKey, track: Option<&Track>| {
            key.active_rule(slot, &current.auto, track).is_some()
                && key.active_rule(slot, &cfg.auto, track).is_none()
        };
        let rules = self.rules(&cfg);
        let (released, cancelled): (Vec<Slot>, Vec<Slot>) = {
            let (attached, tracks) = (self.attached.lock().unwrap(), self.tracks.lock().unwrap());
            let released = attached.keys().filter(|slot| {
                let track = tracks.get(*slot);
                slot.0 == relay && DeviceKey::attached(slot, devices, track).is_some_and(|key| {
                    // An automation may still want it, and gives it back itself.
                    lost_rule(slot, &key, track) && key.active_rule(slot, &rules, track).is_none()
                })
            }).cloned().collect();
            // A driver may still be switching modes while the user removes the rule.
            let cancelled = tracks.iter().filter(|(slot, t)| {
                slot.0 == relay && t.dropped.is_some() && lost_rule(slot, &t.key(), Some(t))
            }).map(|(slot, _)| slot.clone()).collect();
            (released, cancelled)
        };
        drop(live);
        self.commit(&mut current, cfg)?;
        drop(current);
        if !cancelled.is_empty() {
            let mut tracks = self.tracks.lock().unwrap();
            for slot in cancelled {
                if let Some(t) = tracks.get_mut(&slot) { t.dropped = None; }
            }
        }
        eprintln!("auto-connect is {} for {named}", if on { "on" } else { "off" });
        if on {
            // An explicit enable retries these devices now, even after Return or a recent failure.
            for (slot, key, _) in targets {
                self.release(&slot, &key);
                self.failed.lock().unwrap().remove(&slot);
            }
            // A narrower rule gives back automatic connections outside its scope.
            let manual = self.manual.lock().unwrap().clone();
            self.unplug(|slot| released.contains(slot) && !manual.contains(slot));
        } else {
            // Without its rule a device stays connected, as if someone had connected it.
            let mut tracks = self.tracks.lock().unwrap();
            for slot in &released {
                if let Some(t) = tracks.get_mut(slot) { t.always = false; }
            }
            drop(tracks);
            self.manual.lock().unwrap().extend(released);
        }
        self.reconcile_locked(pass);
        Ok(())
    }

    pub(super) fn handle_request(self: &Arc<Self>, req: Request) -> Result<Value> {
        Ok(match req {
            Request::Status => reply(self.status())?,
            Request::Discover => {
                let paired: HashSet<String> = self.cfg.lock().unwrap().relay.iter().map(|r| r.id.clone()).collect();
                let relays = discovery::browse(Duration::from_secs(3))?
                    .into_iter()
                    .map(|f| api::Found {
                        paired: paired.contains(&f.id),
                        // Relays announce docker bridges and VPNs too; this is the one that answers.
                        address: discovery::reachable(&f.addresses).map(|a| a.to_string()),
                        addresses: f.addresses.iter().map(|a| a.to_string()).collect(),
                        id: f.id,
                        name: f.name,
                    })
                    .collect();
                reply(api::Discovered { relays })?
            }
            Request::Pair { address, code } => {
                let mut relay = host::pair(&address, &self.name, &code)?;
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                // Paired again, it keeps its place and the name it was given here.
                match cfg.relay.iter_mut().find(|r| r.id == relay.id) {
                    Some(known) => {
                        (relay.name, relay.wake) = (known.name.clone(), known.wake.clone());
                        *known = relay.clone();
                    }
                    None => cfg.relay.push(relay.clone()),
                }
                self.commit(&mut current, cfg)?;
                drop(current);
                eprintln!("paired with {}", relay.name);
                self.watch(relay.id.clone());
                json!({ "ok": true, "relay": { "id": relay.id, "name": relay.name } })
            }
            Request::RenameRelay { relay, name } => {
                let name = name.trim();
                anyhow::ensure!(!name.is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control), "Choose a name of up to 64 characters");
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                anyhow::ensure!(!cfg.relay.iter().any(|r| r.id != relay && (r.name.eq_ignore_ascii_case(name) || r.id == name)), "Another sender already uses that name");
                let item = cfg.relay.iter_mut().find(|r| r.id == relay).context("Sender no longer paired")?;
                let previous = std::mem::replace(&mut item.name, name.to_owned());
                self.commit(&mut current, cfg)?;
                drop(current);
                eprintln!("{previous} is now called {name}");
                json!({"ok":true})
            }
            Request::Wake { relay } => {
                let relay = self.pick(relay.as_deref())?;
                self.wake(&relay.id)?;
                json!({ "ok": true, "relay": { "id": relay.id, "name": relay.name } })
            }
            Request::Forget { relay } => {
                let _pass = self.reconciling.lock().unwrap();
                let forgotten = self.pick(Some(&relay))?;
                let id = forgotten.id;
                // Keep the pairing and its rules until every connection has actually been returned.
                self.unplug(|(r, _)| *r == id);
                anyhow::ensure!(!self.attached.lock().unwrap().keys().any(|(r, _)| *r == id),
                    "Could not return all devices to {}. The sender is still paired. Try again.", forgotten.name);
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                cfg.relay.retain(|r| r.id != id);
                cfg.auto.retain(|a| a.relay != id);
                cfg.device_name.retain(|n| n.relay != id);
                self.commit(&mut current, cfg)?;
                drop(current);
                eprintln!("forgot {}", forgotten.name);
                #[cfg(windows)]
                self.resuming.lock().unwrap().retain(|k| k.relay != id);
                self.live.lock().unwrap().remove(&id);
                self.errors.lock().unwrap().remove(&id);
                self.held.lock().unwrap().retain(|(r, _, _)| *r != id);
                self.failed.lock().unwrap().retain(|(r, _), _| *r != id);
                self.missed.lock().unwrap().retain(|(r, _), _| *r != id);
                self.tracks.lock().unwrap().retain(|(r, _), _| *r != id);
                json!({ "ok": true })
            }
            Request::Auto { relay, device, on, port, serial, mode } => {
                self.set_auto(relay.as_deref(), &device, on, port, serial, mode)?;
                json!({ "ok": true })
            }
            Request::Label { device, name, kind } => {
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                state::set_label(&mut cfg.label, state::device_id(&device)?, name, kind)?;
                self.commit(&mut current, cfg)?;
                json!({ "ok": true })
            }
            Request::DeviceName { relay, device, busid, serial, name } => {
                let device = state::device_id(&device)?;
                let name = state::checked_name(name)?;
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                anyhow::ensure!(cfg.relay.iter().any(|r| r.id == relay), "no such sender");
                if name.is_some() {
                    let live = self.live.lock().unwrap();
                    let devices = live.get(&relay).map_or(&[][..], |s| &s.devices[..]);
                    let current = devices.iter().find(|d| d.busid == busid && d.id == device);
                    anyhow::ensure!(
                        current.is_some_and(|d| device_name(&cfg.device_name, &relay, d, devices).0 == serial),
                        "the device changed or is unavailable; refresh and try again"
                    );
                }
                let mut names = cfg.device_name.clone();
                names.retain(|n| !n.matches(&relay, &device, &busid, serial.as_deref()));
                if let Some(name) = name {
                    names.push(state::DeviceName { relay, device, port: busid, serial, name });
                }
                if names != cfg.device_name {
                    cfg.device_name = names;
                    self.commit(&mut current, cfg)?;
                }
                json!({ "ok": true })
            }
            Request::Desktop { device, on } => {
                anyhow::ensure!(
                    cfg!(target_os = "linux"),
                    "only Linux receivers pass keyboards and mice into a stream's own screen; here they always reach the game"
                );
                let device = state::device_id(&device)?;
                let mut current = self.cfg.lock().unwrap();
                let mut cfg = current.clone();
                cfg.desktop.retain(|d| *d != device);
                if on {
                    cfg.desktop.push(device);
                }
                self.commit(&mut current, cfg)?;
                drop(current);
                self.reconcile();
                json!({ "ok": true })
            }
            Request::Attach { relay, busid, take, expected_owner } => {
                let _pass = self.reconciling.lock().unwrap();
                let relay = self.pick(relay.as_deref())?;
                anyhow::ensure!(!self.quitting.load(Ordering::SeqCst), "Plugover is quitting");
                if take {
                    host::request(&relay, &proto::RelayRequest::Take { busid: busid.clone(), expected_owner })?;
                }
                let slot = (relay.id.clone(), busid);
                let leaving = || {
                    let live = self.live.lock().unwrap();
                    live.get(&relay.id).and_then(|s| s.devices.iter().find(|d| d.busid == slot.1)).is_some_and(|d| self.leaving(&slot, d))
                };
                while leaving() {
                    thread::sleep(Duration::from_millis(50));
                }
                let dev = self.live.lock().unwrap().get(&relay.id).and_then(|s| {
                    let mut d = s.devices.iter().find(|d| d.busid == slot.1)?.clone();
                    d.serial = unique_serial(&d, &s.devices);
                    Some(d)
                });
                // The relay would only say no.
                if let Some(owner) = dev.as_ref().and_then(|d| d.lent_to.as_ref()).filter(|_| !take && !self.attached.lock().unwrap().contains_key(&slot)) {
                    if self.live.lock().unwrap().get(&relay.id).is_some_and(|s| s.free_only) {
                        anyhow::bail!("{owner} has {}. Wait for it to be returned.", slot.1);
                    }
                    anyhow::bail!("{owner} has {}; take it over with plugover connect --take {}, or in Plugover", slot.1, slot.1);
                }
                let (id, serial, kind, risk) = dev.map(|d| (d.id, d.serial, Some(d.identity.kind), d.risk)).unwrap_or_default();
                let a = vhci::attach(&self.sys, &relay, &slot.1, vhci::vendor(&id), risk)
                    .inspect_err(|e| eprintln!("could not plug in {} from {}: {e:#}", slot.1, relay.name))?;
                let port = a.port;
                self.release(&slot, &DeviceKey { model: id.clone(), serial: serial.clone() });
                self.plugged(&slot, &id, serial, kind, false);
                eprintln!("plugged in {} from {} by hand (port {port})", slot.1, relay.name);
                self.attached.lock().unwrap().insert(slot.clone(), a);
                self.missed.lock().unwrap().remove(&slot);
                self.failed.lock().unwrap().remove(&slot);
                self.manual.lock().unwrap().insert(slot);
                json!({ "ok": true, "port": port })
            }
            Request::Detach { relay, busid } => {
                let slot = (self.pick(relay.as_deref())?.id, busid);
                let _pass = self.reconciling.lock().unwrap();
                let mut attached = self.attached.lock().unwrap();
                let a = attached.get(&slot).context("that device is not plugged in here")?;
                vhci::detach(&self.sys, a).inspect_err(|e| eprintln!("could not unplug {}: {e:#}", slot.1))?;
                eprintln!("unplugged {} by hand", slot.1);
                attached.remove(&slot);
                self.left.lock().unwrap().insert(slot.clone(), Instant::now());
                drop(attached);
                self.manual.lock().unwrap().remove(&slot);
                self.hold(&[slot]);
                json!({ "ok": true })
            }
            Request::BtReconnect { relay, address, on } => self.bluetooth(Some(relay), proto::RelayRequest::BtReconnect { address, on })?,
            Request::Measure { relay, busid, node } => {
                #[cfg(target_os = "linux")]
                {
                    let (port, devid) = self.attached.lock().unwrap().get(&(relay, busid.clone())).map(|a| (a.port, a.devid)).context("Connect the device first")?;
                    json!({ "ok": true, "gaps": crate::inputs::measure(&self.sys, &busid, port, devid, node)? })
                }
                #[cfg(windows)]
                {
                    let (controls, port, id) = self.controls(&(relay, busid))?;
                    json!({ "ok": true, "gaps": controls.measure(port, id, node)? })
                }
                #[cfg(not(any(target_os = "linux", windows)))]
                { let _ = (relay,busid,node); anyhow::bail!("the input test works on Linux and Windows receivers") }
            }
            Request::Inputs { relay, busid } => {
                let slot = (self.pick(relay.as_deref())?.id, busid);
                #[cfg(target_os = "linux")]
                {
                    let (port, devid) = self.attached.lock().unwrap().get(&slot).map(|a| (a.port, a.devid)).context("it is not plugged in here")?;
                    json!({ "ok": true, "nodes": crate::inputs::read(&self.sys, &slot.1, port, devid)? })
                }
                #[cfg(windows)]
                {
                    let (controls, port, id) = self.controls(&slot)?;
                    json!({ "ok": true, "nodes": controls.read(port, id)? })
                }
                #[cfg(not(any(target_os = "linux", windows)))]
                {
                    let _ = slot;
                    anyhow::bail!("the input test works on Linux and Windows receivers")
                }
            }
            Request::BtDisconnect { relay, address } => self.bluetooth(relay, proto::RelayRequest::BtDisconnect { address })?,
            Request::BtScan { relay, seconds } => self.bluetooth(relay, proto::RelayRequest::BtScan { seconds })?,
            Request::BtPair { relay, address } => self.bluetooth(relay, proto::RelayRequest::BtPair { address })?,
            Request::BtForget { relay, address } => self.bluetooth(relay, proto::RelayRequest::BtForget { address })?,
            Request::App { action, body } => crate::desktop::run(&action, &body, self)?,
            #[cfg(any(target_os = "linux", windows))]
            Request::Automations { set } => {
                if let Some(list) = set {
                    self.set_automations(list)?;
                }
                let (list, changed) = self.automations();
                json!({ "ok": true, "automations": list, "changed": changed })
            }
            #[cfg(any(target_os = "linux", windows))]
            Request::Automation { id, on, trial } => {
                self.run_automation(id, on, trial)?;
                json!({ "ok": true })
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            Request::Automations { .. } | Request::Automation { .. } => bail!("automations work on Linux and Windows receivers"),
            Request::Quit => {
                let me = self.clone();
                // The answer leaves first.
                thread::spawn(move || me.quit());
                json!({ "ok": true })
            }
            Request::Session { active, source, ttl, port } => {
                anyhow::ensure!(!source.is_empty() && source.len() <= 64, "a session source needs a short name");
                anyhow::ensure!(ttl.is_none_or(|t| (1..=86_400).contains(&t)), "a session lease lasts 1 second to 1 day");
                if let Some(port) = port.filter(|_| !self.ignores(&source)) {
                    let mut current = self.cfg.lock().unwrap();
                    if current.watch.get(&source) != Some(&port) {
                        let mut cfg = current.clone();
                        cfg.watch.insert(source.clone(), port);
                        self.commit(&mut current, cfg)?;
                    }
                }
                self.set_session(&source, active, ttl.map(Duration::from_secs));
                self.reconcile();
                json!({ "ok": true })
            }
        })
    }
}
