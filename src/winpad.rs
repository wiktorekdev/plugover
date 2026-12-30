//! The window's input test on Windows, as `inputs` is on Linux: what the controls of a game device
//! plugged in here read right now, and how often it reports. Its HID reports say so, except for
//! Xbox controllers, whose driver Windows asks on its own (HID mixes their triggers into one).
#![cfg_attr(not(windows), allow(dead_code))]

use crate::api::Axis;

/// Linux's code for an axis, by HID usage page and usage, as its generic HID driver has it.
fn axis_code(page: u16, usage: u16) -> Option<u16> {
    Some(match (page, usage) {
        (1, 0x30..=0x38) => usage - 0x30,
        (1, 0x39) => HAT,
        // Simulation controls: rudder, throttle, accelerator, brake, steering.
        (2, 0xba) => 7,
        (2, 0xbb) => 6,
        (2, 0xc4) => 9,
        (2, 0xc5) => 10,
        (2, 0xc8) => 8,
        _ => return None,
    })
}

const HAT: u16 = 16;

/// Linux's code for button `n` (from 1) of a gamepad or of any other game device.
fn button_code(gamepad: bool, n: u16) -> u16 {
    match n - 1 {
        i @ 0..=15 => if gamepad { 0x130 + i } else { 0x120 + i },
        i => 0x2c0 + i - 16,
    }
}

/// Sony's controllers number their buttons and axes their own way: square first, and the right
/// stick where others have triggers.
fn sony_button(n: u16) -> u16 {
    const CODES: [u16; 13] = [0x134, 0x130, 0x131, 0x133, 0x136, 0x137, 0x138, 0x139, 0x13a, 0x13b, 0x13d, 0x13e, 0x13c];
    CODES.get(usize::from(n) - 1).copied().unwrap_or(0x2c0 + n)
}

fn sony_axis(code: u16) -> u16 {
    match code {
        2 => 3,
        5 => 4,
        3 => 2,
        4 => 5,
        c => c,
    }
}

/// Where a hat points, right and down being positive. Its values go around clockwise from up;
/// anything outside its range is the middle.
fn hat(value: i32, min: i32, max: i32) -> [i32; 2] {
    if !(min..=max).contains(&value) {
        return [0, 0];
    }
    let eighth = if max - min == 3 { (value - min) * 2 } else { value - min };
    [[0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1]].get(eighth as usize).copied().unwrap_or([0, 0])
}

/// The state Windows' Xbox driver answers with: its axes and the buttons held, as Linux names them.
fn xbox(state: &[u8; 29]) -> (Vec<Axis>, Vec<u16>) {
    let word = |i: usize| [state[i], state[i + 1]];
    let buttons = u16::from_le_bytes(word(11));
    let stick = |code, i: usize, up: bool| {
        let v = i32::from(i16::from_le_bytes(word(i)));
        Axis { code, value: if up { (-v).min(32767) } else { v }, min: -32768, max: 32767 }
    };
    let trigger = |code, i: usize| Axis { code, value: state[i].into(), min: 0, max: 255 };
    let pair = |code, less: u16, more: u16| Axis { code, value: i32::from(buttons & more != 0) - i32::from(buttons & less != 0), min: -1, max: 1 };
    let axes = vec![stick(0, 15, false), stick(1, 17, true), trigger(2, 13), stick(3, 19, false), stick(4, 21, true), trigger(5, 14), pair(HAT, 4, 8), pair(HAT + 1, 1, 2)];
    (axes, XBOX.iter().filter(|(bit, _)| buttons & bit != 0).map(|&(_, code)| code).collect())
}

/// Bits of the buttons in that state: A, B, X, Y, bumpers, View, Menu, Xbox, stick presses.
const XBOX: [(u16, u16); 11] = [
    (0x1000, 0x130), (0x2000, 0x131), (0x4000, 0x134), (0x8000, 0x133), (0x100, 0x136), (0x200, 0x137), (0x20, 0x13a), (0x10, 0x13b), (0x400, 0x13c), (0x40, 0x13d), (0x80, 0x13e),
];

