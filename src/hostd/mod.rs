//! The host daemon: keeps a live view of every paired relay, plugs the devices you chose in
//! while a stream runs (and again after a dropout), and answers the punktfunk plugin and the
//! CLI with one JSON object per line: over a socket file on Linux; on Windows over loopback TCP
//! with a token for the CLI and a named pipe for the plugin.

use crate::{
    api, catalog, discovery, host,
    proto::{self, Snapshot},
    state::{self, AutoRule, HostConfig, PairedRelay},
    vhci,
};

#[cfg(any(target_os = "linux", windows))]
mod automate;
mod identity;
use identity::{DeviceKey, Returned, unique_serial};
mod reconcile;
mod relays;
#[cfg(any(target_os = "linux", windows))]
mod remember;
mod requests;
mod routing;
mod serve;
mod sessions;
mod status;
mod waking;
#[cfg(test)]
mod tests;

pub use serve::{ask, call, parse, reply};
#[cfg(any(target_os = "linux", windows))]
use remember::Remembered;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Round trips kept per relay for its latency.
const SAMPLES: usize = 10;
/// A device that failed to connect is tried again after this long, not on every snapshot.
const RETRY: Duration = Duration::from_secs(5);
/// How long after a start what was plugged in before may take to come back.
#[cfg(windows)]
const RESUME: Duration = Duration::from_secs(60);
/// How long a relay may take to notice that a device was unplugged here.
const LEAVING: Duration = Duration::from_secs(5);
/// How long after a device vanished one with the same maker on its port counts as the same one.
const FOLLOW: Duration = Duration::from_secs(20);
/// A source that reported streams this recently still watches them, so devices in auto mode
/// connect only during streams. punktfunk's plugin reports every 10 s.
const WATCH: Duration = Duration::from_secs(60);
/// How often the host apps of hooked sources are checked, and how many checks in a row they may
/// miss before their stream counts as over.
const PROBE: Duration = Duration::from_secs(5);
const PROBE_MISSES: u32 = 3;
/// How long Sunshine and its forks may stream a game with no client before devices go back, so a
/// short dropout or a minimized Moonlight does not pull a wheel out mid-race.
const AWAY: Duration = Duration::from_secs(60);

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Status,
    Discover,
    /// `code` is what `plugover code` printed on the relay.
    Pair { address: String, code: String },
    Forget { relay: String },
    /// Wake a sender that sleeps.
    Wake { relay: Option<String> },
    /// Pass `device` (vendor:product) through whenever a stream runs; with `port`, only the one
    /// plugged in there; with `serial`, only the one with that serial number, wherever it is.
    Auto {
        relay: Option<String>,
        device: String,
        on: bool,
        #[serde(default)]
        port: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        serial: Option<String>,
        /// When it connects; left out, an existing rule keeps its mode and a new one is auto.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<state::Mode>,
    },
    /// Names a model, or corrects its kind; neither removes the label.
    Label {
        device: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        kind: Option<catalog::Kind>,
    },
    /// Names one device. A missing or empty name removes its override.
    DeviceName {
        relay: String,
        device: String,
        busid: String,
        #[serde(default)]
        serial: Option<String>,
        #[serde(default)]
        name: Option<String>,
    },
    /// Keep the keyboard and mouse of `device` (vendor:product) with this computer's desktop when
    /// a stream runs the game on a screen of its own, or let them go there again.
    Desktop { device: String, on: bool },
    /// Plug a device in now; with `take`, first take it over from the host that has it.
    Attach {
        relay: Option<String>,
        busid: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        take: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_owner: Option<String>,
    },
    Detach { relay: Option<String>, busid: String },
    /// What the controls of a device plugged in here read now (`inputs`).
    Inputs { relay: Option<String>, busid: String },
    RenameRelay { relay: String, name: String },
    BtReconnect { relay: String, address: String, on: bool },
    Measure { relay: String, busid: String, node: usize },
    BtDisconnect { relay: Option<String>, address: String },
    /// Bluetooth on the relay: look for input devices, pair one, or forget one. Each answers with
    /// the devices the relay knows.
    BtScan { relay: Option<String>, seconds: u64 },
    BtPair { relay: Option<String>, address: String },
    BtForget { relay: Option<String>, address: String },
    /// What the window asks beyond the devices: updates, diagnostics, streaming apps (`desktop`).
    App { action: String, #[serde(default)] body: Value },
    /// The automations here; with `set`, these from now on.
    Automations {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set: Option<Vec<crate::automations::Automation>>,
    },
    /// Starts an automation now, or with `on` false ends it. A `trial` shortens waits, leaves the
    /// computer on, and puts things back when it is ended.
    Automation {
        id: u32,
        on: bool,
        #[serde(default)]
        trial: bool,
    },
    /// Return every device and stop until Plugover is started again.
    Quit,
    /// A stream started or stopped. Each `source` (the punktfunk plugin, a host app's hook, the
    /// CLI) holds its own lease; a stream runs while any lease does. With `ttl` (seconds) a lease
    /// ends by itself unless renewed, for sources that may die without saying stop. With `port`,
    /// the source's host app listens there while it runs: the source counts as watching streams
    /// while it answers, and its lease ends when it stops answering (the app crashed mid-stream).
    Session {
        active: bool,
        #[serde(default = "punktfunk")]
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ttl: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
    },
}

