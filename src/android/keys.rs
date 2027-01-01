//! Keyboards that Android uses itself, wired or over Bluetooth. It hides them from apps, but lets an
//! accessibility service that its user turned on see what is pressed and keep it from everyone else
//! (KeyService.kt). While a receiver has a keyboard, its keys go there; the others, and all keys
//! otherwise, go on to Android untouched. Receivers get it the way they get Bluetooth devices, as a
//! plain keyboard with a report descriptor of its own.

use crate::hid::{self, Info, Paired};
use anyhow::{Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex, mpsc},
    thread,
};

/// One keyboard, as Kotlin describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Keyboard {
    /// Android's number for it until it is unplugged.
    id: i32,
    name: String,
    vid: u16,
    pid: u16,
    /// Stays the same each time it is connected.
    descriptor: String,
}

impl Keyboard {
    /// A place like a Bluetooth device's.
    fn busid(&self) -> String {
        format!("bt-{}", hex::encode(&Sha256::digest(&self.descriptor)[..6]))
    }
}

struct Lent {
    busid: String,
    keys: mpsc::Sender<(u8, bool)>,
    /// What is held down there.
    down: Vec<u8>,
    /// The receiver's connection, closed to take the keyboard back.
    stop: TcpStream,
}

struct Keys {
    /// The user turned the service on.
    on: bool,
    all: Vec<Keyboard>,
    lent: Vec<Lent>,
}

static KEYS: Mutex<Keys> = Mutex::new(Keys { on: false, all: Vec::new(), lent: Vec::new() });

pub fn replace(all: Vec<Keyboard>, on: bool) {
    let mut keys = KEYS.lock().unwrap();
    (keys.all, keys.on) = (all, on);
    for l in &keys.lent {
        if !on || !keys.all.iter().any(|k| k.busid() == l.busid) {
            let _ = l.stop.shutdown(Shutdown::Both);
        }
    }
}

pub fn list() -> Vec<Paired> {
    let mut found: Vec<Paired> = Vec::new();
    for k in &KEYS.lock().unwrap().all {
        let busid = k.busid();
        if found.iter().any(|f| f.busid == busid) {
            continue;
        }
        found.push(Paired {
            info: Info {
                name: k.name.clone(),
                // Written like an address, which is what receivers take it for.
                uniq: busid.as_bytes()[3..].chunks(2).map(|b| String::from_utf8_lossy(b)).collect::<Vec<_>>().join(":"),
                bus: 5,
                vid: k.vid,
                pid: k.pid,
                country: 0,
                descriptor: hex::encode(DESCRIPTOR),
            },
            busid,
            hidraw: Default::default(),
            sysfs: Default::default(),
            #[cfg(windows)]
            windows: Default::default(),
        });
    }
    found
}

/// The keyboard at `busid` can be lent once its user turned the service on.
pub fn waiting(busid: &str) -> bool {
    let keys = KEYS.lock().unwrap();
    !keys.on && keys.all.iter().any(|k| k.busid() == busid)
}

/// A key was pressed or let go; `code` is the kernel's number for it. Whether a receiver gets it, so
/// that Android does not.
pub fn pressed(id: i32, code: i32, down: bool) -> bool {
    let Some(usage) = usize::try_from(code).ok().and_then(usage) else { return false };
    let mut keys = KEYS.lock().unwrap();
    let Some(busid) = keys.all.iter().find(|k| k.id == id).map(Keyboard::busid) else { return false };
    let Some(lent) = keys.lent.iter_mut().find(|l| l.busid == busid) else { return false };
    let held = lent.down.iter().position(|u| *u == usage);
    match (down, held) {
        // Android repeats a held key; the receiver does that by itself.
        (true, Some(_)) => return true,
        (true, None) => lent.down.push(usage),
        (false, Some(at)) => drop(lent.down.swap_remove(at)),
        // Pressed before the receiver had the keyboard, so Android waits for it.
        (false, None) => return false,
    }
    lent.keys.send((usage, down)).is_ok()
}

