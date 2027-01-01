//! Linux USB through sysfs: listing devices, lending them out with usbip-host (relay side)
//! and plugging them in with vhci_hcd (host side). Every function takes the sysfs root so
//! tests can point it at a fake tree.

use std::{fs, io, path::Path};
#[cfg(unix)]
use std::os::fd::RawFd;

#[derive(Debug, Clone, PartialEq)]
pub struct Interface {
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    /// HID report descriptor, present only while the interface is bound to usbhid.
    pub hid: Option<Vec<u8>>,
    /// The kernel made a network interface out of it.
    pub net: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsbDevice {
    pub busid: String,
    pub path: String,
    pub busnum: u32,
    pub devnum: u32,
    pub speed: u32,
    pub vid: u16,
    pub pid: u16,
    pub bcd_device: u16,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub config_value: u8,
    pub num_configs: u8,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// Its serial number, when it has a real one.
    pub serial: Option<String>,
    pub driver: Option<String>,
    pub interfaces: Vec<Interface>,
}

fn read(dir: &Path, file: &str) -> Option<String> {
    let s = fs::read_to_string(dir.join(file)).ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

fn hex<T: TryFrom<u32>>(dir: &Path, file: &str) -> Option<T> {
    T::try_from(u32::from_str_radix(&read(dir, file)?, 16).ok()?).ok()
}

fn dec<T: std::str::FromStr>(dir: &Path, file: &str) -> Option<T> {
    read(dir, file)?.parse().ok()
}

/// sysfs `speed` (Mbit/s) to the kernel's `enum usb_device_speed`, which USB/IP carries.
fn speed_code(s: &str) -> u32 {
    match s {
        "1.5" => 1,
        "12" => 2,
        "480" => 3,
        "53.3-480" => 4,
        "5000" => 5,
        "10000" | "20000" => 6,
        _ => 0,
    }
}

fn driver_name(dir: &Path) -> Option<String> {
    Some(fs::read_link(dir.join("driver")).ok()?.file_name()?.to_string_lossy().into_owned())
}

pub fn list(sys: &Path) -> io::Result<Vec<UsbDevice>> {
    let dir = sys.join("bus/usb/devices");
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        // `1-2:1.0` is an interface and `usb1` a root hub; neither can be lent out.
        if name.contains(':') || name.starts_with("usb") {
            continue;
        }
        if let Some(d) = read_device(&dir, &name) {
            out.push(d);
        }
    }
    out.sort_by(|a, b| a.busid.cmp(&b.busid));
    Ok(out)
}

fn read_device(devices: &Path, busid: &str) -> Option<UsbDevice> {
    let d = devices.join(busid);
    let prefix = format!("{busid}:");
    let mut ifaces: Vec<_> = fs::read_dir(&d)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&prefix))
        .collect();
    ifaces.sort();
    Some(UsbDevice {
        busid: busid.to_string(),
        path: fs::canonicalize(&d).unwrap_or(d.clone()).to_string_lossy().into_owned(),
        busnum: dec(&d, "busnum")?,
        devnum: dec(&d, "devnum")?,
        speed: speed_code(&read(&d, "speed").unwrap_or_default()),
        vid: hex(&d, "idVendor")?,
        pid: hex(&d, "idProduct")?,
        bcd_device: hex(&d, "bcdDevice").unwrap_or(0),
        class: hex(&d, "bDeviceClass").unwrap_or(0),
        subclass: hex(&d, "bDeviceSubClass").unwrap_or(0),
        protocol: hex(&d, "bDeviceProtocol").unwrap_or(0),
        config_value: dec(&d, "bConfigurationValue").unwrap_or(0),
        num_configs: dec(&d, "bNumConfigurations").unwrap_or(0),
        manufacturer: read(&d, "manufacturer"),
        product: read(&d, "product"),
        serial: read(&d, "serial").and_then(|s| real_serial(&s)),
        driver: driver_name(&d),
        interfaces: ifaces.iter().map(|n| read_interface(&d.join(n))).collect(),
    })
}

/// A serial number that tells devices apart: many cheap devices report none, zeros or spaces.
pub fn real_serial(s: &str) -> Option<String> {
    let s = s.trim();
    (s.chars().any(|c| c != '0' && c != ' ')).then(|| s.to_string())
}

