//! Times as this computer's clock shows them.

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

/// The time today, or the day before that.
pub fn short(at: u64) -> String {
    let ([year, month, day, h, m, _], now) = (local(at), local(crate::state::now()));
    if [year, month, day] == now[..3] {
        return format!("{h:02}:{m:02}");
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day} {} {h:02}:{m:02}", MONTHS[(month - 1) as usize])
}