/// Lends the keyboard to the receiver at the other end of `r` and `w` until either lets go. `stop` is
/// that connection.
pub fn lend(dev: &Paired, mut r: impl Read, mut w: impl Write + Send + 'static, stop: TcpStream) -> Result<()> {
    if waiting(&dev.busid) {
        let why = "it has to be allowed in Plugover there first";
        let _ = hid::refuse(&mut w, why);
        bail!(why);
    }
    let w = Arc::new(Mutex::new(w));
    hid::send(&mut *w.lock().unwrap(), hid::CREATE, &serde_json::to_vec(&dev.info)?)?;
    let (keys, told) = mpsc::channel();
    KEYS.lock().unwrap().lent.push(Lent { busid: dev.busid.clone(), keys, down: Vec::new(), stop: stop.try_clone()? });
    let to_host = w.clone();
    // On a thread of its own: Android waits for the answer about each key.
    let typing = thread::spawn(move || {
        crate::net::hurry();
        let mut report = [0u8; REPORT];
        for (usage, down) in told {
            let (byte, bit) = if usage >= LEFT_CTRL { (0, usage - LEFT_CTRL) } else { (1 + usize::from(usage / 8), usage % 8) };
            if down { report[byte] |= 1 << bit } else { report[byte] &= !(1 << bit) }
            if hid::send(&mut *to_host.lock().unwrap(), hid::INPUT, &report).is_err() {
                let _ = stop.shutdown(Shutdown::Both);
                return;
            }
        }
    });
    let result = loop {
        let answered = match hid::recv(&mut r) {
            Err(_) => break Ok(()),
            // Android has no way to turn the lights of a keyboard on.
            Ok((hid::OUTPUT, _)) => Ok(()),
            Ok((hid::GET, p)) if p.len() >= 6 => hid::send(&mut *w.lock().unwrap(), hid::GET_REPLY, &[&p[..4], &[0, 5]].concat()),
            Ok((hid::SET, p)) if p.len() >= 6 => hid::send(&mut *w.lock().unwrap(), hid::SET_REPLY, &[&p[..4], &[0, 0]].concat()),
            Ok((kind, _)) => break Err(anyhow::anyhow!("the receiver sent a frame this sender does not understand ({kind})")),
        };
        if answered.is_err() {
            break Ok(());
        }
    };
    KEYS.lock().unwrap().lent.retain(|l| l.busid != dev.busid);
    let _ = typing.join();
    result
}

const LEFT_CTRL: u8 = 0xe0;
/// A byte for Ctrl, Shift, Alt and Windows, and a bit for each of the other keys.
const REPORT: usize = 1 + 28;
const DESCRIPTOR: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, // a keyboard
    0x05, 0x07, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, // its keys, one bit each
    0x19, 0xe0, 0x29, 0xe7, 0x95, 0x08, 0x81, 0x02, // Ctrl, Shift, Alt and Windows
    0x19, 0x00, 0x29, 0xdf, 0x95, 0xe0, 0x81, 0x02, // the others
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x95, 0x05, 0x91, 0x02, // its lights
    0x95, 0x03, 0x91, 0x01, 0xc0,
];

