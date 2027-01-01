//! One forwarded device per Bluetooth address, with a reader per input collection.

use super::{bluetooth::*, descriptor::Layout, *};
use crate::{
    winhid::{self, Pipe},
    winpad::{XUSB, XUSB_GET_STATE, XUSB_SET_STATE},
};
use anyhow::{Context, ensure};
use std::{
    collections::BTreeMap,
    net::Shutdown,
    os::windows::io::AsRawHandle,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::CM_GETIDLIST_FILTER_ENUMERATOR, HumanInterfaceDevice::*},
    System::IO::DeviceIoControl,
};

#[derive(Default, Debug, Clone)]
pub(crate) struct Device {
    pub parent: String,
    pub blocked: Option<String>,
    parts: Vec<(String, Layout)>,
    xbox: Option<String>,
}

// IOCTL_HID_GET_COLLECTION_INFORMATION and IOCTL_HID_GET_COLLECTION_DESCRIPTOR
// from hidclass.h. Asking for no access also works for keyboards and mice.
fn describe(path: &str) -> Option<(u16, u16, Layout)> {
    let f = winhid::look(path)?;
    let mut info = HID_COLLECTION_INFORMATION::default();
    let mut n = 0;
    // SAFETY: both calls are synchronous, have no input and use owned output
    // buffers of the indicated lengths. The second size is bounded before allocation.
    unsafe {
        if DeviceIoControl(
            f.as_raw_handle(),
            0xb01a8,
            ptr::null(),
            0,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            &mut n,
            ptr::null_mut(),
        ) == 0
            || !(44..=1024 * 1024).contains(&info.DescriptorSize)
        {
            return None;
        }
        let mut bytes = vec![0u8; info.DescriptorSize as usize];
        if DeviceIoControl(
            f.as_raw_handle(),
            0xb0193,
            ptr::null(),
            0,
            bytes.as_mut_ptr().cast(),
            info.DescriptorSize,
            &mut n,
            ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        Some((info.VendorID, info.ProductID, descriptor::rebuild(&bytes)?))
    }
}

#[cfg(test)]
pub fn check_descriptor(path: &str) {
    let (_, _, layout) = describe(path).expect("read HID collection");
    assert_eq!(layout.lengths.get(&(0, 0)), Some(&17));
    assert_eq!(layout.lengths.get(&(1, 0)), Some(&17));
    assert!(!numbered(&layout.descriptor));
}

pub fn list(_: &Path) -> Vec<Paired> {
    let mut devices = BTreeMap::<String, Vec<_>>::new();
    for id in winhid::instances("HID", CM_GETIDLIST_FILTER_ENUMERATOR).unwrap_or_default() {
        let Some(n) = winhid::node(&id) else { continue };
        let chain = winhid::lineage(n);
        let Some((addr, parent)) = chain.iter().rev().find_map(|(_, name)| Some((address(name)?, name.clone()))) else {
            continue;
        };
        let Some(part) = winhid::part(id) else { continue };
        let mut attr = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let Some(f) = winhid::look(&part.path) else { continue };
        // SAFETY: lookup handle and initialized output record.
        if !unsafe { HidD_GetAttributes(f.as_raw_handle(), &mut attr) } {
            continue;
        }
        let xbox = (attr.VendorID == 0x045e && part.name.contains("&IG_"))
            .then(|| chain.iter().find_map(|(_, id)| winhid::path(id, &XUSB)))
            .flatten();
        devices.entry(addr).or_default().push((part, attr, parent, xbox));
    }
    devices
        .into_iter()
        .filter_map(|(addr, mut parts)| {
            parts.sort_by_key(|(p, _, _, _)| (p.page != 1 || !matches!(p.usage, 4 | 5 | 8), p.name.clone()));
            let (first, attr, parent, _) = parts.first()?;
            let (vid, pid) = (attr.VendorID, attr.ProductID);
            let mut info = Info {
                name: first.product.clone(),
                uniq: addr.to_ascii_lowercase(),
                bus: BUS_BLUETOOTH,
                vid,
                pid,
                country: 0,
                descriptor: String::new(),
            };
            if info.name.is_empty() {
                info.name = "Bluetooth input device".into();
            }
            let mut device = Device {
                parent: parent.clone(),
                ..Default::default()
            };
            let mut joined = Layout::default();
            for (part, _, _, xbox) in parts {
                if let Some(path) = xbox {
                    device.xbox = Some(path);
                    device.parts.clear();
                    joined.descriptor = xbox_descriptor();
                    device.blocked = None;
                    break;
                }
                if part.page == 1 && matches!(part.usage, 2 | 6) {
                    device.blocked = Some("Windows keeps Bluetooth keyboards and mice for this computer".into());
                }
                let Some((_, _, layout)) = describe(&part.path) else {
                    device
                        .blocked
                        .get_or_insert_with(|| "Windows did not provide a usable HID report layout".into());
                    continue;
                };
                if joined.join(&layout).is_none() {
                    device
                        .blocked
                        .get_or_insert_with(|| "This device has overlapping or oversized HID reports".into());
                }
                device.parts.push((part.path, layout));
            }
            if device.xbox.is_none() && !device.parts.iter().any(|(_, l)| l.longest[0] > 0) {
                device.blocked.get_or_insert_with(|| "Windows provides no input reports for this device".into());
            }
            info.descriptor = hex::encode(joined.descriptor);
            Some(Paired {
                busid: format!("bt-{}", info.uniq.replace(':', "")),
                info,
                windows: device,
                hidraw: PathBuf::new(),
                sysfs: PathBuf::new(),
            })
        })
        .collect()
}

struct Channel<'a> {
    pipe: Pipe,
    layout: Option<&'a Layout>,
}

