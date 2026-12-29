//! A slot identifies a live USB connection. A device can move to another slot.
//! Resolve its identity against the entire relay snapshot before matching any rule.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct DeviceKey {
    pub model: String,
    pub serial: Option<String>,
}

#[derive(Hash, Eq, PartialEq, Debug)]
pub(super) enum Instance {
    Serial(String),
    Port(String),
}

pub(super) type Returned = (String, String, Instance);

impl DeviceKey {
    pub fn seen(d: &proto::DeviceInfo, devices: &[proto::DeviceInfo]) -> Self {
        Self { model: d.id.clone(), serial: unique_serial(d, devices) }
    }

    pub fn attached(slot: &Slot, devices: &[proto::DeviceInfo], track: Option<&Track>) -> Option<Self> {
        let live = devices.iter().find(|d| d.busid == slot.1);
        let Some(t) = track.filter(|t| !t.id.is_empty()) else {
            return live.map(|d| Self::seen(d, devices));
        };
        // A control snapshot may be missing, lag USB, or already show a replacement.
        let mut key = t.key();
        if let Some(d) = live.filter(|d| d.id == t.id && d.serial.is_some()) {
            let serial = unique_serial(d, devices);
            if t.serial.is_none() || serial.is_none() {
                key.serial = serial;
            }
        }
        Some(key)
    }

    pub fn instance(&self, slot: &Slot) -> Returned {
        let at = match &self.serial {
            Some(s) => Instance::Serial(s.clone()),
            None => Instance::Port(slot.1.clone()),
        };
        (slot.0.clone(), self.model.clone(), at)
    }

    pub fn matches(&self, slot: &Slot, rule: &AutoRule) -> bool {
        rule.matches_one(&slot.0, &self.model, &slot.1, self.serial.as_deref())
    }

    /// Keep the union of existing rules. The most permissive timing wins,
    /// then the serial rule breaks a tie. Never depend on file order.
    pub fn rule<'a>(&self, slot: &Slot, rules: &'a [AutoRule]) -> Option<&'a AutoRule> {
        rules.iter().filter(|a| self.matches(slot, a)).max_by_key(|a| {
            let priority = match a.mode {
                state::Mode::Always => 2,
                state::Mode::Auto => 1,
                state::Mode::Session => 0,
            };
            (priority, a.serial.is_some())
        })
    }

    pub fn active_rule<'a>(&self, slot: &Slot, rules: &'a [AutoRule], track: Option<&Track>) -> Option<&'a AutoRule> {
        self.rule(slot, rules).or_else(|| track?.origin.as_ref()?.rule(slot, rules))
    }
}

impl Track {
    pub fn key(&self) -> DeviceKey {
        DeviceKey { model: self.id.clone(), serial: self.serial.clone() }
    }

    /// Whether `key` is still the device this was noted for. A serial number decides when both
    /// have one.
    pub fn is(&self, key: &DeviceKey) -> bool {
        self.id == key.model && !matches!((&self.serial, &key.serial), (Some(was), Some(is)) if was != is)
    }

    /// What the device `key` was chosen as, when its driver has switched it to another mode since.
    pub fn origin_of(&self, key: &DeviceKey) -> Option<&DeviceKey> {
        self.origin.as_ref().filter(|_| self.is(key))
    }
}

pub(super) fn unique_serial(d: &proto::DeviceInfo, devices: &[proto::DeviceInfo]) -> Option<String> {
    let serial = crate::sysfs::real_serial(d.serial.as_deref()?)?;
    (!devices.iter().any(|other| other.busid != d.busid && other.id == d.id
        && other.serial.as_deref().is_some_and(|s| s.trim() == serial))).then_some(serial)
}
