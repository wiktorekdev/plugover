//! What the CLI prints: tables and messages for people, in color on a terminal.

use crate::{
    api::{DeviceState, DeviceStatus, Discovered, RelayStatus, Status},
    catalog, discovery, relay, state, sysfs,
};
use crate::term::{ACCENT, BAD, BOLD, DIM, GOOD, WARN, cell, cmd, paint, widest};
use anstream::{print, println};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::{IsTerminal, Write},
    time::Duration,
};

#[derive(Serialize)]
pub(crate) struct DeviceView {
    busid: String,
    id: String,
    driver: Option<String>,
    #[serde(flatten)]
    identity: catalog::Identity,
    #[serde(skip_serializing_if = "Option::is_none")]
    risk: Option<catalog::Risk>,
}

/// USB devices plugged into this machine.
fn local_devices() -> Result<Vec<sysfs::UsbDevice>> {
    #[cfg(windows)]
    return Ok(crate::usbipd::list()?.into_iter().map(|d| d.dev).collect());
    #[cfg(not(windows))]
    Ok(sysfs::list(crate::SYS.as_ref())?)
}

pub(crate) fn local_views(labels: &[state::Label]) -> Result<Vec<DeviceView>> {
    let ids = catalog::UsbIds::load();
    Ok(local_devices()?
        .iter()
        .map(|d| {
            let id = format!("{:04x}:{:04x}", d.vid, d.pid);
            let mut identity = catalog::identify(d, ids.as_ref());
            state::Label::apply(labels, &id, &mut identity);
            DeviceView { busid: d.busid.clone(), id, driver: d.driver.clone(), identity, risk: catalog::risk(d) }
        })
        .collect())
}

pub fn devices(json: bool, labels: &[state::Label]) -> Result<()> {
    let views = local_views(labels)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&views)?);
        return Ok(());
    }
    if views.is_empty() {
        println!("No USB devices plugged in.");
        return Ok(());
    }
    let w = |f: fn(&DeviceView) -> &str| widest(views.iter().map(f));
    let (wb, wk) = (w(|v| &v.busid), w(|v| v.identity.kind.label()).max("never shared".len()));
    println!("{}  {}  {}  {}", cell(DIM, "PORT", wb), cell(DIM, "ID", 9), cell(DIM, "KIND", wk), paint(DIM, "NAME"));
    for v in &views {
        let i = &v.identity;
        let (style, kind) = match &i.blocked {
            Some(_) => (DIM, "never shared"),
            None => (BOLD, i.kind.label()),
        };
        // "ASM1074 hub (USB hub)" says it twice.
        let why = i
            .blocked
            .as_deref()
            .filter(|b| !i.title.to_lowercase().contains(b.rsplit(' ').next().unwrap_or(b)))
            .map(|b| paint(DIM, format!(" ({b})")))
            .unwrap_or_default();
        println!("{}  {}  {}  {}{why}", cell(DIM, &v.busid, wb), cell(ACCENT, &v.id, 9), cell(DIM, kind, wk), paint(style, &i.title));
    }
    Ok(())
}

/// The vendor:product id of a device plugged in here, named by its id, its port or (part of) its
/// name, for `share`.
pub fn local_id(query: &str) -> Result<String> {
    let q = query.to_lowercase();
    let views = local_views(&[])?;
    let found: Vec<&DeviceView> = match views.iter().find(|v| v.id == q || v.busid == q) {
        Some(v) => vec![v],
        None => views.iter().filter(|v| v.identity.title.to_lowercase().contains(&q)).collect(),
    };
    match found.as_slice() {
        [v] => Ok(v.id.clone()),
        [] => bail!("nothing plugged in here is called {query:?}; `plugover status` lists what is"),
        many => {
            let list: Vec<String> = many.iter().map(|v| format!("{} ({})", v.identity.title, v.id)).collect();
            bail!("{query:?} fits {}; use its vendor:product id", list.join(", "))
        }
    }
}

/// Whether the model `id`, plugged in here, is one to share with care.
pub fn local_risk(id: &str) -> Option<catalog::Risk> {
    local_views(&[]).unwrap_or_default().into_iter().find(|v| v.id == id)?.risk
}

/// Keeps long USB product names from pushing the other columns off screen.
fn short(title: &str) -> String {
    const MAX: usize = 40;
    if title.chars().count() <= MAX { title.into() } else { format!("{}…", title.chars().take(MAX - 1).collect::<String>().trim_end()) }
}

/// From here on a battery shows as low (the same in the window).
const LOW_BATTERY: u8 = 15;

