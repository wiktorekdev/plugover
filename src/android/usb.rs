//! What is plugged into this Android device, as Android tells it.

use crate::{
    sysfs::{Interface, UsbDevice, real_serial},
    usbipd::Device,
};
use serde::Deserialize;
use std::sync::Mutex;

/// One device, as Kotlin describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Plugged {
    /// Android's name for it, `/dev/bus/usb/001/002`. The last number is another one each time it is
    /// plugged in.
    pub name: String,
    /// The user lets the app use it.
    pub allowed: bool,
    vid: u16,
    pid: u16,
    class: u8,
    subclass: u8,
    protocol: u8,
    /// bcdDevice, like "1.10".
    version: Option<String>,
    configurations: u8,
    manufacturer: Option<String>,
    product: Option<String>,
    /// Told only once the device is allowed.
    serial: Option<String>,
    /// What Android's own input system takes it for, until a receiver has it.
    input: Option<String>,
    /// Class, subclass and protocol.
    interfaces: Vec<[u8; 3]>,
}

#[derive(Default)]
struct All {
    devices: Vec<(Plugged, Nth)>,
    /// What each model was taken for while Android had it.
    inputs: Vec<(Model, String)>,
    mounted: Vec<Volume>,
}

/// Something with files that can be taken out, and that Android has open.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Volume {
    /// The folder it is mounted as.
    id: String,
    label: String,
}

/// Which of the volumes can be on a USB drive, going by the list of mounts. A memory card has a
/// slot of its own, but Android calls both removable.
fn on_usb(volumes: &[Volume], mounts: &str) -> Vec<String> {
    const MEMORY_CARD: &str = "179";
    let card = |v: &Volume| {
        mounts.lines().any(|l| {
            let mut words = l.split(' ');
            let (from, at) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            at.rsplit('/').next() == Some(&v.id) && from.rsplit(':').next().and_then(|n| n.split_once(',')).is_some_and(|(major, _)| major == MEMORY_CARD)
        })
    };
    volumes.iter().filter(|v| !card(v)).map(|v| v.label.clone()).collect()
}

/// A drive made part of Android's own storage. Android does not say where it is, but only something
/// that is plugged in can be used so.
fn adopted(mounts: &str) -> bool {
    mounts.lines().filter_map(|l| l.split(' ').nth(1)).any(|at| at.starts_with("/mnt/expand/"))
}

type Model = (u16, u16);
/// Which one of its model it is, counted from 1.
type Nth = usize;

/// Android does not tell apps which port something is plugged into. So that what a receiver remembers
/// of a device still fits when it is plugged in again, its place is named after its model: on bus 0,
/// which no computer has, with the bytes of its ids as hub ports, as busids have small numbers.
fn busid((vid, pid): Model, nth: Nth) -> String {
    let ([a, b], [c, d]) = (vid.to_be_bytes(), pid.to_be_bytes());
    format!("0-{a}.{b}.{c}.{d}.{nth}")
}

static ALL: Mutex<All> = Mutex::new(All { devices: Vec::new(), inputs: Vec::new(), mounted: Vec::new() });

impl All {
    fn replace(&mut self, mut devices: Vec<Plugged>, mounted: Vec<Volume>) {
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        let before = std::mem::take(&mut self.devices);
        let known = |d: &Plugged| before.iter().find(|(b, _)| b.name == d.name && b.model() == d.model()).map(|(_, nth)| *nth);
        let mut taken: Vec<(Model, Nth)> = devices.iter().filter_map(|d| Some((d.model(), known(d)?))).collect();
        for d in devices {
            let model = d.model();
            let nth = known(&d).unwrap_or_else(|| {
                let free = (1..).find(|nth| !taken.contains(&(model, *nth))).unwrap_or(1);
                taken.push((model, free));
                free
            });
            if let Some(input) = &d.input {
                self.inputs.retain(|(m, _)| *m != model);
                self.inputs.push((model, input.clone()));
            }
            self.devices.push((d, nth));
        }
        self.mounted = mounted;
    }

    fn list(&self) -> Vec<Device> {
        self.devices
            .iter()
            .map(|(d, nth)| {
                let input = self.inputs.iter().find(|(m, _)| *m == d.model()).map(|(_, i)| i.as_str());
                Device { dev: d.described(*nth, input), attached: false, bound: false, instance_id: d.name.clone() }
            })
            .collect()
    }
}

