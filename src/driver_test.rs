//! The whole way of a device on Windows, through the real usbip-win2 driver: a made-up USB device
//! behind a stand-in for usbipd-win, lent by a relay and plugged in by a host, both real, and used
//! through Windows' own HID driver. It needs the driver installed and administrator rights, so
//! `cargo test` skips it; .github/workflows/driver.yml runs it.

use crate::{
    auth, hid, proto,
    relay::Relay,
    state::{self, PairedHost, PairedRelay, RelayState},
    tls,
    usbip::{self, ExportedDevice},
    usbipd, vhci,
    winhid::Place,
};
use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// pid.codes' ids for tests.
const VID: u16 = 0x1209;
const PID: u16 = 0x0001;
const BUSID: &str = "1-2";
const REPORT: usize = 16;
/// Where the made-up drive is.
const DRIVE: &str = "1-10";

/// Made-up devices of real makers, for what `winhid` finds out about them.
struct Fake {
    busid: &'static str,
    vid: u16,
    pid: u16,
    /// Empty for an Xbox controller, which is no HID device.
    report_descriptor: Vec<u8>,
    /// What it sends next: for something written to it, or on its own.
    says: fn(Option<&[u8]>) -> Option<Vec<u8>>,
}

/// Everything written to them, by vendor.
static WRITTEN: Mutex<Vec<(u16, Vec<u8>)>> = Mutex::new(Vec::new());

fn fakes() -> Vec<Fake> {
    // The start of a DualSense's own descriptor: six axes, a counter, a hat and 15 buttons in input
    // report 1, which 53 more bytes fill up; and output report 2.
    let pad = vec![
        0x05, 0x01, 0x09, 0x05, 0xa1, 0x01, 0x85, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x32, 0x09, 0x35, 0x09, 0x33, 0x09, 0x34, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95,
        0x06, 0x81, 0x02, 0x06, 0x00, 0xff, 0x09, 0x20, 0x95, 0x01, 0x81, 0x02, 0x05, 0x01, 0x09, 0x39, 0x15, 0x00, 0x25, 0x07, 0x35, 0x00, 0x46, 0x3b, 0x01, 0x65, 0x14, 0x75,
        0x04, 0x95, 0x01, 0x81, 0x42, 0x65, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x0f, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x0f, 0x81, 0x02, 0x06, 0x00, 0xff, 0x09, 0x21,
        0x95, 0x0d, 0x81, 0x02, 0x09, 0x22, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x34, 0x81, 0x02, 0x85, 0x02, 0x09, 0x23, 0x95, 0x2f, 0x91, 0x02, 0xc0,
    ];
    // HID++: report 0x11, 19 bytes each way, in Logitech's own collection.
    let hidpp = vec![0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x11, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 19, 0x09, 0x02, 0x81, 0x00, 0x09, 0x02, 0x91, 0x00, 0xc0];
    // A joystick with one 16-bit axis.
    let axis = [0x05, 0x01, 0x09, 0x04, 0xa1, 0x01, 0x85, 0x01, 0x09, 0x30, 0x15, 0x00, 0x27, 0xff, 0xff, 0x00, 0x00, 0x75, 0x10, 0x95, 0x01, 0x81, 0x02];
    // The same, and an effect report (Set Constant Force) from the USB standard for force feedback.
    let standard = [&axis[..], &[0x05, 0x0f, 0x09, 0x73, 0xa1, 0x02, 0x85, 0x05, 0x09, 0x70, 0x16, 0x00, 0x80, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x01, 0x91, 0x02, 0xc0, 0xc0]].concat();
    let quiet = |_: Option<&[u8]>| None;
    vec![
        Fake { busid: BUSID, vid: VID, pid: PID, report_descriptor: REPORT_DESCRIPTOR.to_vec(), says: |written| written.map(<[u8]>::to_vec) },
        Fake {
            busid: "1-3", vid: 0x054c, pid: 0x0ce6, report_descriptor: pad,
            says: |written| written.is_none().then(|| {
                let mut r = vec![0; 64];
                // 45 %, charging. The left stick all the way right, the right one all the way down,
                // L2 pulled, the D-pad left (6) with cross (2nd button) held.
                (r[0], r[53]) = (1, 0x14);
                r[1..9].copy_from_slice(&[255, 128, 128, 255, 200, 0, 0, 0x20 | 6]);
                r
            }),
        },
        Fake {
            busid: "1-4", vid: 0x046d, pid: 0xc539, report_descriptor: hidpp,
            // Device 2 on the receiver has its battery (0x1000) at place 6 among its features.
            says: |written| {
                let q = written?;
                let answer = match (q[1], q[2], q[3] >> 4, &q[4..6]) {
                    (2, 0, 0, [0x10, 0x00]) => [6, 0, 0],
                    (2, 0, 0, _) => [0, 0, 0],
                    (2, 6, 0, _) => [70, 50, 0],
                    _ => return None,
                };
                let mut r = vec![0; 20];
                r[..4].copy_from_slice(&q[..4]);
                r[4..7].copy_from_slice(&answer);
                Some(r)
            },
        },
        Fake { busid: "1-5", vid: 0x046d, pid: 0xc24f, report_descriptor: [&axis[..], &[0xc0]].concat(), says: quiet },
        Fake {
            busid: "1-7", vid: 0x045e, pid: 0x028e, report_descriptor: Vec::new(),
            // X and D-pad right held, the left trigger and the left stick all the way.
            says: |written| written.is_none().then(|| {
                let mut r = vec![0; 20];
                r[..8].copy_from_slice(&[0, 20, 8, 0x40, 255, 0, 0xff, 0x7f]);
                r
            }),
        },
        Fake {
            busid: "1-8", vid: VID, pid: 0x0003,
            report_descriptor: vec![6, 0, 0xff, 9, 1, 0xa1, 1, 0x85, 7, 5, 6, 9, 0x20, 0x15, 0, 0x25, 100, 0x75, 8, 0x95, 1, 0x81, 2, 0xc0],
            says: |_| Some(vec![7, 64]),
        },
        Fake {
            busid: "1-9", vid: 0x057e, pid: 0x2009,
            report_descriptor: [
                &axis[..6], &[0x85, 0x30], &axis[8..], &[0x85, 0x10, 6, 0, 0xff, 9, 1, 0x75, 8, 0x95, 63, 0x91, 2, 0xc0],
            ].concat(),
            says: |w| w.is_none().then(|| vec![0x30, 0, 0x70]),
        },
        Fake { busid: "1-6", vid: 0x346e, pid: 0x0004, report_descriptor: standard, says: quiet },
    ]
}

