//! Keyboards and mice passed into a stream's own screen (see `crate::route`).

use super::*;

impl Daemon {
    /// While a stream runs and a gamescope is up, passes the keyboards and mice plugged in here
    /// into it (see `route`); otherwise leaves them to the desktop. The caller holds `reconciling`.
    #[cfg(target_os = "linux")]
    pub(super) fn route(&self) {
        use crate::route;
        let screens = if self.session.load(Ordering::SeqCst) { route::screens(&self.runtime) } else { Vec::new() };
        let wanted: Vec<(PathBuf, Slot, route::Kind)> = if screens.is_empty() {
            Vec::new()
        } else {
            let (cfg, live, attached) = (self.cfg.lock().unwrap(), self.live.lock().unwrap(), self.attached.lock().unwrap());
            let stays = |(relay, busid): &Slot| {
                live.get(relay).and_then(|s| s.devices.iter().find(|d| d.busid == *busid)).is_some_and(|d| cfg.desktop.contains(&d.id))
            };
            attached
                .iter()
                .filter(|(slot, _)| !stays(slot))
                .flat_map(|(slot, a)| route::nodes(&self.sys, &slot.1, a.port, a.devid).into_iter().map(|(node, kind)| (node, slot.clone(), kind)))
                .collect()
        };
        let (mut routes, mut unrouted) = (self.routes.lock().unwrap(), self.unrouted.lock().unwrap());
        let ended: Vec<PathBuf> =
            routes.iter().filter(|(node, (_, f))| f.finished() || !wanted.iter().any(|w| w.0 == **node)).map(|(node, _)| node.clone()).collect();
        for node in ended {
            let Some((slot, f)) = routes.remove(&node) else { continue };
            let (by_itself, into) = (f.finished(), f.screen());
            let why = f.stop();
            match (by_itself, why) {
                (true, Some(why)) => {
                    if unrouted.get(&node).is_none_or(|(_, old, _)| *old != why) {
                        eprintln!("could not pass {} ({}) into the stream: {why}", slot.1, node.display());
                    }
                    unrouted.insert(node, (slot, why, Instant::now()));
                }
                // Unplugged, or the stream is over.
                _ if into.is_some() => eprintln!("{} ({}) is back with the desktop", slot.1, node.display()),
                _ => {}
            }
        }
        unrouted.retain(|node, _| wanted.iter().any(|w| w.0 == *node));
        for (node, slot, kind) in wanted {
            if routes.contains_key(&node) || unrouted.get(&node).is_some_and(|(_, _, at)| at.elapsed() < RETRY) {
                continue;
            }
            if !unrouted.contains_key(&node) {
                eprintln!("passing {} ({}) into the stream's own screen", slot.1, node.display());
            }
            routes.insert(node.clone(), (slot, route::Forward::start(node, kind, screens.clone())));
        }
    }

    /// Where the keyboard or mouse of the device on `slot` goes while a stream runs on its own
    /// screen, and why it cannot, if it cannot.
    pub(super) fn routing(&self, slot: &Slot) -> (Option<String>, Option<String>) {
        #[cfg(target_os = "linux")]
        {
            let into = self.routes.lock().unwrap().values().filter(|(s, _)| s == slot).find_map(|(_, f)| f.screen());
            let why = self.unrouted.lock().unwrap().values().find(|(s, _, _)| s == slot).map(|(_, why, _)| why.clone());
            (into, why)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = slot;
            (None, None)
        }
    }
}
