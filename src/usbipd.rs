//! The relay on Windows. usbipd-win serves the devices; Plugover runs its handshake, then
//! connects to usbipd on loopback and only copies bytes, like the Windows host does with
//! usbip-win2. usbipd has no authentication of its own, so the installer blocks its port from
//! the network.

use crate::sysfs::{Interface, UsbDevice};
use anyhow::{Context, Result};
use serde::Deserialize;

#[cfg_attr(not(windows), allow(dead_code))]
pub const PORT: u16 = 3240;

#[derive(Deserialize)]
struct State {
    #[serde(rename = "Devices")]
    devices: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "BusId")]
    bus_id: Option<String>,
    #[serde(rename = "ClientIPAddress")]
    client: Option<String>,
    #[serde(rename = "Description", default)]
    description: Option<String>,
    #[serde(rename = "InstanceId")]
    instance_id: String,
    #[serde(rename = "PersistedGuid")]
    persisted_guid: Option<String>,
}

/// A device plugged into the relay. Linux fills in only `dev`, Android also `instance_id`.
#[derive(Clone)]
pub struct Device {
    pub dev: UsbDevice,
    /// Some USB/IP client has it right now (us, or something else such as WSL).
    pub attached: bool,
    /// Shared in usbipd; we only unbind what we bound.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub bound: bool,
    /// What Windows, or Android, calls it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub instance_id: String,
}

/// `USB\VID_046D&PID_C24F\5&2A...` to (0x046d, 0xc24f).
fn vid_pid(instance_id: &str) -> Option<(u16, u16)> {
    let up = instance_id.to_ascii_uppercase();
    let hex_after = |tag: &str| u16::from_str_radix(up.split(tag).nth(1)?.get(..4)?, 16).ok();
    Some((hex_after("VID_")?, hex_after("PID_")?))
}

/// USB classes Windows reports for a device: in its compatible ids, `USB\DevClass_XX...` (a class
/// in the device descriptor), `USB\Class_XX&SubClass_YY&Prot_ZZ` (the class of its only interface,
/// or of the device for hubs and the like), and the same `USB\Class_...` on each interface of a
/// composite device.
#[derive(Debug, Default, PartialEq)]
pub struct Classes {
    pub device: u8,
    pub interfaces: Vec<(u8, u8, u8)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Classes {
    /// From the compatible ids of the device and of each of its interfaces.
    pub fn from_ids(device: &[String], interfaces: &[Vec<String>]) -> Self {
        let mut c = Classes::default();
        for id in device {
            match class_triple(id) {
                Some((true, class, ..)) => c.device = class,
                // A hub's class is in its device descriptor; Windows writes it like an interface's.
                Some((false, 0x09, ..)) => c.device = 0x09,
                Some((false, class, sub, proto)) if !c.interfaces.contains(&(class, sub, proto)) => c.interfaces.push((class, sub, proto)),
                _ => {}
            }
        }
        for ids in interfaces {
            if let Some((_, class, sub, proto)) = ids.iter().find_map(|id| class_triple(id)) {
                c.interfaces.push((class, sub, proto));
            }
        }
        c
    }
}

/// `USB\Class_08&SubClass_06&Prot_50` to (false, 8, 6, 0x50); `USB\DevClass_...` to (true, ...).
/// Shorter forms (no protocol, no subclass) leave those 0.
#[cfg_attr(not(windows), allow(dead_code))]
fn class_triple(id: &str) -> Option<(bool, u8, u8, u8)> {
    let up = id.to_ascii_uppercase();
    let rest = up.strip_prefix("USB\\")?;
    let (device, rest) = match rest.strip_prefix("DEVCLASS_") {
        Some(r) => (true, r),
        None => (false, rest.strip_prefix("CLASS_")?),
    };
    let field = |tag: &str| rest.split('&').find_map(|f| f.strip_prefix(tag)).and_then(|h| u8::from_str_radix(h, 16).ok());
    let class = u8::from_str_radix(rest.split('&').next()?, 16).ok()?;
    Some((device, class, field("SUBCLASS_").unwrap_or(0), field("PROT_").unwrap_or(0)))
}

/// Devices plugged in right now, from `usbipd state`; `classes` reads each one's USB classes from
/// Windows by its instance id.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse(json: &str, classes: impl Fn(&str) -> Option<Classes>) -> Result<Vec<Device>> {
    let state: State = serde_json::from_str(json).with_context(|| {
        format!("unexpected `usbipd state` output (is usbipd-win 4 or newer installed?): {}", json.trim().chars().take(200).collect::<String>())
    })?;
    Ok(state
        .devices
        .into_iter()
        .filter_map(|e| {
            // Unplugged devices have no bus id; devices behind odd hubs get "IncompatibleHub".
            let busid = e.bus_id.filter(|b| b.contains('-'))?;
            let (vid, pid) = vid_pid(&e.instance_id)?;
            // Only the bus id matters to usbipd; the numbers are informational.
            let (busnum, devnum) = busid.split_once('-').and_then(|(b, p)| Some((b.parse().ok()?, p.parse().ok()?))).unwrap_or((0, 0));
            let description = e.description.unwrap_or_else(|| "USB device".into());
            // usbipd reports no USB classes, so they come from Windows; failing that, hubs and
            // storage are told by the (English) names Windows gives them.
            let (class, interfaces) = match classes(&e.instance_id) {
                Some(c) => (c.device, c.interfaces.iter().map(|&(class, subclass, protocol)| Interface { class, subclass, protocol, hid: None, net: false }).collect()),
                None => {
                    let d = description.to_lowercase();
                    let class = if d.contains("usb hub") { 0x09 } else { 0 };
                    let storage = d.contains("mass storage") || d.contains("disk drive") || d.contains("uasp");
                    (class, if storage { vec![Interface { class: 0x08, subclass: 0, protocol: 0, hid: None, net: false }] } else { Vec::new() })
                }
            };
            Some(Device {
                attached: e.client.is_some(),
                bound: e.persisted_guid.is_some(),
                instance_id: e.instance_id.clone(),
                dev: UsbDevice {
                    path: String::new(),
                    busnum,
                    devnum,
                    speed: 0,
                    vid,
                    pid,
                    bcd_device: 0,
                    class,
                    subclass: 0,
                    protocol: 0,
                    config_value: 0,
                    num_configs: 0,
                    manufacturer: None,
                    product: Some(description),
                    // `USB\VID_046D&PID_C24F\<serial>`; Windows makes up one with `&` in it when
                    // the device has none.
                    serial: e.instance_id.rsplit('\\').next().filter(|s| !s.contains('&')).and_then(crate::sysfs::real_serial),
                    driver: None,
                    interfaces,
                    busid,
                },
            })
        })
        .collect())
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{net, tls, usbip};
    use anyhow::bail;
    use std::{
        env, io,
        net::TcpStream,
        os::windows::process::CommandExt,
        path::PathBuf,
        process::Command,
        thread,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn exe() -> PathBuf {
        if let Some(p) = env::var_os("PLUGOVER_USBIPD") {
            return p.into();
        }
        let base = env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| r"C:\Program Files".into());
        base.join("usbipd-win").join("usbipd.exe")
    }

