//! What the host daemon reports, shared by the CLI, `doctor` and the window.

use crate::{proto::DeviceInfo, state::Mode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    pub host: String,
    /// Plugover on this host.
    #[serde(default)]
    pub version: String,
    /// A stream is running.
    pub session: bool,
    /// What says so: "punktfunk", "cli", or another source.
    #[serde(default)]
    pub sessions: Vec<String>,
    /// Something here reports streams, so devices in auto mode connect only during them.
    #[serde(default)]
    pub watching: bool,
    /// This host can take a relay's Bluetooth devices (Linux and Windows hosts).
    #[serde(default)]
    pub bluetooth: bool,
    /// This host passes keyboards and mice into a stream's own screen (Linux hosts, gamescope).
    /// Elsewhere they always reach the game, so there is nothing to choose.
    #[serde(default)]
    pub screens: bool,
    /// The window can test the controls of devices plugged in here.
    #[serde(default)]
    pub tests: bool,
    /// A newer Plugover release, once the daemon has seen one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    pub relays: Vec<RelayStatus>,
    /// The vhci ports this daemon's devices are on (Linux), so `doctor` can tell which ports
    /// other programs hold.
    #[serde(default)]
    pub ports: Vec<u32>,
    /// How the automations here are doing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automations: Option<Vec<crate::automations::Doing>>,
    /// Plugover is quitting, so its window closes too.
    #[serde(default)]
    pub quitting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayStatus {
    /// This host can connect free devices but cannot interrupt another host.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_only: bool,
    /// This host may not manage the relay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_manage: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<Trouble>,
    /// When it was last there, if it was since this computer started Plugover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_since: Option<u64>,
    /// How quickly the relay answers; none until it has answered a few times.
    #[serde(default)]
    pub latency: Option<Latency>,
    pub devices: Vec<DeviceStatus>,
    /// Devices chosen for auto-connect that the relay does not have right now.
    #[serde(default)]
    pub missing: Vec<Missing>,
    /// It is offline because it does not know this computer (any more).
    #[serde(default)]
    pub pairing_required: bool,
    /// It is offline because it hangs up on the handshake, as another version of Plugover does.
    #[serde(default)]
    pub hung_up: bool,
    /// Whether it can be woken while it is offline, and how that goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake: Option<Wake>,
    /// It has a Bluetooth adapter.
    #[serde(default)]
    pub bluetooth: bool,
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

impl RelayStatus {
    /// Whether it answers anything at all, if only that it runs an older Plugover.
    #[cfg(feature = "window")]
    pub fn reachable(&self) -> bool {
        self.online || self.hung_up
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wake {
    Ready,
    Waking,
    Failed,
}

/// What one input node of a game device plugged in here reads now, for the window's control test.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    pub name: String,
    pub axes: Vec<Axis>,
    /// Every button it has, by Linux key code (BTN_MISC, 0x100, and up).
    pub buttons: Vec<u16>,
    /// Those held down now.
    pub pressed: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Axis {
    /// Linux ABS_* code: 0 X, 1 Y, 2 Z, 3 RX, 4 RY, 5 RZ, 16 and 17 the first hat.
    pub code: u16,
    pub value: i32,
    pub min: i32,
    pub max: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// The rule may refer to a wheel's previous USB mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_number: Option<String>,
    /// Both a port rule and a serial rule apply.
    #[serde(default)]
    pub overlap: bool,
    /// When it connects, as its rule says (auto without one).
    #[serde(default)]
    pub mode: Mode,
    /// It connects outside streams too, with its mode as it works out here now.
    #[serde(default)]
    pub always: bool,
    /// Connected by hand until the connection broke; it comes back by itself.
    #[serde(default)]
    pub returning: bool,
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

impl DeviceStatus {
    /// The window and CLI must edit the same rule, including one set explicitly by port.
    pub fn only_this(&self) -> (Option<String>, Option<String>) {
        let serial = if self.auto_serial {
            self.auto_number.clone().or_else(|| self.info.serial.clone())
        } else {
            self.naming.as_ref().and_then(|n| n.serial.clone())
        };
        match serial {
            Some(sn) if !self.auto_port => (None, Some(sn)),
            _ => (Some(self.info.busid.clone()), None),
        }
    }

    /// A change to the share list prevents a new connection. An existing one can still be returned.
    pub fn available_or_connected(&self) -> bool {
        self.state == DeviceState::Here || self.info.identity.blocked.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoForceFeedback {
    /// The driver it needs, when Plugover knows it.
    pub driver: Option<String>,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
pub struct History {
    /// Times it vanished while plugged in here (the network, or the relay, let go of it).
    pub drops: u32,
    pub last_drop: Option<u64>,
    /// The last time it could not connect, and why, even if it connected since.
    pub last_error: Option<String>,
    pub last_error_at: Option<u64>,
}

/// Round trips over the network to the relay, in milliseconds, over the last few seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Latency {
    pub average: f64,
    /// Slowest minus fastest: how steady the link is, which matters as much for force feedback.
    pub jitter: f64,
    #[serde(default)]
    pub slowest: f64,
}

impl Latency {
    /// None until there are enough samples to say anything.
    pub fn of(samples: &[std::time::Duration]) -> Option<Self> {
        if samples.len() < 3 {
            return None;
        }
        let ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
        let (lo, hi) = ms.iter().fold((f64::MAX, 0f64), |(lo, hi), &m| (lo.min(m), hi.max(m)));
        Some(Self { average: ms.iter().sum::<f64>() / ms.len() as f64, jitter: hi - lo, slowest: hi })
    }

    /// Steady and quick enough for a wheel; spikes hurt force feedback more than the average.
    pub fn good(&self) -> bool {
        self.average < 5.0 && self.jitter < 10.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceState {
    /// Plugged in here.
    Here,
    Free,
    /// Another host, or another USB/IP client, has it.
    Elsewhere,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Missing {
    /// vendor:product.
    pub id: String,
    pub title: String,
    /// What it was last known as, if anything.
    #[serde(default)]
    pub kind: Option<crate::catalog::Kind>,
    /// Set when the rule is for one port.
    #[serde(default)]
    pub port: Option<String>,
    /// Set when the rule is for the device with this serial number.
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub named: Option<MissingName>,
    #[serde(default)]
    pub ambiguous: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingName {
    pub port: String,
    pub serial: Option<String>,
}

/// A relay announced on the network.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
pub struct Discovered {
    pub relays: Vec<Found>,
}
