//! What the window can do beyond devices. Never offered to the punktfunk plugin or a relay.
use crate::{proto, sunshine};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, process::Command, sync::Mutex};

static CHANGE: Mutex<()> = Mutex::new(());

pub fn run(
    op: &str,
    body: &Value,
    daemon: &std::sync::Arc<crate::hostd::Daemon>,
) -> Result<Value> {
    let exe = std::env::current_exe()?;
    match op {
        "diagnose" => {
            let out = Command::new(exe)
                .arg("doctor")
                .env("NO_COLOR", "1")
                .env("PLUGOVER_FIXES", "1")
                .output()?;
            Ok(
                json!({"ok":true,"healthy":out.status.success(),"report":format!("{}{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr))}),
            )
        }
        "manage" | "release" | "install" => {
            use crate::maintenance::{self, Action};
            let action = match op {
                "release" => Action::Check,
                "install" => Action::Install {
                    version: body["version"]
                        .as_str()
                        .context("Check for updates first")?
                        .into(),
                },
                _ => serde_json::from_value(body.clone())?,
            };
            if matches!(action, Action::Install { .. }) {
                ensure!(body["confirm"] == true, "Confirm the update first");
            }
            if op == "manage"
                && let Some(id) = body.get("relay")
            {
                let paired = daemon
                    .relay(id.as_str().context("Choose a sender")?)
                    .context("Sender no longer paired")?;
                return crate::host::request(&paired, &proto::RelayRequest::Manage { action })?
                    .details
                    .context("The sender did not say how it is");
            }
            let info = maintenance::run(action, false)?;
            if let Some(v) = info["latest"].as_str() {
                daemon.note_release(v);
            }
            Ok(info)
        }
        "pulse" => {
            ensure!(body["confirm"] == true, "Confirm the feedback test first");
            daemon.pulse(
                body["relay"].as_str().context("Choose a sender")?,
                body["busid"].as_str().context("Choose a device")?,
                serde_json::from_value(body["node"].clone())?,
                serde_json::from_value(body["level"].clone())?,
            )?;
            Ok(json!({"ok":true}))
        }
        "integrations" => {
            let mut apps = Vec::new();
            for host in sunshine::find() {
                let conf = fs::read_to_string(&host.config);
                apps.push(json!({"id":host.name,"title":host.title(),"flatpak":host.flatpak,
                    "enabled":conf.as_ref().is_ok_and(|c| sunshine::hooked(c)) && !daemon.ignores(&host.name), "editable":conf.is_ok()}));
            }
            for app in crate::follow::find().iter().filter(|a| !a.hooked()) {
                apps.push(
                    json!({"id":app.source(),"title":app.title(),"enabled":!daemon.ignores(app.source()),"automatic":true}),
                );
            }
            Ok(
                json!({"ok":true,"apps":apps,"punktfunk":daemon.heard_recently("punktfunk"),"punktfunk_on":!daemon.ignores("punktfunk")}),
            )
        }
        "autostart" => {
            if let Some(on) = body["on"].as_bool() {
                crate::setup::set_autostart(on)?;
            }
            Ok(json!({"ok":true,"on":crate::setup::autostart()}))
        }
        "update-checks" => {
            if let Some(on) = body["on"].as_bool() {
                daemon.set_update_checks(on)?;
            }
            Ok(json!({"ok":true,"on":daemon.update_checks()}))
        }
        "reconnect" => {
            if let Some(on) = body["on"].as_bool() {
                daemon.set_reconnects(on)?;
            }
            Ok(json!({"ok":true,"on":daemon.reconnects()}))
        }
        "alerts" => {
            if !body["set"].is_null() {
                let set: crate::state::Alerts = serde_json::from_value(body["set"].clone())?;
                ensure!((1..=99).contains(&set.battery_at), "Choose a battery level from 1 to 99 percent");
                daemon.set_alerts(set)?;
            }
            Ok(json!({"ok":true,"set":daemon.alerts(),"chosen":daemon.chosen_alerts().is_some()}))
        }
        "settings" => {
            if !body["set"].is_null() {
                let set: crate::state::Portable = serde_json::from_value(body["set"].clone())?;
                ensure!(set.alerts.as_ref().is_none_or(|a| (1..=99).contains(&a.battery_at)), "Choose a battery level from 1 to 99 percent");
                daemon.set_settings(set)?;
            }
            Ok(json!({"ok":true,"set":daemon.settings()}))
        }
        // Asked by a window older than this daemon, which closes once another is on its way.
        "window" => {
            crate::setup::open_window()?;
            Ok(json!({"ok":true}))
        }
        "integration" => {
            let _guard = CHANGE
                .try_lock()
                .ok()
                .context("Another change is in progress")?;
            let enable = body["enable"]
                .as_bool()
                .context("Choose whether to enable the integration")?;
            // Turned off, an app is not listened to. Only Sunshine and its forks need anything to
            // be turned on: commands in their configuration.
            let source = body["id"].as_str().unwrap_or_default();
            if !enable
                || source == "punktfunk"
                || crate::follow::find()
                    .iter()
                    .any(|a| !a.hooked() && a.source() == source)
            {
                daemon.set_ignored(source, !enable)?;
                return Ok(json!({"ok":true}));
            }
            let host = sunshine::find()
                .into_iter()
                .find(|h| body["id"] == h.name && body["flatpak"] == h.flatpak)
                .context("Streaming app no longer found")?;
            Ok(json!({"ok":true,"restart":daemon.follow_hook(&host, &exe)?}))
        }
        _ => anyhow::bail!("unknown action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_software_requires_a_target_and_confirmation() {
        let dir = std::env::temp_dir().join(format!("plugover-confirm-{}", std::process::id()));
        let d = crate::hostd::Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
        let body = json!({"action":"install","version":"0.12.1"});
        assert!(
            run("manage", &body, &d)
                .unwrap_err()
                .to_string()
                .contains("Confirm")
        );
        assert!(run("install", &json!({"confirm":true}), &d).is_err());
        assert!(run("manage", &json!({"action":"info","relay":"other"}), &d).is_err());
    }
}
