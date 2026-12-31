//! `plugover setup`, the installer. The release's installer.sh and installer.ps1 only download
//! this binary and run it. It asks whether this computer is the relay or the host, shows what is
//! missing, installs Plugover as a service, and also updates and uninstalls it.

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use linux as os;
#[cfg(not(windows))]
pub use linux::{add_launcher, input_readable, punktfunk_lacks_plugin};
pub use os::{autostart, fix, installed, open, open_window, set_autostart};
#[cfg(windows)]
pub use windows::{finish_usbip, notify, ps, supervise, usbip_outdated, usbip_postponed, usbip_version};
#[cfg(all(windows, feature = "window"))]
pub use windows::start_if_stopped;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

use crate::{
    proto::VERSION,
    term::{ACCENT, BAD, BOLD, DIM, cmd, fail, ok, paint, warn},
};
use anstream::println;
use anyhow::{Context, Result, bail};
use crossterm::{
    cursor, event,
    style::{Attribute, Color, Print, SetAttribute, SetForegroundColor},
    terminal::{self, ClearType},
};
use std::{
    fs,
    io::{IsTerminal, Read, Write, stdin, stdout},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(clap::Args, Clone, Default)]
pub struct Args {
    /// Install the receiver (the devices are used here); with --uninstall, remove only the receiver.
    // The updater of 0.13 and older passes these older names to the new version's setup.
    #[arg(long = "receiver", alias = "host")]
    pub host: bool,
    /// Install the sender (the devices are plugged in here); with --uninstall, remove only the sender.
    #[arg(long = "sender", alias = "relay")]
    pub relay: bool,
    /// Remove Plugover from this computer: every role installed, or the one --sender or --receiver names.
    #[arg(long)]
    pub uninstall: bool,
    /// With --uninstall, also delete pairings and settings.
    #[arg(long, requires = "uninstall")]
    pub purge: bool,
    /// Networks the sender's firewall lets receivers in from, such as 192.168.1.0/24, or several
    /// separated by commas.
    #[arg(long, value_name = "CIDR")]
    pub lan: Option<String>,
    /// Networks further away the sender's firewall lets receivers in from, such as a VPN
    /// (100.64.0.0/10,fd7a:115c:a1e0::/48 for Tailscale) or 0.0.0.0/0,::/0 for any address.
    /// Only Plugover's port is opened for them, not mDNS. `none` closes it to all of them again.
    #[arg(long, value_name = "CIDR")]
    pub remote: Option<String>,
    /// Do not ask for confirmation.
    #[arg(long, short)]
    pub yes: bool,
    /// Wait for Enter before exiting (for a window that would close at once).
    #[arg(long, hide = true)]
    pub pause: bool,
    /// Ask and show progress in a window.
    #[cfg(all(windows, feature = "window"))]
    #[arg(long, hide = true)]
    pub window: bool,
    /// Set on the copy of setup that Windows started elevated.
    #[arg(long, hide = true)]
    pub elevated: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host,
    Relay,
    Uninstall,
}

impl Role {
    /// What sets it up; None for removing. Going back to an older version runs that one, which may
    /// know only the names from before 0.20.
    fn flag(self) -> Option<&'static str> {
        match self {
            Role::Host => Some("--host"),
            Role::Relay => Some("--relay"),
            Role::Uninstall => None,
        }
    }
}

pub enum Mark {
    Ok,
    Todo,
    Warn,
}

pub struct Line(pub Mark, pub String, pub String);

pub fn line(mark: Mark, what: impl Into<String>, detail: impl Into<String>) -> Line {
    Line(mark, what.into(), detail.into())
}

/// What `detect` found on this computer.
pub struct Found {
    pub lines: Vec<Line>,
    /// punktfunk-host is here, so this is probably the host.
    pub punktfunk: bool,
    /// Sunshine and its forks installed here, by their config files.
    pub sunshine: Vec<crate::sunshine::Host>,
    /// Installed versions.
    pub relay: Option<String>,
    pub host: Option<String>,
}

pub type Action = Box<dyn FnOnce() -> Result<()> + Send>;

/// What the installer's window warns of: only what someone may want to know before agreeing.
#[cfg_attr(not(all(feature = "window", any(windows, debug_assertions))), allow(dead_code))]
pub struct Notice(pub About, pub String, pub String);

#[cfg_attr(not(all(windows, feature = "window")), allow(dead_code))]
pub enum About {
    Program,
    Update,
    Firewall,
    Streams,
    Removal,
}

#[cfg_attr(not(all(feature = "window", any(windows, debug_assertions))), allow(dead_code))]
pub fn notice(about: About, what: impl Into<String>, why: impl Into<String>) -> Notice {
    Notice(about, what.into(), why.into())
}

pub struct Plan {
    /// Everything, for the terminal.
    pub lines: Vec<Line>,
    #[cfg_attr(not(all(feature = "window", any(windows, debug_assertions))), allow(dead_code))]
    pub notices: Vec<Notice>,
    pub steps: Vec<(String, Action)>,
    /// Some step needs root (Linux asks sudo for it up front).
    pub root: bool,
    /// Runs after the steps: pairing code, checks, next steps.
    pub after: Action,
}

pub struct Ctx {
    pub args: Args,
    pub interactive: bool,
}

