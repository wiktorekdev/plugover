//! Everything on the wire besides USB/IP itself. One TCP port; the first four bytes of a
//! connection pick the channel.

use crate::{auth, catalog::Identity};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Read, Write};

pub const DEFAULT_PORT: u16 = 7275;
/// Lend one device: challenge, then a USB/IP import; everything after the import request is
/// encrypted (`tls`).
pub const DATA_ENCRYPTED: &[u8; 4] = b"PLG2";
/// Device list and its changes, as JSON lines, encrypted after the challenge.
pub const CONTROL_ENCRYPTED: &[u8; 4] = b"PLC2";
/// Pair a new host with the code the relay printed.
pub const PAIR: &[u8; 4] = b"PLP2";
pub const CONTROL_CONTEXT: &str = "control";
/// One request from a host, answered, then the connection ends. Encrypted after the challenge.
pub const REQUEST: &[u8; 4] = b"PLR1";
pub const REQUEST_CONTEXT: &str = "request";
/// The control channel, encrypted, with the relay's Bluetooth devices in its snapshots.
pub const CONTROL_HID: &[u8; 4] = b"PLC3";
/// Lend one Bluetooth device as HID (see `hid`). Encrypted after the challenge.
pub const HID: &[u8; 4] = b"PLH1";
/// Sent instead of a nonce to a host the relay does not know (never paired, or unpaired since).
/// Older hosts just fail the challenge with it.
pub const UNPAIRED: &[u8; 32] = b"plugover: this host is unpaired.";
pub const VERSION: &str = env!("PLUGOVER_VERSION");

/// Comes before the magic of every channel but pairing, and after the host id the host sends a
/// nonce of its own. Keys and tags then derive from both nonces and the channel's magic (`bound`),
/// so nobody in the middle can replay a relay's nonce to the host or pass one channel off as
/// another. Since 0.10, and the only handshake since 0.11; older relays hang up on it.
pub const BOUND: &[u8; 4] = b"PLV3";

/// What a connection's keys and tags derive from.
pub fn bound(relay: &[u8; 32], host: &[u8; 32], magic: &[u8; 4]) -> Vec<u8> {
    [&relay[..], host, magic].concat()
}

#[derive(Debug)]
pub struct Unpaired;

impl std::fmt::Display for Unpaired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the relay does not know this host anymore; pair again")
    }
}

impl std::error::Error for Unpaired {}

/// Host side of the challenge: announce who we are, get the relay's nonce. Returns what keys and
/// tags derive from: both nonces and the magic.
pub fn challenge(s: &mut (impl Read + Write), magic: &[u8; 4], host: &auth::HostId) -> io::Result<Vec<u8>> {
    let ours: [u8; 32] = auth::random();
    s.write_all(&[&BOUND[..], magic, host, &ours].concat())?;
    let mut nonce = [0u8; 32];
    s.read_exact(&mut nonce)?;
    if &nonce == UNPAIRED {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, Unpaired));
    }
    Ok(bound(&nonce, &ours, magic))
}

/// Whether the relay hung up on a channel or handshake it does not know.
pub fn hung_up(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted)
}

/// A busid as Linux (`1-2`, `3-1.4.2`) and usbipd-win (`2-11`) write them, or a Bluetooth one
/// (`bt-8c41f2974f28`). The host signs it in the challenge, so nothing else may pass for one.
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
    /// Change the relay-wide list only if it still matches the one the host reviewed.
    Manage { action: crate::maintenance::Action },
    BtReconnect { address: String, on: bool },
    SetSharing { previous: Sharing, share: Sharing },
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
        /// Plugover on the relay.
        #[serde(default)]
        version: String,
    },
    Paired { tag: String },
    Refused { reason: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
    /// Its USB serial number, when it has a real one; older relays send none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// Its own battery, when it has one and says how full it is; older relays send none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Explicit "all" keeps an omitted selection from silently enabling all models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum Sharing {
    All,
    Only(Vec<String>),
}

impl From<Option<Vec<String>>> for Sharing {
    fn from(value: Option<Vec<String>>) -> Self {
        value.map_or(Self::All, Self::Only)
    }
}

/// Sent by the relay on connect, on every change, and every few seconds as a heartbeat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub management: Option<bool>,
    pub relay_id: String,
    pub relay: String,
    pub devices: Vec<DeviceInfo>,
    /// Absent on relays predating remote management.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing: Option<Sharing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
    /// Plugover version on the relay.
    #[serde(default)]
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
    fn a_replayed_relay_nonce_gives_other_keys() {
        // A fake relay that always sends the same nonce.
        let challenge = || {
            let mut wire = std::io::Cursor::new(Vec::new());
            let mut s = Rw { w: &mut wire, r: &[7u8; 32][..] };
            challenge(&mut s, DATA_ENCRYPTED, &[1; 8]).unwrap()
        };
        let (a, b) = (challenge(), challenge());
        assert_ne!(a, b, "the host's own nonce changes them");
        assert_eq!((a.len(), &a[..32], &a[64..]), (68, &[7u8; 32][..], &DATA_ENCRYPTED[..]), "and the channel is in them");
        assert_ne!(crate::tls::keys(&[3; 32], &a, false).0.key, crate::tls::keys(&[3; 32], &b, false).0.key);
    }

    struct Rw<'a, W, R> {
        w: &'a mut W,
        r: R,
    }
    impl<W: Write, R> Write for Rw<'_, W, R> {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.w.write(b)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl<W, R: Read> Read for Rw<'_, W, R> {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.r.read(b)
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
        let snap = Snapshot { management: None, sharing: None, bluetooth: None, relay_id: "r".into(), relay: "rig".into(), devices: vec![], version: "0.5.1".into() };
        let mut buf = Vec::new();
        send(&mut buf, &Pong { pong: 7 }).unwrap();
        send(&mut buf, &snap).unwrap();
        let mut r = io::BufReader::new(&buf[..]);
        assert!(matches!(recv(&mut r).unwrap(), FromRelay::Pong(Pong { pong: 7 })));
        assert!(matches!(recv(&mut r).unwrap(), FromRelay::Snapshot(s) if s == snap));
    }
}