pub fn print_status(st: &Status) {
    let version = &st.version;
    println!(
        "{} {} {}",
        paint(BOLD, &st.host),
        paint(DIM, format!("· Plugover {version} ·")),
        match (st.session, st.sessions.is_empty()) {
            (true, false) => paint(GOOD, format!("● stream running ({})", st.sessions.join(", "))),
            (true, true) => paint(GOOD, "● stream running"),
            _ => paint(DIM, "○ no stream"),
        }
    );
    if let Some(v) = &st.update {
        println!("{} {}", paint(ACCENT.bold(), format!("Plugover {v} is out.")), paint(DIM, format!("Update with {} here and on the sender.", cmd("plugover update"))));
    }
    if st.relays.is_empty() {
        println!("\nNo sender paired yet. Run {} here, or open Plugover from the app menu.", cmd("plugover pair"));
    }
    for r in &st.relays {
        print_relay(r, &st.version);
    }
    let mut shareable = st.relays.iter().flat_map(|r| &r.devices).filter(|d| d.info.identity.blocked.is_none()).peekable();
    if shareable.peek().is_some() && !shareable.any(|d| d.auto) {
        println!("\n{} have a device connect by itself: {}", paint(DIM, "Tip:"), cmd("plugover auto <name> on"));
    }
}

fn print_relay(r: &RelayStatus, ours: &str) {
    let latency = r.latency.map(|l| paint(if l.good() { DIM } else { WARN }, format!("  {:.1} ms", l.average))).unwrap_or_default();
    println!(
        "\n{}  {}  {}{}{latency}{}",
        paint(BOLD, &r.name),
        if r.online { paint(GOOD, "● online") } else { paint(BAD, "● offline") },
        paint(DIM, &r.address),
        r.version.as_ref().map(|v| paint(DIM, format!("  v{v}"))).unwrap_or_default(),
        if r.online { paint(DIM, "  encrypted") } else { String::new() }
    );
    if let Some(l) = r.latency.filter(|l| !l.good()) {
        println!(
            "  {} the link is slow or uneven ({:.1} ms, varies by {:.1} ms); force feedback needs a steady one, so wire both machines if you can",
            paint(WARN, "!"),
            l.average,
            l.jitter
        );
    }
    if r.free_only {
        println!("  {} this computer can use devices when they are free", paint(DIM, "→"));
    }
    if !r.online {
        let why = r.error.as_deref().unwrap_or("no answer yet");
        println!("  {} {why}", paint(BAD, "✗"));
        if r.pairing_required {
            let code = cmd(if cfg!(windows) { "plugover code" } else { "sudo plugover code" });
            println!("    {} {code} on {} (on Android, Add receiver in the app), then {} here", paint(DIM, "→"), r.name, cmd("plugover pair"));
        } else if r.hung_up {
            println!("    {} {} on {}", paint(DIM, "→"), cmd("plugover update"), r.name);
        } else {
            println!("    {} run {} on {} to see why, or open Plugover there if it runs Android", paint(DIM, "→"), cmd("plugover doctor"), r.name);
        }
    } else if let Some(theirs) = r.version.as_deref().filter(|t| !ours.is_empty() && *t != ours) {
        if crate::setup::newer(theirs, ours) {
            println!("  {} {} runs Plugover {theirs}; update this computer too ({})", paint(WARN, "!"), r.name, cmd("plugover update"));
        } else {
            println!("  {} {} runs Plugover {theirs}; update it to {ours} too ({})", paint(WARN, "!"), r.name, cmd("plugover update"));
        }
    }
    let (shown, hidden): (Vec<&DeviceStatus>, Vec<&DeviceStatus>) = r.devices.iter().partition(|d| d.available_or_connected());
    let titles: Vec<String> = shown.iter().map(|d| short(&d.info.identity.title)).chain(r.missing.iter().map(|m| short(&m.title))).collect();
    let wt = widest(titles.iter().map(String::as_str));
    let wb = widest(shown.iter().map(|d| d.info.busid.as_str()).chain(r.missing.iter().filter_map(|m| m.port.as_deref())));
    for (d, title) in shown.iter().zip(&titles) {
        let (dot, state) = match d.state {
            DeviceState::Here => (paint(GOOD, "●"), paint(GOOD, "connected")),
            DeviceState::Elsewhere if d.info.reserved => (paint(WARN, "◐"), paint(WARN, format!("reserved for {}", d.info.lent_to.as_deref().unwrap_or("another receiver")))),
            DeviceState::Elsewhere => (paint(WARN, "◐"), paint(WARN, format!("in use by {}", d.info.lent_to.as_deref().unwrap_or("someone")))),
            DeviceState::Free => (paint(DIM, "○"), paint(DIM, "free")),
        };
        let auto = match (d.auto, d.always) {
            (false, _) => String::new(),
            (true, always) => paint(
                ACCENT,
                format!(
                    "  {}{}",
                    if always { "auto-connect always" } else { "auto-connect during streams" },
                    if d.auto_serial { ", this one only" } else if d.auto_port { ", this port only" } else { "" }
                ),
            ),
        };
        let drops = match d.history.drops {
            0 => String::new(),
            1 => paint(WARN, "  dropped out once"),
            n => paint(WARN, format!("  dropped out {n} times")),
        };
        let battery = match d.info.battery {
            None => String::new(),
            Some(b) => paint(
                if b.percent <= LOW_BATTERY && !b.charging { WARN } else { DIM },
                format!("  battery {}%{}", b.percent, if b.charging { ", charging" } else { "" }),
            ),
        };
        println!("  {dot} {}  {}  {}  {state}{battery}{auto}{drops}", cell(BOLD, title, wt), cell(DIM, &d.info.busid, wb), cell(ACCENT, &d.info.id, 9));
        if d.overlap {
            println!("    {} port and serial rules both apply", paint(WARN, "!"));
        }
        if let Some(model) = &d.auto_model {
            println!("    {} using the auto-connect rule for {model}", paint(DIM, "→"));
        }
        if let Some(why) = &d.info.identity.blocked {
            println!("    {} {why} after you disconnect", paint(WARN, "!"));
        }
        if let Some(why) = &d.error {
            println!("    {} could not connect: {why}", paint(BAD, "✗"));
        }
        if d.desktop && d.state == DeviceState::Here {
            println!("    {} its keyboard or mouse stays with this computer's desktop during streams", paint(DIM, "→"));
        }
        if let Some(screen) = &d.routed {
            println!("    {} its keyboard or mouse goes into the stream's own screen ({screen})", paint(DIM, "→"));
        }
        if let Some(why) = &d.route_error {
            println!("    {} the game's screen does not get its keyboard or mouse: {why}", paint(WARN, "!"));
        }
        if let Some(ff) = &d.no_force_feedback {
            println!("    {} no force feedback on this computer. {}", paint(WARN, "!"), ff.advice);
        }
    }
    for (m, title) in r.missing.iter().zip(&titles[shown.len()..]) {
        println!(
            "  {} {}  {}  {}  {}",
            paint(DIM, "◌"),
            cell(DIM, title, wt),
            cell(DIM, m.port.as_deref().unwrap_or_default(), wb),
            cell(ACCENT, &m.id, 9),
            paint(DIM, if m.ambiguous { "duplicate serial number, choose --port" } else if r.online { "not plugged in" } else { "waiting for the sender" })
        );
    }
    if r.online && shown.is_empty() && r.missing.is_empty() {
        println!("  {}", paint(DIM, "Nothing to share is plugged in."));
    }
    if r.online && !hidden.is_empty() {
        let mut reasons = BTreeMap::new();
        for reason in hidden.iter().filter_map(|d| d.info.identity.blocked.as_deref()) {
            *reasons.entry(reason).or_insert(0) += 1;
        }
        let reasons = reasons.into_iter().map(|(reason, count)| format!("{reason} ×{count}")).collect::<Vec<_>>().join(", ");
        let devices = if hidden.len() == 1 { "device" } else { "devices" };
        println!("  {}", paint(DIM, format!("{} {devices} excluded ({reasons})", hidden.len())));
    }
}

