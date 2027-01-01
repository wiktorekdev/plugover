//! Setup on Linux: systemd services, kernel modules and the firewall. Root steps go through
//! `sudo -n` after one `sudo -v` up front, so a password is asked once and never under a spinner.

use super::*;
use crate::term::{GOOD, cmd};
use anstream::println;
use std::os::unix::fs::MetadataExt;

const RELAY_BIN: &str = "/usr/local/bin/plugover";
/// SteamOS keeps /usr read-only and replaces it on every update, so there the binary lives with
/// the relay's state.
const RELAY_BIN_STEAMOS: &str = "/var/lib/plugover/plugover";
/// Where distribution packages (AUR, .deb) put the binary; setup then uses it in place.
const PACKAGED: &str = "/usr/bin/plugover";
const UPDATE_UNIT: &str = "/etc/systemd/system/plugover-relay-update.service";
const RELAY_UNIT: &str = "/etc/systemd/system/plugover-relay.service";
const RELAY_STATE: &str = "/var/lib/plugover";
/// What setup opened in the firewall, so uninstall removes exactly that.
const FIREWALL_RECORD: &str = "/var/lib/plugover/firewall";
/// Lets the logged-in user recreate a relay's Bluetooth devices through /dev/uhid.
const UHID_RULE: &str = "/etc/udev/rules.d/70-plugover-uhid.rules";
/// Lets the logged-in user read keyboards and mice from a relay, to pass them into a stream's own
/// screen (a headless gamescope).
const INPUT_RULE: &str = "/etc/udev/rules.d/70-plugover-input.rules";
/// Lets the `plugover` group plug devices in, where punktfunk's rule does not do it for its group.
const VHCI_RULE: &str = "/etc/udev/rules.d/70-plugover-vhci.rules";
const HOST_RULES: [&str; 3] = [UHID_RULE, VHCI_RULE, INPUT_RULE];
/// punktfunk-host's packaged rule, which gives the `punktfunk` group vhci-hcd.
const PUNKTFUNK_RULE: &str = "/usr/lib/udev/rules.d/60-punktfunk.rules";
/// The receiver that hands devices on over its USB cable. It runs as root, which making a USB device
/// takes, and so has its own places.
const CABLE_UNIT: &str = "/etc/systemd/system/plugover-cable.service";
pub const CABLE_STATE: &str = "/var/lib/plugover-cable";
pub const CABLE_SOCKET: &str = "/run/plugover-cable/api.sock";
const PI_CONFIG: &str = "/boot/firmware/config.txt";
/// What makes the USB-C port of a Raspberry Pi the device's end of a cable.
const PI_PORT: &str = "# Plugover: USB-C as the device's end of a cable\n[all]\ndtoverlay=dwc2,dr_mode=peripheral\n";
const NFT_CONF: &str = "/etc/nftables.conf";
const ZSH_COMPLETION: &str = "/usr/local/share/zsh/site-functions/_plugover";
const VHCI: &str = "/sys/devices/platform/vhci_hcd.0";
const PORT: u16 = crate::proto::DEFAULT_PORT;
const DESKTOP_ENTRY: &str = include_str!("../../data/plugover.desktop");

fn packaged() -> bool {
    is_me(Path::new(PACKAGED))
}

fn own_relay_bin() -> &'static str {
    if os_id().as_deref() == Some("steamos") { RELAY_BIN_STEAMOS } else { RELAY_BIN }
}

fn relay_bin() -> &'static str {
    if packaged() { PACKAGED } else { own_relay_bin() }
}

fn os_id() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    text.lines().find_map(|l| l.strip_prefix("ID=").map(|v| v.trim_matches('"').to_string()))
}

/// The receiver here is one for the cable.
pub fn cable() -> bool {
    Path::new(CABLE_UNIT).exists()
}

fn host_bin() -> PathBuf {
    if packaged() { PACKAGED.into() } else { crate::home().join(".local/bin/plugover") }
}

/// The binary an installed unit runs.
fn unit_bin(unit: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(unit).ok()?;
    let exec = text.lines().find_map(|l| l.strip_prefix("ExecStart="))?.split_whitespace().next()?;
    Some(PathBuf::from(exec.replace("%h", &crate::home().to_string_lossy())))
}

pub fn os_name() -> String {
    fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "Linux".into())
}

/// Shows the service's log through journalctl.
pub fn logs(role: Role, follow: bool, lines: usize) -> Result<()> {
    let mut c = Command::new("journalctl");
    match role {
        Role::Relay => c.args(["-u", "plugover-relay"]),
        _ if cable() => c.args(["-u", "plugover-cable"]),
        _ => c.args(["--user", "-u", "plugover-host"]),
    };
    c.args(["--no-pager", "-o", "short-iso", "-n", &lines.to_string()]);
    if follow {
        c.arg("-f");
    }
    let status = c.status().context("running journalctl")?;
    anyhow::ensure!(status.success(), "journalctl could not show the log (for the sender's, you may need sudo or the systemd-journal group)");
    Ok(())
}

/// Which roles are installed here.
pub fn installed() -> (bool, bool) {
    (Path::new(RELAY_UNIT).exists(), host_unit().exists() || cable())
}

pub fn service_binary(relay: bool) -> Option<PathBuf> {
    if relay && !Path::new(UPDATE_UNIT).is_file() { return None; }
    let (unit, bin) = if relay { (PathBuf::from(RELAY_UNIT), PathBuf::from(own_relay_bin())) } else { (host_unit(), host_bin()) };
    (unit_bin(&unit).as_ref() == Some(&bin) && is_me(&bin)).then_some(bin)
}

pub fn is_packaged() -> bool {
    packaged()
}

fn user_units() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| crate::home().join(".config")).join("systemd/user")
}

/// Where bash, zsh and fish find tab completion: for everyone, or for you alone (zsh has no
/// such place). A package ships its own in /usr/share.
fn completion_files(everyone: bool) -> Vec<(clap_complete::Shell, PathBuf)> {
    use clap_complete::Shell::{Bash, Fish, Zsh};
    if everyone {
        return vec![
            (Bash, "/usr/local/share/bash-completion/completions/plugover".into()),
            (Zsh, ZSH_COMPLETION.into()),
            (Fish, "/usr/local/share/fish/vendor_completions.d/plugover.fish".into()),
        ];
    }
    let xdg = |var: &str, or: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| crate::home().join(or));
    vec![
        (Bash, xdg("XDG_DATA_HOME", ".local/share").join("bash-completion/completions/plugover")),
        (Fish, xdg("XDG_CONFIG_HOME", ".config").join("fish/completions/plugover.fish")),
    ]
}

/// A nicety: a place it cannot write (SteamOS keeps /usr read-only) goes to the log, not in the
/// way of the install.
fn add_completion(everyone: bool) -> Result<()> {
    if packaged() {
        return Ok(());
    }
    let everyone = everyone && os_id().as_deref() != Some("steamos");
    for (shell, path) in completion_files(everyone) {
        let text = String::from_utf8(crate::completion(shell))?;
        let wrote = if everyone {
            root_write(&path.to_string_lossy(), &text)
        } else {
            fs::create_dir_all(path.parent().context("completion path has no parent")?).and_then(|_| fs::write(&path, text)).map_err(Into::into)
        };
        if let Err(e) = wrote {
            log(&format!("tab completion for {shell} not written to {}: {e:#}", path.display()));
        }
    }
    Ok(())
}

fn remove_completion(everyone: bool) -> Result<()> {
    let files: Vec<String> = completion_files(everyone).into_iter().map(|(_, p)| p.to_string_lossy().into_owned()).collect();
    if everyone {
        let mut args = vec!["-f"];
        args.extend(files.iter().map(String::as_str));
        return root("rm", &args).map(drop);
    }
    files.iter().for_each(|f| drop(fs::remove_file(f)));
    Ok(())
}

