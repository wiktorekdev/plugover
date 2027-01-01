//! The relay: the machine the wheel is plugged into. It lends devices to paired hosts, tells
//! them what is plugged in, and takes devices back when a host lets go or disappears. On Linux
//! the kernel's usbip-host serves the devices, on Windows usbipd-win, and on Android Plugover itself
//! (`usbfs`).

use crate::{
    auth,
    catalog::{self, Identity, Risk, UsbIds},
    discovery, net,
    tls,
    proto::{self, Action, DeviceInfo, PairConfirm, PairHello, PairReply, Ping, Pong, Snapshot},
    state::{self, PairedHost, PairingWindow, RelayState},
    usbip,
    usbipd::Device,
};
#[cfg(not(any(windows, target_os = "android")))]
use crate::sysfs;
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    collections::{HashMap, HashSet},
    io::{BufReader, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub mod local;

pub const PAIR_MINUTES: u64 = 15;
const PAIR_ATTEMPTS: u8 = 5;
#[cfg(windows)]
const CODE_HINT: &str = "run `plugover code` as administrator";
#[cfg(target_os = "android")]
const CODE_HINT: &str = "choose Add receiver";
#[cfg(not(any(windows, target_os = "android")))]
const CODE_HINT: &str = "run `sudo plugover code`";
#[cfg(target_os = "android")]
const ANYWHERE_HINT: &str = "turn on From the internet too under Add receiver there";
#[cfg(not(target_os = "android"))]
const ANYWHERE_HINT: &str = "get the code with `plugover code --anywhere`";
const HEARTBEAT: Duration = Duration::from_secs(2);
/// How often hosts hear about plugs when nothing reports them (no uevents on Linux, no plug
/// notifications on Windows); also how long one device scan is reused then.
const POLL: Duration = Duration::from_millis(500);
/// How long a scan is reused while plugs are reported: looking at every device again costs much
/// more than all else an idle relay does, and on Windows it starts a program.
const RESCAN: Duration = Duration::from_secs(10);
/// How often hosts hear about changes when plugs are reported, for what that does not cover
/// (share lists and batteries).
const SLOW_POLL: Duration = Duration::from_secs(2);
/// Plug events come in bursts (device, interfaces, drivers); let one settle before scanning.
const SETTLE: Duration = Duration::from_millis(150);

/// A device a host has, or is about to get.
struct Lend {
    host_id: String,
    host: String,
    /// The kernel has the connection. Until then `tend` leaves the device alone (Linux).
    live: bool,
    /// Our end of the host's connection, closed to take the device back (all but Linux).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    conn: Option<TcpStream>,
    /// Another host took it over; `tend` takes it back.
    taken: bool,
}

/// By port, vendor and product.
type Known = HashMap<(String, u16, u16), (Identity, Option<Risk>)>;

/// How long a device taken over waits for the host that took it.
const PROMISE: Duration = Duration::from_secs(15);

pub struct Relay {
    started: Instant,
    sys: PathBuf,
    name: String,
    id: String,
    /// Read again on every use, so `plugover unpair` and `plugover share` apply right away.
    state_path: PathBuf,
    ids: Option<UsbIds>,
    /// What tells a device vanishes with its drivers while it is lent out, so remember what each
    /// one was.
    known: Mutex<Known>,
    /// busid -> who has it.
    lent: Mutex<HashMap<String, Lend>>,
    /// busid -> the host that took it over (id, name), and when; others may not have it meanwhile.
    promised: Mutex<HashMap<String, (String, String, Instant)>>,
    /// busids that someone here took back, until the device is lent again.
    recalled: Mutex<HashSet<String>>,
    /// When, and at which `changes` count, the last scan ran.
    scanned: Mutex<Option<(Instant, u64, Vec<Device>)>>,
    /// What that scan found out about what changes without a plug, by busid.
    #[cfg(target_os = "linux")]
    looked: Mutex<HashMap<String, Looked>>,
    /// Bumped on every USB uevent; `None` while nothing watches them, so everything polls.
    changes: Mutex<Option<u64>>,
    changed: Condvar,
    pairing: Mutex<()>,
    /// Connections that have not proven they are paired yet, by the address they come from.
    unproven: Unproven,
    strikes: Strikes,
    told: Told,
    /// Set once and for good by `stop`.
    stopped: AtomicBool,
    /// The port, once it listens.
    listening: Mutex<Option<u16>>,
    /// How many control connections each paired host has.
    online: Mutex<HashMap<String, usize>>,
    /// What BlueZ last said of Bluetooth batteries, and when.
    bluez_batteries: Mutex<Option<(Instant, HashMap<String, u8>)>>,
    #[cfg(windows)]
    batteries: Arc<Mutex<Batteries>>,
    /// Batteries of devices here, by Windows' names for them.
    #[cfg(windows)]
    watched: Mutex<HashMap<String, crate::winhid::Watch>>,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Default)]
struct Looked {
    blocked: Option<String>,
    battery: Option<proto::Battery>,
}

/// Bluetooth batteries as Windows last told them, by address as busids spell it.
#[cfg(windows)]
#[derive(Default)]
struct Batteries {
    of: HashMap<String, u8>,
    at: Option<Instant>,
    busy: bool,
}

/// How long what BlueZ says of batteries is reused; they drain slowly.
const BLUEZ_BATTERIES: Duration = Duration::from_secs(60);

type Unproven = Mutex<HashMap<IpAddr, usize>>;

/// How many connections may be unproven at once.
const UNPROVEN: usize = 32;
/// The same from one address. A paired host needs a few at a time; one machine must not take
/// them all.
const UNPROVEN_FROM_ONE: usize = 8;

/// Internet addresses whose connections failed before proving anything: how often, and when
/// last.
type Strikes = Mutex<HashMap<IpAddr, (u32, Instant)>>;

/// Failed connections an internet address may make before it is turned away for `BAN`. A paired
/// host does not fail, so this only slows down scanners and guessers that would otherwise keep
/// every `UNPROVEN` slot busy. Local networks are never turned away: a host there that lost its
/// pairing keeps asking, and should keep hearing why.
const STRIKES: u32 = 10;
const BAN: Duration = Duration::from_secs(10 * 60);

fn banned(strikes: &Strikes, ip: IpAddr) -> bool {
    strikes.lock().unwrap().get(&ip).is_some_and(|&(n, at)| n >= STRIKES && at.elapsed() < BAN)
}

fn strike(strikes: &Strikes, ip: IpAddr) {
    if net::local(ip) {
        return;
    }
    let mut m = strikes.lock().unwrap();
    // One sweep per strike is cheap: the map holds only what failed within `BAN`.
    m.retain(|_, (_, at)| at.elapsed() < BAN);
    let (n, at) = m.entry(ip).or_insert((0, Instant::now()));
    *n += 1;
    *at = Instant::now();
    if *n == STRIKES {
        eprintln!("{ip}: turned away for {} minutes after {STRIKES} failed connections", BAN.as_secs() / 60);
    }
}

/// A host that cannot connect as it is. That is no reason to turn its address away.
#[derive(Debug)]
enum Stranger {
    /// Never paired, or unpaired since. It is told so.
    Unknown(String),
    OtherVersion,
}

impl std::fmt::Display for Stranger {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "unknown receiver {id}; pair it first"),
            Self::OtherVersion => write!(f, "this receiver runs a Plugover that does not fit {}, the one here; update both", proto::VERSION),
        }
    }
}

impl std::error::Error for Stranger {}

/// What the log said about strangers, and when. They ask again every few seconds.
type Told = Mutex<HashMap<(IpAddr, String), Instant>>;

/// Whether the log has not said this within the hour.
fn news(told: &Told, ip: IpAddr, what: &str) -> bool {
    let mut m = told.lock().unwrap();
    m.retain(|_, at| at.elapsed() < Duration::from_secs(3600));
    let known = m.contains_key(&(ip, what.to_string()));
    // Anyone can make up names, so the list does not grow without end.
    if !known && m.len() < 256 {
        m.insert((ip, what.to_string()), Instant::now());
    }
    !known
}

/// Counts a connection from `ip` in `unproven`, unless there are too many already.
fn admit(unproven: &Unproven, ip: IpAddr) -> bool {
    let mut m = unproven.lock().unwrap();
    if m.values().sum::<usize>() >= UNPROVEN || m.get(&ip).is_some_and(|&n| n >= UNPROVEN_FROM_ONE) {
        return false;
    }
    *m.entry(ip).or_default() += 1;
    true
}

fn release(unproven: &Unproven, ip: IpAddr) {
    let mut m = unproven.lock().unwrap();
    if let Some(n) = m.get_mut(&ip) {
        *n -= 1;
        if *n == 0 {
            m.remove(&ip);
        }
    }
}

/// One connection counted in `Relay::unproven` until it proves it is paired or ends.
struct Pending<'a> {
    unproven: &'a Unproven,
    ip: IpAddr,
    done: AtomicBool,
}

impl Pending<'_> {
    fn proven(&self) {
        if !self.done.swap(true, Ordering::SeqCst) {
            release(self.unproven, self.ip);
        }
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.proven();
    }
}

impl Relay {
    pub fn open(sys: PathBuf, state_path: PathBuf) -> Result<Self> {
        let id = state::update(&state_path, |st: &mut RelayState| {
            if st.id.is_empty() {
                st.id = hex::encode(auth::random::<8>());
            }
            Ok(st.id.clone())
        })?;
        Ok(Self {
            sys,
            started: Instant::now(),
            name: state::hostname(),
            id,
            state_path,
            ids: UsbIds::load(),
            known: Mutex::default(),
            lent: Mutex::default(),
            promised: Mutex::default(),
            recalled: Mutex::default(),
            scanned: Mutex::default(),
            #[cfg(target_os = "linux")]
            looked: Mutex::default(),
            changes: Mutex::default(),
            changed: Condvar::new(),
            pairing: Mutex::default(),
            unproven: Mutex::default(),
            strikes: Mutex::default(),
            told: Mutex::default(),
            stopped: AtomicBool::new(false),
            listening: Mutex::default(),
            online: Mutex::default(),
            bluez_batteries: Mutex::default(),
            #[cfg(windows)]
            batteries: Arc::default(),
            #[cfg(windows)]
            watched: Mutex::default(),
        })
    }

    fn state(&self) -> Result<RelayState> {
        state::load(&self.state_path)
    }