impl Channel<'_> {
    fn input(&self, running: &AtomicBool, w: &Mutex<impl Write>) -> io::Result<()> {
        let mut buf = vec![0; self.layout.map_or(29, |l| l.longest[0])];
        let mut last = None;
        while running.load(Ordering::Acquire) {
            if let Some(l) = self.layout {
                let n = match self.pipe.read(&mut buf, Duration::from_millis(250)) {
                    Err(e) if e.raw_os_error() == Some(258) => continue,
                    n => n?,
                };
                if n == 0 {
                    break;
                }
                if let Some(r) = l.input(&buf[..n]) {
                    send(&mut *w.lock().unwrap(), INPUT, r)?;
                }
            } else {
                let n = self.pipe.control(XUSB_GET_STATE, &[1, 1, 0], &mut buf)?;
                let Some(r) = xbox_input(&buf[..n]) else { break };
                if last != Some(r) {
                    send(&mut *w.lock().unwrap(), INPUT, &r)?;
                    last = Some(r);
                }
                thread::sleep(Duration::from_millis(4));
            }
        }
        Ok(())
    }

    fn output(&self, report: &[u8]) -> io::Result<()> {
        if let Some(l) = self.layout {
            let mut out = vec![0; l.longest[1]];
            let offset = usize::from(l.lengths.contains_key(&(1, 0)));
            out.get_mut(offset..offset + report.len())
                .ok_or(io::ErrorKind::InvalidInput)?
                .copy_from_slice(report);
            self.pipe.write(&out)?;
        } else {
            let cmd = motors(report).ok_or(io::ErrorKind::InvalidInput)?;
            self.pipe.control(XUSB_SET_STATE, &cmd, &mut [])?;
        }
        Ok(())
    }
}

