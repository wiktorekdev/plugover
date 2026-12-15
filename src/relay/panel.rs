//! The local panel runs in a separate process. Publish just host IDs and their ports,
//! only when they change. A service lock makes stale data after a crash unambiguous.
use super::Relay;
use crate::state;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

#[derive(Default, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Connections {
    #[serde(default)]
    pub online: BTreeSet<String>,
    #[serde(default)]
    pub loans: BTreeMap<String, String>,
}

pub(crate) fn read(path: &Path) -> Option<Connections> {
    let lock = File::open(path.with_extension("live.lock")).ok()?;
    if !matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock)) {
        return None;
    }
    state::load(&path.with_extension("live.toml")).ok()
}

pub(super) struct Publisher {
    path: PathBuf,
    _lock: File,
    last: Connections,
}

impl Publisher {
    pub(super) fn start(path: &Path) -> anyhow::Result<Self> {
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let lock = opts.open(path.with_extension("live.lock"))?;
        lock.try_lock()?;
        let path = path.with_extension("live.toml");
        let last = Connections::default();
        state::save(&path, &last)?;
        Ok(Self {
            path,
            _lock: lock,
            last,
        })
    }

    pub(super) fn refresh(&mut self, relay: &Relay) {
        let online = relay.watchers.lock().unwrap().keys().cloned().collect();
        let loans = relay
            .lent
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, l)| l.live && !l.taken)
            .map(|(bus, loan)| (bus.clone(), loan.host_id.clone()))
            .collect();
        let next = Connections { online, loans };
        if next != self.last && state::save(&self.path, &next).is_ok() {
            self.last = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_running_relay_reports_its_connections() {
        let dir = std::env::temp_dir().join(format!("plugover-panel-{}", std::process::id()));
        let path = dir.join("relay.toml");
        let relay = Relay::open(dir.join("sys"), path.clone()).unwrap();
        let mut status = Publisher::start(&path).unwrap();
        let pc = state::PairedHost {
            id: "abcd".into(),
            name: "PC".into(),
            key: "private".into(),
        };
        relay.watchers.lock().unwrap().insert(pc.id.clone(), 1);
        relay.claim("1-2", &pc, None, true).unwrap();
        status.refresh(&relay);
        let live = read(&path).unwrap();
        assert!(live.online.contains("abcd"));
        assert_eq!(live.loans["1-2"], "abcd");
        assert!(
            !std::fs::read_to_string(&status.path)
                .unwrap()
                .contains("private")
        );
        drop(status);
        assert!(read(&path).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