impl Ctx {
    /// The roles `--uninstall` removes, as (relay, host): the one --relay or --host names, or
    /// every installed one.
    pub fn removing(&self, found: &Found) -> Result<(bool, bool)> {
        let a = &self.args;
        let only = a.relay || a.host;
        anyhow::ensure!(found.relay.is_some() || found.host.is_some(), "Plugover is not installed here");
        anyhow::ensure!(!a.relay || found.relay.is_some(), "the sender is not installed here");
        anyhow::ensure!(!a.host || found.host.is_some(), "the receiver is not installed here");
        Ok((found.relay.is_some() && (!only || a.relay), found.host.is_some() && (!only || a.host)))
    }

    pub fn confirm(&self, question: &str, default: bool) -> Result<bool> {
        if self.args.yes {
            return Ok(true);
        }
        if !self.interactive {
            bail!("there is no terminal to answer \"{question}\" on; pass --yes to go ahead");
        }
        let answer = prompt(&format!("{question} {}", paint(DIM, if default { "[Y/n]" } else { "[y/N]" })))?;
        Ok(match answer.trim().to_lowercase().as_str() {
            "" => default,
            a => a.starts_with('y'),
        })
    }

    pub fn ask(&self, question: &str, default: &str) -> Result<String> {
        if self.args.yes || !self.interactive {
            return Ok(default.into());
        }
        let answer = prompt(&format!("{question} {}", paint(DIM, format!("[{default}]"))))?;
        Ok(if answer.trim().is_empty() { default.into() } else { answer.trim().into() })
    }
}

fn prompt(text: &str) -> Result<String> {
    anstream::print!("  {text} ");
    stdout().flush()?;
    let mut line = String::new();
    stdin().read_line(&mut line)?;
    Ok(line)
}

pub fn run(args: Args) -> Result<()> {
    #[cfg(all(windows, feature = "window"))]
    if args.window && args.elevated {
        crate::window::installer::run();
        return Ok(());
    }
    #[cfg(all(windows, feature = "window"))]
    if args.window {
        let opened = os::open_installer();
        if let Err(e) = &opened {
            anstream::eprintln!("\n{} {e:#}", paint(BAD.bold(), "error:"));
            let _ = prompt(&paint(DIM, "Press Enter to close this window."));
        }
        return opened.map_err(|_| anyhow::anyhow!(Reported));
    }
    let pause = args.pause;
    let result = setup(args);
    if let Err(e) = &result {
        anstream::eprintln!("\n{} {e:#}", paint(BAD.bold(), "error:"));
    }
    if pause {
        let _ = prompt(&paint(DIM, "Press Enter to close this window."));
    }
    // Already reported; the caller only needs the exit code.
    result.map_err(|_| anyhow::anyhow!(Reported))
}

/// An error `run` printed itself.
#[derive(Debug)]
pub struct Reported;

impl std::fmt::Display for Reported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("setup failed")
    }
}

fn setup(args: Args) -> Result<()> {
    os::prepare(&args)?;
    let ctx = Ctx { interactive: stdin().is_terminal() && stdout().is_terminal(), args };
    start_log();
    banner();
    let found = os::detect()?;
    heading("This computer");
    print_lines(&found.lines);

    let roles = match (ctx.args.host, ctx.args.relay, ctx.args.uninstall) {
        (_, _, true) => vec![Role::Uninstall],
        (true, true, _) => BOTH.into(),
        (true, _, _) => vec![Role::Host],
        (_, true, _) => vec![Role::Relay],
        _ if !ctx.interactive => bail!("no terminal to ask on; pass --receiver, --sender or --uninstall"),
        _ => choose(&found)?,
    };
    for role in roles {
        if !set_up(role, &ctx)? {
            break;
        }
    }
    Ok(())
}

/// The sender last: it ends with a pairing code that works for minutes.
const BOTH: [Role; 2] = [Role::Host, Role::Relay];

/// One role, from its plan to its last words. False when the plan was turned down.
fn set_up(role: Role, ctx: &Ctx) -> Result<bool> {
    // Looked at again: the role before may have changed it.
    let plan = os::plan(role, &os::detect()?, ctx)?;
    heading("Plan");
    print_lines(&plan.lines);
    let go = if role == Role::Uninstall { "Uninstall Plugover?" } else { "Go ahead?" };
    println!();
    if !ctx.confirm(go, role != Role::Uninstall)? {
        println!("\n  Nothing was changed.");
        return Ok(false);
    }
    if plan.root {
        os::get_root()?;
    }
    heading(if role == Role::Uninstall { "Removing" } else { "Installing" });
    carry_out(role, plan.steps, step)?;
    heading("Done");
    (plan.after)()?;
    Ok(true)
}

/// Runs the steps, each with `step`. After a failed one the version from before comes back.
fn carry_out(role: Role, steps: Vec<(String, Action)>, mut step: impl FnMut(&str, Action) -> Result<()>) -> Result<()> {
    let installed = os::binary(role);
    let result = steps.into_iter().try_for_each(|(title, action)| step(&title, action));
    if let (Err(e), Some(flag)) = (&result, role.flag())
        && let Some(back) = go_back(&installed, flag)
    {
        bail!("{e:#}\n{back}");
    }
    result?;
    os::delete(&previous(&installed));
    Ok(())
}

