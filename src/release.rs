//! Telling releases apart, and checking that what was downloaded is one.

use anyhow::{Context, Result};
use std::{fs, io::Read, path::Path};

pub const RELEASES: &str = "https://api.github.com/repos/wiktorekdev/plugover/releases/latest";
pub const DOWNLOADS: &str = "https://github.com/wiktorekdev/plugover/releases/download";
/// Signs every release's SHA256SUMS (scripts/build.sh); the same key as packaging/release-key.pem.
const RELEASE_KEY: &str = "36f00a35e08acd30f5b87010dfa33c62c9e4b4e8318f5a332e5c4b515ba7cb72";

/// "0.10.1" > "0.9.3", compared as numbers.
pub fn newer(a: &str, b: &str) -> bool {
    // A build between releases (`0.9.0+abc1234`) counts as the release it follows.
    let parse = |v: &str| v.split('+').next().unwrap_or(v).split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parse(a) > parse(b)
}

/// Whether this is what a release is called, like "1.2.3".
pub fn version(value: &str) -> bool {
    value.split('.').count() == 3
        && value.split('.').all(|p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok()
        })
}

/// The version of a release, from what GitHub says about it.
pub fn version_in(answer: &str) -> Result<String> {
    let release: serde_json::Value = serde_json::from_str(answer).context("GitHub answered something unexpected")?;
    Ok(release["tag_name"].as_str().context("the latest release has no tag")?.trim_start_matches('v').to_string())
}

/// The checksum of `file` in a release's SHA256SUMS.
pub fn sum_of(file: &str, sums: &str) -> Result<String> {
    sums.lines().find_map(|l| l.strip_suffix(file).map(|h| h.trim().to_string())).context("SHA256SUMS does not list this platform's file")
}

/// Checks that a release's SHA256SUMS was signed with Plugover's release key.
pub fn check_signature(sums: &[u8], sig: &[u8]) -> Result<()> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let key: [u8; 32] = hex::decode(RELEASE_KEY)?.try_into().expect("32 bytes");
    let key = VerifyingKey::from_bytes(&key).expect("a valid release key");
    let sig = Signature::from_slice(sig).map_err(|_| anyhow::anyhow!("the release's signature is malformed"))?;
    key.verify_strict(sums, &sig).map_err(|_| anyhow::anyhow!("the release is not signed with Plugover's key; nothing was installed"))
}

/// Checks a downloaded file against its pinned SHA-256.
pub fn check_sha256(path: &Path, want: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got = hex::encode(h.finalize());
    anyhow::ensure!(got == want, "{} does not match its checksum (got {got}); nothing from it was installed", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_between_releases_counts_as_the_one_it_follows() {
        assert!(newer("0.10.0", "0.9.0+abc1234") && !newer("0.9.0+abc1234", "0.9.0") && !newer("0.9.0", "0.9.0+abc1234"));
        assert!(newer("0.9.1", "0.9.0") && !newer("0.9.0", "0.10.0"));
    }

    #[test]
    fn releases_must_be_signed_with_the_release_key() {
        let sums = b"abc  plugover-9.9.9-linux-x86_64\n";
        // Made with: openssl pkeyutl -sign -inkey <release key> -rawin -in <sums>
        let sig = hex::decode(
            "a39fd7a6f819be4d94eae718f194786cdf2854fa5643ca4fa19b59948021a5ffb39656562689a5b4a0935c658ffb6dd362f022c0c216cdc303a99fb37cbfa903",
        )
        .unwrap();
        check_signature(sums, &sig).unwrap();
        assert!(check_signature(b"abd  plugover-9.9.9-linux-x86_64\n", &sig).is_err(), "changed checksums");
        assert!(check_signature(sums, &sig[1..]).is_err());
    }

    #[test]
    fn the_newest_release_and_its_checksums_are_read() {
        assert_eq!(version_in(r#"{"tag_name":"v1.2.3"}"#).unwrap(), "1.2.3");
        assert!(version_in("{}").is_err() && version_in("<html>").is_err());
        let sums = "aa  plugover-1.2.3-linux-armv7\nbb  plugover-android.apk\n";
        assert_eq!(sum_of("plugover-android.apk", sums).unwrap(), "bb");
        assert!(sum_of("plugover-1.2.3-windows-x86_64.exe", sums).is_err());
    }
}