/// A vendor-defined collection with one input and one output report of `REPORT` bytes, which
/// Windows leaves to whoever opens it.
const REPORT_DESCRIPTOR: [u8; 25] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, REPORT as u8, 0x09, 0x01, 0x81, 0x02, 0x09, 0x01, 0x91, 0x02, 0xc0,
];

fn descriptor(fake: &Fake, kind: u8, index: u8) -> Option<Vec<u8>> {
    let text = |s: &str| {
        let mut d = vec![2 + 2 * s.len() as u8, 3];
        d.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        d
    };
    let hid = [9, 0x21, 0x11, 0x01, 0, 1, 0x22, fake.report_descriptor.len() as u8, 0];
    let [vid, pid] = [fake.vid, fake.pid].map(u16::to_le_bytes);
    if fake.report_descriptor.is_empty() {
        match kind {
            1 => return Some(vec![18, 1, 0x00, 0x02, 0xff, 0xff, 0xff, 8, vid[0], vid[1], pid[0], pid[1], 0x14, 0x01, 1, 2, 0, 1]),
            2 => {
                let mut d = vec![9, 2, 49, 0, 1, 1, 0, 0xa0, 250, 9, 4, 0, 0, 2, 0xff, 0x5d, 0x01, 0];
                d.extend([17, 0x21, 0x00, 0x01, 0x01, 0x25, 0x81, 0x14, 0, 0, 0, 0, 0x13, 0x01, 0x08, 0, 0]);
                d.extend([7, 5, 0x81, 3, 32, 0, 4, 7, 5, 0x01, 3, 32, 0, 8]);
                return Some(d);
            }
            0x21 | 0x22 => return None,
            _ => {}
        }
    }
    Some(match (kind, index) {
        (1, _) => vec![18, 1, 0x00, 0x02, 0, 0, 0, 64, vid[0], vid[1], pid[0], pid[1], 0x00, 0x01, 1, 2, 0, 1],
        (2, _) => {
            let mut d = vec![9, 2, 41, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 3, 0, 0, 0];
            d.extend(hid);
            d.extend([7, 5, 0x81, 3, 64, 0, 1, 7, 5, 0x02, 3, 64, 0, 1]);
            d
        }
        (3, 0) => vec![4, 3, 0x09, 0x04],
        (3, 1) => text("Plugover"),
        (3, 2) => text("Test device"),
        (0x21, _) => hid.to_vec(),
        (0x22, _) => fake.report_descriptor.clone(),
        _ => return None,
    })
}