/// The same setup for its window, which asks and shows by itself.
#[cfg(all(feature = "window", any(windows, test, debug_assertions)))]
pub mod guided {
    use super::*;

    pub fn look() -> Result<Found> {
        start_log();
        os::detect()
    }

    /// As `plugover setup --yes` would do it.
    pub fn plan(role: Role, purge: bool) -> Result<Plan> {
        let args = Args { host: role == Role::Host, relay: role == Role::Relay, uninstall: role == Role::Uninstall, purge, yes: true, ..Default::default() };
        os::plan(role, &os::detect()?, &Ctx { interactive: false, args })
    }

    /// Taking one role away and leaving the other.
    #[cfg(windows)]
    pub fn without(role: Role) -> Result<Plan> {
        let args = Args { host: role == Role::Host, relay: role == Role::Relay, uninstall: true, yes: true, ..Default::default() };
        os::plan(Role::Uninstall, &os::detect()?, &Ctx { interactive: false, args })
    }

    /// Does what the plan says; `told` hears how many steps are done.
    pub fn carry_out(role: Role, plan: Plan, told: impl Fn(usize)) -> Result<()> {
        crate::term::WARNED.lock().unwrap().clear();
        let mut done = 0;
        super::carry_out(role, plan.steps, |title, action| {
            log(&format!("== {title}"));
            action().inspect_err(|e| log(&format!("failed: {e:#}"))).with_context(|| format!("{title} did not work"))?;
            done += 1;
            told(done);
            Ok(())
        })?;
        os::remind();
        Ok(())
    }
}

/// Where the version that ran before waits, beside the new one, until that has shown it works.
fn previous(installed: &Path) -> PathBuf {
    installed.with_extension(if cfg!(windows) { "previous.exe" } else { "previous" })
}

/// The version to keep when this one replaces what is at `installed`: any other one that runs.
fn worth_keeping(installed: &Path) -> bool {
    version_of(installed).is_some_and(|v| v != VERSION)
}

/// After a failed step: has the version that ran before set itself up again, and says how that went.
/// None when this setup replaced none.
fn go_back(installed: &Path, flag: &str) -> Option<String> {
    let old = previous(installed);
    let version = version_of(&old)?;
    println!("\n  {} Going back to Plugover {version}", paint(ACCENT.bold(), "•"));
    log(&format!("== going back to {version}"));
    // It writes the services the way it knows them, which copying the file back would not.
    let done = Command::new(&old).args(["setup", flag, "--yes"]).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
    if !done {
        return Some(format!("Plugover {version} could not be put back either; it is at {}", old.display()));
    }
    os::delete(&old);
    Some(format!("Plugover {version} is back and runs again"))
}

fn choose(found: &Found) -> Result<Vec<Role>> {
    heading("What should this computer be?");
    let note = |installed: &Option<String>, suggested: bool| match installed {
        Some(_) => paint(ACCENT, "  installed"),
        None if suggested => paint(ACCENT, "  suggested"),
        None => String::new(),
    };
    let streams = found.punktfunk || !found.sunshine.is_empty();
    let mut items = vec![
        (vec![Role::Host], "Receiver", format!("use devices here that are plugged into another computer{}", note(&found.host, streams))),
        (vec![Role::Relay], "Sender", format!("share the devices plugged in here with other computers{}", note(&found.relay, !streams))),
    ];
    items.push((BOTH.into(), "Both", "one after the other".into()));
    if found.relay.is_some() || found.host.is_some() {
        items.push((vec![Role::Uninstall], "Uninstall", "remove Plugover from this computer".into()));
    }
    items.push((Vec::new(), "Quit", "change nothing".into()));
    let default = if streams || found.host.is_some() { 0 } else { 1 };
    let labels: Vec<(&str, &str)> = items.iter().map(|(_, l, d)| (*l, d.as_str())).collect();
    let at = menu(&labels, default)?;
    Ok(items.swap_remove(at).0)
}

// --- Logs, report, update --------------------------------------------------------------------

/// The installed role to show logs for: the one asked for, else the host, else the relay.
fn installed_role(want: Option<Role>) -> Result<Role> {
    let (relay, host) = os::installed();
    match want {
        Some(Role::Relay) if relay => Ok(Role::Relay),
        Some(Role::Host) if host => Ok(Role::Host),
        Some(_) => bail!("that role is not installed here"),
        None if host => Ok(Role::Host),
        None if relay => Ok(Role::Relay),
        None => bail!("Plugover is not set up here; run `plugover setup`"),
    }
}

pub fn logs(want: Option<Role>, follow: bool, lines: usize) -> Result<()> {
    os::logs(installed_role(want)?, follow, lines)
}

/// Everything a bug report needs, as plain text: versions, the checks and recent logs.
pub fn report(endpoint: &Path, host_config: &Path, relay_state: &Path) {
    anstream::ColorChoice::Never.write_global();
    println!("Plugover report: paste it into the bug report. It holds receiver names and addresses, no keys.");
    println!();
    println!("plugover {VERSION} · {} · {}", os::os_name(), std::env::consts::ARCH);
    crate::doctor::checks(endpoint, host_config, relay_state);
    let (relay, host) = os::installed();
    for (installed, role, name) in [(host, Role::Host, "receiver"), (relay, Role::Relay, "sender")] {
        if installed {
            println!("\n--- {name} log, last 40 lines");
            if let Err(e) = os::logs(role, false, 40) {
                println!("(could not read it: {e:#})");
            }
        }
    }
}

