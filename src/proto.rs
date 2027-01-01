//! Everything on the wire besides USB/IP itself. One TCP port; the first four bytes of a
//! connection pick the channel.

use crate::{auth, catalog::{Identity, Risk}};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Read, Write};

pub const DEFAULT_PORT: u16 = 7275;
/// Comes first on every channel but pairing, then the channel's magic, the host id and the host's
/// half of the key exchange (`auth::Half`). The relay answers with its own half.
pub const HELLO: &[u8; 4] = b"PLV4";
/// Pair a new host with the code the relay printed.
pub const PAIR: &[u8; 4] = b"PLP3";
/// Lend one device: after the handshake a USB/IP import; everything after the import request is
/// encrypted (`tls`).
pub const DATA: &[u8; 4] = b"PLG2";
/// Device list and its changes, as JSON lines, encrypted.
pub const CONTROL: &[u8; 4] = b"PLC3";
pub const CONTROL_CONTEXT: &str = "control";
/// One request from a host, answered, then the connection ends. Encrypted.
pub const REQUEST: &[u8; 4] = b"PLR1";
pub const REQUEST_CONTEXT: &str = "request";
/// Lend one Bluetooth device as HID (see `hid`). Encrypted.
pub const HID: &[u8; 4] = b"PLH1";
/// Sent instead of its half to a host the relay does not know (never paired, or unpaired since).
pub const UNPAIRED: &[u8; 32] = b"plugover: this host is unpaired.";
pub const VERSION: &str = env!("PLUGOVER_VERSION");

/// Whether a connection's first bytes are those of a Plugover, which then speaks another version
/// of all this.
pub fn other_version(magic: &[u8; 4]) -> bool {
    magic.starts_with(b"PL")
}

#[derive(Debug)]
pub struct Unpaired;

impl std::fmt::Display for Unpaired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the sender does not know this receiver anymore; pair again")
    }
}

impl std::error::Error for Unpaired {}

/// The relay hung up on the handshake.
#[derive(Debug)]
pub struct HungUp;

impl std::fmt::Display for HungUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "the sender closed the connection: most likely it runs an older Plugover, so update it there (plugover update). It also turns an internet address away for ten minutes after failed connections",
        )
    }
}

impl std::error::Error for HungUp {}

/// Says so when the relay hung up instead of answering.
pub fn answered<T>(r: io::Result<T>) -> io::Result<T> {
    use io::ErrorKind::{ConnectionAborted, ConnectionReset, UnexpectedEof};
    r.map_err(|e| if matches!(e.kind(), UnexpectedEof | ConnectionReset | ConnectionAborted) { io::Error::new(e.kind(), HungUp) } else { e })
}

/// Host side of the handshake: announces who we are and exchanges halves with the relay.
pub fn open(s: &mut (impl Read + Write), magic: &[u8; 4], host: &auth::HostId, pairing: &auth::Key) -> io::Result<auth::Session> {
    let ours = auth::Half::new();
    s.write_all(&[&HELLO[..], magic, host, &ours.public].concat())?;
    let mut theirs = [0u8; 32];
    answered(s.read_exact(&mut theirs))?;
    if &theirs == UNPAIRED {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, Unpaired));
    }
    ours.meet(theirs, pairing, magic, false).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the sender sent a malformed key"))
}

/// `open` as senders before 0.21 know it. Their devices stay out of reach; this only lets a
/// receiver that was updated first tell them to update too.
pub fn open_before_0_21(s: &mut (impl Read + Write), magic: &[u8; 4], host: &auth::HostId, pairing: &auth::Key) -> io::Result<auth::Session> {
    let ours: [u8; 32] = auth::random();
    s.write_all(&[&b"PLV3"[..], magic, host, &ours].concat())?;
    let mut theirs = [0u8; 32];
    answered(s.read_exact(&mut theirs))?;
    if &theirs == UNPAIRED {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, Unpaired));
    }
    Ok(auth::Session::before_0_21(*pairing, [&theirs[..], &ours, magic].concat()))
}

/// Whether `open` failed because the relay hung up.
pub fn hung_up(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|e| e.is::<HungUp>())
}

/// A busid as Linux (`1-2`, `3-1.4.2`) and usbipd-win (`2-11`) write them, or a Bluetooth one
/// (`bt-8c41f2974f28`). The host signs it in the handshake, so nothing else may pass for one.
pub fn valid_busid(busid: &str) -> bool {
    if let Some(address) = busid.strip_prefix("bt-") {
        return address.len() == 12 && address.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    let number = |p: &str| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit());
    busid.len() < 32 && busid.split_once('-').is_some_and(|(bus, ports)| number(bus) && ports.split('.').all(number))
}

pub fn send<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(msg)?;
    line.push(b'\n');
    w.write_all(&line)
}

/// Longest line anyone sends; a snapshot of a busy relay is a few KiB. Stops a peer from
/// growing our memory with a line that never ends.
const MAX_LINE: u64 = 1 << 20;

/// One line without its newline; `None` at the end of the stream.
pub fn read_line(r: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    if r.take(MAX_LINE).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    if !line.ends_with('\n') && line.len() as u64 >= MAX_LINE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(Some(line))
}

