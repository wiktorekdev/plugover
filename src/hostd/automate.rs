//! Runs the automations: notices what starts them, does their steps one after another, and puts
//! things back when what started them is over. Each one that runs has a thread of its own.

use super::*;
use crate::{
    alerts, computer::{self, Ended, Volume, just_signed_in, today, uptime},
    automations::{self as auto, Ask, Automation, Device, Doing, Program, Script, Step, When, Which},
    games::{self, Game},
    shortcuts::Shortcuts,
};
use std::process::Command;

const TICK: Duration = Duration::from_secs(1);
/// How often the process list and the batteries are read.
const PROGRAMS: Duration = Duration::from_secs(2);
const BATTERIES: Duration = Duration::from_secs(5);
/// A game that restarts itself and a device whose cable moved are not gone yet.
const GRACE: Duration = Duration::from_secs(3);
/// How long a step waits for a device to connect, and for a script to end.
const CONNECT: Duration = Duration::from_secs(10);
const SCRIPT: Duration = Duration::from_secs(60);
/// How long a step waits at most when an automation is only tried.
const TRIAL_WAIT: u32 = 2;
const TRIAL_UNTIL: Duration = Duration::from_secs(10);
/// How often a step looks whether what it waits for is so, and how often it runs scripts for that.
const ASK: Duration = Duration::from_secs(1);
const ASK_SCRIPT: Duration = Duration::from_secs(5);

/// An automation's number, and when it is about any device, which of them this is.
type Key = (u32, String);

pub(super) struct Automations {
    path: PathBuf,
    list: Mutex<Vec<Automation>>,
    runs: Mutex<HashMap<Key, Arc<Run>>>,
    /// Devices that automations keep connected, by automation.
    asked: Mutex<HashMap<Key, Vec<AutoRule>>>,
    /// Automations made or changed while what starts them was so already. They wait for the next
    /// time, or one being put together would run half finished.
    unready: Mutex<HashSet<Key>>,
    /// Devices that were there, by where, for what starts when any of them goes.
    met: Mutex<HashMap<String, Device>>,
    /// Programs looked up lately; reading every store's lists takes a while.
    known: Mutex<HashMap<String, (Instant, Option<Game>)>>,
    /// The games of the stores, looked up when any of them counts.
    stores: Mutex<Option<(Instant, Vec<Game>)>>,
    shortcuts: Shortcuts,
}

struct Run {
    key: Key,
    /// With the device it is about, also when any would do.
    what: Automation,
    /// Started by its Try it button.
    trial: bool,
    /// Things are put back when it is over, which is when `off` says so.
    held: bool,
    /// Since when what started it is over.
    off: Mutex<Option<Instant>>,
    /// Someone ended it, so there is nothing to wait for.
    stopped: AtomicBool,
    ended: AtomicBool,
    doing: Mutex<Doing>,
    /// What stands for the words in braces, as last known: at the end a device may be gone.
    words: Mutex<HashMap<&'static str, String>>,
}

/// How an automation starts.
#[derive(Clone, Copy, PartialEq)]
enum How {
    /// For as long as something is so.
    Held,
    Once,
    Trial,
}

/// What puts one step back.
enum Undo {
    Return(Device),
    Connect(Vec<Slot>),
    Close(Game),
    Open(Game),
    Volume(Volume),
    /// The speakers sound went to.
    Output(String),
    Script(Script),
}

impl Run {
    fn device(&self) -> Option<&Device> {
        match self.what.when.as_ref()?.device()? {
            Which::One(d) => Some(d),
            _ => None,
        }
    }

    /// The device a step is about.
    fn chosen(&self, d: &Option<Which>) -> Result<Device> {
        match d {
            Some(Which::One(d)) => Ok(d.clone()),
            Some(Which::Same) => self.device().cloned().context("No device started this"),
            _ => bail!("Choose a device"),
        }
    }

    /// Whether this is what would start it.
    fn starts_with(&self, when: &Option<When>) -> bool {
        *when == self.what.when || matches!((when, self.device()), (Some(w), Some(d)) if w.device() == Some(&Which::Any) && Some(w.about(d)) == self.what.when)
    }

    fn set(&self, on: bool) {
        let mut off = self.off.lock().unwrap();
        *off = if on { None } else { off.or_else(|| Some(Instant::now())) };
    }

    /// What started it is over, and has been for as long as it was told to wait.
    fn over(&self) -> bool {
        let grace = if matches!(self.what.when, Some(When::Running { .. } | When::Plugged { .. } | When::Unplugged { .. } | When::Online { .. } | When::Offline { .. })) { GRACE } else { Duration::ZERO };
        let wait = Duration::from_secs(self.what.back.unwrap_or(0).into()).max(grace);
        self.stopped.load(Ordering::SeqCst) || (self.held && self.off.lock().unwrap().is_some_and(|at| at.elapsed() >= wait))
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    fn at(&self, place: &[usize]) {
        self.doing.lock().unwrap().step = Some(place.to_vec());
    }

    fn problem(&self, place: &[usize], why: String) {
        eprintln!("automation {}, step {}: {why}", self.what.id, place.iter().map(|n| (n + 1).to_string()).collect::<Vec<_>>().join("."));
        self.doing.lock().unwrap().problems.push((place.to_vec(), why));
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// Waits, but not longer than it goes on. False when it is over.
    fn wait(&self, how_long: Duration) -> bool {
        let until = Instant::now() + how_long;
        while !self.over() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            thread::sleep(left.min(Duration::from_millis(100)));
        }
        false
    }
}

impl Automations {
    pub(super) fn load(config: &Path) -> Self {
        let path = config.with_file_name("automations.toml");
        let list = state::load::<auto::File>(&path).unwrap_or_else(|e| {
            eprintln!("the automations were not read: {e:#}");
            Default::default()
        });
        Self { path, list: Mutex::new(list.automation), runs: Mutex::default(), asked: Mutex::default(), unready: Mutex::default(), met: Mutex::default(), known: Mutex::default(), stores: Mutex::default(), shortcuts: Shortcuts::default() }
    }

    /// The devices automations want connected now.
    pub(super) fn rules(&self) -> Vec<AutoRule> {
        self.asked.lock().unwrap().values().flatten().cloned().collect()
    }

    pub(super) fn doing(&self) -> Vec<Doing> {
        let runs = self.runs.lock().unwrap();
        let of = |a: &Automation| {
            let mut doing = Doing { id: a.id, ..Default::default() };
            for r in runs.values().filter(|r| r.key.0 == a.id) {
                let its = r.doing.lock().unwrap();
                doing.running |= !r.ended();
                doing.step = doing.step.or_else(|| its.step.clone());
                for p in &its.problems {
                    if !doing.problems.contains(p) {
                        doing.problems.push(p.clone());
                    }
                }
            }
            if let Some(why) = self.shortcuts.problem(a.id).filter(|_| a.on) {
                doing.problems.insert(0, (Vec::new(), why));
            }
            doing
        };
        self.list.lock().unwrap().iter().map(of).collect()
    }