/// Who sent a session request that names no source: the punktfunk plugin.
fn punktfunk() -> String {
    "punktfunk".into()
}

type Slot = (String, String); // (relay id, busid)
/// A device `reconcile` plugs in.
struct Plug {
    relay: PairedRelay,
    busid: String,
    key: DeviceKey,
    kind: catalog::Kind,
    risk: Option<catalog::Risk>,
    /// It stays outside streams.
    always: bool,
    /// It was connected by hand before the connection broke.
    by_hand: bool,
}

fn device_name<'a>(
    names: &'a [state::DeviceName],
    relay: &str,
    device: &proto::DeviceInfo,
    devices: &[proto::DeviceInfo],
) -> (Option<String>, Option<&'a state::DeviceName>) {
    let named = |serial| names.iter().find(|n| n.matches(relay, &device.id, &device.busid, serial));
    if let Some(name) = named(None) {
        return (None, Some(name));
    }
    let serial = unique_serial(device, devices);
    let name = serial.as_deref().and_then(|serial| named(Some(serial)));
    (serial, name)
}

/// Whether `d` should be plugged in here now, given its rules, and if so whether it stays outside
/// streams. A device that switched modes keeps the rule it was chosen by. Without a rule, one that
/// came back with another id is followed in the mode the one before it had.
fn wanted(rules: &[AutoRule], slot: &Slot, key: &DeviceKey, d: &proto::DeviceInfo, track: Option<&Track>, session: bool, watching: bool) -> Option<bool> {
    let always = if let Some(rule) = key.active_rule(slot, rules, track.filter(|t| t.is(key))) {
        rule.always(watching)
    } else {
        let previous = track.filter(|t| t.follows(d))?;
        let original = previous.origin.clone().unwrap_or_else(|| previous.key());
        original.rule(slot, rules).map_or(previous.always, |a| a.always(watching))
    };
    (session || always).then_some(always)
}

struct RelayError {
    message: String,
    pairing_required: bool,
    hung_up: bool,
    trouble: Option<api::Trouble>,
    gone_since: Option<u64>,
}

/// What happened to one device while the daemon runs.
#[derive(Default)]
struct Track {
    /// vendor:product it had when it was last plugged in here.
    id: String,
    /// Identity that selected this device before a driver switched its product id.
    origin: Option<DeviceKey>,
    /// Its serial number then, if it has one.
    serial: Option<String>,
    /// What kind of device it was then, when known.
    kind: Option<catalog::Kind>,
    /// When it last vanished while plugged in.
    dropped: Option<Instant>,
    /// It was plugged in to stay outside streams too; a device that follows it does as well.
    always: bool,
    /// Its sender said that someone there took it back, which `held` has noted.
    recalled: bool,
    history: api::History,
}

impl Track {
    /// Wheels such as the G29 come back with another product id when their driver switches
    /// them to another mode; a device that vanished and is back on its port is followed. A serial
    /// number, when both have one, decides; without, the same maker on the same port does, as
    /// long as it is the same kind of device (a wheel in another mode is still a wheel, a mouse
    /// plugged in instead is not).
    fn follows(&self, d: &proto::DeviceInfo) -> bool {
        self.switched_to(&d.id, d.serial.as_deref(), d.identity.kind)
    }

    fn switched_to(&self, id: &str, serial: Option<&str>, kind: catalog::Kind) -> bool {
        let known = |k: catalog::Kind| k != catalog::Kind::Other;
        let same = match (&self.serial, serial) {
            (Some(was), Some(is)) => was == is.trim(),
            _ => self.id.get(..4) == id.get(..4) && self.kind.is_none_or(|k| !known(k) || !known(kind) || k == kind),
        };
        self.dropped.is_some_and(|at| at.elapsed() < FOLLOW) && self.id != id && same
    }
}