fn read_interface(i: &Path) -> Interface {
    // The HID node is a child named like `0003:046D:C24F.0001`.
    let hid = fs::read_dir(i)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().matches(':').count() == 2)
        .find_map(|e| fs::read(e.path().join("report_descriptor")).ok());
    Interface {
        class: hex(i, "bInterfaceClass").unwrap_or(0),
        subclass: hex(i, "bInterfaceSubClass").unwrap_or(0),
        protocol: hex(i, "bInterfaceProtocol").unwrap_or(0),
        hid,
        net: i.join("net").is_dir(),
    }
}

// Relay side: usbip-host. Needs root.

fn write(path: &Path, value: &str) -> io::Result<()> {
    fs::write(path, value).map_err(|e| io::Error::new(e.kind(), format!("writing {}: {e}", path.display())))
}

/// Detach the device from its local driver and give it to usbip-host.
pub fn export_bind(sys: &Path, busid: &str) -> io::Result<()> {
    let dev = sys.join("bus/usb/devices").join(busid);
    let stub = sys.join("bus/usb/drivers/usbip-host");
    if !stub.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "usbip-host is not loaded (sudo modprobe usbip-host)"));
    }
    match driver_name(&dev).as_deref() {
        Some("usbip-host") => return Ok(()),
        Some(_) => write(&dev.join("driver/unbind"), busid)?,
        None => {}
    }
    let bound = write(&stub.join("match_busid"), &format!("add {busid}")).and_then(|()| write(&stub.join("bind"), busid));
    // Unbound but not in usbip-host's table (it is full, say): nothing would give the device its
    // driver back, so probe for one now. One in the table is the caller's to `export_release`.
    if bound.is_err() && !export_claimed(sys).iter().any(|b| b == busid) {
        let _ = write(&sys.join("bus/usb/drivers_probe"), busid);
    }
    bound
}

/// usbip-host holds the device at `busid` right now. Only then may `export_release` run while it
/// is plugged in: usbip-host keeps a pointer to the device it probed, which `rebind` uses.
pub fn export_holds(sys: &Path, busid: &str) -> bool {
    driver_name(&sys.join("bus/usb/devices").join(busid)).as_deref() == Some("usbip-host")
}

/// Hand the connected socket to the kernel; from here on USB traffic never leaves it.
#[cfg(unix)]
pub fn export_socket(sys: &Path, busid: &str, fd: RawFd) -> io::Result<()> {
    write(&sys.join("bus/usb/devices").join(busid).join("usbip_sockfd"), &fd.to_string())
}

/// usbip-host state: 1 available, 2 in use, 3 error. `None` once the device is gone.
pub fn export_status(sys: &Path, busid: &str) -> Option<u8> {
    dec(&sys.join("bus/usb/devices").join(busid), "usbip_status")
}

/// Give the device back to its normal local driver.
pub fn export_release(sys: &Path, busid: &str) -> io::Result<()> {
    let dev = sys.join("bus/usb/devices").join(busid);
    let stub = sys.join("bus/usb/drivers/usbip-host");
    if driver_name(&dev).as_deref() == Some("usbip-host") {
        write(&stub.join("unbind"), busid)?;
    }
    // A disconnected device can leave an entry in match_busid. The kernel's legacy rebind
    // can dereference a stale USB device pointer for that entry.
    if !dev.try_exists()? {
        return Err(io::Error::new(io::ErrorKind::NotFound, "USB device is no longer present"));
    }
    // While the busid is still in usbip-host's match table the generic driver will not take the
    // device, which leaves it with no driver at all. `rebind` re-probes it and removes the entry
    // itself, so it must come before any `del`.
    write(&stub.join("rebind"), busid)
}

