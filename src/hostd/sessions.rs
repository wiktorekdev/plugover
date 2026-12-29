//! Streams: the leases sources hold, the host apps that are probed, and what a stream starting
//! or ending changes.

use super::*;

/// Whether a host app listens on its port here, so it is running.
fn answers(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).is_ok()
}

impl Daemon {
    /// Something here reports streams: a source holds a lease or spoke recently, or, for a while
    /// after a restart, one did before. One that streamed here and was turned off counts too:
    /// devices that follow streams would otherwise stay, or come back, for good.
    pub(super) fn watching(&self) -> bool {
        // An expired plugin lease must not make Auto switch to permanent lending a few
        // seconds later. Wait for the next plugin report or a daemon restart.
        let turned_off = {
            let mut cfg = self.cfg.lock().unwrap();
            let ignored = cfg.ignored.clone();
            cfg.remembered_sources().iter().any(|s| ignored.contains(s))
        };
        turned_off
            || !self.sessions().is_empty()
            || self.plugin_expired.load(Ordering::SeqCst)
            || self.heard.lock().unwrap().values().any(|at| at.elapsed() < WATCH)
            || (self.started.elapsed() < WATCH && !self.cfg.lock().unwrap().remembered_sources().is_empty())
    }

    pub(super) fn set_session(&self, source: &str, active: bool, ttl: Option<Duration>) {
        let _pass = self.reconciling.lock().unwrap();
        if self.ignores(source) {
            return;
        }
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
        if source == "punktfunk" {
            self.plugin_expired.store(false, Ordering::SeqCst);
        }
        if active {
            leases.insert(source.to_string(), ttl.map(|t| Instant::now() + t));
        } else {
            leases.remove(source);
        }
        drop(leases);
        self.apply_session();
    }

    pub(crate) fn ignores(&self, source: &str) -> bool {
        self.cfg.lock().unwrap().ignored.iter().any(|s| s == source)
    }

    /// Stops listening to a source, which also ends its stream here, or listens to it again.
    pub(crate) fn set_ignored(&self, source: &str, ignore: bool) -> Result<()> {
        let _pass = self.reconciling.lock().unwrap();
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        next.ignored.retain(|s| s != source);
        if ignore {
            next.ignored.push(source.to_string());
        }
        self.commit(&mut current, next)?;
        drop(current);
        self.record("stream", format!("{source} detection {}", if ignore { "disabled" } else { "enabled" }), None);
        if ignore {
            self.heard.lock().unwrap().remove(source);
            self.leases.lock().unwrap().remove(source);
            self.apply_session();
        }
        Ok(())
    }

    /// Follows a host app through its commands, adding them if they are missing. True if the app is
    /// running without them, so it has to restart first. Turning it off only ignores it, which
    /// leaves the commands in place and needs no restart either way.
    pub(crate) fn follow_hook(&self, host: &crate::sunshine::Host, exe: &Path) -> Result<bool> {
        let _pass = self.reconciling.lock().unwrap();
        let source = &host.name;
        let before = fs::read_to_string(&host.config)?;
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        next.ignored.retain(|s| s != source);
        let port = crate::sunshine::port(&before);
        next.watch.insert(source.clone(), port);
        if !next.remembered_sources().contains(source) {
            next.remembered_sources().push(source.clone());
        }
        let changed = crate::sunshine::hook(host, exe, true)?;
        if let Err(e) = self.commit(&mut current, next) {
            if changed {
                fs::write(&host.config, before).context("could not restore the streaming app configuration")?;
            }
            return Err(e);
        }
        drop(current);
        self.heard.lock().unwrap().insert(source.clone(), Instant::now());
        self.refresh_apps.store(true, Ordering::SeqCst);
        self.record("stream",format!("{source} detection enabled"),None);
        Ok(changed && answers(port))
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
                if self.ignores(source) {
                    continue;
                }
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
                if answers(port) {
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
        let now = Instant::now();
        leases.retain(|source, until| {
            let expired = until.is_some_and(|u| now >= u);
            if expired && source == "punktfunk" {
                self.plugin_expired.store(true, Ordering::SeqCst);
            }
            !expired
        });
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