pub fn print_discovered(found: &Discovered) {
    if found.relays.is_empty() {
        println!("No senders found. Is the sender running, and does its firewall allow TCP 7275 and UDP 5353?");
        return;
    }
    let wn = widest(found.relays.iter().map(|f| f.name.as_str()));
    for f in &found.relays {
        let address = f.address.as_deref().map_or_else(|| paint(BAD, "not reachable"), |a| paint(ACCENT, a));
        let paired = if f.paired { paint(GOOD, "  paired") } else { String::new() };
        println!("{}  {address}{paired}", cell(BOLD, &f.name, wn));
    }
    println!("\n{} {}", paint(DIM, "Pair with"), cmd("plugover pair <address>"));
}

/// Finds the relay to pair with; asks which one when there are several.
pub fn choose_relay() -> Result<String> {
    print!("{}", paint(DIM, "Looking for senders… "));
    std::io::stdout().flush()?;
    let found: Vec<_> = discovery::browse(Duration::from_secs(3))?
        .into_iter()
        .filter_map(|f| Some((discovery::reachable(&f.addresses)?, f.name)))
        .collect();
    println!();
    match found.as_slice() {
        [] => bail!("no sender answered; check that it runs and its firewall allows TCP 7275 and UDP 5353, or pass its address"),
        [(addr, name)] => {
            println!("Found {} at {}.", paint(BOLD, name), paint(ACCENT, addr));
            Ok(addr.to_string())
        }
        _ if !std::io::stdin().is_terminal() => bail!("found {} senders; pass an address (see `plugover discover`)", found.len()),
        _ => {
            for (i, (addr, name)) in found.iter().enumerate() {
                println!("  {}  {}  {}", paint(ACCENT.bold(), i + 1), paint(BOLD, name), paint(DIM, addr));
            }
            let pick = ask(&format!("Which one? [1-{}] ", found.len()))?;
            let i: usize = pick.trim().parse().ok().filter(|i| (1..=found.len()).contains(i)).context("no such sender")?;
            Ok(found[i - 1].0.to_string())
        }
    }
}