/// Serves the made-up devices over USB/IP, as usbipd-win would.
fn serve(mut s: TcpStream) -> std::io::Result<()> {
    s.set_nodelay(true)?;
    let busid = usbip::read_import_request(&mut s)?;
    if busid == DRIVE {
        return drive::serve(s);
    }
    let fake = fakes().into_iter().find(|f| f.busid == busid).ok_or(std::io::ErrorKind::NotFound)?;
    let dev = ExportedDevice {
        path: "test".into(), busid, busnum: 1, devnum: 2, speed: 2, vid: fake.vid, pid: fake.pid, bcd_device: 0x0100,
        class: 0, subclass: 0, protocol: 0, config_value: 1, num_configs: 1, num_interfaces: 1,
    };
    usbip::write_import_reply(&mut s, Some(&dev))?;
    let (mut waiting, mut reports) = (VecDeque::<u32>::new(), VecDeque::<Vec<u8>>::new());
    loop {
        let mut h = [0u8; 48];
        s.read_exact(&mut h)?;
        let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
        let (command, seq, to_host, endpoint, length) = (word(0), word(1), word(3) == 1, word(4), word(6) as usize);
        assert!(command != 1 || word(8) == 0, "no request here is isochronous");
        let answer = |s: &mut TcpStream, command: u32, seq: u32, status: i32, length: usize, data: &[u8]| {
            let mut m = Vec::new();
            for v in [command, seq, 0, 0, 0, status as u32, length as u32, 0, 0, 0, 0, 0] {
                m.extend(v.to_be_bytes());
            }
            m.extend(data);
            s.write_all(&m)
        };
        if command == 2 {
            // Unlink: -ECONNRESET when it was still waiting.
            let target = word(5);
            let was = waiting.len();
            waiting.retain(|w| *w != target);
            answer(&mut s, 4, seq, if waiting.len() < was { -104 } else { 0 }, 0, &[])?;
            continue;
        }
        let mut data = vec![0; if to_host { 0 } else { length }];
        s.read_exact(&mut data)?;
        match endpoint {
            0 => {
                let setup = &h[40..48];
                let wanted = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
                match (to_host, setup[1]) {
                    (true, 6) => match descriptor(&fake, setup[3], setup[2]) {
                        Some(mut d) => {
                            d.truncate(wanted);
                            answer(&mut s, 3, seq, 0, d.len(), &d)?;
                        }
                        // -EPIPE: a stall.
                        None => answer(&mut s, 3, seq, -32, 0, &[])?,
                    },
                    (true, _) => answer(&mut s, 3, seq, 0, wanted.min(2), &[0, 0][..wanted.min(2)])?,
                    (false, _) => answer(&mut s, 3, seq, 0, length, &[])?,
                }
            }
            _ if to_host => waiting.push_back(seq),
            _ => {
                answer(&mut s, 3, seq, 0, length, &[])?;
                WRITTEN.lock().unwrap().push((fake.vid, data.clone()));
                reports.extend((fake.says)(Some(&data)));
            }
        }
        if !waiting.is_empty() && reports.is_empty() && let Some(r) = (fake.says)(None) {
            thread::sleep(Duration::from_millis(4));
            reports.push_back(r);
        }
        while !waiting.is_empty() && !reports.is_empty() {
            let (seq, data) = (waiting.pop_front().unwrap(), reports.pop_front().unwrap());
            answer(&mut s, 3, seq, 0, data.len(), &data)?;
        }
    }
}

