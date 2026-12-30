//! What Windows does not tell about a USB device: how full its battery is, and whether a wheel has
//! force feedback. Controllers from Sony send their battery with every input report, and wireless
//! devices from Logitech answer when asked (HID++); no driver of Windows passes either on.
#![cfg_attr(not(windows), allow(dead_code))]

pub mod battery;

use crate::{api::NoForceFeedback, proto::Battery};

pub const SONY: u16 = 0x054c;
const LOGITECH: u16 = 0x046d;

/// The battery in an input report of a DualSense or DualShock 4, as sent over USB.
fn playstation(pid: u16, report: &[u8]) -> Option<Battery> {
    if report.len() < 64 || report[0] != 1 {
        return None;
    }
    let tenths = |n: u8| (n * 10 + 5).min(100);
    let (percent, charging) = match pid {
        // DualSense and DualSense Edge.
        0x0ce6 | 0x0df2 => match (report[53] >> 4, report[53] & 0xf) {
            (0, n) => (tenths(n), false),
            (1, n) => (tenths(n), true),
            (2, _) => (100, false),
            // Too hot or cold to charge, or an error.
            _ => return None,
        },
        // DualShock 4, and Sony's wireless adapter for it, which says when no controller is on.
        0x05c4 | 0x09cc | 0x0ba0 => {
            if pid == 0x0ba0 && report[31] & 4 != 0 {
                return None;
            }
            match (report[30] & 0x10 != 0, report[30] & 0xf) {
                (false, n) => (if n < 10 { tenths(n) } else { 100 }, false),
                (true, n @ 0..=9) => (tenths(n), true),
                (true, 10) => (100, true),
                (true, 11) => (100, false),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Battery { percent, charging })
}

/// HID++ 2.0: a question to device `index` (on a receiver, or 0xff for one on its own cable).
/// The low half of the fourth byte marks our questions among those of other programs.
fn hidpp_question(index: u8, feature: u8, function: u8, args: [u8; 2]) -> [u8; 20] {
    let mut q = [0; 20];
    q[..6].copy_from_slice(&[0x11, index, feature, function << 4 | 0xa, args[0], args[1]]);
    q
}

/// The answer to `question` in `report`: None when it is something else, Some(None) for an error.
fn hidpp_answer<'a>(question: &[u8; 20], report: &'a [u8]) -> Option<Option<&'a [u8]>> {
    if report.len() < 20 || report[1] != question[1] {
        return None;
    }
    if matches!(report[2], 0x8f | 0xff) && report[3..5] == question[2..4] {
        return Some(None);
    }
    (report[2..4] == question[2..4]).then(|| Some(&report[4..]))
}

/// The battery features of HID++, best first, with the function that reads each.
const HIDPP_BATTERY: [(u16, u8); 3] = [(0x1004, 1), (0x1000, 0), (0x1001, 0)];

fn hidpp_battery(feature: u16, a: &[u8]) -> Option<Battery> {
    let (percent, charging) = match feature {
        0x1004 => (a[0], matches!(a[2], 1 | 2)),
        // While it charges, this one does not say how full it is.
        0x1000 => match a[2] {
            0 => (a[0], false),
            3 => (100, false),
            _ => return None,
        },
        0x1001 => {
            let full = a[2] & 0x87 == 0x81;
            (if full { 100 } else { lithium(u16::from_be_bytes([a[0], a[1]])) }, a[2] & 0x87 == 0x80)
        }
        _ => return None,
    };
    // Some devices only know levels like "good", and send 0 here.
    (percent > 0 || feature == 0x1001).then_some(Battery { percent: percent.min(100), charging })
}