/// Where a USB drive is in use on this computer: its mount points, and "swap". `mounts` is a
/// `mountinfo` file and `swaps` is `/proc/swaps`; partitions, and what LUKS, LVM or RAID makes of
/// them, count too.
#[cfg(unix)]
pub fn storage_in_use(sys: &Path, dev: &UsbDevice, mounts: &str, swaps: &str) -> Vec<String> {
    let class = sys.join("class/block");
    let names = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let mut blocks: Vec<String> = names(&class).into_iter().filter(|n| fs::canonicalize(class.join(n)).is_ok_and(|p| p.starts_with(&dev.path))).collect();
    let mut at = 0;
    while let Some(name) = blocks.get(at) {
        let above = names(&class.join(name).join("holders"));
        blocks.extend(above.into_iter().filter(|n| !blocks.contains(n)).collect::<Vec<_>>());
        at += 1;
    }
    let numbers: Vec<String> = blocks.iter().filter_map(|n| read(&class.join(n), "dev")).collect();
    // btrfs mounts show a number of their own, so the name counts too.
    let paths: Vec<String> = blocks.iter().flat_map(|n| [Some(format!("/dev/{n}")), read(&class.join(n).join("dm"), "name").map(|m| format!("/dev/mapper/{m}"))]).flatten().collect();
    let mut used: Vec<String> = mounts
        .lines()
        .filter_map(|l| {
            let (place, source) = l.split_once(" - ")?;
            let place: Vec<&str> = place.split(' ').collect();
            let ours = numbers.iter().any(|n| n == place.get(2).unwrap_or(&"")) || source.split(' ').nth(1).is_some_and(|s| paths.iter().any(|p| p == s));
            ours.then(|| place.get(4).map(|p| p.replace("\\040", " "))).flatten()
        })
        .collect();
    if swaps.lines().filter_map(|l| l.split_whitespace().next()).any(|s| paths.iter().any(|p| p == s)) {
        used.push("swap".into());
    }
    used.sort();
    used.dedup();
    used
}

/// Whether what is mounted there is part of the running system.
pub fn part_of_system(mounted: &str) -> bool {
    matches!(mounted, "Windows" | "/" | "/boot" | "/boot/efi" | "/efi" | "/usr" | "/var" | "/home" | "/etc" | "/nix" | "/nix/store" | "/gnu/store" | "/var/home" | "/sysroot" | "swap")
}

/// Whether the network interface `name` runs over the USB device, also through a bridge, a bond
/// or a VLAN on top of it.
#[cfg(unix)]
pub fn net_runs_over(sys: &Path, name: &str, dev: &UsbDevice) -> bool {
    let dir = sys.join("class/net").join(name);
    if fs::canonicalize(&dir).is_ok_and(|p| p.starts_with(&dev.path)) {
        return true;
    }
    let lower = fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("lower_").map(str::to_string));
    lower.into_iter().any(|l| net_runs_over(sys, &l, dev))
}

/// busids usbip-host would still claim. A relay that died mid-lend leaves these behind, and the
/// device stays driverless until they are released.
pub fn export_claimed(sys: &Path) -> Vec<String> {
    read(&sys.join("bus/usb/drivers/usbip-host"), "match_busid")
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

// Host side: vhci_hcd. punktfunk-host's udev rule makes attach/detach writable for the
// `punktfunk` group, so this works without root there.

// Every vhci controller (`vhci_hcd.num_controllers`) reports in a file of the first one: `status`,
// then `status.1` and on, with port numbers that run on across them; its `attach` and `detach`
// take all of them.
const VHCI: &str = "devices/platform/vhci_hcd.0";
const VDEV_ST_NULL: u32 = 4;
/// Enumerated; until then (`VDEV_ST_NOTASSIGNED`, a fraction of a second after attaching) the
/// line shows no device id.
const VDEV_ST_USED: u32 = 6;

/// One line of vhci's status: `hub port sta spd dev sockfd local_busid`.
struct VhciPort {
    hub: String,
    port: u32,
    used: bool,
    /// The id the device was attached with; `None` where the line leaves it out, or has none yet.
    devid: Option<u32>,
    /// Its busid here, once the kernel enumerated it.
    local: Option<String>,
}

fn vhci_ports(status: &str) -> Vec<VhciPort> {
    status
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let (port, sta) = (f.get(1)?.parse().ok()?, f.get(2)?.parse::<u32>().ok()?);
            Some(VhciPort {
                hub: f[0].to_string(),
                port,
                used: sta != VDEV_ST_NULL,
                devid: f.get(4).and_then(|d| u32::from_str_radix(d, 16).ok()).filter(|_| sta == VDEV_ST_USED),
                local: f.get(6).filter(|b| **b != "0-0").map(|b| b.to_string()),
            })
        })
        .collect()
}

