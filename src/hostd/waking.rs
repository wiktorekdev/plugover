//! Waking senders that sleep: when someone asks, and once when something here starts to want a
//! device of theirs (a stream, an automation, Auto being turned on, this computer starting). One
//! put to sleep while nothing changes here is left alone.

use super::*;
use crate::{api::Wake, wake};

/// When the packet goes out again while the sender does not answer. It can get lost, and a computer
/// that was just falling asleep does not hear the first.
const AGAIN: [u64; 5] = [0, 1, 3, 6, 10];
/// How long a computer may take to answer.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Waking {
    /// What the rules wanted when last looked at: relay, device, port and serial number.
    wanted: HashSet<(String, String, Option<String>, Option<String>)>,
    /// Relays something started to want and that have not answered yet.
    due: HashSet<String>,
    /// Since when relays are being woken. Forgotten once they answer.
    since: HashMap<String, Instant>,
}

impl Waking {
    pub(super) fn answered(&mut self, relay: &str) {
        self.due.remove(relay);
        self.since.remove(relay);
    }

    /// The relays to wake now, when the rules want devices of `wanted`.
    fn due(&mut self, wanted: HashSet<(String, String, Option<String>, Option<String>)>, asleep: impl Fn(&str) -> bool) -> Vec<String> {
        self.due.extend(wanted.difference(&self.wanted).map(|w| w.0.clone()));
        // No longer wanted, no longer woken.
        self.due.retain(|r| wanted.iter().any(|w| w.0 == *r));
        self.wanted = wanted;
        let now: Vec<String> = self.due.iter().filter(|r| asleep(r)).cloned().collect();
        self.due.retain(|r| !now.contains(r));
        now
    }
}

impl Daemon {
    /// Notes what the rules want, and wakes the senders of what is new among it.
    pub(super) fn wake_wanted(self: &Arc<Self>) {
        let (session, watching) = (self.session.load(Ordering::SeqCst), self.watching());
        let (wanted, known): (HashSet<_>, HashSet<String>) = {
            let cfg = self.cfg.lock().unwrap();
            (
                self.rules(&cfg).into_iter().filter(|a| session || a.always(watching)).map(|a| (a.relay, a.device, a.port, a.serial)).collect(),
                cfg.relay.iter().filter(|r| !r.wake.is_empty()).map(|r| r.id.clone()).collect(),
            )
        };
        let due = {
            let (live, errors) = (self.live.lock().unwrap(), self.errors.lock().unwrap());
            // One that was not tried yet may well be awake.
            self.waking.lock().unwrap().due(wanted, |r| {
                known.contains(r) && !live.contains_key(r) && errors.get(r).is_some_and(|e| !e.hung_up && !e.pairing_required)
            })
        };
        for relay in due {
            if let Err(e) = self.wake(&relay) {
                eprintln!("{e:#}");
            }
        }
    }

    pub(super) fn wake(self: &Arc<Self>, id: &str) -> Result<()> {
        let relay = self.relay(id).context("Sender no longer paired")?;
        if self.live.lock().unwrap().contains_key(id) {
            return Ok(());
        }
        anyhow::ensure!(!relay.wake.is_empty(), "{} cannot be woken over the network: it was not on a cable, or its network card cannot do it, when it was last here", relay.name);
        wake::call(&relay.wake).with_context(|| format!("Could not wake {}", relay.name))?;
        eprintln!("waking {}", relay.name);
        let since = Instant::now();
        self.waking.lock().unwrap().since.insert(id.into(), since);
        let (me, id) = (self.clone(), id.to_string());
        thread::spawn(move || {
            for wait in AGAIN.windows(2).map(|w| w[1] - w[0]) {
                thread::sleep(Duration::from_secs(wait));
                if me.waking.lock().unwrap().since.get(&id) != Some(&since) {
                    return;
                }
                let _ = wake::call(&relay.wake);
            }
        });
        Ok(())
    }

    /// Keeps what the relay says it can be woken by, for when it sleeps.
    pub(super) fn keep_wake(&self, id: &str, wake: &[String]) {
        let mut current = self.cfg.lock().unwrap();
        if !current.relay.iter().any(|r| r.id == id && r.wake != wake) {
            return;
        }
        let mut next = current.clone();
        next.relay.iter_mut().filter(|r| r.id == id).for_each(|r| r.wake = wake.to_vec());
        if let Err(e) = self.commit(&mut current, next) {
            eprintln!("could not note how to wake a sender: {e:#}");
        }
    }

    pub(super) fn wake_state(&self, relay: &PairedRelay) -> Option<Wake> {
        match self.waking.lock().unwrap().since.get(&relay.id) {
            Some(at) if at.elapsed() < PATIENCE => Some(Wake::Waking),
            Some(_) => Some(Wake::Failed),
            None => (!relay.wake.is_empty()).then_some(Wake::Ready),
        }
    }
}

#[cfg(test)]
#[test]
fn a_sender_is_woken_once_when_something_starts_to_want_it() {
    let want = |relays: &[&str]| relays.iter().map(|r| (r.to_string(), "046d:c24f".to_string(), None, None)).collect::<HashSet<_>>();
    let mut w = Waking::default();
    assert!(w.due(want(&["a"]), |_| false).is_empty(), "it may be awake");
    assert_eq!(w.due(want(&["a"]), |_| true), ["a"]);
    assert!(w.due(want(&["a"]), |_| true).is_empty(), "put to sleep again, it is left alone");
    assert!(w.due(want(&[]), |_| true).is_empty());
    assert_eq!(w.due(want(&["a"]), |_| true), ["a"], "the next stream");
    w.due(want(&["a", "b"]), |_| false);
    w.answered("b");
    assert!(w.due(want(&["a", "b"]), |_| true).is_empty(), "it was awake");
    w.due(want(&["a", "b", "c"]), |_| false);
    assert!(w.due(want(&["a"]), |_| true).is_empty(), "the stream ended first");
}
