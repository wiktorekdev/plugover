//! A receiver that hands a device on over a USB cable: a computer such as the Raspberry Pi 4 or 5,
//! whose USB port can be the device's end of a cable, shows the sender's device to whatever the cable
//! leads to, where nothing has to be installed. Linux' FunctionFS makes the device: its descriptors
//! come from the real one, and every request goes to it and back as USB/IP. One device at a time, at
//! USB 2 speed, and without sound or video, whose descriptors FunctionFS does not take.

use crate::{hid, host, net, proto, state::PairedRelay, tls, usbhid, usbip, vhci};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{HashMap, VecDeque},
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// This receiver hands devices on over the cable instead of using them itself.
static ON: AtomicBool = AtomicBool::new(false);
/// The device the cable has, by its busid, and whether it is still to be there.
static CARRIES: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

const GADGET: &str = "/sys/kernel/config/usb_gadget/plugover";
const FILES: &str = "/run/plugover-cable/device";
/// How much of a bulk transfer goes in one request.
const CHUNK: usize = 64 << 10;
const PATIENCE: Duration = Duration::from_secs(4);

/// The classes of interfaces that carry it.
const SOUND_AND_VIDEO: [u8; 2] = [0x01, 0x0e];

const STALL: i32 = -libc::EPIPE;
/// Less than was asked for, which is how most answers are.
const SHORT: i32 = -libc::EREMOTEIO;

pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

/// The USB port that can be a device's end of a cable.
pub fn port() -> Result<String> {
    let found = fs::read_dir("/sys/class/udc").into_iter().flatten().flatten().next().map(|e| e.file_name().to_string_lossy().into_owned());
    found.context("no USB port here can act as a device. On a Raspberry Pi 4 or 5, add dtoverlay=dwc2,dr_mode=peripheral to /boot/firmware/config.txt and restart it")
}

pub fn start() -> Result<()> {
    port()?;
    ON.store(true, Ordering::SeqCst);
    take_down();
    Ok(())
}

