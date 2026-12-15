//! What the host daemon reports, shared by the CLI, `doctor` and the console page. `cargo test`
//! writes the console's TypeScript types from these into ui/src/generated/.

use crate::{proto::DeviceInfo, state::Mode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Status {
    pub host: String,
    /// Plugover on this host; empty from daemons before 0.5.
    #[serde(default)]
    pub version: String,
    /// A stream is running.
    pub session: bool,
    /// What says so: "punktfunk", "cli", or another source; empty from daemons before 0.7.
    #[serde(default)]
    pub sessions: Vec<String>,
    /// Something here reports streams, so devices in auto mode connect only during them.
    #[serde(default)]
    pub watching: bool,
    /// This host can take a relay's Bluetooth devices (Linux hosts, through uhid).
    #[serde(default)]
    pub bluetooth: bool,
    /// This host passes keyboards and mice into a stream's own screen (Linux hosts, gamescope).
    /// Elsewhere they always reach the game, so there is nothing to choose.
    #[serde(default)]
    pub screens: bool,
    /// A newer Plugover release, once the daemon has seen one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    pub relays: Vec<RelayStatus>,
    /// The vhci ports this daemon's devices are on (Linux), so `doctor` can tell which ports
    /// other programs hold.
    #[serde(default)]
    pub ports: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct RelayStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub management: Option<bool>,
    pub id: String,
    pub name: String,
    pub address: String,
    pub online: bool,
    /// Plugover on the relay, once it answered.
    #[serde(default)]
    pub version: Option<String>,
    /// Why it is offline.
    #[serde(default)]
    pub error: Option<String>,
    /// How quickly the relay answers; none until it has answered a few times (or before 0.5.1).
    #[serde(default)]
    pub latency: Option<Latency>,
    pub devices: Vec<DeviceStatus>,
    /// Devices chosen for auto-connect that the relay does not have right now.
    #[serde(default)]
    pub missing: Vec<Missing>,
    // Older daemons only sent a human-readable error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub pairing_required: Option<bool>,
    /// A relay that reports its list also supports editing it from the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sharing: Option<crate::proto::Sharing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub bluetooth: Option<bool>,
}

/// What one input node of a game device plugged in here reads now, for the page's input test.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InputNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub feedback: Option<String>,
    pub name: String,
    pub axes: Vec<Axis>,
    /// Every button it has, by Linux key code (BTN_MISC, 0x100, and up).
    pub buttons: Vec<u16>,
    /// Those held down now.
    pub pressed: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Axis {
    /// Linux ABS_* code: 0 X, 1 Y, 2 Z, 3 RX, 4 RY, 5 RZ, 16 and 17 the first hat.
    pub code: u16,
    pub value: i32,
    pub min: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DeviceStatus {
    #[serde(flatten)]
    pub info: DeviceInfo,
    pub state: DeviceState,
    /// Connects whenever a stream runs.
    pub auto: bool,
    /// The auto-connect rule names this port, not only the model.
    #[serde(default)]
    pub auto_port: bool,
    /// The rule is for this device's serial number, on whichever port.
    #[serde(default)]
    pub auto_serial: bool,
    /// When it connects, as its rule says (auto without one).
    #[serde(default)]
    pub mode: Mode,
    /// It connects outside streams too, with its mode as it works out here now.
    #[serde(default)]
    pub always: bool,
    /// Why the last try to connect it failed, while it keeps failing.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub history: History,
    /// While a stream runs on a screen of its own (a headless gamescope), its keyboard or mouse
    /// goes there instead of to the desktop: the screen's name.
    #[serde(default)]
    pub routed: Option<String>,
    /// Why its keyboard or mouse cannot be passed into that screen.
    #[serde(default)]
    pub route_error: Option<String>,
    /// Its keyboard and mouse stay with this computer's desktop even then.
    #[serde(default)]
    pub desktop: bool,
    #[serde(default)]
    pub naming: Option<DeviceNaming>,
    /// Whose labels its buttons carry, for a pad SDL knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<crate::catalog::PadFamily>,
    /// A wheel plugged in here whose force feedback no driver on this computer handles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_force_feedback: Option<NoForceFeedback>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct NoForceFeedback {
    /// The driver it needs, when Plugover knows it.
    pub driver: Option<String>,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DeviceNaming {
    /// The title the device would have without its own name.
    pub model_title: String,
    pub model_name: Option<String>,
    pub model_kind: Option<crate::catalog::Kind>,
    pub instance_name: Option<String>,
    /// Set only when this device can be identified by serial instead of its port.
    pub serial: Option<String>,
}

/// What happened to a device since the host daemon started. Times are Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct History {
    /// Times it vanished while plugged in here (the network, or the relay, let go of it).
    pub drops: u32,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_drop: Option<u64>,
    /// The last time it could not connect, and why, even if it connected since.
    pub last_error: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_error_at: Option<u64>,
}

/// Round trips over the network to the relay, in milliseconds, over the last few seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Latency {
    pub average: f64,
    /// Slowest minus fastest: how steady the link is, which matters as much for force feedback.
    pub jitter: f64,
}

impl Latency {
    /// None until there are enough samples to say anything.
    pub fn of(samples: &[std::time::Duration]) -> Option<Self> {
        if samples.len() < 3 {
            return None;
        }
        let ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
        let (lo, hi) = ms.iter().fold((f64::MAX, 0f64), |(lo, hi), &m| (lo.min(m), hi.max(m)));
        Some(Self { average: ms.iter().sum::<f64>() / ms.len() as f64, jitter: hi - lo })
    }

    /// Steady and quick enough for a wheel; spikes hurt force feedback more than the average.
    pub fn good(&self) -> bool {
        self.average < 5.0 && self.jitter < 10.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "lowercase")]
pub enum DeviceState {
    /// Plugged in here.
    Here,
    Free,
    /// Another host, or another USB/IP client, has it.
    Elsewhere,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Missing {
    /// vendor:product.
    pub id: String,
    pub title: String,
    /// Set when the rule is for one port.
    #[serde(default)]
    pub port: Option<String>,
    /// Set when the rule is for the device with this serial number.
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub named: Option<MissingName>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct MissingName {
    pub port: String,
    pub serial: Option<String>,
}

/// A relay announced on the network.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Found {
    pub id: String,
    pub name: String,
    pub paired: bool,
    /// The announced address that answers; none if no address does.
    #[serde(default)]
    pub address: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct Discovered {
    pub relays: Vec<Found>,
}
