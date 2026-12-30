//! Report formats from Linux hid-nintendo, hid-steam, hid-corsair-void,
//! hid-steelseries and hid-steelseries-arctis. Windows includes a zero byte
//! for devices without report IDs.

use super::Battery;

pub fn switch(vid: u16, pid: u16) -> bool {
    vid == 0x057e && matches!(pid, 0x2006 | 0x2007 | 0x2009 | 0x200e)
}

#[derive(Clone, Copy)]
enum Protocol {
    Switch,
    Steam,
    Void,
    Rival,
    Arctis1,
    Arctis9,
    Nova(bool),
}

impl Protocol {
    fn for_part(vid: u16, pid: u16, name: &str) -> Option<Self> {
        match (vid, pid) {
            _ if switch(vid, pid) => Some(Self::Switch),
            (0x28de, 0x1142) => Some(Self::Steam),
            (0x1b1c, 0x0a0c | 0x0a2b | 0x1b23 | 0x1b25 | 0x1b27 | 0x0a14 | 0x0a16 | 0x0a1a | 0x0a51 | 0x0a55 | 0x0a75) => Some(Self::Void),
            (0x1038, 0x12c2) if name.contains("&MI_00") => Some(Self::Arctis9),
            (0x1038, p) if name.contains("&MI_03") => match p {
                0x1830 => Some(Self::Rival),
                0x12b6 => Some(Self::Arctis1),
                0x2202 | 0x2206 | 0x22a4 | 0x223a | 0x227a => Some(Self::Nova(true)),
                0x2253 | 0x22a1 | 0x22a7 | 0x22a5 | 0x22a9 | 0x227e | 0x2258 | 0x229e | 0x22ad => Some(Self::Nova(false)),
                _ => None,
            },
            _ => None,
        }
    }

    fn request(self) -> &'static [u8] {
        match self {
            Self::Switch | Self::Steam => &[],
            Self::Void => &[0xc9, 0x64],
            Self::Rival => &[0, 0xaa, 1],
            Self::Arctis1 => &[6, 0x12],
            Self::Arctis9 => &[0, 0x20],
            Self::Nova(_) => &[0, 0xb0],
        }
    }

    fn read(self, report: &[u8]) -> Option<Battery> {
        let (percent, charging) = match (self, report) {
            (Self::Switch, [0x21 | 0x30 | 0x31, _, b, ..]) if b >> 5 <= 4 => ((b >> 5) * 25, b & 16 != 0),
            (Self::Steam, [0, 1, 0, 4, 11, ..]) if report.len() == 65 => (report[15], false),
            (Self::Void, [0x64, _, b, 177, state @ 1..=5, ..]) => (b & 127, *state == 5),
            (Self::Rival, [0, b, 0, c, tail @ ..]) if tail.iter().all(|&x| x == 0) => (*b, *c != 0),
            (Self::Arctis1, [6, 0x12, online, b, ..]) if *online != 1 && report.len() >= 8 => (*b, false),
            (Self::Arctis9, [0, 0xaa, 1, _, b, c, ..]) => (((u16::from(b.saturating_sub(100).min(54)) * 100) / 54) as u8, *c == 1),
            (Self::Nova(levels), [0, 0xb0, 3, b, c, ..]) => (if levels { b.checked_mul(25)? } else { *b }, *c == 1),
            _ => return None,
        };
        (percent <= 100).then_some(Battery { percent, charging })
    }
}

fn percent(raw: u32, min: i32, max: i32) -> Option<u8> {
    let (n, low, high) = (i64::from(raw), i64::from(min), i64::from(max));
    (high > low && (low..=high).contains(&n)).then(|| ((n - low) * 100 / (high - low)) as u8)
}