/// What the cable shows, made from the descriptors of the real device.
#[derive(Debug, PartialEq)]
struct Shown {
    /// For configfs: vendor, product, release, class, subclass, protocol and the size of endpoint 0.
    ids: [u16; 7],
    attributes: u8,
    milliamps: u16,
    full_speed: bool,
    /// Descriptors of the interfaces and endpoints, and how many there are.
    descriptors: Vec<u8>,
    count: u32,
    /// Which of the device's interfaces those shown are, whose numbers go up from 0.
    interfaces: Vec<u8>,
    endpoints: Vec<Endpoint>,
    /// The interface of a drive, whose endpoints take turns (`Drive`).
    drive: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Endpoint {
    address: u8,
    bulk: bool,
    size: usize,
    /// As USB/IP wants it: frames, or eighths of one at high speed.
    interval: u32,
}

impl Endpoint {
    fn sends(self) -> bool {
        self.address & 0x80 != 0
    }
}

/// `speed` is how the kernel numbers it: 1 low, 2 full, 3 high, 5 and up super.
fn shown(device: &[u8], config: &[u8], speed: u32) -> Result<Shown> {
    ensure!(device.len() >= 18 && config.len() >= 9, "the device does not say what it is");
    let word = |i: usize| u16::from_le_bytes([device[i], device[i + 1]]);
    let full_speed = speed < 3;
    let (mut descriptors, mut count, mut endpoints, mut drive) = (Vec::new(), 0, Vec::new(), None);
    // Only the first variant of each interface is shown, which is the one a device starts with.
    let (mut skip, mut class, mut interfaces, mut bare) = (false, 0, Vec::new(), None);
    let mut rest = &config[usize::from(config[0])..];
    while let [length, kind, ..] = *rest {
        let length = usize::from(length);
        ensure!(length >= 2 && length <= rest.len(), "the device describes itself wrongly");
        let mut d = rest[..length].to_vec();
        rest = &rest[length..];
        match kind {
            4 if length >= 9 => {
                // Controllers with a headphone jack are a sound card as well, and work without it.
                skip = d[3] != 0 || SOUND_AND_VIDEO.contains(&d[5]);
                if skip {
                    // Network adapters, mostly: their data starts to flow when a second variant is chosen.
                    ensure!(bare != Some(d[2]) || d[4] == 0, "network adapters of this kind do not work over the cable");
                    continue;
                }
                bare = (d[4] == 0).then_some(d[2]);
                class = d[5];
                if d[5..8] == [0x08, 0x06, 0x50] {
                    drive = Some(d[2]);
                }
                interfaces.push(d[2]);
                d[2] = interfaces.len() as u8 - 1;
                // No text of its own.
                d[8] = 0;
            }
            0x0b if length == 8 && !SOUND_AND_VIDEO.contains(&d[4]) => {
                d[2] = interfaces.len() as u8;
                d[7] = 0;
            }
            _ if skip => continue,
            5 if length >= 7 => {
                let bulk = match d[3] & 3 {
                    2 => true,
                    3 => false,
                    _ => bail!("this kind of device does not work over the cable"),
                };
                let mut size = u16::from_le_bytes([d[4], d[5]]) & 0x7ff;
                if speed >= 5 && bulk {
                    size = 512;
                }
                d[4..6].copy_from_slice(&size.to_le_bytes());
                let interval = if full_speed { u32::from(d[6]).max(1) } else { 1 << (d[6].clamp(1, 16) - 1) };
                endpoints.push(Endpoint { address: d[2], bulk, size: size.into(), interval });
            }
            // FunctionFS wants the one report descriptor every device has.
            0x21 if class == 0x03 && length >= 9 => {
                d.truncate(9);
                (d[0], d[5]) = (9, 1);
            }
            // Smart card readers.
            0x21 if class == 0x0b && length == 54 => {}
            // The rest FunctionFS does not take, and hosts do without.
            _ => continue,
        }
        count += 1;
        descriptors.extend(d);
    }
    ensure!(!interfaces.is_empty(), "sound devices and webcams do not work over the cable");
    let zero = if speed >= 5 { 64 } else { u16::from(device[7]) };
    ensure!(drive.is_none() || interfaces.len() == 1, "a drive that is something else too does not work over the cable");
    Ok(Shown {
        ids: [word(8), word(10), word(12), device[4].into(), device[5].into(), device[6].into(), zero],
        attributes: config[7] | 0x80,
        milliamps: u16::from(config[8]) * if speed >= 5 { 8 } else { 2 },
        full_speed,
        descriptors,
        count,
        interfaces,
        endpoints,
        drive,
    })
}

/// What FunctionFS reads first.
fn for_functionfs(s: &Shown) -> Vec<u8> {
    const MAGIC_V2: u32 = 3;
    const HAS_FULL: u32 = 1;
    const HAS_HIGH: u32 = 2;
    const ALL_REQUESTS: u32 = 64;
    let flags = ALL_REQUESTS | if s.full_speed { HAS_FULL } else { HAS_HIGH };
    let head = [MAGIC_V2, 16 + s.descriptors.len() as u32, flags, s.count];
    head.iter().flat_map(|v| v.to_le_bytes()).chain(s.descriptors.iter().copied()).collect()
}

/// An answer to one request.
#[derive(Debug, PartialEq)]
struct Answer {
    status: i32,
    data: Vec<u8>,
}

struct Waiting {
    to_host: bool,
    done: mpsc::Sender<Answer>,
}

/// The real device, over USB/IP.
struct Remote {
    out: Mutex<Box<dyn Write + Send>>,
    devid: u32,
    seq: AtomicU32,
    /// None once the connection has ended.
    waiting: Mutex<Option<HashMap<u32, Waiting>>>,
    /// Which request each withdrawal is about.
    withdrawn: Mutex<HashMap<u32, u32>>,
}

type Flying = (u32, mpsc::Receiver<Answer>);

impl Remote {
    fn send(&self, command: u32, seq: u32, address: u8, fields: [u32; 5], setup: [u8; 8], data: &[u8]) -> io::Result<()> {
        let mut m = Vec::with_capacity(48 + data.len());
        for v in [command, seq, self.devid, u32::from(address >> 7), u32::from(address & 0x0f)].into_iter().chain(fields) {
            m.extend(v.to_be_bytes());
        }
        m.extend(setup);
        m.extend(data);
        let mut out = self.out.lock().unwrap();
        out.write_all(&m)?;
        out.flush()
    }

    fn submit(&self, address: u8, interval: u32, setup: [u8; 8], data: &[u8], room: usize) -> io::Result<Flying> {
        let (seq, to_host) = (self.seq.fetch_add(1, Ordering::SeqCst), address & 0x80 != 0);
        let (done, answer) = mpsc::channel();
        self.waiting.lock().unwrap().as_mut().ok_or(io::ErrorKind::BrokenPipe)?.insert(seq, Waiting { to_host, done });
        let length = if to_host { room } else { data.len() } as u32;
        self.send(1, seq, address, [0, length, 0, 0, interval], setup, data)?;
        Ok((seq, answer))
    }

    /// A request to endpoint 0. The error is what USB/IP says, -EPIPE for a stall.
    fn control(&self, setup: [u8; 8], data: &[u8]) -> Result<Vec<u8>, i32> {
        let room = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
        let (seq, answer) = self.submit(setup[0] & 0x80, 0, setup, data, room).map_err(|_| -libc::ENODEV)?;
        match answer.recv_timeout(PATIENCE) {
            Ok(a) if a.status == 0 || a.status == SHORT => Ok(a.data),
            Ok(a) => Err(a.status),
            Err(_) => {
                let _ = self.withdraw(seq);
                Err(-libc::ETIMEDOUT)
            }
        }
    }