fn host_unit() -> PathBuf {
    user_units().join("plugover-host.service")
}

fn plugin_vendor() -> PathBuf {
    crate::home().join(".config/punktfunk/plugins/vendor")
}

/// The host daemon may read a relay's keyboards and mice, to pass them into a stream's own screen.
pub fn input_readable() -> bool {
    user_in_group("input") || Path::new(INPUT_RULE).exists()
}

pub fn firewall_record() -> PathBuf {
    FIREWALL_RECORD.into()
}

/// punktfunk is here without our plugin, so its streams go unseen: it came after Plugover's setup.
pub fn punktfunk_lacks_plugin() -> bool {
    super::plugin_files(&plugin_vendor()).next().is_none() && probe("punktfunk-host", &["--version"]).is_some()
}

pub fn is_root() -> bool {
    fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

fn root(program: &str, args: &[&str]) -> Result<String> {
    if is_root() { exec(Command::new(program).args(args)) } else { exec(Command::new("sudo").arg("-n").arg(program).args(args)) }
}

fn root_write(path: &str, contents: &str) -> Result<()> {
    if let Some(dir) = Path::new(path).parent() {
        root("mkdir", &["-p", &dir.to_string_lossy()])?;
    }
    let mut tee = if is_root() { Command::new("tee") } else { Command::new("sudo") };
    if !is_root() {
        tee.args(["-n", "tee"]);
    }
    exec_with(tee.arg(path), Some(contents.as_bytes())).map(drop)
}

fn root_read(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().or_else(|| root("cat", &[path]).ok())
}

pub fn prepare(_args: &Args) -> Result<()> {
    Ok(())
}

/// Nothing here waits for a restart.
#[cfg(all(feature = "window", any(test, debug_assertions)))]
pub fn remind() {}

pub fn get_root() -> Result<()> {
    if is_root() {
        return Ok(());
    }
    probe("sudo", &["--version"]).context("this needs root and sudo is not installed; run setup as root")?;
    println!("\n  {}", paint(DIM, "Some steps need root; sudo may ask for your password."));
    let ok = Command::new("sudo").arg("-v").status().is_ok_and(|s| s.success());
    anyhow::ensure!(
        ok,
        if stdin().is_terminal() { "sudo was refused" } else { "sudo needs a terminal to ask for your password; run setup from one, or as root" }
    );
    Ok(())
}

fn has_module(name: &str) -> bool {
    // Debian keeps modinfo where programs of an ordinary user are not looked for.
    Path::new("/sys/module").join(name.replace('-', "_")).exists() || ["modinfo", "/usr/sbin/modinfo", "/sbin/modinfo"].iter().any(|p| probe(p, &[name]).is_some())
}

#[derive(Clone, Copy, PartialEq)]
enum Firewall {
    None,
    Firewalld,
    Ufw,
    Nftables,
}

/// Whether ufw blocks here. Its service does not say: Ubuntu runs it also while ufw is turned off, and
/// on Debian it stays stopped until the next boot after ufw was turned on. `ufw status` refuses an
/// ordinary user. Its settings stay when it is uninstalled, so the program has to be there too.
fn ufw_on() -> bool {
    ["/usr/sbin/ufw", "/usr/bin/ufw"].iter().any(|p| Path::new(p).exists()) && fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|c| ufw_enabled(&c))
}

fn ufw_enabled(conf: &str) -> bool {
    conf.lines().filter_map(|l| l.trim().strip_prefix("ENABLED=")).next_back().is_some_and(|v| v.trim_matches('"').eq_ignore_ascii_case("yes"))
}

impl Firewall {
    fn detect() -> Self {
        let active = |unit: &str| Command::new("systemctl").args(["is-active", "-q", unit]).status().is_ok_and(|s| s.success());
        if active("firewalld") {
            Self::Firewalld
        } else if ufw_on() {
            Self::Ufw
        } else if active("nftables") {
            Self::Nftables
        } else {
            Self::None
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Firewalld => "firewalld",
            Self::Ufw => "ufw",
            Self::Nftables => "nftables",
        }
    }

    fn parse(name: &str) -> Self {
        [Self::Firewalld, Self::Ufw, Self::Nftables].into_iter().find(|f| f.name() == name).unwrap_or(Self::None)
    }
}

/// The local network, from the default route's interface.
fn guess_lan() -> String {
    let dev = probe("ip", &["route", "show", "default"]).and_then(|l| l.split_whitespace().skip_while(|w| *w != "dev").nth(1).map(str::to_string));
    dev.and_then(|d| probe("ip", &["-o", "-4", "route", "show", "dev", &d, "scope", "link"]))
        .and_then(|l| l.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "192.168.1.0/24".into())
}

pub fn detect() -> Result<Found> {
    let os = os_name();
    let systemd = probe("systemctl", &["--version"]).map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" "));
    let punktfunk = probe("punktfunk-host", &["--version"]).and_then(|l| l.split_whitespace().nth(1).map(str::to_string));
    let relay = unit_bin(Path::new(RELAY_UNIT)).and_then(|b| version_of(&b));
    let host = unit_bin(&host_unit()).or_else(|| unit_bin(Path::new(CABLE_UNIT))).and_then(|b| version_of(&b));

    let mut lines = vec![line(Mark::Ok, os, format!("{}{}", std::env::consts::ARCH, systemd.as_ref().map(|s| format!(" · {s}")).unwrap_or_default()))];
    // Installed is not enough: containers and WSL often have systemctl without systemd running.
    if systemd.is_none() || !Path::new("/run/systemd/system").is_dir() {
        bail!("Plugover runs as a systemd service, and systemd is not running here");
    }
    let sunshine = crate::sunshine::find();
    lines.push(match &punktfunk {
        Some(v) => line(Mark::Ok, format!("punktfunk-host {v}"), ""),
        None if sunshine.is_empty() => line(Mark::Todo, "punktfunk-host", "not found"),
        None => line(Mark::Ok, "punktfunk-host", "not here"),
    });
    for h in &sunshine {
        lines.push(line(Mark::Ok, h.title(), h.config.display().to_string()));
    }
    for (role, v) in [("sender", &relay), ("receiver", &host)] {
        if let Some(v) = v {
            lines.push(line(Mark::Ok, format!("Plugover {role} {v}"), "installed"));
        }
    }
    if relay.is_none() && host.is_none() {
        lines.push(line(Mark::Todo, "Plugover", "not installed"));
    }
    Ok(Found { lines, punktfunk: punktfunk.is_some(), sunshine, relay, host })
}

pub fn plan(role: Role, found: &Found, ctx: &Ctx) -> Result<Plan> {
    match role {
        Role::Relay => plan_relay(found, ctx),
        Role::Host if ctx.args.cable || cable() => plan_cable(found),
        Role::Host => plan_host(found),
        Role::Uninstall => plan_uninstall(found, ctx),
    }
}

fn install_line(installed: &Option<String>, what: &str, detail: &str) -> Line {
    match installed {
        Some(v) if v == VERSION => line(Mark::Todo, format!("Reinstall the {what} {VERSION}"), "already this version"),
        Some(v) => line(Mark::Todo, format!("Update the {what}"), format!("{v} → {VERSION}")),
        None => line(Mark::Todo, format!("Install the {what} {VERSION}"), detail),
    }
}

/// Copies this binary into place; nothing to do when it already runs from there.
fn install_self(target: &Path, as_root: bool) -> Result<()> {
    if is_me(target) {
        return Ok(());
    }
    let put = |from: &Path, to: &Path| {
        let (from, to) = (from.to_string_lossy(), to.to_string_lossy());
        let args = ["-Dm755", from.as_ref(), to.as_ref()];
        if as_root { root("install", &args).map(drop) } else { exec(Command::new("install").args(args)).map(drop) }
    };
    if worth_keeping(target) && !is_me(&previous(target)) {
        put(target, &previous(target))?;
    }
    put(&std::env::current_exe()?, target)
}

