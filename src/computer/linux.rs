use super::Ended;
use anyhow::{Context, Result};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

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