pub struct Daemon {
    sys: PathBuf,
    config_path: PathBuf,
    name: String,
    cfg: Mutex<HostConfig>,
    /// Latest snapshot per relay id; present means online.
    live: Mutex<HashMap<String, Snapshot>>,
    /// Why each offline relay is offline.
    errors: Mutex<HashMap<String, RelayError>>,
    /// Devices we plugged in, and the vhci port each one landed on.
    attached: Mutex<HashMap<Slot, vhci::Attachment>>,
    /// Detached by hand; not plugged back in until the next stream, or until you plug it in or
    /// turn it on again.
    held: Mutex<HashSet<Returned>>,
    /// When devices were unplugged here. Their relay goes on saying for a moment that this host has them.
    left: Mutex<HashMap<Slot, Instant>>,
    /// Plugged in by hand; stays until you unplug it or a stream ends.
    manual: Mutex<HashSet<Slot>>,
    /// Plugged in by hand until the connection broke, and since when their sender answers without
    /// having them. They come back by themselves (`missing_back`).
    missed: Mutex<HashMap<Slot, Option<Instant>>>,
    /// Why plugging a chosen device in failed, and when, while it keeps failing.
    failed: Mutex<HashMap<Slot, (String, Instant)>>,
    /// Latest round trips to each relay.
    rtt: Mutex<HashMap<String, VecDeque<Duration>>>,
    tracks: Mutex<HashMap<Slot, Track>>,
    watched: Mutex<HashSet<String>>,
    /// Sources that say a stream runs, and when their lease ends if they set one.
    leases: Mutex<HashMap<String, Option<Instant>>>,
    /// When each source last said anything about streams.
    heard: Mutex<HashMap<String, Instant>>,
    started: Instant,
    /// A newer release, from the daily look at GitHub.
    refresh_apps: AtomicBool,
    update: Mutex<Option<String>>,
    /// Set once, when Plugover quits: from then on nothing is plugged in.
    quitting: AtomicBool,
    /// Some lease holds, as last applied.
    session: AtomicBool,
    plugin_expired: AtomicBool,
    /// Keyboard and mouse nodes passed into a stream's own screen, by node.
    #[cfg(target_os = "linux")]
    routes: Mutex<HashMap<PathBuf, (Slot, crate::route::Forward)>>,
    /// Why passing a node on failed, and when, while it keeps failing.
    #[cfg(target_os = "linux")]
    unrouted: Mutex<HashMap<PathBuf, (Slot, String, Instant)>>,
    /// Where gamescope puts its sockets.
    #[cfg(target_os = "linux")]
    runtime: PathBuf,
    waking: Mutex<waking::Waking>,
    reconciling: Mutex<()>,
    #[cfg(any(target_os = "linux", windows))]
    automations: automate::Automations,
    /// What `remember` last wrote.
    #[cfg(any(target_os = "linux", windows))]
    remembered: Mutex<Option<Remembered>>,
    /// What an earlier run had plugged in and this one has not yet.
    #[cfg(windows)]
    resuming: Mutex<Vec<remember::Kept>>,
}

