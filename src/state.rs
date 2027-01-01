//! What survives a restart: the relay's identity and paired hosts, the host's paired relays and
//! which devices it uses when you play. Stored as TOML, written atomically, readable only by
//! the owner because it holds keys.

use crate::{auth, catalog::Risk};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{fs, io::Write, path::Path};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RelayState {
    /// Paired Bluetooth devices to reconnect without a host being online.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reconnect: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnect_seconds: Option<u64>,
    /// Random id announced over mDNS, so hosts find the relay again after an address change.
    pub id: String,
    /// vendor:product ids hosts may use. Unset shares every device but those in `unshared`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Vec<String>>,
    /// Models turned off while everything else is shared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unshared: Vec<String>,
    /// Storage and network adapters someone turned on; no list above covers those.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub risky: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<PairedHost>,
    /// The port the relay service listens on, when not `proto::DEFAULT_PORT`; for `doctor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl RelayState {
    /// Whether the relay lends this model at all.
    pub fn shares(&self, device: &str, risk: Option<Risk>) -> bool {
        match risk {
            Some(_) => self.risky.iter().any(|d| d == device),
            None => listed(&self.share, &self.unshared, device),
        }
    }

    /// Why `host` may not have a device even though it could be lent.
    pub fn withheld(&self, host: &str, device: &str, risk: Option<Risk>) -> Option<&'static str> {
        if !self.shares(device, risk) {
            return Some(risk.map_or("not shared by the sender", Risk::label));
        }
        self.hosts.iter().any(|h| h.id == host && !h.may_use(device)).then_some("not shared with this computer")
    }

    /// Whether models nobody turned on or off yet are shared. Those plugged in (`here`) keep what
    /// they have.
    pub fn share_new(&mut self, on: bool, here: &[String]) {
        let (shared, off): (Vec<String>, Vec<String>) = here.iter().cloned().partition(|d| self.shares(d, None));
        match (&self.share, on) {
            (Some(_), true) => (self.share, self.unshared) = (None, off),
            (None, false) => (self.share, self.unshared) = (Some(shared), Vec::new()),
            _ => {}
        }
        for list in [self.share.as_mut(), Some(&mut self.unshared)].into_iter().flatten() {
            list.sort();
            list.dedup();
        }
    }

    /// One paired host by id or name.
    pub fn host(&self, who: &str) -> Option<&PairedHost> {
        self.hosts.iter().find(|h| h.id == who || h.name == who)
    }
}

/// A share list allows what is on it; without one, everything not turned off.
fn listed(share: &Option<Vec<String>>, unshared: &[String], device: &str) -> bool {
    match share {
        Some(s) => s.iter().any(|d| d == device),
        None => !unshared.iter().any(|d| d == device),
    }
}