impl Plugged {
    fn model(&self) -> Model {
        (self.vid, self.pid)
    }

    fn described(&self, nth: Nth, input: Option<&str>) -> UsbDevice {
        let mut numbers = self.name.rsplit('/').map(|n| n.parse().unwrap_or(0));
        let (devnum, busnum) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
        let text = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        // What Android knows from the report descriptor, which apps do not get to see, is said the
        // way the catalog reads it: a descriptor with only a usage.
        let usage = input.and_then(|i| Some([5u8, 1, 9, match i { "gamepad" => 5, "joystick" => 4, "keyboard" => 6, "mouse" => 2, _ => return None }, 0xa1, 1, 0xc0].to_vec()));
        let ethernet = ethernet(self.vid, self.pid);
        UsbDevice {
            busid: busid(self.model(), nth),
            path: String::new(),
            busnum,
            devnum,
            // Asked of the device itself when it is lent.
            speed: 0,
            vid: self.vid,
            pid: self.pid,
            bcd_device: self.version.as_deref().map_or(0, bcd),
            class: self.class,
            subclass: self.subclass,
            protocol: self.protocol,
            config_value: 1,
            num_configs: self.configurations,
            manufacturer: text(&self.manufacturer),
            product: text(&self.product),
            serial: self.serial.as_deref().and_then(real_serial),
            driver: None,
            interfaces: self.interfaces.iter().map(|&[class, subclass, protocol]| Interface { class, subclass, protocol, hid: usage.clone().filter(|_| class == 3), net: ethernet }).collect(),
        }
    }
}

/// "1.10" to 0x0110.
fn bcd(version: &str) -> u16 {
    let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
    let part = |p: &str| u16::from_str_radix(p, 16).ok().filter(|v| *v <= 0xff).unwrap_or(0);
    part(major) << 8 | part(minor)
}

/// Network adapters that only their maker's driver knows as such, by the chips nearly all have. The
/// others say what they are.
fn ethernet(vid: u16, pid: u16) -> bool {
    match vid {
        0x0b95 => true,                                                           // ASIX
        0x0bda => (0x8050..0x8060).contains(&pid) || (0x8150..0x8160).contains(&pid), // Realtek
        0x0424 => matches!(pid >> 8, 0x75 | 0x78 | 0x95 | 0x9e | 0xec),               // Microchip
        _ => false,
    }
}

pub fn replace(devices: Vec<Plugged>, mounted: Vec<Volume>) {
    ALL.lock().unwrap().replace(devices, mounted);
}

pub fn list() -> Vec<Device> {
    ALL.lock().unwrap().list()
}

/// Whether the user lets the app use the device Android calls `name`.
pub fn allowed(name: &str) -> bool {
    ALL.lock().unwrap().devices.iter().any(|(d, _)| d.name == name && d.allowed)
}

/// Android's name for what is at `busid`, when the user has yet to allow it.
pub fn waiting(busid: &str) -> Option<String> {
    ALL.lock().unwrap().devices.iter().find(|(d, nth)| !d.allowed && self::busid(d.model(), *nth) == busid).map(|(d, _)| d.name.clone())
}

/// USB drives Android itself has open now. It does not say which device they are on.
pub fn mounted() -> Vec<String> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut used = on_usb(&ALL.lock().unwrap().mounted, &mounts);
    if adopted(&mounts) {
        used.push("Android's own storage".into());
    }
    used
}

/// Gives back to Android what it did not get back when the app was killed while it lent something.
#[cfg(target_os = "android")]
pub fn recover() {
    let names: Vec<String> = ALL.lock().unwrap().devices.iter().filter(|(d, _)| d.allowed).map(|(d, _)| d.name.clone()).collect();
    for name in names {
        match open(&name) {
            Ok(device) => device.connect_drivers(),
            Err(e) => eprintln!("{name}: {e:#}"),
        }
    }
}