    fn descriptor(&self, kind: u8, index: u8, language: u16, room: u16) -> Result<Vec<u8>> {
        let ([l0, l1], [r0, r1]) = (language.to_le_bytes(), room.to_le_bytes());
        self.control([0x80, 6, index, kind, l0, l1, r0, r1], &[]).map_err(|e| io::Error::from_raw_os_error(-e).into())
    }

    fn text(&self, index: u8) -> Option<String> {
        let d = (index != 0).then(|| self.descriptor(3, index, 0x0409, 255).ok()).flatten()?;
        let words: Vec<u16> = d.get(2..)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&words).trim_end_matches('\0').to_string()).filter(|t| !t.trim().is_empty())
    }

    fn answered(&self, seq: u32) -> Option<Waiting> {
        self.waiting.lock().unwrap().as_mut()?.remove(&seq)
    }

    fn withdraw(&self, target: u32) -> io::Result<()> {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        self.withdrawn.lock().unwrap().insert(seq, target);
        self.send(2, seq, 0, [target, 0, 0, 0, 0], [0; 8], &[])
    }

    /// Ends requests to an endpoint that has refused one. The device refuses the others too, which is
    /// waited for: Linux on a sender (seen in 6.18) can crash when it is told to withdraw
    /// a request just as that ends.
    fn flush(&self, flying: &mut VecDeque<Flying>, wait: Duration) {
        let end = Instant::now() + wait;
        flying.retain(|(_, answer)| answer.recv_timeout(end.saturating_duration_since(Instant::now())) == Err(mpsc::RecvTimeoutError::Timeout));
        for (seq, _) in flying.iter() {
            let _ = self.withdraw(*seq);
        }
        for (_, answer) in flying.drain(..) {
            let _ = answer.recv_timeout(PATIENCE);
        }
    }

    fn clear_halt(&self, address: u8) {
        let _ = self.control([0x02, 1, 0, 0, address, 0, 0, 0], &[]);
    }

    /// Hands answers to whoever waits for them, until the connection ends.
    fn listen(&self, mut from: impl Read) {
        let mut one = || -> io::Result<()> {
            let mut h = [0u8; 48];
            from.read_exact(&mut h)?;
            let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
            let (command, seq, status, length) = (word(0), word(1), word(5) as i32, word(6) as usize);
            if command == 4 {
                let target = self.withdrawn.lock().unwrap().remove(&seq);
                if let Some(w) = target.and_then(|t| self.answered(t)) {
                    let _ = w.done.send(Answer { status: -libc::ECONNRESET, data: Vec::new() });
                }
                return Ok(());
            }
            let w = self.answered(seq);
            if command != 3 || length > 1 << 20 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // One that was withdrawn too late still brings its data; only requests for some were.
            let mut data = vec![0; if w.as_ref().is_none_or(|w| w.to_host) { length } else { 0 }];
            from.read_exact(&mut data)?;
            if let Some(w) = w {
                let _ = w.done.send(Answer { status, data });
            }
            Ok(())
        };
        while one().is_ok() {}
        // Whoever waits now waits in vain.
        *self.waiting.lock().unwrap() = None;
    }
}

/// A drive gets a command, then data goes one way or the other, then it says how that went. Asked out
/// of turn some drives refuse, so what goes to the host is asked for only when its turn comes. The
/// port too has to be asked for data in pieces of a known length: it does not say when a transfer
/// ends on a full packet.
struct Drive {
    interface: u8,
    endpoints: Vec<u8>,
    /// Grows when the host starts over, which ends what was going on.
    round: AtomicU32,
}

/// What a command brings: how much data goes to the device, and how much to the host.
fn command(data: &[u8]) -> Option<(usize, usize)> {
    let length = u32::from_le_bytes(data.get(8..12)?.try_into().unwrap()) as usize;
    (data.len() == 31 && data.starts_with(b"USBC")).then_some(if data[12] & 0x80 == 0 { (length, 0) } else { (0, length) })
}

/// A device of the sender on the cable, until either side lets go.
pub fn attach(relay: &PairedRelay, busid: &str, vid: Option<u16>) -> Result<hid::Link> {
    let port = port()?;
    let alive = Arc::new(AtomicBool::new(true));
    let end = Instant::now() + PATIENCE;
    loop {
        let mut carries = CARRIES.lock().unwrap();
        match &*carries {
            None => {
                *carries = Some((busid.to_string(), alive.clone()));
                break;
            }
            // On its way out.
            Some((_, alive)) if !alive.load(Ordering::SeqCst) && Instant::now() < end => {}
            Some((other, _)) => bail!("the cable takes one device at a time, and has {other} now"),
        }
        drop(carries);
        thread::sleep(Duration::from_millis(20));
    }
    show(relay, busid, vid, &port, &alive).inspect_err(|_| {
        alive.store(false, Ordering::SeqCst);
        take_down();
        *CARRIES.lock().unwrap() = None;
    })
}

type Opened = (usbip::ExportedDevice, TcpStream, Box<dyn Read + Send>, Box<dyn Write + Send>);

