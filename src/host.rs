//! Talking to a relay from the host: pairing and watching its devices. Plugging one in lives in
//! `vhci`, because it differs per OS.

use crate::{
    auth, net,
    tls,
    proto::{self, FromRelay, PairConfirm, PairHello, PairReply, Ping, Snapshot},
    state::{self, PairedRelay},
};
use serde::{Deserialize, Serialize};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{self, BufReader, Write},
    net::{IpAddr, Ipv6Addr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};

/// Relays send a snapshot at least every 2 s; silence for longer means the link is dead.
const SILENCE: Duration = Duration::from_secs(8);
/// How often the link is timed.
const PING: Duration = Duration::from_secs(1);
/// A Wi-Fi radio dozes after 50 to 200 ms without packets, and what comes next waits for it to wake
/// up, up to a few hundred milliseconds. Pings this close, and their answers, keep both ends up.
const AWAKE: Duration = Duration::from_millis(30);

/// The host and port in an address as people type it: a name or an IP address, with or without
/// a port; an IPv6 address takes one only in brackets, like `[fd7a::1]:7275`.
pub fn split(address: &str) -> (&str, u16) {
    if address.parse::<IpAddr>().is_ok() {
        return (address, proto::DEFAULT_PORT);
    }
    if let Some((ip, rest)) = address.strip_prefix('[').and_then(|a| a.split_once(']')) {
        return (ip, rest.strip_prefix(':').and_then(|p| p.parse().ok()).unwrap_or(proto::DEFAULT_PORT));
    }
    match address.rsplit_once(':') {
        Some((name, port)) if let Ok(port) = port.parse() => (name, port),
        _ => (address, proto::DEFAULT_PORT),
    }
}