#[cfg(target_os = "android")]
pub fn open(name: &str) -> anyhow::Result<crate::usbfs::Device> {
    Ok(crate::usbfs::Device::new(super::java::open(name)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, Kind, Risk};

    fn plugged(name: &str, vid: u16, pid: u16) -> Plugged {
        Plugged {
            name: format!("/dev/bus/usb/{name}"),
            allowed: true,
            vid,
            pid,
            class: 0,
            subclass: 0,
            protocol: 0,
            version: Some("1.10".into()),
            configurations: 1,
            manufacturer: Some(" ".into()),
            product: Some("Pad ".into()),
            serial: Some("0000".into()),
            input: None,
            interfaces: vec![[3, 0, 0]],
        }
    }

    #[test]
    fn a_device_plugged_in_again_is_where_it_was() {
        let mut all = All::default();
        let at = |all: &All| all.list().into_iter().map(|d| (d.instance_id[13..].to_string(), d.dev.busid)).collect::<Vec<_>>();
        let s = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        all.replace(vec![plugged("001/003", 1, 1), plugged("001/002", 9, 9)], vec![]);
        assert_eq!(at(&all), s(&[("001/002", "0-0.9.0.9.1"), ("001/003", "0-0.1.0.1.1")]));
        all.replace(vec![plugged("001/002", 9, 9)], vec![]);
        // The pad comes back under another number, with a second one like it.
        all.replace(vec![plugged("001/005", 1, 1), plugged("001/006", 1, 1)], vec![]);
        assert_eq!(at(&all), s(&[("001/005", "0-0.1.0.1.1"), ("001/006", "0-0.1.0.1.2")]));
        // The first is pulled out: the second stays what it is.
        all.replace(vec![plugged("001/006", 1, 1)], vec![]);
        assert_eq!(at(&all), s(&[("001/006", "0-0.1.0.1.2")]));
        all.replace(vec![plugged("001/006", 1, 1), plugged("001/007", 1, 1)], vec![]);
        assert_eq!(at(&all), s(&[("001/006", "0-0.1.0.1.2"), ("001/007", "0-0.1.0.1.1")]));
        all.replace(vec![plugged("001/006", 0xffff, 0xffff)], vec![]);
        assert!(all.list().iter().all(|d| crate::proto::valid_busid(&d.dev.busid) && d.dev.busid.len() < 32));
    }

    #[test]
    fn android_says_what_a_pad_is_until_it_is_lent() {
        let mut all = All::default();
        let kind = |all: &All| catalog::identify(&all.list()[0].dev, None).kind;
        all.replace(vec![plugged("001/002", 0xf00d, 1)], vec![]);
        assert_eq!(kind(&all), Kind::Other);
        all.replace(vec![Plugged { input: Some("gamepad".into()), ..plugged("001/002", 0xf00d, 1) }], vec![]);
        assert_eq!(kind(&all), Kind::Gamepad);
        all.replace(vec![plugged("001/002", 0xf00d, 1)], vec![]);
        assert_eq!(kind(&all), Kind::Gamepad, "lent, Android has no input device for it");
        let d = &all.list()[0].dev;
        assert_eq!((d.bcd_device, d.busnum, d.devnum, d.product.as_deref(), &d.manufacturer, &d.serial), (0x0110, 1, 2, Some("Pad"), &None, &None));
    }

    #[test]
    fn a_memory_card_is_not_taken_for_a_usb_drive() {
        let mounts = "tmpfs /storage tmpfs rw 0 0\n/dev/block/vold/public:179,65 /mnt/media_rw/AAAA-0001 vfat rw 0 0\n/dev/block/vold/public:8,1 /mnt/media_rw/BBBB-0002 vfat rw 0 0\n/dev/fuse /storage/AAAA-0001 fuse rw 0 0";
        let v = |id: &str, label: &str| Volume { id: id.into(), label: label.into() };
        assert_eq!(on_usb(&[v("AAAA-0001", "Card"), v("BBBB-0002", "Stick"), v("CCCC-0003", "Unknown")], mounts), ["Stick", "Unknown"]);
        assert!(!adopted(mounts) && adopted("/dev/block/dm-9 /mnt/expand/0f-1 ext4 rw 0 0"));
    }

    #[test]
    fn network_adapters_are_told_by_their_chips() {
        let risk = |vid, pid| catalog::risk(&plugged("001/002", vid, pid).described(1, None));
        assert_eq!(risk(0x0bda, 0x8153), Some(Risk::Network));
        assert_eq!(risk(0x0b95, 0x1790), Some(Risk::Network));
        assert_eq!(risk(0x0bda, 0x2838), None, "a Realtek radio stick");
    }
}
