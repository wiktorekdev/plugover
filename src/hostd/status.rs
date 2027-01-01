//! The status the window, the CLI and `plugover doctor` show.

use super::*;

impl Daemon {
    #[cfg(any(target_os = "linux", windows))]
    fn doing(&self) -> Option<Vec<crate::automations::Doing>> {
        Some(self.automations.doing())
    }

    #[cfg(any(target_os = "linux", windows))]
    fn automations_changed(&self) -> u64 {
        self.automations.changed()
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn automations_changed(&self) -> u64 {
        0
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn doing(&self) -> Option<Vec<crate::automations::Doing>> {
        None
    }

    pub(crate) fn status(&self) -> api::Status {
        let (watching, sessions) = (self.watching(), self.sessions());
        let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
        let (attached, errors) = (self.attached.lock().unwrap(), self.errors.lock().unwrap());
        #[cfg(target_os = "linux")]
        let ports = attached.values().filter(|a| a.hid.is_none()).map(|a| a.port).collect();
        #[cfg(not(target_os = "linux"))]
        let ports = Vec::new();
        let (failed, rtt, tracks) = (self.failed.lock().unwrap(), self.rtt.lock().unwrap(), self.tracks.lock().unwrap());
        let missed = self.missed.lock().unwrap();
        let relays = cfg
            .relay
            .iter()
            .map(|r| {
                let snap = live.get(&r.id);
                let devices = snap.map_or(&[][..], |s| &s.devices[..]);
                let rules: Vec<&AutoRule> = cfg.auto.iter().filter(|a| a.relay == r.id).collect();
                let keys: Vec<_> = devices.iter().map(|d| {
                    ((r.id.clone(), d.busid.clone()), DeviceKey::seen(d, devices))
                }).collect();
                let status = |(d, (slot, key)): (&proto::DeviceInfo, &(Slot, DeviceKey))| {
                    let here = attached.contains_key(slot);
                    let track = tracks.get(slot).filter(|t| here || t.is(key));
                    let matched = key.active_rule(slot, &cfg.auto, track);
                    let overlap = rules.iter().filter(|a| key.matches(slot, a)).nth(1).is_some();
                    let mut info = d.clone();
                    if !here && self.leaving(slot, d) {
                        info.lent_to = None;
                    }
                    let elsewhere = info.lent_to.is_some();
                    // Plugged in here, its driver runs here, not on the relay.
                    #[cfg(target_os = "linux")]
                    if let Some(a) = attached.get(slot) {
                        info.battery = crate::route::ours(&self.sys, &d.busid, a.port, a.devid).and_then(|ours| crate::sysfs::battery(&self.sys, ours));
                    }
                    let model = cfg.model_label(&d.id);
                    let model_name = model.and_then(|l| l.name.clone());
                    let model_kind = model.and_then(|l| l.kind);
                    info.identity.relabel(model_name.as_deref(), model_kind);
                    let (serial, named) = device_name(&cfg.device_name, &r.id, d, devices);
                    let instance_name = named.map(|n| n.name.clone());
                    let model_title = info.identity.title.clone();
                    info.identity.relabel(instance_name.as_deref(), None);
                    #[cfg(target_os = "linux")]
                    let no_force_feedback = attached.get(slot).filter(|_| info.identity.kind == crate::catalog::Kind::Wheel).and_then(|a| {
                        let (vid, pid) = d.id.split_once(':').and_then(|(v, p)| Some((u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?)))?;
                        crate::route::no_force_feedback(&self.sys, &d.busid, a.port, a.devid, vid, pid)
                    });
                    #[cfg(windows)]
                    let no_force_feedback = attached.get(slot).and_then(|a| {
                        let wheel = info.identity.kind == crate::catalog::Kind::Wheel;
                        let (battery, missing) = a.watch.get(&crate::winhid::Place::Port(a.port), &d.id, wheel);
                        // The relay goes on reading a Bluetooth device's battery itself.
                        if !crate::hid::is_bluetooth(&d.busid) {
                            info.battery = battery;
                        }
                        missing
                    });
                    #[cfg(not(any(target_os = "linux", windows)))]
                    let no_force_feedback = None;
                    let (routed, route_error) = if attached.contains_key(slot) { self.routing(slot) } else { (None, None) };
                    api::DeviceStatus {
                        routed,
                        route_error,
                        desktop: cfg.desktop.contains(&d.id),
                        info,
                        state: if here { api::DeviceState::Here } else if elsewhere { api::DeviceState::Elsewhere } else { api::DeviceState::Free },
                        auto: matched.is_some(),
                        auto_port: matched.is_some_and(|a| a.port.is_some()),
                        auto_serial: matched.is_some_and(|a| a.serial.is_some()),
                        auto_model: matched.filter(|a| a.device != d.id).map(|a| a.device.clone()),
                        auto_number: matched.and_then(|a| a.serial.clone()),
                        overlap,
                        mode: matched.map(|a| a.mode).unwrap_or_default(),
                        always: matched.is_some_and(|a| a.always(watching)),
                        returning: !here && missed.contains_key(slot),
                        error: (!here && !elsewhere && (matched.is_some() || missed.contains_key(slot))).then(|| failed.get(slot).map(|(why, _)| why.clone())).flatten(),
                        history: tracks.get(slot).map(|t| t.history.clone()).unwrap_or_default(),
                        naming: Some(api::DeviceNaming { model_title, model_name, model_kind, instance_name, serial }),
                        no_force_feedback,
                        pad: crate::catalog::pad_family(&d.id),
                    }
                };
                // Chosen devices that are not plugged into the relay (or it is offline).
                let missing = rules
                    .iter()
                    .filter(|a| !keys.iter().any(|(slot, key)| {
                        key.matches(slot, a)
                            || tracks.get(slot).filter(|t| attached.contains_key(slot) || t.is(key)).and_then(|t| t.origin.as_ref()).is_some_and(|k| k.matches(slot, a))
                    }))
                    .map(|a| {
                        let mut names = cfg.device_name.iter().filter(|n| {
                            n.relay == r.id && n.device == a.device && match &a.serial {
                                // The name given to that very device.
                                Some(serial) => n.serial.as_ref() == Some(serial),
                                None => a.port.as_ref() == Some(&n.port)
                                    && n.serial.as_ref().is_none_or(|serial| {
                                        !devices.iter().any(|d| d.id == n.device && d.serial.as_ref() == Some(serial))
                                    }),
                            }
                        });
                        let named = names.clone().find(|n| n.serial.is_none())
                            .or_else(|| names.next().filter(|_| names.next().is_none()));
                        // A rule made while the device was away has no title; the catalog may know it.
                        let title = named.map(|n| n.name.clone())
                            .or_else(|| cfg.model_label(&a.device).and_then(|l| l.name.clone()))
                            .or_else(|| a.title.clone())
                            .or_else(|| catalog::catalog_title(&a.device))
                            .unwrap_or_else(|| a.device.clone());
                        api::Missing {
                            id: a.device.clone(),
                            title,
                            kind: cfg.model_label(&a.device).and_then(|l| l.kind).or_else(|| catalog::catalog_kind(&a.device)),
                            port: a.port.clone(),
                            serial: a.serial.clone(),
                            ambiguous: a.serial.as_ref().is_some_and(|sn| devices.iter().any(|d|
                                d.id == a.device && d.serial.as_deref().is_some_and(|s| s.trim() == sn))),
                            named: named.map(|n| api::MissingName { port: n.port.clone(), serial: n.serial.clone() }),
                        }
                    })
                    .collect();
                api::RelayStatus {
                    free_only: snap.is_some_and(|s| s.free_only),
                    no_manage: snap.is_some_and(|s| s.no_manage),
                    id: r.id.clone(),
                    name: r.name.clone(),
                    address: r.address.clone(),
                    online: snap.is_some(),
                    version: snap.map(|s| s.version.clone()),
                    bluetooth: snap.is_some_and(|s| s.bluetooth),
                    pairing_required: snap.is_none() && errors.get(&r.id).is_some_and(|e| e.pairing_required),
                    hung_up: snap.is_none() && errors.get(&r.id).is_some_and(|e| e.hung_up),
                    wake: if snap.is_some() { None } else { self.wake_state(r) },
                    error: if snap.is_some() { None } else { errors.get(&r.id).map(|e| e.message.clone()) },
                    trouble: errors.get(&r.id).filter(|_| snap.is_none()).and_then(|e| e.trouble),
                    gone_since: errors.get(&r.id).filter(|_| snap.is_none()).and_then(|e| e.gone_since),
                    latency: snap.and(rtt.get(&r.id)).and_then(|s| api::Latency::of(&s.iter().copied().collect::<Vec<_>>())),
                    devices: devices.iter().zip(&keys).map(status).collect(),
                    missing,
                }
            })
            .collect();
        api::Status { host: self.name.clone(), version: proto::VERSION.into(), session: self.session.load(Ordering::SeqCst), sessions, watching, bluetooth: cfg!(any(target_os = "linux", windows)), screens: cfg!(target_os = "linux"), tests: cfg!(any(target_os = "linux", windows)), update: self.update.lock().unwrap().clone(), relays, ports, quitting: self.quitting.load(Ordering::SeqCst), automations: self.doing(), automations_changed: self.automations_changed() }
    }
}
