//! The HID collections below a Bluetooth radio share an address, including
//! Bluetooth LE devices whose individual services have different instance IDs.

pub fn address(id: &str) -> Option<String> {
    let id = id.to_ascii_uppercase();
    if !id.starts_with("BTHENUM\\") && !id.starts_with("BTHLEDEVICE\\") && !id.starts_with("BTHLE\\") {
        return None;
    }
    let raw = id.split("DEV_").skip(1).chain(id.rsplit('&')).find_map(|s| {
        let n = s.bytes().take_while(u8::is_ascii_hexdigit).count();
        (n == 12 && s[..n] != *"000000000000").then(|| &s[..n])
    })?;
    Some((0..12).step_by(2).map(|i| &raw[i..i + 2]).collect::<Vec<_>>().join(":"))
}

// XUSB presents buttons and signed axes, including an inverted Y axis. Map
// those back to the sparse Bluetooth gamepad layout the receivers recognize.
pub fn xbox_input(state: &[u8]) -> Option<[u8; 17]> {
    let mut r = [0; 17];
    if state.len() < 23 {
        return None;
    }
    r[0] = 1;
    let word = |i| u16::from_le_bytes([state[i], state[i + 1]]);
    for (i, j) in [(1, 15), (3, 17), (5, 19), (7, 21)] {
        let v = word(j) ^ if i == 3 || i == 7 { 0x7fff } else { 0x8000 };
        r[i..i + 2].copy_from_slice(&v.to_le_bytes());
    }
    for (i, j) in [(9, 13), (11, 14)] {
        let v = (u16::from(state[j]) << 2) | u16::from(state[j] >> 6);
        r[i..i + 2].copy_from_slice(&v.to_le_bytes());
    }
    let buttons = word(11);
    r[13] = match buttons & 15 {
        1 => 1,
        9 => 2,
        8 => 3,
        10 => 4,
        2 => 5,
        6 => 6,
        4 => 7,
        5 => 8,
        _ => 0,
    };
    let mut mask = 0u16;
    for (from, to) in [(12, 0), (13, 1), (14, 3), (15, 4), (8, 6), (9, 7), (5, 10), (4, 11), (10, 12), (6, 13), (7, 14)] {
        mask |= ((buttons >> from) & 1) << to;
    }
    r[14..16].copy_from_slice(&mask.to_le_bytes());
    Some(r)
}

pub fn xbox_descriptor() -> Vec<u8> {
    // What a current controller says of itself, short of the Share button, which XUSB leaves out.
    // Report 1: four sticks, the left and right trigger, hat, buttons and a reserved byte.
    // Report 3: motor mask, four strengths, duration, delay and repeat count.
    hex::decode(concat!(
        "05010905a1018501150026ffff7510950409300931093209358102",
        "050209c509c426ff03950281020501093915012508750495018142750495018103",
        "05091901290f150025017501950f8102750195098103",
        "8503050f0921150026ff00750895089102c0"
    ))
    .unwrap()
}

pub fn motors(out: &[u8]) -> Option<[u8; 5]> {
    let [3, enabled, left_trigger, right_trigger, left, right, ..] = out else { return None };
    // XUSB has no way to the motors in the triggers, so the grips shake for them.
    let of = |bit: u8, x: &u8| if enabled & bit != 0 { x.min(&100) } else { &0 }.to_owned();
    let scale = |x: u8| (u16::from(x) * 255 / 100) as u8;
    Some([0, 0, scale(of(2, left).max(of(8, left_trigger))), scale(of(1, right).max(of(4, right_trigger))), 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_comes_from_a_bluetooth_parent() {
        assert_eq!(address(r"BTHENUM\Dev_123456789abc\7&0&0").as_deref(), Some("12:34:56:78:9A:BC"));
        assert_eq!(address(r"BTHLEDEVICE\{00001812}_Dev_123456789abc&0000\1").as_deref(), Some("12:34:56:78:9A:BC"));
        assert_eq!(
            address(r"BTHENUM\{1124}\8&00000000&0&123456789abc_C00000000").as_deref(),
            Some("12:34:56:78:9A:BC")
        );
        assert!(address(r"USB\Dev_123456789abc").is_none());
    }
    #[test]
    fn xusb_back_to_bluetooth() {
        let mut state = [0; 29];
        state[11..15].copy_from_slice(&[26, 64, 0, 255]);
        state[17..19].copy_from_slice(&32767i16.to_le_bytes());
        let r = xbox_input(&state).unwrap();
        assert_eq!(r[1..5], [0, 128, 0, 0]);
        assert_eq!(r[11..], [255, 3, 4, 8, 8, 0]);
        assert_eq!(motors(&[3, 15, 0, 0, 100, 0, 255, 0, 235]), Some([0, 0, 255, 0, 2]));
        assert_eq!(motors(&[3, 4, 100, 100, 100, 0, 255, 0, 235]), Some([0, 0, 0, 255, 2]), "only the right trigger");
        assert!(crate::hid::numbered(&xbox_descriptor()));
    }

    /// The bit each usage of report 1 starts at, and its size.
    fn places(descriptor: &[u8]) -> Vec<(usize, usize, usize, usize)> {
        let (mut page, mut size, mut count, mut at, mut usages, mut range) = (0, 0, 0, 8, Vec::new(), None);
        let (mut found, mut bytes) = (Vec::new(), descriptor.iter().copied());
        while let Some(prefix) = bytes.next() {
            let n = [0, 1, 2, 4][usize::from(prefix & 3)];
            let v = bytes.by_ref().take(n).enumerate().fold(0, |v, (i, b)| v | usize::from(b) << (8 * i));
            match prefix & !3 {
                0x04 => page = v,
                0x08 => usages.push(v),
                0x18 => range = Some(v),
                0x74 => size = v,
                0x94 => count = v,
                0x84 if v != 1 => return found,
                0x80 => {
                    for i in 0..count {
                        let usage = range.map(|r| r + i).or_else(|| usages.get(i).copied());
                        found.extend(usage.filter(|_| v & 1 == 0).map(|u| (page, u, at + i * size, size)));
                    }
                    at += count * size;
                    (usages, range) = (Vec::new(), None);
                }
                0xa0 => (usages, range) = (Vec::new(), None),
                _ => {}
            }
        }
        found
    }

    #[test]
    fn the_descriptor_says_where_the_controls_are() {
        let mut state = [0; 29];
        // The left trigger, A, Menu and the Xbox button.
        state[13] = 255;
        state[11..13].copy_from_slice(&0x1410u16.to_le_bytes());
        let r = xbox_input(&state).unwrap();
        let all = places(&xbox_descriptor());
        let value = |page, usage| {
            let &(_, _, at, size) = all.iter().find(|p| (p.0, p.1) == (page, usage)).unwrap();
            (0..size).fold(0u32, |v, i| v | u32::from(r[(at + i) / 8] >> ((at + i) % 8) & 1) << i)
        };
        // Brake is the left trigger and Accelerator the right one.
        assert_eq!([value(2, 0xc5), value(2, 0xc4), value(1, 0x30), value(1, 0x35), value(1, 0x39)], [1023, 0, 0x8000, 0x7fff, 0]);
        let held: Vec<_> = (1..=15).filter(|&b| value(9, b) == 1).collect();
        assert_eq!(held, [1, 12, 13]);
    }
}
