//! The window's input test: what the controls of a game device plugged in here read right now,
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
                Ok(_) => format!(
                    "cannot read {} (plugover setup --receiver lets you)",
                    node.display()
                ),
                Err(_) => format!("{} is gone", node.display()),
            })?;
            let (abs, key) = (
                crate::route::bitmap(&dev, "abs"),
                crate::route::bitmap(&dev, "key"),
            );
            let axes = (0..=0x3f)
                .filter(|&a| crate::route::has(&abs, a))
                .map(|a| axis(&f, a))
                .collect::<io::Result<_>>()?;
            let buttons: Vec<u16> = (0x100..0x300)
                .filter(|&b| crate::route::has(&key, b))
                .collect();
            let swapped = xbox_driver(&dev);
            let down = keys_down(&f)?;
            let pressed = buttons
                .iter()
                .copied()
                .filter(|&b| down[usize::from(b / 8)] >> (b % 8) & 1 == 1)
                .map(|b| match b {
                    0x133 if swapped => 0x134,
                    0x134 if swapped => 0x133,
                    b => b,
                })
                .collect();
            let name = fs::read_to_string(dev.join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            Ok(InputNode {
                feedback: feedback(&dev).map(str::to_string),
                name,
                axes,
                buttons,
                pressed,
            })
        })
        .collect()
}

/// Whether an Xbox driver runs the device: these report X, the left button, as BTN_X, whose number
/// is that of the upper one (BTN_NORTH), and Y the other way around.
fn xbox_driver(dev: &Path) -> bool {
    fs::canonicalize(dev.join("device/driver")).is_ok_and(|d| {
        d.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.starts_with("xpad") || n.starts_with("xone")
        })
    })
}

/// A pad's motion sensors (INPUT_PROP_ACCELEROMETER): numbers that never sit still, and nothing a
/// person checks by hand.
fn accelerometer(dev: &Path) -> bool {
    let props = fs::read_to_string(dev.join("properties")).unwrap_or_default();
    u64::from_str_radix(props.trim(), 16).is_ok_and(|p| p >> 6 & 1 == 1)
}

/// `_IOR('E', nr, len)`.
fn ior(nr: u16, len: usize) -> libc::c_ulong {
    (2 << 30)
        | ((len as libc::c_ulong) << 16)
        | ((b'E' as libc::c_ulong) << 8)
        | libc::c_ulong::from(nr)
}

/// EVIOCGKEY: which keys and buttons are down, a bitmap of KEY_MAX (0x2ff) + 1 bits.
pub fn keys_down(f: &File) -> io::Result<[u8; 0x300 / 8]> {
    let mut bits = [0u8; 0x300 / 8];
    // SAFETY: the request encodes the buffer's length, which the kernel fills at most.
    let n = unsafe {
        libc::ioctl(
            f.as_raw_fd(),
            ior(0x18, bits.len()) as libc::Ioctl,
            bits.as_mut_ptr(),
        )
    };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(bits)
    }
}

/// EVIOCGABS: one axis's value and range (`struct input_absinfo`: value, minimum, maximum,
/// fuzz, flat, resolution).
fn axis(f: &File, code: u16) -> io::Result<Axis> {
    let mut info = [0i32; 6];
    // SAFETY: the request encodes the struct's size, which the kernel fills.
    let n = unsafe {
        libc::ioctl(
            f.as_raw_fd(),
            ior(0x40 + code, size_of_val(&info)) as libc::Ioctl,
            info.as_mut_ptr(),
        )
    };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Axis {
        code,
        value: info[0],
        min: info[1],
        max: info[2],
    })
}

fn game_node(
    sys: &Path,
    busid: &str,
    port: u32,
    devid: u32,
    index: usize,
) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    crate::route::events(sys, busid, port, devid)
        .into_iter()
        .filter(|(_, dev)| crate::route::game(dev) && !accelerometer(dev))
        .nth(index)
        .context("Controller disconnected")
}

/// How long one call to `measure` listens. The window asks again and again.
const SLICE: std::time::Duration = std::time::Duration::from_millis(200);