pub fn binary(role: Role) -> PathBuf {
    if role == Role::Relay || cable() { relay_bin().into() } else { host_bin() }
}

/// Removes a file of ours, whoever owns it.
pub fn delete(file: &Path) {
    if file.exists() && fs::remove_file(file).is_err() {
        let _ = root("rm", &["-f", &file.to_string_lossy()]);
    }
}

/// One file per module, so each role removes only its own.
fn modules_file(name: &str) -> String {
    format!("/etc/modules-load.d/plugover-{name}.conf")
}

/// Loads `name` now and at every boot, with `tls` alongside where this kernel has it, so the
/// kernel encrypts USB traffic itself.
fn load_module(name: &str) -> Result<()> {
    root("modprobe", &[name])?;
    let tls = has_module("tls") && root("modprobe", &["tls"]).is_ok();
    root_write(&modules_file(name), &if tls { format!("{name}\ntls\n") } else { format!("{name}\n") })
}

fn tls_loaded() -> bool {
    Path::new("/sys/module/tls").exists() || !has_module("tls")
}

/// Our file loads `name`, and tls where there is one, at every boot.
fn loads_at_boot(name: &str) -> bool {
    let wanted = |c: &str, m: &str| c.lines().any(|l| l.trim() == m);
    fs::read_to_string(modules_file(name)).is_ok_and(|c| wanted(&c, name) && (!has_module("tls") || wanted(&c, "tls")))
}

// --- Relay -------------------------------------------------------------------------------------

const RELAY_SERVICE: &str = "[Unit]
Description=Plugover sender: lends USB devices to paired receivers
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=@BIN@ relay
Restart=on-failure
RestartSec=2
StateDirectory=plugover
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
NoNewPrivileges=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK

[Install]
WantedBy=multi-user.target
";

// The network-facing service never needs write access to /usr/local/bin.
const UPDATE_SERVICE: &str = "[Unit]
Description=Install a signed Plugover release on this sender

[Service]
Type=oneshot
ExecStart=@BIN@ update --relay-job
TimeoutStartSec=12min
StateDirectory=plugover
ProtectSystem=strict
ReadWritePaths=@DIR@
ProtectHome=true
PrivateTmp=true
NoNewPrivileges=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
";

fn plan_relay(found: &Found, ctx: &Ctx) -> Result<Plan> {
    if !has_module("usbip-host") {
        bail!("this kernel has no usbip-host module, which the sender needs (some distros ship it in a separate linux-*-extra or usbip package)");
    }
    let mut lines = vec![install_line(&found.relay, "sender", &format!("{}, systemd service", relay_bin()))];
    let loaded = Path::new("/sys/bus/usb/drivers/usbip-host").is_dir();
    lines.push(if loaded && tls_loaded() {
        line(Mark::Ok, "usbip-host and tls", "loaded")
    } else {
        line(Mark::Todo, "Load usbip-host and tls", "now and at every boot; tls lets the kernel encrypt")
    });
    let firewall = Firewall::detect();
    let before = Opened::read();
    let lan = match (firewall, &ctx.args.lan) {
        (Firewall::None, _) => None,
        (_, Some(l)) => Some(networks(l)?),
        _ => {
            let known = before.as_ref().map(|o| o.lan.join(",")).filter(|l| !l.is_empty()).unwrap_or_else(guess_lan);
            Some(networks(&ctx.ask("Let receivers in from which networks? (comma-separated)", &known)?)?)
        }
    };
    let remote = if lan.is_some() { remote_networks(ctx, &before)? } else { Vec::new() };
    match &lan {
        None => lines.push(line(Mark::Ok, "Firewall", format!("none running, port {PORT} is reachable"))),
        Some(l) => lines.push(line(Mark::Todo, format!("Open TCP {PORT} and mDNS in {}", firewall.name()), format!("for {}", l.join(", ")))),
    }
    if !remote.is_empty() {
        lines.push(line(Mark::Todo, format!("Open TCP {PORT} in {}", firewall.name()), format!("for {}", remote.join(", "))));
    }
    if open_to_all(&remote) {
        lines.push(line(Mark::Warn, "Any address on the internet can reach the sender", "it still pairs only with receivers that have the code"));
    }
    let new_code = found.relay.is_none() || (ctx.interactive && !ctx.args.yes && ctx.confirm("Print a new pairing code at the end?", false)?);
    if new_code {
        lines.push(line(Mark::Todo, "Print a pairing code", "you type it on the receiver"));
    }

    let mut steps: Vec<(String, Action)> = vec![
        (format!("Installing plugover {VERSION}"), Box::new(|| install_self(Path::new(relay_bin()), true))),
        ("Adding tab completion".into(), Box::new(|| add_completion(true))),
        ("Loading usbip-host".into(), Box::new(|| load_module("usbip-host"))),
        ("Starting the sender service".into(), Box::new(start_relay)),
    ];
    if found.host.is_none() && has_desktop() && !packaged() {
        lines.push(line(Mark::Todo, "Add Plugover to the app menu", "its window chooses what this sender shares"));
        steps.push(("Adding Plugover to the app menu".into(), Box::new(|| add_launcher(true))));
    }
    if let Some(lan) = lan {
        let all = [&lan[..], &remote].concat().join(", ");
        steps.push((format!("Opening the firewall for {all}"), Box::new(move || open_firewall(firewall, &lan, &remote))));
    }
    steps.push(("Checking that the sender answers".into(), Box::new(|| wait_for("the sender", relay_answers))));

    let after: Action = Box::new(move || {
        if new_code {
            let bin = relay_bin();
            let status = if is_root() { Command::new(bin).arg("code").status() } else { Command::new("sudo").args(["-n", bin, "code"]).status() };
            anyhow::ensure!(status.is_ok_and(|s| s.success()), "could not open pairing; run `sudo plugover code`");
        } else {
            ok("The sender is up to date", "pairings are kept");
        }
        println!("\n  {} on the receiver, open Plugover, or run {}.", paint(DIM, "Next:"), cmd("plugover pair"));
        Ok(())
    });
    Ok(Plan { lines, notices: Vec::new(), steps, root: true, after })
}

fn start_relay() -> Result<()> {
    // A relay started by hand would hold the port. The pattern matches neither sudo's own command
    // line nor relay-bridge, which a window may have asked for this.
    let _ = root("pkill", &["-f", "^[^ ]*plugover relay( |$)"]);
    if !packaged() {
        let dir = Path::new(relay_bin()).parent().unwrap().to_string_lossy();
        root_write(UPDATE_UNIT, &UPDATE_SERVICE.replace("@BIN@", relay_bin()).replace("@DIR@", &dir))?;
    } else {
        root("rm", &["-f", UPDATE_UNIT])?;
    }
    root_write(RELAY_UNIT, &RELAY_SERVICE.replace("@BIN@", relay_bin()))?;
    root("systemctl", &["daemon-reload"])?;
    root("systemctl", &["enable", "plugover-relay"])?;
    root("systemctl", &["restart", "plugover-relay"]).map(drop)
}

/// TCP 7275 for every network, mDNS only for the LAN: hosts further away cannot find the relay
/// by it anyway, and it would tell anyone there what runs here.
fn openings<'a>(lan: &'a [String], remote: &'a [String]) -> impl Iterator<Item = (&'a str, bool)> {
    lan.iter().map(|n| (n.as_str(), true)).chain(remote.iter().map(|n| (n.as_str(), false)))
}

fn family(network: &str) -> &'static str {
    if network.contains(':') { "ipv6" } else { "ipv4" }
}

