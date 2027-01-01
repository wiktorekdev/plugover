//! A relay's Bluetooth device as a USB one, for Windows, where only a signed driver could recreate
//! it as it is: usbip-win2 plugs in a device this module makes up, answering its USB requests here
//! and exchanging reports with the relay (see `hid`).
//!
//! PlayStation controllers speak differently over Bluetooth and over a cable, and Windows and games
//! go by the cable's way when they see a USB device, so their reports are translated. So are those
//! of Xbox controllers, whose way is not HID at all (see `gip`).
//! Everything else is passed on as it is.
#![cfg_attr(not(windows), allow(dead_code))]

mod gip;

use crate::{
    hid::{self, Info},
    usbip::ExportedDevice,
};
use std::{
    collections::{HashMap, VecDeque},
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Other,
    DualSense { edge: bool },
    DualShock4,
    Xbox(Layout),
}

/// Which bits an Xbox controller's buttons are, as its firmware and its driver on the relay have it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    /// Fifteen buttons, some of them never used, instead of ten in a row.
    sparse: bool,
    /// View is a consumer "back" key after the buttons.
    back: bool,
    /// Share is a consumer "record" key after the buttons, or the twelfth of those in a row.
    share: bool,
}

impl Kind {
    fn of(info: &Info, descriptor: &[u8]) -> Self {
        let has = |bytes: &[u8]| descriptor.windows(bytes.len()).any(|w| w == bytes);
        match (info.vid, info.pid) {
            (0x054c, 0x0ce6) => Kind::DualSense { edge: false },
            (0x054c, 0x0df2) => Kind::DualSense { edge: true },
            (0x054c, 0x05c4 | 0x09cc) => Kind::DualShock4,
            // Of Microsoft's devices, the gamepads: Usage Page (Generic Desktop), Usage (Game Pad).
            (0x045e, _) if descriptor.starts_with(&[0x05, 0x01, 0x09, 0x05]) => Kind::Xbox(Layout {
                // Buttons 1 to 15.
                sparse: has(&[0x05, 0x09, 0x19, 0x01, 0x29, 0x0f]),
                back: has(&[0x0a, 0x24, 0x02]),
                share: has(&[0x0a, 0xb2, 0x00]) || has(&[0x05, 0x09, 0x19, 0x01, 0x29, 0x0c]),
            }),
            _ => Kind::Other,
        }
    }
}