    fn game(&self, id: &str) -> Option<Game> {
        if let Some((at, game)) = self.known.lock().unwrap().get(id)
            && at.elapsed() < Duration::from_secs(if game.is_some() { 300 } else { 30 })
        {
            return game.clone();
        }
        let game = Game::find(id);
        self.known.lock().unwrap().insert(id.into(), (Instant::now(), game.clone()));
        game
    }

    /// Which of these programs run, by id.
    fn running<'a>(&self, programs: impl Iterator<Item = &'a Program>) -> HashSet<String> {
        let mut any = false;
        let mut wanted: Vec<Game> = programs.filter(|p| { any |= p.id == Program::ANY; p.id != Program::ANY }).filter_map(|p| self.game(&p.id)).collect();
        let chosen = wanted.len();
        if any {
            wanted.extend(self.stores());
        }
        if wanted.is_empty() {
            return HashSet::new();
        }
        let on = games::running(&wanted);
        let any = on[chosen..].contains(&true).then(|| Program::ANY.to_string());
        on[..chosen].iter().zip(&wanted).filter(|(on, _)| **on).map(|(_, g)| g.id.clone()).chain(any).collect()
    }

    fn stores(&self) -> Vec<Game> {
        let mut stores = self.stores.lock().unwrap();
        if stores.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(300)) {
            let games = games::installed().into_iter().filter(games::plays).collect();
            *stores = Some((Instant::now(), games));
        }
        stores.as_ref().map(|(_, games)| games.clone()).unwrap_or_default()
    }

    fn bind(&self) {
        let list = self.list.lock().unwrap();
        let keys = list.iter().filter(|a| a.on).filter_map(|a| match &a.when {
            Some(When::Shortcut { keys }) if !keys.is_empty() => Some((a.id, keys.clone())),
            _ => None,
        });
        self.shortcuts.set(keys.collect());
    }
}

/// What the ticks remember.
#[derive(Default)]
struct Seen {
    /// Programs that run, and when that was looked up.
    running: (Option<Instant>, HashSet<String>),
    batteries: HashMap<Key, (Instant, bool)>,
    /// Automations whose device was there, and since when it is gone.
    met: HashSet<Key>,
    gone: HashMap<Key, Instant>,
    /// Automations whose battery was already low.
    low: HashSet<Key>,
    /// Seconds this computer slept since it started.
    slept: Option<u64>,
}

impl Daemon {
    pub(super) fn automate(self: &Arc<Self>) {
        self.automations.bind();
        let me = self.clone();
        self.automations.shortcuts.start(move |id| {
            if let Some(a) = me.automation(id).filter(|a| a.on) {
                me.begin(((id, String::new()), a), How::Once);
            }
        });
        let me = self.clone();
        thread::spawn(move || {
            let mut seen = Seen::default();
            if just_signed_in() {
                me.fire(|w| *w == When::Start);
            }
            loop {
                me.look(&mut seen);
                thread::sleep(TICK);
            }
        });
    }

    fn automation(&self, id: u32) -> Option<Automation> {
        self.automations.list.lock().unwrap().iter().find(|a| a.id == id).cloned()
    }

    fn fire(self: &Arc<Self>, which: impl Fn(&When) -> bool) {
        let due: Vec<Automation> = self.automations.list.lock().unwrap().iter().filter(|a| a.on && a.when.as_ref().is_some_and(&which)).cloned().collect();
        for a in due {
            self.begin(((a.id, String::new()), a), How::Once);
        }
    }

    /// Every device of the paired senders that can be used.
    fn devices(&self) -> Vec<Device> {
        let of = |r: api::RelayStatus| {
            let devices = r.devices.into_iter().filter(|d| d.info.identity.blocked.is_none());
            devices.map(move |d| Device { relay: r.id.clone(), device: d.info.id, title: d.info.identity.title, kind: d.info.identity.kind, port: Some(d.info.busid), serial: None }).collect::<Vec<_>>()
        };
        self.status().relays.into_iter().flat_map(of).collect()
    }

    /// An automation about any device is one for each of them.
    fn each(&self, a: &Automation) -> Vec<(Key, Automation)> {
        let Some(when) = a.when.as_ref().filter(|w| w.device() == Some(&Which::Any)) else { return vec![((a.id, String::new()), a.clone())] };
        let mut devices = self.devices();
        if matches!(when, When::Unplugged { .. }) {
            let mut met = self.automations.met.lock().unwrap();
            met.extend(devices.into_iter().map(|d| (format!("{}/{}", d.relay, d.port.as_deref().unwrap_or_default()), d)));
            devices = met.values().cloned().collect();
        }
        // One that is gone still has its things to put back.
        for d in self.automations.runs.lock().unwrap().values().filter(|r| r.key.0 == a.id && !r.ended()).filter_map(|r| r.device()) {
            if !devices.iter().any(|o| (&o.relay, &o.port) == (&d.relay, &d.port)) {
                devices.push(d.clone());
            }
        }
        devices.iter().map(|d| ((a.id, format!("{}/{}", d.relay, d.port.as_deref().unwrap_or_default())), Automation { when: Some(when.about(d)), ..a.clone() })).collect()
    }

    /// One look at everything that starts or ends an automation.
    fn look(self: &Arc<Self>, seen: &mut Seen) {
        let list: Vec<Automation> = self.automations.list.lock().unwrap().iter().filter(|a| a.on && a.when.as_ref().is_some_and(When::ready)).cloned().collect();
        let (boot, awake) = uptime();
        let slept = boot - awake.min(boot);
        if seen.slept.replace(slept).is_some_and(|before| slept > before + 1) {
            self.fire(|w| *w == When::Wake);
        }
        if seen.running.0.is_none_or(|at| at.elapsed() >= PROGRAMS) {
            let programs = list.iter().filter_map(|a| match &a.when {
                Some(When::Running { program, .. }) => program.as_ref(),
                _ => None,
            });
            seen.running = (Some(Instant::now()), self.automations.running(programs));
        }
        let list: Vec<(Key, Automation)> = list.iter().flat_map(|a| self.each(a)).collect();
        self.automations.unready.lock().unwrap().retain(|k| k.1.is_empty() || list.iter().any(|(key, _)| key == k));
        for (key, a) in list {
            let when = a.when.as_ref().expect("only those with one were taken");
            let now = match when {
                When::Running { program, .. } => program.as_ref().is_some_and(|p| seen.running.1.contains(&p.id)),
                When::Battery { .. } | When::Charging { .. } => match seen.batteries.get(&key).filter(|(at, _)| at.elapsed() < BATTERIES) {
                    Some((_, now)) => *now,
                    None => {
                        let now = self.is_so(when).unwrap_or(false);
                        seen.batteries.insert(key.clone(), (Instant::now(), now));
                        now
                    }
                },
                When::Unplugged { .. } | When::Offline { .. } => match self.is_so(when) {
                    // While the sender of a device is away, nobody knows.
                    Err(_) => continue,
                    Ok(false) => {
                        seen.gone.remove(&key);
                        seen.met.insert(key.clone());
                        false
                    }
                    // A cable that moved, or a device that starts anew, is back in a moment.
                    Ok(true) => seen.met.contains(&key) && seen.gone.entry(key.clone()).or_insert_with(Instant::now).elapsed() >= GRACE,
                },
                _ if when.lasts() => self.is_so(when).unwrap_or(false),
                _ => continue,
            };
            if !now {
                self.automations.unready.lock().unwrap().remove(&key);
            }
            let waits = self.automations.unready.lock().unwrap().contains(&key);
            if !when.lasts() {
                if !now {
                    seen.low.remove(&key);
                } else if !waits && seen.low.insert(key.clone()) {
                    self.begin((key, a), How::Once);
                }
                continue;
            }
            let run = self.automations.runs.lock().unwrap().get(&key).filter(|r| !r.ended()).cloned();
            match run {
                Some(run) if !run.trial => run.set(now),
                None if now && !waits => self.begin((key, a), How::Held),
                _ => {}
            }
        }
    }