pub fn ask(prompt: &str) -> Result<String> {
    print!("{prompt}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line)
}

pub fn print_code(code: &str, anywhere: bool) {
    println!();
    println!("  {}", paint(DIM, format!("Pairing code for {}", state::hostname())));
    println!();
    println!("      {}", paint(ACCENT.bold(), format!("{} {}", &code[..3], &code[3..])));
    println!();
    println!("  Type it in {} on the receiver, or run {} there.", paint(BOLD, "Plugover"), cmd("plugover pair"));
    println!("  {}", paint(DIM, format!("It works once, for {} minutes.", relay::PAIR_MINUTES)));
    if anywhere {
        println!("  {}", paint(DIM, "A receiver on the internet may use it too."));
    }
}

/// `plugover status` on a relay: whether it runs, which hosts may use it, and what it lends.
/// Without its state, which only root may read on Linux, it leaves out what that holds.
pub fn print_relay_status(st: Option<&state::RelayState>) {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], st.and_then(|s| s.port).unwrap_or(crate::proto::DEFAULT_PORT)));
    let running = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok();
    println!(
        "{} {} {}",
        paint(BOLD, state::hostname()),
        paint(DIM, format!("· Plugover sender {} ·", crate::proto::VERSION)),
        if running { paint(GOOD, "● running") } else { paint(BAD, "● not running") }
    );
    match st {
        None => println!("\n{} {}", paint(DIM, "Paired receivers and the share list need"), cmd("sudo plugover status")),
        Some(st) if st.hosts.is_empty() => println!("\nNo receivers paired yet. Run {} and type the code on the receiver.", cmd(if cfg!(windows) { "plugover code" } else { "sudo plugover code" })),
        Some(st) => {
            println!("\n{}", paint(DIM, "Paired receivers"));
            let wn = widest(st.hosts.iter().map(|h| h.name.as_str()));
            for h in &st.hosts {
                let may = match &h.share {
                    None if h.unshared.is_empty() => String::new(),
                    None => format!("  not {}", h.unshared.join(", ")),
                    Some(l) if l.is_empty() => format!("  {}", paint(WARN, "may use no devices")),
                    Some(l) => format!("  may use only {}", l.join(", ")),
                };
                let limit = if h.free_only { "  free devices only" } else { "" };
                let manage = if h.no_manage { "  may not manage" } else { "" };
                println!("  {}  {}{may}{limit}{manage}", cell(BOLD, &h.name, wn), paint(DIM, &h.id));
            }
        }
    }
    let views = local_views(&[]).unwrap_or_default();
    let state = |v: &DeviceView| {
        #[cfg(target_os = "linux")]
        if crate::sysfs::export_status(crate::SYS.as_ref(), &v.busid) == Some(2) {
            return (GOOD, "in use by a receiver");
        }
        match (&v.identity.blocked, st.map(|s| s.shares(&v.id, v.risk))) {
            (Some(_), _) => (DIM, "never shared"),
            (None, Some(false)) => (DIM, "not shared"),
            (None, Some(true)) => (ACCENT, "shared"),
            (None, None) => (DIM, ""),
        }
    };
    println!("\n{}", paint(DIM, "Devices"));
    if views.is_empty() {
        println!("  No USB devices plugged in.");
    }
    let (wb, wt) = (widest(views.iter().map(|v| v.busid.as_str())), widest(views.iter().map(|v| v.identity.title.as_str())).min(40));
    for v in &views {
        let (style, what) = state(v);
        let (busid, title) = (cell(DIM, &v.busid, wb), short(&v.identity.title));
        if what.is_empty() {
            println!("  {busid}  {}", paint(BOLD, title));
        } else {
            println!("  {busid}  {}  {}", cell(BOLD, &title, wt), paint(style, what));
        }
    }
    if st.is_some_and(|s| s.share.is_some()) {
        println!("\n{} {}", paint(DIM, "Share everything again with"), cmd("plugover share all"));
    }
}

/// The share list, and those of single hosts; with `only`, just that host's.
/// The address and the code after `plugover pair`, either of which may be left out. The code may be
/// in two halves, as the sender shows it.
pub fn pairing(words: &[String]) -> Result<(Option<String>, Option<String>)> {
    let code = |w: &[String]| Some(w.concat()).filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit()));
    for halves in [1, 2] {
        if let Some((rest, last)) = words.len().checked_sub(halves).map(|at| words.split_at(at))
            && let Some(code) = code(last)
            && rest.len() < 2
        {
            return Ok((rest.first().cloned(), Some(code)));
        }
    }
    match words {
        [] => Ok((None, None)),
        [address] => Ok((Some(address.clone()), None)),
        _ => bail!("say the address of the sender and then its six digits, such as {}", cmd("plugover pair 192.168.1.20 123456")),
    }
}