fn firewalld_rules(network: &str, mdns: bool) -> Vec<String> {
    let f = family(network);
    let mut rules = vec![format!("rule family={f} source address={network} port port={PORT} protocol=tcp accept")];
    if mdns {
        rules.push(format!("rule family={f} source address={network} service name=mdns accept"));
    }
    rules
}

/// The nftables rules, in the form `nft list` prints them.
fn nft_rules(lan: &[String], remote: &[String]) -> Vec<String> {
    let mut rules = Vec::new();
    for (network, mdns) in openings(lan, remote) {
        let saddr = if family(network) == "ipv6" { "ip6 saddr" } else { "ip saddr" };
        rules.push(format!("tcp dport {PORT} {saddr} {network} accept comment \"plugover\""));
        if mdns {
            rules.push(format!("udp dport 5353 {saddr} {network} accept comment \"plugover\""));
        }
    }
    rules
}

fn open_firewall(firewall: Firewall, lan: &[String], remote: &[String]) -> Result<()> {
    root("mkdir", &["-p", RELAY_STATE])?;
    // A run before may have opened it for other networks; only the record knows those rules.
    let _ = close_firewall();
    root_write(FIREWALL_RECORD, &Opened { firewall: firewall.name().into(), lan: lan.into(), remote: remote.into() }.text())?;
    match firewall {
        Firewall::None => {}
        Firewall::Firewalld => {
            for rule in openings(lan, remote).flat_map(|(n, mdns)| firewalld_rules(n, mdns)) {
                root("firewall-cmd", &["-q", "--permanent", &format!("--add-rich-rule={rule}")])?;
            }
            root("firewall-cmd", &["-q", "--reload"])?;
        }
        Firewall::Ufw => {
            for (network, mdns) in openings(lan, remote) {
                root("ufw", &["allow", "from", network, "to", "any", "port", &PORT.to_string(), "proto", "tcp", "comment", "plugover"])?;
                if mdns {
                    root("ufw", &["allow", "from", network, "to", "any", "port", "5353", "proto", "udp", "comment", "plugover"])?;
                }
            }
        }
        Firewall::Nftables => open_nftables(&nft_rules(lan, remote))?,
    }
    Ok(())
}

fn open_nftables(rules: &[String]) -> Result<()> {
    let chain = root("nft", &["list", "chain", "inet", "filter", "input"])
        .context("there is no nftables 'inet filter input' chain; open TCP 7275 and UDP 5353 yourself")?;
    for rule in rules.iter().filter(|r| !chain.contains(r.as_str())) {
        let mut args = vec!["insert", "rule", "inet", "filter", "input"];
        args.extend(rule.split(' '));
        root("nft", &args)?;
    }
    // The live rules are gone after a reboot; the config keeps them.
    let Some(conf) = root_read(NFT_CONF) else { return Ok(()) };
    if conf.contains("comment \"plugover\"") {
        return Ok(());
    }
    let added = with_nft_rules(&conf, rules).context("could not find the input hook in /etc/nftables.conf")?;
    root_write(&format!("{NFT_CONF}.plugover-backup"), &conf)?;
    root_write(NFT_CONF, &added)?;
    if let Err(e) = root("nft", &["-c", "-f", NFT_CONF]) {
        root_write(NFT_CONF, &conf)?;
        return Err(e.context("the changed /etc/nftables.conf did not check out, so it was left as it was"));
    }
    Ok(())
}

/// The config with our rules right after the input hook of `inet filter`, the chain the live
/// rules went into, so nothing earlier in it can drop the traffic.
fn with_nft_rules(conf: &str, rules: &[String]) -> Option<String> {
    let mut out = String::new();
    let (mut done, mut in_filter) = (false, false);
    for l in conf.lines() {
        out.push_str(l);
        out.push('\n');
        if l.trim_start().starts_with("table ") {
            in_filter = l.split_whitespace().take(3).eq(["table", "inet", "filter"]);
        }
        if !done && in_filter && l.contains("hook input") {
            for rule in rules {
                out.push_str(&format!("    {rule}\n"));
            }
            done = true;
        }
    }
    done.then_some(out)
}

fn close_firewall() -> Result<()> {
    let Some(record) = root_read(FIREWALL_RECORD) else { return Ok(()) };
    let mut words = record.split_whitespace();
    let firewall = Firewall::parse(words.next().unwrap_or_default());
    match firewall {
        Firewall::None => {}
        Firewall::Firewalld => {
            // Removing a rule that is not there (mDNS for a remote network) fails harmlessly.
            for rule in words.flat_map(|n| firewalld_rules(n, true)) {
                let _ = root("firewall-cmd", &["-q", "--permanent", &format!("--remove-rich-rule={rule}")]);
            }
            root("firewall-cmd", &["-q", "--reload"])?;
        }
        Firewall::Ufw => {
            // By the rule itself rather than its number: `ufw status` lists no numbers while ufw
            // is turned off, and the rules would stay for when it is turned on. Removing one that
            // is not there (mDNS for a remote network) only says so.
            let port = PORT.to_string();
            for network in words {
                root("ufw", &["--force", "delete", "allow", "from", network, "to", "any", "port", &port, "proto", "tcp"])?;
                root("ufw", &["--force", "delete", "allow", "from", network, "to", "any", "port", "5353", "proto", "udp"])?;
            }
        }
        Firewall::Nftables => {
            if let Ok(chain) = root("nft", &["-a", "list", "chain", "inet", "filter", "input"]) {
                for l in chain.lines().filter(|l| l.contains("comment \"plugover\"")) {
                    if let Some(handle) = l.rsplit("handle ").next() {
                        root("nft", &["delete", "rule", "inet", "filter", "input", "handle", handle.trim()])?;
                    }
                }
            }
            if let Some(conf) = root_read(NFT_CONF) {
                let kept: String = conf.lines().filter(|l| !l.contains("comment \"plugover\"")).map(|l| format!("{l}\n")).collect();
                root_write(NFT_CONF, &kept)?;
            }
        }
    }
    Ok(())
}

// --- Host --------------------------------------------------------------------------------------

const HOST_SERVICE: &str = "[Unit]
Description=Plugover receiver: connects devices from its senders
After=network-online.target

[Service]
ExecStart=@BIN@ host
Restart=on-failure
RestartSec=2

[Install]
WantedBy=default.target
";

/// By the system's own list: this process keeps the groups it started with.
fn user_in_group(group: &str) -> bool {
    probe("id", &["-un"]).and_then(|me| probe("id", &["-nG", &me])).is_some_and(|g| g.split_whitespace().any(|x| x == group))
}

/// Applies a rule just written to the devices there. By itself udev looks for changed rules only every
/// few seconds, and would miss one written right after another.
fn apply_rules(devices: &[&str]) -> Result<()> {
    root("udevadm", &["control", "--reload"])?;
    root("udevadm", &[&["trigger"], devices].concat()).map(drop)
}

/// Lets the logged-in user read a relay's keyboards and mice.
fn add_input_rule() -> Result<()> {
    root_write(
        INPUT_RULE,
        "# Plugover: the logged-in user may read keyboards and mice from a sender, to pass them into a\n\
         # stream's own screen (a headless gamescope) while the stream runs.\n\
         SUBSYSTEM==\"input\", KERNEL==\"event*\", DEVPATH==\"/devices/platform/vhci_hcd.*\", TAG+=\"uaccess\"\n\
         SUBSYSTEM==\"input\", KERNEL==\"event*\", DEVPATH==\"/devices/virtual/misc/uhid/*\", TAG+=\"uaccess\"\n",
    )?;
    // Only for what is plugged in from a relay now; later ones get it as they appear.
    for parent in ["/sys/devices/platform/vhci_hcd.0", "/sys/devices/virtual/misc/uhid"] {
        if Path::new(parent).is_dir() {
            let _ = apply_rules(&["--subsystem-match=input", &format!("--parent-match={parent}")]);
        }
    }
    Ok(())
}