const RELEASES: &str = "https://api.github.com/repos/wiktorekdev/plugover/releases/latest";
const DOWNLOADS: &str = "https://github.com/wiktorekdev/plugover/releases/download";
/// Signs every release's SHA256SUMS (scripts/build.sh); the same key as packaging/release-key.pem.
const RELEASE_KEY: &str = "36f00a35e08acd30f5b87010dfa33c62c9e4b4e8318f5a332e5c4b515ba7cb72";

/// "0.10.1" > "0.9.3", compared as numbers.
pub fn newer(a: &str, b: &str) -> bool {
    // A build between releases (`0.9.0+abc1234`) counts as the release it follows.
    let parse = |v: &str| v.split('+').next().unwrap_or(v).split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parse(a) > parse(b)
}

pub fn packaged_install() -> bool { os::is_packaged() }

fn curl() -> &'static str {
    if cfg!(windows) { "curl.exe" } else { "curl" }
}

/// This platform's file in a release.
fn asset(version: &str) -> String {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", arch) => format!("plugover-{version}-windows-{arch}.exe"),
        (_, "arm") => format!("plugover-{version}-linux-armv7"),
        (_, arch) => format!("plugover-{version}-linux-{arch}"),
    }
}

/// The newest release's version, from GitHub.
pub fn latest_release() -> Result<String> {
    let release: serde_json::Value = serde_json::from_str(&exec(Command::new(curl()).args(["-fsSL", "-m", "20", "-H", "Accept: application/vnd.github+json", RELEASES]))?)
        .context("GitHub answered something unexpected")?;
    Ok(release["tag_name"].as_str().context("the latest release has no tag")?.trim_start_matches('v').to_string())
}

pub fn service_binary(relay: bool) -> Option<PathBuf> {
    if packaged_install() { return None; }
    os::service_binary(relay)
}

pub fn verified_download(latest: &str, verifying: impl FnOnce()) -> Result<(PathBuf, PathBuf)> {
    anyhow::ensure!(crate::maintenance::version(latest), "Expected a stable release version");
    // A fresh directory only we can write: the file is checked here, then runs as root.
    let dir = std::env::temp_dir().join(format!("plugover-{latest}-{}", hex::encode(crate::auth::random::<6>())));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let result = (|| -> Result<PathBuf> {
        let (file, sums, sig) = (dir.join(asset(latest)), dir.join("SHA256SUMS"), dir.join("SHA256SUMS.sig"));
        for (name, path) in [(asset(latest), &file), ("SHA256SUMS".into(), &sums), ("SHA256SUMS.sig".into(), &sig)] {
            let url = format!("{DOWNLOADS}/v{latest}/{name}");
            exec(Command::new(curl()).args(["-fsSL", "-m", "180", "-o"]).arg(path).arg(&url)).with_context(|| format!("downloading {url}"))?;
        }
        // Whoever could swap the file on GitHub could swap the checksums too, but not sign them.
        verifying();
        check_signature(&fs::read(&sums)?, &fs::read(&sig)?)?;
        let want = fs::read_to_string(&sums)?
            .lines()
            .find_map(|l| l.strip_suffix(&asset(latest)).map(|h| h.trim().to_string()))
            .context("SHA256SUMS does not list this platform's file")?;
        check_sha256(&file, &want)?;
        #[cfg(unix)]
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        Ok(file)
    })();
    if result.is_err() { let _ = fs::remove_dir_all(&dir); }
    Ok((dir, result?))
}

/// Installs the newest release over whatever is set up here, keeping pairings and settings.
pub fn update(check_only: bool, yes: bool) -> Result<()> {
    let latest = latest_release()?;
    if !newer(&latest, VERSION) {
        ok(&format!("Plugover {VERSION} is up to date"), "");
        return Ok(());
    }
    println!("  {} {}", paint(ACCENT.bold(), "•"), paint(BOLD, format!("Plugover {latest} is out (you have {VERSION})")));
    if check_only {
        println!("    {} run {}", paint(DIM, "→"), crate::term::cmd("plugover update"));
        return Ok(());
    }
    anyhow::ensure!(!os::is_packaged(), "this plugover came with your package manager; update it there, then run `plugover setup` again");
    let (relay, host) = os::installed();
    anyhow::ensure!(relay || host, "Plugover is not set up here; run `plugover setup`");
    let ctx = Ctx { interactive: stdin().is_terminal() && stdout().is_terminal(), args: Args { yes, ..Default::default() } };
    if !ctx.confirm(&format!("Install Plugover {latest}?"), true)? {
        return Ok(());
    }

    let (_dir, file) = verified_download(&latest, || {})?;
    ok(&format!("Downloaded Plugover {latest}"), "signed, checksum matches");

    // The new binary installs itself, the same way the installer would.
    for (installed, flag) in [(relay, "--sender"), (host, "--receiver")] {
        if installed {
            let status = Command::new(&file).args(["setup", flag, "--yes"]).status()?;
            anyhow::ensure!(status.success(), "setup {flag} of {latest} failed; see above");
        }
    }
    // On Windows setup may still be running from it in an elevated window.
    #[cfg(unix)]
    let _ = fs::remove_dir_all(&_dir);
    Ok(())
}