/// The report that makes a controller from Sony rumble, `len` long as Windows wants them.
fn sony_rumble(pid: u16, len: usize, strength: u8) -> Option<Vec<u8>> {
    let start: &[u8] = match pid {
        0x0ce6 | 0x0df2 => &[0x02, 0x03, 0, strength, strength],
        0x05c4 | 0x09cc | 0x0ba0 => &[0x05, 0x01, 0, 0, strength, strength],
        _ => return None,
    };
    let mut report = vec![0; len];
    report.get_mut(..start.len())?.copy_from_slice(start);
    Some(report)
}

// Nintendo's 320 Hz and 160 Hz pair. The amplitude steps are logarithmic.
// Round down to the requested strength, including at the 15 percent limit.
fn switch_rumble(len: usize, level: u8, counter: u8) -> Option<Vec<u8>> {
    let steps = [0u16,10,12,14,17,20,24,28,33,40,47,56,67,80,95,112,117,123,128,134,140,146];
    let code = steps.iter().rposition(|&a| a <= u16::from(level)*10)? as u8;
    let motor = [0, 1 + code*2, 0x40 | (code & 1) << 7, 0x40 + code/2];
    let mut report = vec![0; len];
    report.get_mut(..2)?.copy_from_slice(&[0x10, counter & 15]);
    report.get_mut(2..6)?.copy_from_slice(&motor);
    report.get_mut(6..10)?.copy_from_slice(&motor);
    Some(report)
}

#[cfg(windows)]
mod force;