impl Daemon {
    pub fn open(sys: PathBuf, config_path: PathBuf) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            sys,
            #[cfg(any(target_os = "linux", windows))]
            automations: automate::Automations::load(&config_path),
            cfg: Mutex::new(state::load(&config_path)?),
            config_path,
            name: state::hostname(),
            live: Mutex::default(),
            errors: Mutex::default(),
            attached: Mutex::default(),
            held: Mutex::default(),
            left: Mutex::default(),
            manual: Mutex::default(),
            missed: Mutex::default(),
            failed: Mutex::default(),
            rtt: Mutex::default(),
            tracks: Mutex::default(),
            watched: Mutex::default(),
            waking: Mutex::default(),
            leases: Mutex::default(),
            heard: Mutex::default(),
            started: Instant::now(),
            refresh_apps: AtomicBool::new(false),
            update: Mutex::default(),
            quitting: AtomicBool::new(false),
            session: AtomicBool::new(false),
            plugin_expired: AtomicBool::new(false),
            #[cfg(target_os = "linux")]
            routes: Mutex::default(),
            #[cfg(target_os = "linux")]
            unrouted: Mutex::default(),
            #[cfg(target_os = "linux")]
            runtime: crate::route::runtime_dir(),
            reconciling: Mutex::default(),
            #[cfg(any(target_os = "linux", windows))]
            remembered: Mutex::default(),
            #[cfg(windows)]
            resuming: Mutex::default(),
        }))
    }

    pub fn run(self: Arc<Self>, socket: &Path) -> Result<()> {
        #[cfg(any(target_os = "linux", windows))]
        self.adopt();
        let ids: Vec<String> = self.cfg.lock().unwrap().relay.iter().map(|r| r.id.clone()).collect();
        for id in ids {
            self.watch(id);
        }
        // A receiver for the cable runs as root, with no desktop to tell.
        #[cfg(target_os = "linux")]
        let desktop = !crate::cable::on();
        #[cfg(not(target_os = "linux"))]
        let desktop = true;
        if desktop {
            crate::tray::start(self.clone());
            crate::alerts::start(self.clone());
        }
        #[cfg(any(target_os = "linux", windows))]
        self.automate();
        let probe = self.clone();
        thread::spawn(move || probe.probe_hosts());
        let releases = self.clone();
        thread::spawn(move || {
            // A while after starting, then twice a day; a failed look just waits for the next.
            let mut last: Option<Instant> = None;
            loop {
                thread::sleep(Duration::from_secs(60));
                if !releases.update_checks() || last.is_some_and(|at| at.elapsed() < Duration::from_secs(12 * 3600)) {
                    continue;
                }
                last = Some(Instant::now());
                if let Ok(v) = crate::setup::latest_release()
                    && releases.update_checks()
                {
                    releases.note_release(&v);
                }
            }
        });
        #[cfg(windows)]
        {
            let me = self.clone();
            crate::awake::hold_while::<crate::awake::Streaming>(move || !me.attached.lock().unwrap().is_empty());
        }
        let me = self.clone();
        // Also notices a device that dropped out, to plug it in again; reading vhci's status is cheap.
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(500));
            me.reconcile();
            me.wake_wanted();
        });
        self.serve(socket)
    }

    /// Everything that wants devices connected: the rules and the automations that run.
    fn rules(&self, cfg: &HostConfig) -> Vec<AutoRule> {
        #[allow(unused_mut)]
        let mut rules = cfg.auto.clone();
        #[cfg(any(target_os = "linux", windows))]
        rules.extend(self.automations.rules());
        rules
    }

    /// How many devices are connected here, and whether a stream runs.
    pub(crate) fn summary(&self) -> (usize, bool) {
        (self.attached.lock().unwrap().len(), self.session.load(Ordering::SeqCst))
    }

    /// Returns every device, as if each was returned by hand: they stay with the relay until the
    /// next stream or until they are connected again.
    pub(crate) fn return_all(&self) -> Result<()> {
        let _pass = self.reconciling.lock().unwrap();
        let all: Vec<Slot> = self.attached.lock().unwrap().keys().cloned().collect();
        #[cfg(windows)]
        self.resuming.lock().unwrap().clear();
        self.hold(&all);
        self.missed.lock().unwrap().clear();
        self.unplug(|_| true);
        #[cfg(any(target_os = "linux", windows))]
        self.remember();
        let left = self.attached.lock().unwrap().len();
        anyhow::ensure!(left == 0, "{left} could not be returned");
        Ok(())
    }

    /// Returns every device and ends the process. Exiting cleanly tells the service manager not
    /// to start it again.
    pub(crate) fn quit(&self) -> Result<()> {
        self.quitting.store(true, Ordering::SeqCst);
        let began = Instant::now();
        let returned = {
            let _pass = self.reconciling.lock().unwrap();
            #[cfg(windows)]
            self.resuming.lock().unwrap().clear();
            self.unplug(|_| true);
            #[cfg(any(target_os = "linux", windows))]
            self.remember();
            self.attached.lock().unwrap().is_empty()
        };
        if !returned {
            eprintln!("quitting with devices that could not be returned");
        }
        // The window asks for the status every second; let it see this and close.
        thread::sleep(Duration::from_millis(1500).saturating_sub(began.elapsed()));
        std::process::exit(0)
    }

    /// The caller holds the config lock from snapshot through commit.
    fn commit(&self, current: &mut HostConfig, next: HostConfig) -> Result<()> {
        state::save(&self.config_path, &next)?;
        *current = next;
        Ok(())
    }

    pub(crate) fn note_release(&self, version: &str) {
        *self.update.lock().unwrap() = crate::setup::newer(version, proto::VERSION).then(|| version.to_owned());
    }

    /// Whether Plugover looks for new releases by itself.
    pub(crate) fn update_checks(&self) -> bool {
        !self.cfg.lock().unwrap().no_update_checks
    }

    pub(crate) fn set_update_checks(&self, on: bool) -> Result<()> {
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        next.no_update_checks = !on;
        self.commit(&mut current, next)?;
        drop(current);
        if !on {
            *self.update.lock().unwrap() = None;
        }
        Ok(())
    }

    /// Whether devices connected by hand come back after the connection broke.
    pub(crate) fn reconnects(&self) -> bool {
        !self.cfg.lock().unwrap().no_reconnect
    }

    pub(crate) fn set_reconnects(&self, on: bool) -> Result<()> {
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        next.no_reconnect = !on;
        self.commit(&mut current, next)
    }

    pub(crate) fn alerts(&self) -> state::Alerts {
        self.cfg.lock().unwrap().alerts.clone().unwrap_or_default()
    }

    /// None when nobody chose yet.
    pub(crate) fn chosen_alerts(&self) -> Option<state::Alerts> {
        self.cfg.lock().unwrap().alerts.clone()
    }

    pub(crate) fn set_alerts(&self, alerts: state::Alerts) -> Result<()> {
        let mut current = self.cfg.lock().unwrap();
        let mut next = current.clone();
        next.alerts = Some(alerts);
        self.commit(&mut current, next)
    }

    pub(crate) fn settings(&self) -> state::Portable {
        state::Portable::of(&self.cfg.lock().unwrap())
    }

    /// Has the settings be those of another computer. Pairings stay.
    pub(crate) fn set_settings(&self, new: state::Portable) -> Result<()> {
        let checks = !new.no_update_checks;
        {
            let _pass = self.reconciling.lock().unwrap();
            let mut current = self.cfg.lock().unwrap();
            let mut next = current.clone();
            new.put_into(&mut next);
            self.commit(&mut current, next)?;
        }
        if !checks {
            *self.update.lock().unwrap() = None;
        }
        self.apply_session();
        eprintln!("the settings are those of a file now");
        Ok(())
    }

    pub(crate) fn heard_recently(&self, source: &str) -> bool {
        self.heard.lock().unwrap().get(source).is_some_and(|at| at.elapsed() < WATCH)
    }

    pub(crate) fn relay(&self, id: &str) -> Option<PairedRelay> {
        self.cfg.lock().unwrap().relay.iter().find(|r| r.id == id).cloned()
    }

    /// One relay by id or name; with a single paired relay the argument may be left out.
    /// Asks the relay to scan, pair or forget, and answers with the devices it then knows.
    fn bluetooth(&self, relay: Option<String>, req: proto::RelayRequest) -> Result<Value> {
        let paired = self.pick(relay.as_deref())?;
        let action = match &req {
            proto::RelayRequest::BtReconnect { address, on } => Some((if *on { "reconnects" } else { "no longer reconnects" }, address)),
            proto::RelayRequest::BtDisconnect { address } => Some(("disconnected", address)),
            proto::RelayRequest::BtForget { address } => Some(("forgotten", address)),
            proto::RelayRequest::BtPair { address } => Some(("paired", address)),
            _ => None,
        };
        // Listing and scanning change nothing, and whoever asked is told what went wrong.
        let reply = host::request(&paired, &req).inspect_err(|error| {
            if action.is_some() {
                eprintln!("Bluetooth on {}: {error:#}", paired.name);
            }
        })?;
        if let Some((action, address)) = action {
            let name = reply.nearby.iter().flatten().find(|d| d.address.eq_ignore_ascii_case(address)).map_or("a device", |d| &d.name);
            eprintln!("Bluetooth on {}: {name} {action}", paired.name);
        }
        Ok(json!({ "ok": true, "nearby": reply.nearby.unwrap_or_default() }))
    }

    fn pick(&self, relay: Option<&str>) -> Result<PairedRelay> {
        let cfg = self.cfg.lock().unwrap();
        match relay {
            Some(want) => cfg.relay.iter().find(|r| r.id == want || r.name == want).cloned().context("no such sender"),
            None => match cfg.relay.as_slice() {
                [only] => Ok(only.clone()),
                [] => bail!("no sender is paired yet"),
                _ => bail!("several senders are paired; say which one"),
            },
        }
    }
}