/// IPv4 networks such as `192.168.1.0/24, 10.0.0.0/24`, checked before they reach a firewall.
pub fn networks(input: &str) -> Result<Vec<String>> {
    let list: Vec<String> = input.split([',', ' ']).filter(|n| !n.is_empty()).map(str::to_string).collect();
    anyhow::ensure!(!list.is_empty(), "name at least one network, such as 192.168.1.0/24");
    for n in &list {
        let (addr, bits) = n.split_once('/').map_or((n.as_str(), None), |(a, b)| (a, Some(b)));
        let max = match addr.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(_)) => 32,
            Ok(std::net::IpAddr::V6(_)) => 128,
            Err(_) => 0,
        };
        let ok = max > 0 && bits.is_none_or(|b| b.parse::<u8>().is_ok_and(|b| b <= max));
        anyhow::ensure!(ok, "{n} is not a network; they look like 192.168.1.0/24 or fd00::/8");
    }
    Ok(list)
}

/// The networks Tailscale gives out addresses from.
pub const TAILSCALE: &str = "100.64.0.0/10,fd7a:115c:a1e0::/48";

/// What setup opened the sender's port for, as it wrote down: which firewall and the local networks
/// on the first line, those further away on the second.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Opened {
    pub firewall: String,
    pub lan: Vec<String>,
    pub remote: Vec<String>,
}

impl Opened {
    /// None when there is no record, or this process may not read it.
    pub fn read() -> Option<Self> {
        fs::read_to_string(os::firewall_record()).ok().map(|text| Self::parse(&text))
    }

    /// Before 0.20 all networks were on one line.
    fn parse(text: &str) -> Self {
        let words = |line: &str| line.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let (first, second) = text.split_once('\n').unwrap_or((text, ""));
        let mut first = words(first).into_iter();
        let firewall = first.next().unwrap_or_default();
        let (mut remote, lan): (Vec<_>, _) = first.partition(|n| TAILSCALE.split(',').any(|t| t == n) || open_to_all(std::slice::from_ref(n)));
        remote.extend(words(second));
        Self { firewall, lan, remote }
    }

    fn text(&self) -> String {
        format!("{} {}\n{}\n", self.firewall, self.lan.join(" "), self.remote.join(" "))
    }

    pub fn to_all(&self) -> bool {
        open_to_all(&self.lan) || open_to_all(&self.remote)
    }

    fn has_tailscale(&self) -> bool {
        self.to_all() || TAILSCALE.split(',').all(|t| self.lan.iter().chain(&self.remote).any(|n| n == t))
    }

    /// The same with Tailscale's networks.
    fn and_tailscale(mut self) -> Self {
        self.remote.extend(TAILSCALE.split(',').map(str::to_string));
        self.remote.dedup();
        self
    }
}

/// Whether Tailscale runs here and the firewall keeps its computers out: it came after setup.
pub fn tailscale_shut() -> bool {
    Opened::read().is_some_and(|o| !o.has_tailscale()) && crate::net::tailscale()
}

/// The networks hosts may come from besides the LAN: `--remote`, or else those from the setup
/// before, and Tailscale's when it runs here and the user agrees.
pub fn remote_networks(ctx: &Ctx, before: &Option<Opened>) -> Result<Vec<String>> {
    match ctx.args.remote.as_deref() {
        Some("none") => return Ok(Vec::new()),
        Some(r) => return networks(r),
        None => {}
    }
    let before = before.clone().unwrap_or_default();
    if !before.has_tailscale() && crate::net::tailscale() && (ctx.args.yes || (ctx.interactive && ctx.confirm("Tailscale runs here. Let receivers in over it too?", true)?)) {
        return Ok(before.and_tailscale().remote);
    }
    Ok(before.remote)
}

/// Whether a host anywhere on the internet may connect.
pub fn open_to_all(networks: &[String]) -> bool {
    networks.iter().any(|n| matches!(n.as_str(), "0.0.0.0/0" | "::/0"))
}

// --- Terminal --------------------------------------------------------------------------------

#[cfg(feature = "window")]
pub use os::{add_host, remove_role, run_fix};
#[cfg(all(windows, feature = "window"))]
pub use os::add_relay;
#[cfg(all(not(windows), feature = "window"))]
pub use os::program;

const TAGLINE: &str = "USB devices from another computer, over your network";

fn banner() {
    crate::term::logo([String::new(), format!("{} {}", paint(BOLD, "plugover setup"), paint(DIM, VERSION)), paint(DIM, TAGLINE), String::new()]);
}

pub fn heading(text: &str) {
    println!("\n{}", paint(BOLD, text));
}

pub fn print_lines(lines: &[Line]) {
    for Line(mark, what, detail) in lines {
        match mark {
            Mark::Ok => ok(what, detail),
            Mark::Todo => println!("  {} {what}{}", paint(ACCENT.bold(), "•"), crate::term::after(DIM, detail)),
            Mark::Warn => warn(what, detail, None),
        }
    }
}