    /// Whether something is so now. Fails when that cannot be known.
    fn is_so(&self, when: &When) -> Result<bool> {
        let device = match when.device() {
            Some(Which::Any) => return Ok(self.devices().iter().any(|d| self.is_so(&when.about(d)).unwrap_or(false))),
            Some(Which::Same) => bail!("No device started this"),
            Some(Which::One(d)) => Some(d),
            None => None,
        };
        let battery = || -> Result<proto::Battery> {
            let d = device.context("Choose a device")?;
            let spots = self.spots(d);
            let status = self.status();
            let devices = status.relays.iter().filter(|r| r.id == d.relay).flat_map(|r| &r.devices);
            devices.filter(|s| spots.iter().any(|(slot, _)| slot.1 == s.info.busid)).find_map(|s| s.info.battery).with_context(|| format!("{} does not say how full its battery is", d.title))
        };
        Ok(match when {
            When::Running { program, .. } => !self.automations.running(program.iter()).is_empty(),
            When::Streaming { source } => match (self.sessions(), source) {
                (on, None) => !on.is_empty(),
                (on, Some(source)) => on.contains(source),
            },
            When::Time { from, to, days } => {
                let (day, minute) = today();
                When::covers(*from, *to, days, day, minute)
            }
            When::Plugged { .. } => device.is_some_and(|d| !self.spots(d).is_empty()),
            When::Unplugged { .. } => {
                let d = device.context("Choose a device")?;
                anyhow::ensure!(self.live.lock().unwrap().contains_key(&d.relay), "The sender of {} does not answer", d.title);
                self.spots(d).is_empty()
            }
            When::Online { sender } => sender.as_ref().is_some_and(|s| self.live.lock().unwrap().contains_key(&s.id)),
            When::Offline { sender } => {
                let s = sender.as_ref().context("Choose a sender")?;
                self.relay(&s.id).with_context(|| format!("{} is not paired any more", s.name))?;
                !self.live.lock().unwrap().contains_key(&s.id)
            }
            When::Battery { under, .. } => battery().map(|b| !b.charging && b.percent < *under)?,
            When::Charging { .. } => battery()?.charging,
            When::Script(s) => says_yes(&s.path, &auto::split(&s.args))?,
            When::Shortcut { .. } | When::Wake | When::Start => false,
        })
    }

    /// Where a device is now: its slots, and what the sender says about each.
    fn spots(&self, d: &Device) -> Vec<(Slot, proto::DeviceInfo)> {
        let live = self.live.lock().unwrap();
        let tracks = self.tracks.lock().unwrap();
        let Some(snap) = live.get(&d.relay) else { return Vec::new() };
        let rule = [d.rule()];
        let is = |i: &&proto::DeviceInfo| {
            let slot = (d.relay.clone(), i.busid.clone());
            DeviceKey::seen(i, &snap.devices).active_rule(&slot, &rule, tracks.get(&slot)).is_some()
        };
        snap.devices.iter().filter(is).map(|i| ((d.relay.clone(), i.busid.clone()), i.clone())).collect()
    }

    fn here(&self, d: &Device) -> Vec<Slot> {
        let spots = self.spots(d);
        let attached = self.attached.lock().unwrap();
        spots.into_iter().map(|(slot, _)| slot).filter(|slot| attached.contains_key(slot)).collect()
    }

    /// Starts an automation unless it runs already.
    fn begin(self: &Arc<Self>, (key, what): (Key, Automation), how: How) {
        if what.steps.is_empty() || self.quitting.load(Ordering::SeqCst) {
            return;
        }
        let held = how == How::Held || (how == How::Trial && what.when.as_ref().is_some_and(When::lasts));
        let run = {
            let mut runs = self.automations.runs.lock().unwrap();
            if runs.get(&key).is_some_and(|r| !r.ended()) {
                return;
            }
            // What went wrong before is no longer news.
            runs.retain(|k, r| k.0 != key.0 || !r.ended());
            let run = Arc::new(Run { key: key.clone(), trial: how == How::Trial, held, off: Mutex::default(), stopped: AtomicBool::new(false), ended: AtomicBool::new(false), doing: Mutex::default(), words: Mutex::default(), what });
            runs.insert(key, run.clone());
            run
        };
        let because = run.what.when.as_ref().map(|w| format!(" ({w})")).unwrap_or_default();
        eprintln!("automation {}{because} {}", run.what.id, if run.trial { "is tried" } else { "starts" });
        let me = self.clone();
        thread::spawn(move || {
            me.perform(&run);
            run.doing.lock().unwrap().step = None;
            run.ended.store(true, Ordering::SeqCst);
        });
    }

    fn perform(self: &Arc<Self>, run: &Run) {
        let mut undo = Vec::new();
        self.look_up(run);
        self.steps(run, &run.what.steps, &mut Vec::new(), &mut undo);
        run.doing.lock().unwrap().step = None;
        if run.held {
            while !run.over() {
                thread::sleep(Duration::from_millis(100));
            }
            // A trial always leaves things as they were.
            let all = run.what.back.is_some() || run.trial;
            eprintln!("automation {} is over{}", run.what.id, if all { "; putting things back" } else { "" });
            for u in undo.into_iter().rev().filter(|u| all || matches!(u, Undo::Script(_))) {
                self.put_back(run, u);
            }
        }
        self.leave(&run.key);
    }

    /// Does the steps in turn. False when it was over before the last one.
    fn steps(self: &Arc<Self>, run: &Run, list: &[Step], place: &mut Vec<usize>, undo: &mut Vec<Undo>) -> bool {
        for (i, step) in list.iter().enumerate() {
            if run.over() || self.quitting.load(Ordering::SeqCst) {
                return false;
            }
            place.push(i);
            run.at(place);
            let done = match step {
                _ if !step.ready() => Err(anyhow::anyhow!("Nothing is chosen here yet")),
                Step::Until { ask, limit } => match self.until(run, ask, *limit) {
                    Ok(true) => Ok(()),
                    // The steps after it counted on it.
                    Ok(false) => return false,
                    Err(e) => {
                        run.problem(place, format!("{e:#}"));
                        return false;
                    }
                },
                Step::If { ask, then, other } => match self.holds(run, ask) {
                    Ok(yes) => {
                        place.push(usize::from(!yes));
                        let part = if yes { Some(then) } else { other.as_ref() };
                        let on = part.is_none_or(|part| self.steps(run, part, place, undo));
                        place.pop();
                        if !on {
                            return false;
                        }
                        Ok(())
                    }
                    Err(e) => Err(e),
                },
                step => self.step(run, step, undo),
            };
            if let Err(e) = done {
                run.problem(place, format!("{e:#}"));
            }
            place.pop();
        }
        true
    }