/// The status of every vhci controller.
fn vhci_status(sys: &Path) -> io::Result<String> {
    let dir = sys.join(VHCI);
    let mut names: Vec<String> = fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n == "status" || n.strip_prefix("status.").is_some_and(|i| i.parse::<u32>().is_ok()))
        .collect();
    // `status` first, then by controller number.
    names.sort_by_key(|n| n.strip_prefix("status.").map_or(0, |i| i.parse::<u32>().unwrap_or(0)));
    if names.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} has no status", dir.display())));
    }
    let mut all = String::new();
    for n in names {
        all += &fs::read_to_string(dir.join(n))?;
        all.push('\n');
    }
    Ok(all)
}

fn free_ports<'a>(ports: &'a [VhciPort], hub: &'a str) -> impl Iterator<Item = u32> + 'a {
    ports.iter().filter(move |p| p.hub == hub && !p.used).map(|p| p.port)
}

/// Plugs the device in and returns the vhci port it landed on.
#[cfg(unix)]
pub fn vhci_attach(sys: &Path, fd: RawFd, devid: u32, speed: u32) -> io::Result<u32> {
    let vhci = sys.join(VHCI);
    let status = vhci_status(sys).map_err(|e| io::Error::new(e.kind(), format!("vhci_hcd is not loaded ({e}); run `modprobe vhci-hcd`")))?;
    let ports = vhci_ports(&status);
    // punktfunk plugs its own virtual pads into vhci too, often at the same stream start: a port
    // it took since `status` was read refuses with EBUSY, and the next free one is tried.
    for port in free_ports(&ports, if speed >= 5 { "ss" } else { "hs" }) {
        match write(&vhci.join("attach"), &format!("{port} {fd} {devid} {speed}")) {
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy => continue,
            r => return r.map(|()| port),
        }
    }
    Err(io::Error::other("every vhci port is in use; plugover doctor says what holds them"))
}

/// The line for `port` while it holds the device attached as `devid`. Once the kernel drops that
/// device (relay gone, cable pulled) the port may soon hold another one, punktfunk's say.
fn vhci_holding(sys: &Path, port: u32, devid: u32) -> Option<VhciPort> {
    let status = vhci_status(sys).ok()?;
    vhci_ports(&status).into_iter().find(|p| p.port == port && p.used && p.devid.is_none_or(|d| d == devid))
}

/// False once the kernel has dropped the device attached as `devid` on `port`.
pub fn vhci_holds(sys: &Path, port: u32, devid: u32) -> bool {
    vhci_holding(sys, port, devid).is_some()
}

/// The busid the device on vhci `port` has here (`3-1`), under which its interfaces and input
/// nodes appear in sysfs.
pub fn vhci_local_busid(sys: &Path, port: u32, devid: u32) -> Option<String> {
    vhci_holding(sys, port, devid)?.local
}

/// The vhci ports in use, with the name of the device on each when the kernel has one for it.
pub fn vhci_in_use(sys: &Path) -> io::Result<Vec<(u32, Option<String>)>> {
    Ok(vhci_ports(&vhci_status(sys)?)
        .into_iter()
        .filter(|p| p.used)
        .map(|p| {
            let name = p.local.and_then(|b| read(&sys.join("bus/usb/devices").join(b), "product"));
            (p.port, name)
        })
        .collect())
}

/// Free vhci ports for (USB 2, USB 3) devices, or why vhci_hcd cannot be used.
pub fn vhci_free(sys: &Path) -> io::Result<(usize, usize)> {
    let ports = vhci_ports(&vhci_status(sys)?);
    Ok((free_ports(&ports, "hs").count(), free_ports(&ports, "ss").count()))
}

/// Whether this user may plug devices in (opening `attach` writes nothing).
pub fn vhci_writable(sys: &Path) -> bool {
    fs::OpenOptions::new().write(true).open(sys.join(VHCI).join("attach")).is_ok()
}

/// The battery a device's own driver reports (a controller's, not this computer's), for the
/// device whose directories in sysfs `ours` picks.
pub fn battery(sys: &Path, ours: impl Fn(&Path) -> bool) -> Option<crate::proto::Battery> {
    fs::read_dir(sys.join("class/power_supply")).ok()?.flatten().find_map(|e| {
        let read = |f: &str| fs::read_to_string(e.path().join(f)).ok().map(|s| s.trim().to_string());
        if read("scope").as_deref() != Some("Device") || !ours(&fs::canonicalize(e.path().join("device")).ok()?) {
            return None;
        }
        // Drivers that only know "Low" or "Full" are left out: a number is what helps here.
        let percent = read("capacity")?.parse::<u8>().ok()?.min(100);
        Some(crate::proto::Battery { percent, charging: read("status").as_deref() == Some("Charging") })
    })
}