/// The Windows console's font has no ❯.
const POINTER: &str = if cfg!(windows) { ">" } else { "❯" };

/// Arrow keys (or j/k, or a digit) and Enter.
fn menu(items: &[(&str, &str)], default: usize) -> Result<usize> {
    let mut out = stdout();
    let n = items.len();
    let mut sel = default;
    terminal::enable_raw_mode()?;
    crossterm::execute!(out, cursor::Hide)?;
    let mut drawn = false;
    let picked = loop {
        // Redraw over the last menu, also after events that change nothing (key releases on Windows).
        if drawn {
            crossterm::queue!(out, cursor::MoveUp(n as u16))?;
        }
        drawn = true;
        for (i, (label, desc)) in items.iter().enumerate() {
            crossterm::queue!(out, terminal::Clear(ClearType::CurrentLine))?;
            if i == sel {
                crossterm::queue!(
                    out,
                    SetForegroundColor(Color::AnsiValue(141)),
                    SetAttribute(Attribute::Bold),
                    Print(format!("  {POINTER} {label:<10}")),
                    SetAttribute(Attribute::Reset),
                    Print(format!(" {}\r\n", strip(desc))),
                )?;
            } else {
                crossterm::queue!(
                    out,
                    Print(format!("    {label:<10} ")),
                    SetAttribute(Attribute::Dim),
                    Print(format!("{}\r\n", strip(desc))),
                    SetAttribute(Attribute::Reset),
                )?;
            }
        }
        out.flush()?;
        use event::{Event, KeyCode, KeyEventKind, KeyModifiers};
        let Event::Key(key) = event::read()? else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => sel = (sel + n - 1) % n,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => sel = (sel + 1) % n,
            KeyCode::Char(c @ '1'..='9') if (c as usize - '1' as usize) < n => sel = c as usize - '1' as usize,
            KeyCode::Enter => break Ok(sel),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break Err(anyhow::anyhow!("cancelled")),
            KeyCode::Esc | KeyCode::Char('q') => break Err(anyhow::anyhow!("cancelled")),
            _ => {}
        }
    };
    crossterm::execute!(out, cursor::Show)?;
    terminal::disable_raw_mode()?;
    picked
}

/// Menu descriptions carry the `paint`ed notes; crossterm draws its own colors.
fn strip(s: &str) -> String {
    anstream::adapter::strip_str(s).to_string()
}

/// Runs one install step with a spinner, then prints how it went.
fn step(title: &str, action: Action) -> Result<()> {
    log(&format!("== {title}"));
    let tty = stdout().is_terminal();
    let done = Arc::new(AtomicBool::new(false));
    let spinner = tty.then(|| {
        let (done, title) = (done.clone(), title.to_string());
        thread::spawn(move || {
            let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let mut out = stdout();
            let _ = crossterm::execute!(out, cursor::Hide);
            for i in 0.. {
                if done.load(Ordering::SeqCst) {
                    break;
                }
                let _ = crossterm::execute!(
                    out,
                    cursor::MoveToColumn(0),
                    terminal::Clear(ClearType::CurrentLine),
                    SetForegroundColor(Color::AnsiValue(141)),
                    Print(format!("  {} ", frames[i % frames.len()])),
                    SetAttribute(Attribute::Reset),
                    Print(&title),
                );
                thread::sleep(Duration::from_millis(80));
            }
            let _ = crossterm::execute!(out, cursor::MoveToColumn(0), terminal::Clear(ClearType::CurrentLine), cursor::Show);
        })
    });
    let result = action();
    done.store(true, Ordering::SeqCst);
    if let Some(s) = spinner {
        let _ = s.join();
    }
    match result {
        Ok(()) => {
            ok(title, "");
            Ok(())
        }
        Err(e) => {
            log(&format!("failed: {e:#}"));
            fail(title, "", Some(&format!("the full log is in {}", log_path().display())));
            Err(e)
        }
    }
}

// --- Commands ---------------------------------------------------------------------------------

static LOG: Mutex<Option<fs::File>> = Mutex::new(None);

pub fn log_path() -> PathBuf {
    std::env::temp_dir().join("plugover-setup.log")
}

fn start_log() {
    *LOG.lock().unwrap() = fs::File::create(log_path()).ok();
}

pub fn log(text: &str) {
    if let Some(f) = LOG.lock().unwrap().as_mut() {
        let _ = writeln!(f, "{}", text.trim_end());
    }
}

/// Runs a command, logs everything it prints and returns its standard output. A failure carries
/// the last lines it printed.
pub fn exec(cmd: &mut Command) -> Result<String> {
    exec_with(cmd, None)
}

pub fn exec_with(cmd: &mut Command, input: Option<&[u8]>) -> Result<String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    log(&format!("$ {cmd:?}"));
    let mut child = cmd
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {name}"))?;
    if let (Some(data), Some(mut pipe)) = (input, child.stdin.take()) {
        pipe.write_all(data)?;
    }
    let out = child.wait_with_output()?;
    let (so, se) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    log(&so);
    log(&se);
    if !out.status.success() {
        let tail: Vec<&str> = se.lines().chain(so.lines()).filter(|l| !l.trim().is_empty()).collect();
        let tail = tail[tail.len().saturating_sub(3)..].join("; ");
        bail!("{name} failed ({}){}", out.status, if tail.is_empty() { String::new() } else { format!(": {tail}") });
    }
    Ok(so.into_owned())
}