/// The USB number of a key from the kernel's, the way back of `hid_keyboard` in Linux'
/// drivers/hid/hid-input.c. Volume keys are left out: they are for the device the sound comes from.
fn usage(code: usize) -> Option<u8> {
    const ESC_TO_F10: [u8; 69] = [
        0x00, 0x29, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x2b, // Esc, 1 to 0, - = Backspace Tab
        0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x28, 0xe0, // Q to P, [ ] Enter, left Ctrl
        0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x35, 0xe1, 0x31, // A to L, ; ' `, left Shift, backslash
        0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xe5, 0x55, 0xe2, 0x2c, 0x39, // Z to /, right Shift, keypad *, left Alt, space, Caps Lock
        0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, // F1 to F10
    ];
    if let Some(usage) = ESC_TO_F10.get(code) {
        return Some(*usage).filter(|u| *u != 0);
    }
    Some(match code {
        69 => 0x53,                          // Num Lock
        70 => 0x47,                          // Scroll Lock
        71..=73 => 0x5f + (code - 71) as u8, // keypad 7 to 9
        74 => 0x56,
        75..=77 => 0x5c + (code - 75) as u8, // keypad 4 to 6
        78 => 0x57,
        79..=81 => 0x59 + (code - 79) as u8, // keypad 1 to 3
        82 => 0x62,
        83 => 0x63,
        85 => 0x94,  // Zenkaku/Hankaku
        86 => 0x64,  // the key beside left Shift in Europe
        87 => 0x44,  // F11
        88 => 0x45,  // F12
        89 => 0x87,  // Ro
        90 => 0x92,  // Katakana
        91 => 0x93,  // Hiragana
        92 => 0x8a,  // Henkan
        93 => 0x88,  // Katakana/Hiragana
        94 => 0x8b,  // Muhenkan
        96 => 0x58,  // keypad Enter
        97 => 0xe4,  // right Ctrl
        98 => 0x54,  // keypad /
        99 => 0x46,  // Print Screen
        100 => 0xe6, // right Alt
        102 => 0x4a, // Home
        103 => 0x52, // up
        104 => 0x4b, // Page Up
        105 => 0x50, // left
        106 => 0x4f, // right
        107 => 0x4d, // End
        108 => 0x51, // down
        109 => 0x4e, // Page Down
        110 => 0x49, // Insert
        111 => 0x4c, // Delete
        117 => 0x67, // keypad =
        119 => 0x48, // Pause
        121 => 0x85, // keypad ,
        122 => 0x90, // Hangul
        123 => 0x91, // Hanja
        124 => 0x89, // Yen
        125 => 0xe3, // left Windows
        126 => 0xe7, // right Windows
        127 => 0x65, // menu
        183..=194 => 0x68 + (code - 183) as u8, // F13 to F24
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog, net, proto};
    use std::collections::HashSet;

    #[test]
    fn a_keyboard_types_on_the_receiver_only_while_it_is_lent() {
        let keyboard = |id, descriptor: &str| Keyboard { id, name: "K380".into(), vid: 0x046d, pid: 0xb342, descriptor: descriptor.into() };
        replace(vec![keyboard(7, "one"), keyboard(8, "one"), keyboard(9, "two")], false);
        let all = list();
        assert_eq!(all.len(), 2, "Android has two input devices for the first one");
        assert!(all.iter().all(|k| proto::valid_busid(&k.busid)) && all[0].info.uniq.len() == 17);
        assert_eq!(catalog::hid_kind(&all[0].descriptor()), Some(catalog::Kind::Keyboard));
        assert!(waiting(&all[0].busid) && !waiting("bt-000000000000"));
        let lent = |dev: &Paired| {
            let (ours, theirs) = net::loopback().unwrap();
            let dev = dev.clone();
            let end = thread::spawn(move || lend(&dev, ours.try_clone().unwrap(), ours.try_clone().unwrap(), ours));
            (theirs, end)
        };
        let (mut host, end) = lent(&all[0]);
        assert_eq!(hid::recv(&mut host).unwrap().0, 8, "the service is off");
        assert!(end.join().unwrap().is_err());

        replace(vec![keyboard(7, "one"), keyboard(8, "one"), keyboard(9, "two")], true);
        assert!(!pressed(7, 30, true), "nobody has it");
        let (mut host, end) = lent(&all[0]);
        let (kind, info) = hid::recv(&mut host).unwrap();
        assert_eq!((kind, serde_json::from_slice::<Info>(&info).unwrap()), (hid::CREATE, all[0].info.clone()));
        while !pressed(7, 42, true) {
            thread::yield_now();
        }
        assert!(!pressed(7, 30, false), "Android saw it go down");
        assert!(pressed(8, 30, true) && pressed(7, 30, true), "held, so it repeats");
        assert!(pressed(7, 30, false) && pressed(7, 42, false));
        assert!(!pressed(9, 30, true) && !pressed(7, 115, true) && !pressed(7, 0, true) && !pressed(7, -1, true));
        let held: Vec<(u8, u8)> = (0..4).map(|_| hid::recv(&mut host).unwrap().1).map(|r| {
            assert_eq!(r.len(), REPORT);
            (r[0], r[1])
        }).collect();
        // Left Shift is the second of its byte, and A has number 4.
        assert_eq!(held, [(2, 0), (2, 1 << 4), (2, 0), (0, 0)]);
        // What Windows asks of a new keyboard.
        hid::send(&mut host, hid::GET, &[1, 2, 3, 4, 0, 2]).unwrap();
        assert_eq!(hid::recv(&mut host).unwrap(), (hid::GET_REPLY, vec![1, 2, 3, 4, 0, 5]));
        hid::send(&mut host, hid::OUTPUT, &[1, 2]).unwrap();
        hid::send(&mut host, hid::SET, &[1, 2, 3, 4, 0, 1, 2]).unwrap();
        assert_eq!(hid::recv(&mut host).unwrap(), (hid::SET_REPLY, vec![1, 2, 3, 4, 0, 0]));
        replace(vec![keyboard(9, "two")], true);
        assert!(hid::recv(&mut host).is_err(), "it was switched off");
        end.join().unwrap().unwrap();
        assert!(KEYS.lock().unwrap().lent.is_empty());
    }

    #[test]
    fn every_key_has_a_number_of_its_own() {
        let all: Vec<u8> = (0..1000).filter_map(usage).collect();
        assert_eq!(all.len(), all.iter().collect::<HashSet<_>>().len());
        assert!(all.iter().all(|u| *u < 0xa5 || (LEFT_CTRL..=0xe7).contains(u)));
        for letter in 0x04..=0x31 {
            assert!(all.contains(&letter), "{letter:#x}");
        }
        assert_eq!([28, 57, 125, 183, 194].map(usage), [0x28, 0x2c, 0xe3, 0x68, 0x73].map(Some));
    }
}
