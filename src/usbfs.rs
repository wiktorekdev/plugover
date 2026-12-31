//! Lending a USB device without the kernel's usbip-host: Plugover answers the USB/IP traffic itself
//! and passes it to the device through usbfs. This is how Android lends, where an app gets an open
//! usbfs file for a device its user allowed, and nothing else.
//!
//! One thread reads what the receiver asks for and submits it, another waits for what the device
//! finished and answers. What usbip-host treats specially (choosing a configuration or an alternate
//! setting, clearing a halt, resetting) is special here too: the kernel has to know of it.

use crate::usbip::ExportedDevice;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const CMD_SUBMIT: u32 = 1;
const CMD_UNLINK: u32 = 2;
const RET_SUBMIT: u32 = 3;
const RET_UNLINK: u32 = 4;
const HEADER: usize = 48;
const ISO_PACKET: usize = 16;
/// No driver asks for more in one go, and usbfs has 16 MB for everything.
const MAX_TRANSFER: usize = 16 << 20;
/// What usbfs takes in one isochronous request.
const MAX_PACKETS: usize = 128;

/// The ioctls of linux/usbdevice_fs.h.
mod sys {
    use std::ffi::{c_int, c_uint, c_void};

    const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
        dir << 30 | (size as u32) << 16 | (b'U' as u32) << 8 | nr
    }
    const NONE: u32 = 0;
    const W: u32 = 1;
    const R: u32 = 2;

    pub const ISO: u8 = 0;
    pub const INTERRUPT: u8 = 1;
    pub const CONTROL: u8 = 2;
    pub const BULK: u8 = 3;

    #[repr(C)]
    pub struct Urb {
        pub kind: u8,
        pub endpoint: u8,
        pub status: c_int,
        pub flags: c_uint,
        pub buffer: *mut c_void,
        pub buffer_length: c_int,
        pub actual_length: c_int,
        pub start_frame: c_int,
        pub number_of_packets: c_int,
        pub error_count: c_int,
        pub signr: c_uint,
        pub usercontext: *mut c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Packet {
        pub length: c_uint,
        pub actual_length: c_uint,
        pub status: c_uint,
    }

    #[repr(C)]
    pub struct SetInterface {
        pub interface: c_uint,
        pub alternate: c_uint,
    }

    #[repr(C)]
    pub struct DisconnectClaim {
        pub interface: c_uint,
        pub flags: c_uint,
        pub driver: [u8; 256],
    }

    #[repr(C)]
    pub struct Command {
        pub interface: c_int,
        pub code: c_int,
        pub data: *mut c_void,
    }

    #[repr(C)]
    pub struct ConnectInfo {
        pub devnum: c_uint,
        pub slow: u8,
    }

    #[repr(C)]
    pub struct ControlTransfer {
        pub request_type: u8,
        pub request: u8,
        pub value: u16,
        pub index: u16,
        pub length: u16,
        pub timeout: u32,
        pub data: *mut c_void,
    }

    pub const CONTROL_TRANSFER: u32 = ioc(R | W, 0, size_of::<ControlTransfer>());
    pub const SET_INTERFACE: u32 = ioc(R, 4, size_of::<SetInterface>());
    pub const SET_CONFIGURATION: u32 = ioc(R, 5, size_of::<c_uint>());
    pub const SUBMIT: u32 = ioc(R, 10, size_of::<Urb>());
    pub const DISCARD: u32 = ioc(NONE, 11, 0);
    pub const REAP_NOW: u32 = ioc(W, 13, size_of::<*mut c_void>());
    pub const RELEASE: u32 = ioc(R, 16, size_of::<c_uint>());
    pub const CONNECT_INFO: u32 = ioc(W, 17, size_of::<ConnectInfo>());
    pub const COMMAND: u32 = ioc(R | W, 18, size_of::<Command>());
    pub const RESET: u32 = ioc(NONE, 20, 0);
    pub const CLEAR_HALT: u32 = ioc(R, 21, size_of::<c_uint>());
    /// Only as a `Command`.
    pub const CONNECT: u32 = ioc(NONE, 23, 0);
    pub const DISCONNECT_CLAIM: u32 = ioc(R, 27, size_of::<DisconnectClaim>());
    pub const GET_SPEED: u32 = ioc(NONE, 31, 0);
}

/// The kernel's `enum usb_device_speed`, which USB/IP carries.
const LOW: u32 = 1;
const FULL: u32 = 2;
const HIGH: u32 = 3;
const SUPER: u32 = 5;

/// One configuration of a device: its number, and the interfaces with the endpoints of all their
/// alternate settings.
#[derive(Debug, Default, PartialEq)]
struct Configuration {
    value: u8,
    interfaces: Vec<u8>,
    /// Endpoint address to its transfer type (the lowest bits of bmAttributes).
    endpoints: HashMap<u8, u8>,
    /// The largest packets of its bulk and interrupt endpoints.
    bulk: u16,
    interrupt: u16,
}