fn control(parts: &[Channel], get: bool, p: &[u8]) -> Option<Vec<u8>> {
    let (id, kind) = (p[4], *[2u8, 1, 0].get(p[5] as usize)?);
    let ch = parts.iter().find(|c| c.layout.is_some_and(|l| l.lengths.contains_key(&(kind, id))))?;
    let layout = ch.layout?;
    let n = *layout.lengths.get(&(kind, id))?;
    let mut buf = vec![0; layout.longest[kind as usize]];
    buf[0] = id;
    if !get {
        let data = &p[6..];
        if data.is_empty() || data.len() > n || data[0] != id {
            return None;
        }
        buf[..data.len()].copy_from_slice(data);
    }
    let h = ch.pipe.handle();
    let size = buf.len() as u32;
    // SAFETY: each HID call takes the full report size for this collection,
    // with an ID that belongs to it. The buffer stays live for the call.
    let ok = unsafe {
        match (get, kind) {
            (true, 2) => HidD_GetFeature(h, buf.as_mut_ptr().cast(), size),
            (true, 0) => HidD_GetInputReport(h, buf.as_mut_ptr().cast(), size),
            (false, 2) => HidD_SetFeature(h, buf.as_ptr().cast(), size),
            (false, 1) => HidD_SetOutputReport(h, buf.as_ptr().cast(), size),
            _ => false,
        }
    };
    buf.truncate(if get { n } else { 0 });
    ok.then_some(buf)
}

pub fn lend(dev: &Paired, mut r: impl Read, mut w: impl Write + Send, stop: TcpStream) -> Result<()> {
    let device = &dev.windows;
    let open = || -> Result<Vec<Channel<'_>>> {
        if let Some(why) = &device.blocked {
            bail!("{why}");
        }
        if let Some(path) = &device.xbox {
            return Ok(vec![Channel {
                pipe: Pipe::open(path, true)?,
                layout: None,
            }]);
        }
        device
            .parts
            .iter()
            .map(|(path, l)| {
                let write = l.longest[1] > 0 || l.longest[2] > 0;
                let pipe = Pipe::borrow(path, write).context("Close programs using the Bluetooth device on the sender and try again")?;
                Ok(Channel { pipe, layout: Some(l) })
            })
            .collect()
    };
    let channels = open().inspect_err(|e| {
        let _ = refuse(&mut w, &format!("{e:#}"));
    })?;
    ensure!(!channels.is_empty(), "No Bluetooth reports");
    send(&mut w, CREATE, &serde_json::to_vec(&dev.info)?)?;
    let w = Mutex::new(w);
    let running = AtomicBool::new(true);
    thread::scope(|scope| {
        for ch in &channels {
            if ch.layout.is_some_and(|l| l.longest[0] == 0) {
                continue;
            }
            scope.spawn(|| {
                crate::net::hurry();
                let _ = ch.input(&running, &w);
                let _ = stop.shutdown(Shutdown::Both);
            });
        }
        crate::net::hurry();
        let result = (|| -> Result<()> {
            while let Ok((kind, p)) = recv(&mut r) {
                match kind {
                    OUTPUT if p.len() >= 2 => {
                        let takes = |ch: &&Channel| ch.layout.is_none_or(|l| l.lengths.contains_key(&(1, p[1])) || l.lengths.contains_key(&(1, 0)));
                        // One report the device does not take is no reason to take the device away.
                        if let Some(ch) = channels.iter().find(takes) {
                            let _ = ch.output(&p[1..]);
                        }
                    }
                    GET | SET if p.len() >= 6 => {
                        let mut reply = p[..4].to_vec();
                        if let Some(data) = control(&channels, kind == GET, &p) {
                            reply.extend([0, 0]);
                            reply.extend(data);
                        } else {
                            reply.extend(5u16.to_be_bytes());
                        }
                        send(&mut *w.lock().unwrap(), if kind == GET { GET_REPLY } else { SET_REPLY }, &reply)?;
                    }
                    _ => bail!("Unknown Bluetooth frame"),
                }
            }
            Ok(())
        })();
        running.store(false, Ordering::Release);
        let _ = stop.shutdown(Shutdown::Both);
        if device.xbox.is_some() {
            let _ = channels[0].output(&[3, 15, 0, 0, 0, 0]);
        }
        result
    })
}
