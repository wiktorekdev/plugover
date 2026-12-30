use super::{Ended, Output, Volume};
use crate::{automations::Power, setup::exec};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

/// Seconds since this computer started, with and without the time it slept.
pub fn uptime() -> (u64, u64) {
    let read = |clock| {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: fills `t`.
        unsafe { libc::clock_gettime(clock, &mut t) };
        t.tv_sec as u64
    };
    (read(libc::CLOCK_BOOTTIME), read(libc::CLOCK_MONOTONIC))
}

/// Today's number (0 is Monday) and the minute of the day, by this computer's clock.
pub fn today() -> (usize, u16) {
    let now = crate::state::now() as _;
    // SAFETY: fills `tm`, plain integers and a pointer nobody reads, from a valid time.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    ((tm.tm_wday as usize + 6) % 7, (tm.tm_hour * 60 + tm.tm_min) as u16)
}

/// True once after someone signed in, however often this daemon restarts.
pub fn just_signed_in() -> bool {
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else { return false };
    fs::OpenOptions::new().write(true).create_new(true).open(Path::new(&dir).join("plugover-signed-in")).is_ok()
}

/// Starts a script. What comes back waits for its end.
pub fn script(file: &Path, args: &[String]) -> Result<impl FnOnce() -> Result<Ended> + Send + use<>> {
    use std::os::unix::fs::PermissionsExt;
    let able = fs::metadata(file).with_context(|| format!("{} is not there", file.display()))?.permissions().mode() & 0o111 != 0;
    let mut cmd = if able { Command::new(file) } else { Command::new("sh") };
    if !able {
        cmd.arg(file);
    }
    if let Some(dir) = file.parent() {
        cmd.current_dir(dir);
    }
    let child = cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().with_context(|| format!("starting {}", file.display()))?;
    Ok(move || {
        let out = child.wait_with_output()?;
        let text = String::from_utf8_lossy(&out.stderr);
        let said = text.lines().rfind(|l| !l.trim().is_empty()).map_or_else(|| out.status.to_string(), |l| l.trim().into());
        Ok(Ended { good: out.status.success(), said })
    })
}

const SOUND: &str = "@DEFAULT_AUDIO_SINK@";

pub fn volume() -> Result<Volume> {
    // `Volume: 0.45 [MUTED]`
    let out = exec(Command::new("wpctl").args(["get-volume", SOUND])).context("Plugover changes the volume through PipeWire (wpctl)")?;
    let level = out.split_whitespace().nth(1).and_then(|w| w.parse().ok()).context("wpctl did not say how loud it is")?;
    Ok(Volume { level: Some(level), muted: out.contains("MUTED") })
}

pub fn set_volume(to: &Volume) -> Result<()> {
    if let Some(level) = to.level {
        exec(Command::new("wpctl").args(["set-volume", SOUND, &format!("{level:.2}")]))?;
    }
    exec(Command::new("wpctl").args(["set-mute", SOUND, if to.muted { "1" } else { "0" }])).map(drop)
}

/// What PipeWire knows, as its own tools print it.
fn pipewire() -> Result<Vec<serde_json::Value>> {
    let out = Command::new("pw-dump").stdin(Stdio::null()).stderr(Stdio::null()).output().context("Plugover chooses the speakers through PipeWire (pw-dump)")?;
    ensure!(out.status.success(), "PipeWire does not run");
    serde_json::from_slice(&out.stdout).context("reading what PipeWire says")
}

/// Each with the number PipeWire has for it now.
fn sinks(all: &[serde_json::Value]) -> Vec<(u64, Output)> {
    let settings = all.iter().filter(|o| o["props"]["metadata.name"] == "default").filter_map(|o| o["metadata"].as_array()).flatten();
    let now = settings.filter(|m| m["key"] == "default.audio.sink").find_map(|m| m["value"]["name"].as_str());
    let sink = |o: &serde_json::Value| {
        let p = &o["info"]["props"];
        let id = p["node.name"].as_str().filter(|_| p["media.class"] == "Audio/Sink")?;
        let name = p["node.description"].as_str().or(p["node.nick"].as_str()).unwrap_or(id);
        Some((o["id"].as_u64()?, Output { id: id.into(), name: name.into(), now: now == Some(id) }))
    };
    all.iter().filter_map(sink).collect()
}

pub fn outputs() -> Result<Vec<Output>> {
    Ok(sinks(&pipewire()?).into_iter().map(|(_, o)| o).collect())
}

pub fn set_output(id: &str) -> Result<()> {
    let (n, _) = sinks(&pipewire()?).into_iter().find(|(_, o)| o.id == id).context("These speakers are not connected any more")?;
    exec(Command::new("wpctl").args(["set-default", &n.to_string()])).map(drop)
}

pub fn power(to: Power) -> Result<()> {
    match to {
        Power::Sleep => exec(Command::new("systemctl").arg("suspend")).map(drop),
        Power::Off => exec(Command::new("systemctl").arg("poweroff")).map(drop),
        Power::Lock => {
            // SAFETY: takes nothing and cannot fail.
            let me = unsafe { libc::getuid() }.to_string();
            let session = exec(Command::new("loginctl").args(["show-user", &me, "-p", "Display", "--value"]))?;
            ensure!(!session.trim().is_empty(), "Nobody is signed in on this computer's screen");
            exec(Command::new("loginctl").args(["lock-session", session.trim()])).map(drop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speakers_are_read_from_what_pipewire_says() {
        let all: Vec<serde_json::Value> = serde_json::from_str(r#"[
            {"id": 38, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"}, "metadata": [
                {"subject": 0, "key": "default.configured.audio.sink", "value": {"name": "hdmi"}},
                {"subject": 0, "key": "default.audio.sink", "value": {"name": "bluez.1"}}]},
            {"id": 62, "info": {"props": {"media.class": "Audio/Sink", "node.name": "hdmi", "node.description": "Screen"}}},
            {"id": 70, "info": {"props": {"media.class": "Audio/Source", "node.name": "mic"}}},
            {"id": 151, "info": {"props": {"media.class": "Audio/Sink", "node.name": "bluez.1", "node.description": "Earbuds"}}},
            {"id": 9, "info": null}]"#).unwrap();
        let found: Vec<_> = sinks(&all).into_iter().map(|(n, o)| (n, o.id, o.name, o.now)).collect();
        assert_eq!(found, [(62, "hdmi".into(), "Screen".into(), false), (151, "bluez.1".into(), "Earbuds".into(), true)]);
    }
}
