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
        Action::ReconnectInterval { .. } => anyhow::bail!("Choose a paired Linux sender"),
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
        let bin = setup::service_binary(true).context("Sender is not installed")?;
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
    // The host ends when it restarts, so something else has to watch the new one start.
    #[cfg(target_os = "linux")]
    if !relay {
        stage(relay, "restarting");
        return hand_over(&bin, &file, target).inspect_err(|_| {
            let _ = fs::remove_dir_all(&dir);
        });
    }
    let result = (|| -> Result<()> {
        stage(relay, "installing");
        ensure!(
            setup::service_binary(relay).as_ref() == Some(&bin),
            "Service changed during download"
        );
        #[cfg(target_os = "linux")]
        {
            stage(relay, "restarting");
            replace_binary(&bin, &file, &["systemctl"], "plugover-relay", &relay_works)?;
        }
        #[cfg(windows)]
        {
            // The installed binary is locked until the scheduled tasks stop.
            let child = Command::new(&file)
                .args(["setup", if relay { "--sender" } else { "--receiver" }, "--yes"])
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

/// Has a unit of its own, which outlives this host, put `file` in place of `bin`.
#[cfg(target_os = "linux")]
fn hand_over(bin: &Path, file: &Path, target: &str) -> Result<()> {
    let out = Command::new("systemd-run")
        .args(["--user", "--collect", "--quiet", "--unit=plugover-host-update", "--description=Install a Plugover release", "--"])
        .arg(bin)
        .args(["update", "--host-job", target])
        .arg(file)
        .output()
        .context("Could not start the update")?;
    ensure!(out.status.success(), "Could not start the update: {}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

/// The unit's part. What went wrong is left for the host that runs again.
#[cfg(target_os = "linux")]
pub fn host_job(target: &str, file: &Path) -> Result<()> {
    let bin = std::env::current_exe()?;
    let works = || {
        setup::wait_for("the new version", || {
            crate::hostd::ask::<crate::api::Status>(&crate::endpoint(), &crate::hostd::Request::Status).is_ok_and(|s| s.version.split('+').next() == Some(target))
        })?;
        settled("plugover-host", &["--user"])
    };
    let result = replace_binary(&bin, file, &["systemctl", "--user"], "plugover-host", &works);
    if let Some(dir) = file.parent() {
        let _ = fs::remove_dir_all(dir);
    }
    if let Err(e) = &result {
        fs::write(failure_note(), format!("{e:#}"))?;
    }
    result
}

#[cfg(target_os = "linux")]
fn failure_note() -> PathBuf {
    crate::config_dir().join("update-failed")
}

/// Shows what the last update of this host failed with, once.
#[cfg(target_os = "linux")]
pub fn recall_failure() {
    if let Ok(why) = fs::read_to_string(failure_note()) {
        eprintln!("the last update failed: {why}");
        *JOB.lock().unwrap() = ("failed", Some(why));
        let _ = fs::remove_file(failure_note());
    }
}

#[cfg(target_os = "linux")]
fn relay_works() -> Result<()> {
    let port = state::load::<state::RelayState>(&crate::relay_state()).ok().and_then(|s| s.port).unwrap_or(crate::proto::DEFAULT_PORT);
    setup::wait_for("the new version", || setup::listens(port))?;
    settled("plugover-relay", &[])?;
    ensure!(setup::listens(port), "the new version stopped answering");
    Ok(())
}

/// A program that crashes a moment after it answered is started again and again.
#[cfg(target_os = "linux")]
fn settled(unit: &str, scope: &[&str]) -> Result<()> {
    thread::sleep(std::time::Duration::from_secs(5));
    let out = Command::new("systemctl").args(scope).args(["show", "-p", "NRestarts", "--value", unit]).output()?;
    let again = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().unwrap_or(0);
    ensure!(again == 0, "the new version crashes");
    Ok(())
}

/// Deletes what an update that was cut short left beside the binary. One that is going on still
/// needs its own, to go back to.
#[cfg(target_os = "linux")]
pub fn sweep(bin: &Path, older_than: u64) {
    use std::os::unix::fs::MetadataExt;
    let (Some(dir), Some(stem)) = (bin.parent(), bin.file_stem().and_then(|s| s.to_str())) else { return };
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let random = name.to_str().and_then(|n| n.strip_prefix(stem)?.strip_prefix('.')?.strip_suffix(".old"));
        let ours = random.is_some_and(|r| r.len() == 16 && r.bytes().all(|b| b.is_ascii_hexdigit()));
        if ours && entry.metadata().is_ok_and(|m| state::now().saturating_sub(m.ctime() as u64) >= older_than) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Puts the signed release in place once it is copied and synced on the same filesystem, and has
/// `unit` run it. When that does not work, the release from before comes back and runs again.
#[cfg(target_os = "linux")]
fn replace_binary(bin: &Path, file: &Path, systemctl: &[&str], unit: &str, works: &dyn Fn() -> Result<()>) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let restart = || -> Result<()> {
        // One that crashed too often would not be started again otherwise.
        let _ = Command::new(systemctl[0]).args(&systemctl[1..]).args(["reset-failed", unit]).status();
        ensure!(Command::new(systemctl[0]).args(&systemctl[1..]).args(["restart", unit]).status()?.success(), "Could not restart {unit}");
        Ok(())
    };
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
        if let Err(e) = restart().and_then(|()| works()) {
            fs::rename(&backup, bin).context("Failed to restore the previous release")?;
            restart().with_context(|| format!("{e:#}. Plugover {VERSION} is back in place, but does not start"))?;
            return Err(e.context(format!("Plugover {VERSION} runs again, because the update did not work")));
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
        // Stands in for systemctl, and notes what it was to start.
        let (systemctl, started) = (dir.join("systemctl"), dir.join("started"));
        fs::write(&systemctl, format!("#!/bin/sh\n[ $1 = restart ] || exit 0\n(cat {}; echo \" $2\") >> {}\n", bin.display(), started.display())).unwrap();
        fs::set_permissions(&systemctl, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let systemctl = [systemctl.to_str().unwrap()];
        let error = replace_binary(&bin, &file, &systemctl, "unit", &|| anyhow::bail!("it crashes")).unwrap_err();
        assert!(format!("{error:#}").ends_with("runs again, because the update did not work: it crashes"), "{error:#}");
        assert_eq!(fs::read_to_string(&bin).unwrap(), "running");
        replace_binary(&bin, &file, &systemctl, "unit", &|| Ok(())).unwrap();
        assert_eq!(fs::read_to_string(&bin).unwrap(), "replacement");
        assert_eq!(fs::read_to_string(&started).unwrap(), "replacement unit\nrunning unit\nreplacement unit\n");
        let left = dir.join("plugover.58629d00d169807c.old");
        fs::write(&left, "interrupted").unwrap();
        fs::write(dir.join("plugover.mine.old"), "someone's").unwrap();
        sweep(&bin, 3600);
        assert!(left.exists(), "an update may still be going on");
        sweep(&bin, 0);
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