/// `plugover allow` and `deny`. Answers with what is so now.
pub fn set_right(state: &std::path::Path, computer: &str, what: &str, on: bool) -> Result<String> {
    let may = if on { "may" } else { "may not" };
    let name = |st: &state::RelayState| st.hosts.iter().find(|h| h.is(computer)).map_or(computer.to_string(), |h| h.name.clone());
    Ok(match what {
        "takeover" => format!("{} {may} take over devices in use.", name(&relay::set_takeover(state, computer, on)?)),
        "manage" => format!("{} {may} manage Bluetooth and updates on this sender.", name(&relay::set_managing(state, computer, on)?)),
        device => {
            let id = if crate::is_id(device) { device.to_lowercase() } else { local_id(device)? };
            let st = relay::share(state, Some(computer), Some(relay::Change { device: &id, on, risk: None, narrow: false }))?;
            let title = local_views(&[]).unwrap_or_default().into_iter().find(|v| v.id == id).map_or(id.clone(), |v| v.identity.title);
            let unshared = on && !st.shares(&id, local_risk(&id));
            let hint = if unshared { format!(" This sender does not share it yet: {}", cmd(&format!("plugover share {id} on"))) } else { String::new() };
            format!("{} {may} use {title}.{hint}", name(&st))
        }
    })
}

/// What one paired computer may do here.
pub fn print_rights(st: &state::RelayState, computer: &str) -> Result<()> {
    let h = st.hosts.iter().find(|h| h.is(computer)).with_context(|| format!("no paired receiver called {computer} (see `plugover status`)"))?;
    let line = |on: bool, what: &str, word: &str| {
        let turn = format!("plugover {} {} {word}", if on { "deny" } else { "allow" }, if h.name.contains(' ') { format!("\"{}\"", h.name) } else { h.name.clone() });
        println!("  {} {what:<36} {}", if on { paint(GOOD, "✓") } else { paint(BAD, "✗") }, paint(DIM, turn));
    };
    println!("{}", paint(BOLD, &h.name));
    line(!h.free_only, "take over devices in use", "takeover");
    line(!h.no_manage, "manage Bluetooth and updates here", "manage");
    let (word, ids) = match &h.share {
        None if h.unshared.is_empty() => ("use every device shared here", &h.unshared),
        None => ("use every device shared here, but not", &h.unshared),
        Some(l) => ("use only", l),
    };
    println!("  {} {word}{}", paint(GOOD, "✓"), if ids.is_empty() { String::new() } else { format!(" {}", ids.join(", ")) });
    Ok(())
}

pub fn print_share(st: &state::RelayState, only: Option<&str>) {
    let me = state::hostname();
    let plugged = local_views(&[]).unwrap_or_default();
    let list = |ids: &[String]| {
        for id in ids {
            let ports: Vec<_> = plugged.iter().filter(|v| v.id == *id).map(|v| v.busid.as_str()).collect();
            let what = plugged.iter().find(|v| v.id == *id).map_or_else(|| paint(DIM, "not plugged in"), |v|
                format!("{} {}", paint(BOLD, &v.identity.title), paint(DIM, format!("all of this model, now at {}", ports.join(", ")))));
            println!("  {}  {what}", paint(ACCENT, id));
        }
    };
    if only.is_none() {
        match &st.share {
            None => {
                println!("{} shares every device except storage and network adapters.", paint(BOLD, &me));
                if !st.unshared.is_empty() {
                    println!("Turned off:");
                    list(&st.unshared);
                }
                println!("{} {}", paint(DIM, "To share only some, run"), cmd("plugover share only <device>"));
            }
            Some(ids) => {
                if ids.is_empty() {
                    println!("{} shares {}.", paint(BOLD, &me), paint(WARN, "no devices"));
                } else {
                    println!("{} shares only:", paint(BOLD, &me));
                }
                list(ids);
                println!("{} {}", paint(DIM, "Share everything again with"), cmd("plugover share all"));
            }
        }
    }
    if only.is_none() && !st.risky.is_empty() {
        println!("Storage and network adapters turned on:");
        list(&st.risky);
    }
    for h in st.hosts.iter().filter(|h| only.map_or(h.free_only || h.no_manage || h.share.is_some() || !h.unshared.is_empty(), |o| h.name == o || h.id == o)) {
        if h.free_only || only.is_some() {
            let rule = if h.free_only { "can only connect free devices" } else { "can take over devices in use" };
            println!("{} {rule}.", paint(BOLD, &h.name));
        }
        if h.no_manage || only.is_some() {
            let rule = if h.no_manage { "may not" } else { "may" };
            println!("{} {rule} manage Bluetooth and updates here.", paint(BOLD, &h.name));
        }
        match &h.share {
            None if h.unshared.is_empty() => println!("All models shared by {me} are allowed."),
            None => {
                println!("{} may use every shared model except:", paint(BOLD, &h.name));
                list(&h.unshared);
            }
            Some(ids) => {
                if ids.is_empty() {
                    println!("{} may use {}.", paint(BOLD, &h.name), paint(WARN, "no devices"));
                } else {
                    println!("{} may use only:", paint(BOLD, &h.name));
                }
                list(ids);
                println!("{} {}", paint(DIM, "Allow more with"), cmd(&format!("plugover allow \"{}\" <device>", h.name)));
            }
        }
    }
}

/// A device of a paired relay, found by `find_device`.
#[derive(Default)]
pub struct Found {
    pub only_this: (Option<String>, Option<String>),
    pub auto_model: Option<String>,
    /// Its own serial number, when no other device here has the same.
    pub serial: Option<String>,
    pub relay: String,
    pub busid: String,
    pub id: String,
    pub title: String,
}