/// Whether this can be an address at all. A bare number such as `32` cannot, although the system
/// would read it as 0.0.0.32.
fn plausible(address: &str) -> bool {
    if address.parse::<IpAddr>().is_ok() {
        return true;
    }
    let port = |p: &str| p.parse::<u16>().is_ok_and(|p| p > 0);
    if let Some(rest) = address.strip_prefix('[') {
        return rest.split_once(']').is_some_and(|(ip, end)| ip.parse::<Ipv6Addr>().is_ok() && (end.is_empty() || end.strip_prefix(':').is_some_and(port)));
    }
    let name = match address.split_once(':') {
        Some((name, p)) if port(p) => name,
        Some(_) => return false,
        None => address,
    };
    if name.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = name.strip_suffix('.').unwrap_or(name);
    let part = |p: &str| (1..=63).contains(&p.len()) && !p.starts_with('-') && p.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    name.len() <= 253 && name.split('.').all(part) && !name.rsplit('.').next().is_some_and(|last| last.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether Tailscale gave this address out (100.64.0.0/10, fd7a:115c:a1e0::/48).
fn tailscale(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64,
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// Says what is wrong with an address before anyone is asked for a code.
pub fn check(address: &str) -> Result<()> {
    ensure!(plausible(address), "\u{201c}{address}\u{201d} is not an address. Enter an IP address like 192.168.1.20, or the sender's name.");
    let Ok(at) = resolve(address) else { bail!("No computer called \u{201c}{}\u{201d} was found.", split(address).0) };
    let vpn = if at.iter().any(|a| tailscale(a.ip())) { " It is a Tailscale address: Tailscale has to be connected on both computers." } else { "" };
    ensure!(connect(address).is_ok(), "No sender answers at {address}. Check that Plugover runs there.{vpn}");
    Ok(())
}

/// Nobody knows the name in an address.
#[derive(Debug)]
struct Unresolved(String);

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot resolve {}", self.0)
    }
}

/// Every address a name stands for. A name can have IPv4 and IPv6 ones, and not all of them
/// need to work from here.
pub fn resolve(address: &str) -> Result<Vec<SocketAddr>> {
    let all: Vec<SocketAddr> = split(address).to_socket_addrs().with_context(|| Unresolved(address.into()))?.collect();
    if all.is_empty() {
        return Err(io::Error::from(io::ErrorKind::NotFound)).with_context(|| Unresolved(address.into()));
    }
    Ok(all)
}

/// Connects to the first of the address's IPs that answers.
pub fn connect(address: &str) -> Result<TcpStream> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for a in resolve(address)? {
        match TcpStream::connect_timeout(&a, net::HANDSHAKE_TIMEOUT) {
            Ok(s) => {
                s.set_read_timeout(Some(net::HANDSHAKE_TIMEOUT))?;
                // The handshake is small messages in turns; one would wait 40 ms for the last's receipt.
                s.set_nodelay(true)?;
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last).with_context(|| format!("connecting to {address}"))
}

/// What an offline sender's network answers, which tells where to look.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// The computer answers, but nothing listens there.
    NotRunning,
    /// No computer is at the address.
    NotThere,
    /// Nothing comes back: it is off, or a firewall swallows it.
    Silent,
    /// Nothing comes back from a VPN's address.
    Vpn,
    /// This computer has no network.
    NoNetwork,
    /// Nobody has that name.
    NoSuchName,
}

impl Trouble {
    /// What it is and what to do about it.
    pub fn says(self) -> (&'static str, &'static str) {
        match self {
            Self::NotRunning => ("Plugover is not running there", "The computer is on. Open Plugover on it."),
            Self::NotThere => ("Turned off or on another network", "It connects by itself once it is back."),
            Self::Silent => ("Does not answer", "It may be off. If it is on, its firewall may block Plugover (TCP port 7275)."),
            Self::Vpn => ("Cannot be reached through the VPN", "Check that it is on and that the VPN is connected on both computers."),
            Self::NoNetwork => ("This computer is not connected to a network", "It connects by itself once the network is back."),
            Self::NoSuchName => ("Its name was not found on the network", "It may be off. If its name changed, pair it again."),
        }
    }
}

/// What a failed connection to `address` says about where the relay is.
pub fn trouble(e: &anyhow::Error, address: &str) -> Option<Trouble> {
    use io::ErrorKind::*;
    let vpn = |other| {
        let at = resolve(address).unwrap_or_default();
        if at.iter().any(|a| tailscale(a.ip())) { Trouble::Vpn } else { other }
    };
    if e.is::<Unresolved>() {
        return Some(if split(address).0.ends_with(".ts.net") { Trouble::Vpn } else { Trouble::NoSuchName });
    }
    Some(match e.downcast_ref::<io::Error>()?.kind() {
        ConnectionRefused => Trouble::NotRunning,
        HostUnreachable => vpn(Trouble::NotThere),
        TimedOut | WouldBlock => vpn(Trouble::Silent),
        NetworkUnreachable | NetworkDown => vpn(Trouble::NoNetwork),
        _ => return None,
    })
}

pub fn credentials(relay: &PairedRelay) -> Result<(auth::HostId, auth::Key)> {
    let id = hex::decode(&relay.host_id).ok().and_then(|b| b.try_into().ok()).context("stored receiver id is malformed")?;
    Ok((id, state::decode_key(&relay.key)?))
}

/// Pairs with the relay at `address` using the code it printed.
pub fn pair(address: &str, our_name: &str, code: &str) -> Result<PairedRelay> {
    let code = auth::normalize_code(code).context("the code has six digits")?;
    check(address)?;
    let mut s = connect(address)?;
    let host_id: auth::HostId = auth::random();
    let (pake, msg) = auth::pake_start(&code, true);
    s.write_all(proto::PAIR)?;
    proto::send(&mut s, &PairHello { name: our_name.into(), host_id: hex::encode(host_id), pake: hex::encode(msg) })?;
    let mut r = BufReader::new(s.try_clone()?);
    let (relay_id, relay, relay_msg) = match proto::answered(proto::recv(&mut r))? {
        PairReply::Pake { relay_id, relay, pake } => (relay_id, relay, pake),
        PairReply::Refused { reason } => bail!("the sender refused: {reason}"),
        PairReply::Paired { .. } => bail!("unexpected pairing message"),
    };
    let key = hex::decode(relay_msg).ok().and_then(|m| auth::pake_finish(pake, &m)).context("the sender sent a malformed key")?;
    proto::send(&mut s, &PairConfirm { tag: hex::encode(auth::sign(&key, &host_id, auth::CONFIRM_HOST)) })?;
    match proto::recv(&mut r)? {
        PairReply::Paired { tag } => {
            let tag = hex::decode(tag).unwrap_or_default();
            // Whoever answered without the code is not the relay that printed it.
            if !auth::verify(&key, &host_id, auth::CONFIRM_RELAY, &tag) {
                bail!("{relay} could not prove it knows the code; is that really your sender?");
            }
            // A name stays a name, so the relay is found after its IP address changes (dynamic
            // DNS, Tailscale's MagicDNS). An IP address is kept with the port that answered.
            let named = split(address).0.parse::<IpAddr>().is_err().then(|| address.to_string());
            let at = match &named {
                Some(name) => name.clone(),
                None => s.peer_addr()?.to_string(),
            };
            Ok(PairedRelay {
                id: relay_id,
                name: relay,
                address: at,
                named,
                wake: vec![],
                host_id: hex::encode(host_id),
                key: hex::encode(key),
            })
        }
        PairReply::Refused { reason } => bail!("the sender refused: {reason}"),
        PairReply::Pake { .. } => bail!("unexpected pairing message"),
    }
}

/// Asks the relay one thing on its own connection. Pairing a Bluetooth device can take most of a
/// minute.
pub fn request(relay: &PairedRelay, req: &proto::RelayRequest) -> Result<proto::RelayReply> {
    let (id, key) = credentials(relay)?;
    let mut s = connect(&relay.address)?;
    let session = match proto::open(&mut s, proto::REQUEST, &id, &key) {
        Err(e) if proto::hung_up(&e) && matches!(req, proto::RelayRequest::Manage { .. }) => {
            s = connect(&relay.address)?;
            proto::open_before_0_21(&mut s, proto::REQUEST, &id, &key)?
        }
        r => r?,
    };
    s.write_all(&session.sign(proto::REQUEST_CONTEXT))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
    let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, false);
    proto::send(&mut w, req)?;
    let reply: proto::RelayReply = proto::recv(&mut io::BufReader::new(r))?;
    if !reply.ok {
        bail!("{}", reply.error.unwrap_or_else(|| format!("{} refused", relay.name)));
    }
    Ok(reply)
}

