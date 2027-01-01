//! Waking a sender that sleeps, with Wake-on-LAN: a sender says the hardware addresses of its
//! wired network cards, and a receiver later sends each a packet the card itself understands while
//! the rest of the computer is off. It carries no secret: anyone on the network can wake a
//! computer, and only a paired receiver gets further.

use std::{io, net::{IpAddr, Ipv4Addr, UdpSocket}};

pub type Mac = [u8; 6];

pub fn parse(mac: &str) -> Option<Mac> {
    let bytes: Vec<u8> = mac.split(':').map(|b| u8::from_str_radix(b, 16).ok().filter(|_| b.len() == 2)).collect::<Option<_>>()?;
    // Nothing that addresses more than one card.
    bytes.try_into().ok().filter(|m: &Mac| m[0] & 1 == 0 && m != &[0; 6])
}

fn packet(mac: &Mac) -> Vec<u8> {
    [&[0xff; 6][..], &mac.repeat(16)].concat()
}

/// Sends the packet on every network this computer is on. A computer that sleeps has no address,
/// so it goes to everyone there.
pub fn call(macs: &[String]) -> io::Result<()> {
    let mut last = Err(io::Error::other("this computer is on no network"));
    for i in if_addrs::get_if_addrs()? {
        let (IpAddr::V4(ip), if_addrs::IfAddr::V4(a), false) = (i.ip(), &i.addr, i.is_loopback()) else { continue };
        let Some(all) = a.broadcast else { continue };
        let send = || -> io::Result<()> {
            let s = UdpSocket::bind((ip, 0))?;
            s.set_broadcast(true)?;
            for mac in macs.iter().filter_map(|m| parse(m)).take(8) {
                s.send_to(&packet(&mac), (all, 9))?;
                // Some networks drop one of the two.
                let _ = s.send_to(&packet(&mac), (Ipv4Addr::BROADCAST, 9));
            }
            Ok(())
        };
        match send() {
            Ok(()) => last = Ok(()),
            Err(e) if last.is_err() => last = Err(e),
            Err(_) => {}
        }
    }
    last
}

/// The wired network cards here that can wake this computer, which are told to. Linux leaves that
/// off in most of them until someone asks, and forgets it when it restarts.
#[cfg(target_os = "linux")]
pub fn cards() -> Vec<String> {
    use std::{fs, path::Path};
    let mut found: Vec<String> = fs::read_dir("/sys/class/net").into_iter().flatten().flatten()
        .filter(|e| {
            let has = |f: &str| e.path().join(f).exists();
            let read = |f: &str| fs::read_to_string(Path::new(&e.path()).join(f)).unwrap_or_default().trim().to_string();
            has("device") && !has("phy80211") && read("type") == "1" && read("operstate") == "up"
        })
        .filter(|e| arm(&e.file_name().to_string_lossy()).is_ok_and(|on| on))
        .filter_map(|e| Some(fs::read_to_string(e.path().join("address")).ok()?.trim().to_string()))
        .filter(|m| parse(m).is_some())
        .collect();
    found.sort();
    found
}

/// Turns on waking by this packet, next to what else wakes the card. False if it cannot.
#[cfg(target_os = "linux")]
fn arm(name: &str) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    const SIOCETHTOOL: libc::c_ulong = 0x8946;
    const GET: u32 = 5;
    const SET: u32 = 6;
    const MAGIC: u32 = 1 << 5;
    /// `struct ethtool_wolinfo` from linux/ethtool.h.
    #[repr(C)]
    #[derive(Default)]
    struct Wol {
        cmd: u32,
        supported: u32,
        on: u32,
        password: [u8; 6],
    }
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let ask = |wol: &mut Wol| {
        // SAFETY: an ifreq is plain data, for which zero is fine.
        let mut r: libc::ifreq = unsafe { std::mem::zeroed() };
        if name.len() >= r.ifr_name.len() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        for (to, from) in r.ifr_name.iter_mut().zip(name.bytes()) {
            *to = from as libc::c_char;
        }
        r.ifr_ifru.ifru_data = (&raw mut *wol).cast();
        // SAFETY: the name ends with a zero, and ifru_data points at the structure both commands use.
        if unsafe { libc::ioctl(s.as_raw_fd(), SIOCETHTOOL as _, &raw mut r) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    };
    let mut wol = Wol { cmd: GET, ..Wol::default() };
    ask(&mut wol)?;
    if wol.supported & MAGIC == 0 {
        return Ok(false);
    }
    if wol.on & MAGIC == 0 {
        (wol.cmd, wol.on) = (SET, wol.on | MAGIC);
        ask(&mut wol)?;
        eprintln!("a receiver can wake this computer through {name}");
    }
    Ok(true)
}

/// The wired network cards here. Windows turns waking on by itself, or its owner does.
#[cfg(windows)]
pub fn cards() -> Vec<String> {
    let mut found: Vec<String> = if_addrs::get_if_addrs().unwrap_or_default().iter().filter_map(crate::winnet::wired).filter(|m| parse(m).is_some()).collect();
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
#[test]
fn only_one_card_can_be_called() {
    assert_eq!(parse("18:c0:4d:0a:ff:01"), Some([0x18, 0xc0, 0x4d, 0x0a, 0xff, 1]));
    for bad in ["", "18:c0:4d:0a:ff", "18:c0:4d:0a:ff:01:02", "18:c0:4d:0a:ff:g1", "1:c0:4d:0a:ff:01", "ff:ff:ff:ff:ff:ff", "00:00:00:00:00:00", "+1:c0:4d:0a:ff:01"] {
        assert_eq!(parse(bad), None, "{bad:?}");
    }
    let p = packet(&[1, 2, 3, 4, 5, 6]);
    assert_eq!((p.len(), &p[..8], &p[96..]), (102, &[255, 255, 255, 255, 255, 255, 1, 2][..], &[1, 2, 3, 4, 5, 6][..]));
}
