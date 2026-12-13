//! Operations of the standalone page. Never forwarded to the plugin or a remote host.
use crate::{cli, proto, relay, setup, state, sunshine};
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
        "release" => {
            let latest = setup::latest_release()?;
            Ok(
                json!({"ok":true,"latest":latest,"available":setup::newer(&latest,proto::VERSION),"packaged":setup::packaged_install()}),
            )
        }
        "install" => {
            let _guard = CHANGE
                .try_lock()
                .ok()
                .context("Another change is in progress")?;
            ensure!(
                !setup::packaged_install(),
                "Update Plugover through your package manager"
            );
            ensure!(body["confirm"] == true, "Confirm the update first");
            // Outside the host service's cgroup so restarting it does not kill its updater.
            #[cfg(target_os = "linux")]
            let mut command = if relay_only {
                Command::new(exe)
            } else {
                let mut c = Command::new("systemd-run");
                c.args(["--user", "--collect", "--wait", "--pipe"]).arg(exe);
                c
            };
            #[cfg(windows)]
            let mut command = Command::new(exe);
            let out = command
                .args(["update", "--yes"])
                .env("NO_COLOR", "1")
                .output()?;
            ensure!(
                out.status.success(),
                "Update failed. {} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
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
            Ok(json!({"ok":true,"apps":apps}))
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
            Ok(
                json!({"ok":true,"name":state::hostname(),"version":proto::VERSION,"devices":cli::local_views(&[])?,
                "hosts":hosts,"share":st.share,"port":st.port.unwrap_or(proto::DEFAULT_PORT)}),
            )
        }
        "code" => Ok(json!({"ok":true,"code":relay::open_pairing(path,false)?})),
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
            let share = share
                .map(|v| {
                    v.iter()
                        .map(|s| state::device_id(s))
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?;
            state::update(path, |st: &mut state::RelayState| {
                ensure!(
                    body.get("previous") == Some(&json!(st.share)),
                    "Sharing changed. Refresh the list and try again."
                );
                st.share = share;
                Ok(())
            })?;
            Ok(json!({"ok":true}))
        }
        _ => anyhow::bail!("unknown action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