    fn run(args: &[&str]) -> Result<String> {
        let exe = exe();
        let out = Command::new(&exe)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .with_context(|| format!("running {} (is usbipd-win installed?)", exe.display()))?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            bail!("usbipd {}: {}{}", args.join(" "), text.trim(), String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(text)
    }

    /// The USB controller a device is plugged into, past any hubs.
    fn controller(instance_id: &str) -> Option<String> {
        let chain = crate::winhid::lineage(crate::winhid::node(instance_id)?);
        let root_hub = chain.iter().position(|(_, name)| name.starts_with("USB\\ROOT_HUB"))?;
        chain.get(root_hub + 1).map(|(_, name)| name.clone())
    }

    pub fn list() -> Result<Vec<Device>> {
        let mut devices = parse(&run(&["state"])?, cm::classes)?;
        for d in &mut devices {
            d.dev.path = controller(&d.instance_id).unwrap_or_default();
        }
        crate::winnet::identify(&mut devices)?;
        Ok(devices)
    }

    /// Serves one import that already passed Plugover's handshake, until either side hangs up,
    /// encrypting towards the host through `crypt`.
    pub fn lend(host: TcpStream, dev: &Device, crypt: (tls::Reader<TcpStream>, tls::Writer<TcpStream>)) -> Result<()> {
        let busid = dev.dev.busid.as_str();
        if !dev.bound {
            run(&["bind", "--busid", busid])?;
        }
        let result = (|| -> Result<()> {
            let mut up = TcpStream::connect(("127.0.0.1", PORT)).context("usbipd is not running")?;
            io::Write::write_all(&mut up, &usbip::import_request(busid))?;
            net::tune(&up)?;
            let (r, w) = crypt;
            net::pump(up, host, r, w, crate::catalog::risk(&dev.dev).is_none())?;
            Ok(())
        })();
        if !dev.bound {
            // Gives the device back to Windows the way it was. Right after the connection closes
            // usbipd may still be letting go of it, so try a few times.
            let mut tries = 0;
            while let Err(e) = run(&["unbind", "--busid", busid]) {
                tries += 1;
                if tries == 5 {
                    eprintln!("could not unbind {busid}: {e:#}");
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(300));
            }
        }
        result
    }
}

#[cfg(windows)]
pub use imp::{exe, lend, list};
#[cfg(windows)]
pub use cm::watch;

/// Windows' Configuration Manager: USB classes of a device, and word of USB plugs.
#[cfg(windows)]
mod cm {
    use super::Classes;
    use std::{ffi::c_void, io, ptr, sync::Arc};
    use windows_sys::Win32::Devices::{
        DeviceAndDriverInstallation::{
            CM_DRP_COMPATIBLEIDS, CM_Get_Child, CM_Get_DevNode_Registry_PropertyW, CM_Get_Sibling, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
            CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification, CR_SUCCESS,
            HCMNOTIFICATION,
        },
        HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
        Usb::GUID_DEVINTERFACE_USB_DEVICE,
    };
    use windows_sys::core::GUID;