fn powershell(script: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The HID device Windows made of it, once it works.
fn hid_instance() -> Option<String> {
    hid_instance_of(VID, PID)
}

fn hid_instance_of(vid: u16, pid: u16) -> Option<String> {
    let id = powershell(&format!("(Get-PnpDevice -PresentOnly -Status OK -ErrorAction SilentlyContinue | Where-Object InstanceId -like 'HID\\VID_{vid:04X}&PID_{pid:04X}*').InstanceId"));
    (!id.is_empty()).then_some(id)
}

fn within<T>(limit: Duration, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            println!("{what}: {:.1} s", start.elapsed().as_secs_f32());
            return v;
        }
        if start.elapsed() > limit {
            println!("{}", powershell("Get-PnpDevice | Where-Object InstanceId -like '*VID_*' | Format-List InstanceId,Status,Problem,ProblemDescription"));
            panic!("{what}: not within {limit:?}");
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// The window's input test.
fn controls_work(found: &[(Fake, vhci::Attachment)]) {
    let (sony, xbox, wheel) = (at(found, "1-3"), at(found, "1-7"), at(found, "1-5"));
    let read = |(a, id): (&vhci::Attachment, (u16, u16)), ready: fn(&crate::api::InputNode) -> bool| {
        within(Duration::from_secs(40), &format!("the controls of {:04x}:{:04x}", id.0, id.1), || a.controls.read(a.port, id).unwrap_or_else(|e| {
            println!("{e:#}");
            Vec::new()
        }).into_iter().next().filter(|n| {
            println!("{n:?}");
            ready(n)
        }))
    };
    let value = |n: &crate::api::InputNode, code| n.axes.iter().find(|a| a.code == code).map(|a| a.value);

    let n = read(sony, |n| !n.pressed.is_empty());
    assert_eq!([0, 1, 2, 3, 4, 5, 16, 17].map(|c| value(&n, c)), [255, 128, 200, 128, 255, 0, -1, 0].map(Some));
    assert_eq!((n.pressed, n.buttons.len()), (vec![0x130], 15));
    let gaps = sony.0.controls.measure(sony.0.port, sony.1, 0).unwrap();
    println!("a report every {:.1} ms", gaps.iter().sum::<f64>() / gaps.len() as f64);
    assert!(gaps.len() > 5);
    // Windows Server has no driver for Xbox controllers, so only the run on Windows 11 asks for them.
    let xbox = std::env::var_os("PLUGOVER_TEST_XBOX").filter(|v| !v.is_empty()).map(|_| xbox);
    if let Some(xbox) = xbox {
        let n = read(xbox, |n| !n.pressed.is_empty());
        assert_eq!([0, 1, 2, 3, 4, 5, 16, 17].map(|c| value(&n, c)), [32767, 0, 255, 0, 0, 0, 1, 0].map(Some));
        assert_eq!(n.pressed, [0x134]);
    }
    let n = read(wheel, |_| true);
    assert_eq!((n.axes[0].code, n.axes[0].min, n.axes[0].max, n.feedback), (0, 0, 65535, None));

    WRITTEN.lock().unwrap().clear();
    let switch = at(found, "1-9");
    assert_eq!(read(switch, |_| true).feedback.as_deref(), Some("rumble"));
    assert!(switch.0.controls.pulse(switch.0.port, switch.1, 0, 16).is_err());
    for (a, id) in [Some(sony), xbox, Some(switch)].into_iter().flatten() {
        a.controls.pulse(a.port, id, 0, 10).unwrap();
    }
    let written = WRITTEN.lock().unwrap().clone();
    let to = |vid| written.iter().filter(|w| w.0 == vid).map(|w| w.1[..6].to_vec()).collect::<Vec<_>>();
    assert_eq!(to(0x057e), [[16, 0, 0, 29, 64, 71], [16, 1, 0, 1, 64, 64]]);
    assert_eq!(to(0x054c), [[2, 3, 0, 25, 25, 0], [2, 3, 0, 0, 0, 0]]);
    if xbox.is_some() {
        assert_eq!(to(0x045e), [[0, 8, 0, 25, 25, 0], [0, 8, 0, 0, 0, 0]]);
    }
}

/// A Linux relay's side of lending Bluetooth controllers: a DualSense at ...01 and an Xbox one at
/// ...02, held as the ones on USB are. `QUIET` stops their reports.
fn lend_bluetooth(mut s: TcpStream, key: &auth::Key) -> anyhow::Result<()> {
    let mut hello = [0; 48];
    s.read_exact(&mut hello)?;
    assert_eq!(hello[..8], [&proto::HELLO[..], proto::HID].concat());
    let ours = auth::Half::new();
    s.write_all(&ours.public)?;
    s.read_exact(&mut [0; auth::TAG_LEN])?;
    let session = ours.meet(hello[16..].try_into()?, key, proto::HID, true).unwrap();
    let (r, mut w) = tls::wrap(s.try_clone()?, s, &session, true);
    let mut r = std::io::BufReader::new(r);
    let asked: serde_json::Value = proto::recv(&mut r)?;
    let sony = asked["busid"] == "bt-000000000001";
    let (vid, pid, descriptor, mut report) = if sony { (0x054c, 0x0ce6, "05010905a101c0", vec![0; 78]) } else { (0x045e, 0x0b13, "05010905a10105091901290f050c0ab200c0", vec![0; 17]) };
    if sony {
        report[0] = 0x31;
        report[2..10].copy_from_slice(&[255, 128, 128, 255, 200, 0, 0, 0x20 | 6]);
        report[54] = 0x14;
    } else {
        report[..].copy_from_slice(&[1, 0xff, 0xff, 0xff, 0x7f, 0, 0x80, 0xff, 0x7f, 0xff, 3, 0, 0, 3, 8, 0, 0]);
    }
    let info = hid::Info { name: "Bluetooth controller".into(), uniq: format!("00:00:00:00:00:0{}", if sony { 1 } else { 2 }), bus: 5, vid, pid, country: 0, descriptor: descriptor.into() };
    hid::send(&mut w, hid::CREATE, &serde_json::to_vec(&info)?)?;
    let w = Arc::new(Mutex::new(w));
    let to_host = w.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(4));
        if !QUIET.load(Ordering::SeqCst) && hid::send(&mut *to_host.lock().unwrap(), hid::INPUT, &report).is_err() {
            return;
        }
    });
    loop {
        match hid::recv(&mut r)? {
            (hid::OUTPUT, p) => WRITTEN.lock().unwrap().push((vid, p[1..].to_vec())),
            (hid::GET, p) => {
                println!("{vid:04x} was asked for feature report {:#04x}", p[4]);
                hid::send(&mut *w.lock().unwrap(), hid::GET_REPLY, &[&p[..4], &[0, 0, p[4], 1, 2, 3]].concat())?;
            }
            (what, p) => println!("{vid:04x} got frame {what}: {p:?}"),
        }
    }
}

fn bluetooth_relay() -> PairedRelay {
    let (l, key) = (TcpListener::bind("127.0.0.1:0").unwrap(), [9; 32]);
    let address = l.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            thread::spawn(move || println!("a Bluetooth lend ends: {:?}", lend_bluetooth(s, &key)));
        }
    });
    PairedRelay { id: "r2".into(), name: "linux".into(), address, named: None, wake: vec![], host_id: hex::encode([1u8; 8]), key: hex::encode(key) }
}

static QUIET: AtomicBool = AtomicBool::new(false);

