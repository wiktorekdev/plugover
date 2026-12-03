//! The page's input test: what the controls of a game device plugged in here read right now,
//! straight from its input nodes. Keyboards and mice are left out; their keys are nobody's
//! business but the typist's.

use crate::api::{Axis, InputNode};
use anyhow::{Context, Result};
use std::{
    fs::{self, File},
    io,
    os::fd::AsRawFd,
    path::Path,
};

/// Every game-control node of the device on `busid` (see `route::events`).
pub fn read(sys: &Path, busid: &str, port: u32, devid: u32) -> Result<Vec<InputNode>> {
    crate::route::events(sys, busid, port, devid)
        .into_iter()
        .filter(|(_, dev)| crate::route::game(dev) && !accelerometer(dev))
        .map(|(node, dev)| {
            let f = File::open(&node).with_context(|| match fs::metadata(&node) {
                Ok(_) => format!("cannot read {} (plugover setup --host lets you)", node.display()),
                Err(_) => format!("{} is gone", node.display()),
            })?;
            let (abs, key) = (crate::route::bitmap(&dev, "abs"), crate::route::bitmap(&dev, "key"));
            let axes = (0..=0x3f).filter(|&a| crate::route::has(&abs, a)).map(|a| axis(&f, a)).collect::<io::Result<_>>()?;
            let buttons: Vec<u16> = (0x100..0x300).filter(|&b| crate::route::has(&key, b)).collect();
            let down = keys_down(&f)?;
            let pressed = buttons.iter().copied().filter(|&b| down[usize::from(b / 8)] >> (b % 8) & 1 == 1).collect();
            let name = fs::read_to_string(dev.join("name")).unwrap_or_default().trim().to_string();
            Ok(InputNode { name, axes, buttons, pressed })
        })
        .collect()
}

/// A pad's motion sensors (INPUT_PROP_ACCELEROMETER): numbers that never sit still, and nothing a
/// person checks by hand.
fn accelerometer(dev: &Path) -> bool {
    let props = fs::read_to_string(dev.join("properties")).unwrap_or_default();
    u64::from_str_radix(props.trim(), 16).is_ok_and(|p| p >> 6 & 1 == 1)
}

/// `_IOR('E', nr, len)`.
fn ior(nr: u16, len: usize) -> libc::c_ulong {
    (2 << 30) | ((len as libc::c_ulong) << 16) | ((b'E' as libc::c_ulong) << 8) | libc::c_ulong::from(nr)
}

/// EVIOCGKEY: which keys and buttons are down, a bitmap of KEY_MAX (0x2ff) + 1 bits.
pub fn keys_down(f: &File) -> io::Result<[u8; 0x300 / 8]> {
    let mut bits = [0u8; 0x300 / 8];
    // SAFETY: the request encodes the buffer's length, which the kernel fills at most.
    let n = unsafe { libc::ioctl(f.as_raw_fd(), ior(0x18, bits.len()) as libc::Ioctl, bits.as_mut_ptr()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(bits) }
}

/// EVIOCGABS: one axis's value and range (`struct input_absinfo`: value, minimum, maximum,
/// fuzz, flat, resolution).
fn axis(f: &File, code: u16) -> io::Result<Axis> {
    let mut info = [0i32; 6];
    // SAFETY: the request encodes the struct's size, which the kernel fills.
    let n = unsafe { libc::ioctl(f.as_raw_fd(), ior(0x40 + code, size_of_val(&info)) as libc::Ioctl, info.as_mut_ptr()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Axis { code, value: info[0], min: info[1], max: info[2] })
}