#[cfg(windows)]
pub use imp::{Controls, XUSB, XUSB_GET_STATE, XUSB_SET_STATE};

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{
        api::InputNode,
        winhid::{self, Part, Pipe, Place, SONY},
    };
    use anyhow::{Context, Result, bail, ensure};
    use std::{
        collections::{HashMap, VecDeque},
        sync::{Arc, Mutex, Weak},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::{
        Win32::Devices::HumanInterfaceDevice::{
            HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidD_FreePreparsedData, HidD_GetInputReport, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetUsageValue,
            HidP_GetUsages, HidP_GetValueCaps, HidP_Input, HidP_MaxUsageListLength,
        },
        core::GUID,
    };

    /// Reading stops when nobody asked for this long.
    const IDLE: Duration = Duration::from_secs(3);
    /// How long one call to `measure` listens, as on Linux.
    const SLICE: Duration = Duration::from_millis(200);
    pub const XUSB: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
    pub const XUSB_GET_STATE: u32 = 0x8000_e00c;
    pub const XUSB_SET_STATE: u32 = 0x8000_a010;

    struct Value {
        page: u16,
        usage: u16,
        group: u16,
        report: u8,
        bits: u16,
        min: i32,
        max: i32,
        code: u16,
    }

    /// What a device's reports mean, as Windows understood them.
    struct Meaning {
        data: isize,
        input: usize,
        gamepad: bool,
        values: Vec<Value>,
        /// Numbers of its buttons, from 1.
        buttons: Vec<u16>,
    }

    impl Drop for Meaning {
        fn drop(&mut self) {
            // SAFETY: from HidD_GetPreparsedData, and not used after this.
            unsafe { HidD_FreePreparsedData(self.data) };
        }
    }

    impl Meaning {
        fn of(part: &Part) -> Option<Self> {
            let data = winhid::preparsed(&part.path)?;
            let mut m = Meaning { data, input: part.input, gamepad: part.usage == 5, values: Vec::new(), buttons: Vec::new() };
            let mut caps = HIDP_CAPS::default();
            // SAFETY: `data` came from HidD_GetPreparsedData.
            if unsafe { HidP_GetCaps(data, &mut caps) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            let mut values = vec![HIDP_VALUE_CAPS::default(); usize::from(caps.NumberInputValueCaps)];
            let mut n = caps.NumberInputValueCaps;
            // SAFETY: `values` holds `n` of them.
            if n > 0 && unsafe { HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, data) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            for v in &values {
                // SAFETY: `IsRange` says which one it is.
                let usages = unsafe { if v.IsRange { v.Anonymous.Range.UsageMin..=v.Anonymous.Range.UsageMax } else { v.Anonymous.NotRange.Usage..=v.Anonymous.NotRange.Usage } };
                for usage in usages {
                    let Some(mut code) = axis_code(v.UsagePage, usage) else { continue };
                    // A second slider gets the next free place, as on Linux.
                    while m.values.iter().any(|o| o.code == code) {
                        code += 1;
                    }
                    // A maximum of 0xffff written in two bytes reads as -1.
                    let max = if v.LogicalMax < v.LogicalMin { ((1i64 << v.BitSize.min(31)) - 1) as i32 } else { v.LogicalMax };
                    m.values.push(Value { page: v.UsagePage, usage, group: v.LinkCollection, report: v.ReportID, bits: v.BitSize, min: v.LogicalMin, max, code });
                }
            }
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); usize::from(caps.NumberInputButtonCaps)];
            let mut n = caps.NumberInputButtonCaps;
            // SAFETY: `buttons` holds `n` of them.
            if n > 0 && unsafe { HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut n, data) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            for b in buttons.iter().filter(|b| b.UsagePage == 9) {
                // SAFETY: `IsRange` says which one it is.
                let numbers = unsafe { if b.IsRange { b.Anonymous.Range.UsageMin..=b.Anonymous.Range.UsageMax } else { b.Anonymous.NotRange.Usage..=b.Anonymous.NotRange.Usage } };
                m.buttons.extend(numbers.filter(|n| *n > 0));
            }
            m.buttons.sort_unstable();
            m.buttons.dedup();
            Some(m)
        }

        fn value(&self, v: &Value, report: &[u8]) -> Option<i32> {
            let mut raw = 0;
            // SAFETY: `report` is as long as it says.
            if unsafe { HidP_GetUsageValue(HidP_Input, v.page, v.group, v.usage, &mut raw, self.data, report.as_ptr(), report.len() as u32) } != HIDP_STATUS_SUCCESS {
                return None;
            }
            let unused = 32 - u32::from(v.bits.clamp(1, 32));
            Some(if v.min < 0 { (raw << unused) as i32 >> unused } else { raw as i32 })
        }

        fn pressed(&self, report: &[u8]) -> Vec<u16> {
            // SAFETY: `data` came from HidD_GetPreparsedData.
            let mut n = unsafe { HidP_MaxUsageListLength(HidP_Input, 9, self.data) };
            let mut list = vec![0u16; n as usize];
            // SAFETY: `list` holds `n`, and `report` is as long as it says; it is only read.
            let r = unsafe { HidP_GetUsages(HidP_Input, 9, 0, list.as_mut_ptr(), &mut n, self.data, report.as_ptr().cast_mut(), report.len() as u32) };
            list.truncate(if r == HIDP_STATUS_SUCCESS { n as usize } else { 0 });
            list
        }
    }

    #[derive(Default)]
    struct Heard {
        /// The last report of each number.
        reports: HashMap<u8, Vec<u8>>,
        times: VecDeque<Instant>,
        gone: bool,
    }

    /// A game device's part, being read for as long as this lives.
    struct Node {
        part: Part,
        meaning: Meaning,
        xbox: Option<String>,
        force: Option<&'static str>,
        heard: Mutex<Heard>,
    }

    impl Node {
        fn open(place: &Place, vid: u16, part: Part) -> Option<Arc<Self>> {
            let meaning = Meaning::of(&part)?;
            if meaning.values.is_empty() && meaning.buttons.is_empty() {
                return None;
            }
            let xbox = if part.name.contains("&IG_") { winhid::interfaces(place, vid, &XUSB).into_iter().next() } else { None };
            let force = if xbox.is_none() { force::feedback(&part.path) } else { None };
            let node = Arc::new(Node { part, meaning, xbox, force, heard: Mutex::default() });
            let weak = Arc::downgrade(&node);
            thread::spawn(move || listen(&weak));
            Some(node)
        }

        fn state(&self, vid: u16, pid: u16) -> Result<InputNode> {
            let heard = self.heard.lock().unwrap();
            ensure!(!heard.gone, "Device disconnected");
            let mut node = InputNode { feedback: None, name: self.part.product.clone(), axes: Vec::new(), buttons: Vec::new(), pressed: Vec::new() };
            if let Some(path) = &self.xbox {
                drop(heard);
                let mut state = [0; 29];
                Pipe::open(path, true)?.control(XUSB_GET_STATE, &[1, 1, 0], &mut state)?;
                (node.axes, node.pressed) = xbox(&state);
                node.buttons = XBOX.map(|(_, code)| code).to_vec();
                node.buttons.sort_unstable();
                node.feedback = Some("rumble".into());
                return Ok(node);
            }
            let sony = vid == SONY && sony_rumble(pid, 64, 0).is_some();
            for v in &self.meaning.values {
                let value = heard.reports.get(&v.report).and_then(|r| self.meaning.value(v, r));
                if v.code == HAT {
                    let at = value.map_or([0, 0], |value| hat(value, v.min, v.max));
                    node.axes.extend([0, 1].map(|i| Axis { code: HAT + i, value: at[usize::from(i)], min: -1, max: 1 }));
                    continue;
                }
                let code = if sony { sony_axis(v.code) } else { v.code };
                // Before its first report: sticks and wheels are in the middle, the rest at 0.
                let rest = if matches!(code, 0 | 1 | 3 | 4 | 8) { ((i64::from(v.min) + i64::from(v.max)) / 2) as i32 } else { 0.clamp(v.min, v.max) };
                node.axes.push(Axis { code, value: value.unwrap_or(rest), min: v.min, max: v.max });
            }
            node.axes.sort_by_key(|a| a.code);
            let code = |n: u16| if sony { sony_button(n) } else { button_code(self.meaning.gamepad, n) };
            node.buttons = self.meaning.buttons.iter().copied().map(code).collect();
            node.pressed = heard.reports.values().flat_map(|r| self.meaning.pressed(r)).map(code).collect();
            let switch = winhid::battery::switch(vid, pid) && self.part.output >= 10;
            node.feedback = if sony || switch { Some("rumble".into()) } else { self.force.map(str::to_owned) };
            Ok(node)
        }
    }

    fn listen(node: &Weak<Node>) {
        let Some(n) = node.upgrade() else { return };
        let pipe = Pipe::open(&n.part.path, false);
        let mut buf = vec![0; n.meaning.input];
        // A wheel reports when something moves; until then, ask how it stands.
        if let Ok(pipe) = &pipe {
            let mut numbers: Vec<u8> = n.meaning.values.iter().map(|v| v.report).collect();
            numbers.dedup();
            for number in numbers {
                buf[0] = number;
                // SAFETY: `buf` is as long as it says.
                if unsafe { HidD_GetInputReport(pipe.handle(), buf.as_mut_ptr().cast(), buf.len() as u32) } {
                    n.heard.lock().unwrap().reports.insert(number, buf.clone());
                }
            }
        }
        drop(n);
        loop {
            let got = pipe.as_ref().map_err(|e| e.kind()).and_then(|p| p.read(&mut buf, SLICE).map_err(|e| e.kind()));
            let now = Instant::now();
            let Some(n) = node.upgrade() else { return };
            let mut heard = n.heard.lock().unwrap();
            match got {
                Ok(len) if len > 0 => {
                    heard.reports.insert(buf[0], buf[..len].to_vec());
                    if heard.times.len() == 4096 {
                        heard.times.pop_front();
                    }
                    heard.times.push_back(now);
                }
                Ok(_) | Err(std::io::ErrorKind::TimedOut) => {}
                Err(_) => {
                    heard.gone = true;
                    return;
                }
            }
        }
    }

    struct Session {
        nodes: Vec<Arc<Node>>,
        asked: Instant,
    }

    /// The input test of one device plugged in here.
    #[derive(Clone, Default)]
    pub struct Controls(Arc<Mutex<Option<Session>>>);

    impl Controls {
        fn nodes(&self, port: u32, vid: u16) -> Vec<Arc<Node>> {
            let mut session = self.0.lock().unwrap();
            if let Some(s) = &mut *session {
                s.asked = Instant::now();
                return s.nodes.clone();
            }
            let place = Place::Port(port);
            // Joysticks, gamepads and multi-axis controllers.
            let games = winhid::parts(&place, vid).into_iter().filter(|p| p.page == 1 && matches!(p.usage, 4 | 5 | 8));
            let nodes: Vec<_> = games.filter_map(|p| Node::open(&place, vid, p)).collect();
            // Windows may still be setting it up.
            if !nodes.is_empty() {
                *session = Some(Session { nodes: nodes.clone(), asked: Instant::now() });
                let all = Arc::downgrade(&self.0);
                thread::spawn(move || loop {
                    thread::sleep(IDLE);
                    let Some(all) = all.upgrade() else { return };
                    let mut session = all.lock().unwrap();
                    if session.as_ref().is_none_or(|s| s.asked.elapsed() > IDLE) {
                        *session = None;
                        return;
                    }
                });
            }
            nodes
        }

        pub fn read(&self, port: u32, id: (u16, u16)) -> Result<Vec<InputNode>> {
            self.nodes(port, id.0).iter().map(|n| n.state(id.0, id.1)).collect()
        }

        /// The milliseconds between reports over one `SLICE`.
        pub fn measure(&self, port: u32, id: (u16, u16), node: usize) -> Result<Vec<f64>> {
            let nodes = self.nodes(port, id.0);
            let n = nodes.get(node).context("Controller disconnected")?;
            let start = Instant::now();
            thread::sleep(SLICE);
            let heard = n.heard.lock().unwrap();
            ensure!(!heard.gone, "Device disconnected");
            let times: Vec<_> = heard.times.iter().filter(|t| **t >= start).collect();
            Ok(times.windows(2).map(|w| (*w[1] - *w[0]).as_secs_f64() * 1000.0).collect())
        }

        pub fn pulse(&self, port: u32, id: (u16, u16), node: usize, level: u8) -> Result<()> {
            static ACTIVE: Mutex<()> = Mutex::new(());
            let _guard = ACTIVE.try_lock().ok().context("Wait for the current test to finish")?;
            ensure!((1..=15).contains(&level), "Choose a strength from 1 to 15%");
            let strength = (u16::from(level) * 255 / 100) as u8;
            let nodes = self.nodes(port, id.0);
            let n = nodes.get(node).context("Controller disconnected")?;
            let send: Box<dyn Fn(u8) -> Result<()>> = if let Some(path) = &n.xbox {
                let pipe = Pipe::open(path, true)?;
                Box::new(move |s| Ok(pipe.control(XUSB_SET_STATE, &[0, 0, s, s, 2], &mut []).map(drop)?))
            } else if winhid::battery::switch(id.0, id.1) && n.part.output >= 10 {
                use std::sync::atomic::{AtomicU8, Ordering};
                static SEQ: AtomicU8 = AtomicU8::new(0);
                let pipe = Pipe::open(&n.part.path, true)?;
                Box::new(move |s| {
                    let report = switch_rumble(n.part.output, if s == 0 { 0 } else { level }, SEQ.fetch_add(1, Ordering::Relaxed)).context("Invalid rumble report length")?;
                    Ok(pipe.write(&report).map(drop)?)
                })
            } else if id.0 == SONY && sony_rumble(id.1, n.part.output, 0).is_some() {
                let pipe = Pipe::open(&n.part.path, true)?;
                Box::new(move |s| {
                    let report = sony_rumble(id.1, n.part.output, s).context("This controller has no supported feedback effect")?;
                    Ok(pipe.write(&report).map(drop)?)
                })
            } else if n.force.is_some() {
                let result = force::pulse(&n.part.path, level);
                thread::sleep(Duration::from_millis(820));
                return result;
            } else {
                bail!("This controller has no supported feedback effect")
            };
            let start = send(strength);
            if start.is_ok() { thread::sleep(Duration::from_millis(180)); }
            let stop = send(0);
            start?;
            stop?;
            thread::sleep(Duration::from_millis(820));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_rumble_has_a_neutral_stop() {
        assert_eq!(&switch_rumble(64, 15, 17).unwrap()[..10], &[16, 1, 0, 43, 192, 74, 0, 43, 192, 74]);
        assert_eq!(&switch_rumble(10, 0, 2).unwrap()[..], &[16, 2, 0, 1, 64, 64, 0, 1, 64, 64]);
        assert!(switch_rumble(9, 1, 3).is_none());
    }

    #[test]
    fn controls_get_the_codes_linux_gives_them() {
        assert_eq!([(1, 0x30), (1, 0x35), (1, 0x36), (1, 0x39), (2, 0xc4), (0xff00, 0x30)].map(|(p, u)| axis_code(p, u)), [Some(0), Some(5), Some(6), Some(16), Some(9), None]);
        assert_eq!([button_code(true, 1), button_code(false, 1), button_code(false, 17)], [0x130, 0x120, 0x2c0]);
        // Square, cross, PS; the triggers are Rx and Ry, the right stick Z and Rz.
        assert_eq!([1, 2, 13].map(sony_button), [0x134, 0x130, 0x13c]);
        assert_eq!([0, 1, 2, 3, 4, 5, 16].map(sony_axis), [0, 1, 3, 2, 5, 4, 16]);
    }

    #[test]
    fn hats_point_where_they_are_pushed() {
        assert_eq!([0, 2, 5, 8].map(|v| hat(v, 0, 7)), [[0, -1], [1, 0], [-1, 1], [0, 0]]);
        assert_eq!([1, 8, 0].map(|v| hat(v, 1, 8)), [[0, -1], [-1, -1], [0, 0]]);
        assert_eq!([0, 1, 3, 15].map(|v| hat(v, 0, 3)), [[0, -1], [1, 0], [-1, 0], [0, 0]], "four ways only");
    }

    #[test]
    fn xbox_controllers_read_like_on_linux() {
        let mut state = [0; 29];
        // X and D-pad right held, left trigger all the way, left stick up and right.
        state[11..13].copy_from_slice(&(0x4000u16 | 8).to_le_bytes());
        state[13] = 255;
        state[15..17].copy_from_slice(&32767i16.to_le_bytes());
        state[17..19].copy_from_slice(&32767i16.to_le_bytes());
        state[21..23].copy_from_slice(&(-32768i16).to_le_bytes());
        let (axes, pressed) = xbox(&state);
        let at = |code| axes.iter().find(|a| a.code == code).unwrap().value;
        assert_eq!([0, 1, 2, 3, 4, 5, 16, 17].map(at), [32767, -32767, 255, 0, 32767, 0, 1, 0]);
        assert_eq!(pressed, [0x134], "the left button");
    }

    #[test]
    fn only_controllers_that_rumble_get_a_report() {
        assert_eq!(sony_rumble(0x0ce6, 48, 9).unwrap()[..6], [2, 3, 0, 9, 9, 0]);
        assert_eq!(sony_rumble(0x09cc, 32, 9).unwrap()[..6], [5, 1, 0, 0, 9, 9]);
        assert_eq!(sony_rumble(0x0268, 48, 9), None);
        assert_eq!(sony_rumble(0x0ce6, 0, 9), None);
    }
}