/// Controllers paired with a Linux relay over Bluetooth.
fn bluetooth_works(root: &Path, relay: &PairedRelay) {
    let limit = Duration::from_secs(40);
    let attach = |busid: &str| {
        let a = vhci::attach(root, relay, busid, None, None).unwrap();
        println!("{busid} at port {}", a.port);
        a
    };
    let held = |a: &vhci::Attachment, id| within(limit, &format!("the controls of {id:04x?} over Bluetooth"), || a.controls.read(a.port, id).unwrap_or_default().into_iter().next().filter(|n| !n.pressed.is_empty()));
    let axes = |n: &crate::api::InputNode| [0, 1, 2, 3, 4, 5, 16, 17].map(|c| n.axes.iter().find(|a| a.code == c).map_or(i32::MIN, |a| a.value));
    let written = |vid| WRITTEN.lock().unwrap().iter().filter(|w| w.0 == vid).map(|w| w.1.clone()).collect::<Vec<_>>();
    WRITTEN.lock().unwrap().clear();

    let (sony, id) = (attach("bt-000000000001"), (0x054c, 0x0ce6));
    let n = held(&sony, id);
    assert_eq!((axes(&n), n.pressed), ([255, 128, 200, 128, 255, 0, -1, 0], vec![0x130]));
    let b = within(limit, "a DualSense's battery over Bluetooth", || sony.watch.get(&Place::Port(sony.port), "054c:0ce6", false).0);
    assert_eq!((b.percent, b.charging), (45, true));
    sony.controls.pulse(sony.port, id, 0, 10).unwrap();
    within(limit, "rumble over Bluetooth", || (written(0x054c).len() == 2).then_some(()));
    let sent = written(0x054c);
    assert_eq!((sent[0].len(), &sent[0][..7], &sent[1][..7]), (78, &[0x31, 0, 0x10, 3, 0, 25, 25][..], &[0x31, 0x10, 0x10, 3, 0, 0, 0][..]));

    let xbox = std::env::var_os("PLUGOVER_TEST_XBOX").filter(|v| !v.is_empty()).map(|_| attach("bt-000000000002"));
    if let Some(xbox) = &xbox {
        let id = (0x045e, 0x0b13);
        let n = held(xbox, id);
        assert_eq!((axes(&n), n.pressed), ([32767, 0, 255, 0, 0, 0, 1, 0], vec![0x134]));
        // Windows itself stops the motors at first.
        let ends = |with: [[u8; 4]; 2]| {
            let expected = with.map(|[a, b, c, d]| vec![3, 15, a, b, c, d, 255, 0, 235]);
            within(limit, "Xbox rumble over Bluetooth", || {
                let sent = written(0x045e);
                println!("{sent:?}");
                sent.ends_with(&expected).then_some(())
            });
        };
        xbox.controls.pulse(xbox.port, id, 0, 10).unwrap();
        ends([[0, 0, 9, 9], [0; 4]]);
        // Only programs that know Xbox One controllers reach the motors in the triggers.
        use windows::Gaming::Input::{Gamepad, GamepadVibration};
        let pad = within(limit, "Windows knows it as a gamepad", || Gamepad::Gamepads().unwrap().into_iter().next());
        pad.SetVibration(GamepadVibration { LeftMotor: 0.1, RightMotor: 0.2, LeftTrigger: 0.3, RightTrigger: 0.4 }).unwrap();
        thread::sleep(Duration::from_millis(200));
        pad.SetVibration(GamepadVibration::default()).unwrap();
        ends([[30, 40, 10, 20], [0; 4]]);
    }

    // Longer than a handshake may take, with nothing sent.
    QUIET.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_secs(8));
    for a in [Some(sony), xbox].into_iter().flatten() {
        assert!(vhci::alive(root, &a), "it went away on its own");
        vhci::detach(root, &a).unwrap();
        within(Duration::from_secs(10), "the connection ends", || (!vhci::alive(root, &a)).then_some(()));
    }
}

fn at<'a>(found: &'a [(Fake, vhci::Attachment)], busid: &str) -> (&'a vhci::Attachment, (u16, u16)) {
    let (f, a) = found.iter().find(|(f, _)| f.busid == busid).unwrap();
    (a, (f.vid, f.pid))
}

/// Has a relay lend the made-up devices. Returns it as paired here, and how often one was lent.
fn lend(root: &Path) -> (PairedRelay, Arc<Mutex<i32>>) {
    fs::create_dir_all(root).unwrap();
    // `usbipd state` says the device is there and already shared, so nothing gets bound.
    let state_file = root.join("state.json");
    let devices: Vec<_> = fakes().iter().map(|f| (f.busid, f.vid, f.pid)).chain([(DRIVE, VID, 0x0004)]).map(|(busid, vid, pid)| serde_json::json!({
        "BusId": busid, "ClientIPAddress": null, "Description": "Test device", "InstanceId": format!("USB\\VID_{:04X}&PID_{:04X}\\1", vid, pid), "PersistedGuid": "x",
    })).collect();
    fs::write(&state_file, serde_json::json!({ "Devices": devices }).to_string()).unwrap();
    let stand_in = root.join("usbipd.cmd");
    fs::write(&stand_in, format!("@type \"{}\"\r\n", state_file.display())).unwrap();
    // SAFETY: this test runs alone, and no other thread runs yet.
    unsafe { std::env::set_var("PLUGOVER_USBIPD", &stand_in) };
    crate::winnet::check_stack();
    let served = Arc::new(Mutex::new(0));
    let (usbipd, count) = (TcpListener::bind(("127.0.0.1", usbipd::PORT)).unwrap(), served.clone());
    thread::spawn(move || {
        for s in usbipd.incoming().flatten() {
            *count.lock().unwrap() += 1;
            thread::spawn(move || serve(s));
        }
    });

    let host = PairedHost { id: hex::encode([1u8; 8]), name: "desktop".into(), key: hex::encode([9u8; 32]), ..Default::default() };
    state::save(&root.join("relay.toml"), &RelayState { id: "r1".into(), hosts: vec![host.clone()], ..Default::default() }).unwrap();
    let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let paired = PairedRelay {
        id: "r1".into(), name: "relay".into(), address: listener.local_addr().unwrap().to_string(), named: None, wake: vec![], host_id: host.id, key: host.key,
    };
    thread::spawn(move || relay.accept(listener));
    (paired, served)
}