    pub fn serve(self: Arc<Self>, port: u16) -> Result<()> {
        let listener = net::listen(port).with_context(|| format!("listening on port {port}"))?;
        let port_now = (port != proto::DEFAULT_PORT).then_some(port);
        if self.state()?.port != port_now {
            state::update(&self.state_path, |st: &mut RelayState| {
                st.port = port_now;
                Ok(())
            })?;
        }
        let mdns = discovery::advertise(&self.name, &self.id, port)
            .map_err(|e| eprintln!("not announcing over mDNS: {e:#}"))
            .ok();
        eprintln!("sender {} ({}) {} listening on port {port}", self.name, self.id, proto::VERSION);
        #[cfg(any(target_os = "linux", windows))]
        {
            let path = self.state_path.clone();
            thread::spawn(move || loop {
                let mut wait = 30;
                if let Ok(st) = state::load::<RelayState>(&path) && !st.reconnect.is_empty() {
                    crate::bluetooth::reconnect(&path, &st.reconnect);
                    wait = st.reconnect_seconds.unwrap_or(30).clamp(15, 120);
                }
                thread::sleep(Duration::from_secs(wait));
            });
            let me = self.clone();
            crate::awake::hold_while::<crate::awake::Awake>(move || !me.lent.lock().unwrap().is_empty());
        }
        // On Android the window is in this process.
        #[cfg(not(target_os = "android"))]
        if let Err(e) = self.listen_here() {
            eprintln!("the window on this computer cannot manage the sender: {e:#}");
        }
        let ended = self.accept(listener);
        // Says goodbye, so nobody keeps finding a sender that is gone.
        if let Some(mdns) = mdns {
            let _ = mdns.shutdown();
        }
        ended
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Takes every device back, hangs up on every receiver and stops listening, for good. For a
    /// service that ends without its process; elsewhere the process ends.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        for l in self.lent.lock().unwrap().values() {
            if let Some(c) = &l.conn {
                let _ = c.shutdown(std::net::Shutdown::Both);
            }
        }
        self.bump();
        // The listener looks at `stopped` when someone connects.
        if let Some(port) = *self.listening.lock().unwrap() {
            let _ = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port));
        }
    }

    pub(crate) fn accept(self: Arc<Self>, listener: TcpListener) -> Result<()> {
        *self.listening.lock().unwrap() = listener.local_addr().ok().map(|a| a.port());
        // Nothing is lent yet, so anything usbip-host still holds is left over from a crash. Its
        // entries for devices unplugged since stay (the kernel keeps them); `reclaim` gives back
        // whatever gets plugged into those ports.
        #[cfg(target_os = "linux")]
        for busid in sysfs::export_claimed(&self.sys).into_iter().filter(|b| sysfs::export_holds(&self.sys, b)) {
            match sysfs::export_release(&self.sys, &busid) {
                Ok(()) => eprintln!("gave {busid} back to its local driver (left over from an earlier run)"),
                Err(e) => eprintln!("could not give {busid} back: {e}"),
            }
        }
        // Android tells the app, which calls `bump`.
        #[cfg(target_os = "android")]
        {
            *self.changes.lock().unwrap() = Some(0);
        }
        #[cfg(any(target_os = "linux", windows))]
        {
            *self.changes.lock().unwrap() = Some(0);
            let me = self.clone();
            #[cfg(target_os = "linux")]
            let watched = sysfs::watch(move || me.bump());
            #[cfg(windows)]
            let watched = crate::usbipd::watch(move || me.bump());
            if let Err(e) = watched {
                *self.changes.lock().unwrap() = None;
                eprintln!("not watching for USB plugs, polling instead: {e}");
            }
        }
        let me = self.clone();
        thread::spawn(move || {
            while !me.stopped() {
                thread::sleep(Duration::from_secs(1));
                me.tend();
            }
        });
        for conn in listener.incoming() {
            if self.stopped() {
                break;
            }
            let Ok(stream) = conn else { continue };
            let Ok(peer) = stream.peer_addr() else { continue };
            // IPv4 hosts reach the dual-stack socket as ::ffff:a.b.c.d.
            let peer = SocketAddr::new(peer.ip().to_canonical(), peer.port());
            // Anyone on the network can connect; until they prove they are paired, each connection
            // holds a thread for seconds.
            if banned(&self.strikes, peer.ip()) || !admit(&self.unproven, peer.ip()) {
                continue;
            }
            let me = self.clone();
            let spawned = thread::Builder::new().spawn(move || {
                let p = Pending { unproven: &me.unproven, ip: peer.ip(), done: AtomicBool::new(false) };
                if let Err(e) = me.handle(stream, &p) {
                    let stranger = e.downcast_ref::<Stranger>().is_some();
                    if !p.done.load(Ordering::SeqCst) && !stranger {
                        strike(&me.strikes, peer.ip());
                    }
                    if !stranger || news(&me.told, peer.ip(), &e.to_string()) {
                        eprintln!("{peer}: {e:#}");
                    }
                }
            });
            if let Err(e) = spawned {
                release(&self.unproven, peer.ip());
                eprintln!("cannot take a connection now: {e}");
            }
        }
        Ok(())
    }

    fn handle(&self, mut s: TcpStream, p: &Pending) -> Result<()> {
        s.set_read_timeout(Some(net::HANDSHAKE_TIMEOUT))?;
        s.set_nodelay(true)?;
        let mut magic = [0u8; 4];
        match s.read_exact(&mut magic) {
            // Hosts check that the port answers by connecting and hanging up.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            r => r?,
        }
        if &magic == proto::PAIR {
            return self.pair(s);
        }
        // Every other channel says `proto::HELLO` first, then which channel it is.
        if &magic != proto::HELLO {
            ensure!(proto::other_version(&magic), "not a Plugover receiver");
            // Pairing is JSON lines in every version, so whoever asks for it can be told.
            if magic.starts_with(b"PLP") {
                proto::read_line(&mut BufReader::new(&s))?;
                proto::send(&mut s, &PairReply::Refused { reason: Stranger::OtherVersion.to_string() })?;
            }
            return Err(Stranger::OtherVersion.into());
        }
        s.read_exact(&mut magic)?;
        match &magic {
            proto::DATA => self.lend(s, &magic, p),
            proto::CONTROL => self.control(s, &magic, p),
            proto::HID => self.lend_hid(s, &magic, p),
            proto::REQUEST => self.request(s, &magic, p),
            _ => bail!("not a Plugover receiver"),
        }
    }

    /// Relay side of the handshake (`proto::open` is the host's). The host has proven nothing until
    /// it signs with the session.
    fn open_session(&self, s: &mut TcpStream, magic: &[u8; 4]) -> Result<(PairedHost, auth::Session)> {
        let mut id = [0u8; 8];
        s.read_exact(&mut id)?;
        let mut theirs = [0u8; 32];
        s.read_exact(&mut theirs)?;
        let id = hex::encode(id);
        let Some(host) = self.state()?.hosts.into_iter().find(|h| h.id == id) else {
            let _ = s.write_all(proto::UNPAIRED);
            return Err(Stranger::Unknown(id).into());
        };
        let ours = auth::Half::new();
        s.write_all(&ours.public)?;
        let session = ours.meet(theirs, &state::decode_key(&host.key)?, magic, true).with_context(|| format!("{} sent a malformed key", host.name))?;
        Ok((host, session))
    }

    fn lend(&self, mut s: TcpStream, magic: &[u8; 4], p: &Pending) -> Result<()> {
        let (host, session) = self.open_session(&mut s, magic)?;
        let mut tag = [0u8; auth::TAG_LEN];
        s.read_exact(&mut tag)?;
        let busid = usbip::read_import_request(&mut s)?;
        ensure!(proto::valid_busid(&busid), "{} asked for {busid:?}, which is not a busid", host.name);
        let proven = session.verify(&busid, &tag);
        let dev = if proven {
            p.proven();
            self.reserve(&busid, &host, &s)
        } else {
            Err(anyhow!("{} failed to prove it is paired", host.name))
        };
        let crypt = Some(&session);
        let dev = match dev {
            Ok(d) => d,
            Err(e) => {
                let why = if proven { e.to_string() } else { String::new() };
                refuse(&s, crypt, &why)?;
                return Err(e);
            }
        };
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            // The kernel takes the host's connection, or, where it cannot encrypt it, one end of a
            // local socket whose other end Plugover encrypts towards the host.
            let (mut relayed, mut kernel) = (None, false);
            let handed = sysfs::export_bind(&self.sys, &busid).and_then(|()| {
                net::tune(&s)?;
                kernel = net::encrypt(&s, &session, true)?;
                if !kernel {
                    relayed = Some(net::hand_over(|fd| sysfs::export_socket(&self.sys, &busid, fd))?);
                    return Ok(());
                }
                // Same order as usbipd: the kernel takes the socket, then the reply goes out.
                sysfs::export_socket(&self.sys, &busid, s.as_raw_fd())
            });
            if let Err(e) = handed {
                // Half a hand-over would leave the device with no driver on the relay. Still claimed
                // meanwhile, so `tend` does not give it back too.
                if sysfs::export_claimed(&self.sys).contains(&busid)
                    && let Err(e) = sysfs::export_release(&self.sys, &busid)
                {
                    eprintln!("could not give {busid} back: {e}");
                }
                self.lent.lock().unwrap().remove(&busid);
                let _ = refuse(&s, crypt.filter(|_| !kernel), "");
                return Err(anyhow!(e).context(format!("lending {busid} to {}", host.name)));
            }
            if let Some(l) = self.lent.lock().unwrap().get_mut(&busid) {
                l.live = true;
            }
            let reply = Some(net::exported(&dev.dev));
            match relayed {
                None => usbip::write_import_reply(&mut s, reply.as_ref())?,
                Some(ours) => {
                    let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
                    usbip::write_import_reply(&mut w, reply.as_ref())?;
                    // tend() takes the device back once either side hangs up.
                    thread::spawn(move || ours.pump(s, r, w, catalog::risk(&dev.dev).is_none()));
                }
            }
            eprintln!("lent {busid} to {}", host.name);
            // tend() takes it back.
        }
        #[cfg(windows)]
        {
            eprintln!("lent {busid} to {}", host.name);
            let result = (|| {
                // Before the copies: on Windows each keeps the read timeout it was made with, and
                // would drop a device nobody touches.
                net::tune(&s)?;
                let crypt = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
                crate::usbipd::lend(s, &dev, crypt)
            })();
            self.lent.lock().unwrap().remove(&busid);
            eprintln!("{busid} is back from {}", host.name);
            result?;
        }
        #[cfg(target_os = "android")]
        {
            let result = crate::android::usb::open(&dev.instance_id).and_then(|usb| {
                usb.claim()?;
                Ok(usb)
            });
            let usb = match result {
                Ok(usb) => usb,
                Err(e) => {
                    self.lent.lock().unwrap().remove(&busid);
                    let _ = refuse(&s, crypt, &format!("{} could not open it: {e:#}", self.name));
                    return Err(e.context(format!("lending {busid} to {}", host.name)));
                }
            };
            eprintln!("lent {busid} to {}", host.name);
            self.bump();
            let result = (|| {
                net::tune(&s)?;
                let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
                usbip::write_import_reply(&mut w, Some(&usb.exported(&busid, dev.dev.busnum, dev.dev.devnum)))?;
                crate::usbfs::serve(&usb, r, w, || drop(s.shutdown(std::net::Shutdown::Both)))
            })();
            self.lent.lock().unwrap().remove(&busid);
            self.bump();
            eprintln!("{busid} is back from {}", host.name);
            result?;
        }
        Ok(())
    }

    /// Devices plugged in here right now.
    fn scan(&self) -> Result<Vec<Device>> {
        #[cfg(windows)]
        return crate::usbipd::list();
        #[cfg(target_os = "android")]
        return Ok(crate::android::usb::list());
        #[cfg(not(any(windows, target_os = "android")))]
        Ok(sysfs::list(&self.sys)?.into_iter().map(|dev| Device { dev, attached: false, bound: false, instance_id: String::new() }).collect())
    }

    /// `scan`, shared by every watching host until something is plugged in or out. What each device
    /// is stays in `known`.
    fn devices(&self) -> Result<Vec<Device>> {
        let now = *self.changes.lock().unwrap();
        let mut scanned = self.scanned.lock().unwrap();
        if let Some((at, seen, devs)) = &*scanned {
            // Another USB/IP client on Windows letting go of a device may not be reported.
            let others = || {
                let lent = self.lent.lock().unwrap();
                devs.iter().any(|d| d.attached && !lent.contains_key(&d.dev.busid))
            };
            let good_for = if now.is_none() || cfg!(target_os = "android") || others() { POLL } else { RESCAN };
            if *seen == now.unwrap_or(0) && at.elapsed() < good_for {
                return Ok(devs.clone());
            }
        }
        let devs = self.scan()?;
        let before = scanned.take().map(|(_, _, devs)| devs).unwrap_or_default();
        let mut known = self.known.lock().unwrap();
        for d in devs.iter().map(|d| &d.dev) {
            let key = (d.busid.clone(), d.vid, d.pid);
            let same = d.driver.as_deref() == Some("usbip-host") || before.iter().any(|b| b.dev == *d);
            if !same || !known.contains_key(&key) {
                known.insert(key, (catalog::identify(d, self.ids.as_ref()), catalog::risk(d)));
            }
        }
        drop(known);
        #[cfg(target_os = "linux")]
        {
            let looked = devs.iter().map(|d| (d.dev.busid.clone(), Looked {
                blocked: self.runs_from(d),
                battery: sysfs::battery(&self.sys, sysfs::under_usb(&self.sys, &d.dev.busid)),
            })).collect();
            *self.looked.lock().unwrap() = looked;
        }
        *scanned = Some((Instant::now(), now.unwrap_or(0), devs.clone()));
        Ok(devs)
    }

    pub(crate) fn bump(&self) {
        if let Some(n) = self.changes.lock().unwrap().as_mut() {
            *n += 1;
        }
        self.changed.notify_all();
    }

    /// Sleeps until a USB uevent or a poll interval passes, whichever comes first.
    fn wait(&self, seen: &mut Option<u64>) {
        let changes = self.changes.lock().unwrap();
        let timeout = if changes.is_some() { SLOW_POLL } else { POLL };
        let (changes, _) = self.changed.wait_timeout_while(changes, timeout, |n| *n == *seen).unwrap();
        let woken = *changes != *seen;
        *seen = *changes;
        drop(changes);
        if woken {
            thread::sleep(SETTLE);
        }
    }

    /// Checks that `host` may have the device and claims it in the same step, so two hosts
    /// asking at once cannot both get it.
    fn reserve(&self, busid: &str, host: &PairedHost, s: &TcpStream) -> Result<Device> {
        let st = self.state()?;
        let dev = self.scan()?.into_iter().find(|d| d.dev.busid == busid).with_context(|| format!("no device at {busid}"))?;
        if let Some(why) = catalog::blocked_reason(&dev.dev) {
            bail!("{busid} is a {why}, which is never shared");
        }
        let id = format!("{:04x}:{:04x}", dev.dev.vid, dev.dev.pid);
        let risk = catalog::risk(&dev.dev);
        match st.withheld(&host.id, &id, risk) {
            Some(why) if risk.is_some_and(|r| r.label() == why) => bail!("{busid} is a {why}; turn it on in Plugover on {} to share it", self.name),
            Some(why) => bail!("{busid} ({id}) is {why} ({})", self.name),
            None => {}
        }
        match risk {
            Some(Risk::Storage) => {
                let used = self.in_use_here(&dev)?;
                ensure!(!used.iter().any(|m| crate::sysfs::part_of_system(m)), "{} runs from this drive", self.name);
                // Windows mounts every drive, so there only open files are in the way.
                #[cfg(windows)]
                crate::windrive::prepare(&crate::windrive::inspect(&dev.instance_id)?)?;
                #[cfg(not(windows))]
                ensure!(used.is_empty(), "{} uses this drive itself ({}); unmount it there first", self.name, used.join(", "));
            }
            Some(Risk::Network) => ensure!(!self.reached_over(s, &dev)?, "this computer reaches {} through this adapter, so it cannot be connected here", self.name),
            None => {}
        }
        ensure!(!dev.attached, "{busid} is already in use");
        // Elsewhere the kernel gets the connection first.
        let ours = !cfg!(target_os = "linux");
        let conn = if ours { Some(s.try_clone()?) } else { None };
        self.claim(busid, host, conn, ours)?;
        Ok(dev)
    }

    /// Why a drive stays here whatever its owner chose: this computer runs from it.
    fn runs_from(&self, dev: &Device) -> Option<String> {
        if catalog::risk(&dev.dev) != Some(Risk::Storage) {
            return None;
        }
        match self.in_use_here(dev) {
            Ok(used) => used.iter().any(|m| crate::sysfs::part_of_system(m)).then(|| format!("{} runs from it", self.name)),
            Err(e) => Some(format!("Check the drive on {} ({e})", self.name)),
        }
    }

    /// Where this computer uses a drive itself; on Windows only whether it runs from it.
    fn in_use_here(&self, dev: &Device) -> Result<Vec<String>> {
        #[cfg(windows)]
        {
            if dev.attached { return Ok(Vec::new()); }
            let system = crate::windrive::inspect(&dev.instance_id)?.iter().any(|v| v.system);
            Ok(system.then(|| "Windows".to_owned()).into_iter().collect())
        }
        #[cfg(target_os = "linux")]
        {
            // The service has folders of its own hidden from it; the first process sees them all.
            let mounts = fs::read_to_string("/proc/1/mountinfo").or_else(|_| fs::read_to_string("/proc/self/mountinfo")).unwrap_or_default();
            Ok(sysfs::storage_in_use(&self.sys, &dev.dev, &mounts, &fs::read_to_string("/proc/swaps").unwrap_or_default()))
        }
        #[cfg(target_os = "android")]
        {
            let _ = dev;
            Ok(crate::android::usb::mounted())
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
        {
            let _ = dev;
            Ok(Vec::new())
        }
    }

    /// Whether `s` comes in through the network adapter `dev`: once that is gone, so is `s`.
    fn reached_over(&self, s: &TcpStream, dev: &Device) -> Result<bool> {
        #[cfg(windows)]
        return crate::winnet::reached(s.local_addr()?.ip(), &dev.instance_id);
        #[cfg(target_os = "linux")]
        {
            let at = s.local_addr()?;
            let at = at.ip().to_canonical();
            Ok(if_addrs::get_if_addrs()?.iter().any(|i| i.ip() == at && sysfs::net_runs_over(&self.sys, &i.name, &dev.dev)))
        }
        // Android does not say which adapter a network runs over, so any wired one may be this.
        #[cfg(target_os = "android")]
        {
            let _ = dev;
            let at = s.local_addr()?.ip().to_canonical();
            Ok(if_addrs::get_if_addrs()?.iter().any(|i| i.ip() == at && ["eth", "usb", "en"].iter().any(|p| i.name.starts_with(p))))
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
        {
            let _ = (s, dev);
            Ok(false)
        }
    }

    /// Claims `busid` for `host`, unless someone has it or it was just taken over for another.
    fn claim(&self, busid: &str, host: &PairedHost, conn: Option<TcpStream>, live: bool) -> Result<()> {
        let mut lent = self.lent.lock().unwrap();
        ensure!(!lent.contains_key(busid), "{busid} is already in use");
        let mut promised = self.promised.lock().unwrap();
        if let Some((id, name, at)) = promised.get(busid)
            && at.elapsed() < PROMISE
            && *id != host.id
        {
            bail!("{busid} was just taken over by {name}");
        }
        promised.remove(busid);
        self.recalled.lock().unwrap().remove(busid);
        lent.insert(busid.into(), Lend { host_id: host.id.clone(), host: host.name.clone(), live, conn, taken: false });
        Ok(())
    }

    /// Lends a Bluetooth device as HID, until the host lets go or the device disconnects.
    fn lend_hid(&self, mut s: TcpStream, magic: &[u8; 4], p: &Pending) -> Result<()> {
        let (host, session) = self.open_session(&mut s, magic)?;
        let mut tag = [0u8; auth::TAG_LEN];
        s.read_exact(&mut tag)?;
        let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
        let mut r = BufReader::new(r);
        let asked: serde_json::Value = proto::recv(&mut r)?;
        let busid = asked["busid"].as_str().unwrap_or_default().to_string();
        ensure!(crate::hid::is_bluetooth(&busid) && proto::valid_busid(&busid), "{} asked for {busid:?}, which is not a Bluetooth busid", host.name);
        ensure!(session.verify(&busid, &tag), "{} failed to prove it is paired", host.name);
        p.proven();
        let dev = (|| {
            let dev = crate::hid::list(&self.sys).into_iter().find(|d| d.busid == busid).with_context(|| format!("no Bluetooth device {busid} is connected"))?;
            let id = format!("{:04x}:{:04x}", dev.info.vid, dev.info.pid);
            if let Some(why) = self.state()?.withheld(&host.id, &id, None) {
                bail!("{busid} ({id}) is {why} ({})", self.name);
            }
            self.claim(&busid, &host, Some(s.try_clone()?), true)?;
            Ok(dev)
        })();
        let dev = match dev {
            Ok(d) => d,
            Err(e) => {
                let _ = crate::hid::refuse(&mut w, &format!("{e:#}"));
                return Err(e);
            }
        };
        eprintln!("lent {busid} ({}) to {}", dev.info.name, host.name);
        // Bluetooth lends raise no USB uevent, so hosts hear about them from here.
        self.bump();
        // Whatever fails from here on, the device is free again below.
        let result = (|| {
            net::tune(&s)?;
            #[cfg(any(windows, target_os = "linux", target_os = "android"))]
            return crate::hid::lend(&dev, r, w, s.try_clone()?);
            #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
            {
                let _ = (r, w);
                Err(anyhow!("this sender cannot lend Bluetooth devices"))
            }
        })();
        // The thread that waits for the device's next report holds the connection too.
        let _ = s.shutdown(std::net::Shutdown::Both);
        self.lent.lock().unwrap().remove(&busid);
        self.bump();
        eprintln!("{busid} is back from {}", host.name);
        result
    }

    /// One request from a paired host, on its own encrypted connection.
    fn request(&self, mut s: TcpStream, magic: &[u8; 4], p: &Pending) -> Result<()> {
        let (host, session) = self.open_session(&mut s, magic)?;
        let mut tag = [0u8; auth::TAG_LEN];
        s.read_exact(&mut tag)?;
        ensure!(session.verify(proto::REQUEST_CONTEXT, &tag), "{} failed to prove it is paired", host.name);
        p.proven();
        let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
        let req: proto::RelayRequest = proto::recv(&mut BufReader::new(r))?;
        let mut details = None;
        let result = match req {
            proto::RelayRequest::Manage { action } => {
                let looks = matches!(action, Action::Info);
                let paired = |st: &RelayState| if looks { still_paired(st, &host).map(drop) } else { self.may_manage(st, &host) };
                self.manage(action, paired).map(|info| {
                    details = Some(info);
                    None
                })
            }
            proto::RelayRequest::Take { busid, expected_owner } => self.may_have(&busid, &host).and_then(|()| self.take(&busid, &host, expected_owner.as_deref())).map(|()| None),
            other => self.state().and_then(|st| self.may_manage(&st, &host)).and_then(|()| bluetooth(other, &host.name, &self.state_path)),
        };
        let reply = match &result {
            Ok(nearby) => proto::RelayReply { ok: true, details, nearby: nearby.clone(), ..Default::default() },
            Err(e) => proto::RelayReply { error: Some(format!("{e:#}")), ..Default::default() },
        };
        proto::send(&mut w, &reply)?;
        result.map(drop)
    }

    /// Reads or changes this installation, for someone `allowed` at the moment of the change.
    fn manage(&self, action: Action, allowed: impl Fn(&RelayState) -> Result<()>) -> Result<serde_json::Value> {
        let st = self.state()?;
        allowed(&st)?;
        #[cfg(target_os = "android")]
        let mut info = crate::android::updates::manage(action)?;
        #[cfg(not(target_os = "android"))]
        let mut info = {
            let (action, seconds) = match action {
                Action::ReconnectInterval { seconds } => {
                    ensure!(matches!(seconds, 15 | 30 | 60 | 120), "Unsupported Bluetooth retry interval");
                    state::update(&self.state_path, |current: &mut RelayState| {
                        allowed(current)?;
                        current.reconnect_seconds = Some(seconds);
                        Ok(())
                    })?;
                    (Action::Info, seconds)
                }
                action => (action, st.reconnect_seconds.unwrap_or(30)),
            };
            let mut info = crate::maintenance::run(action, true)?;
            info["reconnect_seconds"] = seconds.into();
            info
        };
        info["uptime"] = self.started.elapsed().as_secs().into();
        info["hosts"] = st.hosts.len().into();
        info["port"] = st.port.unwrap_or(proto::DEFAULT_PORT).into();
        info["hostname"] = self.name.clone().into();
        Ok(info)
    }

    fn may_manage(&self, st: &RelayState, host: &PairedHost) -> Result<()> {
        ensure!(!still_paired(st, host)?.no_manage, "This computer may not manage {}. Turn that on in Plugover there, under Paired receivers.", self.name);
        Ok(())
    }

    /// Refuses what `host` could not use anyway, before anyone loses it to it.
    fn may_have(&self, busid: &str, host: &PairedHost) -> Result<()> {
        let st = self.state()?;
        let current = st.hosts.iter().find(|h| h.id == host.id).context("Receiver no longer paired")?;
        ensure!(!current.free_only, "This computer can only connect free devices. Wait for the other computer to return it.");
        let known = |d: &crate::sysfs::UsbDevice| {
            let known = self.known.lock().unwrap();
            known.get(&(d.busid.clone(), d.vid, d.pid)).map_or_else(|| catalog::risk(d), |(_, risk)| *risk)
        };
        let id = if crate::hid::is_bluetooth(busid) {
            crate::hid::list(&self.sys).iter().find(|d| d.busid == busid).map(|d| (d.info.vid, d.info.pid, None))
        } else {
            self.devices()?.iter().find(|d| d.dev.busid == busid).map(|d| (d.dev.vid, d.dev.pid, known(&d.dev)))
        };
        if let Some((vid, pid, risk)) = id
            && let Some(why) = st.withheld(&host.id, &format!("{vid:04x}:{pid:04x}"), risk)
        {
            bail!("{busid} is {why} ({})", self.name);
        }
        Ok(())
    }

    /// Takes a device back from the host that has it, for `host`, and waits until it is back.
    fn take(&self, busid: &str, host: &PairedHost, expected_owner: Option<&str>) -> Result<()> {
        {
            let mut lent = self.lent.lock().unwrap();
            let l = lent.get_mut(busid).with_context(|| format!("no receiver has {busid} from {}", self.name))?;
            ensure!(l.host_id != host.id, "{} has {busid} already", host.name);
            ensure!(expected_owner.is_none_or(|owner| owner == l.host), "{} now has {busid}; check the device before taking over", l.host);
            ensure!(!l.taken, "{busid} is already being taken over");
            eprintln!("{} takes {busid} over from {}", host.name, l.host);
            l.taken = true;
            self.promised.lock().unwrap().insert(busid.into(), (host.id.clone(), host.name.clone(), Instant::now()));
        }
        for _ in 0..30 {
            self.tend();
            if !self.lent.lock().unwrap().contains_key(busid) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        bail!("{busid} did not come back from the receiver that had it")
    }

    fn control(&self, mut s: TcpStream, magic: &[u8; 4], p: &Pending) -> Result<()> {
        let (host, session) = self.open_session(&mut s, magic)?;
        let mut tag = [0u8; auth::TAG_LEN];
        s.read_exact(&mut tag)?;
        ensure!(session.verify(proto::CONTROL_CONTEXT, &tag), "{} failed to prove it is paired", host.name);
        p.proven();
        net::tune(&s)?;
        s.set_write_timeout(Some(HEARTBEAT))?;
        let _online = local::Online::new(self, &host.id);
        let wireless = net::wireless(s.local_addr()?.ip());
        #[cfg(any(target_os = "linux", windows))]
        let wake = crate::wake::cards();
        // A phone sleeps in its own way, in which the app keeps running.
        #[cfg(not(any(target_os = "linux", windows)))]
        let wake = Vec::new();
        let (r, w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, true);
        // Pings come in on the same connection; answering them shares the writer.
        let w = Arc::new(Mutex::new(w));
        let (mut r, pong) = (BufReader::new(r), w.clone());
        thread::spawn(move || {
            while let Ok(Ping { ping }) = proto::recv(&mut r) {
                if proto::send(&mut *pong.lock().unwrap(), &Pong { pong: ping }).is_err() {
                    break;
                }
            }
        });
        let result = (|| {
            let (mut last, mut sent_at) = (None, Instant::now());
            let mut seen = *self.changes.lock().unwrap();
            loop {
                ensure!(!self.stopped(), "sharing was turned off");
                let st = self.state()?;
                ensure!(st.hosts.iter().any(|h| h.id == host.id), "{} was unpaired", host.name);
                let snap = Snapshot { wireless, wake: wake.clone(), ..self.snapshot(&st, &host)? };
                if last.as_ref() != Some(&snap) || sent_at.elapsed() >= HEARTBEAT {
                    proto::send(&mut *w.lock().unwrap(), &snap)?;
                    (last, sent_at) = (Some(snap), Instant::now());
                }
                self.wait(&mut seen);
            }
        })();
        // Ends the ping reader too.
        let _ = s.shutdown(std::net::Shutdown::Both);
        result
    }

    fn snapshot(&self, st: &RelayState, host: &PairedHost) -> Result<Snapshot> {
        let mut devices = self.here(true)?;
        for d in &mut devices {
            if d.identity.blocked.is_none() {
                d.identity.blocked = st.withheld(&host.id, &d.id, d.risk).map(str::to_string);
            }
            #[cfg(target_os = "android")]
            if d.identity.blocked.is_none() && crate::android::waiting(&d.busid) {
                d.identity.blocked = Some(format!("Allow it in Plugover on {}", self.name));
            }
        }
        let now = st.hosts.iter().find(|h| h.id == host.id);
        Ok(Snapshot {
            free_only: now.is_some_and(|h| h.free_only),
            no_manage: now.is_some_and(|h| h.no_manage),
            using: self.lent.lock().unwrap().values().any(|l| l.host_id == host.id),
            wireless: false, wake: vec![],
            relay_id: self.id.clone(), relay: self.name.clone(), devices, version: proto::VERSION.into(),
            #[cfg(any(target_os = "linux", windows))]
            bluetooth: crate::bluetooth::adapter(&self.sys),
            #[cfg(not(any(target_os = "linux", windows)))]
            bluetooth: false,
        })
    }

    /// Everything plugged in here and who has it, before anyone's rules. `bluetooth`: also what is
    /// connected over Bluetooth.
    pub(crate) fn here(&self, bluetooth: bool) -> Result<Vec<DeviceInfo>> {
        let loans = self.lent.lock().unwrap();
        let mut lent: HashMap<String, (String, bool)> = loans.iter().map(|(b, l)| (b.clone(), (l.host.clone(), false))).collect();
        // A device taken over shows as the new host's while it waits for it, so others leave it.
        for (busid, (_, name, at)) in self.promised.lock().unwrap().iter() {
            if at.elapsed() < PROMISE {
                lent.entry(busid.clone()).or_insert_with(|| (name.clone(), true));
            }
        }
        drop(loans);
        let recalled = self.recalled.lock().unwrap().clone();
        let found = self.devices()?;
        let known = self.known.lock().unwrap();
        #[cfg(target_os = "linux")]
        let looked = self.looked.lock().unwrap();
        let mut devices: Vec<DeviceInfo> = found
            .iter()
            .map(|#[allow(unused_variables)] device @ Device { dev: d, attached, #[cfg(windows)] instance_id, .. }| {
                let (mut identity, risk) = known[&(d.busid.clone(), d.vid, d.pid)].clone();
                let id = format!("{:04x}:{:04x}", d.vid, d.pid);
                // Asked again before a drive is lent.
                #[cfg(target_os = "linux")]
                let now = looked.get(&d.busid).cloned().unwrap_or_default();
                #[cfg(target_os = "linux")]
                let why = now.blocked;
                #[cfg(not(target_os = "linux"))]
                let why = self.runs_from(device);
                identity.blocked = why.or(identity.blocked);
                DeviceInfo {
                    busid: d.busid.clone(),
                    id,
                    identity,
                    // Attached but not by us: WSL or another USB/IP client on Windows.
                    lent_to: lent.get(&d.busid).map(|(name, _)| name.clone()).or_else(|| attached.then(|| proto::OTHER_CLIENT.into())),
                    reserved: lent.get(&d.busid).is_some_and(|(_, reserved)| *reserved),
                    recalled: recalled.contains(&d.busid),
                    serial: d.serial.clone(),
                    risk,
                    #[cfg(target_os = "linux")]
                    battery: now.battery,
                    // Lent out, its driver runs on the host.
                    #[cfg(windows)]
                    battery: if *attached { None } else {
                        let mut watched = self.watched.lock().unwrap();
                        watched.entry(instance_id.clone()).or_default().get(&crate::winhid::Place::Instance(instance_id.clone()), &format!("{:04x}:{:04x}", d.vid, d.pid), false).0
                    },
                    #[cfg(not(any(target_os = "linux", windows)))]
                    battery: None,
                }
            })
            .collect();
        if bluetooth {
            for d in crate::hid::list(&self.sys) {
                let id = format!("{:04x}:{:04x}", d.info.vid, d.info.pid);
                let name = catalog::catalog_title(&id).unwrap_or_else(|| d.info.name.clone());
                devices.push(DeviceInfo {
                    battery: self.bt_battery(&d.busid),
                    lent_to: lent.get(&d.busid).map(|(name, _)| name.clone()),
                    reserved: lent.get(&d.busid).is_some_and(|(_, reserved)| *reserved),
                    recalled: recalled.contains(&d.busid),
                    identity: Identity {
                        title: name.clone(),
                        name,
                        maker: String::new(),
                        kind: catalog::hid_kind(&d.descriptor()).unwrap_or(catalog::Kind::Other),
                        source: catalog::Source::Device,
                        #[cfg(windows)]
                        blocked: d.windows.blocked,
                        #[cfg(not(windows))]
                        blocked: None,
                    },
                    busid: d.busid,
                    id,
                    // The busid is its Bluetooth address already.
                    serial: None,
                    risk: None,
                });
            }
        }
        Ok(devices)
    }

    /// A Bluetooth device's battery: from its kernel driver, or else from BlueZ (asked at most
    /// every `BLUEZ_BATTERIES`).
    #[cfg(target_os = "linux")]
    fn bt_battery(&self, busid: &str) -> Option<proto::Battery> {
        let address = busid.strip_prefix("bt-")?;
        if let Some(b) = sysfs::battery(&self.sys, |dev| sysfs::uniq(dev).as_deref() == Some(address)) {
            return Some(b);
        }
        let mut cache = self.bluez_batteries.lock().unwrap();
        if cache.as_ref().is_none_or(|(at, _)| at.elapsed() >= BLUEZ_BATTERIES) {
            *cache = Some((Instant::now(), crate::bluetooth::batteries().unwrap_or_default()));
        }
        let percent = *cache.as_ref()?.1.get(address)?;
        Some(proto::Battery { percent, charging: false })
    }

    /// A Bluetooth device's battery, as Windows shows it. Its Bluetooth service can take long to
    /// answer or not answer at all, so it is asked on the side.
    #[cfg(windows)]
    fn bt_battery(&self, busid: &str) -> Option<proto::Battery> {
        let address = busid.strip_prefix("bt-")?;
        let mut all = self.batteries.lock().unwrap();
        if !all.busy && all.at.is_none_or(|at| at.elapsed() >= BLUEZ_BATTERIES) {
            all.busy = true;
            let batteries = self.batteries.clone();
            thread::spawn(move || {
                let now = crate::bluetooth::batteries();
                let mut all = batteries.lock().unwrap();
                (all.busy, all.at) = (false, Some(Instant::now()));
                all.of = now.unwrap_or_default();
            });
        }
        Some(proto::Battery { percent: *all.of.get(address)?, charging: false })
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn bt_battery(&self, _busid: &str) -> Option<proto::Battery> {
        None
    }

    fn pair(&self, s: TcpStream) -> Result<()> {
        let from = s.peer_addr()?.ip();
        let mut w = s.try_clone()?;
        let refuse = |w: &mut TcpStream, reason: String| {
            let _ = proto::send(w, &PairReply::Refused { reason: reason.clone() });
            anyhow!(reason)
        };
        // One at a time, so wrong guesses are counted in order.
        let Ok(_guard) = self.pairing.try_lock() else {
            return Err(refuse(&mut w, "another pairing is in progress".into()));
        };
        let mut r = BufReader::new(s);
        let hello: PairHello = proto::recv(&mut r)?;
        let window_path = PairingWindow::path(&self.state_path);
        let window: PairingWindow = state::load(&window_path)?;
        if !window.is_open() {
            let _ = fs::remove_file(&window_path);
            return Err(refuse(&mut w, format!("pairing is closed; {CODE_HINT} on the sender for a code")));
        }
        if !window.anywhere && !net::local(from) {
            return Err(refuse(
                &mut w,
                format!("the sender pairs only with receivers on its own network or a VPN; for one elsewhere, {ANYWHERE_HINT}"),
            ));
        }
        let host_id: auth::HostId =
            hex::decode(&hello.host_id).ok().and_then(|b| b.try_into().ok()).context("pairing request has a malformed id")?;
        let host_msg = hex::decode(&hello.pake).context("pairing request has a malformed key")?;
        let (pake, msg) = auth::pake_start(&window.code, false);
        proto::send(&mut w, &PairReply::Pake { relay_id: self.id.clone(), relay: self.name.clone(), pake: hex::encode(msg) })?;
        let confirm: PairConfirm = proto::recv(&mut r)?;
        let key = auth::pake_finish(pake, &host_msg).context("pairing request has a malformed key")?;
        // The host proves the code first; a wrong guess learns nothing and costs an attempt.
        if !auth::verify(&key, &host_id, auth::CONFIRM_HOST, &hex::decode(confirm.tag).unwrap_or_default()) {
            let reason = state::update(&window_path, |current: &mut PairingWindow| {
                // `plugover code` may have opened a new window meanwhile; that one keeps its tries.
                if current.code != window.code {
                    return Ok(format!("wrong code from {}; a new code was printed since", hello.name));
                }
                current.attempts = current.attempts.saturating_sub(1);
                Ok(match current.attempts {
                    0 => format!("wrong code; too many tries, so pairing is closed until you {CODE_HINT} again"),
                    n => format!("wrong code from {} ({n} tries left)", hello.name),
                })
            })?;
            return Err(refuse(&mut w, reason));
        }

        let host = PairedHost { id: hex::encode(host_id), name: hello.name.clone(), key: hex::encode(key), ..Default::default() };
        state::update(&self.state_path, |st: &mut RelayState| {
            st.hosts.retain(|h| h.id != host.id);
            st.hosts.push(host);
            Ok(())
        })?;
        // A code pairs one host.
        let _ = fs::remove_file(&window_path);
        proto::send(&mut w, &PairReply::Paired { tag: hex::encode(auth::sign(&key, &host_id, auth::CONFIRM_RELAY)) })?;
        eprintln!("paired with {}", hello.name);
        Ok(())
    }

    /// Takes devices back from hosts that let go, died or were unpaired.
    // ponytail: runs every second; a uevent watch would react to a dropped link instantly.
    fn tend(&self) {
        #[cfg(target_os = "linux")]
        self.reclaim();
        if self.lent.lock().unwrap().is_empty() {
            return;
        }
        // Unreadable state revokes nothing: a broken file should not unplug anyone's wheel.
        let paired: Option<Vec<String>> = self.state().ok().map(|st| st.hosts.into_iter().map(|h| h.id).collect());
        self.lent.lock().unwrap().retain(|busid, l| {
            let unpaired = l.live && paired.as_ref().is_some_and(|p| !p.contains(&l.host_id));
            if unpaired {
                eprintln!("{} was unpaired; taking {busid} back", l.host);
            }
            let revoked = unpaired || (l.live && l.taken);
            self.keep(busid, l, revoked)
        });
    }

    /// Gives back what usbip-host holds for no host. A device unplugged while lent stays in its
    /// table (the kernel cannot drop the entry while the device is gone), so whatever is plugged
    /// into that port next goes to usbip-host instead of its own driver; and a release that failed
    /// is tried again here.
    #[cfg(target_os = "linux")]
    fn reclaim(&self) {
        let claimed = sysfs::export_claimed(&self.sys);
        if claimed.is_empty() {
            return;
        }
        // Held throughout, so a host claiming the device now waits until it is back.
        let lent = self.lent.lock().unwrap();
        for busid in claimed.iter().filter(|b| !lent.contains_key(*b) && sysfs::export_holds(&self.sys, b)) {
            match sysfs::export_release(&self.sys, busid) {
                Ok(()) => eprintln!("gave {busid} back to its local driver (usbip-host held it for no receiver)"),
                Err(e) => eprintln!("could not give {busid} back: {e}"),
            }
        }
    }

    /// Whether `tend` keeps tracking the device.
    #[cfg(target_os = "linux")]
    fn keep(&self, busid: &str, l: &Lend, revoked: bool) -> bool {
        if !l.live {
            return true;
        }
        // Bluetooth lends end when `lend_hid` returns; closing the connection makes it return.
        if crate::hid::is_bluetooth(busid) {
            if revoked && let Some(c) = &l.conn {
                let _ = c.shutdown(std::net::Shutdown::Both);
            }
            return true;
        }
        match sysfs::export_status(&self.sys, busid) {
            Some(2) if !revoked => true,
            None => false,
            Some(_) => {
                match sysfs::export_release(&self.sys, busid) {
                    Ok(()) => eprintln!("{busid} is back from {}", l.host),
                    Err(e) => {
                        eprintln!("could not take back {busid}: {e}");
                        return revoked;
                    }
                }
                false
            }
        }
    }

    /// `lend` removes the entry itself once the copy loop ends.
    #[cfg(not(target_os = "linux"))]
    fn keep(&self, _busid: &str, l: &Lend, revoked: bool) -> bool {
        if revoked && let Some(c) = &l.conn {
            let _ = c.shutdown(std::net::Shutdown::Both);
        }
        true
    }
}

/// Tells the host its import failed, and `why` unless that is empty; through `crypt` when it
/// encrypts and the kernel does not already.
fn refuse(s: &TcpStream, crypt: Option<&auth::Session>, why: &str) -> std::io::Result<()> {
    match crypt {
        Some(session) => usbip::write_refusal(&mut tls::wrap(std::io::empty(), s, session, true).1, why),
        None => usbip::write_refusal(&mut &*s, why),
    }
}

/// Removes a paired host by name or id; anything it has is taken back within a second.
pub fn unpair(state_path: &Path, who: &str) -> Result<PairedHost> {
    state::update(state_path, |st: &mut RelayState| {
        let host = st.host(who).cloned().with_context(|| format!("no paired receiver called {who} (see `plugover status`)"))?;
        st.hosts.retain(|h| h.id != host.id);
        Ok(host)
    })
}

/// Changing takeover rights leaves the list of models alone.
pub fn set_takeover(path: &Path, who: &str, allow: bool) -> Result<RelayState> {
    state::update(path, |st: &mut RelayState| {
        one_host(&mut st.hosts, who)?.free_only = !allow;
        Ok(())
    })?;
    state::load(path)
}

/// Whether a paired host may change things on this relay, not only use its devices.
pub fn set_managing(path: &Path, who: &str, allow: bool) -> Result<RelayState> {
    state::update(path, |st: &mut RelayState| {
        one_host(&mut st.hosts, who)?.no_manage = !allow;
        Ok(())
    })?;
    state::load(path)
}

fn still_paired<'a>(st: &'a RelayState, host: &PairedHost) -> Result<&'a PairedHost> {
    st.hosts.iter().find(|h| h.id == host.id && h.key == host.key).context("Receiver no longer paired")
}

