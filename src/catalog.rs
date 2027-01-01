//! Turns `046d:c24f` into "Logitech G29 Driving Force, steering wheel": our own catalog first,
//! then the system USB database, then what the device says about itself.

use crate::sysfs::UsbDevice;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, sync::LazyLock};

/// Declaration order is priority order when a device looks like several things.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Wheel,
    Pedals,
    Shifter,
    Joystick,
    Gamepad,
    Keyboard,
    Mouse,
    Audio,
    Camera,
    Bluetooth,
    Other,
}

/// A kind from a newer relay reads as Other instead of breaking the whole snapshot. The names are
/// the lowercase ones clap and serde both use.
impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(<Kind as clap::ValueEnum>::from_str(&String::deserialize(d)?, false).unwrap_or(Kind::Other))
    }
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Wheel => "Steering wheel",
            Kind::Pedals => "Pedals",
            Kind::Shifter => "Shifter",
            Kind::Joystick => "Flight stick",
            Kind::Gamepad => "Controller",
            Kind::Keyboard => "Keyboard",
            Kind::Mouse => "Mouse",
            Kind::Audio => "Audio device",
            Kind::Camera => "Camera",
            Kind::Bluetooth => "Bluetooth adapter",
            Kind::Other => "USB device",
        }
    }

    fn is_game(self) -> bool {
        self <= Kind::Gamepad
    }
}

/// Where the name came from, so the UI can say how sure it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Catalog,
    UsbIds,
    Device,
    Unknown,
    /// Set with `plugover rename`.
    User,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    /// What the UI shows: "Logitech G29 Driving Force", without repeating the maker.
    pub title: String,
    pub name: String,
    pub maker: String,
    pub kind: Kind,
    pub source: Source,
    /// Why it cannot be connected: it never leaves the relay, or the relay does not share it.
    pub blocked: Option<String>,
}

/// Devices a relay shares only once someone there turned them on, as losing the connection to one
/// can cost more than a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Storage,
    Network,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Storage => "storage device",
            Risk::Network => "network adapter",
        }
    }
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    maker: String,
    kind: Kind,
}

#[derive(Deserialize)]
struct CatalogFile {
    device: Vec<Entry>,
}

static CATALOG: LazyLock<HashMap<(u16, u16), Entry>> = LazyLock::new(|| {
    let file: CatalogFile = toml::from_str(include_str!("../data/catalog.toml")).expect("data/catalog.toml is valid");
    file.device
        .into_iter()
        .map(|e| {
            let (v, p) = e.id.split_once(':').expect("catalog ids look like 046d:c24f");
            let id = (u16::from_str_radix(v, 16).unwrap(), u16::from_str_radix(p, 16).unwrap());
            (id, e)
        })
        .collect()
});

/// Whose labels a pad's buttons carry: A B X Y, the PlayStation shapes, or Nintendo's B A Y X.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PadFamily {
    Xbox,
    Playstation,
    Nintendo,
}

/// What SDL knows of a device: its kind, whose button labels a pad has, and a name.
#[derive(Default)]
struct SdlDevice {
    kind: Option<Kind>,
    family: Option<PadFamily>,
    name: Option<&'static str>,
}

type Sdl = HashMap<(u16, u16), SdlDevice>;

/// The pads, wheels and joysticks SDL knows; see scripts/sdl-devices.py.
static SDL: LazyLock<Sdl> = LazyLock::new(|| {
    let id = |s: &str| u16::from_str_radix(s, 16).unwrap();
    include_str!("../data/sdl-devices.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let [ids, kind, family, name] = l.splitn(4, '\t').collect::<Vec<_>>()[..] else { panic!("4 tab-separated columns: {l}") };
            let (v, p) = ids.split_once(':').expect("ids look like 054c:09cc");
            let kind = match kind {
                "wheel" => Some(Kind::Wheel),
                "joystick" => Some(Kind::Joystick),
                "gamepad" => Some(Kind::Gamepad),
                _ => None,
            };
            let family = match family {
                "xbox" => Some(PadFamily::Xbox),
                "playstation" => Some(PadFamily::Playstation),
                "nintendo" => Some(PadFamily::Nintendo),
                _ => None,
            };
            ((id(v), id(p)), SdlDevice { kind, family, name: (name != "-").then_some(name) })
        })
        .collect()
});