/// About how full a lithium battery at so many millivolts is.
fn lithium(mv: u16) -> u8 {
    const CURVE: [(u16, u16); 7] = [(3500, 0), (3680, 10), (3750, 30), (3800, 48), (3900, 65), (4000, 82), (4170, 100)];
    let above = CURVE.iter().position(|&(v, _)| v > mv).unwrap_or(CURVE.len());
    match above {
        0 => 0,
        7 => 100,
        n => {
            let ((v0, p0), (v1, p1)) = (CURVE[n - 1], CURVE[n]);
            (p0 + (mv - v0) * (p1 - p0) / (v1 - v0)) as u8
        }
    }
}

/// What to do about a wheel Windows has no force feedback for.
fn advice(vid: u16) -> NoForceFeedback {
    let driver = match vid {
        LOGITECH => "Logitech G HUB",
        0x0eb7 => "the Fanatec driver",
        0x044f => "the Thrustmaster driver",
        _ => {
            let advice = "Install the driver from the wheel's maker on this computer, then connect the wheel again.";
            return NoForceFeedback { driver: None, advice: advice.into() };
        }
    };
    NoForceFeedback { driver: Some(driver.into()), advice: format!("Install {driver} on this computer, then connect the wheel again.") }
}

#[cfg(windows)]
pub use imp::{lineage, node, instances, wide, strings, path, part, look, Part, Pipe, Place, Watch, interfaces, parts, preparsed};