    /// Whether what a step asks is so.
    fn holds(&self, run: &Run, ask: &Ask) -> Result<bool> {
        let mut unknown = None;
        for when in ask.all() {
            let so = match when {
                When::Script(s) => says_yes(&s.path, &self.args(run, s)),
                when => self.is_so(&run.device().filter(|_| when.device() == Some(&Which::Same)).map_or_else(|| when.clone(), |d| when.about(d))),
            };
            match so {
                // This one decides it, whatever the others are.
                Ok(so) if so == ask.any => return Ok(so),
                Ok(_) => {}
                Err(e) => unknown = unknown.or(Some(e)),
            }
        }
        unknown.map_or(Ok(!ask.any), Err)
    }

    /// Waits until what a step asks is so. False when the automation is over before that.
    fn until(&self, run: &Run, ask: &Ask, limit: Option<u32>) -> Result<bool> {
        let began = Instant::now();
        let each = if ask.all().any(|w| matches!(w, When::Script(_))) { ASK_SCRIPT } else { ASK };
        loop {
            let so = self.holds(run, ask);
            if matches!(so, Ok(true)) || (run.trial && began.elapsed() >= TRIAL_UNTIL) {
                return Ok(true);
            }
            if let Some(limit) = limit.filter(|l| began.elapsed() >= Duration::from_secs((*l).into())) {
                return Err(so.err().unwrap_or_else(|| anyhow::anyhow!("It did not happen in {}", auto::long(limit))));
            }
            if self.quitting.load(Ordering::SeqCst) || !run.wait(each) {
                return Ok(false);
            }
        }
    }