/// The first line a command prints, or None if it cannot run.
pub fn probe(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().trim().to_string())
}

/// `plugover 0.4.0` -> `0.4.0`.
pub fn version_of(bin: &Path) -> Option<String> {
    probe(bin, &["--version"])?.split_whitespace().nth(1).map(str::to_string)
}

/// Waits for `ready`. On Windows the virus scanner reads a new program before its first start,
/// which can take 20 seconds.
pub fn wait_for(what: &str, mut ready: impl FnMut() -> bool) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    bail!("{what} did not answer within a minute")
}

pub fn relay_answers() -> bool {
    listens(crate::proto::DEFAULT_PORT)
}

pub fn listens(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

/// The punktfunk plugin, built into release binaries by scripts/build.sh. Empty in a plain build.
pub const PLUGIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/plugin.tgz"));

pub fn plugin_file() -> String {
    format!("punktfunk-plugin-plugover-{VERSION}.tgz")
}

/// The files of our plugin in punktfunk's folder, one for each version that was installed there.
pub fn plugin_files(vendor: &Path) -> impl Iterator<Item = PathBuf> {
    let ours = |p: &PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("punktfunk-plugin-plugover-"));
    fs::read_dir(vendor).into_iter().flatten().flatten().map(|e| e.path()).filter(ours)
}

/// Removes the plugin's files from earlier versions, once punktfunk has the one at `now`.
fn drop_old_plugins(now: &Path) {
    for old in now.parent().into_iter().flat_map(plugin_files).filter(|p| p != now) {
        let _ = fs::remove_file(old);
    }
}

/// Whether `path` is the binary running now, which cannot (Windows) or need not be copied over.
pub fn is_me(path: &Path) -> bool {
    let me = std::env::current_exe().and_then(fs::canonicalize).ok();
    me.is_some() && fs::canonicalize(path).ok() == me
}

/// Checks that a release's SHA256SUMS was signed with Plugover's release key.
fn check_signature(sums: &[u8], sig: &[u8]) -> Result<()> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let key: [u8; 32] = hex::decode(RELEASE_KEY)?.try_into().expect("32 bytes");
    let key = VerifyingKey::from_bytes(&key).expect("a valid release key");
    let sig = Signature::from_slice(sig).map_err(|_| anyhow::anyhow!("the release's signature is malformed"))?;
    key.verify_strict(sums, &sig).map_err(|_| anyhow::anyhow!("the release is not signed with Plugover's key; nothing was installed"))
}

/// Checks a downloaded file against its pinned SHA-256.
pub fn check_sha256(path: &Path, want: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got = hex::encode(h.finalize());
    anyhow::ensure!(got == want, "{} does not match its checksum (got {got}); nothing from it was installed", path.display());
    Ok(())
}

pub fn next_steps_host() {
    let paired = crate::hostd::call(&crate::endpoint(), &crate::hostd::Request::Status)
        .is_ok_and(|v| v["relays"].as_array().is_some_and(|r| !r.is_empty()));
    let what = if paired { "to choose the devices that connect by themselves" } else { "and pair with your sender" };
    println!("\n  {} open {} from the app menu, or run {}, {what}.", paint(DIM, "Next:"), paint(BOLD, "Plugover"), cmd("plugover open"));
}

/// Lines and steps that make Sunshine and its forks tell the host daemon about their streams.
/// Run after the daemon is up: each hooked host is announced to it right away.
pub fn hook_streaming_hosts(found: &Found, bin: &Path, lines: &mut Vec<Line>, steps: &mut Vec<(String, Action)>) {
    for h in &found.sunshine {
        let title = h.title();
        match fs::read_to_string(&h.config) {
            Ok(conf) if crate::sunshine::hooked(&conf) => {
                lines.push(line(Mark::Ok, format!("{title} streams"), "followed through its prep commands"));
                let h = h.clone();
                steps.push((format!("Following {title} streams"), Box::new(move || {
                    crate::sunshine::announce(&h);
                    Ok(())
                })));
            }
            Ok(_) => {
                lines.push(line(
                    Mark::Todo,
                    format!("Follow {title} streams"),
                    format!("adds a prep command to {} (a copy stays next to it); restart {title} afterwards", h.config.display()),
                ));
                let (h, bin) = (h.clone(), bin.to_path_buf());
                steps.push((
                    format!("Adding Plugover to {title}'s prep commands"),
                    Box::new(move || {
                        crate::sunshine::hook(&h, &bin, true)?;
                        crate::sunshine::announce(&h);
                        Ok(())
                    }),
                ));
            }
            Err(e) => lines.push(line(Mark::Warn, format!("{title} found"), format!("cannot read {}: {e}", h.config.display()))),
        }
    }
}