fn sdl(id: &str) -> Option<&'static SdlDevice> {
    let (v, p) = id.split_once(':')?;
    SDL.get(&(u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?))
}

/// Whose button labels the pad with this vendor:product id has, when SDL knows it.
pub fn pad_family(id: &str) -> Option<PadFamily> {
    sdl(id)?.family
}

/// Whether SDL names this as a pad for the PS5, such as the DualSense.
#[cfg(any(feature = "window", test))]
pub fn is_ps5_pad(id: &str) -> bool {
    sdl(id).and_then(|d| d.name).is_some_and(|n| n.contains("PS5"))
}

/// The usb.ids database that usbutils/hwdata install.
pub struct UsbIds(String);

impl UsbIds {
    pub fn load() -> Option<Self> {
        ["/usr/share/hwdata/usb.ids", "/usr/share/misc/usb.ids", "/var/lib/usbutils/usb.ids"]
            .iter()
            .find_map(|p| fs::read_to_string(p).ok())
            .map(Self)
    }

    /// (vendor, product) names.
    pub fn lookup(&self, vid: u16, pid: u16) -> (Option<&str>, Option<&str>) {
        let (v, p) = (format!("{vid:04x}  "), format!("{pid:04x}  "));
        let mut vendor = None;
        for line in self.0.lines() {
            if line.starts_with('#') || line.is_empty() || line.starts_with("\t\t") {
                continue;
            }
            match (vendor, line.strip_prefix('\t')) {
                (None, None) => vendor = line.strip_prefix(&v),
                (None, Some(_)) => {}
                (Some(_), Some(rest)) => {
                    if let Some(name) = rest.strip_prefix(&p) {
                        return (vendor, Some(name));
                    }
                }
                (Some(_), None) => break,
            }
        }
        (vendor, None)
    }
}

/// "Logitech, Inc." reads better as "Logitech", and "Nintendo Co., Ltd" as "Nintendo".
fn tidy_vendor(v: &str) -> String {
    const FORMS: [&str; 10] = ["Inc.", "Inc", "Ltd.", "Ltd", "Co.", "Corp.", "Corporation", "LLC", "GmbH", "USA"];
    let mut v = v.trim();
    while let Some(rest) = FORMS.iter().find_map(|f| v.strip_suffix(f)?.strip_suffix([' ', ','])) {
        v = rest.trim_end_matches([' ', ',']);
    }
    v.to_string()
}

pub fn risk(dev: &UsbDevice) -> Option<Risk> {
    if dev.class == 0x08 || dev.interfaces.iter().any(|i| i.class == 0x08) {
        Some(Risk::Storage)
    } else if dev.interfaces.iter().any(|i| i.net || (i.class == 0x02 && matches!(i.subclass, 0x06 | 0x0c | 0x0d | 0x0e))) {
        Some(Risk::Network)
    } else {
        None
    }
}

/// Why a device can never be lent, whatever the relay is told.
pub fn blocked_reason(dev: &UsbDevice) -> Option<&'static str> {
    if dev.class == 0x09 {
        return Some("USB hub");
    }
    // Borrowed from another relay, on a computer that is a host too: usbip-host cannot lend it on.
    // On Windows it is at the made-up controller of usbip-win2.
    if dev.path.contains("/vhci_hcd.") || dev.path.starts_with("ROOT\\USB\\") {
        return Some("plugged in from another sender");
    }
    None
}