/// What usbfs reads as: the device descriptor, then every configuration in full.
#[derive(Debug, PartialEq)]
struct Descriptors {
    device: [u8; 18],
    configurations: Vec<Configuration>,
}

impl Descriptors {
    fn parse(all: &[u8]) -> Option<Self> {
        let device: [u8; 18] = all.get(..18)?.try_into().ok()?;
        let mut configurations: Vec<Configuration> = Vec::new();
        let mut rest = &all[18..];
        while let [len, kind, ..] = *rest {
            let len = usize::from(len);
            let d = rest.get(..len).filter(|d| d.len() >= 2)?;
            match (kind, &mut configurations[..]) {
                (2, _) if len >= 9 => configurations.push(Configuration { value: d[5], ..Default::default() }),
                (4, [.., c]) if len >= 9 => {
                    if !c.interfaces.contains(&d[2]) {
                        c.interfaces.push(d[2]);
                    }
                }
                (5, [.., c]) if len >= 7 => {
                    let packet = u16::from_le_bytes([d[4], d[5]]) & 0x7ff;
                    match d[3] & 3 {
                        2 => c.bulk = c.bulk.max(packet),
                        3 => c.interrupt = c.interrupt.max(packet),
                        _ => {}
                    }
                    c.endpoints.insert(d[2], d[3] & 3);
                }
                _ => {}
            }
            rest = &rest[len..];
        }
        (!configurations.is_empty()).then_some(Self { device, configurations })
    }

    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.device[at], self.device[at + 1]])
    }

    /// The speed as far as the descriptors give it away, for kernels that do not tell: those before
    /// 4.13. `None` when it takes asking the device.
    fn speed(&self) -> Option<u32> {
        let bulk = self.configurations.iter().map(|c| c.bulk).max().unwrap_or(0);
        let interrupt = self.configurations.iter().map(|c| c.interrupt).max().unwrap_or(0);
        match self.u16(2) {
            // USB 3 writes the size of endpoint 0 as a power of two, which is 9 there.
            0x0300.. if self.device[7] == 9 => Some(SUPER),
            _ if bulk == 512 || interrupt > 64 => Some(HIGH),
            // High speed has only 64 here, and every bulk endpoint has 512.
            _ if bulk > 0 || self.device[7] != 64 => Some(FULL),
            ..0x0200 => Some(FULL),
            _ => None,
        }
    }
}

/// A USB device opened through usbfs.
pub struct Device {
    fd: OwnedFd,
    descriptors: Descriptors,
    speed: u32,
    /// The configuration it is in (bConfigurationValue).
    now: AtomicU8,
}