/// The Bluetooth address of an input or HID device in sysfs, spelled as in busids (lowercase, no
/// colons).
pub fn uniq(dev: &Path) -> Option<String> {
    let text = match fs::read_to_string(dev.join("uniq")) {
        Ok(t) => t,
        Err(_) => fs::read_to_string(dev.join("uevent")).ok()?.lines().find_map(|l| l.strip_prefix("HID_UNIQ="))?.to_string(),
    };
    let u = text.trim().to_lowercase().replace(':', "");
    (!u.is_empty()).then_some(u)
}

/// Says of a device directory in sysfs (canonical) whether it is the USB device at `busid`, or
/// part of it.
pub fn under_usb(sys: &Path, busid: &str) -> impl Fn(&Path) -> bool {
    let base = fs::canonicalize(sys.join("bus/usb/devices").join(busid)).ok();
    move |dev: &Path| base.as_ref().is_some_and(|b| dev.starts_with(b))
}

pub fn export_available(sys: &Path) -> bool {
    sys.join("bus/usb/drivers/usbip-host").is_dir()
}

/// Unplugs the device attached as `devid` from `port`, unless another device has the port now.
pub fn vhci_detach(sys: &Path, port: u32, devid: u32) -> io::Result<()> {
    let other = vhci_status(sys).ok().and_then(|s| vhci_ports(&s).into_iter().find(|p| p.port == port && p.used && p.devid.is_some_and(|d| d != devid)));
    if other.is_some() {
        return Err(io::Error::other(format!("vhci port {port} holds another device now")));
    }
    write(&sys.join(VHCI).join("detach"), &port.to_string())
}

/// Calls `on_usb` whenever the kernel reports a USB device or driver change (a uevent), so plugs
/// show up at once instead of on the next poll.
#[cfg(target_os = "linux")]
pub fn watch(on_usb: impl Fn() + Send + 'static) -> io::Result<()> {
    use socket2::{Domain, Protocol, SockAddr, SockAddrStorage, Socket, Type};
    use std::io::Read;
    const AF_NETLINK: u16 = 16;
    const NETLINK_KOBJECT_UEVENT: i32 = 15;
    const ENOBUFS: i32 = 105;
    #[repr(C)]
    struct SockaddrNl {
        family: u16,
        pad: u16,
        pid: u32,
        groups: u32,
    }
    let mut s = Socket::new(Domain::from(i32::from(AF_NETLINK)), Type::DGRAM, Some(Protocol::from(NETLINK_KOBJECT_UEVENT)))?;
    let mut storage = SockAddrStorage::zeroed();
    // SAFETY: sockaddr_nl is the address type of netlink sockets; group 1 is the kernel's uevents.
    let addr = unsafe {
        *storage.view_as::<SockaddrNl>() = SockaddrNl { family: AF_NETLINK, pad: 0, pid: 0, groups: 1 };
        SockAddr::new(storage, size_of::<SockaddrNl>() as _)
    };
    s.bind(&addr)?;
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match s.read(&mut buf) {
                Ok(n) if is_usb_event(&buf[..n]) => on_usb(),
                Ok(_) => {}
                // Events were dropped, so something may have changed.
                Err(e) if e.raw_os_error() == Some(ENOBUFS) => on_usb(),
                Err(e) => return eprintln!("stopped watching for USB plugs: {e}"),
            }
        }
    });
    Ok(())
}