/// Takes Plugover's prep commands out of every Sunshine-family config here.
pub fn unhook_streaming_hosts() {
    for h in crate::sunshine::find() {
        if let Err(e) = crate::sunshine::hook(&h, Path::new(""), false) {
            eprintln!("  could not take Plugover out of {}: {e:#}", h.config.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_leaves_one_plugin_file_and_what_is_not_ours() {
        let dir = std::env::temp_dir().join(format!("plugover-plugins-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let now = dir.join(plugin_file());
        for name in ["punktfunk-plugin-plugover-0.1.1.tgz", "punktfunk-plugin-other-1.0.0.tgz"] {
            fs::write(dir.join(name), "").unwrap();
        }
        fs::write(&now, "").unwrap();
        drop_old_plugins(&now);
        assert_eq!(plugin_files(&dir).collect::<Vec<_>>(), [now]);
        assert!(dir.join("punktfunk-plugin-other-1.0.0.tgz").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_build_between_releases_counts_as_the_one_it_follows() {
        assert!(newer("0.10.0", "0.9.0+abc1234") && !newer("0.9.0+abc1234", "0.9.0") && !newer("0.9.0", "0.9.0+abc1234"));
        assert!(newer("0.9.1", "0.9.0") && !newer("0.9.0", "0.10.0"));
    }

    #[test]
    fn releases_must_be_signed_with_the_release_key() {
        let sums = b"abc  plugover-9.9.9-linux-x86_64\n";
        // Made with: openssl pkeyutl -sign -inkey <release key> -rawin -in <sums>
        let sig = hex::decode(
            "a39fd7a6f819be4d94eae718f194786cdf2854fa5643ca4fa19b59948021a5ffb39656562689a5b4a0935c658ffb6dd362f022c0c216cdc303a99fb37cbfa903",
        )
        .unwrap();
        check_signature(sums, &sig).unwrap();
        assert!(check_signature(b"abd  plugover-9.9.9-linux-x86_64\n", &sig).is_err(), "changed checksums");
        assert!(check_signature(sums, &sig[1..]).is_err());
    }

    #[test]
    fn networks_are_checked() {
        assert_eq!(networks("192.168.1.0/24, 10.0.0.0/8").unwrap(), ["192.168.1.0/24", "10.0.0.0/8"]);
        assert_eq!(networks("192.168.1.50").unwrap(), ["192.168.1.50"]);
        assert!(networks("192.168.1.0/33").is_err());
        assert_eq!(networks(TAILSCALE).unwrap(), ["100.64.0.0/10", "fd7a:115c:a1e0::/48"]);
        assert_eq!(networks("0.0.0.0/0,::/0").unwrap(), ["0.0.0.0/0", "::/0"]);
        assert!(networks("fd00::/129").is_err());
        assert!(networks("lan; rm -rf /").is_err());
        assert!(networks(" ").is_err());
    }

    #[test]
    fn what_was_opened_is_known_later() {
        let text = |s: &str| s.split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
        let old = Opened::parse("ufw 192.168.1.0/24 10.0.0.0/24 100.64.0.0/10 fd7a:115c:a1e0::/48\n");
        assert_eq!((old.firewall.as_str(), &old.lan, &old.remote), ("ufw", &text("192.168.1.0/24 10.0.0.0/24"), &text("100.64.0.0/10 fd7a:115c:a1e0::/48")));
        assert!(old.has_tailscale() && !old.to_all());
        assert!(Opened::parse("firewalld 192.168.1.0/24 0.0.0.0/0 ::/0\n").has_tailscale());

        let own = Opened { firewall: "nftables".into(), lan: text("192.168.1.0/24"), remote: text("10.8.0.0/24") };
        assert_eq!(Opened::parse(&own.text()), own);
        let ctx = |remote: Option<&str>| Ctx { interactive: false, args: Args { remote: remote.map(str::to_string), ..Default::default() } };
        assert_eq!(remote_networks(&ctx(None), &Some(own.clone())).unwrap(), text("10.8.0.0/24"), "an update keeps them");
        assert_eq!(remote_networks(&ctx(Some("10.9.0.0/24")), &Some(own.clone())).unwrap(), text("10.9.0.0/24"));
        assert!(remote_networks(&ctx(Some("none")), &Some(own.clone())).unwrap().is_empty());
        assert!(!own.has_tailscale());
        let more = own.and_tailscale();
        assert_eq!(more.remote, text("10.8.0.0/24 100.64.0.0/10 fd7a:115c:a1e0::/48"));
        assert!(more.has_tailscale());
    }

    #[test]
    fn uninstall_removes_the_named_role_or_all() {
        let found = |relay: bool, host: bool| Found {
            lines: Vec::new(),
            punktfunk: false,
            sunshine: Vec::new(),
            relay: relay.then(|| "0.5.1".into()),
            host: host.then(|| "0.5.1".into()),
        };
        let ctx = |relay: bool, host: bool| Ctx { interactive: false, args: Args { uninstall: true, relay, host, ..Default::default() } };
        assert_eq!(ctx(false, false).removing(&found(true, true)).unwrap(), (true, true));
        assert_eq!(ctx(true, false).removing(&found(true, true)).unwrap(), (true, false));
        assert_eq!(ctx(false, true).removing(&found(true, true)).unwrap(), (false, true));
        assert_eq!(ctx(false, false).removing(&found(false, true)).unwrap(), (false, true));
        assert!(ctx(true, false).removing(&found(false, true)).is_err(), "no sender to remove");
        assert!(ctx(false, false).removing(&found(false, false)).is_err());
    }
}