/// What to know before sharing such a device.
pub fn warning(risk: Risk) -> &'static str {
    match risk {
        Risk::Storage => "If the network drops while files are being written, it is like pulling the drive out: the files can be damaged. Eject it on the other computer before it is returned.",
        Risk::Network => "This computer loses the connection it has through this adapter while another one uses it. Keep a second way to reach it.",
    }
}

/// One model turned on or off with `share`.
#[derive(Clone, Copy)]
pub struct Change<'a> {
    pub device: &'a str,
    pub on: bool,
    /// It is storage or a network adapter, which the share list does not cover.
    pub risk: Option<Risk>,
}

/// Turns a model on or off for every host, or for one paired host (`with`); `None` shares
/// everything again, except storage and network adapters.
pub fn share(state_path: &Path, with: Option<&str>, change: Option<Change>) -> Result<RelayState> {
    state::update(state_path, |st: &mut RelayState| {
        let device = change.map(|c| state::device_id(c.device)).transpose()?;
        if let (None, Some(c), Some(device)) = (with, change.filter(|c| c.risk.is_some()), &device) {
            st.risky.retain(|d| d != device);
            if c.on {
                st.risky.push(device.clone());
            }
            return Ok(());
        }
        let (share, unshared) = match with {
            None => (&mut st.share, &mut st.unshared),
            Some(who) => {
                let h = one_host(&mut st.hosts, who)?;
                (&mut h.share, &mut h.unshared)
            }
        };
        match (change, device) {
            (Some(c), Some(device)) => state::set_shared(share, unshared, &device, c.on),
            _ => (*share, *unshared) = (None, Vec::new()),
        }
        Ok(())
    })?;
    state::load(state_path)
}