/// The device `query` names: a port on the relay (`1-4`), a vendor:product id (`046d:c24f`), or a
/// name, whole or in part (`"Player 1"`, `g29`). Without a query, or when several match, asks which
/// one on a terminal. `fits` keeps the devices the command can act on. With `models`, devices of
/// the same model count as one match, for commands that act on a model.
pub fn find_device(st: &Status, relay: Option<&str>, query: Option<&str>, models: bool, fits: impl Fn(&DeviceStatus) -> bool) -> Result<Found> {
    let devices: Vec<(&RelayStatus, &DeviceStatus)> = st
        .relays
        .iter()
        .filter(|r| relay.is_none_or(|q| r.id == q || r.name.eq_ignore_ascii_case(q)))
        .flat_map(|r| r.devices.iter().map(move |d| (r, d)))
        .filter(|(_, d)| d.available_or_connected() && fits(d))
        .collect();
    let found: Vec<_> = match query {
        None => devices.clone(),
        Some(q) => {
            let names = |d: &DeviceStatus| {
                let n = d.naming.as_ref();
                [Some(&d.info.identity.title), Some(&d.info.identity.name), n.and_then(|n| n.instance_name.as_ref()), n.map(|n| &n.model_title)]
                    .into_iter()
                    .flatten()
                    .map(|s| s.to_lowercase())
                    .collect::<Vec<_>>()
            };
            let q = q.to_lowercase();
            let by = |matches: &dyn Fn(&DeviceStatus) -> bool| devices.iter().copied().filter(|(_, d)| matches(d)).collect::<Vec<_>>();
            [
                by(&|d| d.info.busid == q || d.info.id == q),
                by(&|d| names(d).contains(&q)),
                by(&|d| names(d).iter().any(|n| n.contains(&q))),
            ]
            .into_iter()
            .find(|f| !f.is_empty())
            .unwrap_or_default()
        }
    };
    let one = |(r, d): (&RelayStatus, &DeviceStatus)| Found { only_this: d.only_this(), auto_model: d.auto_model.clone(), relay: r.id.clone(), busid: d.info.busid.clone(), id: d.info.id.clone(), title: d.info.identity.title.clone(), serial: d.naming.as_ref().and_then(|n| n.serial.clone()) };
    let same_model = models && found.windows(2).all(|w| w[0].0.id == w[1].0.id && w[0].1.info.id == w[1].1.info.id);
    match found.as_slice() {
        [] => match query {
            Some(q) => bail!("no device here matches {q:?}; {} lists them", cmd("plugover status")),
            None => bail!("no device to choose; {} lists them", cmd("plugover status")),
        },
        [only, ..] if found.len() == 1 || same_model => Ok(one(*only)),
        _ if models && !std::io::stdin().is_terminal() && found.iter().any(|(r, _)| r.id != found[0].0.id) =>
            bail!("several senders match; choose one with --sender"),
        _ if !std::io::stdin().is_terminal() => bail!("{} devices match; name one by its port (see {})", found.len(), cmd("plugover status")),
        _ => {
            for (i, (r, d)) in found.iter().enumerate() {
                println!("  {}  {}  {}", paint(ACCENT.bold(), i + 1), paint(BOLD, &d.info.identity.title), paint(DIM, format!("{} {}", r.name, d.info.busid)));
            }
            let pick = ask(&format!("Which one? [1-{}] ", found.len()))?;
            let i: usize = pick.trim().parse().ok().filter(|i| (1..=found.len()).contains(i)).context("no such device")?;
            Ok(one(found[i - 1]))
        }
    }
}

/// The `automations` command.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn automations(list: &[crate::automations::Automation], status: &Status) {
    if list.is_empty() {
        println!("No automations yet. Put one together in the window: {}", cmd("plugover open"));
        return;
    }
    let starts: Vec<String> = list.iter().map(|a| a.when.as_ref().map_or_else(|| "nothing starts it yet".into(), |w| w.to_string())).collect();
    let width = widest(starts.iter().map(String::as_str));
    for (a, starts) in list.iter().zip(&starts) {
        let running = status.automations.iter().flatten().any(|d| d.id == a.id && d.running);
        let (dot, state) = match (running, a.on) {
            (true, _) => (paint(GOOD, "●"), ", running"),
            (false, true) => (paint(DIM, "●"), ""),
            (false, false) => (paint(DIM, "○"), ", off"),
        };
        let steps = if a.steps.len() == 1 { "1 step".to_string() } else { format!("{} steps", a.steps.len()) };
        println!("{:>3} {dot} {}  {}", a.id, cell(if a.on { BOLD } else { DIM }, starts, width), paint(DIM, format!("{steps}{state}")));
    }
}

