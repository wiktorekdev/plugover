//! Times as this computer's clock shows them.

use crate::state;

/// Year, month, day, hour, minute, second on this computer's clock.
fn local(at: u64) -> [i32; 6] {
    // SAFETY: both fill `tm`, plain integers (and a pointer nobody reads), from a valid time.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let at = at as libc::time_t;
        #[cfg(unix)]
        libc::localtime_r(&at, &mut tm);
        #[cfg(windows)]
        libc::localtime_s(&mut tm, &at);
        [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec]
    }
}

pub fn clock(at: u64) -> String {
    let [_, _, _, h, m, s] = local(at);
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn day(at: u64) -> String {
    let [y, m, d, ..] = local(at);
    let is = |at: u64| local(at)[..3] == [y, m, d];
    let now = state::now();
    if is(now) { "Today".into() } else if is(now.saturating_sub(86_400)) { "Yesterday".into() } else { format!("{y}-{m:02}-{d:02}") }
}