/// Shares these models and nothing else.
pub fn share_only(path: &Path, chosen: &[(Option<Risk>, String)]) -> Result<RelayState> {
    state::update(path, |st: &mut RelayState| {
        let those = |risky: bool| chosen.iter().filter(|(risk, _)| risk.is_some() == risky).map(|(_, id)| state::device_id(id)).collect::<Result<Vec<_>>>();
        (st.share, st.risky, st.unshared) = (Some(those(false)?), those(true)?, Vec::new());
        Ok(())
    })?;
    state::load(path)
}

/// The paired host called `who`, or with that id.
fn one_host<'a>(hosts: &'a mut [PairedHost], who: &str) -> Result<&'a mut PairedHost> {
    let mut found = hosts.iter_mut().filter(|h| h.is(who));
    let host = found.next().with_context(|| format!("no paired receiver called {who} (see `plugover status`)"))?;
    ensure!(found.next().is_none(), "several computers match; use the receiver id from plugover status");
    Ok(host)
}

/// Opens pairing for `PAIR_MINUTES` and returns the code to type on the host. Without `anywhere`,
/// only hosts on a local network or a VPN may use it.
pub fn open_pairing(state_path: &Path, anywhere: bool) -> Result<String> {
    state::update(&PairingWindow::path(state_path), |window: &mut PairingWindow| {
        *window = PairingWindow { code: auth::new_code(), expires: state::now() + PAIR_MINUTES * 60, attempts: PAIR_ATTEMPTS, anywhere };
        Ok(window.code.clone())
    })
}