pub fn identify(dev: &UsbDevice, ids: Option<&UsbIds>) -> Identity {
    let blocked = blocked_reason(dev);
    if let Some(e) = CATALOG.get(&(dev.vid, dev.pid)) {
        return Identity::new(e.name.clone(), e.maker.clone(), e.kind, Source::Catalog, blocked);
    }
    let (vendor, product) = ids.map(|i| i.lookup(dev.vid, dev.pid)).unwrap_or_default();
    let sdl = SDL.get(&(dev.vid, dev.pid));
    // SDL_GameControllerDB names controllers usb.ids does not know, better than they name themselves
    // ("Wireless Controller"). Its own names count as the catalog's.
    let (name, source) = match (product, sdl.and_then(|s| s.name), &dev.product) {
        (Some(p), _, _) => (p.to_string(), Source::UsbIds),
        (None, Some(n), _) => (n.to_string(), Source::Catalog),
        (None, None, Some(p)) => (p.clone(), Source::Device),
        (None, None, None) => (Kind::Other.label().to_string(), Source::Unknown),
    };
    let maker = vendor
        .map(tidy_vendor)
        .or_else(|| dev.manufacturer.clone())
        .unwrap_or_else(|| "Unknown maker".into());
    let mut kind = classify(dev, &name);
    // SDL's lists beat guessing, but a wheel's own descriptor still beats SDL calling it a pad.
    if let Some(k) = sdl.and_then(|s| s.kind) {
        kind = if kind.is_game() { kind.min(k) } else { k };
    }
    Identity::new(name, maker, kind, source, blocked)
}

/// The catalog's title for a vendor:product id, for a device that is not plugged in.
pub fn catalog_title(id: &str) -> Option<String> {
    let e = entry(id)?;
    Some(Identity::new(e.name.clone(), e.maker.clone(), e.kind, Source::Catalog, None).title)
}

/// The catalog's kind for such a device.
pub fn catalog_kind(id: &str) -> Option<Kind> {
    entry(id).map(|e| e.kind)
}

fn entry(id: &str) -> Option<&'static Entry> {
    let (v, p) = id.split_once(':')?;
    CATALOG.get(&(u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?))
}

impl Identity {
    /// Applies what the user set with `plugover rename`; their name is shown as is.
    pub fn relabel(&mut self, name: Option<&str>, kind: Option<Kind>) {
        if let Some(name) = name {
            (self.title, self.name) = (name.to_string(), name.to_string());
        }
        if let Some(kind) = kind {
            self.kind = kind;
        }
        if name.is_some() || kind.is_some() {
            self.source = Source::User;
        }
    }

    fn new(name: String, maker: String, kind: Kind, source: Source, blocked: Option<&'static str>) -> Self {
        let brand = maker.split_whitespace().next().unwrap_or_default();
        let title = if name.to_lowercase().starts_with(&brand.to_lowercase()) { name.clone() } else { format!("{maker} {name}") };
        Self { title, name, maker, kind, source, blocked: blocked.map(str::to_string) }
    }
}

fn classify(dev: &UsbDevice, name: &str) -> Kind {
    let mut game: Option<Kind> = None;
    let mut basic: Option<Kind> = None;
    let mut both = false;
    // Headsets and webcams also have HID buttons; the audio or video interface says what they are.
    let mut media: Option<Kind> = None;
    let mut bluetooth = false;
    for i in &dev.interfaces {
        match (i.class, i.subclass, i.protocol) {
            (0x0e, _, _) => media = Some(Kind::Camera),
            (0x01, _, _) => media = media.or(Some(Kind::Audio)),
            (0xe0, 0x01, 0x01) => bluetooth = true,
            _ => {}
        }
        let kind = i.hid.as_deref().and_then(hid_kind).or(match (i.class, i.subclass, i.protocol) {
            (0x03, 0x01, 0x01) => Some(Kind::Keyboard),
            (0x03, 0x01, 0x02) => Some(Kind::Mouse),
            // Xbox 360 and Xbox One pads are vendor-class, not HID.
            (0xff, 0x5d, 0x01) | (0xff, 0x47, 0xd0) => Some(Kind::Gamepad),
            _ => None,
        });
        match kind {
            Some(k) if k.is_game() => game = Some(game.map_or(k, |g| g.min(k))),
            Some(k) => {
                both |= basic.is_some_and(|b| b != k);
                basic.get_or_insert(k);
            }
            None => {}
        }
    }
    if let Some(k) = game.or(media) {
        return k;
    }
    // Mouse dongles often expose a keyboard interface first (and vice versa); the name settles it.
    if game.is_none() && both {
        let name = name.to_lowercase();
        if name.contains("mouse") {
            return Kind::Mouse;
        }
        if name.contains("keyboard") {
            return Kind::Keyboard;
        }
    }
    basic.unwrap_or(if bluetooth { Kind::Bluetooth } else { Kind::Other })
}