    fn compatible_ids(node: u32) -> Vec<String> {
        let mut len = 0u32;
        // SAFETY: a null buffer with length 0 asks for the size.
        unsafe { CM_Get_DevNode_Registry_PropertyW(node, CM_DRP_COMPATIBLEIDS, ptr::null_mut(), ptr::null_mut(), &mut len, 0) };
        if len == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: `buf` holds `len` bytes.
        if unsafe { CM_Get_DevNode_Registry_PropertyW(node, CM_DRP_COMPATIBLEIDS, ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len, 0) } != CR_SUCCESS {
            return Vec::new();
        }
        // A list of NUL-terminated strings, ended by an empty one.
        String::from_utf16_lossy(&buf).split('\0').take_while(|s| !s.is_empty()).map(str::to_string).collect()
    }

    pub fn classes(instance_id: &str) -> Option<Classes> {
        let id: Vec<u16> = instance_id.encode_utf16().chain([0]).collect();
        let mut node = 0u32;
        // SAFETY: `id` is NUL-terminated.
        if unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            return None;
        }
        let device = compatible_ids(node);
        if device.is_empty() {
            return None;
        }
        // A composite device's interfaces are its children; while usbipd lends it out it has none.
        let mut interfaces = Vec::new();
        let mut child = 0u32;
        // SAFETY: plain out-parameters.
        let mut found = unsafe { CM_Get_Child(&mut child, node, 0) } == CR_SUCCESS;
        while found {
            interfaces.push(compatible_ids(child));
            let mut next = 0u32;
            found = unsafe { CM_Get_Sibling(&mut next, child, 0) } == CR_SUCCESS;
            child = next;
        }
        Some(Classes::from_ids(&device, &interfaces))
    }

    type OnChange = Box<dyn Fn() + Send + Sync>;

    unsafe extern "system" fn changed(_: HCMNOTIFICATION, context: *const c_void, _: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
        // SAFETY: `watch` passed a leaked `OnChange` as the context.
        unsafe { (*context.cast::<OnChange>())() };
        0
    }

    /// Calls `on_change` whenever a USB device or an input device (Bluetooth ones are only that)
    /// arrives or leaves, for as long as the process runs.
    pub fn watch(on_change: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
        let on_change = Arc::new(on_change);
        [GUID_DEVINTERFACE_USB_DEVICE, GUID_DEVINTERFACE_HID].into_iter().try_for_each(|class| {
            let on_change = on_change.clone();
            watch_class(class, Box::new(move || on_change()))
        })
    }