/// Asks the sender for the device.
fn open(relay: &PairedRelay, busid: &str, vid: Option<u16>) -> Result<Opened> {
    if hid::is_bluetooth(busid) {
        // As for Windows, a USB device is made of it.
        let lent = hid::borrow(relay, busid)?;
        let (mut ours, theirs) = net::loopback()?;
        let name = busid.to_string();
        thread::spawn(move || usbhid::serve(&name, theirs, &lent.info, lent.from_relay, lent.to_relay, lent.stream));
        let dev = usbip::read_import_reply(&mut ours)?;
        return Ok((dev, ours.try_clone()?, Box::new(ours.try_clone()?), Box::new(ours)));
    }
    let (id, key) = host::credentials(relay)?;
    let mut s = host::connect(&relay.address)?;
    ensure!(proto::valid_busid(busid), "{busid:?} is not a busid");
    let session = proto::open(&mut s, proto::DATA, &id, &key)?;
    s.write_all(&[&session.sign(busid)[..], &usbip::import_request(busid)].concat())?;
    let (mut r, w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, false);
    let dev = usbip::read_import_reply(&mut r)?;
    vhci::same_device(&dev, busid, vid)?;
    net::tune(&s)?;
    Ok((dev, s, Box::new(r), Box::new(w)))
}

fn show(relay: &PairedRelay, busid: &str, vid: Option<u16>, port: &str, alive: &Arc<AtomicBool>) -> Result<hid::Link> {
    let (dev, stream, from, out) = open(relay, busid, vid)?;
    let remote = Arc::new(Remote { out: Mutex::new(out), devid: dev.devid(), seq: AtomicU32::new(1), waiting: Mutex::new(Some(HashMap::new())), withdrawn: Mutex::default() });
    let (listener, gone) = (remote.clone(), alive.clone());
    thread::spawn(move || {
        listener.listen(from);
        gone.store(false, Ordering::SeqCst);
    });
    let begun = begin(&remote, alive, &dev, port);
    if begun.is_err() {
        let _ = stream.shutdown(Shutdown::Both);
    }
    let threads = begun?;
    let (ending, connection) = (alive.clone(), stream.try_clone()?);
    thread::spawn(move || {
        while ending.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(20));
        }
        let _ = connection.shutdown(Shutdown::Both);
        take_down();
        for t in threads {
            let _ = t.join();
        }
        *CARRIES.lock().unwrap() = None;
    });
    Ok(hid::Link::new(alive.clone(), stream))
}

/// Makes the device on the port, and the threads that carry its data.
fn begin(remote: &Arc<Remote>, alive: &Arc<AtomicBool>, dev: &usbip::ExportedDevice, port: &str) -> Result<Vec<thread::JoinHandle<()>>> {
    let device = remote.descriptor(1, 0, 0, 18).context("the device does not answer")?;
    let head = remote.descriptor(2, 0, 0, 9)?;
    ensure!(head.len() == 9, "the device does not say what it is");
    let config = remote.descriptor(2, 0, 0, u16::from_le_bytes([head[2], head[3]]))?;
    let s = shown(&device, &config, dev.speed)?;
    let texts = [14, 15, 16].map(|i| remote.text(device[i]));
    remote.control([0, 9, config[5], 0, 0, 0, 0, 0], &[]).map_err(|e| io::Error::from_raw_os_error(-e)).context("the device did not start")?;
    make(&s, texts)?;
    let mut ep0 = OpenOptions::new().read(true).write(true).open(Path::new(FILES).join("ep0"))?;
    ep0.write_all(&for_functionfs(&s)).context("Linux cannot show this kind of device over the cable")?;
    // No texts beside those in configfs.
    ep0.write_all(&[2u32, 16, 0, 0].map(u32::to_le_bytes).concat())?;
    let files: Vec<(Endpoint, File)> = s
        .endpoints
        .iter()
        // The port has numbers of its own for them, which the host sees. The files go by their order.
        .zip(1..)
        // Waiting for a host that is not there could not be ended otherwise.
        .map(|(e, i)| Ok((*e, OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(Path::new(FILES).join(format!("ep{i}")))?)))
        .collect::<io::Result<_>>()?;
    put("UDC", port).with_context(|| format!("the USB port {port} cannot show this device; it may have too many parts for it"))?;

    let mut threads = Vec::new();
    let drive = s.drive.map(|interface| Arc::new(Drive { interface, endpoints: s.endpoints.iter().map(|e| e.address).collect(), round: AtomicU32::new(0) }));
    let (say, heard) = mpsc::channel();
    let mut turns = (Some(say), Some(heard));
    for (e, file) in files {
        let (remote, alive, drive) = (remote.clone(), alive.clone(), drive.clone());
        let turns = if e.sends() { (None, turns.1.take()) } else { (turns.0.take(), None) };
        threads.push(thread::spawn(move || {
            let p = Pipe { remote: &remote, alive: &alive, file, e };
            let ended = match (drive, turns) {
                (Some(d), (Some(turns), _)) => p.write_drive(&d, &turns),
                (Some(d), (_, Some(turns))) => p.read_drive(&d, &turns),
                _ if e.sends() => p.to_host(),
                _ => p.to_device(),
            };
            if let Err(e) = ended && alive.swap(false, Ordering::SeqCst) {
                eprintln!("the cable: {e}");
            }
        }));
    }
    let (remote, alive, endpoints) = (remote.clone(), alive.clone(), s.endpoints.iter().map(|e| e.address).collect::<Vec<_>>());
    threads.push(thread::spawn(move || {
        if let Err(e) = answer(&remote, &alive, drive.as_deref(), (&s.interfaces, &endpoints), ep0) && alive.swap(false, Ordering::SeqCst) {
            eprintln!("the cable: {e}");
        }
    }));
    Ok(threads)
}