/// Pairing on a host's behalf; the reply lists what this computer knows afterwards.
fn bluetooth(req: proto::RelayRequest, host: &str, path: &Path) -> Result<Option<Vec<crate::bluetooth::Nearby>>> {
    #[cfg(any(target_os = "linux", windows))]
    {
        use crate::bluetooth as bt;
        let annotate = |mut devices: Vec<bt::Nearby>| -> Result<_> {
            let saved = state::load::<RelayState>(path)?.reconnect;
            for d in &mut devices { d.reconnect = Some(saved.contains(&d.address)); }
            Ok(Some(devices))
        };
        let preference = |addr: &str, enabled: bool| state::update(path, |st: &mut RelayState| {
            st.reconnect.retain(|a| a != addr);
            if enabled { st.reconnect.push(addr.to_string()); }
            Ok(())
        });
        match req {
            proto::RelayRequest::BtScan { seconds: 0 } => return annotate(bt::known()?),
            proto::RelayRequest::BtScan { seconds } => return annotate(bt::scan(seconds.clamp(1, 30))?),
            proto::RelayRequest::BtReconnect { address, on } => {
                let addr = bt::address(&address)?;
                ensure!(!on || bt::known()?.iter().any(|d| d.paired && d.address == addr), "Pair this device first");
                preference(&addr, on)?;
            }
            proto::RelayRequest::BtPair { address } => {
                eprintln!("{host} pairs Bluetooth device {address}");
                bt::pair(&bt::address(&address)?)?;
            }
            proto::RelayRequest::BtForget { address } => {
                eprintln!("{host} forgets Bluetooth device {address}");
                let addr = bt::address(&address)?;
                preference(&addr, false)?;
                bt::forget(&addr)?;
            }
            proto::RelayRequest::BtDisconnect { address } => {
                let addr = bt::address(&address)?;
                preference(&addr, false)?;
                bt::disconnect(&addr)?;
            }
            proto::RelayRequest::Manage { .. } |
            proto::RelayRequest::Take { .. } => unreachable!(),
        }
        // The operation succeeded even if BlueZ goes away before the follow-up read.
        bt::known().ok().map_or(Ok(None), annotate)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (req, host, path);
        bail!("this sender cannot pair Bluetooth devices")
    }
}