impl Device {
    /// Takes over an open usbfs file.
    pub fn new(fd: OwnedFd) -> io::Result<Self> {
        let mut all = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            // usbfs keeps a position, which whoever opened the file may have moved already.
            // SAFETY: `chunk` is ours and as long as said.
            let n = unsafe { libc::pread(fd.as_raw_fd(), chunk.as_mut_ptr().cast(), chunk.len(), all.len() as _) };
            match n {
                0 => break,
                1.. => all.extend(&chunk[..n as usize]),
                _ => return Err(io::Error::last_os_error()),
            }
        }
        let descriptors = Descriptors::parse(&all).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the device describes itself wrong"))?;
        let mut dev = Self { fd, now: AtomicU8::new(descriptors.configurations[0].value), descriptors, speed: FULL };
        dev.speed = dev.ask_speed();
        if let Some(now) = dev.ask_configuration() {
            *dev.now.get_mut() = now;
        }
        Ok(dev)
    }

    /// `arg` is a pointer or a number, as the request wants.
    ///
    /// SAFETY: `arg` has to be what `request` takes.
    unsafe fn ioctl(&self, request: u32, arg: usize) -> io::Result<i32> {
        loop {
            // SAFETY: the caller's.
            let r = unsafe { libc::ioctl(self.fd.as_raw_fd(), request as libc::Ioctl, arg) };
            if r >= 0 {
                return Ok(r);
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }

    fn with_number(&self, request: u32, number: u32) -> io::Result<()> {
        // SAFETY: these take a pointer to an unsigned int and only read it.
        unsafe { self.ioctl(request, (&raw const number) as usize) }.map(drop)
    }

    /// A short read from endpoint 0, before anything is lent.
    fn read_control(&self, request_type: u8, request: u8, value: u16, buf: &mut [u8]) -> io::Result<usize> {
        let transfer = sys::ControlTransfer { request_type, request, value, index: 0, length: buf.len() as u16, timeout: 500, data: buf.as_mut_ptr().cast() };
        // SAFETY: the kernel writes at most `length` bytes to `data`, both of which are `buf`'s.
        unsafe { self.ioctl(sys::CONTROL_TRANSFER, (&raw const transfer) as usize) }.map(|n| n as usize)
    }

    fn ask_speed(&self) -> u32 {
        // SAFETY: it takes nothing.
        if let Ok(speed @ 1..) = unsafe { self.ioctl(sys::GET_SPEED, 0) } {
            return speed as u32;
        }
        let mut info = sys::ConnectInfo { devnum: 0, slow: 0 };
        // SAFETY: the kernel fills in `info`.
        if unsafe { self.ioctl(sys::CONNECT_INFO, (&raw mut info) as usize) }.is_ok() && info.slow != 0 {
            return LOW;
        }
        // Only a device that could be high speed says what it would be at the other speed.
        self.descriptors.speed().unwrap_or_else(|| if self.read_control(0x80, 6, 0x0600, &mut [0; 10]).is_ok() { HIGH } else { FULL })
    }

    fn ask_configuration(&self) -> Option<u8> {
        let mut value = [0u8];
        (self.read_control(0x80, 8, 0, &mut value).ok()? == 1 && value[0] != 0).then_some(value[0])
    }

    fn with_configuration<T>(&self, f: impl FnOnce(&Configuration) -> T) -> T {
        let now = self.now.load(Ordering::SeqCst);
        let all = &self.descriptors.configurations;
        f(all.iter().find(|c| c.value == now).unwrap_or(&all[0]))
    }

    pub fn exported(&self, busid: &str, busnum: u32, devnum: u32) -> ExportedDevice {
        let d = &self.descriptors;
        ExportedDevice {
            path: format!("/dev/bus/usb/{busnum:03}/{devnum:03}"),
            busid: busid.into(),
            busnum,
            devnum,
            speed: self.speed,
            vid: d.u16(8),
            pid: d.u16(10),
            bcd_device: d.u16(12),
            class: d.device[4],
            subclass: d.device[5],
            protocol: d.device[6],
            config_value: self.now.load(Ordering::SeqCst),
            num_configs: d.device[17],
            num_interfaces: self.with_configuration(|c| c.interfaces.len() as u8),
        }
    }

    fn interfaces(&self) -> Vec<u8> {
        self.with_configuration(|c| c.interfaces.clone())
    }

    /// Takes every interface from the drivers here, or none.
    pub fn claim(&self) -> io::Result<()> {
        for i in self.interfaces() {
            let mut claim = sys::DisconnectClaim { interface: i.into(), flags: 0, driver: [0; 256] };
            // SAFETY: the kernel only reads `claim`.
            if let Err(e) = unsafe { self.ioctl(sys::DISCONNECT_CLAIM, (&raw mut claim) as usize) } {
                self.give_back();
                return Err(if e.raw_os_error() == Some(libc::EBUSY) { io::Error::new(e.kind(), "another app uses the device") } else { e });
            }
        }
        Ok(())
    }

    fn release(&self) {
        for i in self.interfaces() {
            let _ = self.with_number(sys::RELEASE, i.into());
        }
    }

    /// Lets go of the device and gives it back to the drivers here, as if it was just plugged in.
    fn give_back(&self) {
        self.release();
        // SAFETY: it takes nothing.
        let _ = unsafe { self.ioctl(sys::RESET, 0) };
        self.connect_drivers();
    }

    /// Has the drivers here take the interfaces that nobody has.
    pub fn connect_drivers(&self) {
        for i in self.interfaces() {
            let mut connect = sys::Command { interface: i.into(), code: sys::CONNECT as i32, data: std::ptr::null_mut() };
            // SAFETY: CONNECT has no data.
            let _ = unsafe { self.ioctl(sys::COMMAND, (&raw mut connect) as usize) };
        }
    }

    /// The kernel changes the configuration only while nobody has an interface. Asked for the one it
    /// is in, it starts that one afresh.
    fn configure(&self, value: u8) -> io::Result<()> {
        self.release();
        let done = self.with_number(sys::SET_CONFIGURATION, value.into());
        if done.is_ok() {
            self.now.store(value, Ordering::SeqCst);
        }
        self.claim()?;
        done
    }

    fn set_interface(&self, interface: u16, alternate: u16) -> io::Result<()> {
        let set = sys::SetInterface { interface: interface.into(), alternate: alternate.into() };
        // SAFETY: the kernel only reads `set`.
        unsafe { self.ioctl(sys::SET_INTERFACE, (&raw const set) as usize) }.map(drop)
    }

    /// Does what the kernel has to know of. `None` for everything else, which is the device's.
    fn special(&self, setup: &[u8; 8]) -> Option<io::Result<()>> {
        let [value, index] = [2, 4].map(|at| u16::from_le_bytes([setup[at], setup[at + 1]]));
        Some(match (setup[0], setup[1]) {
            // SET_CONFIGURATION
            (0x00, 9) => self.configure(value as u8),
            // SET_INTERFACE
            (0x01, 11) => self.set_interface(index, value),
            // CLEAR_FEATURE(ENDPOINT_HALT)
            (0x02, 1) if value == 0 => self.with_number(sys::CLEAR_HALT, u32::from(index as u8)),
            // SET_FEATURE(PORT_RESET), from receivers that pass a reset on
            (0x23, 3) if value == 4 => {
                // SAFETY: it takes nothing.
                unsafe { self.ioctl(sys::RESET, 0) }.and_then(|_| self.claim())
            }
            _ => return None,
        })
    }
}

fn number(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// `struct usbip_iso_packet_descriptor`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct IsoPacket {
    offset: u32,
    length: u32,
    actual: u32,
    status: i32,
}

impl IsoPacket {
    fn read(b: &[u8]) -> Self {
        Self { offset: number(b, 0), length: number(b, 4), actual: number(b, 8), status: number(b, 12) as i32 }
    }

    fn write(&self, out: &mut Vec<u8>) {
        for v in [self.offset, self.length, self.actual, self.status as u32] {
            out.extend(v.to_be_bytes());
        }
    }
}

/// What a receiver asks the device to do.
#[derive(Debug, PartialEq)]
struct Submit {
    seq: u32,
    input: bool,
    endpoint: u8,
    flags: u32,
    length: usize,
    setup: [u8; 8],
    data: Vec<u8>,
    packets: Vec<IsoPacket>,
}

#[derive(Debug, PartialEq)]
enum Asked {
    Submit(Submit),
    Unlink { seq: u32, target: u32 },
}

/// `isochronous` knows the endpoints (by address) whose requests have packets after them. `None` once
/// the receiver let go.
fn read_command(r: &mut impl Read, isochronous: impl Fn(u8) -> bool) -> io::Result<Option<Asked>> {
    let mut h = [0u8; HEADER];
    match r.read_exact(&mut h) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        r => r?,
    }
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("the receiver sent {what}"));
    let seq = number(&h, 4);
    match number(&h, 0) {
        CMD_UNLINK => return Ok(Some(Asked::Unlink { seq, target: number(&h, 20) })),
        CMD_SUBMIT => {}
        other => return Err(bad(&format!("USB/IP command {other}"))),
    }
    let input = number(&h, 12) == 1;
    let endpoint = number(&h, 16);
    if endpoint > 15 {
        return Err(bad("an endpoint that cannot be"));
    }
    let address = endpoint as u8 | if input { 0x80 } else { 0 };
    let length = number(&h, 24) as usize;
    if length > MAX_TRANSFER {
        return Err(bad("a request that is too large"));
    }
    let mut data = vec![0; if input { 0 } else { length }];
    r.read_exact(&mut data)?;
    let mut packets = Vec::new();
    if endpoint != 0 && isochronous(address) {
        let count = number(&h, 32) as usize;
        if count > 1024 {
            return Err(bad("too many packets at once"));
        }
        let mut b = vec![0; count * ISO_PACKET];
        r.read_exact(&mut b)?;
        packets = b.chunks(ISO_PACKET).map(IsoPacket::read).collect();
        if packets.iter().any(|p| p.offset as usize + p.length as usize > length) {
            return Err(bad("a packet outside its data"));
        }
    }
    Ok(Some(Asked::Submit(Submit { seq, input, endpoint: address, flags: number(&h, 20), length, setup: h[40..].try_into().unwrap(), data, packets })))
}