/// Turns the automations with these numbers on or off.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn turn(mut list: Vec<crate::automations::Automation>, numbers: &[u32], on: bool) -> Result<Vec<crate::automations::Automation>> {
    for n in numbers {
        let a = list.iter_mut().find(|a| a.id == *n).with_context(|| format!("there is no automation {n}; {} lists them", cmd("plugover automations")))?;
        a.on = on;
    }
    Ok(list)
}

/// What names in a text of automations can mean here.
#[cfg(any(target_os = "linux", windows))]
fn known(list: &[crate::automations::Automation], status: &Status) -> crate::cards::Known {
    let programs = crate::games::installed().into_iter().chain(crate::games::apps());
    crate::cards::Known::new(status, programs.map(|g| crate::automations::Program { id: g.id, name: g.name }).collect(), list)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn export(mut list: Vec<crate::automations::Automation>, numbers: &[u32], status: &Status) -> Result<String> {
    if let Some(n) = numbers.iter().find(|n| !list.iter().any(|a| a.id == **n)) {
        bail!("there is no automation {n}; {} lists them", cmd("plugover automations"));
    }
    list.retain(|a| numbers.is_empty() || numbers.contains(&a.id));
    crate::cards::write(&list, &known(&list, status))
}

/// What a file has in it, or for `-` what another program prints.
pub(crate) fn text_of(file: &std::path::Path) -> Result<String> {
    match file.as_os_str() == "-" {
        true => Ok(std::io::read_to_string(std::io::stdin())?),
        false => std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display())),
    }
}

/// The automations as they will be, and how many were read.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn import(mut list: Vec<crate::automations::Automation>, file: &std::path::Path, replace: bool, status: &Status) -> Result<(Vec<crate::automations::Automation>, String)> {
    let new = crate::cards::read(&text_of(file)?, &known(&list, status))?;
    let count = if new.len() == 1 { "1 automation".into() } else { format!("{} automations", new.len()) };
    if replace {
        // Those without a number come after the rest.
        let (kept, fresh) = new.into_iter().partition(|a| a.id > 0);
        list = kept;
        crate::cards::add(&mut list, fresh);
    } else {
        crate::cards::add(&mut list, new);
    }
    crate::automations::check(&list)?;
    Ok((list, count))
}

/// The `games` command.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn games(chosen: &[String], programs: bool, watch: bool) {
    use crate::games;
    if programs {
        let list = games::programs();
        let width = widest(list.iter().map(|p| p.name.as_str()));
        for p in list {
            println!("{}  {}", cell(BOLD, &p.name, width), paint(DIM, p.id.trim_start_matches("program:")));
        }
        return;
    }
    let mut list: Vec<games::Game> = chosen.iter().map(|c| games::Game::program(c)).collect();
    list.extend(games::installed());
    let mut before = games::running(&list);
    let width = widest(list.iter().map(|g| g.name.as_str()));
    for on in [true, false] {
        for (g, _) in list.iter().zip(&before).filter(|(_, r)| **r == on) {
            println!("{} {}  {}", if on { paint(GOOD, "●") } else { paint(DIM, "○") }, cell(if on { BOLD } else { DIM }, &g.name, width), paint(DIM, if on { format!("{}, running", g.source()) } else { g.source().into() }));
        }
    }
    if !watch {
        return;
    }
    println!("\n{}", paint(DIM, "Watching for games that start or end. Ctrl+C stops."));
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let now = games::running(&list);
        for (g, is) in list.iter().zip(&before).zip(&now).filter(|((_, was), is)| was != is).map(|((g, _), is)| (g, is)) {
            println!("{} {}", paint(BOLD, &g.name), if *is { paint(GOOD, "started") } else { paint(DIM, "ended") });
        }
        before = now;
    }
}

#[cfg(test)]
mod find_tests {
    #[test]
    fn pairing_takes_an_address_a_code_or_both() {
        let said = |line: &str| super::pairing(&line.split_whitespace().map(str::to_string).collect::<Vec<_>>()).ok();
        let (rig, code) = (|| Some("rig".to_string()), || Some("447371".to_string()));
        assert_eq!(said(""), Some((None, None)));
        assert_eq!(said("rig"), Some((rig(), None)));
        assert_eq!(said("447371"), Some((None, code())));
        assert_eq!(said("447 371"), Some((None, code())));
        assert_eq!(said("rig 447371"), Some((rig(), code())));
        assert_eq!(said("rig 447 371"), Some((rig(), code())));
        assert_eq!(said("rig 4473"), None);
    }

    use super::*;

    fn status() -> Status {
        let dev = |busid: &str, id: &str, title: &str, player: Option<&str>, state: &str| {
            serde_json::json!({ "busid": busid, "id": id, "title": player.unwrap_or(title), "name": title, "maker": "Sony",
                "kind": "gamepad", "source": "catalog", "blocked": null, "lent_to": null, "state": state, "auto": false,
                "naming": { "model_title": title, "model_name": null, "model_kind": null, "instance_name": player, "serial": null } })
        };
        serde_json::from_value(serde_json::json!({ "host": "pc", "session": false, "relays": [{
            "id": "r1", "name": "desk", "address": "10.0.0.2:7275", "online": true, "devices": [
                dev("1-1", "046d:c24f", "Logitech G29 Driving Force", None, "free"),
                dev("1-3", "054c:0ce6", "Sony DualSense", Some("Player 1"), "here"),
                dev("1-4", "054c:0ce6", "Sony DualSense", Some("Player 2"), "free"),
            ]}]}))
        .unwrap()
    }

