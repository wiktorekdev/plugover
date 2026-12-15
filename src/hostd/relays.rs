//! Watching paired relays: one thread per relay keeps its snapshot and latency, finds it again
//! when it moves, and notes which handshake it answers.

use super::*;

impl Daemon {
    pub(super) fn watch(self: &Arc<Self>, id: String) {
        if !self.watched.lock().unwrap().insert(id.clone()) {
            return;
        }
        let me = self.clone();
        thread::spawn(move || {
            let mut was_online = false;
            // Tries since the relay last answered, and when it was last looked up over mDNS.
            let (mut fails, mut browsed) = (0u32, None::<Instant>);
            loop {
                let Some(relay) = me.relay(&id) else {
                    // Checked again under the lock: a pairing that comes in now must find this
                    // thread still running, or no thread at all.
                    let mut watched = me.watched.lock().unwrap();
                    if me.relay(&id).is_some() {
                        continue;
                    }
                    watched.remove(&id);
                    return;
                };
                let result = host::watch(
                    &relay,
                    |snap| {
                        if !was_online {
                            eprintln!("{} is online at {}", relay.name, relay.address);
                            me.push_event("relay", "Relay online", json!({
                                "slot": null, "relay": relay.name, "address": relay.address, "version": snap.version,
                                "available": snap.devices.iter().filter(|d| d.identity.blocked.is_none()).count(),
                                "total": snap.devices.len(),
                            }));
                            was_online = true;
                        }
                        fails = 0;
                        me.errors.lock().unwrap().remove(&id);
                        me.live.lock().unwrap().insert(id.clone(), snap);
                        me.reconcile();
                        me.relay(&id).is_some()
                    },
                    |d| {
                        let mut rtt = me.rtt.lock().unwrap();
                        let samples = rtt.entry(id.clone()).or_default();
                        if samples.len() == SAMPLES {
                            samples.pop_front();
                        }
                        samples.push_back(d);
                    },
                );
                me.live.lock().unwrap().remove(&id);
                me.rtt.lock().unwrap().remove(&id);
                if me.relay(&id).is_none() {
                    continue;
                }
                let pairing_required = result.as_ref().err()
                    .and_then(|e| e.downcast_ref::<std::io::Error>())
                    .and_then(|e| e.get_ref())
                    .is_some_and(|e| e.is::<proto::Unpaired>());
                let why = result.err().map_or("the relay stopped answering".to_string(), |e| format!("{e:#}"));
                if was_online {
                    eprintln!("{} went offline: {why}", relay.name);
                    me.push_event("error", format!("Relay offline · {why}"), json!({
                        "slot": null, "relay": relay.name, "address": relay.address,
                    }));
                    was_online = false;
                }
                me.errors.lock().unwrap().insert(id.clone(), RelayError { message: why, pairing_required });
                // A relay that restarts (an update, say) is back at its address within a second or
                // two; looking it up over mDNS takes 3 s and is for one that moved. One that stays
                // away (switched off) is still tried every few seconds, but looked up less often.
                fails += 1;
                let browse_every = if fails < 30 { Duration::ZERO } else { Duration::from_secs(60) };
                if fails <= 5 {
                    thread::sleep(Duration::from_millis(500));
                } else {
                    if browsed.is_none_or(|at| at.elapsed() >= browse_every) {
                        me.rediscover(&id);
                        browsed = Some(Instant::now());
                    }
                    // Spread out, so hosts that lost the relay together do not all knock at once.
                    thread::sleep(Duration::from_millis(2000 + 4 * u64::from(crate::auth::random::<1>()[0])));
                }
            }
        });
    }

    /// The relay may be somewhere else now: back at the name it was paired by (the host left the
    /// LAN where mDNS found it), or at a new address that mDNS knows by its id. Anyone can
    /// announce that id, so an address is kept only once the relay there proves it has the
    /// pairing key (its first snapshot decrypts).
    pub(super) fn rediscover(&self, id: &str) {
        let Some(relay) = self.relay(id) else { return };
        if let Some(name) = relay.named.clone().filter(|n| *n != relay.address)
            && self.moved(&relay, name)
        {
            return;
        }
        let Ok(found) = discovery::browse(Duration::from_secs(3)) else { return };
        let Some(f) = found.iter().find(|f| f.id == id) else { return };
        // Relays announce every interface address (docker bridges, VPNs); most never answer.
        let answering = f.addresses.iter().filter(|a| std::net::TcpStream::connect_timeout(a, Duration::from_millis(800)).is_ok());
        for addr in answering.map(|a| a.to_string()).filter(|a| *a != relay.address) {
            if self.moved(&relay, addr) {
                return;
            }
        }
    }

    /// Keeps `addr` for the relay if the relay there proves itself.
    fn moved(&self, relay: &PairedRelay, addr: String) -> bool {
        let there = PairedRelay { address: addr.clone(), ..relay.clone() };
        let mut proven = false;
        let _ = host::watch(&there, |snap| { proven = snap.relay_id == relay.id; false }, |_| {});
        if proven {
            let mut current = self.cfg.lock().unwrap();
            let mut cfg = current.clone();
            if let Some(r) = cfg.relay.iter_mut().find(|r| r.id == relay.id && r.key == relay.key) {
                eprintln!("{} moved to {addr}", r.name);
                r.address = addr;
                if let Err(e) = self.commit(&mut current, cfg) {
                    eprintln!("could not save the new relay address: {e:#}");
                    return false;
                }
            }
        }
        proven
    }
}