fn header(command: u32, seq: u32, fields: [u32; 5]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER);
    // Answers leave the device, the direction and the endpoint out, as the kernel does.
    for v in [command, seq, 0, 0, 0].into_iter().chain(fields) {
        out.extend(v.to_be_bytes());
    }
    out.resize(HEADER, 0);
    out
}

fn unlinked(seq: u32, status: i32) -> Vec<u8> {
    header(RET_UNLINK, seq, [status as u32, 0, 0, 0, 0])
}

fn answered(seq: u32, status: i32) -> Vec<u8> {
    header(RET_SUBMIT, seq, [status as u32, 0, 0, 0, 0])
}

/// A request the device has. The kernel writes to `urb`, what follows it and `buffer` when the request
/// is reaped, so none of them moves until then.
struct Pending {
    seq: u32,
    input: bool,
    /// How many bytes of `buffer` come before the data: the setup packet of a control transfer.
    lead: usize,
    /// As the receiver sent them.
    packets: Vec<IsoPacket>,
    buffer: Vec<u8>,
    /// `sys::Urb` and one `sys::Packet` for each of `packets`. Words, so it is aligned.
    urb: Vec<u64>,
    /// The receiver took it back; its answer is to that.
    unlink: Option<u32>,
}

impl Pending {
    fn new(s: Submit, kind: u8) -> Self {
        let lead = if kind == sys::CONTROL { 8 } else { 0 };
        let isochronous = kind == sys::ISO;
        let mut buffer;
        if isochronous {
            // usbfs has the packets one right after another; the receiver may leave room between.
            buffer = Vec::with_capacity(s.length);
            for p in &s.packets {
                let (at, len) = (p.offset as usize, p.length as usize);
                match s.input {
                    true => buffer.resize(buffer.len() + len, 0),
                    false => buffer.extend(&s.data[at..at + len]),
                }
            }
        } else {
            buffer = Vec::with_capacity(lead + s.length);
            buffer.extend(&s.setup[..lead]);
            buffer.extend(&s.data);
            buffer.resize(lead + s.length, 0);
            if lead > 0 {
                // usbfs believes the setup packet about how much room there is.
                buffer[6..8].copy_from_slice(&(s.length.min(0xffff) as u16).to_le_bytes());
            }
        }
        let size = size_of::<sys::Urb>() + s.packets.len() * size_of::<sys::Packet>();
        let mut p = Self { seq: s.seq, input: s.input, lead, packets: s.packets, buffer, urb: vec![0; size.div_ceil(8)], unlink: None };
        // These mean the same to usbfs: a short read is an error, end with an empty packet, and no
        // interrupt needed. The rest are the receiver's own business.
        let flags = s.flags & (0x01 | 0x40 | 0x80);
        let (buffer, buffer_length) = (p.buffer.as_mut_ptr().cast(), p.buffer.len() as i32);
        let urb = p.urb.as_mut_ptr().cast::<sys::Urb>();
        // SAFETY: `urb` points at zeroed words with room for one, and every field may be zero.
        let u = unsafe { &mut *urb };
        (u.kind, u.endpoint, u.buffer, u.buffer_length) = (kind, if kind == sys::CONTROL { 0 } else { s.endpoint }, buffer, buffer_length);
        (u.flags, u.number_of_packets) = if isochronous { (0x02, p.packets.len() as i32) } else { (flags, 0) };
        for (i, packet) in p.packets.iter().enumerate() {
            // SAFETY: there is room for this many after the URB.
            unsafe { urb.add(1).cast::<sys::Packet>().add(i).write(sys::Packet { length: packet.length, actual_length: 0, status: 0 }) };
        }
        p
    }