#[cfg(windows)]
pub use imp::get;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{
        winhid::{imp::ANSWER, Part, Pipe, Place, interfaces, preparsed},
        winpad::{XUSB, XUSB_GET_STATE},
    };
    use std::time::{Duration, Instant};
    use windows_sys::Win32::{Devices::HumanInterfaceDevice::*, UI::Input::XboxController::*};

    pub fn get(place: &Place, vid: u16, pid: u16, parts: &[Part]) -> Option<Battery> {
        interfaces(place, vid, &XUSB)
            .iter()
            .find_map(|p| xbox(p))
            .or_else(|| parts.iter().find_map(standard))
            .or_else(|| parts.iter().find_map(|part| vendor(vid, pid, part)))
    }

    fn xbox(path: &str) -> Option<Battery> {
        // XInput numbers controllers globally, XUSB numbers them within an adapter.
        // Match a unique current state. Two indistinguishable pads must not trade batteries.
        let pipe = Pipe::open(path, true).ok()?;
        (0..4).find_map(|slot| {
            let mut raw = [0; 29];
            if pipe.control(XUSB_GET_STATE, &[1, 1, slot], &mut raw).ok()? < 23 {
                return None;
            }
            let mut matching = (0..4).filter(|&i| {
                let mut s = XINPUT_STATE::default();
                // SAFETY: XInput writes one state.
                if unsafe { XInputGetState(i, &mut s) } != 0 {
                    return false;
                }
                let g = s.Gamepad;
                let axis = |j| i16::from_le_bytes([raw[j], raw[j + 1]]);
                g.wButtons == (u16::from_le_bytes([raw[11], raw[12]]) & !0x400)
                    && [g.bLeftTrigger, g.bRightTrigger] == raw[13..15]
                    && [g.sThumbLX, g.sThumbLY, g.sThumbRX, g.sThumbRY] == [axis(15), axis(17), axis(19), axis(21)]
            });
            let i = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            let mut b = XINPUT_BATTERY_INFORMATION::default();
            // SAFETY: XInput writes one battery record.
            if unsafe { XInputGetBatteryInformation(i, BATTERY_DEVTYPE_GAMEPAD, &mut b) } != 0
                || !matches!(b.BatteryType, BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH)
            {
                return None;
            }
            Some(Battery {
                percent: *[5, 25, 60, 100].get(usize::from(b.BatteryLevel))?,
                charging: false,
            })
        })
    }

    fn vendor(vid: u16, pid: u16, part: &Part) -> Option<Battery> {
        let protocol = Protocol::for_part(vid, pid, &part.name)?;
        let q = protocol.request();
        if part.input == 0 || (!q.is_empty() && (part.page < 0xff00 || q.len() > part.output)) {
            return None;
        }
        let pipe = Pipe::open(&part.path, !q.is_empty()).ok()?;
        if !q.is_empty() {
            let mut out = vec![0; part.output];
            out[..q.len()].copy_from_slice(q);
            // SAFETY: send a full report on the collection that owns it.
            if !unsafe { HidD_SetOutputReport(pipe.handle(), out.as_ptr().cast(), out.len() as u32) } {
                return None;
            }
        }
        let until = Instant::now()
            + if matches!(protocol, Protocol::Steam) {
                Duration::from_secs(12)
            } else {
                ANSWER
            };
        let mut buf = vec![0; part.input];
        loop {
            let n = pipe.read(&mut buf, until.checked_duration_since(Instant::now())?).ok()?;
            if let Some(b) = protocol.read(&buf[..n]) {
                return Some(b);
            }
        }
    }

    fn standard(p: &Part) -> Option<Battery> {
        let data = preparsed(&p.path)?;
        let mut caps = HIDP_CAPS::default();
        // SAFETY: data belongs to this collection until freed below.
        let result = if unsafe { HidP_GetCaps(data, &mut caps) } == HIDP_STATUS_SUCCESS {
            [
                (HidP_Input, caps.NumberInputValueCaps, caps.InputReportByteLength),
                (HidP_Feature, caps.NumberFeatureValueCaps, caps.FeatureReportByteLength),
            ]
            .into_iter()
            .find_map(|(kind, mut n, len)| {
                let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
                // SAFETY: values holds n records of the requested kind.
                if n == 0 || len == 0 || unsafe { HidP_GetValueCaps(kind, values.as_mut_ptr(), &mut n, data) } != HIDP_STATUS_SUCCESS {
                    return None;
                }
                values.iter().find_map(|v| {
                    // SAFETY: IsRange selects the active field.
                    let usage = unsafe { if v.IsRange { v.Anonymous.Range.UsageMin } else { v.Anonymous.NotRange.Usage } };
                    if !matches!((v.UsagePage, usage), (6, 0x20) | (0x85, 0x64..=0x66)) {
                        return None;
                    }
                    let f = Pipe::open(&p.path, false).ok()?;
                    let mut buf = vec![0; len as usize];
                    buf[0] = v.ReportID;
                    if kind == HidP_Input {
                        let until = Instant::now() + ANSWER;
                        loop {
                            let n = f.read(&mut buf, until.checked_duration_since(Instant::now())?).ok()?;
                            if n == buf.len() && buf[0] == v.ReportID {
                                break;
                            }
                        }
                    } else {
                        // SAFETY: the feature report is sized from this collection's caps.
                        if !unsafe { HidD_GetFeature(f.handle(), buf.as_mut_ptr().cast(), len as u32) } {
                            return None;
                        }
                    }
                    let read = |page, u, link| {
                        let mut raw = 0;
                        // SAFETY: report and preparsed data are from the same collection.
                        (unsafe { HidP_GetUsageValue(kind, page, link, u, &mut raw, data, buf.as_ptr(), len as u32) } == HIDP_STATUS_SUCCESS).then_some(raw)
                    };
                    let raw = read(v.UsagePage, usage, v.LinkCollection)?;
                    let max = if usage == 0x66 {
                        i32::try_from(read(0x85, 0x67, 0)?).ok()?
                    } else {
                        v.LogicalMax
                    };
                    Some(Battery {
                        percent: percent(raw, v.LogicalMin, max)?,
                        charging: read(0x85, 0x44, 0) == Some(1),
                    })
                })
            })
        } else {
            None
        };
        // SAFETY: no references escape.
        unsafe { HidD_FreePreparsedData(data) };
        result
    }
}

#[test]
fn rejects_stale_and_unrelated_reports() {
    assert_eq!(percent(128, 0, 255), Some(50));
    assert_eq!(percent(101, 0, 100), None);
    assert!(Protocol::for_part(0x1038, 0x1830, "MI_01").is_none());
    assert!(Protocol::for_part(0x1038, 1, "&MI_03").is_none());
    assert!(Protocol::Void.read(&[0x64, 0, 90, 0, 5]).is_none());
    assert_eq!(Protocol::Void.read(&[0x64, 0, 0xd0, 177, 5]).unwrap().percent, 80);
    assert_eq!(Protocol::Switch.read(&[0x30, 0, 0x70]).unwrap().percent, 75);
    assert!(Protocol::Rival.read(&[0, 55, 0, 0, 1]).is_none());
    assert_eq!(Protocol::Nova(true).read(&[0, 0xb0, 3, 3, 0]).unwrap().percent, 75);
    let mut steam = [0; 65];
    steam[..5].copy_from_slice(&[0, 1, 0, 4, 11]);
    steam[15] = 62;
    assert_eq!(Protocol::Steam.read(&steam).unwrap().percent, 62);
}