/// Lets the logged-in user recreate a relay's Bluetooth devices.
fn add_uhid_rule() -> Result<()> {
    root("modprobe", &["uhid"])?;
    root_write(UHID_RULE, "# Plugover: the logged-in user may recreate a sender's Bluetooth devices.\nKERNEL==\"uhid\", TAG+=\"uaccess\"\n")?;
    apply_rules(&["--name-match=uhid"])
}

/// Lets the plugover group plug devices in.
fn add_vhci_rule() -> Result<()> {
    if probe("getent", &["group", "plugover"]).is_none() {
        root("groupadd", &["--system", "plugover"])?;
    }
    root_write(
        VHCI_RULE,
        "# Plugover: the plugover group may plug devices in through vhci-hcd (attach and detach).\n\
         ACTION==\"add\", SUBSYSTEM==\"platform\", KERNEL==\"vhci_hcd.*\", RUN+=\"/bin/sh -c 'chgrp plugover /sys%p/attach /sys%p/detach && chmod 0660 /sys%p/attach /sys%p/detach'\"\n",
    )?;
    // vhci_hcd is there already, so its add event has passed: apply the rule now.
    apply_rules(&["--action=add", "--subsystem-match=platform", "--sysname-match=vhci_hcd.*"])
}

/// The group that may plug devices in: punktfunk's where its udev rule gives it that, or our own.
fn vhci_group() -> &'static str {
    if Path::new(PUNKTFUNK_RULE).exists() && probe("getent", &["group", "punktfunk"]).is_some() { "punktfunk" } else { "plugover" }
}

/// Whether this user may plug devices in, by writing vhci-hcd's attach file.
fn may_plug_in() -> bool {
    fs::OpenOptions::new().write(true).open(Path::new(VHCI).join("attach")).is_ok()
}

/// Loaded by hand is not enough; they must come back after a reboot.
fn vhci_loaded() -> bool {
    Path::new(VHCI).is_dir() && tls_loaded() && loads_at_boot("vhci-hcd")
}

fn may_use_uhid() -> bool {
    fs::OpenOptions::new().write(true).open("/dev/uhid").is_ok()
}

/// What a receiver lacks here that takes root, as [`fix`] calls it.
#[cfg(feature = "window")]
fn host_needs() -> Vec<&'static str> {
    let group = vhci_group();
    let grouped = user_in_group(group) && (group != "plugover" || Path::new(VHCI_RULE).exists());
    [("vhci-hcd", vhci_loaded()), ("input", input_readable()), ("uhid", may_use_uhid()), ("plug-in", may_plug_in() || grouped)]
        .into_iter()
        .filter(|(_, there)| !there)
        .map(|(what, _)| what)
        .collect()
}

/// The installed program. A window runs from memory, so its own process does not say where.
#[cfg(feature = "window")]
pub fn program() -> PathBuf {
    let units = [host_unit(), RELAY_UNIT.into()];
    units.iter().filter_map(|u| unit_bin(u)).find(|b| b.exists()).or_else(|| std::env::current_exe().ok()).unwrap_or_else(|| "plugover".into())
}

/// Makes this computer a receiver too, for the window of a sender. The desktop asks for a password
/// once, for all of what takes root. Answers what is left to do.
#[cfg(feature = "window")]
pub fn add_host() -> Result<String> {
    anyhow::ensure!(has_module("vhci-hcd"), "this kernel has no vhci-hcd module, which the receiver needs");
    let needs = host_needs();
    if !needs.is_empty() {
        fix_as_root(&needs)?;
        // udev gives the rights a moment later.
        let start = Instant::now();
        while !host_needs().is_empty() && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(200));
        }
    }
    exec(Command::new(program()).args(["setup", "--receiver", "--yes"]))?;
    Ok(if needs.contains(&"plug-in") { "Log out and back in, then devices can be plugged in here." } else { "" }.into())
}

/// Takes one role away and leaves the other, for the window. Pairings and settings stay.
#[cfg(feature = "window")]
pub fn remove_role(role: Role) -> Result<()> {
    if role == Role::Relay {
        return as_root(&["setup", "--uninstall", "--sender", "--yes"]).map(drop);
    }
    if host_left_in_etc() {
        fix_as_root(&["rules"])?;
    }
    exec(Command::new(program()).args(["setup", "--uninstall", "--receiver", "--yes"])).map(drop)
}

/// Whether there is something for `remove_rules`, which takes root.
fn host_left_in_etc() -> bool {
    HOST_RULES.iter().any(|r| Path::new(r).exists()) || Path::new(&modules_file("vhci-hcd")).exists()
}

/// The receiver's udev rules, the group one of them is for, and its module at boot.
fn remove_rules() -> Result<()> {
    if !host_left_in_etc() {
        return Ok(());
    }
    let group = Path::new(VHCI_RULE).exists();
    root("rm", &[&["-f", &modules_file("vhci-hcd")][..], &HOST_RULES].concat())?;
    if group {
        // Members lose it at their next login; the files keep the group until the next boot.
        let _ = root("groupdel", &["plugover"]);
    }
    Ok(())
}

/// What the window's Fix buttons do, each as setup does it. The words go to the person who asked.
pub fn fix(what: &str) -> Result<&'static str> {
    match what {
        "usbip-host" | "vhci-hcd" => load_module(what)?,
        "tls" => {
            let role = if Path::new(RELAY_UNIT).exists() { "usbip-host" } else { "vhci-hcd" };
            load_module(role)?;
        }
        "relay" => {
            root("systemctl", &["enable", "plugover-relay"])?;
            root("systemctl", &["restart", "plugover-relay"])?;
            wait_for("the sender", relay_answers)?;
        }
        "uhid" => add_uhid_rule()?,
        "input" => add_input_rule()?,
        "plug-in" => {
            let group = vhci_group();
            if group == "plugover" {
                add_vhci_rule()?;
            }
            // Who asked: pkexec and sudo both say.
            let user = match (std::env::var("PKEXEC_UID"), std::env::var("SUDO_USER")) {
                (Ok(uid), _) => probe("id", &["-un", &uid]).context("no user with that number")?,
                (_, Ok(name)) => name,
                _ => probe("id", &["-un"]).context("no user name")?,
            };
            root("usermod", &["-aG", group, &user])?;
            return Ok("Log out and back in, then devices can be plugged in here.");
        }
        "rules" => remove_rules()?,
        "tailscale" => {
            let to = Opened::read().context("setup has not opened a firewall here")?.and_tailscale();
            open_firewall(Firewall::parse(&to.firewall), &to.lan, &to.remote)?;
        }
        "punktfunk" => add_plugin()?,
        _ => bail!("nothing to fix is called {what}"),
    }
    Ok("")
}

/// Runs [`fix`] with the rights it needs; the desktop asks for a password.
#[cfg(feature = "window")]
pub fn run_fix(what: &str) -> Result<String> {
    if what == "punktfunk" || is_root() {
        return exec(Command::new(program()).args(["fix", what]));
    }
    fix_as_root(&[what])
}

#[cfg(feature = "window")]
fn fix_as_root(what: &[&str]) -> Result<String> {
    as_root(&[&["fix"], what].concat())
}

/// Runs a command of Plugover as root, for which the desktop asks for a password.
#[cfg(feature = "window")]
fn as_root(args: &[&str]) -> Result<String> {
    let out = Command::new("pkexec").arg(program()).args(args).stdin(Stdio::null()).output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => anyhow::anyhow!("this system has no pkexec, which asks for the password; run plugover setup in a terminal instead"),
        _ => anyhow::anyhow!(e),
    })?;
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Some(126) => bail!("The password was not given."),
        _ => {
            let said = String::from_utf8_lossy(&out.stderr);
            bail!("{}", said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("it failed without saying why").trim_start_matches("error: "))
        }
    }
}