    fn urb(&mut self) -> *mut sys::Urb {
        self.urb.as_mut_ptr().cast()
    }

    /// The answer, once the kernel is done with it.
    fn answer(mut self) -> Vec<u8> {
        let urb = self.urb();
        // SAFETY: `new` put one there and the kernel no longer has it.
        let u = unsafe { &*urb };
        if let Some(seq) = self.unlink {
            return unlinked(seq, u.status);
        }
        let mut out;
        if self.packets.is_empty() {
            let n = (u.actual_length.max(0) as usize).min(self.buffer.len() - self.lead);
            out = header(RET_SUBMIT, self.seq, [u.status as u32, n as u32, 0, 0, 0]);
            if self.input {
                out.extend(&self.buffer[self.lead..self.lead + n]);
            }
            return out;
        }
        let (mut at, mut total, mut data) = (0, 0, Vec::<u8>::new());
        for (i, p) in self.packets.iter_mut().enumerate() {
            // SAFETY: `new` made room for this many after the URB.
            let got = unsafe { *urb.add(1).cast::<sys::Packet>().add(i) };
            let len = (got.actual_length).min(p.length);
            (p.actual, p.status) = (len, got.status as i32);
            total += len;
            if self.input {
                // Only what came, without the room left over in each packet.
                data.extend(&self.buffer[at..at + len as usize]);
            }
            at += p.length as usize;
        }
        out = header(RET_SUBMIT, self.seq, [u.status as u32, total, u.start_frame as u32, self.packets.len() as u32, u.error_count as u32]);
        out.extend(data);
        for p in &self.packets {
            p.write(&mut out);
        }
        out
    }
}

/// What the device has now, by the receiver's number for it. The addresses are of leaked `Pending`s,
/// which whoever reaps them takes back.
type Flying = Mutex<HashMap<u32, usize>>;

fn errno(e: &io::Error) -> i32 {
    -e.raw_os_error().unwrap_or(libc::EIO)
}

/// Lends the device to the receiver at the other end of `r` and `w`, until that lets go or the device
/// is unplugged. `hang_up` ends the connection, so that `r` does.
pub fn serve(dev: &Device, mut r: impl Read, w: impl Write + Send, hang_up: impl Fn() + Sync) -> io::Result<()> {
    let w = Mutex::new(w);
    let send = |answer: &[u8]| w.lock().unwrap().write_all(answer);
    let flying = Flying::default();
    let over = AtomicBool::new(false);
    let (wake, woken) = pipe()?;
    let result = thread::scope(|scope| {
        let reaper = scope.spawn(|| {
            hurry();
            let ended = reap(dev, &flying, &over, &woken, &send);
            hang_up();
            ended
        });
        hurry();
        let asked = submit(dev, &mut r, &flying, &send);
        over.store(true, Ordering::SeqCst);
        drop(wake);
        let reaped = reaper.join().unwrap_or_else(|_| Err(io::Error::other("the thread that answers ended")));
        // Whichever stopped first is why; the other only followed.
        reaped.and(asked)
    });
    dev.give_back();
    result
}