fn put(file: &str, text: &str) -> io::Result<()> {
    fs::write(Path::new(GADGET).join(file), text)
}

fn make(s: &Shown, texts: [Option<String>; 3]) -> Result<()> {
    take_down();
    let _ = std::process::Command::new("modprobe").arg("libcomposite").status();
    for dir in ["", "strings/0x409", "configs/c.1", "functions/ffs.plugover"] {
        fs::create_dir_all(Path::new(GADGET).join(dir)).context("this Linux cannot act as a USB device (configfs)")?;
    }
    for (file, value) in ["idVendor", "idProduct", "bcdDevice", "bDeviceClass", "bDeviceSubClass", "bDeviceProtocol", "bMaxPacketSize0"].into_iter().zip(s.ids) {
        put(file, &format!("{value:#x}")).with_context(|| file.to_string())?;
    }
    put("bcdUSB", "0x0200")?;
    // Linux before 5.9 has no such file, and then always offers the faster one too.
    let _ = put("max_speed", if s.full_speed { "full-speed" } else { "high-speed" });
    for (file, text) in ["manufacturer", "product", "serialnumber"].into_iter().zip(texts) {
        if let Some(text) = text {
            put(&format!("strings/0x409/{file}"), &text)?;
        }
    }
    put("configs/c.1/bmAttributes", &format!("{:#x}", s.attributes))?;
    put("configs/c.1/MaxPower", &s.milliamps.min(500).to_string())?;
    std::os::unix::fs::symlink(Path::new(GADGET).join("functions/ffs.plugover"), Path::new(GADGET).join("configs/c.1/ffs.plugover"))?;
    fs::create_dir_all(FILES)?;
    let (name, at, kind) = (c"plugover", CString::new(FILES)?, c"functionfs");
    // SAFETY: three strings that end with a NUL, and no data.
    if unsafe { libc::mount(name.as_ptr(), at.as_ptr(), kind.as_ptr(), 0, std::ptr::null()) } != 0 {
        return Err(io::Error::last_os_error()).context("mounting functionfs");
    }
    Ok(())
}

/// Takes what `make` made away, or what is left of it.
fn take_down() {
    let gadget = PathBuf::from(GADGET);
    if gadget.exists() {
        let _ = put("UDC", "\n");
        let _ = fs::remove_file(gadget.join("configs/c.1/ffs.plugover"));
        for dir in ["functions/ffs.plugover", "configs/c.1", "strings/0x409", ""] {
            let _ = fs::remove_dir(gadget.join(dir));
        }
    }
    if let Ok(at) = CString::new(FILES) {
        // SAFETY: a string that ends with a NUL. Threads may still have files there open.
        unsafe { libc::umount2(at.as_ptr(), libc::MNT_DETACH) };
    }
}

/// One endpoint: between its file here and the real one.
struct Pipe<'a> {
    remote: &'a Remote,
    alive: &'a AtomicBool,
    file: File,
    e: Endpoint,
}

