//! Operations of the standalone page. Never forwarded to the plugin or a remote host.
use crate::{cli, proto, relay, state, sunshine};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, sync::Mutex};

static CHANGE: Mutex<()> = Mutex::new(());

pub fn local(
    op: &str,
    body: &Value,
    daemon: Option<&std::sync::Arc<crate::hostd::Daemon>>,
) -> Result<Value> {
    let relay_only = daemon.is_none();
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
                    .context("Open the host page")?
                    .relay(id.as_str().context("Choose a relay")?)
                    .context("Relay no longer paired")?;
                return crate::host::request(&paired, &proto::RelayRequest::Manage { action })?
                    .details
                    .context("Update the relay to enable management");
            }
            let info = run(action, relay_only)?;
            if let (Some(host), Some(v)) = (daemon, info["latest"].as_str()) {
                host.note_release(v);
            }
            Ok(info)
        }
        #[cfg(target_os = "linux")]
        "pulse" => {
            ensure!(body["confirm"] == true, "Confirm the feedback test first");
            daemon.context("Open the host page")?.pulse(
                body["relay"].as_str().context("Choose a relay")?,
                body["busid"].as_str().context("Choose a device")?,
                serde_json::from_value(body["node"].clone())?,
                serde_json::from_value(body["level"].clone())?,
            )?;
            Ok(json!({"ok":true}))
        }
        "integrations" if !relay_only => {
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
                json!({"ok":true,"apps":apps,"punktfunk":daemon.is_some_and(|host| host.heard_recently("punktfunk"))}),
            )
        }
        "integration" if !relay_only => {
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
            daemon
                .context("Only a host can edit integrations")?
                .configure_hook(&host, &exe, enable)?;
            Ok(json!({"ok":true}))
        }
        _ if relay_only => relay_action(&crate::relay_state(), op, body),
        _ => anyhow::bail!("unknown action"),
    }
}

fn relay_action(path: &Path, op: &str, body: &Value) -> Result<Value> {
    ensure!(path.is_file(), "Set up the relay on this computer first");
    match op {
        "local_relay" => {
            let st: state::RelayState = state::load(path)?;
            let hosts: Vec<_> = st
                .hosts
                .iter()
                .map(|h| json!({"id":h.id,"name":h.name}))
                .collect();
            let window = state::load::<state::PairingWindow>(&state::PairingWindow::path(path))?;
            Ok(json!({
                "ok":true, "name":state::hostname(), "version":proto::VERSION, "devices":cli::panel_devices()?,
                "hosts":hosts, "share":st.share, "port":st.port.unwrap_or(proto::DEFAULT_PORT),
                "live":relay::panel::read(path), "pairing_expires":window.is_open().then_some(window.expires)
            }))
        }
        "code" => {
            let code = relay::open_pairing(path, false)?;
            let window = state::load::<state::PairingWindow>(&state::PairingWindow::path(path))?;
            ensure!(
                window.is_open() && code == window.code,
                "Generate a new code"
            );
            Ok(json!({"ok":true,"code":code,"expires":window.expires}))
        }
        "unpair_host" => {
            let id = body["id"].as_str().context("Choose a paired host")?;
            state::update(path, |st: &mut state::RelayState| {
                ensure!(st.hosts.iter().any(|h| h.id == id), "Host no longer paired");
                st.hosts.retain(|h| h.id != id);
                Ok(())
            })?;
            Ok(json!({"ok":true}))
        }
        "sharing" => {
            let share: Option<Vec<String>> = serde_json::from_value(
                body.get("share")
                    .context("Choose which models to share")?
                    .clone(),
            )?;
            let previous: Option<Vec<String>> = serde_json::from_value(
                body.get("previous")
                    .context("Refresh the list and try again")?
                    .clone(),
            )?;
            relay::set_sharing(path, None, previous.into(), share.into())?;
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
        for action in ["install", "rollback"] {
            let body = json!({"action":action,"version":"0.12.1"});
            assert!(
                local("manage", &body, None)
                    .unwrap_err()
                    .to_string()
                    .contains("Confirm")
            );
        }
        assert!(local("install", &json!({"confirm":true}), None).is_err());
        assert!(local("manage", &json!({"action":"info","relay":"other"}), None).is_err());
    }

    #[test]
    fn relay_edits_require_the_current_share_list_and_exact_host_id() {
        let dir = std::env::temp_dir().join(format!("plugover-relay-page-{}", std::process::id()));
        let path = dir.join("relay.toml");
        let mut st = state::RelayState::default();
        st.hosts.push(state::PairedHost {
            id: "abc".into(),
            name: "pc".into(),
            key: "test".into(),
        });
        state::save(&path, &st).unwrap();
        let change = json!({"previous":null,"share":["054c:0ce6"]});
        relay_action(&path, "sharing", &change).unwrap();
        assert!(relay_action(&path, "sharing", &change).is_err());
        assert!(relay_action(&path, "unpair_host", &json!({"id":"pc"})).is_err());
        relay_action(&path, "unpair_host", &json!({"id":"abc"})).unwrap();
        let saved = state::load::<state::RelayState>(&path).unwrap();
        assert!(saved.hosts.is_empty());
        assert_eq!(saved.share.unwrap(), ["054c:0ce6"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
