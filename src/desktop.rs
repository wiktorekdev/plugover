//! Operations of the standalone page. Never forwarded to the plugin or a remote host.
use crate::{proto, sunshine};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, process::Command, sync::Mutex};

static CHANGE: Mutex<()> = Mutex::new(());

pub fn local(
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
                .output()?;
            Ok(
                json!({"ok":true,"healthy":out.status.success(),"report":format!("{}{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr))}),
            )
        }
        "manage" | "release" | "install" => {
            use crate::maintenance::{Action, run};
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
            if matches!(action, Action::Install { .. } | Action::Rollback { .. }) {
                ensure!(body["confirm"] == true, "Confirm the update first");
            }
            if op == "manage"
                && let Some(id) = body.get("relay")
            {
                let paired = daemon
                    .relay(id.as_str().context("Choose a relay")?)
                    .context("Relay no longer paired")?;
                return crate::host::request(&paired, &proto::RelayRequest::Manage { action })?
                    .details
                    .context("Update the relay to enable management");
            }
            let info = run(action, false)?;
            if let Some(v) = info["latest"].as_str() {
                daemon.note_release(v);
            }
            Ok(info)
        }
        #[cfg(target_os = "linux")]
        "pulse" => {
            ensure!(body["confirm"] == true, "Confirm the feedback test first");
            daemon.pulse(
                body["relay"].as_str().context("Choose a relay")?,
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
                    "enabled":conf.as_ref().is_ok_and(|c| sunshine::hooked(c)), "editable":conf.is_ok()}));
            }
            for app in crate::follow::find().iter().filter(|a| !a.hooked()) {
                apps.push(
                    json!({"id":app.source(),"title":app.title(),"enabled":true,"automatic":true}),
                );
            }
            Ok(
                json!({"ok":true,"apps":apps,"punktfunk":daemon.heard_recently("punktfunk")}),
            )
        }
        "integration" => {
            let _guard = CHANGE
                .try_lock()
                .ok()
                .context("Another change is in progress")?;
            let host = sunshine::find()
                .into_iter()
                .find(|h| body["id"] == h.name && body["flatpak"] == h.flatpak)
                .context("Streaming app no longer found")?;
            let enable = body["enable"]
                .as_bool()
                .context("Choose whether to enable the integration")?;
            daemon.configure_hook(&host, &exe, enable)?;
            Ok(json!({"ok":true}))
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
        for action in ["install", "rollback"] {
            let body = json!({"action":action,"version":"0.12.1"});
            assert!(
                local("manage", &body, &d)
                    .unwrap_err()
                    .to_string()
                    .contains("Confirm")
            );
        }
        assert!(local("install", &json!({"confirm":true}), &d).is_err());
        assert!(local("manage", &json!({"action":"info","relay":"other"}), &d).is_err());
    }
}