/// Streams the relay's device snapshots into `on_snapshot` until the link fails or the
/// callback returns false, and each round trip of the link into `on_rtt`.
pub fn watch(relay: &PairedRelay, mut on_snapshot: impl FnMut(Snapshot) -> bool, mut on_rtt: impl FnMut(Duration)) -> Result<()> {
    let (id, key) = credentials(relay)?;
    let mut s = connect(&relay.address)?;
    let session = proto::open(&mut s, proto::CONTROL, &id, &key)?;
    s.write_all(&session.sign(proto::CONTROL_CONTEXT))?;
    net::tune(&s)?;
    s.set_read_timeout(Some(SILENCE))?;
    let (r, mut w) = tls::wrap(s.try_clone()?, s.try_clone()?, &session, false);
    let last_ping: Arc<Mutex<(u64, Instant)>> = Arc::new(Mutex::new((0, Instant::now())));
    let pinged = last_ping.clone();
    let wireless = net::wireless(s.local_addr()?.ip());
    let close = Arc::new(AtomicBool::new(false));
    let closer = close.clone();
    thread::spawn(move || {
        for n in 1.. {
            thread::sleep(if closer.load(Ordering::Relaxed) { AWAKE } else { PING });
            // One a second is timed, however many there are.
            let mut timed = pinged.lock().unwrap();
            if timed.1.elapsed() >= PING {
                *timed = (n, Instant::now());
            }
            drop(timed);
            // Fails once `watch` returns and shuts the socket down.
            if proto::send(&mut w, &Ping { ping: n }).is_err() {
                break;
            }
        }
    });
    let mut r = BufReader::new(r);
    // A pong that waited while `on_snapshot` ran (it may plug devices in) says nothing about the
    // network, so only pings sent after that are timed.
    let mut idle_since = Instant::now();
    let result = loop {
        match proto::recv(&mut r) {
            Ok(FromRelay::Snapshot(snap)) => {
                close.store(snap.using && (wireless || snap.wireless), Ordering::Relaxed);
                if !on_snapshot(snap) {
                    break Ok(());
                }
                idle_since = Instant::now();
            }
            Ok(FromRelay::Pong(p)) => {
                let (n, at) = *last_ping.lock().unwrap();
                if p.pong == n && at >= idle_since {
                    on_rtt(at.elapsed());
                }
            }
            Err(e) => break Err(e.into()),
        }
    };
    let _ = s.shutdown(Shutdown::Both);
    result
}