/// A uevent is `action@devpath` and then KEY=value fields, all NUL-separated.
#[cfg(target_os = "linux")]
fn is_usb_event(msg: &[u8]) -> bool {
    msg.split(|&b| b == 0).any(|f| f == b"SUBSYSTEM=usb")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::path::PathBuf;

    #[cfg(target_os = "linux")]
    #[test]
    fn usb_events() {
        assert!(is_usb_event(b"add@/devices/pci0000:00/usb1/1-2\0ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0"));
        assert!(!is_usb_event(b"add@/devices/virtual/net/tun0\0ACTION=add\0SUBSYSTEM=net\0"));
        assert!(!is_usb_event(b"add@/x\0SUBSYSTEM=usbmisc\0"));
    }

    #[cfg(unix)] // Windows names cannot hold the colons sysfs uses
    fn fake_sys() -> PathBuf {
        fake_sys_named("sysfs")
    }

    #[cfg(unix)]
    fn fake_sys_named(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("plugover-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dev = root.join("bus/usb/devices/1-2");
        let iface = dev.join("1-2:1.0");
        fs::create_dir_all(iface.join("0003:046D:C24F.0001")).unwrap();
        fs::create_dir_all(root.join("bus/usb/devices/usb1")).unwrap();
        for (f, v) in [
            ("busnum", "1"),
            ("devnum", "5"),
            ("speed", "12"),
            ("idVendor", "046d"),
            ("idProduct", "c24f"),
            ("bDeviceClass", "00"),
            ("product", "G29 Driving Force Racing Wheel\n"),
            ("serial", "000000000000\n"),
        ] {
            fs::write(dev.join(f), v).unwrap();
        }
        fs::write(iface.join("bInterfaceClass"), "03").unwrap();
        fs::write(iface.join("0003:046D:C24F.0001/report_descriptor"), [0x05, 0x01]).unwrap();
        root
    }

    #[test]
    #[cfg(unix)]
    fn a_drive_and_an_adapter_the_computer_uses_are_told() {
        use std::os::unix::fs::symlink;
        let sys = std::env::temp_dir().join(format!("plugover-inuse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        let sys = { fs::create_dir_all(&sys).unwrap(); fs::canonicalize(&sys).unwrap() };
        let usb = sys.join("devices/usb1/1-2");
        for (file, text) in [("block/sda/dev", "8:0"), ("block/sda/sda1/dev", "8:1"), ("net/eth1/x", "")] {
            fs::create_dir_all(usb.join(file).parent().unwrap()).unwrap();
            fs::write(usb.join(file), text).unwrap();
        }
        let dm = sys.join("devices/virtual/block/dm-0");
        fs::create_dir_all(dm.join("dm")).unwrap();
        fs::write(dm.join("dev"), "254:0").unwrap();
        fs::write(dm.join("dm/name"), "root").unwrap();
        fs::create_dir_all(usb.join("block/sda/sda1/holders/dm-0")).unwrap();
        fs::create_dir_all(sys.join("class/block")).unwrap();
        fs::create_dir_all(sys.join("class/net/br0/lower_eth1")).unwrap();
        fs::create_dir_all(sys.join("class/net/wlan0")).unwrap();
        for (from, to) in [(usb.join("block/sda"), "class/block/sda"), (usb.join("block/sda/sda1"), "class/block/sda1"), (dm, "class/block/dm-0"), (usb.join("net/eth1"), "class/net/eth1")] {
            symlink(from, sys.join(to)).unwrap();
        }
        let other = fake_sys_named("inuse-dev");
        let mut dev = read_device(&other.join("bus/usb/devices"), "1-2").unwrap();
        dev.path = usb.to_string_lossy().into_owned();
        let none = "";
        assert!(storage_in_use(&sys, &dev, "22 1 0:5 / /proc rw - proc proc rw\n23 1 8:17 / /data rw - ext4 /dev/sdb1 rw", none).is_empty());
        assert_eq!(storage_in_use(&sys, &dev, "30 1 8:1 / /media/My\\040Stick rw - vfat /dev/sda1 rw", none), ["/media/My Stick"]);
        assert_eq!(storage_in_use(&sys, &dev, "30 1 0:33 /@ / rw shared:1 - btrfs /dev/mapper/root rw", none), ["/"], "through LUKS, on btrfs");
        assert_eq!(storage_in_use(&sys, &dev, none, "Filename Type\n/dev/sda1 partition 1 0 -2"), ["swap"]);
        assert!(part_of_system("/") && part_of_system("swap") && !part_of_system("/media/stick"));
        assert!(net_runs_over(&sys, "eth1", &dev) && net_runs_over(&sys, "br0", &dev));
        assert!(!net_runs_over(&sys, "wlan0", &dev) && !net_runs_over(&sys, "gone", &dev));
        fs::remove_dir_all(sys).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn lists_devices_with_interfaces() {
        let sys = fake_sys();
        let devs = list(&sys).unwrap();
        assert_eq!(devs.len(), 1, "root hubs and interfaces are skipped");
        let d = &devs[0];
        assert_eq!((d.busid.as_str(), d.vid, d.pid, d.speed, d.devnum), ("1-2", 0x046d, 0xc24f, 2, 5));
        assert_eq!(d.product.as_deref(), Some("G29 Driving Force Racing Wheel"));
        assert_eq!(d.serial, None, "zeros are no serial number");
        assert_eq!(real_serial(" A00SA5292S0K9Z\n").as_deref(), Some("A00SA5292S0K9Z"));
        assert_eq!(d.interfaces[0].class, 3);
        assert_eq!(d.interfaces[0].hid.as_deref(), Some(&[0x05, 0x01][..]));
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn does_not_rebind_a_missing_device_from_the_usbip_match_table() {
        let sys = std::env::temp_dir().join(format!("plugover-stale-usbip-{}", std::process::id()));
        let stub = sys.join("bus/usb/drivers/usbip-host");
        fs::create_dir_all(&stub).unwrap();
        fs::write(stub.join("match_busid"), "1-9\n").unwrap();
        fs::write(stub.join("rebind"), "").unwrap();

        let claimed = export_claimed(&sys);
        assert_eq!(claimed, ["1-9"]);
        assert_eq!(export_release(&sys, &claimed[0]).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(fs::read(stub.join("rebind")).unwrap().is_empty());
        fs::remove_dir_all(sys).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn batteries_of_devices_not_of_this_computer() {
        let sys = std::env::temp_dir().join(format!("plugover-battery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        // A wired pad at 1-2 and a Bluetooth one, each with its driver's battery; the laptop's
        // own battery belongs to no device.
        let devices = sys.join("devices");
        let pad = devices.join("pci0000:00/usb1/1-2");
        let pad_hid = pad.join("1-2:1.3/0003:054C:0CE6.0001");
        let bt_hid = devices.join("virtual/misc/uhid/0005:054C:0CE6.0002");
        let laptop = devices.join("LNXSYSTM:00/PNP0C0A:00");
        for d in [&pad_hid, &bt_hid, &laptop] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(bt_hid.join("uevent"), "HID_NAME=DualSense\nHID_UNIQ=8c:41:f2:97:4f:28\n").unwrap();
        fs::create_dir_all(sys.join("bus/usb/devices")).unwrap();
        std::os::unix::fs::symlink(&pad, sys.join("bus/usb/devices/1-2")).unwrap();
        let supply = |name: &str, dev: &Path, scope: Option<&str>, capacity: &str, status: &str| {
            let p = sys.join("class/power_supply").join(name);
            fs::create_dir_all(&p).unwrap();
            std::os::unix::fs::symlink(dev, p.join("device")).unwrap();
            if let Some(s) = scope {
                fs::write(p.join("scope"), format!("{s}\n")).unwrap();
            }
            fs::write(p.join("capacity"), format!("{capacity}\n")).unwrap();
            fs::write(p.join("status"), format!("{status}\n")).unwrap();
        };
        supply("BAT0", &laptop, None, "77", "Discharging");
        supply("ps-controller-battery-wired", &pad_hid, Some("Device"), "40", "Charging");
        supply("ps-controller-battery-8c:41:f2:97:4f:28", &bt_hid, Some("Device"), "90", "Discharging");

        let battery = |ours: &dyn Fn(&Path) -> bool| super::battery(&sys, ours);
        assert_eq!(battery(&under_usb(&sys, "1-2")), Some(crate::proto::Battery { percent: 40, charging: true }));
        assert_eq!(battery(&|d| uniq(d).as_deref() == Some("8c41f2974f28")), Some(crate::proto::Battery { percent: 90, charging: false }));
        assert_eq!(battery(&under_usb(&sys, "1-3")), None, "no device there");
        assert_eq!(battery(&|d| d.starts_with(fs::canonicalize(&laptop).unwrap())), None, "this computer's own battery");
        fs::remove_dir_all(&sys).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_bind_leaves_the_device_a_driver() {
        let sys = std::env::temp_dir().join(format!("plugover-bind-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        let (dev, usb) = (sys.join("bus/usb/devices/1-2"), sys.join("bus/usb/drivers/usb"));
        fs::create_dir_all(&dev).unwrap();
        fs::create_dir_all(&usb).unwrap();
        std::os::unix::fs::symlink(&usb, dev.join("driver")).unwrap();
        let err = export_bind(&sys, "1-2").unwrap_err();
        assert!(err.to_string().contains("modprobe usbip-host"), "{err}");
        assert!(!usb.join("unbind").exists(), "no usbip-host: the local driver keeps it");

        // usbip-host is there but will not take the busid.
        let stub = sys.join("bus/usb/drivers/usbip-host");
        fs::create_dir_all(stub.join("match_busid")).unwrap();
        assert!(export_bind(&sys, "1-2").is_err());
        assert_eq!(fs::read_to_string(usb.join("unbind")).unwrap(), "1-2");
        assert_eq!(fs::read_to_string(sys.join("bus/usb/drivers_probe")).unwrap(), "1-2", "probed for its driver again");
        assert!(!export_holds(&sys, "1-2"));
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn picks_a_free_port_on_the_right_hub() {
        let status = "hub port sta spd dev      sockfd local_busid\n\
                      hs  0000 006 002 00010005 000003 1-2\n\
                      hs  0001 004 000 00000000 000000 0-0\n\
                      ss  0008 004 000 00000000 000000 0-0\n";
        let ports = vhci_ports(status);
        assert_eq!(free_ports(&ports, "hs").next(), Some(1));
        assert_eq!(free_ports(&ports, "ss").next(), Some(8));
        assert_eq!(free_ports(&vhci_ports("hub port sta\nhs  0000 006\n"), "hs").next(), None);
        let sys = std::env::temp_dir().join(format!("plugover-vhci-{}", std::process::id()));
        fs::create_dir_all(sys.join(VHCI)).unwrap();
        fs::write(sys.join(VHCI).join("status"), status).unwrap();
        // A second controller's ports carry on from the first's.
        fs::write(sys.join(VHCI).join("status.1"), "hub port sta spd dev      sockfd local_busid\nhs  0016 004 000 00000000 000000 0-0\n").unwrap();
        assert_eq!(vhci_free(&sys).unwrap(), (2, 1));
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn a_port_counts_as_ours_only_with_our_device_on_it() {
        let sys = std::env::temp_dir().join(format!("plugover-vhci-own-{}", std::process::id()));
        fs::create_dir_all(sys.join(VHCI)).unwrap();
        fs::write(sys.join(VHCI).join("detach"), "").unwrap();
        let status = |devid: &str| {
            let line = format!("hub port sta spd dev      sockfd local_busid\nhs  0003 006 002 {devid} 000003 3-1\n");
            fs::write(sys.join(VHCI).join("status"), line).unwrap();
        };
        // Just attached: until the kernel has enumerated it, the line shows no id.
        fs::write(sys.join(VHCI).join("status"), "hub port sta spd dev      sockfd local_busid\nhs  0003 005 000 00000000 000003 0-0\n").unwrap();
        assert!(vhci_holds(&sys, 3, 0x0001_0005), "not dropped out yet");
        assert_eq!(vhci_in_use(&sys).unwrap(), [(3, None)], "no name until it is enumerated");
        status("00010005");
        assert!(vhci_holds(&sys, 3, 0x0001_0005));
        assert_eq!(vhci_local_busid(&sys, 3, 0x0001_0005).as_deref(), Some("3-1"));
        fs::create_dir_all(sys.join("bus/usb/devices/3-1")).unwrap();
        fs::write(sys.join("bus/usb/devices/3-1/product"), "Xbox 360 Controller\n").unwrap();
        assert_eq!(vhci_in_use(&sys).unwrap(), [(3, Some("Xbox 360 Controller".into()))]);
        // Ours dropped out and punktfunk's pad took the port.
        status("00070002");
        assert!(!vhci_holds(&sys, 3, 0x0001_0005));
        assert_eq!(vhci_local_busid(&sys, 3, 0x0001_0005), None);
        assert!(vhci_detach(&sys, 3, 0x0001_0005).is_err(), "someone else's device stays");
        assert_eq!(fs::read_to_string(sys.join(VHCI).join("detach")).unwrap(), "");
        status("00010005");
        vhci_detach(&sys, 3, 0x0001_0005).unwrap();
        assert_eq!(fs::read_to_string(sys.join(VHCI).join("detach")).unwrap(), "3");
        fs::remove_dir_all(sys).unwrap();
    }
}