fn plan_host(found: &Found) -> Result<Plan> {
    anyhow::ensure!(!is_root(), "install the receiver as your normal user, not root: it runs next to punktfunk in your session");
    anyhow::ensure!(has_module("vhci-hcd"), "this kernel has no vhci-hcd module, which the receiver needs");
    let mut lines = vec![install_line(&found.host, "receiver", &format!("{}, systemd user service", host_bin().display()))];
    let vhci = Path::new(VHCI).is_dir();
    let loaded = vhci_loaded();
    lines.push(if loaded {
        line(Mark::Ok, "vhci-hcd and tls", "loaded")
    } else {
        line(Mark::Todo, "Load vhci-hcd and tls", "now and at every boot; tls lets the kernel encrypt")
    });
    let plugin = found.punktfunk && !PLUGIN.is_empty();
    lines.push(match (found.punktfunk, PLUGIN.is_empty()) {
        (true, false) => line(Mark::Todo, "Add the Plugover plugin to punktfunk", "it tells Plugover when a stream runs"),
        (true, true) => line(Mark::Warn, "This build has no punktfunk plugin inside", "release builds from scripts/build.sh do"),
        (false, _) if !found.sunshine.is_empty() => line(Mark::Ok, "Plugover in the app menu", "with an icon in the notification area while it runs"),
        (false, _) => line(Mark::Warn, "No streaming app found", "devices you turn on stay connected; run setup again after installing one"),
    });
    // Writing vhci-hcd's attach file creates a USB device, so it stays with one group. punktfunk's
    // udev rule gives it to the punktfunk group; without punktfunk, Plugover's own rule gives it to
    // a plugover group. Either may come or go later; running setup again picks the one there is.
    let writable = may_plug_in();
    let group = vhci_group();
    let own_rule = !writable && group == "plugover" && !Path::new(VHCI_RULE).exists();
    let join_group = !writable && !user_in_group(group);
    if own_rule {
        lines.push(line(Mark::Todo, "Let the plugover group plug devices in", format!("a udev rule, {VHCI_RULE}")));
    }
    if join_group {
        lines.push(line(Mark::Todo, format!("Add you to the {group} group"), "so you may plug devices in; takes effect at your next login"));
    } else if vhci && !writable && !own_rule {
        lines.push(line(Mark::Warn, "You may not plug devices in", format!("{VHCI}/attach is not writable for you")));
    }

    // Bluetooth devices from a relay are recreated through uhid.
    let uhid = may_use_uhid();
    if !uhid {
        lines.push(line(Mark::Todo, "Let you use Bluetooth devices from a sender", format!("a udev rule, {UHID_RULE}")));
    }

    // Keyboards and mice from a relay are read here to pass them into a stream's own screen.
    let input = input_readable();
    if !input {
        lines.push(line(Mark::Todo, "Let keyboards and mice reach a stream's own screen", format!("a udev rule, {INPUT_RULE}")));
    }

    let mut steps: Vec<(String, Action)> = Vec::new();
    if !loaded {
        steps.push(("Loading kernel modules".into(), Box::new(|| load_module("vhci-hcd"))));
    }
    if !input {
        steps.push((
            "Adding the udev rule for keyboards and mice".into(),
            Box::new(add_input_rule),
        ));
    }
    if !uhid {
        steps.push((
            "Adding the udev rule for Bluetooth devices".into(),
            Box::new(add_uhid_rule),
        ));
    }
    if own_rule {
        steps.push((
            "Adding the udev rule for plugging devices in".into(),
            Box::new(add_vhci_rule),
        ));
    }
    if join_group {
        let user = probe("id", &["-un"]).unwrap_or_default();
        steps.push((format!("Adding you to the {group} group"), Box::new(move || root("usermod", &["-aG", group, &user]).map(drop))));
    }
    // With sudo at hand anyway, for everyone: that includes zsh.
    let root = !loaded || join_group || own_rule || !uhid || !input;
    steps.push((format!("Installing plugover {VERSION}"), Box::new(|| install_self(&host_bin(), false))));
    steps.push(("Adding tab completion".into(), Box::new(move || add_completion(root))));
    steps.push(("Starting the receiver service".into(), Box::new(start_host)));
    if plugin {
        steps.push(("Adding the punktfunk plugin".into(), Box::new(add_plugin)));
    }
    steps.push((
        "Checking that the receiver daemon answers".into(),
        Box::new(|| wait_for("the receiver daemon", || crate::hostd::call(&crate::endpoint(), &crate::hostd::Request::Status).is_ok())),
    ));
    super::hook_streaming_hosts(found, &host_bin(), &mut lines, &mut steps);

    let after: Action = Box::new(move || {
        crate::doctor::checks(&crate::endpoint(), &crate::config_dir().join("host.toml"), &crate::relay_state());
        if join_group {
            // The service manager keeps the groups it started with.
            warn("Log out and back in before you stream", "the new group applies only to a new login", Some("until then devices cannot be plugged in here"));
        }
        let bin_dir = host_bin().parent().map(Path::to_path_buf).unwrap_or_default();
        if !std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p == bin_dir) {
            warn(&format!("{} is not on your PATH", bin_dir.display()), "add it to run plugover from a terminal", None);
        }
        next_steps_host();
        Ok(())
    });
    Ok(Plan { lines, notices: Vec::new(), root, steps, after })
}

const CABLE_SERVICE: &str = "[Unit]
Description=Plugover receiver: hands devices on over the USB cable
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=@BIN@ host --cable
Restart=on-failure
RestartSec=5
StateDirectory=plugover-cable
RuntimeDirectory=plugover-cable
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
NoNewPrivileges=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK

[Install]
WantedBy=multi-user.target
";

/// A small computer whose USB port is the device's end of a cable.
fn plan_cable(found: &Found) -> Result<Plan> {
    anyhow::ensure!(!host_unit().exists(), "this computer is a receiver already; remove that first with {}", cmd("plugover setup --uninstall --receiver"));
    anyhow::ensure!(has_module("libcomposite") && has_module("usb_f_fs"), "this Linux cannot act as a USB device: its kernel has no libcomposite and usb_f_fs modules");
    let port = crate::cable::port();
    let config = fs::read_to_string(PI_CONFIG).ok().filter(|_| port.is_err());
    let mut lines = vec![install_line(&found.host, "receiver for the cable", &format!("{}, systemd service", relay_bin()))];
    match (&port, &config) {
        (Ok(port), _) => lines.push(line(Mark::Ok, "USB port for the cable", port.clone())),
        (_, Some(c)) if !c.contains(PI_PORT) => lines.push(line(Mark::Todo, "Make the USB-C port one for the cable", format!("in {PI_CONFIG}, after a restart"))),
        (_, Some(_)) => lines.push(line(Mark::Warn, "USB port for the cable", "needs a restart of this computer")),
        (Err(e), None) => bail!("{e}"),
    }
    let mut steps: Vec<(String, Action)> = vec![
        (format!("Installing plugover {VERSION}"), Box::new(|| install_self(Path::new(relay_bin()), true))),
        ("Adding tab completion".into(), Box::new(|| add_completion(true))),
        ("Loading libcomposite".into(), Box::new(|| load_module("libcomposite"))),
    ];
    if let Some(config) = config.filter(|c| !c.contains(PI_PORT)) {
        steps.push((format!("Changing {PI_CONFIG}"), Box::new(move || root_write(PI_CONFIG, &format!("{}\n{PI_PORT}", config.trim_end_matches('\n'))))));
    }
    let ready = port.is_ok();
    steps.push((
        "Adding the service".into(),
        Box::new(move || {
            root_write(CABLE_UNIT, &CABLE_SERVICE.replace("@BIN@", relay_bin()))?;
            root("systemctl", &["daemon-reload"])?;
            root("systemctl", &["enable", "plugover-cable"])?;
            if ready { root("systemctl", &["restart", "plugover-cable"]).map(drop) } else { Ok(()) }
        }),
    ));
    if ready {
        steps.push(("Checking that it answers".into(), Box::new(|| wait_for("the receiver", || root(relay_bin(), &["status"]).is_ok()))));
    }
    let after: Action = Box::new(move || {
        if !ready {
            warn("Restart this computer", "its USB-C port is one for the cable only after that", None);
        }
        println!("\n  {} {}, then {} to choose what goes over the cable.", paint(DIM, "Next:"), cmd("sudo plugover pair"), cmd("sudo plugover auto <device> on"));
        Ok(())
    });
    Ok(Plan { lines, notices: Vec::new(), root: true, steps, after })
}