    fn step(self: &Arc<Self>, run: &Run, step: &Step, undo: &mut Vec<Undo>) -> Result<()> {
        let game = |p: &Option<Program>| {
            let p = p.as_ref().context("Choose a program")?;
            self.automations.game(&p.id).with_context(|| format!("{} is not installed here", p.name))
        };
        let chosen = |d: &Option<Which>| run.chosen(d);
        match step {
            Step::Connect { device } => {
                let d = chosen(device)?;
                if self.here(&d).is_empty() {
                    undo.push(Undo::Return(d.clone()));
                }
                self.want(run, &d)?;
            }
            Step::Disconnect { device } => {
                let here = match device {
                    Some(Which::Any) => self.attached.lock().unwrap().keys().cloned().collect(),
                    device => self.here(&chosen(device)?),
                };
                for (relay, busid) in &here {
                    self.handle(Request::Detach { relay: Some(relay.clone()), busid: busid.clone() })?;
                }
                if !here.is_empty() {
                    undo.push(Undo::Connect(here));
                }
            }
            Step::Reconnect { device } => {
                let d = chosen(device)?;
                let here = self.here(&d);
                anyhow::ensure!(!here.is_empty(), "{} is not connected", d.title);
                for (relay, busid) in &here {
                    self.handle(Request::Detach { relay: Some(relay.clone()), busid: busid.clone() })?;
                }
                thread::sleep(Duration::from_secs(1));
                self.connect_again(&here)?;
            }
            Step::Open { program } => {
                let g = game(program)?;
                if games::running(std::slice::from_ref(&g)) != [true] {
                    games::start(&g)?;
                    undo.push(Undo::Close(g));
                }
            }
            Step::Close { program } => {
                let g = game(program)?;
                if games::close(&g)? && g.start.is_some() {
                    undo.push(Undo::Open(g));
                }
            }
            Step::Script { script: s, then } => {
                undo.extend(then.clone().filter(|t| !t.path.is_empty()).map(Undo::Script));
                said(script(&s.path, &self.args(run, s), SCRIPT)?)?;
            }
            Step::Volume { percent } => {
                undo.push(Undo::Volume(computer::volume()?));
                // Turning the sound off leaves how loud it was.
                computer::set_volume(&Volume { level: (*percent > 0).then(|| f32::from(*percent) / 100.0), muted: *percent == 0 })?;
            }
            Step::Output { speakers } => {
                let to = speakers.as_ref().context("Choose the speakers")?;
                let all = computer::outputs()?;
                anyhow::ensure!(all.iter().any(|o| o.id == to.id), "{} is not connected to this computer", to.name);
                if let Some(was) = all.into_iter().find(|o| o.now).filter(|o| o.id != to.id) {
                    undo.push(Undo::Output(was.id));
                }
                computer::set_output(&to.id)?;
            }
            // Trying things out must not turn the computer off.
            Step::Power { .. } if run.trial => {}
            Step::Power { to } => computer::power(*to)?,
            // With any device, it says which one.
            Step::Notify { text } => {
                let says = self.fill(run, text.trim(), |v| v.into());
                match run.device().filter(|_| !run.key.1.is_empty() && !text.contains("{device}")) {
                    Some(d) => alerts::say(&d.title, &says)?,
                    None => alerts::say(&says, "")?,
                }
            }
            Step::Web { url } => {
                crate::setup::exec(Command::new("curl").args(["-fsS", "-m", "15", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--proto", "=http,https", "--"]).arg(self.fill(run, url, in_address)))?;
            }
            Step::Wait { seconds } => _ = run.wait(Duration::from_secs(if run.trial { (*seconds).min(TRIAL_WAIT) } else { *seconds }.into())),
            Step::If { .. } | Step::Until { .. } => unreachable!("steps does these"),
        }
        Ok(())
    }

    /// What the words in braces stand for now.
    fn look_up(&self, run: &Run) {
        let mut found = Vec::new();
        if let Some(d) = run.device() {
            let busy: HashSet<String> = self.spots(d).into_iter().map(|(slot, _)| slot.1).collect();
            let battery = self.status().relays.into_iter().filter(|r| r.id == d.relay).flat_map(|r| r.devices).filter(|s| busy.contains(&s.info.busid)).find_map(|s| s.info.battery);
            found.extend([("device", d.title.clone()), ("id", d.device.clone())]);
            found.extend(battery.map(|b| ("battery", b.percent.to_string())));
            found.extend(self.relay(&d.relay).map(|r| ("sender", r.name)));
        }
        if let Some(When::Online { sender: Some(s) } | When::Offline { sender: Some(s) }) = &run.what.when {
            found.push(("sender", s.name.clone()));
        }
        if let Some(When::Running { program: Some(p), .. }) = &run.what.when {
            let name = if p.id == Program::ANY {
                let games = self.automations.stores();
                games::running(&games).into_iter().zip(games).find(|(on, _)| *on).map(|(_, g)| g.name)
            } else {
                Some(p.name.clone())
            };
            found.extend(name.map(|n| ("program", n)));
        }
        run.words.lock().unwrap().extend(found);
    }

    /// A text with the words in braces filled in, each as `written`.
    fn fill(&self, run: &Run, text: &str, written: impl Fn(&str) -> String) -> String {
        let mut text = text.to_string();
        if text.contains('{') {
            self.look_up(run);
            let known = run.words.lock().unwrap();
            for word in auto::words_for(run.what.when.as_ref()) {
                text = text.replace(&format!("{{{word}}}"), &written(known.get(word).map_or("", String::as_str)));
            }
        }
        text
    }

    /// The arguments of a script. They are split first, so a name with spaces stays one.
    fn args(&self, run: &Run, s: &Script) -> Vec<String> {
        auto::split(&s.args).iter().map(|a| self.fill(run, a, |v| v.into())).collect()
    }

    /// Has a device connected for as long as this automation runs, and waits until it is.
    fn want(&self, run: &Run, d: &Device) -> Result<()> {
        let rule = d.rule();
        {
            let mut asked = self.automations.asked.lock().unwrap();
            let its = asked.entry(run.key.clone()).or_default();
            if !its.contains(&rule) {
                its.push(rule);
            }
        }
        let began = Instant::now();
        let sender = self.relay(&d.relay).map(|r| r.name).context("Its sender is not paired any more")?;
        for (slot, info) in self.spots(d) {
            // It may have been returned by hand before.
            self.release(&slot, &DeviceKey { model: info.id.clone(), serial: info.serial.as_deref().and_then(crate::sysfs::real_serial) });
            self.release(&slot, &DeviceKey { model: info.id, serial: None });
            self.failed.lock().unwrap().remove(&slot);
        }
        loop {
            self.reconcile();
            if !self.here(d).is_empty() {
                return Ok(());
            }
            let spots = self.spots(d);
            let online = self.live.lock().unwrap().contains_key(&d.relay);
            anyhow::ensure!(online || began.elapsed() < CONNECT, "{sender} does not answer");
            anyhow::ensure!(!online || !spots.is_empty(), "{} is not plugged into {sender}", d.title);
            if let Some(owner) = spots.iter().find_map(|(_, i)| i.lent_to.as_ref()).filter(|o| **o != self.name) {
                bail!("{owner} uses {} now", d.title);
            }
            if let Some(why) = spots.iter().find_map(|(_, i)| i.identity.blocked.as_ref()) {
                bail!("{sender} does not share {} ({why})", d.title);
            }
            if began.elapsed() >= CONNECT {
                let why = spots.iter().find_map(|(slot, _)| self.failed.lock().unwrap().get(slot).map(|(why, _)| why.clone()));
                bail!("{}", why.unwrap_or_else(|| format!("{} did not connect in time", d.title)));
            }
            if !run.wait(Duration::from_millis(250)) {
                return Ok(());
            }
        }
    }

    /// What nothing puts back stays connected, as if someone had connected it.
    fn leave(&self, key: &Key) {
        let Some(rules) = self.automations.asked.lock().unwrap().remove(key) else { return };
        let _pass = self.reconciling.lock().unwrap();
        for slot in self.only_wanted_by(&rules) {
            self.manual.lock().unwrap().insert(slot);
        }
    }

    /// Connected devices these rules cover and nothing else does.
    fn only_wanted_by(&self, rules: &[AutoRule]) -> Vec<Slot> {
        let (session, watching) = (self.session.load(Ordering::SeqCst), self.watching());
        let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
        let others = self.rules(&cfg);
        let (attached, manual, tracks) = (self.attached.lock().unwrap(), self.manual.lock().unwrap(), self.tracks.lock().unwrap());
        let only = |slot: &&Slot| {
            let devices = live.get(&slot.0).map_or(&[][..], |s| &s.devices[..]);
            let track = tracks.get(*slot);
            !manual.contains(*slot) && DeviceKey::attached(slot, devices, track).is_some_and(|key| {
                key.active_rule(slot, rules, track).is_some() && !key.active_rule(slot, &others, track).is_some_and(|r| session || r.always(watching))
            })
        };
        attached.keys().filter(only).cloned().collect()
    }

    fn put_back(self: &Arc<Self>, run: &Run, undo: Undo) {
        let key = &run.key;
        let done = match undo {
            Undo::Return(d) => {
                let rule = d.rule();
                if let Some(its) = self.automations.asked.lock().unwrap().get_mut(key) {
                    its.retain(|r| *r != rule);
                }
                let _pass = self.reconciling.lock().unwrap();
                let going = self.only_wanted_by(&[rule]);
                self.unplug(|slot| going.contains(slot));
                Ok(())
            }
            Undo::Connect(slots) => self.connect_again(&slots),
            Undo::Close(g) => games::close(&g).map(drop),
            Undo::Open(g) if games::running(std::slice::from_ref(&g)) == [true] => Ok(()),
            Undo::Open(g) => games::start(&g),
            Undo::Volume(was) => computer::set_volume(&was),
            Undo::Output(was) => computer::set_output(&was),
            Undo::Script(s) => script(&s.path, &self.args(run, &s), SCRIPT).and_then(said),
        };
        if let Err(e) = done {
            eprintln!("automation {}, putting things back: {e:#}", key.0);
        }
    }

    /// Connects devices that were disconnected. One that a rule wants now goes back under that rule.
    fn connect_again(self: &Arc<Self>, slots: &[Slot]) -> Result<()> {
        let mut failed = None;
        for slot in slots {
            if self.attached.lock().unwrap().contains_key(slot) {
                continue;
            }
            if let Some(key) = self.wanted_by_rule(slot) {
                self.release(slot, &key);
            } else if let Err(e) = self.handle(Request::Attach { relay: Some(slot.0.clone()), busid: slot.1.clone(), take: false, expected_owner: None }) {
                failed = failed.or(Some(e));
            }
        }
        self.reconcile();
        failed.map_or(Ok(()), Err)
    }

    /// The device there, when a rule has it connected now.
    fn wanted_by_rule(&self, slot: &Slot) -> Option<DeviceKey> {
        let (session, watching) = (self.session.load(Ordering::SeqCst), self.watching());
        let (cfg, live) = (self.cfg.lock().unwrap(), self.live.lock().unwrap());
        let devices = &live.get(&slot.0)?.devices;
        let key = DeviceKey::seen(devices.iter().find(|d| d.busid == slot.1)?, devices);
        let tracks = self.tracks.lock().unwrap();
        key.active_rule(slot, &self.rules(&cfg), tracks.get(slot)).is_some_and(|r| session || r.always(watching)).then_some(key)
    }

    pub(super) fn set_automations(&self, list: Vec<Automation>) -> Result<()> {
        auto::check(&list)?;
        let a = &self.automations;
        let each: HashMap<u32, Vec<Key>> = list.iter().map(|n| (n.id, self.each(n).into_iter().map(|(key, _)| key).collect())).collect();
        {
            let mut current = a.list.lock().unwrap();
            let mut unready = a.unready.lock().unwrap();
            for n in list.iter().filter(|n| n.on) {
                match current.iter().find(|o| o.id == n.id) {
                    // Turned on by hand, it starts at once.
                    Some(o) if !o.on => unready.retain(|k| k.0 != n.id),
                    Some(o) if o.when == n.when && o.steps == n.steps => {}
                    _ => unready.extend(each[&n.id].iter().cloned()),
                }
            }
            drop(unready);
            state::save(&a.path, &auto::File { automation: list.clone() })?;
            *current = list.clone();
        }
        // One that is on its way goes on as it was; what no longer starts it ends it.
        a.runs.lock().unwrap().retain(|key, run| {
            let now = list.iter().find(|n| n.id == key.0);
            if !run.ended() && !now.is_some_and(|n| run.trial || (n.on && run.starts_with(&n.when))) {
                run.stop();
            }
            !run.ended() || now.is_some_and(|n| run.starts_with(&n.when) && n.steps == run.what.steps)
        });
        a.bind();
        Ok(())
    }

    /// Starts one now, or ends one that runs.
    pub(super) fn run_automation(self: &Arc<Self>, id: u32, on: bool, trial: bool) -> Result<()> {
        let a = self.automation(id).context("no such automation; plugover automations lists them")?;
        if !on {
            for run in self.automations.runs.lock().unwrap().values().filter(|r| r.key.0 == id) {
                run.stop();
            }
            return Ok(());
        }
        anyhow::ensure!(!a.steps.is_empty(), "this automation has no steps yet");
        // With any device, it is done with one that could have started it, or the first there is.
        let mut each = self.each(&a);
        let first = each.iter().position(|(_, a)| a.when.as_ref().is_some_and(|w| self.is_so(w).unwrap_or(false))).unwrap_or(0);
        let one = if first < each.len() { each.swap_remove(first) } else { ((id, String::new()), a) };
        self.begin(one, if trial { How::Trial } else { How::Once });
        Ok(())
    }

    pub(super) fn automations(&self) -> Vec<Automation> {
        self.automations.list.lock().unwrap().clone()
    }
}

fn says_yes(path: &str, args: &[String]) -> Result<bool> {
    Ok(script(path, args, Duration::from_secs(10))?.context("The script took too long to answer")?.good)
}

/// A name as it can stand in a web address.
fn in_address(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Runs a script. None when it still runs after `patience`; it goes on.
fn script(path: &str, args: &[String], patience: Duration) -> Result<Option<Ended>> {
    let ends = computer::script(Path::new(path), args)?;
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || _ = tx.send(ends()));
    rx.recv_timeout(patience).ok().transpose()
}

/// A script's own words, when it failed.
fn said(ended: Option<Ended>) -> Result<()> {
    match ended.filter(|e| !e.good) {
        Some(e) => bail!("The script failed: {}", e.said.chars().take(200).collect::<String>()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::Power;

    struct Bench {
        root: PathBuf,
        d: Arc<Daemon>,
    }

    impl Bench {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("plugover-automate-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let vhci = root.join("sys/devices/platform/vhci_hcd.0");
            fs::create_dir_all(&vhci).unwrap();
            fs::write(vhci.join("detach"), "").unwrap();
            fs::write(vhci.join("status"), "hub port sta\nhs 1 6\nhs 2 6\n").unwrap();
            let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
            Self { root, d }
        }

        fn path(&self, name: &str) -> String {
            self.root.join(if cfg!(windows) { format!("{name}.bat") } else { name.into() }).to_string_lossy().into_owned()
        }

        /// A script, as each system wants it.
        fn write(&self, name: &str, shell: &str, batch: &str) -> String {
            let path = self.path(name);
            fs::write(&path, if cfg!(windows) { batch } else { shell }).unwrap();
            path
        }

        /// A script that writes down that it ran, and another for when it is over.
        fn script(&self, name: &str) -> Step {
            let log = self.root.join("log");
            let log = log.display();
            let [path, then] = ["start", "end"].map(|when| self.write(&format!("{name}-{when}"), &format!("echo {name} {when} >> {log}\n"), &format!("@>>\"{log}\" echo {name} {when}\r\n")));
            Step::Script { script: Script { path, args: String::new() }, then: Some(Script { path: then, args: String::new() }) }
        }

        fn log(&self) -> Vec<String> {
            fs::read_to_string(self.root.join("log")).unwrap_or_default().lines().map(Into::into).collect()
        }

        fn stream(&self, source: &str, on: bool) {
            self.d.set_session(source, on, None);
            self.d.look(&mut Seen::default());
        }

        fn until(&self, what: &str, so: impl Fn() -> bool) {
            for _ in 0..400 {
                if so() {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
            panic!("never: {what}; {:?} {:?}", self.log(), self.d.automations.doing());
        }

        fn ended(&self) -> bool {
            self.d.automations.runs.lock().unwrap().values().all(|r| r.ended())
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn automation(when: When, steps: Vec<Step>) -> Automation {
        Automation { id: 1, on: true, at: [0.0; 2], when: Some(when), back: Some(0), steps }
    }

    const ANY: When = When::Streaming { source: None };

    #[test]
    fn steps_run_in_turn_and_are_put_back_the_other_way_round() {
        let b = Bench::new("order");
        let choice = Step::If {
            ask: Ask::one(When::Streaming { source: Some("cli".into()) }),
            then: vec![b.script("cli")],
            other: Some(vec![b.script("other")]),
        };
        b.d.set_automations(vec![automation(ANY, vec![b.script("a"), choice, b.script("b")])]).unwrap();
        b.d.look(&mut Seen::default());
        assert!(b.log().is_empty());
        b.stream("cli", true);
        b.until("started", || b.log().len() == 3);
        b.stream("cli", true);
        assert_eq!(b.log(), ["a start", "cli start", "b start"], "it starts once");
        b.stream("cli", false);
        b.until("ended", || b.ended());
        assert_eq!(b.log()[3..], ["b end", "cli end", "a end"]);
        b.stream("steam", true);
        b.until("started again", || b.log().contains(&"other start".into()));
        // Turned off while it runs, it is over at once.
        let mut off = b.d.automations();
        off[0].on = false;
        b.d.set_automations(off).unwrap();
        b.until("ended", || b.ended());
        assert_eq!(b.log().last().unwrap(), "a end");
    }

    #[test]
    fn a_short_break_does_not_put_things_back() {
        let b = Bench::new("break");
        let mut a = automation(ANY, vec![b.script("a")]);
        a.back = Some(600);
        b.d.set_automations(vec![a.clone()]).unwrap();
        b.d.look(&mut Seen::default());
        b.stream("cli", true);
        b.until("started", || b.log().len() == 1);
        b.stream("cli", false);
        thread::sleep(Duration::from_millis(250));
        b.stream("cli", true);
        assert!(!b.ended() && b.log() == ["a start"]);
        b.d.run_automation(1, false, false).unwrap();
        b.until("ended", || b.ended());
        assert_eq!(b.log(), ["a start", "a end"]);

        // Never put back.
        b.stream("cli", false);
        a.back = None;
        a.steps = vec![b.script("again"), Step::Script { script: Script { path: b.path("a-start"), args: String::new() }, then: None }];
        b.d.set_automations(vec![a]).unwrap();
        b.d.look(&mut Seen::default());
        b.stream("cli", true);
        b.until("started", || b.log().len() == 4);
        b.stream("cli", false);
        b.until("ended", || b.ended());
        assert_eq!(b.log()[2..], ["again start", "a start", "again end"], "only the one that has another for the end");
    }

    #[test]
    fn one_made_while_its_start_is_so_waits_for_the_next_time() {
        let b = Bench::new("waits");
        b.stream("cli", true);
        let mut a = automation(ANY, vec![b.script("a")]);
        b.d.set_automations(vec![a.clone()]).unwrap();
        b.stream("cli", true);
        a.steps.push(b.script("b"));
        b.d.set_automations(vec![a.clone()]).unwrap();
        // Moving its card changes nothing about that.
        a.at = [50.0, 50.0];
        b.d.set_automations(vec![a.clone()]).unwrap();
        b.stream("cli", true);
        thread::sleep(Duration::from_millis(100));
        assert!(b.log().is_empty(), "it is only being put together");
        b.stream("cli", false);
        b.stream("cli", true);
        b.until("the next time", || b.log() == ["a start", "b start"]);
        // Turning it off and on by hand does not wait.
        a.on = false;
        b.d.set_automations(vec![a.clone()]).unwrap();
        b.until("ended", || b.ended());
        a.on = true;
        b.d.set_automations(vec![a]).unwrap();
        b.stream("cli", true);
        b.until("at once", || b.log().len() == 6);
    }

    #[test]
    fn a_trial_is_quick_and_says_what_did_not_work() {
        let b = Bench::new("trial");
        let bad = b.write("bad", "echo first >&2; echo no such lamp >&2; exit 3", "@echo first 1>&2\r\n@echo no such lamp 1>&2\r\n@exit /b 3\r\n");
        let steps = vec![Step::Power { to: Power::Off }, Step::Connect { device: None }, Step::Script { script: Script { path: bad, args: String::new() }, then: None }, Step::Wait { seconds: 3600 }, b.script("last")];
        b.d.set_automations(vec![automation(ANY, steps)]).unwrap();
        b.d.run_automation(1, true, true).unwrap();
        b.until("the last step", || b.log() == ["last start"]);
        let doing = &b.d.automations.doing()[0];
        assert!(doing.running, "it stays until it is ended");
        assert_eq!(doing.problems, [(vec![1], "Nothing is chosen here yet".to_string()), (vec![2], "The script failed: no such lamp".into())]);
        b.d.run_automation(1, false, true).unwrap();
        b.until("ended", || b.ended());
        assert_eq!(b.log(), ["last start", "last end"]);
        // Its problems go once it was changed.
        let mut changed = b.d.automations();
        changed[0].steps.pop();
        b.d.set_automations(changed).unwrap();
        assert!(b.d.automations.doing()[0].problems.is_empty());
    }

    #[test]
    fn a_step_waits_and_asks_more_than_one_thing() {
        let b = Bench::new("until");
        let on = |source: &str| When::Streaming { source: Some(source.into()) };
        let both = Ask { any: false, when: on("a"), also: vec![on("b")] };
        let either = Ask { any: true, ..both.clone() };
        let run = |d: &Arc<Daemon>, step: Step, trial| {
            fs::remove_file(b.root.join("log")).ok();
            d.set_automations(vec![automation(When::Shortcut { keys: "f9".into() }, vec![step, b.script("after")])]).unwrap();
            d.run_automation(1, true, trial).unwrap();
        };
        let ask = |ask: &Ask| Step::If { ask: ask.clone(), then: vec![b.script("yes")], other: Some(vec![b.script("no")]) };
        b.stream("a", true);
        for (what, want) in [(&both, "no start"), (&either, "yes start")] {
            run(&b.d, ask(what), false);
            b.until("the answer", || b.ended() && b.log() == [want, "after start"]);
        }
        run(&b.d, Step::Until { ask: both.clone(), limit: None }, false);
        thread::sleep(Duration::from_millis(300));
        assert!(b.log().is_empty() && !b.ended());
        b.stream("b", true);
        b.until("both", || b.log() == ["after start"]);
        b.stream("b", false);
        run(&b.d, Step::Until { ask: both, limit: Some(1) }, false);
        b.until("giving up", || b.ended());
        assert!(b.log().is_empty(), "what comes after counted on it");
        assert_eq!(b.d.automations.doing()[0].problems, [(vec![0], "It did not happen in 1 s".to_string())]);
        // Nobody knows: a battery that says nothing does not decide what the other one does.
        let unknown = When::Charging { device: None };
        let r = Run { key: (1, String::new()), trial: false, held: false, off: Mutex::default(), stopped: AtomicBool::new(false), ended: AtomicBool::new(false), doing: Mutex::default(), words: Mutex::default(), what: automation(ANY, vec![]) };
        let holds = |any, also| b.d.holds(&r, &Ask { any, when: unknown.clone(), also: vec![also] }).ok();
        assert_eq!([holds(true, on("a")), holds(false, on("b")), holds(false, on("a"))], [Some(true), Some(false), None]);
    }

    #[test]
    fn any_device_starts_it_for_itself() {
        let b = Bench::new("any");
        let d = &b.d;
        let sees = |ports: &[(&str, u8)]| {
            let info = |(busid, battery): &(&str, u8)| -> proto::DeviceInfo {
                serde_json::from_value(json!({"title":format!("Pad {busid}"),"name":"Pad","maker":"","kind":"gamepad","source":"catalog","blocked":if *busid == "1-9" { json!("hub") } else { json!(null) },"lent_to":null,"id":"054c:0ce6","busid":busid,"battery":{"percent":battery,"charging":false}})).unwrap()
            };
            d.live.lock().unwrap().insert("r".into(), Snapshot { free_only: false, management: None, bluetooth: None, relay_id: "r".into(), relay: "rig".into(), devices: ports.iter().map(info).collect(), version: proto::VERSION.into() });
        };
        d.cfg.lock().unwrap().relay.push(PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, host_id: "00".repeat(8), key: "00".repeat(32) });
        sees(&[("1-1", 80), ("1-9", 80)]);
        let any = |level| Step::If { ask: Ask::one(When::Battery { device: Some(Which::Same), under: level }), then: vec![b.script("low")], other: Some(vec![b.script("full")]) };
        let said = b.root.join("said");
        let told = b.write("told", &format!("echo \"$1:$2:$3\" >> {}\n", said.display()), &format!("@>>\"{}\" echo %~1:%~2:%~3\r\n", said.display()));
        let tell = |args: &str| Script { path: told.clone(), args: args.into() };
        let said = || fs::read_to_string(&said).unwrap_or_default().lines().map(String::from).collect::<Vec<_>>();
        let plugged = automation(When::Plugged { device: Some(Which::Any) }, vec![Step::Script { script: tell("{device} {battery}%"), then: Some(tell("'{sender} {id}' {battery}")) }, any(50)]);
        let mut low = automation(When::Battery { device: Some(Which::Any), under: 15 }, vec![b.script("battery")]);
        low.id = 2;
        d.set_automations(vec![plugged.clone(), low]).unwrap();
        let seen = Mutex::new(Seen::default());
        let look_as_is = || {
            let mut seen = seen.lock().unwrap();
            seen.batteries.clear();
            d.look(&mut seen);
        };
        let look = |ports: &[(&str, u8)]| {
            sees(ports);
            look_as_is();
        };
        look(&[("1-1", 80), ("1-9", 80)]);
        assert!(d.automations.runs.lock().unwrap().is_empty(), "the one that was there waits, and a hub never counts");
        look(&[("1-1", 80), ("1-2", 20)]);
        b.until("the second pad", || b.log() == ["low start"]);
        look(&[("1-1", 80), ("1-2", 10)]);
        b.until("its battery", || b.log().contains(&"battery start".into()));
        look(&[("1-1", 80), ("1-2", 10)]);
        // The first one goes and comes back, then the second one goes.
        look(&[("1-2", 10)]);
        look(&[("1-1", 80), ("1-2", 10)]);
        b.until("the first pad", || b.log().contains(&"full start".into()));
        look(&[("1-1", 80)]);
        for run in d.automations.runs.lock().unwrap().values().filter(|r| r.key.0 == 1) {
            assert_eq!(run.off.lock().unwrap().is_some(), run.key.1 == "r/1-2", "{:?}", run.key);
        }
        b.until("the second one is over", || b.log().contains(&"low end".into()));
        assert_eq!(b.log().len(), 4, "{:?}", b.log());
        b.until("its other script", || said().len() == 3);
        assert_eq!(said(), ["Pad 1-2:20%:", "Pad 1-1:80%:", "rig 054c:0ce6:20:"], "a name with a space is one argument, and what is gone is still known");
        assert_eq!(in_address("Żaba 2&x"), "%C5%BBaba%202%26x");
        assert!(d.automations.doing()[0].running, "the first is still there");
        assert!(d.is_so(&When::Battery { device: Some(Which::Any), under: 90 }).unwrap() && !d.is_so(&When::Battery { device: Some(Which::Any), under: 50 }).unwrap());
        d.set_automations(vec![Automation { on: false, ..plugged }]).unwrap();
        b.until("ended", || b.ended());

        // The other way round: it was there, and is gone for longer than a moment.
        fs::remove_file(b.root.join("log")).unwrap();
        let gone = automation(When::Unplugged { device: Some(Which::Any) }, vec![b.script("gone")]);
        d.set_automations(vec![gone]).unwrap();
        look(&[("1-1", 80), ("1-2", 20)]);
        look(&[("1-1", 80)]);
        d.live.lock().unwrap().clear();
        look_as_is();
        thread::sleep(GRACE);
        look_as_is();
        assert!(b.log().is_empty(), "a sender that is away says nothing about its devices");
        look(&[("1-1", 80)]);
        b.until("it is gone", || b.log() == ["gone start"]);
        assert_eq!(d.automations.runs.lock().unwrap().keys().filter(|k| k.1 == "r/1-1").count(), 0);
        look(&[("1-1", 80), ("1-2", 20)]);
        b.until("it is back", || b.log() == ["gone start", "gone end"]);
    }

    #[test]
    fn a_sender_comes_and_goes() {
        let b = Bench::new("sender");
        let d = &b.d;
        let sender = || Some(auto::Named { id: "r".into(), name: "rig".into() });
        d.cfg.lock().unwrap().relay.push(PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, host_id: "00".repeat(8), key: "00".repeat(32) });
        // The end and start scripts run concurrently. Windows batch redirection
        // opens a file for exclusive writing, so give each its own log.
        let offline = Bench::new("sender-off");
        let mut off = automation(When::Offline { sender: sender() }, vec![offline.script("off")]);
        off.id = 2;
        let mut seen = Seen::default();
        d.set_automations(vec![automation(When::Online { sender: sender() }, vec![b.script("on")]), off]).unwrap();
        d.look(&mut seen);
        d.look(&mut seen);
        assert!(b.log().is_empty() && offline.log().is_empty(), "one that was never there did not go away");
        d.live.lock().unwrap().insert("r".into(), Snapshot { free_only: false, management: None, bluetooth: None, relay_id: "r".into(), relay: "rig".into(), devices: Vec::new(), version: proto::VERSION.into() });
        d.look(&mut seen);
        b.until("it is there", || b.log() == ["on start"]);
        d.live.lock().unwrap().clear();
        d.look(&mut seen);
        thread::sleep(GRACE);
        d.look(&mut seen);
        b.until("it is gone", || offline.log() == ["off start"] && b.log() == ["on start", "on end"]);
        d.cfg.lock().unwrap().relay.clear();
        assert!(d.is_so(&When::Offline { sender: sender() }).is_err());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_device_stays_for_as_long_as_the_automation_and_no_longer() {
        let b = Bench::new("device");
        let d = &b.d;
        let info = |busid: &str| -> proto::DeviceInfo {
            serde_json::from_value(json!({"title":"G29","name":"G29","maker":"","kind":"wheel","source":"catalog","blocked":null,"lent_to":null,"id":"046d:c24f","busid":busid})).unwrap()
        };
        d.live.lock().unwrap().insert("r".into(), Snapshot { free_only: false, management: None, bluetooth: None, relay_id: "r".into(), relay: "rig".into(), devices: vec![info("1-1"), info("1-2")], version: proto::VERSION.into() });
        d.cfg.lock().unwrap().relay.push(PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, host_id: "00".repeat(8), key: "00".repeat(32) });
        let wheel = Device { relay: "r".into(), device: "046d:c24f".into(), title: "G29".into(), kind: catalog::Kind::Wheel, port: Some("1-1".into()), serial: None };
        let slot: Slot = ("r".into(), "1-1".into());
        assert_eq!(d.spots(&wheel).len(), 1, "only the one at its port");
        assert!(d.is_so(&When::Plugged { device: Some(Which::One(wheel.clone())) }).unwrap());
        d.set_automations(vec![automation(ANY, vec![Step::Connect { device: Some(Which::One(wheel)) }, b.script("next")])]).unwrap();
        d.look(&mut Seen::default());
        let plug = |slot: &Slot| {
            d.plugged(slot, "046d:c24f", None, Some(catalog::Kind::Wheel), true);
            d.attached.lock().unwrap().insert(slot.clone(), vhci::Attachment { port: 1, devid: 0, hid: None });
        };
        b.stream("cli", true);
        b.until("asked for", || !d.automations.rules().is_empty());
        assert!(b.log().is_empty(), "the next step waits for the device");
        plug(&slot);
        b.until("the next step", || b.log().len() == 1);
        b.stream("cli", false);
        b.until("ended", || b.ended());
        assert!(!d.attached.lock().unwrap().contains_key(&slot) && d.automations.rules().is_empty());

        // A rule brings a device back only when it wants it now.
        for (mode, wanted) in [(state::Mode::Session, false), (state::Mode::Always, true)] {
            d.cfg.lock().unwrap().auto = vec![AutoRule { relay: "r".into(), device: "046d:c24f".into(), title: None, port: None, serial: None, mode }];
            assert_eq!(d.wanted_by_rule(&slot).is_some(), wanted);
        }
        d.cfg.lock().unwrap().auto.clear();

        // One that was connected before stays.
        plug(&slot);
        d.manual.lock().unwrap().insert(slot.clone());
        d.run_automation(1, true, true).unwrap();
        b.until("the next step", || b.log().iter().filter(|l| *l == "next start").count() == 2);
        d.run_automation(1, false, true).unwrap();
        b.until("ended", || b.ended());
        assert!(d.attached.lock().unwrap().contains_key(&slot));
    }
}
