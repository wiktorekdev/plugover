//! New versions of the app, from the same releases as every other Plugover and checked the same way.
//! Android then checks that it is signed like the one installed, and asks the user.

use super::{Ask, ask, place};
use crate::{proto::{Action, VERSION}, release};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Mutex};

/// What Android's installer said last.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Installing {
    /// Its question is on the screen.
    Asking,
    Cancelled,
    Failed { why: String },
}

static INSTALLING: Mutex<Option<Installing>> = Mutex::new(None);

pub fn installing(how: Installing) {
    *INSTALLING.lock().unwrap() = Some(how);
}

pub fn installer_said() -> Option<Installing> {
    INSTALLING.lock().unwrap().clone()
}

fn folder() -> Result<PathBuf> {
    Ok(place()?.dir.join("update"))
}

/// Removes what an update left. The app that installed it is replaced while it does.
pub fn tidy() {
    if let Ok(dir) = folder() {
        let _ = fs::remove_dir_all(dir);
    }
}

/// The newest release, when it is newer than this app.
pub fn look() -> Result<Option<String>> {
    let latest = release::version_in(&ask(Ask::Fetch { url: release::RELEASES, file: None })?)?;
    Ok(release::newer(&latest, VERSION).then_some(latest))
}

/// What a receiver may ask about the app here. Android installs nothing without someone at this
/// device, so a receiver cannot have it updated.
pub fn manage(action: Action) -> Result<Value> {
    let mut info = json!({"ok": true, "current": VERSION, "platform": "android", "arch": std::env::consts::ARCH, "packaged": false, "installable": false, "stage": "idle"});
    match action {
        Action::Info => {}
        Action::Check => {
            let newer = look()?;
            info["available"] = newer.is_some().into();
            info["latest"] = newer.unwrap_or_else(|| VERSION.into()).into();
        }
        Action::Install { .. } => bail!("Update Plugover in the app on that device"),
        Action::ReconnectInterval { .. } => bail!("Android looks after its Bluetooth devices itself"),
    }
    Ok(info)
}

/// Downloads and checks a release, then has Android ask about it.
pub fn install(version: &str) -> Result<()> {
    ensure!(release::version(version), "Unexpected release version");
    *INSTALLING.lock().unwrap() = None;
    tidy();
    let dir = folder()?;
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let name = "plugover-android.apk";
    let get = |name: &str| -> Result<PathBuf> {
        let file = dir.join(name);
        ask(Ask::Fetch { url: &format!("{}/v{version}/{name}", release::DOWNLOADS), file: Some(&file) }).with_context(|| format!("downloading {name}"))?;
        Ok(file)
    };
    let checked = (|| {
        // The small ones first, so a release without a good signature costs no download.
        let sums = fs::read(get("SHA256SUMS")?)?;
        release::check_signature(&sums, &fs::read(get("SHA256SUMS.sig")?)?)?;
        let want = release::sum_of(name, std::str::from_utf8(&sums)?)?;
        let file = get(name)?;
        release::check_sha256(&file, &want)?;
        ask(Ask::Install { file: &file })
    })();
    if checked.is_err() {
        tidy();
    }
    checked.map(drop)
}