    fn watch_class(class: GUID, on_change: OnChange) -> io::Result<()> {
        let context: *mut OnChange = Box::into_raw(Box::new(on_change));
        let mut filter = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, ..Default::default() };
        filter.u.DeviceInterface.ClassGuid = class;
        let mut handle: HCMNOTIFICATION = ptr::null_mut();
        // SAFETY: `filter` is filled in; `context` and the registration live as long as the process.
        let r = unsafe { CM_Register_Notification(&filter, context.cast(), Some(changed), &mut handle) };
        if r != CR_SUCCESS {
            // SAFETY: not registered, so nothing else holds it.
            drop(unsafe { Box::from_raw(context) });
            return Err(io::Error::other(format!("CM_Register_Notification failed ({r})")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_usbipd_state() {
        let json = r#"{
          "Devices": [
            { "BusId": "1-2", "ClientIPAddress": null, "Description": "Logitech G HUB G29 Driving Force Racing Wheel USB, USB Input Device",
              "InstanceId": "USB\\VID_046D&PID_C24F\\5&2A3B4C&0&2", "IsForced": false, "PersistedGuid": null, "StubInstanceId": null },
            { "BusId": "1-3", "ClientIPAddress": "127.0.0.1", "Description": "USB Mass Storage Device",
              "InstanceId": "USB\\VID_0BC2&PID_AB24\\NA8B", "IsForced": false, "PersistedGuid": "7d3c...", "StubInstanceId": null },
            { "BusId": null, "ClientIPAddress": null, "Description": "Gone",
              "InstanceId": "USB\\VID_1234&PID_0001\\X", "IsForced": false, "PersistedGuid": null, "StubInstanceId": null },
            { "BusId": "2-11", "ClientIPAddress": null, "Description": null,
              "InstanceId": "USB\\VID_1234&PID_0003\\Z", "IsForced": false, "PersistedGuid": null, "StubInstanceId": null },
            { "BusId": "IncompatibleHub", "ClientIPAddress": null, "Description": "Behind a hub",
              "InstanceId": "USB\\VID_1234&PID_0002\\Y", "IsForced": false, "PersistedGuid": null, "StubInstanceId": null }
          ]
        }"#;
        let devs = parse(json, |_| None).unwrap();
        assert_eq!(devs.len(), 3, "unplugged and incompatible devices are skipped");
        assert_eq!((devs[2].dev.busnum, devs[2].dev.devnum, devs[2].dev.product.as_deref()), (2, 11, Some("USB device")));
        assert!(parse("Usage: usbipd", |_| None).err().is_some_and(|e| e.to_string().contains("Usage: usbipd")), "the output says what went wrong");
        assert_eq!((devs[0].dev.busid.as_str(), devs[0].dev.vid, devs[0].dev.pid), ("1-2", 0x046d, 0xc24f));
        assert!(!devs[0].attached && !devs[0].bound);
        assert!(devs[1].attached && devs[1].bound);
        assert_eq!(devs[0].dev.serial, None, "Windows made its instance id up: no serial number");
        assert_eq!(devs[1].dev.serial.as_deref(), Some("NA8B"));
        assert_eq!(crate::catalog::risk(&devs[1].dev), Some(crate::catalog::Risk::Storage));
        // "G HUB" is Logitech's software, not a USB hub; only a hub's own name should match.
        assert_eq!(crate::catalog::blocked_reason(&devs[0].dev), None);
    }

    #[test]
    fn classes_come_from_windows_compatible_ids() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // A stick: one interface, so its class is the device's own compatible id.
        let stick = Classes::from_ids(&ids(&["USB\\Class_08&SubClass_06&Prot_50", "USB\\Class_08&SubClass_06", "USB\\Class_08"]), &[]);
        assert_eq!(stick, Classes { device: 0, interfaces: vec![(8, 6, 0x50), (8, 6, 0), (8, 0, 0)] });
        let hub = Classes::from_ids(&ids(&["USB\\Class_09&SubClass_00&Prot_02", "USB\\Class_09"]), &[]);
        assert_eq!(hub.device, 9);
        // A wheel with a storage interface for its driver CD: a composite device.
        let composite = Classes::from_ids(
            &ids(&["USB\\DevClass_00&SubClass_00&Prot_00", "USB\\DevClass_00", "USB\\COMPOSITE"]),
            &[ids(&["USB\\Class_03&SubClass_00&Prot_00", "USB\\Class_03"]), ids(&["USB\\Class_08&SubClass_06&Prot_50"])],
        );
        assert_eq!(composite, Classes { device: 0, interfaces: vec![(3, 0, 0), (8, 6, 0x50)] });
        assert_eq!(class_triple("USB\\VID_046D&PID_C24F"), None);

        // A German Windows calls a stick "USB-Massenspeichergerät": the class still says what it is.
        let json = r#"{"Devices": [{ "BusId": "1-3", "ClientIPAddress": null, "Description": "USB-Massenspeichergerät",
            "InstanceId": "USB\\VID_0BC2&PID_AB24\\NA8B", "IsForced": false, "PersistedGuid": null, "StubInstanceId": null }]}"#;
        assert_eq!(crate::catalog::risk(&parse(json, |_| None).unwrap()[0].dev), None, "the English name was all there was");
        let devs = parse(json, |id| (id == "USB\\VID_0BC2&PID_AB24\\NA8B").then(|| Classes::from_ids(&ids(&["USB\\Class_08&SubClass_06&Prot_50"]), &[]))).unwrap();
        assert_eq!(crate::catalog::risk(&devs[0].dev), Some(crate::catalog::Risk::Storage));
    }

    /// Runs the Configuration Manager calls for real: an unknown device has no classes, and
    /// asking for plug notifications works (or fails cleanly, where it is not implemented).
    #[cfg(windows)]
    #[test]
    fn configuration_manager_answers() {
        assert_eq!(cm::classes("USB\\VID_0000&PID_0000\\PLUGOVER-TEST"), None);
        if let Err(e) = watch(|| {}) {
            eprintln!("no plug notifications here: {e}");
        }
    }
}
