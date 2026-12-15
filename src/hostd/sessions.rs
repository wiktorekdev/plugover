//! Streams: the leases sources hold, the host apps that are probed, and what a stream starting
//! or ending changes.

use super::*;

impl Daemon {
    /// Something here reports streams: a source holds a lease or spoke recently, or, for a while
    /// after a restart, one did before.
    pub(super) fn watching(&self) -> bool {
        !self.sessions().is_empty()
            || self.heard.lock().unwrap().values().any(|at| at.elapsed() < WATCH)
            || (self.started.elapsed() < WATCH && !self.cfg.lock().unwrap().remembered_sources().is_empty())
    }

    pub(super) fn set_session(&self, source: &str, active: bool, ttl: Option<Duration>) {
        let _pass = self.reconciling.lock().unwrap();
        self.heard.lock().unwrap().insert(source.to_string(), Instant::now());
        {
            let mut cfg = self.cfg.lock().unwrap();
            if !cfg.remembered_sources().iter().any(|s| s == source) {
                let mut next = cfg.clone();
                next.remembered_sources().push(source.to_string());
                if let Err(e) = self.commit(&mut cfg, next) {
                    eprintln!("could not note {source} as a stream source: {e:#}");
                }
            }
        }
        let mut leases = self.leases.lock().unwrap();
        if active {
            leases.insert(source.to_string(), ttl.map(|t| Instant::now() + t));
        } else {
            leases.remove(source);
        }
        drop(leases);
        self.apply_session();
    }

    /// Apply a local change without restarting the daemon or interrupting another app.
    pub(crate) fn configure_hook(&self, host: &crate::sunshine::Host, exe: &Path, enable: bool) -> Result<()> {
        let _pass = self.reconciling.lock().unwrap();
        let source = &host.name;
        anyhow::ensure!(!self.sessions().contains(source), "End this stream before changing its integration");
        let before = fs::read_to_string(&host.config)?;
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        if enable {
            next.watch.insert(source.clone(), crate::sunshine::port(&before));
            if !next.remembered_sources().contains(source) {
                next.remembered_sources().push(source.clone());
            }
        } else {
            next.watch.remove(source);
            next.remembered_sources().retain(|s| s != source);
        }
        let changed = crate::sunshine::hook(host, exe, enable)?;
        if let Err(e) = self.commit(&mut current, next) {
            if changed {
                fs::write(&host.config, before).context("could not restore the streaming app configuration")?;
            }
            return Err(e);
        }
        drop(current);
        if enable {
            self.heard.lock().unwrap().insert(source.clone(), Instant::now());
        } else {
            self.heard.lock().unwrap().remove(source);
        }
        self.refresh_apps.store(true, Ordering::SeqCst);
        self.record("stream",format!("{} integration {}", host.title(), if enable { "enabled" } else { "disabled" }),None);
        Ok(())
    }

    /// Checks the host apps of hooked sources: one that answers keeps its source watching; one that
    /// stopped answering mid-stream (it crashed, so its hook never said stop) ends its stream. Also
    /// follows the apps Plugover watches without a hook (Parsec, Steam Remote Play), and the clients
    /// of Sunshine and its forks, whose hook says nothing when the client goes away mid-game.
    pub(super) fn probe_hosts(&self) {
        let mut misses: HashMap<(String, u16), u32> = HashMap::new();
        let mut apps = crate::follow::find();
        loop {
            if self.refresh_apps.swap(false, Ordering::SeqCst) {
                apps.retain(|a| !a.hooked());
                apps.extend(crate::follow::find().into_iter().filter(|a| a.hooked()));
                misses.clear();
            }
            for app in &mut apps {
                if app.hooked() {
                    let source = app.source().to_string();
                    let held = self.leases.lock().unwrap().contains_key(&source);
                    if let Some(back) = app.client(held, AWAY) {
                        if back {
                            eprintln!("{}: the client is back", app.title());
                        } else {
                            eprintln!("{}: no client for {} s while the game runs; its stream is over here", app.title(), AWAY.as_secs());
                        }
                        self.set_session(&source, back, None);
                    }
                    continue;
                }
                let Some(streaming) = app.poll() else { continue };
                let source = app.source();
                let held = self.leases.lock().unwrap().contains_key(source);
                if streaming != held {
                    eprintln!("{} {}", app.title(), if streaming { "started a stream" } else { "stopped streaming" });
                    self.set_session(source, streaming, None);
                } else if self.cfg.lock().unwrap().remembered_sources().iter().any(|s| s == source) {
                    // An app that streamed here before keeps this host watching while it can be asked.
                    // Only having it installed does not: Steam is on nearly every gaming PC.
                    self.heard.lock().unwrap().insert(source.to_string(), Instant::now());
                }
            }
            let watch = self.cfg.lock().unwrap().watch.clone();
            for (source, port) in watch {
                let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok() {
                    self.heard.lock().unwrap().insert(source.clone(), Instant::now());
                    misses.remove(&(source, port));
                    continue;
                }
                self.missed_probe(&source, port, misses.entry((source.clone(), port)).or_default());
            }
            thread::sleep(PROBE);
        }
    }

    pub(super) fn missed_probe(&self, source: &str, port: u16, misses: &mut u32) {
        *misses = misses.saturating_add(1);
        // The source can acquire a lease after we crossed the threshold.
        if *misses < PROBE_MISSES || !self.leases.lock().unwrap().contains_key(source) {
            return;
        }
        let _pass = self.reconciling.lock().unwrap();
        if self.cfg.lock().unwrap().watch.get(source) != Some(&port) {
            return;
        }
        if self.leases.lock().unwrap().remove(source).is_some() {
            eprintln!("{source} stopped answering on port {port}; its stream is over");
            self.apply_session();
        }
    }

    /// Sources whose lease holds, dropping the ones that ran out.
    pub(super) fn sessions(&self) -> Vec<String> {
        let mut leases = self.leases.lock().unwrap();
        leases.retain(|_, until| until.is_none_or(|u| Instant::now() < u));
        let mut held: Vec<String> = leases.keys().cloned().collect();
        held.sort();
        held
    }

    /// Starts or ends the stream when the leases say so. The caller holds `reconciling`.
    pub(super) fn apply_session(&self) {
        let active = !self.sessions().is_empty();
        // Sources repeat the current state now and then; only a change does anything.
        if self.session.swap(active, Ordering::SeqCst) == active {
            return;
        }
        self.record("stream",if active { "Stream started" } else { "Stream ended" },None);
        self.failed.lock().unwrap().clear();
        if active {
            self.held.lock().unwrap().clear();
            return;
        }
        let watching = self.watching();
        let slots: Vec<Slot> = self.attached.lock().unwrap().keys().cloned().collect();
        let going: Vec<Slot> = slots.into_iter().filter(|s| !self.stays(s, watching)).collect();
        self.unplug(|slot| going.contains(slot));
    }
}