    #[test]
    fn identical_models_on_different_relays_need_a_choice() {
        let mut st = status();
        let mut second = st.relays[0].clone();
        second.id = "r2".into();
        st.relays.push(second);
        assert!(find_device(&st, None, Some("g29"), true, |_| true).is_err());
        assert_eq!(find_device(&st, Some("r2"), Some("g29"), true, |_| true).unwrap().relay, "r2");
    }

    #[test]
    fn devices_are_found_by_port_id_or_name() {
        let st = status();
        let find = |q, models| find_device(&st, None, Some(q), models, |_| true).map(|f| f.busid);
        assert_eq!(find("1-1", false).unwrap(), "1-1");
        assert_eq!(find("046D:C24F", false).unwrap(), "1-1", "ids in any case");
        assert_eq!(find("g29", false).unwrap(), "1-1", "part of a name");
        assert_eq!(find("player 2", false).unwrap(), "1-4", "a device's own name");
        // Both DualSenses match: fine for a command on the model, a question for one on a device.
        assert!(find("dualsense", true).is_ok());
        assert!(find("dualsense", false).is_err(), "tests run without a terminal, so nothing to ask");
        assert!(find("wheel of fortune", false).is_err());
        // Only devices the command can act on count.
        let free = find_device(&st, None, Some("dualsense"), false, |d| d.state != DeviceState::Here).unwrap();
        assert_eq!(free.busid, "1-4");
    }
}

/// Tab completion asks these at the moment you press Tab, so it offers what is paired and plugged
/// in now. Nothing when the host daemon does not answer.
pub mod complete {
    use crate::{api::Status, hostd};
    use clap_complete::CompletionCandidate;

    /// bash puts a candidate in as it is, so a name with spaces would become several words; zsh and
    /// fish escape it themselves. Only bash's side of the handover sets this variable.
    fn word(name: &str) -> CompletionCandidate {
        let bash = std::env::var_os("_CLAP_COMPLETE_COMP_TYPE").is_some();
        CompletionCandidate::new(if bash { name.replace(' ', "\\ ") } else { name.to_string() })
    }

    fn status() -> Option<Status> {
        hostd::ask::<Status>(&crate::endpoint(), &hostd::Request::Status).ok()
    }

    /// The paired relays' devices, by the names `plugover status` shows.
    pub fn devices() -> Vec<CompletionCandidate> {
        let Some(st) = status() else { return Vec::new() };
        st.relays
            .iter()
            .flat_map(|r| r.devices.iter().filter(|d| d.info.identity.blocked.is_none()).map(move |d| word(&d.info.identity.title).help(Some(format!("{} on {}", d.info.busid, r.name).into()))))
            .collect()
    }

    pub fn relays() -> Vec<CompletionCandidate> {
        status().map(|st| st.relays.iter().map(|r| word(&r.name)).collect()).unwrap_or_default()
    }

    /// Relays paired with this host, and hosts paired with this relay where its state may be read.
    pub fn pairings() -> Vec<CompletionCandidate> {
        let hosts = crate::state::load::<crate::state::RelayState>(&crate::relay_state()).map(|s| s.hosts).unwrap_or_default();
        relays().into_iter().chain(hosts.into_iter().map(|h| word(&h.name).help(Some("receiver".into())))).collect()
    }

    /// Hosts paired with this relay, where its state may be read.
    pub fn hosts() -> Vec<CompletionCandidate> {
        crate::state::load::<crate::state::RelayState>(&crate::relay_state()).map(|s| s.hosts).unwrap_or_default().iter().map(|h| word(&h.name)).collect()
    }

    pub fn share() -> Vec<CompletionCandidate> {
        let words = [("only", "share the devices after it and nothing else"), ("all", "share everything but drives and network adapters")];
        local().into_iter().chain(words.into_iter().map(|(w, what)| CompletionCandidate::new(w).help(Some(what.into())))).collect()
    }

    pub fn share_how() -> Vec<CompletionCandidate> {
        ["on", "off"].into_iter().map(CompletionCandidate::new).collect()
    }

    /// What `allow` and `deny` take.
    pub fn rights() -> Vec<CompletionCandidate> {
        let words = [("takeover", "take devices others are using"), ("manage", "Bluetooth and updates on this sender")];
        words.into_iter().map(|(w, what)| CompletionCandidate::new(w).help(Some(what.into()))).chain(local()).collect()
    }

    /// Devices plugged in here, by vendor:product, for `share`.
    pub fn local() -> Vec<CompletionCandidate> {
        super::local_views(&[]).unwrap_or_default().into_iter().map(|v| CompletionCandidate::new(v.id).help(Some(v.identity.title.into()))).collect()
    }
}