/// The milliseconds between input reports (SYN_REPORT, at kernel timestamps) over one `SLICE`.
/// evdev can suppress unchanged samples, so this is the report rate under movement.
pub fn measure(
    sys: &Path,
    busid: &str,
    port: u32,
    devid: u32,
    index: usize,
) -> Result<Vec<f64>> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt, time::Instant};
    let (path, _) = game_node(sys, busid, port, devid, index)?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let mut last: Option<i64> = None;
    let mut gaps = Vec::new();
    let mut fd = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    const SIZE: usize = size_of::<libc::input_event>();
    let mut buf = [0u8; SIZE * 128];
    let start = Instant::now();
    while start.elapsed() < SLICE {
        // SAFETY: fd is one initialized pollfd and the open file outlives this call.
        let n = unsafe { libc::poll(&mut fd, 1, 50) };
        if n < 0 {
            return Err(io::Error::last_os_error().into());
        }
        if n == 0 {
            continue;
        }
        anyhow::ensure!(fd.revents & libc::POLLIN != 0, "Device disconnected");
        let bytes = file.read(&mut buf)?;
        anyhow::ensure!(bytes != 0, "Device disconnected");
        for event in buf[..bytes].as_chunks::<SIZE>().0 {
            // The final eight bytes are type, code and value regardless of word size.
            let (time, kind) = event.split_at(SIZE - 8);
            if kind[..2] != [0, 0] {
                continue;
            }
            let code = u16::from_ne_bytes([kind[2], kind[3]]);
            if code == 3 {
                // SYN_DROPPED: reports were lost here, so no gap spans it.
                last = None;
                continue;
            }
            if code != 0 {
                continue;
            }
            let word = |b: &[u8]| {
                if b.len() == 8 {
                    i64::from_ne_bytes(b.try_into().unwrap())
                } else {
                    i64::from(i32::from_ne_bytes(b.try_into().unwrap()))
                }
            };
            let (sec, us) = time.split_at(time.len() / 2);
            let at = word(sec) * 1_000_000 + word(us);
            // The clock can be set back.
            if let Some(gap) = last.replace(at).map(|last| at - last).filter(|gap| *gap >= 0) {
                gaps.push(gap as f64 / 1000.);
            }
        }
    }
    Ok(gaps)
}

fn feedback(dev: &Path) -> Option<&'static str> {
    let ff = crate::route::bitmap(dev, "ff");
    if crate::route::has(&ff, 0x50) {
        Some("rumble")
    } else if crate::route::has(&ff, 0x52) {
        Some("constant")
    } else {
        None
    }
}

pub fn pulse(
    sys: &Path,
    busid: &str,
    port: u32,
    devid: u32,
    index: usize,
    level: u8,
) -> Result<()> {
    use std::{sync::Mutex, time::Duration};
    static ACTIVE: Mutex<()> = Mutex::new(());
    let _guard = ACTIVE
        .try_lock()
        .ok()
        .context("Wait for the current test to finish")?;
    anyhow::ensure!((1..=15).contains(&level), "Choose a strength from 1 to 15%");
    let (path, dev) = game_node(sys, busid, port, devid, index)?;
    let mode = feedback(&dev).context("This driver has no supported feedback effect")?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .context("Write access to the controller is required")?;
    // SAFETY: both Linux ABI structs contain plain integers and all-zero is valid.
    let mut effect: libc::ff_effect = unsafe { std::mem::zeroed() };
    effect.id = -1;
    effect.replay.length = 180;
    let strength = u32::from(level) * 65535 / 100;
    if mode == "rumble" {
        effect.type_ = 0x50;
        effect.u[0] = (strength | (strength << 16)).into();
    } else {
        effect.type_ = 0x52;
        effect.direction = 0x4000;
        effect.u[0] = (strength / 2).into();
    }
    let upload = (1 << 30 | size_of::<libc::ff_effect>() << 16 | 0x4580) as libc::Ioctl;
    // SAFETY: EVIOCSFF reads an initialized ff_effect and returns the new id in it.
    if unsafe { libc::ioctl(file.as_raw_fd(), upload, &mut effect) } < 0 {
        return Err(io::Error::last_os_error()).context("Driver refused the feedback test");
    }
    // SAFETY: zero timestamps are ignored when sending EV_FF.
    let mut event: libc::input_event = unsafe { std::mem::zeroed() };
    event.type_ = 0x15;
    event.code = effect.id as u16;
    event.value = 1;
    // SAFETY: write reads one input_event while it is in scope. Closing the file
    // removes only the effect we created, even if the request failed.
    let written = unsafe {
        libc::write(
            file.as_raw_fd(),
            std::ptr::from_ref(&event).cast(),
            size_of_val(&event),
        )
    };
    anyhow::ensure!(
        written == size_of_val(&event) as isize,
        "Could not play the test effect"
    );
    std::thread::sleep(Duration::from_millis(220));
    drop(file);
    std::thread::sleep(Duration::from_millis(780));
    Ok(())
}

#[cfg(test)]
#[test]
fn xbox_drivers_are_told_by_name() {
    let root = std::env::temp_dir().join(format!("plugover-xbox-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (name, yes) in [("xpad", true), ("xpadneo", true), ("xone-gip-gamepad", true), ("playstation", false)] {
        let (device, driver) = (root.join(name).join("device"), root.join("drivers").join(name));
        fs::create_dir_all(&device).unwrap();
        fs::create_dir_all(&driver).unwrap();
        std::os::unix::fs::symlink(&driver, device.join("driver")).unwrap();
        assert_eq!(xbox_driver(&root.join(name)), yes, "{name}");
    }
    assert!(!xbox_driver(&root));
    let _ = fs::remove_dir_all(&root);
}