/// Input waits for nothing: these threads go before the rest of the system where it lets them.
fn hurry() {
    // SAFETY: only a priority is asked for, which may be refused.
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, -19) };
}

fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0; 2];
    // SAFETY: the kernel fills in both ends, which are nobody else's.
    unsafe {
        if libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((OwnedFd::from_raw_fd(ends[1]), OwnedFd::from_raw_fd(ends[0])))
    }
}

fn submit(dev: &Device, r: &mut impl Read, flying: &Flying, send: &impl Fn(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let kind_of = |address: u8| dev.with_configuration(|c| c.endpoints.get(&address).copied());
    while let Some(asked) = read_command(r, |address| kind_of(address) == Some(1))? {
        let s = match asked {
            Asked::Submit(s) => s,
            Asked::Unlink { seq, target } => {
                let flying = flying.lock().unwrap();
                match flying.get(&target) {
                    Some(&at) => {
                        let p = at as *mut Pending;
                        // SAFETY: it is in the map, so nobody took it back; the lock keeps it so. The
                        // kernel looks at the URB, not at `unlink`. One that finished meanwhile cannot
                        // be discarded, and is answered as taken back when it is reaped.
                        unsafe {
                            (*p).unlink = Some(seq);
                            let _ = dev.ioctl(sys::DISCARD, (*p).urb() as usize);
                        }
                    }
                    // Answered already.
                    None => {
                        drop(flying);
                        send(&unlinked(seq, 0))?;
                    }
                }
                continue;
            }
        };
        let seq = s.seq;
        if s.endpoint & 0x0f == 0
            && let Some(done) = dev.special(&s.setup)
        {
            send(&answered(seq, done.as_ref().map_or_else(errno, |()| 0)))?;
            continue;
        }
        let kind = match kind_of(s.endpoint) {
            _ if s.endpoint & 0x0f == 0 => sys::CONTROL,
            Some(1) => sys::ISO,
            Some(3) => sys::INTERRUPT,
            Some(2) => sys::BULK,
            _ => {
                send(&answered(seq, -libc::ENOENT))?;
                continue;
            }
        };
        if s.packets.len() > MAX_PACKETS || (kind == sys::ISO && s.packets.is_empty()) {
            send(&answered(seq, -libc::EINVAL))?;
            continue;
        }
        let at = Box::into_raw(Box::new(Pending::new(s, kind)));
        // SAFETY: `at` was just made. The kernel hands it back when it is done with the URB.
        let urb = unsafe {
            let urb = (*at).urb();
            (*urb).usercontext = at.cast();
            urb
        };
        // Held until it is in the map, or the answer could come before.
        let mut all = flying.lock().unwrap();
        // SAFETY: `urb` and all it points at live until it is reaped.
        if let Err(e) = unsafe { dev.ioctl(sys::SUBMIT, urb as usize) } {
            drop(all);
            // SAFETY: the kernel did not take it.
            drop(unsafe { Box::from_raw(at) });
            if e.raw_os_error() == Some(libc::ENODEV) {
                return Err(e);
            }
            send(&answered(seq, errno(&e)))?;
            continue;
        }
        // A receiver that uses a number twice gets no answer to the first; it is still reaped.
        all.insert(seq, at as usize);
    }
    Ok(())
}

/// How long what the device still has may take to come back at the end.
const LAST: Duration = Duration::from_secs(2);

fn reap(dev: &Device, flying: &Flying, over: &AtomicBool, woken: &OwnedFd, send: &impl Fn(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let mut ending: Option<Instant> = None;
    let mut result = Ok(());
    loop {
        if over.load(Ordering::SeqCst) && ending.is_none() {
            ending = Some(Instant::now());
            for &at in flying.lock().unwrap().values() {
                // SAFETY: as in `submit`.
                let _ = unsafe { dev.ioctl(sys::DISCARD, (*(at as *mut Pending)).urb() as usize) };
            }
        }
        if ending.is_some_and(|since| flying.lock().unwrap().is_empty() || since.elapsed() > LAST) {
            return result;
        }
        let mut wait = [
            libc::pollfd { fd: dev.fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 },
            libc::pollfd { fd: if ending.is_none() { woken.as_raw_fd() } else { -1 }, events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: `wait` is as long as said.
        unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as _, if ending.is_some() { 100 } else { -1 }) };
        loop {
            let mut urb: *mut sys::Urb = std::ptr::null_mut();
            // SAFETY: the kernel writes the address of an URB it is done with.
            match unsafe { dev.ioctl(sys::REAP_NOW, (&raw mut urb) as usize) } {
                Ok(_) => {}
                Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => break,
                // Unplugged, and everything it had is answered.
                Err(e) => return result.and(Err(e)),
            }
            let answer = {
                let mut all = flying.lock().unwrap();
                // SAFETY: it is one of ours, and with the lock held nobody else looks at it.
                let p = unsafe { Box::from_raw((*urb).usercontext.cast::<Pending>()) };
                if all.get(&p.seq) == Some(&(&raw const *p as usize)) {
                    all.remove(&p.seq);
                }
                p.answer()
            };
            if ending.is_none()
                && let Err(e) = send(&answer)
            {
                // The receiver is gone. What the device has is taken back before this ends.
                result = Err(e);
                over.store(true, Ordering::SeqCst);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(code: u32, seq: u32, input: bool, endpoint: u32, fields: [u32; 5], setup: [u8; 8]) -> Vec<u8> {
        let mut b = Vec::new();
        for v in [code, seq, 0x0001_0002, u32::from(input), endpoint].into_iter().chain(fields) {
            b.extend(v.to_be_bytes());
        }
        b.extend(setup);
        b
    }

    fn read(bytes: &[u8]) -> io::Result<Option<Asked>> {
        read_command(&mut &bytes[..], |address| address == 0x81 || address == 0x01)
    }

    /// A DualShock-like device: one interface with an interrupt endpoint each way.
    const PAD: &[u8] = &[
        18, 1, 0, 2, 0, 0, 0, 64, 0x4c, 0x05, 0xc4, 0x05, 0, 1, 1, 2, 0, 1, // device
        9, 2, 41, 0, 1, 7, 0, 0xc0, 250, // configuration 7
        9, 4, 0, 0, 2, 3, 0, 0, 0, // interface 0
        9, 0x21, 0x11, 1, 0, 1, 0x22, 0xfb, 1, // HID
        7, 5, 0x84, 3, 64, 0, 5, 7, 5, 0x03, 3, 64, 0, 5,
    ];

    #[test]
    fn descriptors_say_what_there_is() {
        let d = Descriptors::parse(PAD).unwrap();
        let [c] = &d.configurations[..] else { panic!("{d:?}") };
        assert_eq!((c.value, &c.interfaces[..]), (7, &[0][..]));
        assert_eq!((c.endpoints[&0x84], c.endpoints[&0x03]), (3, 3));
        assert_eq!((d.u16(8), d.u16(10)), (0x054c, 0x05c4));
        for cut in [0, 10, 18, 20, PAD.len() - 1] {
            assert!(Descriptors::parse(&PAD[..cut]).is_none(), "{cut} bytes");
        }
        assert!(Descriptors::parse(&[&PAD[..18], &[0, 0]].concat()).is_none(), "a descriptor without a length does not loop");
    }

    #[test]
    fn descriptors_give_the_speed_away_mostly() {
        let speed = |change: &[(usize, u8)]| {
            let mut b = PAD.to_vec();
            for &(at, v) in change {
                b[at] = v;
            }
            Descriptors::parse(&b).unwrap().speed()
        };
        assert_eq!(speed(&[]), None, "either speed looks like this");
        assert_eq!(speed(&[(2, 0x10), (3, 1)]), Some(FULL));
        assert_eq!(speed(&[(7, 8)]), Some(FULL));
        let endpoint = PAD.len() - 14;
        assert_eq!(speed(&[(endpoint + 3, 2)]), Some(FULL), "64-byte bulk");
        assert_eq!(speed(&[(endpoint + 3, 2), (endpoint + 4, 0), (endpoint + 5, 2)]), Some(HIGH), "512-byte bulk");
        assert_eq!(speed(&[(3, 3), (7, 9)]), Some(SUPER));
    }

    #[test]
    fn requests_are_read_whole_and_nonsense_is_refused() {
        let setup = [0x80, 6, 0, 1, 0, 0, 18, 0];
        let get = command(CMD_SUBMIT, 5, true, 0, [0, 18, 0, 0, 0], setup);
        let Some(Asked::Submit(s)) = read(&get).unwrap() else { panic!() };
        assert_eq!((s.seq, s.input, s.endpoint, s.length, s.setup), (5, true, 0x80, 18, setup));

        let out = [command(CMD_SUBMIT, 6, false, 2, [0x40, 3, 0, 0, 0], [0; 8]), vec![1, 2, 3]].concat();
        let Some(Asked::Submit(s)) = read(&out).unwrap() else { panic!() };
        assert_eq!((s.endpoint, s.flags, &s.data[..], s.packets.len()), (2, 0x40, &[1, 2, 3][..], 0));

        assert_eq!(read(&command(CMD_UNLINK, 9, false, 0, [5, 0, 0, 0, 0], [0; 8])).unwrap(), Some(Asked::Unlink { seq: 9, target: 5 }));
        assert_eq!(read(&[]).unwrap(), None, "the receiver let go");
        for bad in [
            command(7, 1, true, 0, [0; 5], [0; 8]),
            command(CMD_SUBMIT, 1, true, 16, [0; 5], [0; 8]),
            command(CMD_SUBMIT, 1, true, 1, [0, u32::MAX, 0, 0, 0], [0; 8]),
            command(CMD_SUBMIT, 1, true, 1, [0, 8, 0, u32::MAX, 0], [0; 8]),
            // A packet that reaches past the data.
            [command(CMD_SUBMIT, 1, true, 1, [0, 8, 0, 1, 0], [0; 8]), [4u32, 8, 0, 0].iter().flat_map(|v| v.to_be_bytes()).collect()].concat(),
            out[..out.len() - 1].to_vec(),
        ] {
            assert!(read(&bad).is_err(), "{bad:?}");
        }
    }

    fn submit(input: bool, length: usize, data: &[u8], packets: Vec<IsoPacket>) -> Submit {
        Submit { seq: 3, input, endpoint: if input { 0x81 } else { 1 }, flags: 0, length, setup: [0xc0, 1, 2, 3, 4, 5, 0xff, 0xff], data: data.to_vec(), packets }
    }

    #[test]
    fn control_transfers_carry_their_setup_in_front() {
        let mut p = Pending::new(submit(true, 4, &[], vec![]), sys::CONTROL);
        assert_eq!(p.buffer, [0xc0, 1, 2, 3, 4, 5, 4, 0, 0, 0, 0, 0], "with as much room as there is");
        p.buffer[8..].copy_from_slice(&[9, 8, 7, 6]);
        // SAFETY: nobody else has it.
        unsafe { (*p.urb()).actual_length = 3 };
        let a = p.answer();
        assert_eq!((number(&a, 0), number(&a, 4), number(&a, 20), number(&a, 24)), (RET_SUBMIT, 3, 0, 3));
        assert_eq!(&a[HEADER..], &[9, 8, 7]);
    }

    #[test]
    fn a_request_taken_back_is_answered_as_that() {
        let mut p = Pending::new(submit(true, 4, &[], vec![]), sys::BULK);
        p.unlink = Some(12);
        // SAFETY: nobody else has it.
        unsafe { (*p.urb()).status = -libc::ECONNRESET };
        let a = p.answer();
        assert_eq!((number(&a, 0), number(&a, 4), number(&a, 20) as i32, a.len()), (RET_UNLINK, 12, -libc::ECONNRESET, HEADER));
    }

    #[test]
    fn isochronous_data_is_sent_without_gaps() {
        let packet = |offset, length| IsoPacket { offset, length, actual: 0, status: 0 };
        let out = Pending::new(submit(false, 8, &[1, 2, 0, 0, 3, 4, 5, 0], vec![packet(0, 2), packet(4, 3)]), sys::ISO);
        assert_eq!(out.buffer, [1, 2, 3, 4, 5], "usbfs has them back to back");

        let mut p = Pending::new(submit(true, 8, &[], vec![packet(0, 4), packet(4, 4)]), sys::ISO);
        p.buffer.copy_from_slice(&[1, 0, 0, 0, 2, 3, 0, 0]);
        // SAFETY: there is room for the two packets it was made with.
        unsafe {
            let packets = p.urb().add(1).cast::<sys::Packet>();
            (*packets).actual_length = 1;
            (*packets.add(1)).actual_length = 2;
        }
        let a = p.answer();
        assert_eq!((number(&a, 24), number(&a, 32)), (3, 2));
        assert_eq!(&a[HEADER..HEADER + 3], &[1, 2, 3]);
        let got: Vec<IsoPacket> = a[HEADER + 3..].chunks(ISO_PACKET).map(IsoPacket::read).collect();
        assert_eq!(got, [IsoPacket { offset: 0, length: 4, actual: 1, status: 0 }, IsoPacket { offset: 4, length: 4, actual: 2, status: 0 }]);
    }

    #[test]
    fn the_ioctls_are_the_kernels() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!((sys::SUBMIT, sys::REAP_NOW, sys::CONTROL_TRANSFER), (0x8038_550a, 0x4008_550d, 0xc018_5500));
        #[cfg(target_pointer_width = "32")]
        assert_eq!((sys::SUBMIT, sys::REAP_NOW, sys::CONTROL_TRANSFER), (0x802c_550a, 0x4004_550d, 0xc010_5500));
        assert_eq!((sys::DISCONNECT_CLAIM, sys::CLEAR_HALT, sys::RESET), (0x8108_551b, 0x8004_5515, 0x5514));
    }
}