fn remove_cable(purge: bool) -> Result<()> {
    let _ = root("systemctl", &["disable", "--now", "plugover-cable"]);
    let ours = unit_bin(Path::new(CABLE_UNIT)).filter(|b| b == Path::new(own_relay_bin()) && !Path::new(RELAY_UNIT).exists());
    root("rm", &["-f", CABLE_UNIT, &modules_file("libcomposite")])?;
    if let Some(config) = fs::read_to_string(PI_CONFIG).ok().filter(|c| c.contains(PI_PORT)) {
        root_write(PI_CONFIG, &config.replace(&format!("\n{PI_PORT}"), "\n").replace(PI_PORT, ""))?;
    }
    if let Some(bin) = ours {
        root("rm", &["-f", &bin.to_string_lossy()])?;
        remove_completion(true)?;
    }
    root("systemctl", &["daemon-reload"])?;
    if purge {
        root("rm", &["-rf", CABLE_STATE])?;
    }
    Ok(())
}

/// Plugover in the app menu. A package brings its own files; otherwise the host writes them each
/// time it starts, so an update from a version without them adds them too, and setup does on a
/// relay with a desktop. For everyone when root runs setup.
fn launcher_files() -> [PathBuf; 2] {
    let data = match is_root() {
        true => "/usr/local/share".into(),
        false => std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| crate::home().join(".local/share")),
    };
    [data.join("applications/plugover.desktop"), data.join("icons/hicolor/scalable/apps/plugover.svg")]
}

/// Whether anyone can log in to a desktop here.
fn has_desktop() -> bool {
    ["wayland-sessions", "xsessions"].iter().any(|d| fs::read_dir(Path::new("/usr/share").join(d)).is_ok_and(|mut d| d.next().is_some()))
}

/// `relay`: the entry opens the relay's program, where there is no host.
pub fn add_launcher(relay: bool) -> Result<()> {
    let bin = if relay { Some(relay_bin().into()) } else { service_binary(false) };
    let Some(bin) = bin.filter(|_| !packaged()) else { return Ok(()) };
    let [entry, icon] = launcher_files();
    let exec = format!("Exec=\"{}\" open", bin.display());
    let texts = [(entry, DESKTOP_ENTRY.replace("Exec=plugover open", &exec)), (icon, include_str!("../../data/plugover.svg").into())];
    for (path, text) in texts {
        if fs::read_to_string(&path).ok().as_ref() != Some(&text) {
            fs::create_dir_all(path.parent().context("no folder for the app menu entry")?)?;
            fs::write(&path, text)?;
        }
    }
    Ok(())
}

/// Whether the host starts at login; `None` when setup did not install it.
pub fn autostart() -> Option<bool> {
    host_unit().exists().then(|| user_units().join("default.target.wants/plugover-host.service").is_symlink())
}

pub fn set_autostart(on: bool) -> Result<()> {
    exec(Command::new("systemctl").args(["--user", if on { "enable" } else { "disable" }, "plugover-host"])).map(drop)
}

/// Opens the window from the daemon, which may have started before the desktop and so not know
/// its display: the user's service manager does by now.
pub fn open_window() -> Result<()> {
    let me = std::env::current_exe()?;
    exec(Command::new("systemd-run").args(["--user", "--collect", "--quiet", "--"]).arg(me).arg("open")).map(drop)
}

/// Opens the window in this process, starting Plugover first if it does not run.
pub fn open(socket: &Path) -> Result<()> {
    anyhow::ensure!(
        ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some()),
        "there is no desktop here to open a window on; plugover --help lists the commands that do the same"
    );
    if cable() && !Path::new(RELAY_UNIT).exists() {
        bail!("a receiver for the cable has no window; {} lists the commands that do the same", cmd("plugover --help"));
    }
    if crate::window_roles().0 {
        start_if_stopped(socket)?;
    }
    #[cfg(feature = "window")]
    {
        crate::window::run(socket.into(), crate::window_roles(), Default::default());
        Ok(())
    }
    #[cfg(not(feature = "window"))]
    run_packed(socket)
}

/// Starts the host when the window opens and it does not run.
pub fn start_if_stopped(socket: &Path) -> Result<()> {
    let up = || crate::hostd::call(socket, &crate::hostd::Request::Status).is_ok();
    if up() {
        return Ok(());
    }
    anyhow::ensure!(host_unit().exists(), "Plugover is not set up as a receiver here; run {}", cmd("plugover setup --receiver"));
    exec(Command::new("systemctl").args(["--user", "start", "plugover-host"]))?;
    wait_for("Plugover", up)
}

/// The window needs the desktop's own graphics libraries, which a static program cannot load, so
/// release builds carry it as a second program (scripts/build.sh) and run it from memory.
#[cfg(not(feature = "window"))]
fn run_packed(socket: &Path) -> Result<()> {
    use std::{io::Write, os::{fd::{AsRawFd, FromRawFd}, unix::process::CommandExt}};
    const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/window.z"));
    anyhow::ensure!(!PACKED.is_empty(), "this build of Plugover has no window; plugover --help lists the commands that do the same");
    let program = miniz_oxide::inflate::decompress_to_vec(PACKED).map_err(|e| anyhow::anyhow!("unpacking the window: {e}"))?;
    // SAFETY: the name is NUL-terminated, and the descriptor returned is ours alone.
    let mut file = unsafe {
        let fd = libc::memfd_create(c"plugover-window".as_ptr(), libc::MFD_CLOEXEC);
        anyhow::ensure!(fd >= 0, "unpacking the window: {}", std::io::Error::last_os_error());
        fs::File::from_raw_fd(fd)
    };
    file.write_all(&program)?;
    drop(program);
    let error = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd())).arg0("plugover").arg("--socket").arg(socket).arg("window").exec();
    // The usual reason is a system without glibc.
    Err(error).context("the window cannot run on this system; plugover --help lists the commands that do the same")
}

fn start_host() -> Result<()> {
    // Someone who turned "Start at login" off keeps it off.
    let first = autostart().is_none();
    fs::create_dir_all(user_units())?;
    let bin = if packaged() { PACKAGED.to_string() } else { "%h/.local/bin/plugover".into() };
    fs::write(host_unit(), HOST_SERVICE.replace("@BIN@", &bin))?;
    let user = |args: &[&str]| exec(Command::new("systemctl").arg("--user").args(args)).map(drop);
    user(&["daemon-reload"])?;
    if first {
        user(&["enable", "plugover-host"])?;
    }
    user(&["restart", "plugover-host"])
}

fn add_plugin() -> Result<()> {
    // The plugin runner re-resolves packages from inside its own tree, so the package lives there.
    let path = plugin_vendor().join(plugin_file());
    fs::create_dir_all(plugin_vendor())?;
    fs::write(&path, PLUGIN)?;
    exec(Command::new("punktfunk-host").args(["plugins", "add"]).arg(&path).arg("--allow-public-registry"))?;
    super::drop_old_plugins(&path);
    exec(Command::new("punktfunk-host").args(["plugins", "enable"])).map(drop)
}