/// Turns one model on or off in a share list. `narrow`: turning one on where there is no list yet
/// starts one with only that model, as `plugover share --with` does.
pub fn set_shared(share: &mut Option<Vec<String>>, unshared: &mut Vec<String>, device: &str, on: bool, narrow: bool) {
    let was_off = unshared.iter().any(|d| d == device);
    unshared.retain(|d| d != device);
    match share {
        Some(list) => {
            list.retain(|d| d != device);
            if on {
                list.push(device.into());
            }
        }
        None if !on => unshared.push(device.into()),
        None if narrow && !was_off => *share = Some(vec![device.into()]),
        None => {}
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PairedHost {
    /// This host can connect free devices but cannot interrupt another host.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_only: bool,
    /// This host may not change anything on the relay: its Bluetooth devices and its Plugover.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_manage: bool,
    pub id: String,
    pub name: String,
    pub key: String,
    /// vendor:product ids this host may use of those the relay shares. Unset allows all of them
    /// but those in `unshared`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unshared: Vec<String>,
}

impl PairedHost {
    /// Whether someone means this one by `who`, its name in any case or its id.
    pub fn is(&self, who: &str) -> bool {
        self.id == who || self.name.to_lowercase() == who.to_lowercase()
    }

    pub fn may_use(&self, device: &str) -> bool {
        listed(&self.share, &self.unshared, device)
    }
}

/// Open while a pairing code is valid; written by `plugover code`, read by the relay service.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PairingWindow {
    pub code: String,
    /// Unix seconds.
    pub expires: u64,
    /// Wrong codes left before the window closes.
    pub attempts: u8,
    /// Hosts may pair from internet addresses too, not only from local networks and VPNs.
    #[serde(default)]
    pub anywhere: bool,
}

impl PairingWindow {
    pub fn path(relay_state: &Path) -> std::path::PathBuf {
        relay_state.with_file_name("pairing.toml")
    }

    pub fn is_open(&self) -> bool {
        !self.code.is_empty() && self.attempts > 0 && now() < self.expires
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct HostConfig {
    #[serde(default)]
    pub relay: Vec<PairedRelay>,
    /// Devices passed through whenever a stream runs.
    #[serde(default)]
    pub auto: Vec<AutoRule>,
    /// Names and kinds set with `plugover rename`, for devices Plugover gets wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub label: Vec<Label>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device_name: Vec<DeviceName>,
    /// Devices (vendor:product) whose keyboard and mouse stay with this computer's desktop when a
    /// stream runs the game on a screen of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desktop: Vec<String>,
    /// Sources that have reported streams here (punktfunk, a host app's hook). After a restart they
    /// count as watching for a while, so devices in auto mode do not connect before they speak up.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Sources that report streams through a hook in their host app (Sunshine's prep commands),
    /// and the port that app listens on while it runs: while it answers, the source is watching.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub watch: std::collections::BTreeMap<String, u16>,
    /// Sources whose streams do nothing here, turned off in the window's settings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
    /// Never ask GitHub for new releases unless told to.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_update_checks: bool,
    /// Devices connected by hand stay away after the connection broke.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_reconnect: bool,
    /// What the desktop's notifications tell. None until someone changes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alerts: Option<Alerts>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    /// A battery at `battery_at` percent or less.
    pub battery: bool,
    pub battery_at: u8,
    /// A device that goes away while a stream runs.
    pub dropouts: bool,
}

impl Default for Alerts {
    fn default() -> Self {
        Self { battery: true, battery_at: 15, dropouts: true }
    }
}

/// What of it can go to another computer: neither pairings nor what is installed here.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Portable {
    pub no_update_checks: bool,
    pub no_reconnect: bool,
    pub desktop: Vec<String>,
    pub ignored: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alerts: Option<Alerts>,
    pub auto: Vec<AutoRule>,
    pub label: Vec<Label>,
    pub device_name: Vec<DeviceName>,
}

impl Portable {
    pub fn of(c: &HostConfig) -> Self {
        let c = c.clone();
        Self { no_update_checks: c.no_update_checks, no_reconnect: c.no_reconnect, desktop: c.desktop, ignored: c.ignored, alerts: c.alerts, auto: c.auto, label: c.label, device_name: c.device_name }
    }

    pub fn put_into(self, c: &mut HostConfig) {
        (c.no_update_checks, c.desktop, c.ignored, c.alerts) = (self.no_update_checks, self.desktop, self.ignored, self.alerts);
        c.no_reconnect = self.no_reconnect;
        (c.auto, c.label, c.device_name) = (self.auto, self.label, self.device_name);
    }
}

impl HostConfig {
    pub fn model_label(&self, id: &str) -> Option<&Label> {
        self.label.iter().find(|label| label.device == id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    /// vendor:product.
    pub device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::catalog::Kind>,
}

impl Label {
    pub fn apply(labels: &[Label], id: &str, identity: &mut crate::catalog::Identity) {
        if let Some(l) = labels.iter().find(|l| l.device == id) {
            identity.relabel(l.name.as_deref(), l.kind);
        }
    }
}

/// Sets or, with neither a name nor a kind, removes the label of one model.
pub fn set_label(labels: &mut Vec<Label>, device: String, name: Option<String>, kind: Option<crate::catalog::Kind>) -> Result<()> {
    let name = checked_name(name)?;
    labels.retain(|l| l.device != device);
    if name.is_some() || kind.is_some() {
        labels.push(Label { device, name, kind });
    }
    Ok(())
}

pub fn checked_name(name: Option<String>) -> Result<Option<String>> {
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    anyhow::ensure!(name.as_ref().is_none_or(|n| n.chars().count() <= 60), "keep the name under 60 characters");
    Ok(name)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceName {
    pub relay: String,
    pub device: String,
    /// For a serial-scoped name, the port the device was on when last named.
    pub port: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    pub name: String,
}

impl DeviceName {
    pub fn matches(&self, relay: &str, device: &str, port: &str, serial: Option<&str>) -> bool {
        self.relay == relay
            && self.device == device
            && match (&self.serial, serial) {
                (Some(saved), Some(seen)) => saved == seen,
                (None, None) => self.port == port,
                _ => false,
            }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedRelay {
    pub id: String,
    pub name: String,
    /// Where the relay is reached: ip:port, or the name it was paired by.
    pub address: String,
    /// The name it was paired by (dynamic DNS, Tailscale), tried again when `address` stops
    /// answering, which happens after mDNS found the relay on a LAN and the host left it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    /// Our id towards this relay.
    pub host_id: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoRule {
    pub relay: String,
    /// vendor:product.
    pub device: String,
    /// What the device was called when the rule was made, to show it while it is unplugged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Only the device on this port (busid), for when several of the same model are plugged in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// Only the device with this serial number, on whichever port: for several of the same model
    /// that each have their own serial number. Ones without need `port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(default, skip_serializing_if = "Mode::is_auto")]
    pub mode: Mode,
}

impl AutoRule {
    /// The device `device` (vendor:product) at `busid` with the serial number `serial`.
    pub fn matches_one(&self, relay: &str, device: &str, busid: &str, serial: Option<&str>) -> bool {
        self.relay == relay
            && self.device == device
            && self.port.as_deref().is_none_or(|p| p == busid)
            && self.serial.as_deref().is_none_or(|want| serial.and_then(crate::sysfs::real_serial).as_deref() == Some(want))
    }

    /// Covers one port or one serial number, not the whole model.
    pub fn narrow(&self) -> bool {
        self.port.is_some() || self.serial.is_some()
    }

    /// Connects outside streams too. `watching`: something here reports streams.
    pub fn always(&self, watching: bool) -> bool {
        match self.mode {
            Mode::Auto => !watching,
            Mode::Always => true,
            Mode::Session => false,
        }
    }
}

/// When a chosen device connects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// During streams when something here reports them (punktfunk, a host app's hook), always
    /// otherwise.
    #[default]
    Auto,
    Always,
    /// Only while a stream runs.
    Session,
}

impl Mode {
    fn is_auto(&self) -> bool {
        *self == Mode::Auto
    }
}

/// Checks and normalizes a vendor:product id such as `046D:C24F`.
pub fn device_id(input: &str) -> Result<String> {
    let id = input.trim().to_lowercase();
    let ok = id.len() == 9 && id.as_bytes()[4] == b':' && id.bytes().enumerate().all(|(i, b)| i == 4 || b.is_ascii_hexdigit());
    anyhow::ensure!(ok, "{input:?} is not a USB id; they look like 046d:c24f (see `plugover status`)");
    Ok(id)
}

/// Turns one auto-connect rule on or off. A whole-model operation applies to every rule of the
/// model. Enabling one port or serial number narrows a whole-model rule; disabling one removes
/// only its own rule.
pub fn set_auto(rules: &mut Vec<AutoRule>, rule: AutoRule, on: bool) {
    rules.retain(|a| {
        if a.relay != rule.relay || a.device != rule.device {
            return true;
        }
        match (rule.narrow(), a.narrow()) {
            (false, _) => false,
            (true, false) => !on,
            (true, true) => (&a.port, &a.serial) != (&rule.port, &rule.serial),
        }
    });
    if on {
        rules.push(rule);
    }
}

pub fn decode_key(hex_key: &str) -> Result<auth::Key> {
    hex::decode(hex_key).ok().and_then(|b| b.try_into().ok()).context("stored key is malformed")
}

pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("reading {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let dir = path.parent().context("state path has no directory")?;
    fs::create_dir_all(dir)?;
    // Its own name, so two writers never share one; the rename makes the new file appear whole.
    let tmp = path.with_extension(format!("{}.tmp", hex::encode(auth::random::<6>())));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = (|| -> Result<()> {
        let mut file = opts.open(&tmp)?;
        file.write_all(toml::to_string_pretty(value)?.as_bytes())?;
        // On disk before the rename: a power cut must leave the old file or the new one, never an
        // empty one (an empty relay.toml would be a relay with no pairings).
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written.with_context(|| format!("writing {}", path.display()))
}

/// Loads, changes and saves `path` while holding a lock that every other `update` of it waits
/// for, in this process or another (the relay service and the `plugover` commands that change its
/// state). Nothing is saved when `change` fails.
pub fn update<T: Serialize + DeserializeOwned + Default, R>(path: &Path, change: impl FnOnce(&mut T) -> Result<R>) -> Result<R> {
    let dir = path.parent().context("state path has no directory")?;
    fs::create_dir_all(dir)?;
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let lock = opts.open(path.with_extension("lock")).with_context(|| format!("locking {}", path.display()))?;
    lock.lock()?;
    let mut value = load(path)?;
    let result = change(&mut value)?;
    save(path, &value)?;
    Ok(result)
}

/// This machine's name, for pairing and the UI.
pub fn hostname() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(target_os = "android")]
    let name = Some(crate::android::name());
    #[cfg(not(any(windows, target_os = "android")))]
    let name = fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|s| s.trim().to_string());
    name.filter(|n| !n.is_empty()).unwrap_or_else(|| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_host_config() {
        let path = std::env::temp_dir().join(format!("plugover-state-{}/host.toml", std::process::id()));
        assert!(load::<HostConfig>(&path).unwrap().relay.is_empty(), "missing file means empty config");
        let cfg = HostConfig {
            relay: vec![PairedRelay {
                id: "ab".into(),
                name: "simrig".into(),
                address: "192.168.1.50:7275".into(),
                named: None,
                host_id: "01".into(),
                key: "00".repeat(32),
            }],
            auto: vec![AutoRule { relay: "ab".into(), device: "046d:c24f".into(), title: Some("Logitech G29".into()), port: None, serial: None, mode: Mode::Always }],
            label: Vec::new(),
            device_name: Vec::new(),
            desktop: vec!["046d:c31c".into()],
            sources: vec!["punktfunk".into()],
            watch: [("sunshine".to_string(), 47989)].into(),
            ignored: vec!["steam".into()],
            no_update_checks: true,
            no_reconnect: true,
            alerts: Some(Alerts { battery_at: 25, ..Default::default() }),
        };
        let mut cfg = cfg;
        set_label(&mut cfg.label, "0fd9:0080".into(), Some(" Stream Deck ".into()), None).unwrap();
        set_label(&mut cfg.label, "0fd9:0080".into(), None, Some(crate::catalog::Kind::Other)).unwrap();
        set_label(&mut cfg.label, "3299:0009".into(), Some("Mic".into()), Some(crate::catalog::Kind::Audio)).unwrap();
        set_label(&mut cfg.label, "3299:0009".into(), Some("  ".into()), None).unwrap();
        assert!(set_label(&mut cfg.label, "1111:2222".into(), Some("x".repeat(61)), None).is_err());
        assert_eq!(cfg.label, [Label { device: "0fd9:0080".into(), name: None, kind: Some(crate::catalog::Kind::Other) }], "a new label replaces the old one; an empty one removes it");
        save(&path, &cfg).unwrap();
        let back: HostConfig = load(&path).unwrap();
        assert_eq!((back.auto, back.label, back.desktop, back.sources, back.watch), (cfg.auto, cfg.label, cfg.desktop, cfg.sources, cfg.watch));
        let short: HostConfig = toml::from_str("[[auto]]\nrelay = \"ab\"\ndevice = \"046d:c24f\"\n").unwrap();
        assert_eq!(short.auto[0].mode, Mode::Auto, "a rule that names no mode is in auto mode");
        assert!(short.device_name.is_empty() && short.sources.is_empty());
        assert_eq!(decode_key(&back.relay[0].key).unwrap(), [0u8; 32]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn auto_rules_per_port() {
        let rule = |port: Option<&str>| AutoRule { relay: "r".into(), device: "045e:028e".into(), title: None, port: port.map(Into::into), serial: None, mode: Mode::Auto };
        let matches = |rule: &AutoRule, relay, port, serial| rule.matches_one(relay, "045e:028e", port, serial);
        let mut rules = Vec::new();
        set_auto(&mut rules, rule(None), true);
        assert!(matches(&rules[0], "r", "1-2", None) && matches(&rules[0], "r", "1-3", None), "any port");
        set_auto(&mut rules, rule(Some("1-2")), false);
        assert_eq!(rules, [rule(None)], "a disabled port does not remove the any-port rule");
        set_auto(&mut rules, rule(Some("1-2")), true);
        set_auto(&mut rules, rule(Some("1-3")), true);
        assert_eq!(rules.len(), 2, "port rules replace the any-port rule and keep each other");
        assert!(!matches(&rules[0], "r", "1-4", None) && !matches(&rules[0], "x", "1-2", None));
        set_auto(&mut rules, rule(Some("1-2")), false);
        assert_eq!(rules.iter().map(|r| r.port.as_deref()).collect::<Vec<_>>(), [Some("1-3")]);
        set_auto(&mut rules, rule(None), false);
        assert!(rules.is_empty());

        // One of two pads with serial numbers, on whichever port it is.
        let one = AutoRule { serial: Some("SN1".into()), ..rule(None) };
        set_auto(&mut rules, rule(None), true);
        set_auto(&mut rules, one.clone(), true);
        assert_eq!(rules, std::slice::from_ref(&one), "it narrows the whole-model rule");
        assert!(matches(&rules[0], "r", "1-4", Some(" SN1 ")), "any port");
        assert!(!matches(&rules[0], "r", "1-4", Some("SN2")) && !matches(&rules[0], "r", "1-4", None));
        set_auto(&mut rules, rule(Some("1-2")), true);
        set_auto(&mut rules, one.clone(), false);
        assert_eq!(rules, [rule(Some("1-2"))], "turning it off leaves the port rule");
    }

    #[test]
    fn device_ids() {
        assert_eq!(device_id(" 046D:C24F ").unwrap(), "046d:c24f");
        assert!(device_id("046d-c24f").is_err());
        assert!(device_id("46d:c24f").is_err());
        assert!(device_id("046g:c24f").is_err());
    }

    #[test]
    fn concurrent_updates_all_land() {
        let path = std::env::temp_dir().join(format!("plugover-update-{}/relay.toml", std::process::id()));
        let writers: Vec<_> = (0..16)
            .map(|n| {
                let path = path.clone();
                std::thread::spawn(move || {
                    update(&path, |st: &mut RelayState| {
                        st.hosts.push(PairedHost { id: format!("{n:02}"), name: format!("host{n}"), ..Default::default() });
                        Ok(())
                    })
                    .unwrap()
                })
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        let st: RelayState = load(&path).unwrap();
        assert_eq!(st.hosts.len(), 16, "no update lost another");
        let err = update(&path, |st: &mut RelayState| -> Result<()> {
            st.hosts.clear();
            anyhow::bail!("changed my mind")
        });
        assert!(err.is_err());
        assert_eq!(load::<RelayState>(&path).unwrap().hosts.len(), 16, "a failed change saves nothing");
        let leftovers = fs::read_dir(path.parent().unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tmp")).count();
        assert_eq!(leftovers, 0);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn share_list_withholds_the_rest() {
        let mut st = RelayState::default();
        assert_eq!(st.withheld("a", "046d:c24f", None), None, "no list shares everything");
        st.share = Some(vec!["046d:c24f".into(), "054c:0ce6".into()]);
        assert_eq!(st.withheld("a", "046d:c24f", None), None);
        assert!(st.withheld("a", "045e:028e", None).is_some());
        // One host may use less, and never more than the relay shares.
        st.hosts.push(PairedHost { id: "a".into(), share: Some(vec!["054c:0ce6".into(), "045e:028e".into()]), ..Default::default() });
        assert_eq!(["046d:c24f", "054c:0ce6", "045e:028e"].map(|d| st.withheld("a", d, None)), [Some("not shared with this computer"), None, Some("not shared by the sender")]);
        assert_eq!(st.withheld("b", "046d:c24f", None), None);
        let back: RelayState = toml::from_str(&toml::to_string_pretty(&st).unwrap()).unwrap();
        assert_eq!((back.share, &back.hosts[0].share), (st.share, &st.hosts[0].share));
    }
}