/// CRC-32 as zlib has it.
fn crc32(data: impl IntoIterator<Item = u8>) -> u32 {
    !data.into_iter().fold(!0, |crc, b| (0..8).fold(crc ^ u32::from(b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}

/// Signs a report for a PlayStation controller on Bluetooth in its last four bytes.
fn sign(seed: u8, report: &mut [u8]) {
    let Some(end) = report.len().checked_sub(4) else { return };
    let crc = crc32([seed].into_iter().chain(report[..end].iter().copied()));
    report[end..].copy_from_slice(&crc.to_le_bytes());
}
const OUTPUT_SEED: u8 = 0xa2;
const SET_FEATURE_SEED: u8 = 0x53;

/// Input report 1 (sticks, buttons, triggers and 52 bytes more) and output report 2, whose length
/// comes next, as a DualSense describes them over USB.
const DUALSENSE: &str = "05010905a1018501093009310932093509330934150026ff0075089506810206\
00ff0920950181020501093915002507350046 3b01651475049501814265000509190129\
0f150025017501950f81020600ff0921950d81020922150026ff007508953481028502092395";
/// Input report 1 and output report 5 of a DualShock 4 over USB.
const DUALSHOCK4: &str = "05010905a10185010930093109320935150026ff00750895048102093915002507\
350046 3b01651475049501814265000509190129 0e150025017501950e81020600ff0920750695011500257f8102\
050109330934150026ff0075089502810206 00ff0921953681028505 0922951f9102";

fn playstation_descriptor(start: &str, features: &[(u8, u8)], output: Option<u8>) -> Vec<u8> {
    let mut d = hex::decode(start.replace(' ', "")).expect("a constant");
    if let Some(n) = output {
        d.extend([n, 0x91, 0x02]);
    }
    for (id, len) in features {
        d.extend([0x85, *id, 0x09, 0x24, 0x95, *len, 0xb1, 0x02]);
    }
    d.push(0xc0);
    d
}

/// The device as the USB driver sees it.
struct Device {
    kind: Kind,
    vid: u16,
    pid: u16,
    name: String,
    /// The Bluetooth address, first byte first.
    address: [u8; 6],
    report_descriptor: Vec<u8>,
}

impl Device {
    fn new(info: &Info) -> io::Result<Self> {
        let malformed = |what| io::Error::new(io::ErrorKind::InvalidData, format!("the sender sent no usable {what}"));
        let descriptor = hex::decode(&info.descriptor).ok().filter(|d| !d.is_empty() && d.len() <= 4096).ok_or_else(|| malformed("report descriptor"))?;
        let address = hex::decode(info.uniq.replace(':', "")).ok().and_then(|a| a.try_into().ok()).ok_or_else(|| malformed("Bluetooth address"))?;
        let kind = Kind::of(info, &descriptor);
        // An Xbox controller has another number on a cable: a Series one has Share, a One S has not.
        let (vid, pid) = if let Kind::Xbox(l) = kind { (0x045e, if l.share { 0x0b12 } else { 0x02ea }) } else { (info.vid, info.pid) };
        let report_descriptor = match kind {
            Kind::Other => descriptor,
            // Those it has over Bluetooth too.
            Kind::DualSense { edge } => {
                let features = [(0x05, 40), (0x08, 47), (0x09, 19), (0x20, 63), (0x22, 63), (0x80, 63), (0x81, 63), (0x82, 9), (0x83, 63), (0xf0, 63), (0xf1, 63), (0xf2, 15)];
                playstation_descriptor(DUALSENSE, &features, Some(if edge { 63 } else { 47 }))
            }
            // Calibration, two ways to ask for its address, and its firmware.
            Kind::DualShock4 => playstation_descriptor(DUALSHOCK4, &[(0x02, 36), (0x12, 15), (0x81, 6), (0xa3, 48)], None),
            Kind::Xbox(_) => Vec::new(),
        };
        Ok(Self { kind, vid, pid, name: info.name.clone(), address, report_descriptor })
    }

    fn exported(&self, busid: &str) -> ExportedDevice {
        let [class, subclass, protocol] = self.class();
        ExportedDevice {
            path: "plugover".into(),
            busid: busid.into(),
            busnum: 1,
            devnum: 2,
            // Full speed.
            speed: 2,
            vid: self.vid,
            pid: self.pid,
            bcd_device: 0x0100,
            class,
            subclass,
            protocol,
            config_value: 1,
            num_configs: 1,
            num_interfaces: 1,
        }
    }

    fn class(&self) -> [u8; 3] {
        if let Kind::Xbox(_) = self.kind { [0xff, 0x47, 0xd0] } else { [0; 3] }
    }

    /// A USB descriptor, None when there is no such one.
    fn descriptor(&self, kind: u8, index: u8) -> Option<Vec<u8>> {
        let xbox = matches!(self.kind, Kind::Xbox(_));
        let [r0, r1] = (self.report_descriptor.len() as u16).to_le_bytes();
        let hid = [9, 0x21, 0x11, 0x01, 0, 1, 0x22, r0, r1];
        let text = |s: &str| {
            let mut d: Vec<u8> = s.encode_utf16().take(126).flat_map(u16::to_le_bytes).collect();
            d.splice(0..0, [2 + d.len() as u8, 3]);
            d
        };
        Some(match (kind, index) {
            (1, _) => {
                let [c0, c1, c2] = self.class();
                let ([v0, v1], [p0, p1]) = (self.vid.to_le_bytes(), self.pid.to_le_bytes());
                vec![18, 1, 0x00, 0x02, c0, c1, c2, 64, v0, v1, p0, p1, 0x00, 0x01, 0, 2, 3, 1]
            }
            (2, _) if xbox => {
                let mut d = vec![9, 2, 32, 0, 1, 1, 0, 0x80, 250, 9, 4, 0, 0, 2, 0xff, 0x47, 0xd0, 0];
                d.extend([7, 5, 0x01, 3, 64, 0, 4, 7, 5, 0x81, 3, 64, 0, 4]);
                d
            }
            (2, _) => {
                let mut d = vec![9, 2, 41, 0, 1, 1, 0, 0x80, 250, 9, 4, 0, 0, 2, 3, 0, 0, 0];
                d.extend(hid);
                d.extend([7, 5, 0x81, 3, 64, 0, 1, 7, 5, 0x02, 3, 64, 0, 1]);
                d
            }
            (3, 0) => vec![4, 3, 0x09, 0x04],
            (3, 2) => text(&self.name),
            (3, 3) => text(&hex::encode(self.address)),
            // Windows asks here for the way to ask what driver it wants.
            (3, 0xee) if xbox => {
                let mut d = text("MSFT100");
                d.extend([XGIP_REQUEST, 0]);
                d[0] = 18;
                d
            }
            (0x21, _) if !xbox => hid.to_vec(),
            (0x22, _) if !xbox => self.report_descriptor.clone(),
            _ => return None,
        })
    }

    /// The answer to a request for feature report `id`.
    fn feature(&self, id: u8) -> Feature {
        match (self.kind, id) {
            (Kind::Other | Kind::DualSense { .. }, _) | (Kind::DualShock4, 0xa3) => Feature::Relay(id),
            (Kind::DualShock4, 0x02) => Feature::Relay(0x05),
            (Kind::DualShock4, 0x12 | 0x81) => {
                let mut r = vec![0; if id == 0x12 { 16 } else { 7 }];
                r[0] = id;
                // Last byte first.
                r[1..7].copy_from_slice(&self.address);
                r[1..7].reverse();
                Feature::Here(r)
            }
            _ => Feature::None,
        }
    }
}

const XGIP_REQUEST: u8 = 0x90;

/// Says that interface 0 is for Windows' own driver for Xbox controllers.
fn xgip() -> Vec<u8> {
    let mut d = vec![40, 0, 0, 0, 0, 1, 4, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    d.extend(b"XGIP10");
    d.resize(40, 0);
    d
}

#[derive(Debug, PartialEq)]
enum Feature {
    /// The relay's device knows, under this number.
    Relay(u8),
    Here(Vec<u8>),
    None,
}

/// Feature report `r` from the relay's device, as it is over USB.
fn feature_from_relay(kind: Kind, mut r: Vec<u8>) -> Vec<u8> {
    if kind == Kind::DualShock4 && r.first() == Some(&0x05) && r.len() >= 37 {
        // The gyroscope's limits come as three highest and three lowest, but in pairs over USB.
        let b = r.clone();
        for (to, from) in [(7, 7), (9, 13), (11, 9), (13, 15), (15, 11), (17, 17)] {
            r[to..to + 2].copy_from_slice(&b[from..from + 2]);
        }
        r[0] = 0x02;
        r.truncate(37);
    }
    r
}

/// An input report from the relay's device, made into one of the USB one.
fn input(kind: Kind, r: &[u8]) -> Option<Vec<u8>> {
    match kind {
        Kind::Other => Some(r.to_vec()),
        Kind::DualSense { .. } if r.len() == 78 && r[0] == 0x31 => Some([&[0x01], &r[2..65]].concat()),
        Kind::DualShock4 if r.len() == 78 && r[0] == 0x11 => {
            // Room for three touches, where Bluetooth has four.
            let mut u = [&[0x01], &r[3..63], &[0; 3]].concat();
            u[33] = u[33].min(3);
            Some(u)
        }
        _ => None,
    }
}

/// An Xbox controller, as the driver has it and as it is held.
struct Xbox {
    layout: Layout,
    gip: gip::Gip,
    /// The Xbox button, which some firmware sends in a report of its own.
    guide: bool,
    buttons: u16,
    triggers: [u16; 2],
    sticks: [i16; 4],
    share: bool,
    motors: gip::Motors,
}

impl Xbox {
    fn new(device: &Device) -> Option<Self> {
        let Kind::Xbox(layout) = device.kind else { return None };
        let gip = gip::Gip::new(device.address, device.vid, device.pid);
        Some(Self { layout, gip, guide: false, buttons: 0, triggers: [0; 2], sticks: [0; 4], share: false, motors: [0; 8] })
    }

    /// A report from the relay's controller, made into those for the driver.
    fn input(&mut self, r: &[u8]) -> Vec<Vec<u8>> {
        let mut guide = self.guide;
        match r {
            [2, g, ..] => (self.guide, guide) = (g & 1 == 1, g & 1 == 1),
            [1, ..] if r.len() >= 16 => {
                let word = |at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
                let buttons = u16::from_le_bytes([r[14], r[15]]);
                let bit = |n: u16| buttons >> n & 1 == 1;
                let after = r.get(16).is_some_and(|b| b & 1 == 1);
                let Layout { sparse, back, share } = self.layout;
                // A, B, X, Y, LB, RB, View, Menu, left stick, right stick, Xbox.
                let mut held = if sparse { [0, 1, 3, 4, 6, 7, 10, 11, 13, 14, 12] } else { [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] }.map(bit);
                held[6] |= sparse && back && after;
                self.share = share && if sparse { after } else { bit(11) };
                guide |= held[10];
                // Up, down, left and right of the D-pad, clockwise from the top.
                let pad = [0, 0b0001, 0b1001, 0b1000, 0b1010, 0b0010, 0b0110, 0b0100, 0b0101].get(usize::from(r[13])).copied().unwrap_or(0);
                const BITS: [u16; 10] = [0x10, 0x20, 0x40, 0x80, 0x1000, 0x2000, 0x08, 0x04, 0x4000, 0x8000];
                self.buttons = held.iter().zip(BITS).filter(|(h, _)| **h).fold(pad << 8, |all, (_, b)| all | b);
                self.triggers = [9, 11].map(|at| word(at).min(1023));
                // From 0 to 65535 with down the largest, to -32768 to 32767 with up the largest.
                self.sticks = [1, 3, 5, 7].map(|at| {
                    let v = word(at) ^ 0x8000;
                    (if at == 3 || at == 7 { !v } else { v }) as i16
                });
            }
            _ => return Vec::new(),
        }
        self.gip.held(self.buttons, self.triggers, self.sticks, self.share, guide)
    }

    /// A message from the driver: the answers to it, and the report for the relay's controller.
    fn output(&mut self, m: &[u8]) -> (Vec<Vec<u8>>, Option<Vec<u8>>) {
        let (answers, motors) = self.gip.take(m);
        // Games repeat it with every frame, which would keep a Bluetooth link busy.
        let new = motors.filter(|m| m[7] == 0 || *m != self.motors);
        if let Some(m) = new {
            self.motors = m;
        }
        (answers, new.map(|m| [&[0x03], &m[..]].concat()))
    }
}

/// Output reports for the USB device, made into those of the relay's.
struct Output {
    kind: Kind,
    sequence: u8,
}

impl Output {
    fn report(&mut self, r: &[u8]) -> Option<Vec<u8>> {
        match self.kind {
            Kind::Other => Some(r.to_vec()),
            Kind::DualSense { .. } if r.first() == Some(&0x02) => {
                let mut b = vec![0; 78];
                (b[0], b[1], b[2]) = (0x31, self.sequence << 4, 0x10);
                self.sequence = (self.sequence + 1) % 16;
                let n = r.len().min(48);
                b[3..2 + n].copy_from_slice(&r[1..n]);
                sign(OUTPUT_SEED, &mut b);
                Some(b)
            }
            Kind::DualShock4 if r.first() == Some(&0x05) => {
                let mut b = vec![0; 78];
                // A report every 4 ms, as Linux asks for.
                (b[0], b[1]) = (0x11, 0xc4);
                let n = r.len().min(32);
                b[3..2 + n].copy_from_slice(&r[1..n]);
                sign(OUTPUT_SEED, &mut b);
                Some(b)
            }
            _ => None,
        }
    }
}

const RET_SUBMIT: u32 = 3;
const RET_UNLINK: u32 = 4;
/// A stall: the device has no such thing.
const EPIPE: i32 = -32;
const ECONNRESET: i32 = -104;
/// Reports kept for a driver that does not ask for them.
const KEPT: usize = 64;
/// uhid's numbers for the report types, which differ from USB's.
const UHID_FEATURE: u8 = 0;
const UHID_OUTPUT: u8 = 1;

/// The driver's side, shared by what comes from the driver and what comes from the relay.
struct Usb {
    stream: TcpStream,
    /// Requests for the next input report.
    waiting: VecDeque<u32>,
    reports: VecDeque<Vec<u8>>,
    /// Requests the relay is asked about, with the longest answer they take; None for a report set.
    asked: HashMap<u32, Option<usize>>,
    /// The last input report of each number.
    latest: HashMap<u8, Vec<u8>>,
    xbox: Option<Xbox>,
}

impl Usb {
    fn send(&mut self, reports: Vec<Vec<u8>>) -> io::Result<()> {
        self.reports.extend(reports);
        let late = self.reports.len().saturating_sub(KEPT);
        self.reports.drain(..late);
        self.deliver()
    }

    fn reply(&mut self, command: u32, seq: u32, status: i32, length: usize, data: &[u8]) -> io::Result<()> {
        let mut m = Vec::with_capacity(48 + data.len());
        for v in [command, seq, 0, 0, 0, status as u32, length as u32, 0, 0, 0, 0, 0] {
            m.extend(v.to_be_bytes());
        }
        m.extend(data);
        self.stream.write_all(&m)
    }

    /// `data`, or a stall, for a request that takes at most `wanted` bytes.
    fn give(&mut self, seq: u32, wanted: usize, data: Option<&[u8]>) -> io::Result<()> {
        match data {
            Some(d) => {
                let d = &d[..d.len().min(wanted)];
                self.reply(RET_SUBMIT, seq, 0, d.len(), d)
            }
            None => self.reply(RET_SUBMIT, seq, EPIPE, 0, &[]),
        }
    }

    fn deliver(&mut self) -> io::Result<()> {
        while !self.waiting.is_empty() && !self.reports.is_empty() {
            let (seq, r) = (self.waiting.pop_front().unwrap(), self.reports.pop_front().unwrap());
            self.reply(RET_SUBMIT, seq, 0, r.len(), &r)?;
        }
        Ok(())
    }
}

/// The device made of what the relay lends, until either side lets go. `usb` is the driver's
/// connection, which has asked for `busid`.
pub fn serve(busid: &str, usb: TcpStream, info: &Info, mut from_relay: impl Read + Send + 'static, mut to_relay: impl Write, relay: TcpStream) -> io::Result<()> {
    let device = Device::new(info)?;
    let (kind, numbered) = (device.kind, hid::numbered(&device.report_descriptor));
    let mut from_driver = usb.try_clone()?;
    crate::usbip::write_import_reply(&mut &usb, Some(&device.exported(busid)))?;
    if matches!(kind, Kind::DualSense { .. } | Kind::DualShock4) {
        // Reading its calibration makes the controller send everything, not only sticks and
        // buttons. The kernel on the relay does so too, if it has a driver for it.
        hid::send(&mut to_relay, hid::GET, &[0xff, 0xff, 0xff, 0xff, 0x05, UHID_FEATURE])?;
    }
    let usb = Arc::new(Mutex::new(Usb { stream: usb, waiting: VecDeque::new(), reports: VecDeque::new(), asked: HashMap::new(), latest: HashMap::new(), xbox: Xbox::new(&device) }));

    let (to_driver, relay2) = (usb.clone(), relay.try_clone()?);
    thread::spawn(move || {
        crate::net::hurry();
        let mut one = || -> io::Result<()> {
            let (what, p) = hid::recv(&mut from_relay)?;
            let mut usb = to_driver.lock().unwrap();
            match what {
                hid::INPUT => {
                    if let Some(x) = &mut usb.xbox {
                        let reports = x.input(&p);
                        return usb.send(reports);
                    }
                    let Some(r) = input(kind, &p) else { return Ok(()) };
                    usb.latest.insert(if numbered { r.first().copied().unwrap_or(0) } else { 0 }, r.clone());
                    usb.send(vec![r])
                }
                hid::GET_REPLY | hid::SET_REPLY if p.len() >= 6 => {
                    let seq = u32::from_be_bytes(p[..4].try_into().unwrap());
                    let failed = p[4..6] != [0, 0];
                    match usb.asked.remove(&seq) {
                        Some(Some(wanted)) => {
                            let r = feature_from_relay(kind, p[6..].to_vec());
                            usb.give(seq, wanted, (!failed).then_some(&r))
                        }
                        Some(None) => usb.reply(RET_SUBMIT, seq, if failed { EPIPE } else { 0 }, 0, &[]),
                        // The driver gave up on it.
                        None => Ok(()),
                    }
                }
                _ => Err(io::ErrorKind::InvalidData.into()),
            }
        };
        while one().is_ok() {}
        let _ = to_driver.lock().unwrap().stream.shutdown(Shutdown::Both);
        let _ = relay2.shutdown(Shutdown::Both);
    });

    if let Kind::Xbox(_) = kind {
        let usb = Arc::downgrade(&usb);
        thread::spawn(move || {
            // Ends with the connection.
            while let Some(usb) = usb.upgrade() {
                let mut usb = usb.lock().unwrap();
                let reports = usb.xbox.as_mut().map(|x| x.gip.tick()).unwrap_or_default();
                if usb.send(reports).is_err() {
                    break;
                }
                drop(usb);
                thread::sleep(Duration::from_millis(100));
            }
        });
    }

    crate::net::hurry();
    let mut output = Output { kind, sequence: 0 };
    let mut one = || -> io::Result<()> {
        let mut h = [0u8; 48];
        from_driver.read_exact(&mut h)?;
        let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
        let (command, seq, to_host, endpoint, length) = (word(0), word(1), word(3) == 1, word(4), word(6) as usize);
        if command == 2 {
            let target = word(5);
            let mut usb = usb.lock().unwrap();
            let before = usb.waiting.len();
            usb.waiting.retain(|w| *w != target);
            let was = usb.waiting.len() < before || usb.asked.remove(&target).is_some();
            return usb.reply(RET_UNLINK, seq, if was { ECONNRESET } else { 0 }, 0, &[]);
        }
        if command != 1 || length > 1 << 16 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = vec![0; if to_host { 0 } else { length }];
        from_driver.read_exact(&mut data)?;
        let mut usb = usb.lock().unwrap();
        if endpoint != 0 {
            if to_host {
                usb.waiting.push_back(seq);
                return usb.deliver();
            }
            usb.reply(RET_SUBMIT, seq, 0, length, &[])?;
            let report = if let Some(x) = &mut usb.xbox {
                let (answers, report) = x.output(&data);
                usb.send(answers)?;
                report
            } else {
                output.report(&data)
            };
            drop(usb);
            return match report {
                Some(r) => hid::send(&mut to_relay, hid::OUTPUT, &[&[UHID_OUTPUT], &r[..]].concat()),
                None => Ok(()),
            };
        }
        let setup = &h[40..48];
        let wanted = usize::from(u16::from_le_bytes([setup[6], setup[7]])).min(length);
        let (id, about) = (setup[2], setup[3]);
        match (setup[0], setup[1], about) {
            // Get descriptor.
            (0x80 | 0x81, 6, _) => usb.give(seq, wanted, device.descriptor(about, id).as_deref()),
            (0xc0 | 0xc1, XGIP_REQUEST, _) if matches!(kind, Kind::Xbox(_)) => {
                let d = (setup[4] == 4).then(xgip);
                usb.give(seq, wanted, d.as_deref())
            }
            // Get report: input, feature, output.
            (0xa1, 1, 1) => {
                let r = usb.latest.get(&id).cloned();
                usb.give(seq, wanted, r.as_deref())
            }
            (0xa1, 1, 3) => match device.feature(id) {
                Feature::Relay(theirs) => {
                    usb.asked.insert(seq, Some(wanted));
                    drop(usb);
                    hid::send(&mut to_relay, hid::GET, &[&seq.to_be_bytes()[..], &[theirs, UHID_FEATURE]].concat())
                }
                Feature::Here(r) => usb.give(seq, wanted, Some(&r)),
                Feature::None => usb.give(seq, 0, None),
            },
            (0xa1, 1, _) => usb.give(seq, 0, None),
            // Set report: output, feature.
            (0x21, 9, 2) => {
                usb.reply(RET_SUBMIT, seq, 0, length, &[])?;
                drop(usb);
                match output.report(&data) {
                    Some(r) => hid::send(&mut to_relay, hid::OUTPUT, &[&[UHID_OUTPUT], &r[..]].concat()),
                    None => Ok(()),
                }
            }
            (0x21, 9, 3) if matches!(kind, Kind::Other | Kind::DualSense { .. }) => {
                if kind != Kind::Other {
                    sign(SET_FEATURE_SEED, &mut data);
                } else if !numbered {
                    data.insert(0, 0);
                }
                usb.asked.insert(seq, None);
                drop(usb);
                hid::send(&mut to_relay, hid::SET, &[&seq.to_be_bytes()[..], &[id, UHID_FEATURE], &data].concat())
            }
            (0x21, 9, _) => usb.give(seq, 0, None),
            // Status, idle rate and the like.
            _ if to_host => usb.give(seq, wanted, Some(&[0, 0])),
            _ => usb.reply(RET_SUBMIT, seq, 0, length, &[]),
        }
    };
    while one().is_ok() {}
    // On Windows this does not wake the thread that waits for the relay; the relay hanging up does.
    let _ = relay.shutdown(Shutdown::Both);
    let _ = usb.lock().unwrap().stream.shutdown(Shutdown::Both);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Descriptors as the controllers send them over Bluetooth; for the Xbox ones only what tells
    /// their layouts apart.
    const SPARSE: &str = "05010905a10185010509190129 0f0a2402c0";
    const COMPACT: &str = "05010905a10185010509190129 0ac0";
    const SERIES: &str = "05010905a10185010509190129 0f050c0ab200c0";

    fn info(vid: u16, pid: u16, descriptor: &str) -> Info {
        Info { name: "A device".into(), uniq: "8c:41:f2:97:4f:28".into(), bus: 5, vid, pid, country: 0, descriptor: descriptor.replace(' ', "") }
    }

    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let b = l.accept().unwrap().0;
        for s in [&a, &b] {
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        (a, b)
    }

    /// A driver and a relay on either side of the device.
    struct Ends {
        driver: TcpStream,
        relay: TcpStream,
        seq: u32,
    }

    impl Ends {
        fn of(info: Info) -> (Self, ExportedDevice) {
            let ((mut driver, usb), (relay, ours)) = (pair(), pair());
            thread::spawn(move || serve("bt-8c41f2974f28", usb, &info, ours.try_clone().unwrap(), ours.try_clone().unwrap(), ours).unwrap());
            let dev = crate::usbip::read_import_reply(&mut driver).unwrap();
            (Self { driver, relay, seq: 0 }, dev)
        }

        fn submit(&mut self, to_host: bool, endpoint: u32, setup: [u8; 8], length: usize, data: &[u8]) -> u32 {
            self.seq += 1;
            let mut m = Vec::new();
            for v in [1, self.seq, 0x10002, u32::from(to_host), endpoint, 0, length as u32, 0, 0, 0] {
                m.extend(v.to_be_bytes());
            }
            m.extend(setup);
            m.extend(data);
            self.driver.write_all(&m).unwrap();
            self.seq
        }

        /// The next answer: command, sequence number, status and data.
        fn answer(&mut self, to_host: bool) -> (u32, u32, i32, Vec<u8>) {
            let mut h = [0; 48];
            self.driver.read_exact(&mut h).unwrap();
            let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
            let mut data = vec![0; if to_host { word(6) as usize } else { 0 }];
            self.driver.read_exact(&mut data).unwrap();
            (word(0), word(1), word(5) as i32, data)
        }

        fn control_in(&mut self, request: [u8; 4], wanted: u16) -> u32 {
            let [n0, n1] = wanted.to_le_bytes();
            self.submit(true, 0, [request[0], request[1], request[2], request[3], 0, 0, n0, n1], wanted.into(), &[])
        }

        fn input(&mut self, report: &[u8]) -> Vec<u8> {
            hid::send(&mut self.relay, hid::INPUT, report).unwrap();
            let seq = self.submit(true, 1, [0; 8], 64, &[]);
            let (command, answered, status, data) = self.answer(true);
            assert_eq!((command, answered, status), (3, seq, 0));
            data
        }

        fn output(&mut self, report: &[u8]) {
            let seq = self.submit(false, 1, [0; 8], report.len(), report);
            assert_eq!(self.answer(false), (3, seq, 0, vec![]));
        }
    }

    #[test]
    fn crc_is_zlibs() {
        assert_eq!(crc32(*b"123456789"), 0xcbf4_3926);
    }

    /// Bytes of each report by (main item, report id), the id included.
    fn sizes(d: &[u8]) -> HashMap<(u8, u8), usize> {
        let (mut at, mut id, mut size, mut count, mut bits) = (0, 0, 0, 0, HashMap::new());
        while at < d.len() {
            let n = [0, 1, 2, 4][usize::from(d[at] & 3)];
            let v = usize::from(d.get(at + 1).copied().unwrap_or(0));
            match d[at] & 0xfc {
                0x84 => id = v as u8,
                0x74 => size = v,
                0x94 => count = v,
                item @ (0x80 | 0x90 | 0xb0) => *bits.entry((item, id)).or_insert(8) += size * count,
                _ => {}
            }
            at += 1 + n;
        }
        bits.into_iter().map(|(k, v)| (k, v / 8)).collect()
    }

    #[test]
    fn a_dualsense_is_one_on_a_cable() {
        let (mut e, dev) = Ends::of(info(0x054c, 0x0ce6, "05010905a101c0"));
        assert_eq!((dev.vid, dev.pid, dev.speed), (0x054c, 0x0ce6, 2));
        // It is woken up first.
        assert_eq!(hid::recv(&mut e.relay).unwrap(), (hid::GET, vec![0xff, 0xff, 0xff, 0xff, 5, 0]));

        e.control_in([0x80, 6, 0, 2], 255);
        let config = e.answer(true).3;
        assert_eq!((config.len(), config[2]), (41, 41));
        e.control_in([0x81, 6, 0, 0x22], 1024);
        let descriptor = e.answer(true).3;
        assert_eq!(u16::from_le_bytes([config[25], config[26]]) as usize, descriptor.len());
        let sizes = sizes(&descriptor);
        assert_eq!([(0x80, 1), (0x90, 2), (0xb0, 5), (0xb0, 9), (0xb0, 0x20)].map(|r| sizes[&r]), [64, 48, 41, 20, 64]);
        e.control_in([0x80, 6, 3, 3], 255);
        assert_eq!(e.answer(true).3[2..], *"8c41f2974f28".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());

        // Sticks and buttons alone, as before it wakes up, are left out.
        hid::send(&mut e.relay, hid::INPUT, &[1; 10]).unwrap();
        let mut full: Vec<u8> = (0..78).collect();
        full[0] = 0x31;
        let got = e.input(&full);
        assert_eq!((got.len(), got[0], &got[1..]), (64, 1, &full[2..65]));

        let mut rumble = vec![0; 48];
        rumble[..5].copy_from_slice(&[2, 3, 0, 25, 50]);
        rumble[47] = 7;
        for sequence in [0, 0x10] {
            e.output(&rumble);
            let (kind, sent) = hid::recv(&mut e.relay).unwrap();
            assert_eq!((kind, sent.len(), &sent[..8]), (hid::OUTPUT, 79, &[1, 0x31, sequence, 0x10, 3, 0, 25, 50][..]));
            assert_eq!(sent[50], 7);
            let crc = crc32([0xa2].into_iter().chain(sent[1..75].iter().copied()));
            assert_eq!(sent[75..], crc.to_le_bytes());
        }

        // A feature report comes from the relay, and one it does not have is a stall.
        let seq = e.control_in([0xa1, 1, 0x20, 3], 64);
        let id = seq.to_be_bytes();
        assert_eq!(hid::recv(&mut e.relay).unwrap(), (hid::GET, [&id[..], &[0x20, 0]].concat()));
        hid::send(&mut e.relay, hid::GET_REPLY, &[&id[..], &[0, 0, 0x20, 1, 2, 3]].concat()).unwrap();
        assert_eq!(e.answer(true), (3, seq, 0, vec![0x20, 1, 2, 3]));
        let seq = e.control_in([0xa1, 1, 0x20, 3], 64);
        hid::recv(&mut e.relay).unwrap();
        hid::send(&mut e.relay, hid::GET_REPLY, &[&seq.to_be_bytes()[..], &[0, 5]].concat()).unwrap();
        assert_eq!(e.answer(true), (3, seq, EPIPE, vec![]));
    }

    #[test]
    fn a_dualshock_4_is_one_on_a_cable() {
        let (mut e, _) = Ends::of(info(0x054c, 0x09cc, "05010905a101c0"));
        hid::recv(&mut e.relay).unwrap();
        e.control_in([0x81, 6, 0, 0x22], 1024);
        let sizes = sizes(&e.answer(true).3);
        assert_eq!([(0x80, 1), (0x90, 5), (0xb0, 2), (0xb0, 0x12), (0xb0, 0xa3)].map(|r| sizes[&r]), [64, 32, 37, 16, 49]);

        let mut full: Vec<u8> = (0..78).collect();
        full[0] = 0x11;
        full[35] = 4;
        let got = e.input(&full);
        assert_eq!((got.len(), got[0], &got[1..33], got[33]), (64, 1, &full[3..35], 3));
        assert_eq!((&got[34..61], &got[61..]), (&full[36..63], &[0; 3][..]));

        e.output(&[5, 7, 4, 0, 10, 20, 1, 2, 3]);
        let sent = hid::recv(&mut e.relay).unwrap().1;
        assert_eq!((sent.len(), &sent[1..13]), (79, &[0x11, 0xc4, 0, 7, 4, 0, 10, 20, 1, 2, 3, 0][..]));

        // Its calibration has another number and order over Bluetooth.
        let seq = e.control_in([0xa1, 1, 2, 3], 37);
        assert_eq!(hid::recv(&mut e.relay).unwrap().1[4..], [5, 0]);
        let theirs: Vec<u8> = [5].into_iter().chain(1..41).collect();
        hid::send(&mut e.relay, hid::GET_REPLY, &[&seq.to_be_bytes()[..], &[0, 0], &theirs].concat()).unwrap();
        let got = e.answer(true).3;
        assert_eq!((got.len(), &got[..21]), (37, &[2, 1, 2, 3, 4, 5, 6, 7, 8, 13, 14, 9, 10, 15, 16, 11, 12, 17, 18, 19, 20][..]));
        // Its address is known here.
        e.control_in([0xa1, 1, 0x12, 3], 16);
        assert_eq!(e.answer(true).3[..7], [0x12, 0x28, 0x4f, 0x97, 0xf2, 0x41, 0x8c]);
    }

    #[test]
    fn an_xbox_controller_is_one_on_a_cable() {
        for (descriptor, buttons, pid) in [(SPARSE, [0x08, 0x09, 0], 0x02ea), (COMPACT, [0x84, 0x00, 0], 0x02ea), (SERIES, [0x08, 0x08, 1], 0x0b12)] {
            let (mut e, dev) = Ends::of(info(0x045e, 0x0b13, descriptor));
            assert_eq!((dev.vid, dev.pid, dev.class, dev.subclass), (0x045e, pid, 0xff, 0x47));
            e.control_in([0xc0, XGIP_REQUEST, 0, 0], 40);
            assert_eq!(e.answer(true).2, EPIPE);
            e.submit(true, 0, [0xc0, XGIP_REQUEST, 0, 0, 4, 0, 40, 0], 40, &[]);
            assert_eq!(e.answer(true).3[18..24], *b"XGIP10");

            let hello = e.submit(true, 1, [0; 8], 64, &[]);
            let (_, seq, _, got) = e.answer(true);
            assert_eq!((seq, got[0]), (hello, 2));
            e.output(&[5, 0x20, 1, 1, 0]);
            for first in [3, 0x20] {
                e.submit(true, 1, [0; 8], 64, &[]);
                assert_eq!(e.answer(true).3[0], first);
            }

            // X and Menu held (or the same bits in the other layout), D-pad down and right, the
            // left stick up, the right one right, the right trigger pulled.
            let mut r = vec![0; 17];
            r[0] = 1;
            r[1..9].copy_from_slice(&[0, 0x80, 0, 0, 0xff, 0xff, 0, 0x80]);
            r[11..14].copy_from_slice(&[0xff, 3, 4]);
            r[14..17].copy_from_slice(&buttons);
            let got = e.input(&r);
            assert_eq!((got.len(), &got[4..10]), (36, &[0x44, 0b1010, 0, 0, 0xff, 3][..]), "{descriptor}");
            let sticks: Vec<i16> = got[10..18].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            assert_eq!((sticks, got[18]), (vec![0, 32767, 32767, -1], u8::from(pid == 0x0b12)));
            // The Xbox button in a report of its own leaves the rest held.
            assert_eq!(e.input(&[2, 1])[3..], [2, 1, 0x5b]);

            // The motors in the triggers too, and only once.
            let long = [9, 0, 1, 9, 0, 15, 10, 20, 30, 40, 255, 0, 235];
            e.output(&long);
            e.output(&long);
            e.output(&[9, 0, 2, 9, 0, 15, 0, 0, 0, 0, 255, 0, 235]);
            let sent = [0; 2].map(|_| hid::recv(&mut e.relay).unwrap().1);
            assert_eq!(sent, [[1, 3, 15, 10, 20, 30, 40, 255, 0, 235], [1, 3, 15, 0, 0, 0, 0, 255, 0, 235]]);
        }
    }

    #[test]
    fn other_devices_stay_as_they_are() {
        // A boot keyboard without report numbers.
        let descriptor = "05010906a1017501950881 02950891 02c0";
        let (mut e, dev) = Ends::of(info(0x046d, 0xb342, descriptor));
        assert_eq!((dev.vid, dev.pid, dev.class), (0x046d, 0xb342, 0));
        e.control_in([0x81, 6, 0, 0x22], 1024);
        assert_eq!(hex::encode(e.answer(true).3), descriptor.replace(' ', ""));
        assert_eq!(e.input(&[0, 0, 4, 0, 0, 0, 0, 0]), [0, 0, 4, 0, 0, 0, 0, 0]);
        e.control_in([0xa1, 1, 0, 1], 8);
        assert_eq!(e.answer(true).3, [0, 0, 4, 0, 0, 0, 0, 0]);
        // Its lights, set as Windows does without an output endpoint.
        let seq = e.submit(false, 0, [0x21, 9, 0, 2, 0, 0, 1, 0], 1, &[2]);
        assert_eq!(e.answer(false), (3, seq, 0, vec![]));
        assert_eq!(hid::recv(&mut e.relay).unwrap(), (hid::OUTPUT, vec![1, 2]));
        // A request taken back.
        let waiting = e.submit(true, 1, [0; 8], 8, &[]);
        let mut unlink = [0; 48];
        for (i, v) in [2, 99, 0, 0, 0, waiting].into_iter().enumerate() {
            unlink[4 * i..4 * i + 4].copy_from_slice(&u32::to_be_bytes(v));
        }
        e.driver.write_all(&unlink).unwrap();
        assert_eq!(e.answer(false), (4, 99, ECONNRESET, vec![]));
        // When the device leaves the relay, it leaves the host.
        e.relay.shutdown(Shutdown::Both).unwrap();
        assert_eq!(e.driver.read(&mut [0]).unwrap(), 0);
    }
}
