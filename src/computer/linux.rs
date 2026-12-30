use super::{Ended, Volume};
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