#[test]
#[ignore = "needs the usbip-win2 driver and administrator rights"]
fn a_device_works_through_the_real_driver() {
    let root = std::env::temp_dir().join(format!("plugover-driver-{}", std::process::id()));
    let (paired, served) = lend(&root);
    for round in 1..=3 {
        println!("--- round {round}");
        let start = Instant::now();
        let a = vhci::attach(&root, &paired, BUSID, Some(VID), None).unwrap();
        println!("attached to port {} in {:.1} s", a.port, start.elapsed().as_secs_f32());
        let id = within(Duration::from_secs(40), "Windows uses it", hid_instance);
        let path = format!(r"\\?\{}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}", id.replace('\\', "#"));
        hid::check_descriptor(&path);
        let mut device = fs::File::options().read(true).write(true).open(&path).unwrap();
        let mut times = Vec::new();
        for n in 0..200u8 {
            // A report id of 0 goes in front.
            let mut out = [n; REPORT + 1];
            out[0] = 0;
            let sent = Instant::now();
            device.write_all(&out).unwrap();
            let mut back = [0u8; REPORT + 1];
            assert_eq!(device.read(&mut back).unwrap(), REPORT + 1);
            times.push(sent.elapsed());
            assert_eq!(back, out, "what went out comes back");
        }
        times.sort();
        println!("there and back: median {:?}, worst {:?}", times[times.len() / 2], times[times.len() - 1]);
        drop(device);
        assert!(vhci::alive(&root, &a));
        vhci::detach(&root, &a).unwrap();
        within(Duration::from_secs(20), "Windows lets go of it", || hid_instance().is_none().then_some(()));
        within(Duration::from_secs(10), "the connection ends", || (!vhci::alive(&root, &a)).then_some(()));
    }
    assert_eq!(*served.lock().unwrap(), 3);

    // All at once, so each has to be told from the others by its port.
    let found: Vec<_> = fakes().into_iter().skip(1).map(|f| {
        let a = vhci::attach(&root, &paired, f.busid, Some(f.vid), None).unwrap();
        println!("{:04x}:{:04x} at port {}", f.vid, f.pid, a.port);
        (f, a)
    }).collect();
    let ask = |busid: &str| {
        let (f, a) = found.iter().find(|(f, _)| f.busid == busid).unwrap();
        a.watch.get(&Place::Port(a.port), &format!("{:04x}:{:04x}", f.vid, f.pid), matches!(f.busid, "1-5" | "1-6"))
    };
    let limit = Duration::from_secs(60);
    let b = within(limit, "a DualSense's battery", || ask("1-3").0);
    assert_eq!((b.percent, b.charging), (45, true));
    let b = within(limit, "a Logitech device's battery", || ask("1-4").0);
    assert_eq!((b.percent, b.charging), (70, false));
    let b = within(limit, "a standard HID battery", || ask("1-8").0);
    assert_eq!(b.percent, 64);
    let b = within(limit, "a Switch controller battery", || ask("1-9").0);
    assert_eq!((b.percent, b.charging), (75, true));
    let missing = within(limit, "a wheel with no driver", || ask("1-5").1);
    assert_eq!(missing.driver.as_deref(), Some("Logitech G HUB"));
    // The other wheel was read by now too, as Windows had set it up after this one.
    within(limit, "a wheel that follows the standard", || hid_instance_of(0x346e, 0x0004));
    for _ in 0..50 {
        assert!(ask("1-6").1.is_none(), "it follows the standard, so Windows does it");
        thread::sleep(Duration::from_millis(200));
    }
    // By now nobody has touched the wheels for longer than a handshake may take.
    for (f, a) in &found {
        assert!(vhci::alive(&root, a), "{} went away on its own", f.busid);
    }
    controls_work(&found);
    // What a driver from the maker leaves in the registry is enough. It is asked about under a number
    // Windows never saw: DirectInput makes a key for those it did, where nobody may delete anything.
    let key = r"HKLM\SYSTEM\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_046D&PID_C24E\OEMForceFeedback";
    assert!(Command::new("reg").args(["add", key, "/v", "CLSID", "/d", "{00000000-0000-0000-0000-000000000001}", "/f"]).status().unwrap().success());
    let again = crate::winhid::Watch::default();
    let (_, wheel) = found.iter().find(|(f, _)| f.busid == "1-5").unwrap();
    for _ in 0..25 {
        assert!(again.get(&Place::Port(wheel.port), "046d:c24e", true).1.is_none(), "its driver is there now");
        thread::sleep(Duration::from_millis(200));
    }
    let gone = Command::new("reg").args(["delete", key, "/v", "CLSID", "/f"]).output().unwrap();
    assert!(gone.status.success(), "{}", String::from_utf8_lossy(&gone.stderr));
    for (_, a) in &found {
        vhci::detach(&root, a).unwrap();
    }
    bluetooth_works(&root, &bluetooth_relay());
    crate::hostd::Daemon::check_restart(&root, &paired, BUSID);
    let _ = fs::remove_dir_all(root);
}