/// Reads the top-level application collections and simulation usages of a HID report descriptor.
pub fn hid_kind(desc: &[u8]) -> Option<Kind> {
    let (mut page, mut depth) = (0u16, 0u32);
    let mut usage: Option<(u16, u16)> = None;
    let mut apps = Vec::new();
    let mut sim = Vec::new();
    let mut i = 0;
    while i < desc.len() {
        let b = desc[i];
        if b == 0xfe {
            // Long item: size byte, tag byte, data.
            i += 3 + *desc.get(i + 1)? as usize;
            continue;
        }
        let n = [0, 1, 2, 4][(b & 3) as usize];
        let data = desc.get(i + 1..i + 1 + n)?.iter().rev().fold(0u32, |a, &x| a << 8 | x as u32);
        i += 1 + n;
        match b & 0xfc {
            0x04 => page = data as u16,
            0x08 => {
                let u = if n == 4 { ((data >> 16) as u16, data as u16) } else { (page, data as u16) };
                if u.0 == 0x02 {
                    sim.push(u.1);
                }
                usage.get_or_insert(u);
            }
            0xa0 => {
                if depth == 0 && data == 1 {
                    apps.extend(usage);
                }
                depth += 1;
                usage = None;
            }
            0xc0 => {
                depth = depth.saturating_sub(1);
                usage = None;
            }
            0x80 | 0x90 | 0xb0 => usage = None,
            _ => {}
        }
    }

    // Simulation Controls page: 0x02 automobile device, 0xc8 steering, 0xc4-0xc6 pedals.
    if sim.contains(&0xc8) || apps.contains(&(0x02, 0x02)) {
        return Some(Kind::Wheel);
    }
    let pedals = sim.iter().any(|u| matches!(u, 0xc4..=0xc6));
    let app = |u| apps.contains(&(0x01, u));
    if pedals {
        return Some(Kind::Pedals);
    }
    if app(0x05) {
        return Some(Kind::Gamepad);
    }
    if app(0x04) || apps.contains(&(0x02, 0x01)) {
        return Some(Kind::Joystick);
    }
    apps.iter().find_map(|&a| match a {
        (0x01, 0x06) => Some(Kind::Keyboard),
        (0x01, 0x02) => Some(Kind::Mouse),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysfs::Interface;

    // HID spec appendix B.1, boot keyboard (trimmed to the collection header).
    const KEYBOARD: &[u8] = &[0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x81, 0x02, 0xc0];
    const GAMEPAD: &[u8] = &[0x05, 0x01, 0x09, 0x05, 0xa1, 0x01, 0x09, 0x30, 0x81, 0x02, 0xc0];
    const WHEEL: &[u8] = &[0x05, 0x01, 0x09, 0x04, 0xa1, 0x01, 0x05, 0x02, 0x09, 0xc8, 0x09, 0xc4, 0x81, 0x02, 0xc0];
    const PEDALS: &[u8] = &[0x05, 0x01, 0x09, 0x04, 0xa1, 0x01, 0x05, 0x02, 0x09, 0xc4, 0x09, 0xc5, 0x81, 0x02, 0xc0];
    // A mouse that also exposes a keyboard collection: the first collection wins.
    const MOUSE_KB: &[u8] = &[0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0xc0, 0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0xc0];

    #[test]
    fn unknown_kinds_are_other() {
        let json = |kind: &str| format!(r#"{{"title":"T","name":"N","maker":"M","kind":"{kind}","source":"device","blocked":null}}"#);
        assert_eq!(serde_json::from_str::<Identity>(&json("shifter")).unwrap().kind, Kind::Shifter);
        assert_eq!(serde_json::from_str::<Identity>(&json("handbrake")).unwrap().kind, Kind::Other);
    }

    #[test]
    fn classifies_hid_descriptors() {
        assert_eq!(hid_kind(KEYBOARD), Some(Kind::Keyboard));
        assert_eq!(hid_kind(GAMEPAD), Some(Kind::Gamepad));
        assert_eq!(hid_kind(WHEEL), Some(Kind::Wheel));
        assert_eq!(hid_kind(PEDALS), Some(Kind::Pedals));
        assert_eq!(hid_kind(MOUSE_KB), Some(Kind::Mouse));
        assert_eq!(hid_kind(&[0x05]), None, "truncated descriptors are ignored");
    }

    fn device(vid: u16, pid: u16, class: u8, ifaces: Vec<Interface>) -> UsbDevice {
        UsbDevice {
            busid: "1-2".into(),
            path: String::new(),
            busnum: 1,
            devnum: 2,
            speed: 2,
            vid,
            pid,
            bcd_device: 0,
            class,
            subclass: 0,
            protocol: 0,
            config_value: 1,
            num_configs: 1,
            manufacturer: Some("ACME".into()),
            product: Some("Thing".into()),
            serial: None,
            driver: None,
            interfaces: ifaces,
        }
    }

    fn iface(class: u8, hid: Option<&[u8]>) -> Interface {
        Interface { class, subclass: 0, protocol: 0, hid: hid.map(<[u8]>::to_vec), net: false }
    }

    #[test]
    fn identifies_devices() {
        let borrowed = UsbDevice { path: "/sys/devices/platform/vhci_hcd.0/usb8/8-1".into(), ..device(0x054c, 0x09cc, 0, vec![iface(3, Some(GAMEPAD))]) };
        assert_eq!(blocked_reason(&borrowed), Some("plugged in from another sender"));
        for (path, why) in [("ROOT\\USB\\0000", Some("plugged in from another sender")), ("PCI\\VEN_1B36&DEV_000D\\3&11583659&0&20", None)] {
            assert_eq!(blocked_reason(&UsbDevice { path: path.into(), ..borrowed.clone() }), why);
        }
        let g29 = identify(&device(0x046d, 0xc24f, 0, vec![iface(3, Some(GAMEPAD))]), None);
        assert_eq!((g29.title.as_str(), g29.kind, g29.source), ("Logitech G29 Driving Force", Kind::Wheel, Source::Catalog));

        // SDL's lists: the Xbox 360 wireless receiver is vendor-class; a wheel that says it is a pad.
        let x360 = Interface { class: 0xff, subclass: 0x5d, protocol: 0x81, hid: None, net: false };
        assert_eq!(identify(&device(0x045e, 0x0719, 0xff, vec![x360]), None).kind, Kind::Gamepad);
        assert_eq!(pad_family("045e:0719"), Some(PadFamily::Xbox));
        assert_eq!(pad_family("054c:09cc"), Some(PadFamily::Playstation));
        assert_eq!(pad_family("046d:c24f"), None, "a wheel");
        assert!(is_ps5_pad("054c:0ce6") && is_ps5_pad("054c:0df2"), "DualSense and its Edge");
        assert!(!is_ps5_pad("054c:09cc") && !is_ps5_pad("045e:0719"));
        // A controller only SDL_GameControllerDB names.
        let hori = identify(&device(0x0f0d, 0x009c, 0, vec![iface(3, Some(GAMEPAD))]), None);
        assert_eq!((hori.name.as_str(), hori.source), ("Hori TAC Pro", Source::Catalog));
        assert_eq!(identify(&device(0x044f, 0xb65e, 0, vec![iface(3, Some(GAMEPAD))]), None).kind, Kind::Wheel);

        // A gaming keyboard with a gamepad interface counts as a game device.
        let combo = identify(&device(0x1234, 0x0001, 0, vec![iface(3, Some(KEYBOARD)), iface(3, Some(GAMEPAD))]), None);
        assert_eq!((combo.kind, combo.source, combo.name.as_str()), (Kind::Gamepad, Source::Device, "Thing"));

        let kb = Interface { class: 3, subclass: 1, protocol: 1, hid: None, net: false };
        let mouse = Interface { class: 3, subclass: 1, protocol: 2, hid: None, net: false };
        let mut dongle = device(0x373b, 0x101b, 0, vec![kb, mouse]);
        dongle.product = Some("ATK Mouse 8K Dongle".into());
        let dongle = identify(&dongle, None);
        assert_eq!((dongle.kind, dongle.title.as_str()), (Kind::Mouse, "ACME ATK Mouse 8K Dongle"));

        // A USB mic: audio interfaces and a HID one for its mute button.
        const CONSUMER: &[u8] = &[0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01, 0xc0];
        let mic = identify(&device(0x3299, 0x0009, 0, vec![iface(1, None), iface(1, None), iface(3, Some(CONSUMER))]), None);
        assert_eq!(mic.kind, Kind::Audio);
        let cam = identify(&device(0x046d, 0x085e, 0xef, vec![iface(0x0e, None), iface(0x0e, None), iface(1, None)]), None);
        assert_eq!(cam.kind, Kind::Camera);
        let bt = Interface { class: 0xe0, subclass: 1, protocol: 1, hid: None, net: false };
        assert_eq!(identify(&device(0x0e8d, 0x0616, 0xef, vec![bt]), None).kind, Kind::Bluetooth);
        let mut wifi = iface(0xff, None);
        wifi.net = true;
        assert_eq!(identify(&device(0x0bda, 0x8179, 0, vec![wifi]), None).blocked, None, "it can be shared by hand");
        let net = |i: Interface| risk(&device(1, 1, 0, vec![i]));
        assert_eq!(net(Interface { net: true, ..iface(0xff, None) }), Some(Risk::Network));
        assert_eq!(net(Interface { subclass: 0x06, ..iface(0x02, None) }), Some(Risk::Network), "Ethernet by its class, for Windows");
        assert_eq!(net(iface(0x02, None)), None, "a serial port is none");

        let mut g29 = identify(&device(0x046d, 0xc24f, 0, vec![]), None);
        g29.relabel(Some("Rig wheel"), None);
        assert_eq!((g29.title.as_str(), g29.kind, g29.source), ("Rig wheel", Kind::Wheel, Source::User));

        assert_eq!(risk(&device(0x0bc2, 0xab24, 0, vec![iface(8, None)])), Some(Risk::Storage));
        assert_eq!(identify(&device(1, 1, 9, vec![]), None).blocked.as_deref(), Some("USB hub"));
        assert_eq!(catalog_title("046d:c24f").as_deref(), Some("Logitech G29 Driving Force"));
        assert_eq!(catalog_title("dead:beef"), None);
    }

    #[test]
    fn reads_usb_ids() {
        let ids = UsbIds(
            "# comment\n046d  Logitech, Inc.\n\tc24f  G29 Driving Force Racing Wheel [PS3]\n\t\t0001  iface\n\
             046e  Behavior Tech\n\tc24f  Not this one\n"
                .into(),
        );
        assert_eq!(ids.lookup(0x046d, 0xc24f), (Some("Logitech, Inc."), Some("G29 Driving Force Racing Wheel [PS3]")));
        assert_eq!(ids.lookup(0x046d, 0xffff), (Some("Logitech, Inc."), None));
        assert_eq!(ids.lookup(0xdead, 0xc24f), (None, None));
        for (long, short) in [("Logitech, Inc.", "Logitech"), ("Nintendo Co., Ltd", "Nintendo"), ("Giga-Byte Technology Co., Ltd.", "Giga-Byte Technology"), ("HP, Inc", "HP"), ("Nisco", "Nisco"), ("USA", "USA")] {
            assert_eq!(tidy_vendor(long), short);
        }
    }
}