#[cfg(test)]
#[test]
fn tailscale_addresses_are_known() {
    for (ip, there) in [("100.101.110.1", true), ("100.64.0.1", true), ("100.128.0.1", false), ("192.168.1.20", false), ("fd7a:115c:a1e0::1", true), ("fd00::1", false)] {
        assert_eq!(tailscale(ip.parse().unwrap()), there, "{ip}");
    }
}

#[test]
fn what_cannot_be_an_address_is_told_apart() {
    for good in ["192.168.1.20", "192.168.1.20:7300", "sim-rig", "rig.tail1234.ts.net", "home.example.org.", "home.example.org:7300", "my_pc", "fd7a::1", "[fd7a::1]", "[fd7a::1]:7300"] {
        assert!(plausible(good), "{good}");
    }
    for bad in ["", "32", "192.168.1", "192.168.1.300", "192.168.1.20:", "192.168.1.20:99999", "rig:x", "my pc", "http://rig", "a..b", "[fd7a::1", "[fd7a::1]x", "-rig"] {
        assert!(!plausible(bad), "{bad}");
    }
}

#[test]
fn addresses_split_as_typed() {
    for (typed, host, port) in [
        ("192.168.1.20", "192.168.1.20", 7275),
        ("192.168.1.20:7300", "192.168.1.20", 7300),
        ("rig.tail1234.ts.net", "rig.tail1234.ts.net", 7275),
        ("home.example.org:7300", "home.example.org", 7300),
        ("fd7a:115c:a1e0::1", "fd7a:115c:a1e0::1", 7275),
        ("[fd7a:115c:a1e0::1]", "fd7a:115c:a1e0::1", 7275),
        ("[fd7a:115c:a1e0::1]:7300", "fd7a:115c:a1e0::1", 7300),
    ] {
        assert_eq!(split(typed), (host, port), "{typed}");
    }
    assert_eq!(resolve("[::1]:7300").unwrap(), ["[::1]:7300".parse().unwrap()]);
}

#[test]
fn a_failed_connection_says_where_to_look() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    assert_eq!(trouble(&connect(&closed).unwrap_err(), &closed), Some(Trouble::NotRunning));
    for (name, what) in [("rig.invalid", Trouble::NoSuchName), ("rig.tail1234.ts.net", Trouble::Vpn)] {
        let unknown = anyhow::Error::from(io::Error::other("no such name")).context(Unresolved(name.into()));
        assert_eq!(trouble(&unknown, name), Some(what));
    }
    let failed = |kind: io::ErrorKind| anyhow::Error::from(io::Error::from(kind)).context("connecting");
    assert_eq!(trouble(&failed(io::ErrorKind::HostUnreachable), "192.168.1.20"), Some(Trouble::NotThere));
    assert_eq!(trouble(&failed(io::ErrorKind::TimedOut), "192.168.1.20"), Some(Trouble::Silent));
    assert_eq!(trouble(&failed(io::ErrorKind::TimedOut), "100.101.110.1"), Some(Trouble::Vpn));
    assert_eq!(trouble(&failed(io::ErrorKind::InvalidData), "192.168.1.20"), None);
}
