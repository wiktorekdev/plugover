//! A paired host can ask for a release, never supply a download URL or an executable.
#[cfg(target_os = "linux")]
use crate::state;
use crate::{proto::VERSION, setup};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::Mutex,
    thread,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Info,
    ReconnectInterval { seconds: u64 },
    Check,
    Install { version: String },
}
static JOB: Mutex<(&str, Option<String>)> = Mutex::new(("idle", None));
pub fn version(value: &str) -> bool {
    value.split('.').count() == 3
        && value.split('.').all(|p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok()
        })
}
pub fn run(action: Action, relay: bool) -> Result<Value> {
    let bin = setup::service_binary(relay);
    let mut result = json!({"ok":true,"current":VERSION,"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,"packaged":setup::packaged_install(),"installable":bin.is_some()});
    match action {
        Action::Info => (),
        Action::ReconnectInterval { .. } => anyhow::bail!("Choose a paired Linux relay"),
        Action::Check => {
            let latest = setup::latest_release()?;
            ensure!(version(&latest), "Unexpected release version");
            result["available"] = setup::newer(&latest, VERSION).into();
            result["latest"] = latest.into();
        }
        Action::Install { version: expected } => {
            let path = bin.context("Use the installed service to update Plugover")?;
            ensure!(version(&expected), "Check the release again");
            ensure!(
                setup::newer(&expected, VERSION),
                "This release is already installed"
            );
            #[cfg(target_os = "linux")]
            if relay {
                enqueue(&expected)?;
                result["stage"] = "checking".into();
                return Ok(result);
            }
            {
                let mut job = JOB.lock().unwrap();
                ensure!(
                    matches!(job.0, "idle" | "failed"),
                    "An update is in progress"
                );
                *job = ("checking", None);
            }
            thread::spawn(move || {
                if let Err(e) = apply(path, relay, &expected) {
                    *JOB.lock().unwrap() = ("failed", Some(format!("{e:#}")));
                }
            });
        }
    }
    #[cfg(target_os = "linux")]
    if relay {
        let job = state::load::<RelayJob>(Path::new(PLAN))?;
        let active = job.from == VERSION && job.fresh();
        result["stage"] = if active { job.stage.as_str() } else { "idle" }.into();
        if active {
            result["failure"] = job.error.into();
        }
        return Ok(result);
    }
    let job = JOB.lock().unwrap();
    result["stage"] = job.0.into();
    result["failure"] = json!(job.1);
    Ok(result)
}
#[cfg(target_os = "linux")]
const PLAN: &str = "/var/lib/plugover/relay-update.toml";

#[cfg(target_os = "linux")]
#[derive(Default, Serialize, Deserialize)]
struct RelayJob {
    from: String,
    target: String,
    created: u64,
    stage: String,
    error: Option<String>,
}
#[cfg(target_os = "linux")]
impl RelayJob {
    fn fresh(&self) -> bool {
        state::now().saturating_sub(self.created) < 900
    }
}

#[cfg(target_os = "linux")]
fn enqueue(target: &str) -> Result<()> {
    state::update(Path::new(PLAN), |job: &mut RelayJob| {
        ensure!(
            !job.fresh()
                || job.from != VERSION
                || matches!(job.stage.as_str(), "failed" | "reopen"),
            "An update is in progress"
        );
        *job = RelayJob {
            from: VERSION.into(),
            target: target.into(),
            created: state::now(),
            stage: "checking".into(),
            error: None,
        };
        Ok(())
    })?;
    if !Command::new("systemctl")
        .args(["--no-block", "start", "plugover-relay-update.service"])
        .status()
        .is_ok_and(|s| s.success())
    {
        record("failed", Some("Could not start the update service".into()))?;
        anyhow::bail!("Could not start the update service")
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn record(stage: &str, error: Option<String>) -> Result<()> {
    state::update(Path::new(PLAN), |j: &mut RelayJob| {
        j.stage = stage.into();
        j.error = error;
        Ok(())
    })
}

#[cfg(target_os = "linux")]
pub fn relay_job() -> Result<()> {
    let job = state::load::<RelayJob>(Path::new(PLAN))?;
    ensure!(
        job.stage == "checking" && job.from == VERSION && job.fresh(),
        "No pending release"
    );
    let result = (|| -> Result<()> {
        let bin = setup::service_binary(true).context("Relay is not installed")?;
        ensure!(version(&job.target), "Invalid release");
        ensure!(
            setup::newer(&job.target, VERSION),
            "Release already installed"
        );
        apply(bin, true, &job.target)
    })();
    match &result {
        Ok(()) => record("reopen", None)?,
        Err(e) => record("failed", Some(format!("{e:#}")))?,
    }
    result
}

fn stage(relay: bool, s: &'static str) {
    if cfg!(target_os = "linux") && relay {
        #[cfg(target_os = "linux")]
        let _ = record(s, None);
        return;
    }
    *JOB.lock().unwrap() = (s, None);
}
fn apply(bin: PathBuf, relay: bool, target: &str) -> Result<()> {
    ensure!(
        setup::latest_release()? == target,
        "The release changed. Check for updates again."
    );
    stage(relay, "downloading");
    let (dir, file) = setup::verified_download(target, || stage(relay, "verifying"))?;
    let result = (|| -> Result<()> {
        stage(relay, "installing");
        ensure!(
            setup::service_binary(relay).as_ref() == Some(&bin),
            "Service changed during download"
        );
        #[cfg(target_os = "linux")]
        replace_binary(&bin, &file, || {
            stage(relay, "restarting");
            // Restarting the host ends this process, so nothing after it is sure to run.
            let _ = fs::remove_dir_all(&dir);
            let mut c = Command::new("systemctl");
            if !relay {
                c.arg("--user");
            }
            let unit = if relay {
                "plugover-relay"
            } else {
                "plugover-host"
            };
            ensure!(
                c.args(["--no-block", "restart", unit]).status()?.success(),
                "Could not restart {unit}"
            );
            Ok(())
        })?;
        #[cfg(windows)]
        {
            // The installed binary is locked until the scheduled tasks stop.
            let child = Command::new(&file)
                .args(["setup", if relay { "--relay" } else { "--host" }, "--yes"])
                .spawn()?;
            stage(relay, "restarting");
            ensure!(
                child.wait_with_output()?.status.success(),
                "Installer failed"
            );
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(dir);
    result
}

/// The host's own update ends with a restart that can kill it before it deletes the old binary.
#[cfg(target_os = "linux")]
pub fn sweep(bin: &Path) {
    let (Some(dir), Some(stem)) = (bin.parent(), bin.file_stem().and_then(|s| s.to_str())) else { return };
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let random = name.to_str().and_then(|n| n.strip_prefix(stem)?.strip_prefix('.')?.strip_suffix(".old"));
        if random.is_some_and(|r| r.len() == 16 && r.bytes().all(|b| b.is_ascii_hexdigit())) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Keep the current executable in place until the signed replacement has been
/// copied and synced on the same filesystem. Restore it if restart is refused.
#[cfg(target_os = "linux")]
fn replace_binary(
    bin: &Path,
    file: &Path,
    restart: impl FnOnce() -> Result<()>,
) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let name = hex::encode(crate::auth::random::<8>());
    let next = bin.with_extension(format!("{name}.new"));
    let backup = bin.with_extension(format!("{name}.old"));
    let result = (|| -> Result<()> {
        let mut out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o755)
            .open(&next)?;
        std::io::copy(&mut fs::File::open(file)?, &mut out)?;
        out.sync_all()?;
        drop(out);
        fs::hard_link(bin, &backup)?;
        if let Err(error) = fs::rename(&next, bin) {
            let _ = fs::remove_file(&backup);
            return Err(error.into());
        }
        if let Err(e) = restart() {
            fs::rename(&backup, bin).context("Failed to restore the previous release")?;
            return Err(e.context("Restored the original release"));
        }
        let _ = fs::remove_file(&backup);
        Ok(())
    })();
    let _ = fs::remove_file(next);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "downloads the latest official binary without installing or running it"]
    fn check_signed_download() {
        let v = setup::latest_release().unwrap();
        let (dir, file) = setup::verified_download(&v, || {}).unwrap();
        assert!(file.is_file());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn restart_failure_restores_the_binary() {
        let dir = std::env::temp_dir().join(hex::encode(crate::auth::random::<10>()));
        fs::create_dir(&dir).unwrap();
        let bin = dir.join("plugover");
        let file = dir.join("download");
        fs::write(&bin, "running").unwrap();
        fs::write(&file, "replacement").unwrap();
        assert!(
            replace_binary(&bin, &file, || anyhow::bail!(
                "service unavailable"
            ))
            .is_err()
        );
        assert_eq!(fs::read_to_string(&bin).unwrap(), "running");
        replace_binary(&bin, &file, || Ok(())).unwrap();
        assert_eq!(fs::read_to_string(&bin).unwrap(), "replacement");
        let left = dir.join("plugover.58629d00d169807c.old");
        fs::write(&left, "interrupted").unwrap();
        fs::write(dir.join("plugover.mine.old"), "someone's").unwrap();
        sweep(&bin);
        assert!(!left.exists() && bin.exists());
        assert!(dir.join("plugover.mine.old").exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn stable_tags_only() {
        for bad in ["", "1.2", "1.2.", "1.2.3-rc", "1.2.3/other", "1.+2.3"] {
            assert!(!version(bad));
        }
        assert!(version("0.12.1"));
    }
}