#[test]
#[ignore = "the automations workflow supplies an empty test VHD"]
fn windows_volumes() {
    use crate::windrive::{inspect, prepare};
    let disk = std::env::var("PLUGOVER_TEST_DISK").unwrap();
    let folder = std::env::var("PLUGOVER_TEST_FOLDER").unwrap();
    let system = std::env::var("PLUGOVER_SYSTEM_DISK").unwrap();
    assert!(inspect(&system).unwrap().iter().any(|v| v.system));
    let volumes = inspect(&disk).unwrap();
    assert_eq!(volumes.len(), 2);
    assert!(volumes.iter().all(|v| !v.system));
    assert!(volumes.iter().any(|v| v.mounts.iter().any(|m| m.trim_end_matches('\\').eq_ignore_ascii_case(&folder))));
    assert!(volumes.iter().any(|v| v.mounts.iter().any(|m| m.starts_with(r"\\?\Volume"))));
    let path = Path::new(&folder).join("open.txt");
    fs::write(&path, "saved").unwrap();
    let open = fs::File::open(&path).unwrap();
    assert_eq!(inspect(&disk).unwrap().len(), 2);
    assert!(prepare(&volumes).is_err());
    drop(open);
    prepare(&volumes).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "saved");
}

/// A USB drive that keeps what is written to it in memory.
mod drive {
    use super::*;

    pub const SECTOR: usize = 512;
    pub const SIZE: usize = 256 << 20;

    /// What the next requests for data get: these bytes of the drive, this answer, and the status of
    /// the command, with how much less there was than asked for.
    enum Next {
        Sectors(std::ops::Range<usize>),
        Answer(Vec<u8>),
        Done { tag: [u8; 4], residue: u32, failed: bool },
    }

    pub fn serve(mut s: TcpStream) -> std::io::Result<()> {
        let dev = ExportedDevice {
            path: "test".into(), busid: DRIVE.into(), busnum: 1, devnum: 3, speed: 3, vid: VID, pid: 0x0004, bcd_device: 0x0100,
            class: 0, subclass: 0, protocol: 0, config_value: 1, num_configs: 1, num_interfaces: 1,
        };
        usbip::write_import_reply(&mut s, Some(&dev))?;
        let mut disk = vec![0u8; SIZE];
        let (mut next, mut waiting) = (VecDeque::<Next>::new(), VecDeque::<(u32, usize)>::new());
        // Where the data that comes next goes, and the command it belongs to.
        let mut writing: Option<(std::ops::Range<usize>, [u8; 4])> = None;
        let mut out = Vec::with_capacity(2 << 20);
        let answer = |out: &mut Vec<u8>, command: u32, seq: u32, status: i32, length: usize, data: &[u8]| {
            for v in [command, seq, 0, 0, 0, status as u32, length as u32, 0, 0, 0, 0, 0] {
                out.extend(v.to_be_bytes());
            }
            out.extend(data);
        };
        loop {
            let mut h = [0u8; 48];
            s.read_exact(&mut h)?;
            let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
            let (command, seq, to_host, endpoint, length) = (word(0), word(1), word(3) == 1, word(4), word(6) as usize);
            assert!(command != 1 || word(8) == 0, "no request here is isochronous");
            out.clear();
            if command == 2 {
                let was = waiting.len();
                waiting.retain(|w| w.0 != word(5));
                answer(&mut out, 4, seq, if waiting.len() < was { -104 } else { 0 }, 0, &[]);
                s.write_all(&out)?;
                continue;
            }
            match (endpoint, to_host) {
                (0, true) => {
                    let setup = &h[40..48];
                    let wanted = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
                    let text = |t: &str| [vec![2 + 2 * t.len() as u8, 3], t.encode_utf16().flat_map(u16::to_le_bytes).collect()].concat();
                    let found = match (setup[1], setup[3], setup[2]) {
                        (6, 1, _) => Some(vec![18, 1, 0, 2, 0, 0, 0, 64, 0x09, 0x12, 4, 0, 0, 1, 1, 2, 3, 1]),
                        (6, 2, _) => Some(vec![9, 2, 32, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 8, 6, 0x50, 0, 7, 5, 0x81, 2, 0, 2, 0, 7, 5, 0x02, 2, 0, 2, 0]),
                        (6, 3, 0) => Some(vec![4, 3, 9, 4]),
                        (6, 3, 3) => Some(text("000000000001")),
                        (6, 3, _) => Some(text("Plugover")),
                        (6, ..) => None,
                        _ => Some(vec![0; wanted.min(2)]),
                    };
                    match found {
                        Some(mut d) => {
                            d.truncate(wanted);
                            answer(&mut out, 3, seq, 0, d.len(), &d);
                        }
                        None => answer(&mut out, 3, seq, -32, 0, &[]),
                    }
                }
                (_, true) => waiting.push_back((seq, length)),
                _ => {
                    if let Some((to, tag)) = &mut writing {
                        let n = length.min(to.len());
                        s.read_exact(&mut disk[to.start..to.start + n])?;
                        to.start += n;
                        if to.start == to.end {
                            next.push_back(Next::Done { tag: *tag, residue: 0, failed: false });
                            writing = None;
                        }
                    } else {
                        let mut c = vec![0; length];
                        s.read_exact(&mut c)?;
                        if endpoint != 0 && c.starts_with(b"USBC") {
                            let (tag, asked) = (c[4..8].try_into().unwrap(), u32::from_le_bytes(c[8..12].try_into().unwrap()));
                            let scsi = &c[15..31];
                            let at = u32::from_be_bytes(scsi[2..6].try_into().unwrap()) as usize * SECTOR;
                            let sectors = at..at + usize::from(u16::from_be_bytes([scsi[7], scsi[8]])) * SECTOR;
                            let data = match scsi[0] {
                                0x28 => Some(Next::Sectors(sectors)),
                                0x2a => {
                                    writing = Some((sectors, tag));
                                    None
                                }
                                0x12 if scsi[1] & 1 == 0 => Some(Next::Answer([&[0, 0, 4, 2, 31, 0, 0, 0][..], b"Plugover", b"Test drive      ", b"1   "].concat())),
                                0x25 => Some(Next::Answer([((SIZE / SECTOR - 1) as u32).to_be_bytes(), (SECTOR as u32).to_be_bytes()].concat())),
                                0x1a => Some(Next::Answer(vec![3, 0, 0, 0])),
                                0x03 => Some(Next::Answer(vec![0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0])),
                                0x00 | 0x1b | 0x1e | 0x2f | 0x35 => Some(Next::Answer(Vec::new())),
                                // Nothing else is known here: as many zeros as asked for, and a failure.
                                _ => {
                                    if asked > 0 && c[12] & 0x80 != 0 {
                                        next.push_back(Next::Answer(vec![0; asked as usize]));
                                    }
                                    next.push_back(Next::Done { tag, residue: asked, failed: true });
                                    None
                                }
                            };
                            if let Some(data) = data {
                                let has = match &data {
                                    Next::Sectors(r) => r.len(),
                                    Next::Answer(a) => a.len().min(asked as usize),
                                    Next::Done { .. } => 0,
                                };
                                if has > 0 {
                                    next.push_back(data);
                                }
                                next.push_back(Next::Done { tag, residue: asked - has as u32, failed: false });
                            }
                        }
                    }
                    answer(&mut out, 3, seq, 0, length, &[]);
                }
            }
            while !waiting.is_empty() && !next.is_empty() {
                let (seq, room) = waiting.pop_front().unwrap();
                match next.pop_front().unwrap() {
                    Next::Sectors(r) => {
                        let n = room.min(r.len());
                        answer(&mut out, 3, seq, 0, n, &disk[r.start..r.start + n]);
                        if n < r.len() {
                            next.push_front(Next::Sectors(r.start + n..r.end));
                        }
                    }
                    Next::Answer(mut a) => {
                        let rest = a.split_off(room.min(a.len()));
                        answer(&mut out, 3, seq, 0, a.len(), &a);
                        if !rest.is_empty() {
                            next.push_front(Next::Answer(rest));
                        }
                    }
                    Next::Done { tag, residue, failed } => {
                        answer(&mut out, 3, seq, 0, 13, &[&b"USBS"[..], &tag, &residue.to_le_bytes(), &[u8::from(failed)]].concat());
                    }
                }
            }
            s.write_all(&out)?;
        }
    }
}