pub fn recv<T: DeserializeOwned>(r: &mut impl BufRead) -> io::Result<T> {
    let line = read_line(r)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    serde_json::from_str(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Sent by the host on the control channel to time the link; the relay answers with `Pong`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Ping {
    pub ping: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Pong {
    pub pong: u64,
}

/// What a host may ask of the installation on the relay.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Info,
    ReconnectInterval { seconds: u64 },
    Check,
    Install { version: String },
}

/// What a host may ask a relay on the request channel.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RelayRequest {
    /// Take the device back from the host that has it and keep it for this one for a few seconds.
    Take {
        busid: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_owner: Option<String>,
    },
    Manage { action: Action },
    BtReconnect { address: String, on: bool },
    /// Look for Bluetooth input devices for `seconds`; the reply lists them.
    BtScan { seconds: u64 },
    /// Pair, trust and connect the Bluetooth device at `address`.
    BtPair { address: String },
    BtForget { address: String },
    BtDisconnect { address: String },
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RelayReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nearby: Option<Vec<crate::bluetooth::Nearby>>,
}

/// What the relay sends on the control channel.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum FromRelay {
    Pong(Pong),
    Snapshot(Snapshot),
}

/// Pairing, as JSON lines: hello, the relay's SPAKE2 answer, the host proves it has the code,
/// then the relay does.
#[derive(Debug, Serialize, Deserialize)]
pub struct PairHello {
    pub name: String,
    /// Random id the host picks for itself towards this relay, hex.
    pub host_id: String,
    /// SPAKE2 message, hex.
    pub pake: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PairConfirm {
    /// HMAC over the host id with the new key, hex.
    pub tag: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum PairReply {
    Pake {
        relay_id: String,
        relay: String,
        pake: String,
    },
    Paired { tag: String },
    Refused { reason: String },
}

/// Who has a device that some other USB/IP program on the relay lent out.
pub const OTHER_CLIENT: &str = "another USB/IP client";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub busid: String,
    /// vendor:product, e.g. 046d:c24f.
    pub id: String,
    #[serde(flatten)]
    pub identity: Identity,
    /// Name of the host that has it or has reserved it.
    pub lent_to: Option<String>,
    /// The host has reserved the device during a takeover and has yet to connect it.
    #[serde(default)]
    pub reserved: bool,
    /// Someone at the sender took it back. Whoever had it does not connect it again by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recalled: bool,
    /// Its USB serial number, when it has a real one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// Its own battery, when it has one and says how full it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
    /// Why losing the connection to it matters more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Sent by the relay on connect, on every change, and every few seconds as a heartbeat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// This host can connect free devices but cannot interrupt another host.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_only: bool,
    /// This host may not manage the relay (`PairedHost::no_manage`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_manage: bool,
    /// This host has a device from here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub using: bool,
    /// The relay is on Wi-Fi.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wireless: bool,
    /// Hardware addresses of its network cards that wake it from sleep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wake: Vec<String>,
    pub relay_id: String,
    pub relay: String,
    pub devices: Vec<DeviceInfo>,
    /// The relay has a Bluetooth adapter.
    pub bluetooth: bool,
    /// Plugover version on the relay.
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busids() {
        for ok in ["1-2", "3-1.4.2", "2-11", "10-1", "bt-8c41f2974f28"] {
            assert!(valid_busid(ok), "{ok}");
        }
        for bad in ["", "1", "1-", "-2", "1-2.", "1-2:1.0", "control", "plugover relay to host", "bt-8C41F2974F28", "bt-8c41", "1-2 ", "usb1"] {
            assert!(!valid_busid(bad), "{bad:?}");
        }
    }

    #[test]
    fn json_lines_round_trip() {
        let mut buf = Vec::new();
        send(&mut buf, &PairReply::Paired { tag: "ab".into() }).unwrap();
        send(&mut buf, &PairReply::Refused { reason: "timed out".into() }).unwrap();
        let mut r = io::BufReader::new(&buf[..]);
        assert!(matches!(recv(&mut r).unwrap(), PairReply::Paired { tag } if tag == "ab"));
        assert!(matches!(recv(&mut r).unwrap(), PairReply::Refused { .. }));
        assert_eq!(recv::<PairReply>(&mut r).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn endless_lines_are_refused() {
        let flood = vec![b'x'; MAX_LINE as usize + 10];
        assert_eq!(recv::<Ping>(&mut io::BufReader::new(&flood[..])).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn pongs_and_snapshots_tell_apart() {
        let snap = Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices: vec![], version: "0.5.1".into() };
        let mut buf = Vec::new();
        send(&mut buf, &Pong { pong: 7 }).unwrap();
        send(&mut buf, &snap).unwrap();
        let mut r = io::BufReader::new(&buf[..]);
        assert!(matches!(recv(&mut r).unwrap(), FromRelay::Pong(Pong { pong: 7 })));
        assert!(matches!(recv(&mut r).unwrap(), FromRelay::Snapshot(s) if s == snap));
    }
}
