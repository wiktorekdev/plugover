//! USB/IP has no authentication, so every connection starts with a handshake. Each side sends the
//! public half of an X25519 key it made for this connection alone. What the two halves give, mixed
//! with the key from pairing, is the connection's `Session`: only paired computers get the same
//! one, and it is gone when the connection ends, so a pairing key stolen later opens nothing that
//! was recorded before. The host then proves it has it by signing what it came for.
//!
//! Pairing runs SPAKE2 on a six-digit code the relay prints. An eavesdropper learns nothing from
//! the exchange and someone guessing gets one try per connection, which the relay limits, so a
//! short code is enough.

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use x25519_dalek::{EphemeralSecret, PublicKey};

pub const TAG_LEN: usize = 32;

pub type Key = [u8; 32];
/// Short public name of a paired host, derived from its pairing key.
pub type HostId = [u8; 8];

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the OS random source failed");
    b
}

fn mac(key: &Key, nonce: &[u8], context: &str) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(nonce);
    m.update(context.as_bytes());
    m
}

pub fn sign(key: &Key, nonce: &[u8], context: &str) -> [u8; TAG_LEN] {
    let mut tag = [0u8; TAG_LEN];
    tag.copy_from_slice(&mac(key, nonce, context).finalize().into_bytes());
    tag
}

/// Constant-time check.
pub fn verify(key: &Key, nonce: &[u8], context: &str, tag: &[u8]) -> bool {
    mac(key, nonce, context).verify_slice(tag).is_ok()
}

/// This side's half of a connection's key exchange. It can be used once.
pub struct Half {
    secret: EphemeralSecret,
    pub public: [u8; 32],
}

impl Half {
    pub fn new() -> Self {
        let secret = EphemeralSecret::random();
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    /// The session both sides get from their halves, the pairing key and the channel's magic. None
    /// for a half that would give the same result whatever ours is.
    pub fn meet(self, theirs: [u8; 32], pairing: &Key, magic: &[u8; 4], relay: bool) -> Option<Session> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(theirs));
        let (relay, host) = if relay { (self.public, theirs) } else { (theirs, self.public) };
        shared.was_contributory().then(|| Session { key: sign(pairing, &[&shared.as_bytes()[..], &relay, &host, magic].concat(), "plugover session"), nonce: Vec::new() })
    }
}

/// The key of one connection, from which its encryption keys and its tag derive.
pub struct Session {
    key: Key,
    /// Empty but for a sender before 0.21.
    nonce: Vec<u8>,
}

impl Session {
    /// As senders before 0.21 make one: from the pairing key and what both sides picked.
    pub fn before_0_21(pairing: Key, nonce: Vec<u8>) -> Self {
        Self { key: pairing, nonce }
    }

    pub fn sign(&self, context: &str) -> [u8; TAG_LEN] {
        sign(&self.key, &self.nonce, context)
    }

    pub fn verify(&self, context: &str, tag: &[u8]) -> bool {
        verify(&self.key, &self.nonce, context, tag)
    }

    #[cfg(test)]
    pub fn of(key: Key) -> Self {
        Self { key, nonce: Vec::new() }
    }
}

pub type Pake = Spake2<Ed25519Group>;

pub fn new_code() -> String {
    format!("{:06}", u64::from_ne_bytes(random()) % 1_000_000)
}

/// Accepts the code as people type it: "482913", "482 913", "482-913".
pub fn normalize_code(input: &str) -> Option<String> {
    let code: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

/// Host side is SPAKE2's A, the relay B. Returns the state and the message to send.
pub fn pake_start(code: &str, host: bool) -> (Pake, Vec<u8>) {
    let (pw, a, b) = (Password::new(code), Identity::new(b"plugover host"), Identity::new(b"plugover relay"));
    if host { Pake::start_a(&pw, &a, &b) } else { Pake::start_b(&pw, &a, &b) }
}

/// The long-term pairing key. Both sides only get the same one if they used the same code,
/// which the confirmation tags then prove.
pub fn pake_finish(state: Pake, peer_msg: &[u8]) -> Option<Key> {
    let k = state.finish(peer_msg).ok()?;
    let mut h = Sha256::new();
    h.update(b"plugover pair v2");
    h.update(&k);
    Some(h.finalize().into())
}

pub const CONFIRM_HOST: &str = "pair confirm host";
pub const CONFIRM_RELAY: &str = "pair confirm relay";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_binds_key_nonce_and_context() {
        let key = [7u8; 32];
        let n: [u8; 32] = random();
        let tag = sign(&key, &n, "1-2");
        assert!(verify(&key, &n, "1-2", &tag));
        assert!(!verify(&key, &n, "1-3", &tag));
        assert!(!verify(&[8u8; 32], &n, "1-2", &tag));
        assert!(!verify(&key, &random::<32>(), "1-2", &tag));
    }

    #[test]
    fn a_session_needs_the_pairing_key_both_halves_and_the_channel() {
        let run = |host_key: &Key, relay_key: &Key, host_magic: &[u8; 4], relay_magic: &[u8; 4]| {
            let (h, r) = (Half::new(), Half::new());
            let (hp, rp) = (h.public, r.public);
            (h.meet(rp, host_key, host_magic, false).unwrap().key, r.meet(hp, relay_key, relay_magic, true).unwrap().key)
        };
        let (h, r) = run(&[7; 32], &[7; 32], b"AAAA", b"AAAA");
        assert_eq!(h, r);
        assert_ne!(run(&[7; 32], &[7; 32], b"AAAA", b"AAAA").0, h, "every connection has its own");
        let (h, r) = run(&[7; 32], &[8; 32], b"AAAA", b"AAAA");
        assert_ne!(h, r, "another pairing key");
        let (h, r) = run(&[7; 32], &[7; 32], b"AAAA", b"BBBB");
        assert_ne!(h, r, "one channel passed off as another");
        assert!(Half::new().meet([0; 32], &[7; 32], b"AAAA", false).is_none(), "a half that decides the result alone");
    }

    /// Someone who recorded a connection and later gets the pairing key has everything that was on
    /// the wire and still not the session: that takes a secret half, and both are gone.
    #[test]
    fn the_pairing_key_and_a_recording_do_not_give_the_session() {
        let (h, r) = (Half::new(), Half::new());
        let (hp, rp) = (h.public, r.public);
        let session = h.meet(rp, &[7; 32], b"AAAA", false).unwrap();
        let recorded = [&rp[..], &hp, b"AAAA"].concat();
        assert_ne!(sign(&[7; 32], &recorded, "plugover session"), session.key);
    }

    #[test]
    fn same_code_same_key_wrong_code_no_match() {
        let pair = |host_code: &str, relay_code: &str| {
            let (h, hm) = pake_start(host_code, true);
            let (r, rm) = pake_start(relay_code, false);
            (pake_finish(h, &rm).unwrap(), pake_finish(r, &hm).unwrap())
        };
        let (h, r) = pair("482913", "482913");
        assert_eq!(h, r);
        let (h, r) = pair("482913", "482914");
        assert_ne!(h, r);
    }

    #[test]
    fn codes() {
        assert_eq!(new_code().len(), 6);
        assert_eq!(normalize_code(" 482-913 ").as_deref(), Some("482913"));
        assert_eq!(normalize_code("482 91"), None);
        assert_eq!(normalize_code("48a913"), None);
    }
}