#[test]
#[ignore = "needs the usbip-win2 driver and administrator rights"]
fn a_drive_works_through_the_real_driver() {
    use std::{io::{Seek, SeekFrom}, os::windows::fs::OpenOptionsExt};
    let root = std::env::temp_dir().join(format!("plugover-drive-{}", std::process::id()));
    let (paired, _) = lend(&root);
    let limit = Duration::from_secs(40);
    let a = vhci::attach(&root, &paired, DRIVE, None, Some(crate::catalog::Risk::Storage)).unwrap();
    let number = within(limit, "Windows uses the drive", || {
        let n = powershell("(Get-Disk | Where-Object FriendlyName -like '*Test drive*').Number");
        (!n.is_empty()).then_some(n)
    });
    // Past Windows' cache and straight to the device.
    let mut disk = fs::File::options().read(true).write(true).custom_flags(0x2000_0000 | 0x8000_0000).open(format!(r"\\.\PhysicalDrive{number}")).unwrap();
    // That wants memory that starts where a sector could.
    const BLOCK: usize = 1 << 20;
    let mut memory = vec![0u8; BLOCK + 4096];
    let start = memory.as_ptr().align_offset(4096);
    let block = &mut memory[start..start + BLOCK];
    let fill = |block: &mut [u8], nth: usize| block.as_chunks_mut::<8>().0.iter_mut().enumerate().for_each(|(i, w)| *w = ((nth * BLOCK + i) as u64).to_le_bytes());
    let count = drive::SIZE / BLOCK;
    let began = Instant::now();
    // The first and the last blocks stay empty: Windows looks for partitions there.
    disk.seek(SeekFrom::Start(BLOCK as u64)).unwrap();
    for nth in 1..count - 1 {
        fill(block, nth);
        disk.write_all(block).unwrap();
    }
    let speed = |began: Instant| ((count - 2) * BLOCK) as f64 / 1e6 / began.elapsed().as_secs_f64();
    println!("written at {:.0} MB/s", speed(began));
    let began = Instant::now();
    let mut expected = vec![0; BLOCK];
    disk.seek(SeekFrom::Start(BLOCK as u64)).unwrap();
    for nth in 1..count - 1 {
        disk.read_exact(block).unwrap();
        fill(&mut expected, nth);
        assert!(block == expected, "block {nth} came back different");
    }
    println!("read at {:.0} MB/s", speed(began));
    drop(disk);
    vhci::detach(&root, &a).unwrap();
    within(limit, "the connection ends", || (!vhci::alive(&root, &a)).then_some(()));
    let _ = fs::remove_dir_all(root);
}