// --- Uninstall ---------------------------------------------------------------------------------

fn plan_uninstall(found: &Found, ctx: &Ctx) -> Result<Plan> {
    let (relay, host) = ctx.removing(found)?;
    let mut lines = Vec::new();
    if relay {
        lines.push(line(Mark::Todo, "Remove the sender", "service, binary, module setting and firewall rules"));
    }
    if host {
        lines.push(line(Mark::Todo, "Remove the receiver", "service, binary, app menu entry and punktfunk plugin"));
    }
    // What stays, so removing one role of two is not a surprise.
    for (kept, what) in [(found.relay.is_some() && !relay, "sender"), (found.host.is_some() && !host, "receiver")] {
        if kept {
            lines.push(line(Mark::Ok, format!("Keep the {what}"), "still installed"));
        }
    }
    let purge = ctx.args.purge || (!ctx.args.yes && ctx.interactive && ctx.confirm("Also delete pairings and settings?", false)?);
    if purge {
        lines.push(line(Mark::Todo, "Delete pairings and settings", "you pair again after reinstalling"));
    }
    let mut steps: Vec<(String, Action)> = Vec::new();
    if relay {
        steps.push(("Removing the sender".into(), Box::new(move || remove_relay(purge))));
    }
    if host {
        steps.push(("Removing the receiver".into(), Box::new(move || if cable() { remove_cable(purge) } else { remove_host(purge) })));
    }
    let everything = relay == found.relay.is_some() && host == found.host.is_some();
    let after: Action = Box::new(move || {
        let done = if everything { "Plugover is gone." } else if relay { "The sender is gone." } else { "The receiver is gone." };
        println!("  {} {}", paint(GOOD.bold(), done), paint(DIM, "The usbip kernel modules stay; they come with your kernel."));
        Ok(())
    });
    // The host's completion for everyone goes with the last role.
    let completion = found.relay.is_none() && Path::new(ZSH_COMPLETION).exists();
    Ok(Plan { lines, notices: Vec::new(), steps, root: relay || (host && (host_left_in_etc() || completion || cable())), after })
}

fn remove_relay(purge: bool) -> Result<()> {
    // A package's binary stays for the package manager to remove.
    let ours = unit_bin(Path::new(RELAY_UNIT)).filter(|b| [RELAY_BIN, RELAY_BIN_STEAMOS].iter().any(|own| b == Path::new(own)) && !cable());
    let _ = root("systemctl", &["disable", "--now", "plugover-relay"]);
    // A firewall that has gone away since should not leave the rest half removed.
    if let Err(e) = close_firewall() {
        warn("Could not remove the firewall rules", format!("{e:#}"), Some(&format!("remove the ones for TCP {PORT} by hand")));
    }
    root("rm", &["-f", RELAY_UNIT, UPDATE_UNIT, "/var/lib/plugover/relay-update.toml", "/var/lib/plugover/relay-update.lock", &modules_file("usbip-host"), &format!("{NFT_CONF}.plugover-backup")])?;
    if let Some(bin) = ours {
        root("rm", &["-f", &bin.to_string_lossy()])?;
    }
    if !cable() {
        remove_completion(true)?;
    }
    if !host_unit().exists() {
        launcher_files().iter().for_each(|f| drop(fs::remove_file(f)));
        if purge {
            let _ = fs::remove_file(crate::config_dir().join("window.toml"));
        }
    }
    root("systemctl", &["daemon-reload"])?;
    if purge {
        root("rm", &["-rf", RELAY_STATE])?;
    } else {
        root("rm", &["-f", FIREWALL_RECORD])?;
    }
    Ok(())
}

fn remove_host(purge: bool) -> Result<()> {
    super::unhook_streaming_hosts();
    remove_rules()?;
    let bin = unit_bin(&host_unit());
    let _ = exec(Command::new("systemctl").args(["--user", "disable", "--now", "plugover-host"]));
    let _ = fs::remove_file(host_unit());
    for file in launcher_files() {
        let _ = fs::remove_file(file);
    }
    // The relay that stays has a window too.
    if Path::new(RELAY_UNIT).exists() && has_desktop() {
        let _ = add_launcher(true);
    }
    if let Some(b) = bin.filter(|b| b != Path::new(PACKAGED)) {
        let _ = fs::remove_file(b);
    }
    exec(Command::new("systemctl").args(["--user", "daemon-reload"]))?;
    remove_completion(false)?;
    if !Path::new(RELAY_UNIT).exists() && Path::new(ZSH_COMPLETION).exists() {
        remove_completion(true)?;
    }
    if probe("punktfunk-host", &["--version"]).is_some() {
        let _ = exec(Command::new("punktfunk-host").args(["plugins", "remove", "punktfunk-plugin-plugover"]));
    }
    for file in super::plugin_files(&plugin_vendor()) {
        let _ = fs::remove_file(file);
    }
    if purge {
        let _ = fs::remove_dir_all(crate::config_dir());
        if let Some(state) = crate::endpoint().parent() {
            let _ = fs::remove_dir_all(state);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ufw_says_whether_it_is_on() {
        assert!(ufw_enabled("# /etc/ufw/ufw.conf\n\n# Set to yes to start on boot.\nENABLED=yes\n\nLOGLEVEL=low\n"));
        assert!(!ufw_enabled("# ENABLED=yes\nENABLED=no\nLOGLEVEL=low\n"));
        assert!(!ufw_enabled(""));
    }

    #[test]
    fn nft_rules_go_right_after_the_input_hook() {
        let conf = "table inet filter {\n  chain input {\n    type filter hook input priority 0; policy drop;\n    ct state established accept\n  }\n}\n";
        let out = with_nft_rules(conf, &nft_rules(&["192.168.1.0/24".into()], &[])).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[3].contains("tcp dport 7275 ip saddr 192.168.1.0/24 accept comment \"plugover\""), "{out}");
        assert!(lines[4].contains("udp dport 5353"));
        assert_eq!(lines[5].trim(), "ct state established accept");
        assert!(with_nft_rules("table inet filter {}\n", &["x".into()]).is_none());
        let other = format!("table ip mangle {{\n  chain input {{\n    type filter hook input priority -150;\n  }}\n}}\n{conf}");
        let out = with_nft_rules(&other, &nft_rules(&["192.168.1.0/24".into(), "10.0.0.0/8".into()], &[])).unwrap();
        assert!(out.lines().nth(2).is_some_and(|l| !l.contains("plugover")), "not into another table: {out}");
        assert!(out.lines().nth(8).is_some_and(|l| l.contains("tcp dport 7275")), "{out}");
        assert!(out.lines().nth(10).is_some_and(|l| l.contains("tcp dport 7275 ip saddr 10.0.0.0/8")), "both networks: {out}");
    }

    #[test]
    fn remote_networks_get_the_port_and_not_mdns() {
        let lan = ["192.168.1.0/24".to_string()];
        let remote = ["100.64.0.0/10".to_string(), "fd7a:115c:a1e0::/48".to_string()];
        assert_eq!(
            nft_rules(&lan, &remote),
            [
                "tcp dport 7275 ip saddr 192.168.1.0/24 accept comment \"plugover\"",
                "udp dport 5353 ip saddr 192.168.1.0/24 accept comment \"plugover\"",
                "tcp dport 7275 ip saddr 100.64.0.0/10 accept comment \"plugover\"",
                "tcp dport 7275 ip6 saddr fd7a:115c:a1e0::/48 accept comment \"plugover\"",
            ]
        );
        assert_eq!(
            firewalld_rules("fd7a:115c:a1e0::/48", false),
            ["rule family=ipv6 source address=fd7a:115c:a1e0::/48 port port=7275 protocol=tcp accept"]
        );
        assert_eq!(firewalld_rules("192.168.1.0/24", true).len(), 2);
    }
}