/// The numbers in a `vendor:product` id.
pub fn numbers(id: &str) -> Option<(u16, u16)> {
    let (v, p) = id.split_once(':')?;
    Some((u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p, 16).ok()?))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::{
        fs::File,
        io,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        ptr,
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::core::GUID;
    use windows_sys::Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_DRP_ADDRESS, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_Registry_PropertyW,
                CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CM_Get_Parent,
                CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
            },
            HumanInterfaceDevice::{
                GUID_DEVINTERFACE_HID, HIDP_CAPS, HIDP_LINK_COLLECTION_NODE, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps,
                HidP_GetLinkCollectionNodes,
            },
        },
        Foundation::{GetLastError, ERROR_IO_PENDING, ERROR_SUCCESS, HANDLE},
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile},
        System::{
            IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        },
    };

    /// How old an answer may get.
    const FRESH: Duration = Duration::from_secs(120);
    /// Windows needs a moment to set a device up after it is plugged in.
    const SETTING_UP: Duration = Duration::from_secs(3);
    pub(super) const ANSWER: Duration = Duration::from_millis(500);

    /// Where a device is.
    #[derive(Clone)]
    pub enum Place {
        /// At this port of the virtual hub, plugged in from a relay.
        Port(u32),
        /// Plugged into this computer, by Windows' name for it.
        Instance(String),
    }

    #[derive(Default)]
    struct Seen {
        battery: Option<Battery>,
        /// Whether it has force feedback; None when that is not known, or it is no wheel.
        feedback: Option<bool>,
        due: Option<Instant>,
        busy: bool,
    }

    /// What was last read from one device. Reading takes up to seconds, so it happens on the side.
    #[derive(Clone, Default)]
    pub struct Watch(Arc<Mutex<Seen>>);

    impl Watch {
        /// Its battery, and what to do when it is a wheel without force feedback.
        pub fn get(&self, place: &Place, id: &str, wheel: bool) -> (Option<Battery>, Option<NoForceFeedback>) {
            let Some((vid, pid)) = numbers(id) else {
                return (None, None);
            };
            let mut seen = self.0.lock().unwrap();
            if !seen.busy && seen.due.is_none_or(|at| Instant::now() >= at) {
                seen.busy = true;
                let (all, place) = (self.0.clone(), place.clone());
                thread::spawn(move || {
                    let parts = parts(&place, vid);
                    let battery = battery(vid, pid, &parts).or_else(|| battery::get(&place, vid, pid, &parts));
                    let feedback = (wheel && !parts.is_empty()).then(|| feedback(vid, pid, &parts)).flatten();
                    let mut seen = all.lock().unwrap();
                    // A mouse that sleeps does not answer; its battery is about what it was.
                    seen.battery = battery.or(seen.battery);
                    seen.feedback = feedback;
                    seen.due = Some(Instant::now() + if parts.is_empty() { SETTING_UP } else { FRESH });
                    seen.busy = false;
                });
            }
            (seen.battery, (seen.feedback == Some(false)).then(|| advice(vid)))
        }
    }

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// The strings in a list where each ends with a NUL.
    pub fn strings(list: &[u16]) -> Vec<String> {
        list.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }

    pub fn node(instance_id: &str) -> Option<u32> {
        let (id, mut node) = (wide(instance_id), 0);
        // SAFETY: `id` is NUL-terminated.
        (unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(node)
    }

    /// A device's name, and those of what it is part of or plugged into, up to the computer.
    pub fn lineage(mut node: u32) -> Vec<(u32, String)> {
        let mut all = Vec::new();
        loop {
            // The longest name Windows gives (MAX_DEVICE_ID_LEN), and its NUL.
            let mut buf = [0u16; 201];
            // SAFETY: `buf` holds as many characters as it says.
            if unsafe { CM_Get_Device_IDW(node, buf.as_mut_ptr(), buf.len() as u32, 0) } != CR_SUCCESS {
                return all;
            }
            all.push((node, strings(&buf).concat().to_ascii_uppercase()));
            let mut parent = 0;
            // SAFETY: a plain out-parameter.
            if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
                return all;
            }
            node = parent;
        }
    }

    /// The port of its hub a device is at.
    fn address(node: u32) -> Option<u32> {
        let (mut value, mut len) = (0u32, 4u32);
        // SAFETY: `value` holds the `len` bytes it says.
        let r = unsafe { CM_Get_DevNode_Registry_PropertyW(node, CM_DRP_ADDRESS, ptr::null_mut(), (&raw mut value).cast(), &mut len, 0) };
        (r == CR_SUCCESS).then_some(value)
    }

    fn is_at(place: &Place, vid: u16, lineage: &[(u32, String)]) -> bool {
        match place {
            Place::Instance(id) => lineage.iter().any(|(_, name)| name.eq_ignore_ascii_case(id)),
            // A virtual hub hangs off a controller that Windows calls ROOT\..., not PCI\...
            Place::Port(port) => lineage.windows(3).any(|w| {
                w[0].1.starts_with(&format!("USB\\VID_{vid:04X}")) && w[1].1.starts_with("USB\\ROOT_HUB") && w[2].1.starts_with("ROOT\\") && address(w[0].0) == Some(*port)
            }),
        }
    }

    /// One thing Windows made of a device: each kind of report a device has gets its own.
    pub struct Part {
        pub name: String,
        pub path: String,
        /// What the device calls itself.
        pub product: String,
        pub page: u16,
        pub usage: u16,
        /// The length of its longest reports, the number in front included.
        pub input: usize,
        pub output: usize,
        /// Usage pages of the collections in its reports.
        pages: Vec<u16>,
    }

    pub fn parts(place: &Place, vid: u16) -> Vec<Part> {
        present("HID", place, vid).into_iter().filter_map(part).collect()
    }

    /// Paths to a device's driver through its interface `class`. An Xbox 360 controller has the one
    /// for XInput itself, newer ones have it on the HID device Windows makes of them.
    pub fn interfaces(place: &Place, vid: u16, class: &GUID) -> Vec<String> {
        ["USB", "HID"].iter().flat_map(|branch| present(branch, place, vid)).filter_map(|id| path(&id, class)).collect()
    }

    /// What Windows made of the device at `place` in one branch ("HID", "USB") of its device tree.
    fn present(branch: &str, place: &Place, vid: u16) -> Vec<String> {
        instances(branch, CM_GETIDLIST_FILTER_ENUMERATOR).unwrap_or_default().into_iter()
            .filter(|id| node(id).is_some_and(|n| is_at(place, vid, &lineage(n)))).collect()
    }

    pub fn instances(branch: &str, kind: u32) -> Option<Vec<String>> {
        let (filter, flags, mut len) = (wide(branch), kind | CM_GETIDLIST_FILTER_PRESENT, 0);
        // SAFETY: `filter` is NUL-terminated.
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), flags) } != CR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` characters.
        if unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), buf.as_mut_ptr(), len, flags) } != CR_SUCCESS {
            return None;
        }
        Some(strings(&buf))
    }

    pub fn path(name: &str, class: &GUID) -> Option<String> {
        let (id, mut len) = (wide(name), 0);
        // SAFETY: `id` is NUL-terminated.
        if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, class, id.as_ptr(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } != CR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` characters.
        if unsafe { CM_Get_Device_Interface_ListW(class, id.as_ptr(), buf.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } != CR_SUCCESS {
            return None;
        }
        strings(&buf).into_iter().next()
    }

    /// Asking for no access works even for keyboards, which Windows keeps to itself.
    pub fn look(path: &str) -> Option<File> {
        File::options().access_mode(0).share_mode(3).open(path).ok()
    }

    /// What Windows understood of a device's report descriptor, for whoever frees it.
    pub fn preparsed(path: &str) -> Option<isize> {
        let (f, mut data) = (look(path)?, 0);
        // SAFETY: `f` is open.
        unsafe { HidD_GetPreparsedData(f.as_raw_handle(), &mut data) }.then_some(data)
    }

    pub fn part(name: String) -> Option<Part> {
        let path = path(&name, &GUID_DEVINTERFACE_HID)?;
        let data = preparsed(&path)?;
        let mut caps = HIDP_CAPS::default();
        // SAFETY: `data` came from HidD_GetPreparsedData.
        let ok = unsafe { HidP_GetCaps(data, &mut caps) } == HIDP_STATUS_SUCCESS;
        let mut nodes = vec![HIDP_LINK_COLLECTION_NODE::default(); usize::from(caps.NumberLinkCollectionNodes)];
        let mut count = nodes.len() as u32;
        // SAFETY: `nodes` holds `count` of them.
        if !ok || unsafe { HidP_GetLinkCollectionNodes(nodes.as_mut_ptr(), &mut count, data) } != HIDP_STATUS_SUCCESS {
            nodes.clear();
        }
        // SAFETY: not used after this.
        unsafe { HidD_FreePreparsedData(data) };
        // The longest name a USB device has, and a NUL.
        let mut product = [0u16; 127];
        if let Some(f) = look(&path) {
            // SAFETY: `product` is as long as it says.
            unsafe { HidD_GetProductString(f.as_raw_handle(), product.as_mut_ptr().cast(), size_of_val(&product) as u32) };
        }
        ok.then(|| Part {
            name: name.to_ascii_uppercase(),
            path,
            product: strings(&product).into_iter().next().unwrap_or_default(),
            page: caps.UsagePage,
            usage: caps.Usage,
            input: usize::from(caps.InputReportByteLength),
            output: usize::from(caps.OutputReportByteLength),
            pages: nodes.iter().map(|n| n.LinkUsagePage).collect(),
        })
    }

    /// A way to a device that gives up when it does not answer.
    pub struct Pipe(File);

    impl Pipe {
        pub fn borrow(path: &str, write: bool) -> io::Result<Self> {
            // Keep new readers out when Windows permits it. An existing shared
            // handle (including the system driver) can prevent exclusive access.
            match File::options().read(true).write(write).share_mode(0).custom_flags(FILE_FLAG_OVERLAPPED).open(path) {
                Ok(f) => Ok(Self(f)),
                Err(e) if e.raw_os_error() == Some(32) => Self::open(path,write),
                Err(e) => Err(e),
            }
        }

        pub fn open(path: &str, write: bool) -> io::Result<Self> {
            File::options().read(true).write(write).share_mode(3).custom_flags(FILE_FLAG_OVERLAPPED).open(path).map(Self)
        }

        /// Waits for what `start` began, and gives up on it after `limit`.
        fn finish(&self, limit: Duration, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> io::Result<usize> {
            let (handle, mut state, mut n) = (self.0.as_raw_handle(), OVERLAPPED::default(), 0);
            // SAFETY: `state`, and the buffer `start` uses, outlive the operation: it has ended, or
            // was cancelled and waited for, before this returns.
            unsafe {
                if start(handle, &mut state) == 0 && GetLastError() != ERROR_IO_PENDING {
                    return Err(io::Error::last_os_error());
                }
                if GetOverlappedResultEx(handle, &state, &mut n, limit.as_millis() as u32, 0) == 0 {
                    let e = io::Error::last_os_error();
                    CancelIoEx(handle, &state);
                    GetOverlappedResult(handle, &state, &mut n, 1);
                    return Err(e);
                }
            }
            Ok(n as usize)
        }

        pub fn handle(&self) -> HANDLE {
            self.0.as_raw_handle()
        }

        /// Asks its driver something of the driver's own.
        pub fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
            // SAFETY: both are as long as they say; see `finish`.
            self.finish(ANSWER, |h, state| unsafe {
                DeviceIoControl(h, code, input.as_ptr().cast(), input.len() as u32, output.as_mut_ptr().cast(), output.len() as u32, ptr::null_mut(), state)
            })
        }

        pub fn read(&self, buf: &mut [u8], limit: Duration) -> io::Result<usize> {
            // SAFETY: `buf` is as long as it says; see `finish`.
            self.finish(limit, |h, state| unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, ptr::null_mut(), state) })
        }

        pub fn write(&self, data: &[u8]) -> io::Result<usize> {
            // SAFETY: `data` is as long as it says; see `finish`.
            self.finish(ANSWER, |h, state| unsafe { WriteFile(h, data.as_ptr(), data.len() as u32, ptr::null_mut(), state) })
        }

        fn ask(&self, question: [u8; 20]) -> Option<Vec<u8>> {
            self.write(&question).ok()?;
            let end = Instant::now() + ANSWER;
            let mut buf = [0; 20];
            loop {
                let n = self.read(&mut buf, end.checked_duration_since(Instant::now())?).ok()?;
                if let Some(answer) = hidpp_answer(&question, &buf[..n]) {
                    return answer.map(<[u8]>::to_vec);
                }
            }
        }
    }

    fn battery(vid: u16, pid: u16, parts: &[Part]) -> Option<Battery> {
        match vid {
            SONY => parts.iter().filter(|p| p.input == 64).find_map(|p| {
                let mut report = [0; 64];
                let n = Pipe::open(&p.path, false).ok()?.read(&mut report, ANSWER).ok()?;
                playstation(pid, &report[..n])
            }),
            LOGITECH => parts.iter().filter(|p| matches!(p.page, 0xff00 | 0xff43) && p.input == 20 && p.output == 20).find_map(|p| {
                let pipe = Pipe::open(&p.path, true).ok()?;
                // A receiver's devices are numbered; everything else is itself.
                let devices = if pid >> 8 == 0xc5 { 1..=6 } else { 0xff..=0xff };
                devices.into_iter().find_map(|index| {
                    for (feature, function) in HIDPP_BATTERY {
                        // No answer: nobody there, or asleep. 0: it does not have this feature.
                        let at = pipe.ask(hidpp_question(index, 0, 0, feature.to_be_bytes()))?[0];
                        if at != 0 {
                            return hidpp_battery(feature, &pipe.ask(hidpp_question(index, at, function, [0; 2]))?);
                        }
                    }
                    None
                })
            }),
            _ => None,
        }
    }

    /// Games get force feedback from the driver a wheel's maker registers with DirectInput, or from
    /// Windows itself when the wheel follows the USB standard for it (usage page 0x0f). Wheels in
    /// Xbox mode have ways of their own.
    fn feedback(vid: u16, pid: u16, parts: &[Part]) -> Option<bool> {
        if parts.iter().any(|p| p.name.contains("&IG_")) {
            return None;
        }
        let key = wide(&format!(r"SYSTEM\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_{vid:04X}&PID_{pid:04X}\OEMForceFeedback"));
        let value = wide("CLSID");
        // SAFETY: both names are NUL-terminated; no buffer asks only whether the value is there.
        let registered = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) } == ERROR_SUCCESS;
        Some(registered || parts.iter().any(|p| p.page == 0x0f || p.pages.contains(&0x0f)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(percent: u8, charging: bool) -> Option<Battery> {
        Some(Battery { percent, charging })
    }

    #[test]
    fn controllers_say_how_full_they_are() {
        let report = |i: usize, v: u8| {
            let mut r = [0; 64];
            (r[0], r[i]) = (1, v);
            r
        };
        let dualsense = |v| playstation(0x0ce6, &report(53, v));
        assert_eq!(dualsense(0x07), at(75, false));
        assert_eq!(dualsense(0x14), at(45, true));
        assert_eq!(dualsense(0x0a), at(100, false));
        assert_eq!(dualsense(0x2a), at(100, false));
        assert_eq!(dualsense(0xf0), None);
        let dualshock = |v| playstation(0x09cc, &report(30, v));
        assert_eq!(dualshock(0x03), at(35, false));
        assert_eq!(dualshock(0x13), at(35, true));
        assert_eq!(dualshock(0x1b), at(100, false));
        assert_eq!(dualshock(0x1e), None);
        let mut off = report(30, 3);
        off[31] = 4;
        assert_eq!(playstation(0x0ba0, &off), None, "the adapter, with no controller on");
        assert_eq!(playstation(0x0ce6, &[1; 10]), None);
        assert_eq!(playstation(0x0268, &report(53, 7)), None);
    }

    #[test]
    fn logitech_devices_answer() {
        let q = hidpp_question(1, 0, 0, [0x10, 0x04]);
        assert_eq!(q[..6], [0x11, 1, 0, 0x0a, 0x10, 0x04]);
        let mut r = [0; 20];
        r[..5].copy_from_slice(&[0x11, 1, 0, 0x0a, 8]);
        assert_eq!(hidpp_answer(&q, &r).unwrap().unwrap()[0], 8);
        r[3] = 0x01;
        assert_eq!(hidpp_answer(&q, &r), None, "an answer to another program");
        r[..6].copy_from_slice(&[0x11, 1, 0xff, 0, 0x0a, 6]);
        assert_eq!(hidpp_answer(&q, &r), Some(None));

        assert_eq!(hidpp_battery(0x1004, &[81, 8, 0]), at(81, false));
        assert_eq!(hidpp_battery(0x1004, &[81, 8, 1]), at(81, true));
        assert_eq!(hidpp_battery(0x1004, &[0, 4, 0]), None, "it only knows levels");
        assert_eq!(hidpp_battery(0x1000, &[50, 20, 0]), at(50, false));
        assert_eq!(hidpp_battery(0x1000, &[0, 0, 1]), None);
        assert_eq!(hidpp_battery(0x1000, &[0, 0, 3]), at(100, false));
        let volts = |mv: u16, state| hidpp_battery(0x1001, &[(mv >> 8) as u8, mv as u8, state]);
        assert_eq!(volts(3400, 0), at(0, false));
        assert_eq!(volts(3750, 0), at(30, false));
        assert_eq!(volts(3850, 0x80), at(56, true));
        assert_eq!(volts(4300, 0x81), at(100, false));
    }

    #[test]
    fn force_feedback_advice_names_what_to_install() {
        assert_eq!(advice(0x046d).advice, "Install Logitech G HUB on this computer, then connect the wheel again.");
        assert_eq!(advice(0x346e).driver, None);
    }
}
