//! The settings of a receiver in one file, to keep or to take to another computer. Pairings are not
//! in it: their keys would let whoever has the file use the devices.

use crate::{
    automations::Automation,
    hostd::{self, Request},
    proto::VERSION,
    state::{self, Portable},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    /// The version that wrote it, which also says what this file is.
    plugover: String,
    #[serde(default)]
    receiver: Portable,
    /// As the window keeps them.
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    window: toml::Table,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    automation: Vec<Automation>,
}

fn window_file() -> PathBuf {
    crate::config_dir().join("window.toml")
}

#[derive(Deserialize)]
struct Set {
    set: Portable,
}

#[derive(Deserialize)]
struct Automations {
    automations: Vec<Automation>,
}

/// The settings here, as such a file.
pub fn write(socket: &Path) -> Result<String> {
    let receiver = hostd::ask::<Set>(socket, &Request::App { action: "settings".into(), body: json!({}) })?.set;
    let automation = hostd::ask::<Automations>(socket, &Request::Automations { set: None })?.automations;
    let backup = Backup { plugover: VERSION.into(), receiver, window: state::load(&window_file())?, automation };
    Ok(format!("# Settings of Plugover, without the pairings. plugover settings import reads them.\n\n{}", toml::to_string_pretty(&backup)?))
}

pub fn read(text: &str) -> Result<Backup> {
    let whole: toml::Table = toml::from_str(text).context("this is not a file with settings of Plugover")?;
    anyhow::ensure!(whole.contains_key("plugover"), "this is not a file with settings of Plugover");
    let backup: Backup = toml::from_str(text).context("reading the settings")?;
    crate::automations::check(&backup.automation)?;
    Ok(backup)
}

/// Has the settings here be those. Pairings stay.
pub fn put(socket: &Path, backup: &Backup) -> Result<()> {
    hostd::call(socket, &Request::App { action: "settings".into(), body: json!({ "set": backup.receiver }) })?;
    hostd::call(socket, &Request::Automations { set: Some(backup.automation.clone()) })?;
    if !backup.window.is_empty() {
        state::save(&window_file(), &backup.window)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::HostConfig;

    #[test]
    fn what_was_kept_comes_back_without_the_keys() {
        let here: HostConfig = toml::from_str(
            r#"
            desktop = ["046d:c52b"]
            no_update_checks = true
            no_reconnect = true
            sources = ["sunshine"]
            [[relay]]
            id = "r1"
            name = "rig"
            address = "192.168.1.5:7275"
            host_id = "aa"
            key = "secret"
            [[auto]]
            relay = "r1"
            device = "046d:c24f"
            mode = "always"
            [[device_name]]
            relay = "r1"
            device = "054c:0ce6"
            port = "1-2"
            name = "Player 1"
            [alerts]
            battery_at = 20
            "#,
        )
        .unwrap();
        let automation: Vec<Automation> = serde_json::from_value(json!([{"id":1,"on":true,"when":{"is":"streaming"},"steps":[{"do":"if","when":{"is":"time","from":60,"to":120,"days":[true,true,true,true,true,true,true]},"then":[{"do":"wait","seconds":30}]}]}])).unwrap();
        let window = toml::from_str("theme = \"dark\"").unwrap();
        let text = toml::to_string_pretty(&Backup { plugover: VERSION.into(), receiver: Portable::of(&here), window, automation: automation.clone() }).unwrap();
        assert!(!text.contains("secret") && !text.contains("192.168"), "{text}");
        let back = read(&text).unwrap();
        assert_eq!((back.automation, back.window["theme"].as_str()), (automation, Some("dark")));
        let mut there = HostConfig { relay: here.relay.clone(), ..Default::default() };
        back.receiver.put_into(&mut there);
        assert_eq!((&there.auto, &there.device_name, &there.desktop, there.no_update_checks, there.no_reconnect, &there.alerts), (&here.auto, &here.device_name, &here.desktop, true, true, &here.alerts));
        assert_eq!(there.relay.len(), 1);
        for bad in ["theme = \"dark\"", "nonsense", "[[relay]]\nid = \"r1\""] {
            assert!(format!("{:#}", read(bad).unwrap_err()).contains("not a file with settings"));
        }
    }
}