// The fake device tree is sysfs; the Windows relay asks usbipd-win instead.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{host, state::PairedRelay};
    use std::fs;

    impl Relay {
        pub(crate) fn accept_one(&self, listener: TcpListener) -> Result<()> {
            let (s, peer) = listener.accept()?;
            let ip = peer.ip();
            assert!(admit(&self.unproven, ip));
            self.handle(s, &Pending { unproven: &self.unproven, ip, done: AtomicBool::new(false) })
        }
    }

    #[test]
    fn the_log_says_once_why_a_receiver_cannot_connect() {
        let told = Told::default();
        let (a, b) = ("192.168.1.2".parse().unwrap(), "192.168.1.3".parse().unwrap());
        assert!(news(&told, a, "other version"));
        assert!(!news(&told, a, "other version"));
        assert!(news(&told, a, "not paired") && news(&told, b, "other version"));
    }

    #[test]
    fn paired_host_watches_devices_and_strangers_are_refused() {
        let root = std::env::temp_dir().join(format!("plugover-relay-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dev = root.join("sys/bus/usb/devices/1-2");
        fs::create_dir_all(&dev).unwrap();
        for (f, v) in [("busnum", "1"), ("devnum", "5"), ("speed", "12"), ("idVendor", "046d"), ("idProduct", "c24f")] {
            fs::write(dev.join(f), v).unwrap();
        }
        let key = hex::encode([9u8; 32]);
        let st = RelayState {
            id: "r1".into(),
            port: None,
            hosts: vec![PairedHost { id: hex::encode([1u8; 8]), name: "desktop".into(), key: key.clone(), ..Default::default() }],
            ..Default::default()
        };
        state::save(&root.join("relay.toml"), &st).unwrap();

        let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = relay.clone();
        thread::spawn(move || server.accept(listener));

        let mut paired = PairedRelay {
            id: "r1".into(),
            name: "relay".into(),
            address,
            named: None, wake: vec![],
            host_id: hex::encode([1u8; 8]),
            key: key.clone(),
        };
        let mut seen = None;
        host::watch(
            &paired,
            |snap| {
                seen = Some(snap);
                false
            },
            |_| {},
        )
        .unwrap();
        let snap = seen.expect("a snapshot arrives");
        assert_eq!((snap.relay_id.as_str(), snap.devices.len()), ("r1", 1));

        // A relay too old for the handshake hangs up on it.
        let real = std::mem::replace(&mut paired.address, old_relay());
        let err = host::watch(&paired, |_| false, |_| {}).unwrap_err();
        assert!(format!("{err:#}").contains("older Plugover"), "{err:#}");
        assert!(format!("{:#}", host::pair(&paired.address, "desktop", "482913").unwrap_err()).contains("older Plugover"));
        paired.address = real;
        assert_eq!((snap.devices[0].id.as_str(), snap.devices[0].identity.title.as_str()), ("046d:c24f", "Logitech G29 Driving Force"));

        // The relay answers the host's pings, so the link gets timed.
        let rtt = std::cell::Cell::new(None);
        host::watch(&paired, |_| rtt.get().is_none(), |d| rtt.set(Some(d))).unwrap();
        assert!(rtt.get().is_some_and(|d| d < Duration::from_secs(1)), "{:?}", rtt.get());

        paired.key = hex::encode([8u8; 32]);
        assert!(host::watch(&paired, |_| false, |_| {}).is_err(), "a wrong key gets no snapshots");
        paired.key = key;

        // This fake sysfs has no usbip-host, so handing the device over fails; the claim on it
        // must not outlive the attempt.
        #[cfg(target_os = "linux")]
        {
            let Err(err) = crate::vhci::attach(&root.join("sys"), &paired, "1-2", None, None) else { panic!("attached without usbip-host") };
            assert!(format!("{err:#}").contains("refused"), "the refusal arrives encrypted: {err:#}");
            assert!(relay.lent.lock().unwrap().is_empty(), "a failed lend leaves nothing claimed");
            // Neither a channel without the handshake nor the handshake from before 0.21, which had
            // no key exchange, gets an answer: nobody in the middle can ask for a weaker one.
            for magic in [proto::DATA, proto::CONTROL, b"PLV3"] {
                let mut s = TcpStream::connect(&paired.address).unwrap();
                s.write_all(magic).unwrap();
                s.write_all(&[1u8; 8]).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                // Hung up on, with or without reading the rest.
                assert!(!matches!(s.read(&mut [0u8; 32]), Ok(n) if n > 0), "{} is refused", String::from_utf8_lossy(magic));
            }
            // One that pairs as before 0.21 is told why not.
            let mut s = TcpStream::connect(&paired.address).unwrap();
            s.write_all(b"PLP2{\"name\":\"old\"}\n").unwrap();
            let reply: PairReply = proto::recv(&mut BufReader::new(s)).unwrap();
            assert!(matches!(&reply, PairReply::Refused { reason } if reason.contains("update both")), "{reply:?}");
        }

        // The share list applies to a running relay right away.
        share_only(&root.join("relay.toml"), &[(None, "045e:028e".into())]).unwrap();
        let mut seen = None;
        host::watch(
            &paired,
            |snap| {
                seen = Some(snap);
                false
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(seen.unwrap().devices[0].identity.blocked.as_deref(), Some("not shared by the sender"));

        let request = proto::RelayRequest::Manage { action: Action::Info };
        let details = host::request(&paired, &request).unwrap().details.unwrap();
        assert_eq!(details["current"], proto::VERSION);
        assert_eq!(details["hosts"], 1);
        assert_eq!(details["port"], proto::DEFAULT_PORT);
        assert!(details.get("key").is_none());
        let interval = |seconds| proto::RelayRequest::Manage { action: Action::ReconnectInterval { seconds } };
        assert!(host::request(&paired, &interval(1)).is_err());
        host::request(&paired, &interval(60)).unwrap();
        assert_eq!(relay.state().unwrap().reconnect_seconds, Some(60));
        let invalid = || proto::RelayRequest::BtReconnect { address: "bad".into(), on: true };
        assert!(host::request(&paired, &invalid()).is_err());

        // One that may not manage the relay still sees how it is, and changes nothing there.
        let rules = root.join("relay.toml");
        let limited = set_managing(&rules, "Desktop", false).unwrap();
        assert!(relay.snapshot(&limited, &limited.hosts[0]).unwrap().no_manage);
        let refused = |req: proto::RelayRequest| format!("{:#}", host::request(&paired, &req).unwrap_err()).contains("may not manage");
        for action in [Action::ReconnectInterval { seconds: 30 }, Action::Check, Action::Install { version: "99.0.0".into() }] {
            assert!(refused(proto::RelayRequest::Manage { action }));
        }
        let address = || "AA:BB:CC:DD:EE:FF".to_string();
        for req in [
            invalid(),
            proto::RelayRequest::BtScan { seconds: 0 },
            proto::RelayRequest::BtPair { address: address() },
            proto::RelayRequest::BtForget { address: address() },
            proto::RelayRequest::BtDisconnect { address: address() },
        ] {
            assert!(refused(req));
        }
        assert_eq!(relay.state().unwrap().reconnect_seconds, Some(60));
        host::request(&paired, &request).unwrap();
        set_managing(&rules, "desktop", true).unwrap();
        host::request(&paired, &interval(30)).unwrap();

        let only = share_only(&rules, &[(None, "046D:c24f".into()), (Some(Risk::Storage), "0781:5581".into())]).unwrap();
        assert_eq!((only.share, only.risky, only.unshared), (Some(vec!["046d:c24f".into()]), vec!["0781:5581".to_string()], vec![]));

        // So does unpairing: the host is told, not just dropped.
        assert_eq!(unpair(&root.join("relay.toml"), "desktop").unwrap().name, "desktop");
        let err = host::watch(&paired, |_| false, |_| {}).unwrap_err();
        assert!(err.downcast_ref::<std::io::Error>().and_then(|e| e.get_ref()).is_some_and(|e| e.is::<proto::Unpaired>()));
        assert!(format!("{err:#}").contains("pair again"), "{err:#}");
        assert!(unpair(&root.join("relay.toml"), "desktop").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    fn on(device: &str) -> Change<'_> {
        Change { device, on: true, risk: None }
    }

    #[test]
    fn a_drive_is_shared_once_someone_turns_it_on() {
        let root = std::env::temp_dir().join(format!("plugover-relay-risk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (busid, id, class) in [("1-2", ("0781", "5581"), "08"), ("1-3", ("046d", "c24f"), "03")] {
            let dev = root.join("sys/bus/usb/devices").join(busid);
            let iface = dev.join(format!("{busid}:1.0"));
            fs::create_dir_all(&iface).unwrap();
            fs::write(iface.join("bInterfaceClass"), class).unwrap();
            for (f, v) in [("busnum", "1"), ("devnum", "5"), ("speed", "480"), ("idVendor", id.0), ("idProduct", id.1)] {
                fs::write(dev.join(f), v).unwrap();
            }
        }
        let rules = root.join("relay.toml");
        let host = |n: u8, name: &str| PairedHost { id: hex::encode([n; 8]), name: name.into(), key: hex::encode([n; 32]), ..Default::default() };
        let (desktop, laptop) = (host(1, "desktop"), host(2, "laptop"));
        state::save(&rules, &RelayState { id: "r1".into(), hosts: vec![desktop.clone(), laptop.clone()], ..Default::default() }).unwrap();
        let relay = Relay::open(root.join("sys"), rules.clone()).unwrap();
        let blocked = |h: &PairedHost| relay.snapshot(&relay.state().unwrap(), h).unwrap().devices.into_iter().map(|d| d.identity.blocked).collect::<Vec<_>>();
        assert_eq!(blocked(&desktop), [Some("storage device".into()), None]);
        let (s, _other) = net::loopback().unwrap();
        let refused = |h: &PairedHost| format!("{:#}", relay.reserve("1-2", h, &s).err().expect("refused"));
        assert!(refused(&desktop).contains("turn it on"), "{}", refused(&desktop));

        let stick = Change { device: "0781:5581", on: true, risk: Some(Risk::Storage) };
        share(&rules, None, Some(stick)).unwrap();
        assert_eq!(blocked(&desktop), [None, None], "and the rest stays shared");
        share(&rules, Some("laptop"), Some(Change { on: false, ..stick })).unwrap();
        assert_eq!(blocked(&laptop), [Some("not shared with this computer".into()), None]);
        assert!(relay.reserve("1-2", &desktop, &s).is_ok());
        relay.lent.lock().unwrap().clear();

        // Turning one model off leaves the others, also ones plugged in later.
        share(&rules, None, Some(Change { on: false, ..on("046d:c24f") })).unwrap();
        assert_eq!(blocked(&desktop), [None, Some("not shared by the sender".into())]);
        assert!(relay.state().unwrap().share.is_none());
        share(&rules, None, Some(on("046d:c24f"))).unwrap();
        assert_eq!(blocked(&desktop), [None, None], "turning it on again starts no list");
        share(&rules, None, Some(Change { on: false, ..stick })).unwrap();
        assert_eq!(blocked(&desktop)[0].as_deref(), Some("storage device"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn devices_are_looked_at_again_once_something_is_plugged_in_or_out() {
        let root = std::env::temp_dir().join(format!("plugover-relay-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let plug = |busid: &str, pid: &str| {
            let dev = root.join("sys/bus/usb/devices").join(busid);
            fs::create_dir_all(&dev).unwrap();
            for (f, v) in [("busnum", "1"), ("devnum", "5"), ("speed", "12"), ("idVendor", "046d"), ("idProduct", pid)] {
                fs::write(dev.join(f), v).unwrap();
            }
        };
        plug("1-2", "c24f");
        let relay = Relay::open(root.join("sys"), root.join("relay.toml")).unwrap();
        let here = || relay.here(false).unwrap().into_iter().map(|d| (d.busid, d.identity.title)).collect::<Vec<_>>();
        *relay.changes.lock().unwrap() = Some(0);
        let first = here();
        assert_eq!(first.len(), 1);
        plug("1-3", "c294");
        assert_eq!(here(), first, "nothing was reported");
        relay.bump();
        assert_eq!(here().len(), 2);
        // Another device in the same port is told apart.
        plug("1-2", "c266");
        relay.bump();
        assert_ne!(here()[0].1, first[0].1);
        // Without reports it looks by itself.
        *relay.changes.lock().unwrap() = None;
        fs::remove_dir_all(root.join("sys/bus/usb/devices/1-3")).unwrap();
        thread::sleep(POLL);
        assert_eq!(here().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_host_takes_a_device_over_and_the_relay_keeps_it_for_it() {
        let root = std::env::temp_dir().join(format!("plugover-relay-take-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dev = root.join("sys/bus/usb/devices/1-2");
        fs::create_dir_all(&dev).unwrap();
        for (f, v) in [("busnum", "1"), ("devnum", "5"), ("speed", "12"), ("idVendor", "046d"), ("idProduct", "c24f")] {
            fs::write(dev.join(f), v).unwrap();
        }
        let host = |n: u8, name: &str| PairedHost { id: hex::encode([n; 8]), name: name.into(), key: hex::encode([n; 32]), ..Default::default() };
        let (desktop, laptop) = (host(1, "desktop"), host(2, "laptop"));
        let st = RelayState { id: "r1".into(), hosts: vec![desktop.clone(), laptop.clone()], ..Default::default() };
        state::save(&root.join("relay.toml"), &st).unwrap();
        let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = relay.clone();
        thread::spawn(move || server.accept(listener));
        let paired = |h: &PairedHost| PairedRelay {
            id: "r1".into(),
            name: "relay".into(),
            address: address.clone(),
            named: None, wake: vec![],
            host_id: h.id.clone(),
            key: h.key.clone(),
        };
        let take = |h: &PairedHost, expected_owner: Option<&str>| host::request(&paired(h), &proto::RelayRequest::Take {
            busid: "1-2".into(), expected_owner: expected_owner.map(Into::into),
        });

        // The desktop has the wheel; the laptop takes it over.
        relay.lent.lock().unwrap().insert(
            "1-2".into(),
            Lend { host_id: desktop.id.clone(), host: desktop.name.clone(), live: true, conn: None, taken: false },
        );
        assert!(format!("{:#}", take(&desktop, None).unwrap_err()).contains("has 1-2 already"));
        assert!(format!("{:#}", take(&laptop, Some("previous owner")).unwrap_err()).contains("desktop now has 1-2"));
        assert!(!relay.lent.lock().unwrap()["1-2"].taken, "a stale confirmation leaves the loan in place");
        assert!(relay.promised.lock().unwrap().is_empty());
        // A host that may not use it cannot take it away from another either.
        let rules = root.join("relay.toml");
        share(&rules, Some("laptop"), Some(Change { on: false, ..on("046d:c24f") })).unwrap();
        assert!(format!("{:#}", take(&laptop, Some("desktop")).unwrap_err()).contains("not shared with this computer"), "turned off while the rest is on");
        share(&rules, Some("laptop"), None).unwrap();
        assert!(share(&rules, Some("nobody"), None).is_err());
        share(&rules, Some("laptop"), Some(Change { on: false, ..on("046d:c24f") })).unwrap();
        assert!(format!("{:#}", take(&laptop, Some("desktop")).unwrap_err()).contains("not shared with this computer"));
        let (a, _b) = net::loopback().unwrap();
        assert!(relay.lent.lock().unwrap().contains_key("1-2"), "the desktop keeps it");
        let Err(err) = relay.reserve("1-2", &laptop, &a) else { panic!("the laptop got it") };
        assert!(format!("{err:#}").contains("not shared with this computer"), "{err:#}");
        for (h, why) in [(&laptop, Some("not shared with this computer")), (&desktop, None)] {
            let mut seen = None;
            host::watch(&paired(h), |snap| { seen = Some(snap); false }, |_| {}).unwrap();
            assert_eq!(seen.unwrap().devices[0].identity.blocked.as_deref(), why, "{}", h.name);
        }
        share(&rules, Some("laptop"), None).unwrap();
        let limited = set_takeover(&rules, "laptop", false).unwrap();
        let snap = relay.snapshot(&limited, &laptop).unwrap();
        assert!(snap.free_only && snap.devices[0].identity.blocked.is_none());
        assert!(format!("{:#}", take(&laptop, Some("desktop")).unwrap_err()).contains("only connect free devices"));
        assert!(!relay.lent.lock().unwrap()["1-2"].taken);
        set_takeover(&rules, "laptop", true).unwrap();
        take(&laptop, Some("desktop")).unwrap();
        assert!(relay.lent.lock().unwrap().is_empty(), "the desktop lost it");
        assert!(format!("{:#}", take(&desktop, None).unwrap_err()).contains("no receiver has 1-2"), "nothing to take back now");

        // Meanwhile it shows as the laptop's, and only the laptop may have it.
        let mut seen = None;
        host::watch(&paired(&desktop), |snap| { seen = Some(snap); false }, |_| {}).unwrap();
        let taken = &seen.as_ref().unwrap().devices[0];
        assert_eq!(taken.lent_to.as_deref(), Some("laptop"));
        assert!(taken.reserved);
        let (a, _b) = net::loopback().unwrap();
        let Err(err) = relay.reserve("1-2", &desktop, &a) else { panic!("the desktop got it back") };
        assert!(format!("{err:#}").contains("taken over by laptop"), "{err:#}");
        relay.reserve("1-2", &laptop, &a).unwrap();
        assert!(relay.promised.lock().unwrap().is_empty(), "the promise is kept");

        // Someone here takes it back, which every host is told until one connects it again.
        let recalled = || relay.here(false).unwrap()[0].recalled;
        assert!(!recalled());
        relay.do_here(local::Ask::TakeBack { busid: "1-2".into() }).unwrap();
        assert!(recalled());
        relay.lent.lock().unwrap().clear();
        relay.reserve("1-2", &laptop, &a).unwrap();
        assert!(!recalled());

        let _ = fs::remove_dir_all(root);
    }

    /// An older relay: hangs up on any channel it does not know, here all of them.
    fn old_relay() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = l.local_addr().unwrap().to_string();
        thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let _ = c.read_exact(&mut [0u8; 4]);
            }
        });
        address
    }

    /// A sender before 0.21 hangs up on the handshake of this one, and still takes an update.
    #[test]
    fn an_older_sender_can_be_told_to_update() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, key) = (l.local_addr().unwrap().to_string(), [7u8; 32]);
        let sender = thread::spawn(move || {
            let mut asked = Vec::new();
            for mut s in l.incoming().flatten().take(3) {
                let mut hello = [0u8; 4 + 4 + 8 + 32];
                s.read_exact(&mut hello[..4]).unwrap();
                if &hello[..4] != b"PLV3" {
                    continue;
                }
                s.read_exact(&mut hello[4..]).unwrap();
                let nonce = [5u8; 32];
                s.write_all(&nonce).unwrap();
                let both = [&nonce[..], &hello[16..], &hello[4..8]].concat();
                let mut tag = [0u8; auth::TAG_LEN];
                s.read_exact(&mut tag).unwrap();
                assert!(auth::verify(&key, &both, proto::REQUEST_CONTEXT, &tag));
                let (r, mut w) = tls::wrap(s.try_clone().unwrap(), s, &auth::Session::before_0_21(key, both), true);
                asked.push(proto::read_line(&mut BufReader::new(r)).unwrap().unwrap());
                proto::send(&mut w, &proto::RelayReply { ok: true, details: Some(serde_json::json!({ "current": "0.20.0" })), ..Default::default() }).unwrap();
            }
            asked
        });
        let relay = PairedRelay { id: "r".into(), name: "rig".into(), address, named: None, wake: vec![], host_id: hex::encode([1u8; 8]), key: hex::encode(key) };
        let install = proto::RelayRequest::Manage { action: proto::Action::Install { version: "0.21.1".into() } };
        assert_eq!(host::request(&relay, &install).unwrap().details.unwrap()["current"], "0.20.0");
        assert!(host::request(&relay, &proto::RelayRequest::Take { busid: "1-2".into(), expected_owner: None }).is_err(), "and nothing else");
        assert_eq!(sender.join().unwrap(), ["{\"op\":\"manage\",\"action\":{\"action\":\"install\",\"version\":\"0.21.1\"}}\n"]);
    }

    /// How many pings a sender gets in the two seconds after it sent `snap`, and how many of them
    /// the receiver timed.
    fn pings(snap: Snapshot) -> (usize, usize) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, key) = (l.local_addr().unwrap().to_string(), [7u8; 32]);
        let sender = thread::spawn(move || {
            let mut s = l.accept().unwrap().0;
            let mut hello = [0u8; 4 + 4 + 8 + 32];
            s.read_exact(&mut hello).unwrap();
            let ours = auth::Half::new();
            s.write_all(&ours.public).unwrap();
            let session = ours.meet(hello[16..].try_into().unwrap(), &key, proto::CONTROL, true).unwrap();
            s.read_exact(&mut [0u8; auth::TAG_LEN]).unwrap();
            let (r, mut w) = tls::wrap(s.try_clone().unwrap(), s.try_clone().unwrap(), &session, true);
            proto::send(&mut w, &snap).unwrap();
            let (mut r, start, mut n) = (BufReader::new(r), Instant::now(), 0);
            while start.elapsed() < Duration::from_millis(2200) {
                let Ping { ping } = proto::recv(&mut r).unwrap();
                proto::send(&mut w, &Pong { pong: ping }).unwrap();
                n += 1;
            }
            let _ = s.shutdown(std::net::Shutdown::Both);
            n
        });
        let relay = PairedRelay { id: "r".into(), name: "rig".into(), address, named: None, wake: vec![], host_id: hex::encode([1u8; 8]), key: hex::encode(key) };
        let timed = std::cell::Cell::new(0);
        let _ = host::watch(&relay, |_| true, |_| timed.set(timed.get() + 1));
        (sender.join().unwrap(), timed.get())
    }

    #[test]
    fn a_device_over_wifi_keeps_the_radios_awake() {
        let snap = Snapshot { free_only: false, no_manage: false, using: true, wireless: true, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices: vec![], version: "1".into() };
        let quiet = [Snapshot { using: false, ..snap.clone() }, Snapshot { wireless: false, wake: vec![], ..snap.clone() }].map(|s| thread::spawn(move || pings(s)));
        let (sent, timed) = pings(snap);
        assert!(sent > 20 && timed <= 3, "{sent} sent, {timed} timed");
        for q in quiet {
            let (sent, _) = q.join().unwrap();
            assert!(sent <= 4, "{sent} sent over a cable or for nothing");
        }
    }

    #[test]
    fn internet_addresses_that_keep_failing_wait() {
        let strikes = Strikes::default();
        let (scanner, lan): (IpAddr, IpAddr) = ("203.0.113.9".parse().unwrap(), "192.168.1.30".parse().unwrap());
        for _ in 0..STRIKES {
            assert!(!banned(&strikes, scanner));
            strike(&strikes, scanner);
            strike(&strikes, lan);
        }
        assert!(banned(&strikes, scanner));
        assert!(!banned(&strikes, lan), "a local receiver is never turned away");
        // The wait ends. (An Instant cannot go back further than the machine has been up.)
        if let Some(earlier) = Instant::now().checked_sub(BAN) {
            strikes.lock().unwrap().get_mut(&scanner).unwrap().1 = earlier;
            assert!(!banned(&strikes, scanner));
        }
    }

    #[test]
    fn connections_that_never_prove_themselves_are_limited() {
        let root = std::env::temp_dir().join(format!("plugover-relay-limit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sys/bus/usb/devices")).unwrap();
        let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = relay.clone();
        thread::spawn(move || server.accept(listener));
        // Each sends half a magic and waits.
        let idle: Vec<TcpStream> = (0..UNPROVEN_FROM_ONE)
            .map(|_| {
                let mut s = TcpStream::connect(address).unwrap();
                s.write_all(b"PL").unwrap();
                s
            })
            .collect();
        let mut extra = TcpStream::connect(address).unwrap();
        extra.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert_eq!(extra.read(&mut [0u8; 1]).unwrap(), 0, "one too many is hung up on");
        drop(idle);
        for _ in 0..50 {
            if relay.unproven.lock().unwrap().is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(relay.unproven.lock().unwrap().is_empty(), "their threads end with them");
        let mut s = TcpStream::connect(address).unwrap();
        s.write_all(&[&proto::HELLO[..], proto::CONTROL, &[1u8; 8], &[2u8; 32]].concat()).unwrap();
        let mut answer = [0u8; 32];
        s.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, proto::UNPAIRED, "and others get answers again");
        fs::remove_dir_all(root).unwrap();

        // One machine fills its share, others still get in, up to the limit for all.
        let m = Unproven::default();
        let ip = |n: u8| IpAddr::from([192, 168, 0, n]);
        assert!((0..UNPROVEN_FROM_ONE).all(|_| admit(&m, ip(1))));
        assert!(!admit(&m, ip(1)));
        let mut n = 2;
        while admit(&m, ip(n)) {
            n += 1;
        }
        assert_eq!(m.lock().unwrap().values().sum::<usize>(), UNPROVEN);
        release(&m, ip(1));
        assert!(admit(&m, ip(n)), "a slot freed is taken again");
    }

    #[test]
    fn a_sender_that_stops_lets_go_of_everyone() {
        let root = std::env::temp_dir().join(format!("plugover-relay-stop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sys/bus/usb/devices")).unwrap();
        let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = relay.clone();
        let serving = thread::spawn(move || server.accept(listener));
        let code = open_pairing(&root.join("relay.toml"), false).unwrap();
        let paired = host::pair(&address, "desktop", &code).unwrap();
        let (seen, first) = std::sync::mpsc::channel();
        let watching = thread::spawn(move || host::watch(&paired, |_| seen.send(()).is_ok(), |_| {}));
        first.recv_timeout(Duration::from_secs(5)).unwrap();
        let (ours, mut theirs) = net::loopback().unwrap();
        relay.lent.lock().unwrap().insert("1-2".into(), Lend { host_id: "h".into(), host: "desktop".into(), live: true, conn: Some(ours), taken: false });

        relay.stop();
        assert_eq!(theirs.read(&mut [0; 1]).unwrap(), 0, "what is lent comes back");
        serving.join().unwrap().unwrap();
        assert!(watching.join().unwrap().is_err(), "the receiver is hung up on");
        assert!(TcpStream::connect(&address).is_err(), "nobody listens anymore");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn devices_usbip_host_holds_for_no_host_go_back() {
        let root = std::env::temp_dir().join(format!("plugover-reclaim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let sys = root.join("sys");
        let stub = sys.join("bus/usb/drivers/usbip-host");
        fs::create_dir_all(&stub).unwrap();
        // 1-2 was unplugged while lent and whatever came next went to usbip-host; 1-3 is lent;
        // 1-4 is gone, and its stale entry must not be touched.
        fs::write(stub.join("match_busid"), "1-2 1-3 1-4 \n").unwrap();
        for busid in ["1-2", "1-3"] {
            let dev = sys.join("bus/usb/devices").join(busid);
            fs::create_dir_all(&dev).unwrap();
            std::os::unix::fs::symlink(&stub, dev.join("driver")).unwrap();
        }
        let relay = Relay::open(sys.clone(), root.join("relay.toml")).unwrap();
        relay.lent.lock().unwrap().insert("1-3".into(), Lend { host_id: "h".into(), host: "desktop".into(), live: false, conn: None, taken: false });
        relay.tend();
        assert_eq!(fs::read_to_string(stub.join("unbind")).unwrap(), "1-2");
        assert_eq!(fs::read_to_string(stub.join("rebind")).unwrap(), "1-2", "only the one no receiver has");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pairing_needs_the_printed_code_and_uses_it_once() {
        let root = std::env::temp_dir().join(format!("plugover-pair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sys/bus/usb/devices")).unwrap();
        let state_path = root.join("relay.toml");
        let relay = Arc::new(Relay::open(root.join("sys"), state_path.clone()).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        thread::spawn(move || relay.accept(listener));

        let err = host::pair(&address, "desktop", "123456").unwrap_err().to_string();
        assert!(err.contains("pairing is closed"), "{err}");

        let code = open_pairing(&state_path, false).unwrap();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        let err = host::pair(&address, "mallory", wrong).unwrap_err().to_string();
        assert!(err.contains("wrong code") && err.contains("4 tries left"), "{err}");

        let paired = host::pair(&address, "desktop", &code).unwrap();
        assert!(host::watch(&paired, |_| false, |_| {}).is_ok(), "the new key opens the control channel");
        let st: RelayState = state::load(&state_path).unwrap();
        assert_eq!(st.hosts.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["desktop"]);

        let err = host::pair(&address, "mallory", &code).unwrap_err().to_string();
        assert!(err.contains("pairing is closed"), "a code pairs one receiver: {err}");

        // A relay paired by name keeps the name, so it is found after its address changes.
        let code = open_pairing(&state_path, false).unwrap();
        let by_name = address.replace("127.0.0.1", "localhost");
        let paired = host::pair(&by_name, "laptop", &code).unwrap();
        assert_eq!((paired.address.as_str(), paired.named.as_deref()), (by_name.as_str(), Some(by_name.as_str())));
        assert!(host::watch(&paired, |_| false, |_| {}).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
}