impl Pipe<'_> {
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Does `what` with the file once a host is there. None when the host let go meanwhile.
    fn with_host(&self, mut what: impl FnMut(&File) -> io::Result<usize>) -> io::Result<Option<usize>> {
        loop {
            match what(&self.file) {
                Ok(n) => return Ok(Some(n)),
                Err(e) if !self.alive() => return Err(e),
                // No host, or it has yet to choose the configuration.
                Err(e) if matches!(e.raw_os_error(), Some(libc::EAGAIN | libc::ENODEV)) => thread::sleep(Duration::from_millis(5)),
                Err(e) if e.raw_os_error() == Some(libc::EINTR) => {}
                Err(e) if matches!(e.raw_os_error(), Some(libc::ESHUTDOWN | libc::ECONNRESET | libc::EOVERFLOW)) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
    }

    /// Tells the host that the device refused. Reading what is for writing, and the other way round, is
    /// how FunctionFS is told.
    fn stall(&self) {
        for _ in 0..50 {
            let r = if self.e.sends() { (&self.file).read(&mut [0; 1]) } else { (&self.file).write(&[0]) };
            if !r.is_err_and(|e| e.raw_os_error() == Some(libc::EAGAIN)) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn lost() -> io::Error {
        io::Error::other("the connection to the sender ended")
    }

    fn submit(&self, data: &[u8], room: usize) -> io::Result<Flying> {
        self.remote.submit(self.e.address, self.e.interval, [0; 8], data, room)
    }

    /// The device refused, and so does this. None of its other requests is left.
    fn refused(&self, flying: &mut VecDeque<Flying>) {
        self.remote.flush(flying, Duration::from_millis(300));
        self.remote.clear_halt(self.e.address);
        self.stall();
    }

    /// An answer to a request for `room`, on to the host.
    fn hand_on(&self, data: &[u8], room: usize) -> io::Result<()> {
        // The device ended its transfer after a full packet, which takes an empty one.
        let ended = !data.is_empty() && data.len() < room && data.len().is_multiple_of(self.e.size);
        if self.with_host(|mut f| f.write(data))?.is_some() && ended {
            self.with_host(|mut f| f.write(&[]))?;
        }
        Ok(())
    }

    fn to_host(&self) -> io::Result<()> {
        // Asked for ahead, so there is something by the time the host asks; of a controller only so
        // much that nothing old is waiting.
        let (ahead, room) = if self.e.bulk { (8, CHUNK) } else { (2, self.e.size) };
        let mut flying = VecDeque::new();
        while self.alive() {
            while flying.len() < ahead {
                flying.push_back(self.submit(&[], room)?);
            }
            let (_, answer) = flying.pop_front().unwrap();
            let a = answer.recv().map_err(|_| Self::lost())?;
            match a.status {
                0 | SHORT => self.hand_on(&a.data, room)?,
                STALL => self.refused(&mut flying),
                // Gone, or about to be; the connection says so next.
                _ => thread::sleep(Duration::from_millis(50)),
            }
        }
        Ok(())
    }

    fn to_device(&self) -> io::Result<()> {
        let ahead = if self.e.bulk { 16 } else { 1 };
        let mut buffer = vec![0u8; self.e.size];
        let mut flying = VecDeque::new();
        while self.alive() {
            let Some(n) = self.with_host(|mut f| f.read(&mut buffer))? else { continue };
            flying.push_back(self.submit(&buffer[..n], 0)?);
            while flying.len() >= ahead {
                let (_, answer) = flying.pop_front().unwrap();
                if answer.recv().map_err(|_| Self::lost())?.status == STALL {
                    self.refused(&mut flying);
                }
            }
        }
        Ok(())
    }

    /// An answer of the drive; None when the host started over instead of waiting for it.
    fn in_round(&self, drive: &Drive, round: u32, answer: &mpsc::Receiver<Answer>) -> io::Result<Option<Answer>> {
        loop {
            match answer.recv_timeout(Duration::from_millis(50)) {
                Ok(a) => return Ok(Some(a)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Self::lost()),
                Err(_) if drive.round.load(Ordering::SeqCst) != round => return Ok(None),
                Err(_) => {}
            }
        }
    }

    /// Commands, and data to write. `turns` hears how much the drive sends next, and in which round.
    fn write_drive(&self, drive: &Drive, turns: &mpsc::Sender<(u32, usize)>) -> io::Result<()> {
        let mut buffer = vec![0u8; CHUNK];
        'command: while self.alive() {
            let Some(n) = self.with_host(|mut f| f.read(&mut buffer[..self.e.size]))? else { continue };
            let round = drive.round.load(Ordering::SeqCst);
            let (mut to_device, to_host) = command(&buffer[..n]).unwrap_or_default();
            let mut flying = VecDeque::from([self.submit(&buffer[..n], 0)?]);
            while !flying.is_empty() || to_device > 0 {
                if to_device > 0 && flying.len() < 8 {
                    let room = to_device.min(CHUNK).next_multiple_of(self.e.size);
                    let Some(n) = self.with_host(|mut f| f.read(&mut buffer[..room]))? else { break };
                    // Less than it said is all there is.
                    to_device = if n < room { 0 } else { to_device.saturating_sub(n) };
                    flying.push_back(self.submit(&buffer[..n], 0)?);
                    continue;
                }
                let (_, answer) = flying.pop_front().unwrap();
                match self.in_round(drive, round, &answer)? {
                    Some(a) if a.status == 0 => {}
                    Some(_) => {
                        self.refused(&mut flying);
                        break;
                    }
                    None => {
                        self.remote.flush(&mut flying, Duration::ZERO);
                        continue 'command;
                    }
                }
            }
            if turns.send((round, to_host)).is_err() {
                break;
            }
        }
        Ok(())
    }

    /// Data to read, and after every command how it went.
    fn read_drive(&self, drive: &Drive, turns: &mpsc::Receiver<(u32, usize)>) -> io::Result<()> {
        while self.alive() {
            let (round, mut left) = match turns.recv_timeout(Duration::from_millis(200)) {
                Ok(t) if t.0 == drive.round.load(Ordering::SeqCst) => t,
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            let mut flying = VecDeque::new();
            let (mut rooms, mut data, mut again) = (VecDeque::new(), left > 0, true);
            loop {
                while data && left > 0 && flying.len() < 8 {
                    let room = left.min(CHUNK);
                    left -= room;
                    flying.push_back(self.submit(&[], room.next_multiple_of(self.e.size))?);
                    rooms.push_back(room);
                }
                data &= !flying.is_empty();
                if flying.is_empty() {
                    flying.push_back(self.submit(&[], self.e.size)?);
                }
                let (seq, answer) = flying.pop_front().unwrap();
                let Some(a) = self.in_round(drive, round, &answer)? else {
                    flying.push_front((seq, answer));
                    self.remote.flush(&mut flying, Duration::ZERO);
                    break;
                };
                let room = rooms.pop_front().unwrap_or(self.e.size);
                if !matches!(a.status, 0 | SHORT) {
                    self.refused(&mut flying);
                    rooms.clear();
                    // That ends the data. How it went is asked for twice at most.
                    if !data && !std::mem::take(&mut again) {
                        break;
                    }
                    (data, left) = (false, 0);
                    continue;
                }
                self.hand_on(&a.data, if data { room } else { 0 })?;
                if !data {
                    self.remote.flush(&mut flying, Duration::from_millis(300));
                    break;
                }
                // Less than asked for is the end of the data, too.
                data = a.data.len() == room && (left > 0 || !flying.is_empty());
            }
        }
        Ok(())
    }
}

/// Answers what the host asks of endpoint 0, all but what Linux answers itself.
fn answer(remote: &Remote, alive: &AtomicBool, drive: Option<&Drive>, (interfaces, endpoints): (&[u8], &[u8]), mut ep0: File) -> io::Result<()> {
    const DISABLE: u8 = 3;
    const SETUP: u8 = 4;
    let start_over = |d: &Drive| d.round.fetch_add(1, Ordering::SeqCst);
    let mut waits = libc::pollfd { fd: ep0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    while alive.load(Ordering::SeqCst) {
        // SAFETY: one valid pollfd, for the length of the call.
        if unsafe { libc::poll(&mut waits, 1, 200) } <= 0 {
            continue;
        }
        let mut event = [0u8; 12];
        match ep0.read(&mut event) {
            Ok(12) if event[8] == SETUP => {}
            // The host reset the port. The drive has to forget about the command it had as well.
            Ok(12) if event[8] == DISABLE && let Some(d) = drive => {
                start_over(d);
                let _ = remote.control([0x21, 0xff, 0, 0, d.interface, 0, 0, 0], &[]);
                d.endpoints.iter().for_each(|e| remote.clear_halt(*e));
                continue;
            }
            Ok(_) => continue,
            // The host gave up on the request before.
            Err(e) if matches!(e.raw_os_error(), Some(libc::EIDRM | libc::EINTR | libc::EAGAIN)) => continue,
            Err(e) => return Err(e),
        }
        let mut setup: [u8; 8] = event[..8].try_into().unwrap();
        let at = usize::from(setup[4]);
        match setup[0] & 0x1f {
            1 => setup[4] = interfaces.get(at).copied().unwrap_or(setup[4]),
            // Linux calls endpoints by their order, from 1.
            2 => setup[4] = at.checked_sub(1).and_then(|i| endpoints.get(i)).copied().unwrap_or_default(),
            _ => {}
        }
        let length = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
        if setup[..2] == [0x21, 0xff] && let Some(d) = drive {
            start_over(d);
        }
        // The host may have given up on it meanwhile, so what these say means nothing here.
        let _ = if setup[0] & 0x80 != 0 {
            match remote.control(setup, &[]) {
                Ok(data) => ep0.write(&data[..data.len().min(length)]),
                Err(_) => ep0.read(&mut [0; 1]),
            }
        } else if length == 0 {
            match remote.control(setup, &[]) {
                Ok(_) => ep0.read(&mut []),
                Err(_) => ep0.write(&[]),
            }
        } else {
            let mut data = vec![0; length];
            ep0.read_exact(&mut data).map(|()| {
                let _ = remote.control(setup, &data);
                length
            })
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: [u8; 18] = [18, 1, 0, 2, 0, 0, 0, 8, 0x6d, 0x04, 0x4f, 0xc2, 0x01, 0x12, 1, 2, 3, 1];

    #[test]
    fn a_device_is_shown_as_it_is() {
        // A keyboard with a second interface, whose other variant and own descriptor are left out.
        let config = [
            &[9, 2, 0, 0, 2, 1, 4, 0xa0, 49][..],
            &[9, 4, 0, 0, 1, 3, 1, 1, 7, 12, 0x21, 0x11, 1, 0, 2, 0x22, 65, 0, 0x23, 9, 0, 7, 5, 0x81, 3, 8, 0, 10],
            &[9, 4, 1, 0, 1, 0xff, 0x5d, 1, 0, 5, 0x24, 1, 2, 3, 7, 5, 0x02, 3, 32, 0, 4],
            &[9, 4, 1, 1, 1, 0xff, 0x5d, 1, 0, 7, 5, 0x83, 1, 0, 1, 1],
        ].concat();
        let s = shown(&DEVICE, &config, 2).unwrap();
        assert_eq!(s.ids, [0x046d, 0xc24f, 0x1201, 0, 0, 0, 8]);
        assert_eq!((s.attributes, s.milliamps, s.full_speed, s.drive, s.count), (0xa0, 98, true, None, 5));
        assert_eq!(s.endpoints, [Endpoint { address: 0x81, bulk: false, size: 8, interval: 10 }, Endpoint { address: 0x02, bulk: false, size: 32, interval: 4 }]);
        assert_eq!(s.descriptors[..18], [9, 4, 0, 0, 1, 3, 1, 1, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22, 65, 0]);
        let f = for_functionfs(&s);
        assert_eq!((f.len(), f[4] as usize, f[8], f[12]), (16 + s.descriptors.len(), f.len(), 64 + 1, 5));
    }

    #[test]
    fn a_controller_goes_without_its_sound_card() {
        let config = [
            &[9, 2, 0, 0, 3, 1, 0, 0xc0, 250][..],
            &[8, 0x0b, 0, 2, 1, 0, 0, 0, 9, 4, 0, 0, 0, 1, 1, 0, 0, 10, 0x24, 1, 0, 1, 73, 0, 2, 1, 2],
            &[9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 5, 1, 9, 0x88, 1, 4],
            &[8, 0x0b, 2, 1, 3, 0, 0, 5, 9, 4, 2, 0, 1, 3, 0, 0, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22, 1, 1, 7, 5, 0x84, 3, 64, 0, 6],
        ].concat();
        let s = shown(&DEVICE, &config, 3).unwrap();
        assert_eq!((s.interfaces, s.count, s.endpoints.len(), s.endpoints[0].interval), (vec![2], 4, 1, 32));
        assert_eq!(s.descriptors[..17], [8, 0x0b, 0, 1, 3, 0, 0, 0, 9, 4, 0, 0, 1, 3, 0, 0, 0]);
    }

    #[test]
    fn a_fast_drive_is_shown_at_the_speed_of_the_cable() {
        let config = [
            &[9, 2, 0, 0, 1, 1, 0, 0x80, 112][..],
            &[9, 4, 0, 0, 2, 8, 6, 0x50, 0, 7, 5, 0x81, 2, 0, 4, 0, 6, 0x30, 15, 0, 0, 0, 7, 5, 0x02, 2, 0, 4, 0, 6, 0x30, 15, 0, 0, 0],
            &[9, 4, 0, 1, 1, 8, 6, 0x62, 0, 7, 5, 0x83, 2, 0, 4, 0],
        ].concat();
        let s = shown(&DEVICE, &config, 5).unwrap();
        assert_eq!((s.drive, s.full_speed, s.count, s.ids[6], s.milliamps), (Some(0), false, 3, 64, 896));
        assert!(s.endpoints.iter().all(|e| e.bulk && e.size == 512 && e.interval == 1));
        for (class, kind, why) in [(1, 3, "sound devices"), (0xff, 1, "this kind")] {
            let sound = [&[9, 2, 0, 0, 1, 1, 0, 0x80, 50][..], &[9, 4, 0, 0, 1, class, 1, 0, 0, 7, 5, 0x81, kind, 64, 0, 1]].concat();
            assert!(shown(&DEVICE, &sound, 2).unwrap_err().to_string().contains(why));
        }
        let network = [&[9, 2, 0, 0, 1, 1, 0, 0x80, 50][..], &[9, 4, 0, 0, 0, 10, 0, 0, 0, 9, 4, 0, 1, 1, 10, 0, 0, 0, 7, 5, 0x81, 2, 64, 0, 0]].concat();
        assert!(shown(&DEVICE, &network, 2).unwrap_err().to_string().contains("network adapters"));
        assert!(shown(&DEVICE, &[9, 2, 0, 0, 1, 1, 0, 0x80, 50, 9, 4], 2).is_err());
    }

    #[test]
    fn a_command_says_which_way_data_goes() {
        let mut c = [0u8; 31];
        c[..4].copy_from_slice(b"USBC");
        c[8..12].copy_from_slice(&20_480u32.to_le_bytes());
        assert_eq!(command(&c), Some((20_480, 0)));
        c[12] = 0x80;
        assert_eq!(command(&c), Some((0, 20_480)));
        assert_eq!(command(&[&c[..], &[0]].concat()), None);
        assert_eq!(command(&c[..8]), None);
    }
}
