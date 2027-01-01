// Linux-only code is compiled on Windows for the shared types and left unused.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod alerts;
/// The Android app's screens are drawn here too, for tests and pictures.
#[cfg(all(feature = "window", any(test, debug_assertions)))]
#[allow(dead_code)]
mod android;
mod api;
#[cfg(all(feature = "window", any(test, debug_assertions)))]
#[allow(dead_code)]
mod app;
mod auth;
mod automations;
mod backup;
mod bluetooth;
mod cards;
mod catalog;
mod cli;
#[cfg(any(target_os = "linux", windows))]
mod computer;
mod discovery;
mod desktop;
mod tray;
mod doctor;
#[cfg(all(test, windows))]
mod driver_test;
mod follow;
#[cfg(any(target_os = "linux", windows))]
mod games;
#[cfg(target_os = "linux")]
mod cable;
mod hid;
mod host;
mod hostd;
#[cfg(target_os = "linux")]
mod inputs;
#[cfg(feature = "window")]
mod icons;
#[cfg(feature = "window")]
mod look;
mod maintenance;
mod net;
mod proto;
mod relay;
mod release;
#[cfg(target_os = "linux")]
mod route;
mod setup;
mod state;
mod sunshine;
mod sysfs;
mod term;
mod tls;
mod usbhid;
mod usbip;
/// Used on Android; its tests run here.
#[cfg(all(test, target_os = "linux"))]
#[allow(dead_code)]
mod usbfs;
mod usbipd;
mod vhci;
#[cfg(feature = "window")]
mod window;
#[cfg(any(windows, test))]
mod winhid;
#[cfg(any(windows, test))]
mod winnet;
#[cfg(windows)]
mod windrive;
#[cfg(any(windows, test))]
mod winpad;

use anstream::{eprintln, print, println};
use anyhow::Result;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use clap_complete::ArgValueCandidates;
use hostd::Request;
use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};
use cli::{ask, choose_relay, print_code, print_discovered, print_share, print_status};
use term::{ACCENT, BAD, BOLD, DIM, GOOD, cmd, paint};

const SYS: &str = "/sys";
const ABOUT: &str = "Use USB devices plugged into another computer, over the network";
const DOCS: &str = "https://wiktorekdev.github.io/plugover/";
#[cfg(windows)]
const SUDO: &str = "run it again as administrator";
#[cfg(not(windows))]
const SUDO: &str = "run it again with sudo";

#[derive(Parser)]
#[command(version = proto::VERSION, styles = term::CLAP, about = ABOUT)]
struct Cli {
    /// Where the receiver daemon listens: its socket on Linux, its token file on Windows.
    #[arg(long, global = true, hide = true, default_value_os_t = endpoint())]
    socket: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Install, change or remove Plugover on this computer.
    ///
    /// Asks whether this computer is the sender (the devices are plugged in here) or the receiver
    /// (the devices are used here), unless --sender or --receiver says so.
    Setup(setup::Args),
    /// Show paired senders or receivers, and the devices.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Find senders on the network.
    Discover,
    /// Pair with a sender, using the code it shows.
    ///
    /// Finds the sender on the network when you leave its address out, and asks for the code when you
    /// leave that out.
    #[command(override_usage = "plugover pair [ADDRESS] [CODE]")]
    Pair {
        /// The sender's IP address or name, with a port unless it is 7275, and the six digits
        /// `plugover code` shows there.
        #[arg(value_name = "ADDRESS|CODE", num_args = 0..=3)]
        with: Vec<String>,
        #[arg(long, hide = true)]
        code: Option<String>,
    },
    /// Remove a paired sender or receiver.
    ///
    /// A receiver loses the sender's devices within a second.
    Unpair {
        /// Its name or id, as `plugover status` shows it.
        #[arg(add = ArgValueCandidates::new(cli::complete::pairings))]
        name: String,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// Have a device connect by itself.
    ///
    /// `on` connects it whenever its sender is there; where a streaming app here reports streams
    /// (punktfunk, Sunshine, `plugover session`), only during those. `always` and `streams` choose one
    /// of the two.
    Auto {
        /// Its name or a part of it, such as g29, or its port or vendor:product from `plugover status`;
        /// asks which one when left out.
        #[arg(add = ArgValueCandidates::new(cli::complete::devices))]
        device: Option<String>,
        #[arg(value_name = "on|off|always|streams", value_parser = AUTO)]
        state: Option<String>,
        /// Which sender, by name or id; needed only when several are paired.
        #[arg(long = "sender", value_name = "SENDER", add = ArgValueCandidates::new(cli::complete::relays))]
        relay: Option<String>,
        /// Only the one on this port, when several of the same model are plugged in.
        #[arg(long, hide_short_help = true, conflicts_with = "serial")]
        port: Option<String>,
        /// Only the one with this serial number, on whichever port (`plugover status --json` shows it).
        #[arg(long, hide_short_help = true)]
        serial: Option<String>,
        /// Just this one of several of the same model, by its serial number, or by its port if it has
        /// none of its own.
        #[arg(long, conflicts_with_all = ["port", "serial"])]
        only_this: bool,
        #[arg(long, value_enum, hide = true)]
        mode: Option<state::Mode>,
    },
    /// Give a device another name or kind.
    ///
    /// It is for every device of that model, unless --only-this says so.
    #[command(alias = "label")]
    Rename {
        /// Its name or a part of it, such as g29, or its port or vendor:product from `plugover status`.
        #[arg(add = ArgValueCandidates::new(cli::complete::devices))]
        device: String,
        /// The new name, in quotes if it has spaces.
        #[arg(value_name = "NAME")]
        name: Option<String>,
        #[arg(long = "name", value_name = "NAME", hide = true, conflicts_with = "name")]
        named: Option<String>,
        /// What kind of device it is, which sets its picture.
        #[arg(long, value_enum)]
        kind: Option<catalog::Kind>,
        /// Go back to what Plugover detects.
        #[arg(long, conflicts_with_all = ["name", "named", "kind"])]
        reset: bool,
        /// Name just this device, by its serial number, or by its port if it has none of its own.
        #[arg(long, conflicts_with = "kind")]
        only_this: bool,
    },
    /// Connect a device from the sender now.
    #[command(alias = "attach")]
    Connect {
        /// Its name or a part of it, such as g29, or its port or vendor:product from `plugover status`;
        /// asks which one when left out.
        #[arg(add = ArgValueCandidates::new(cli::complete::devices))]
        device: Option<String>,
        /// Also when another receiver has it, which then loses it.
        #[arg(long)]
        take: bool,
        /// Which sender, by name or id; needed only when several are paired.
        #[arg(long = "sender", value_name = "SENDER", add = ArgValueCandidates::new(cli::complete::relays))]
        relay: Option<String>,
    },
    /// Return a connected device to the sender.
    #[command(alias = "detach")]
    Return {
        /// Its name or a part of it, such as g29, or its port or vendor:product from `plugover status`;
        /// asks which one when left out.
        #[arg(add = ArgValueCandidates::new(cli::complete::devices))]
        device: Option<String>,
        /// Which sender, by name or id; needed only when several are paired.
        #[arg(long = "sender", value_name = "SENDER", add = ArgValueCandidates::new(cli::complete::relays))]
        relay: Option<String>,
    },
    /// Keep a keyboard or mouse on the desktop during gamescope streams.
    ///
    /// When a stream runs the game on a screen of its own, Plugover passes the sender's keyboards and
    /// mice into it. `on` keeps this one with the desktop instead; `off` passes it on again.
    Desktop {
        /// Its name or a part of it, such as g29, or its port or vendor:product from `plugover status`.
        #[arg(add = ArgValueCandidates::new(cli::complete::devices))]
        device: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Open the Plugover window, and start Plugover if it is not running.
    Open,
    /// Return every device and stop Plugover until you open it or log in again.
    Quit,
    /// The window itself; `plugover open` runs it.
    #[cfg(feature = "window")]
    #[command(hide = true)]
    Window {
        #[command(flatten)]
        args: window::Args,
    },
    /// Print tab completion for a shell. Setup installs it for bash, zsh and fish on Linux, and
    /// for PowerShell where Windows lets it run scripts.
    ///
    /// For PowerShell: plugover completions powershell >> $PROFILE
    #[command(verbatim_doc_comment, hide = true)]
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Check this computer's setup and say what to fix.
    Doctor {
        /// Print a plain-text report with the checks and recent logs, for a bug report.
        #[arg(long)]
        report: bool,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// List the games installed here, and which of them run.
    ///
    /// They come from Steam and other stores, and on Linux from the applications menu too. Any other
    /// program can be looked for as well.
    #[cfg(any(target_os = "linux", windows))]
    Games {
        /// Also look for these programs: the path of a file, or the name of a process.
        program: Vec<String>,
        /// List the programs that run now instead, to choose one from.
        #[arg(long, conflicts_with_all = ["program", "watch"])]
        programs: bool,
        /// Say when a game starts and when it ends, until stopped with Ctrl+C.
        #[arg(long, short)]
        watch: bool,
    },
    /// Keep the settings of this receiver in a file, or take them to another computer.
    ///
    /// The file has names, automatic connections, automations, notifications and how the window
    /// looks. Pairings are not in it, so pair again with a code on a new computer.
    Settings {
        #[command(subcommand)]
        what: SettingsCmd,
    },
    /// List the automations of this receiver and what starts each.
    ///
    /// They are put together in the Plugover window, or written as a text.
    #[cfg(any(target_os = "linux", windows))]
    Automations {
        #[command(subcommand)]
        what: Option<AutomationsCmd>,
    },
    /// Start an automation now, for a script or a shortcut of the desktop.
    #[cfg(any(target_os = "linux", windows))]
    Run {
        /// Its number, from `plugover automations`.
        number: u32,
    },
    /// Show the log of the sender or the receiver daemon.
    Logs {
        /// The sender's log.
        #[arg(long = "sender", conflicts_with = "host")]
        relay: bool,
        /// The receiver daemon's log (the default when both run here).
        #[arg(long = "receiver")]
        host: bool,
        /// Keep showing new lines.
        #[arg(long, short)]
        follow: bool,
        /// How many lines to show.
        #[arg(long, short = 'n', default_value_t = 100)]
        lines: usize,
    },
    /// Install the newest release; pairings and settings stay.
    Update {
        #[cfg(target_os = "linux")]
        #[arg(long, hide = true, conflicts_with_all = ["check","yes"])]
        relay_job: bool,
        #[cfg(target_os = "linux")]
        #[arg(long, hide = true, num_args = 2, value_names = ["VERSION", "FILE"], conflicts_with_all = ["check", "yes"])]
        host_job: Option<Vec<String>>,
        /// Only say whether there is a newer release.
        #[arg(long)]
        check: bool,
        /// Do not ask for confirmation.
        #[arg(long, short)]
        yes: bool,
        /// Whether this receiver looks for new releases by itself, twice a day.
        #[arg(long, value_name = "on|off", value_parser = ["on", "off"], conflicts_with_all = ["check", "yes"])]
        notify: Option<String>,
    },
    /// List the USB devices plugged in here, as `status` does on a sender.
    #[command(hide = true)]
    Devices {
        #[arg(long)]
        json: bool,
    },
    /// Show a code that pairs one receiver with this sender.
    Code {
        /// Let a receiver on the internet pair with it too, not only one on this network or a VPN.
        #[arg(long)]
        anywhere: bool,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// Choose which devices this sender shares.
    ///
    /// Shows what is shared when you name no device. Each choice covers every device of that model.
    /// Drives and network adapters are shared only once you turn them on. `plugover deny` is for one
    /// paired computer.
    #[command(override_usage = "plugover share [DEVICE] [on|off]\n       plugover share only <DEVICE>...\n       plugover share all")]
    Share {
        /// The name of a device or a part of it, such as g29, or its port or vendor:product from
        /// `plugover status`. `only` shares the devices after it and nothing else, `all` every one
        /// but drives and network adapters.
        #[arg(value_name = "DEVICE|only|all", add = ArgValueCandidates::new(cli::complete::share))]
        device: Option<String>,
        /// `on` or `off`, or the devices after `only`.
        #[arg(value_name = "on|off", add = ArgValueCandidates::new(cli::complete::share_how))]
        how: Vec<String>,
        // How 0.21 and older said `share all`, `allow` and `deny`.
        #[arg(long, hide = true, conflicts_with = "device")]
        all: bool,
        #[arg(long, hide = true, value_name = "COMPUTER", add = ArgValueCandidates::new(cli::complete::hosts))]
        with: Option<String>,
        #[arg(long, hide = true, value_name = "on|off", value_parser = ["on", "off"], requires = "with", conflicts_with_all = ["device", "all"])]
        takeover: Option<String>,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// Let a paired computer use a device or do more here, or see what it may do.
    Allow {
        /// Its name or id, as `plugover status` shows it.
        #[arg(add = ArgValueCandidates::new(cli::complete::hosts))]
        computer: String,
        /// A device it may use; `takeover`, to take devices others are using; or `manage`, to pair
        /// Bluetooth devices here and update this sender.
        #[arg(value_name = "DEVICE|takeover|manage", add = ArgValueCandidates::new(cli::complete::rights))]
        what: Option<String>,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// Keep a device or a right from a paired computer.
    Deny {
        /// Its name or id, as `plugover status` shows it.
        #[arg(add = ArgValueCandidates::new(cli::complete::hosts))]
        computer: String,
        /// A device it may use; `takeover`, to take devices others are using; or `manage`, to pair
        /// Bluetooth devices here and update this sender.
        #[arg(value_name = "DEVICE|takeover|manage", add = ArgValueCandidates::new(cli::complete::rights))]
        what: String,
        #[arg(long, hide = true, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// Pair Bluetooth controllers and other input devices with this sender.
    ///
    /// Receivers use them like USB devices. Receivers can also pair them in Plugover.
    #[command(subcommand)]
    Bluetooth(BluetoothCmd),
    /// Lend devices to paired receivers (the sender service runs this).
    #[command(hide = true)]
    Relay {
        #[arg(long, default_value_t = proto::DEFAULT_PORT)]
        port: u16,
        #[arg(long, default_value_os_t = relay_state())]
        state: PathBuf,
    },
    /// What the window's Fix buttons do.
    #[command(hide = true)]
    Fix {
        #[arg(required = true)]
        what: Vec<String>,
    },
    /// Join the window to the sender here, with the rights the window lacks.
    #[cfg(unix)]
    #[command(hide = true)]
    RelayBridge {
        /// Set the sender up first.
        #[arg(long)]
        setup: bool,
    },
    /// Run the receiver daemon (the receiver service runs this).
    #[command(hide = true)]
    Host {
        #[arg(long, default_value_os_t = config_dir().join("host.toml"))]
        config: PathBuf,
        /// Hand devices on over the USB cable of this computer, such as a Raspberry Pi 4 or 5.
        #[cfg(target_os = "linux")]
        #[arg(long)]
        cable: bool,
        /// Run it again when it crashes, with its output in the log file.
        #[cfg(windows)]
        #[arg(long)]
        supervise: bool,
    },
    /// Say that a stream started or stopped.
    ///
    /// For streaming apps Plugover does not follow by itself; the punktfunk plugin and the Sunshine
    /// hook do this for you.
    Session {
        #[arg(value_parser = ["start", "stop"])]
        state: String,
        /// Who says so; each source starts and stops its own session.
        #[arg(long, default_value = "cli")]
        source: String,
        /// End the session by itself after this many seconds unless repeated, for scripts that
        /// may not get to say stop.
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..=86_400))]
        ttl: Option<u64>,
        /// The streaming app listens on this port while it runs: Plugover follows its streams while
        /// it answers, and ends this one if it stops answering.
        #[arg(long)]
        port: Option<u16>,
        /// Never fail: for a streaming app's prep commands, which stop the game from launching
        /// when a command fails. Problems are printed, not returned.
        #[arg(long)]
        hook: bool,
    },
}

#[derive(Subcommand)]
enum SettingsCmd {
    /// Print names, automatic connections, automations and the rest, without the pairings.
    Export,
    /// Have the settings here be those of such a file. Pairings stay.
    Import {
        /// The file, or - to read what another program prints.
        file: PathBuf,
    },
}

#[cfg(any(target_os = "linux", windows))]
#[derive(Subcommand)]
enum AutomationsCmd {
    /// Turn automations on.
    On {
        /// Their numbers in `plugover automations`.
        #[arg(required = true)]
        numbers: Vec<u32>,
    },
    /// Turn automations off. One that runs is over then.
    Off {
        /// Their numbers in `plugover automations`.
        #[arg(required = true)]
        numbers: Vec<u32>,
    },
    /// Print them as a text to keep, share or change, by hand or with an AI.
    Export {
        /// Only these, by their numbers in `plugover automations`.
        numbers: Vec<u32>,
    },
    /// Add the automations of such a text to the ones here.
    Import {
        /// The file, or - to read what another program prints.
        file: PathBuf,
        /// Have only the ones in the file from now on.
        #[arg(long)]
        replace: bool,
        /// Only say whether they are right.
        #[arg(long)]
        check: bool,
    },
}

#[derive(Subcommand)]
enum BluetoothCmd {
    /// Look for Bluetooth input devices nearby, and list the paired ones.
    Scan {
        /// How long to look, in seconds.
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u64).range(1..=60))]
        seconds: u64,
    },
    /// Pair a device in pairing mode, trust it and connect it.
    Pair {
        /// Its address, from `plugover bluetooth scan`, such as 8C:41:F2:97:4F:28.
        address: String,
    },
    /// Unpair a device.
    Forget { address: String },
}

/// Tab completion for `shell`, which `plugover completions` prints and setup installs. It only
/// hands each Tab back to `plugover` (as `COMPLETE=<shell> plugover -- ...`), which answers from
/// what it is now: the commands of this version, the devices and relays paired now.
fn completion(shell: clap_complete::Shell) -> Vec<u8> {
    // clap's own script evaluates the line as it is typed, so a Tab would already run a $(...) in
    // it; it also loses names with spaces.
    if shell == clap_complete::Shell::PowerShell {
        return include_bytes!("completion.ps1").to_vec();
    }
    let mut out = Vec::new();
    if let Some(c) = clap_complete::env::Shells::builtins().completer(&shell.to_string()) {
        let _ = c.write_registration("COMPLETE", "plugover", "plugover", "plugover", &mut out);
    }
    // From fpath zsh runs the file on the first Tab, which then only registers; answer that Tab too.
    if shell == clap_complete::Shell::Zsh {
        out.extend_from_slice(b"if [[ $zsh_eval_context[-1] == loadautofunc ]]; then _clap_dynamic_completer_plugover \"$@\"; fi\n");
    }
    out
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// The Windows daemon runs as SYSTEM at boot, so it keeps everything machine-wide.
#[cfg(windows)]
fn program_data() -> PathBuf {
    env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into()).join("Plugover")
}

#[cfg(windows)]
fn config_dir() -> PathBuf {
    program_data()
}

#[cfg(not(windows))]
fn config_dir() -> PathBuf {
    // Anyone else has settings of their own here, such as those of a sender's window.
    if setup::cable() && setup::is_root() {
        return setup::CABLE_STATE.into();
    }
    env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("plugover")
}

#[cfg(windows)]
fn relay_state() -> PathBuf {
    program_data().join("relay.toml")
}

#[cfg(not(windows))]
fn relay_state() -> PathBuf {
    "/var/lib/plugover/relay.toml".into()
}

/// Its own folder, readable by administrators only.
#[cfg(windows)]
fn endpoint() -> PathBuf {
    program_data().join("api").join("api-token")
}

/// Outside /run on purpose: the punktfunk plugin sandbox can be given this directory.
#[cfg(not(windows))]
fn endpoint() -> PathBuf {
    if setup::cable() {
        return setup::CABLE_SOCKET.into();
    }
    env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/state")).join("plugover/host.sock")
}

fn run(cli: Cli) -> Result<()> {
    let call = |req: Request| hostd::call(&cli.socket, &req);
    let status = || hostd::ask::<api::Status>(&cli.socket, &Request::Status);
    let done = |msg: String| println!("{} {msg}", paint(GOOD.bold(), "✓"));
    match cli.cmd {
        Cmd::Setup(args) => setup::run(args)?,
        Cmd::Devices { json } => cli::devices(json, &state::load::<state::HostConfig>(&config_dir().join("host.toml")).unwrap_or_default().label)?,
        Cmd::Relay { port, state } => std::sync::Arc::new(relay::Relay::open(SYS.into(), state)?).serve(port)?,
        Cmd::Fix { what } => {
            for what in what {
                print!("{}", setup::fix(&what)?);
            }
        }
        #[cfg(unix)]
        Cmd::RelayBridge { setup } => relay::local::bridge(&relay_state(), setup)?,
        Cmd::Code { anywhere, state } => print_code(&relay::open_pairing(&state, anywhere)?, anywhere),
        Cmd::Unpair { name, state } => {
            let (host, relay) = roles();
            let ours = |s: api::Status| s.relays.iter().any(|r| r.name == name || r.id == name);
            if host && (!relay || status().is_ok_and(ours)) {
                call(Request::Forget { relay: name.clone() })?;
                done(format!("Unpaired {}.", paint(BOLD, name)));
            } else {
                let h = relay::unpair(&state, &name)?;
                done(format!("Unpaired {}. Devices it had come back within a second.", paint(BOLD, &h.name)));
            }
        }
        Cmd::Share { device, how, all, with, takeover, state } => {
            let how: Vec<&str> = how.iter().map(String::as_str).collect();
            let with = with.as_deref();
            // A device that is not plugged in can still be named by its id.
            let id = |d: &str| if is_id(d) { Ok(d.to_lowercase()) } else { cli::local_id(d) };
            let warn = |risk: Option<catalog::Risk>| if let Some(r) = risk { eprintln!("{} {}", paint(term::WARN.bold(), "!"), relay::warning(r)) };
            let st = match (device.as_deref(), &how[..]) {
                (None, _) | (Some("all"), []) if all || device.is_some() => relay::share(&state, with, None)?,
                (None, _) => {
                    if let (Some(who), Some(allow)) = (with, &takeover) {
                        relay::set_takeover(&state, who, allow == "on")?;
                    }
                    let st: state::RelayState = state::load(&state)?;
                    anyhow::ensure!(with.is_none_or(|w| st.host(w).is_some()), "no paired receiver called {} (see `plugover status`)", with.unwrap_or_default());
                    st
                }
                (Some("only"), devices) if !devices.is_empty() => {
                    let chosen = devices.iter().map(|d| id(d).map(|id| (cli::local_risk(&id), id))).collect::<Result<Vec<_>>>()?;
                    chosen.iter().for_each(|(risk, _)| warn(*risk));
                    relay::share_only(&state, &chosen)?
                }
                (Some(d), [on @ ("on" | "off")]) => {
                    let (id, on) = (id(d)?, *on == "on");
                    let risk = cli::local_risk(&id);
                    warn(risk.filter(|_| on && with.is_none()));
                    let before: state::RelayState = state::load(&state)?;
                    let st = relay::share(&state, with, Some(relay::Change { device: &id, on, risk, narrow: with.is_some() }))?;
                    if on && with.is_none() && before.shares(&id, risk) {
                        println!("{} was shared already. To share nothing else: {}", paint(BOLD, d), cmd(&format!("plugover share only {id}")));
                    }
                    st
                }
                _ => anyhow::bail!("say it like {}, {} or {}", cmd("plugover share g29 off"), cmd("plugover share only g29"), cmd("plugover share all")),
            };
            print_share(&st, with);
        }
        Cmd::Allow { computer, what: None, state } => cli::print_rights(&state::load(&state)?, &computer)?,
        Cmd::Allow { computer, what: Some(what), state } => done(cli::set_right(&state, &computer, &what, true)?),
        Cmd::Deny { computer, what, state } => done(cli::set_right(&state, &computer, &what, false)?),
        #[cfg(windows)]
        Cmd::Host { supervise: true, .. } => setup::supervise()?,
        Cmd::Host {
            config,
            #[cfg(target_os = "linux")]
            cable,
            ..
        } => {
            #[cfg(target_os = "linux")]
            if cable {
                cable::start()?;
            }
            // For the test of going back to an earlier version (driver.yml).
            #[cfg(all(windows, debug_assertions))]
            anyhow::ensure!(!program_data().join("broken").exists(), "this version is broken on purpose");
            #[cfg(windows)]
            setup::finish_usbip();
            #[cfg(target_os = "linux")]
            if let Some(bin) = setup::service_binary(false) {
                maintenance::sweep(&bin, 3600);
                maintenance::recall_failure();
                if let Err(e) = setup::add_launcher(false) {
                    eprintln!("no entry in the app menu: {e:#}");
                }
            }
            hostd::Daemon::open(SYS.into(), config)?.run(&cli.socket)?
        }
        Cmd::Doctor { report: true, state } => setup::report(&cli.socket, &config_dir().join("host.toml"), &state),
        Cmd::Doctor { report: false, state } => {
            if !doctor::run(&cli.socket, &config_dir().join("host.toml"), &state) {
                std::process::exit(1);
            }
        }
        #[cfg(any(target_os = "linux", windows))]
        Cmd::Games { program, programs, watch } => cli::games(&program, programs, watch),
        #[cfg(any(target_os = "linux", windows))]
        Cmd::Automations { what } => {
            let all = || -> Result<Vec<automations::Automation>> { Ok(serde_json::from_value(call(Request::Automations { set: None })?["automations"].take())?) };
            match what {
                None => cli::automations(&all()?, &status()?),
                Some(what @ (AutomationsCmd::On { .. } | AutomationsCmd::Off { .. })) => {
                    let (on, numbers) = match what {
                        AutomationsCmd::On { numbers } => (true, numbers),
                        AutomationsCmd::Off { numbers } => (false, numbers),
                        _ => unreachable!(),
                    };
                    let list = cli::turn(all()?, &numbers, on)?;
                    call(Request::Automations { set: Some(list.clone()) })?;
                    cli::automations(&list, &status()?);
                }
                Some(AutomationsCmd::Export { numbers }) => print!("{}", cli::export(all()?, &numbers, &status()?)?),
                Some(AutomationsCmd::Import { file, replace, check }) => {
                    let (list, read) = cli::import(all()?, &file, replace, &status()?)?;
                    if check {
                        done(format!("{read} can be used here."));
                        return Ok(());
                    }
                    call(Request::Automations { set: Some(list) })?;
                    done(format!("{} {read}.", if replace { "The automations here are now these" } else { "Added" }));
                }
            }
        }
        #[cfg(any(target_os = "linux", windows))]
        Cmd::Run { number } => {
            call(Request::Automation { id: number, on: true, trial: false })?;
            done(format!("Started automation {number}."));
        }
        Cmd::Logs { relay, host, follow, lines } => {
            let role = if relay { Some(setup::Role::Relay) } else if host { Some(setup::Role::Host) } else { None };
            setup::logs(role, follow, lines)?
        }
        #[cfg(target_os = "linux")]
        Cmd::Update { relay_job: true, .. } => maintenance::relay_job()?,
        #[cfg(target_os = "linux")]
        Cmd::Update { host_job: Some(job), .. } => maintenance::host_job(&job[0], job[1].as_ref())?,
        Cmd::Update { notify: Some(state), .. } => {
            let on = state == "on";
            call(Request::App { action: "update-checks".into(), body: serde_json::json!({ "on": on }) })?;
            done(if on { "Plugover looks for new releases twice a day." } else { "Plugover looks for new releases only when you ask." }.into());
        }
        Cmd::Update { check, yes, .. } => setup::update(check, yes)?,
        Cmd::Status { json } => {
            let (host, relay) = roles();
            if json {
                anyhow::ensure!(host || !relay, "on a sender, use plugover devices --json");
                println!("{}", serde_json::to_string_pretty(&call(Request::Status)?)?)
            } else {
                if host || !relay {
                    print_status(&status()?);
                }
                // Both roles here: the relay's side follows.
                if relay {
                    if host {
                        println!();
                    }
                    cli::print_relay_status(state::load(&relay_state()).ok().as_ref());
                }
            }
        }
        Cmd::Settings { what: SettingsCmd::Export } => print!("{}", backup::write(&cli.socket)?),
        Cmd::Settings { what: SettingsCmd::Import { file } } => {
            backup::put(&cli.socket, &backup::read(&cli::text_of(&file)?)?)?;
            done("The settings here are those of the file now.".into());
        }
        Cmd::Discover => print_discovered(&hostd::ask(&cli.socket, &Request::Discover)?),
        Cmd::Pair { with, code } => {
            let (address, said) = cli::pairing(&with)?;
            let address = match address {
                Some(a) => a,
                None => choose_relay()?,
            };
            let code = match code.or(said) {
                Some(c) => c,
                None => ask(&format!("Code from {} on the sender: ", cmd(if cfg!(windows) { "plugover code" } else { "sudo plugover code" })))?,
            };
            let v = call(Request::Pair { address, code })?;
            done(format!("Paired with {}.", paint(BOLD, v["relay"]["name"].as_str().unwrap_or("the sender"))));
            println!("{} {}", paint(DIM, "Next, pick devices:"), cmd("plugover status"));
        }
        Cmd::Rename { device, name, named, kind, reset, only_this } => {
            let name = name.or(named);
            if !reset && name.is_none() && kind.is_none() {
                anyhow::bail!("say its new name, such as {}, or pass --kind or --reset", cmd("plugover rename g29 \"My wheel\""));
            }
            if only_this {
                let d = cli::find_device(&status()?, None, Some(&device), false, |_| true)?;
                call(Request::DeviceName { relay: d.relay, device: d.id, busid: d.busid.clone(), serial: d.serial, name: name.clone() })?;
                done(format!("{} now shows as {}.", paint(ACCENT, &d.busid), name.map_or_else(|| "its model does".into(), |n| paint(BOLD, n))));
                return Ok(());
            }
            let device = if is_id(&device) { device } else { cli::find_device(&status()?, None, Some(&device), true, |_| true)?.id };
            call(Request::Label { device: device.clone(), name: name.clone(), kind })?;
            let what = match (name, kind) {
                (None, None) => "what Plugover detects".to_string(),
                (Some(n), None) => paint(BOLD, n),
                (None, Some(k)) => paint(BOLD, k.label()),
                (Some(n), Some(k)) => format!("{} ({})", paint(BOLD, n), k.label()),
            };
            done(format!("{} now shows as {what}.", paint(ACCENT, &device)));
        }
        Cmd::Auto { device, state, relay, port, serial, only_this, mode } => {
            // `plugover auto on` names no device: ask which.
            let (device, state) = match (device, state) {
                (Some(d), None) if AUTO.contains(&d.as_str()) => (None, d),
                (d, Some(s)) => (d, s),
                (_, None) => anyhow::bail!("say on or off, such as {}", cmd("plugover auto g29 on")),
            };
            let on = state != "off";
            let mode = match state.as_str() {
                "always" => Some(state::Mode::Always),
                "streams" => Some(state::Mode::Session),
                _ => mode,
            };
            // A vendor:product id needs no device plugged in: a rule can wait for one.
            let found = match device {
                Some(d) if !only_this && is_id(&d) => cli::Found { relay: relay.clone().unwrap_or_default(), id: d.clone(), title: d, ..Default::default() },
                d => cli::find_device(&status()?, relay.as_deref(), d.as_deref(), !only_this, |_| true)?,
            };
            let (port, serial) = if only_this { found.only_this } else { (port, serial) };
            let device = found.auto_model.unwrap_or(found.id);
            let relay = Some(found.relay).filter(|r| !r.is_empty());
            call(Request::Auto { relay, device: device.clone(), on, port: port.clone(), serial: serial.clone(), mode })?;
            let what = match (&port, &serial) {
                (Some(p), _) => format!("{} on port {}", paint(BOLD, &found.title), paint(BOLD, p)),
                (_, Some(s)) => format!("{} with serial number {}", paint(BOLD, &found.title), paint(BOLD, s)),
                _ if found.title == device => paint(ACCENT, &device),
                _ => format!("every {} ({})", paint(BOLD, &found.title), paint(ACCENT, &device)),
            };
            let setting = match mode {
                Some(state::Mode::Always) if on => "on, always,",
                Some(state::Mode::Session) if on => "on during streams",
                _ if on => "on",
                _ => "off",
            };
            done(format!("Auto is {setting} for {what}."));
        }
        Cmd::Completions { shell } => std::io::Write::write_all(&mut std::io::stdout(), &completion(shell))?,
        Cmd::Open => setup::open(&cli.socket)?,
        Cmd::Quit => {
            call(Request::Quit)?;
            done("Plugover stopped. Its devices are back with the sender.".into());
        }
        #[cfg(feature = "window")]
        Cmd::Window { args } => {
            #[cfg(windows)]
            if window_roles().0 {
                setup::start_if_stopped(&cli.socket)?;
            }
            window::run(cli.socket, window_roles(), args)
        }
        #[cfg(any(target_os = "linux", windows))]
        Cmd::Bluetooth(b) => match b {
            BluetoothCmd::Scan { seconds } => {
                println!("{}", paint(DIM, format!("Looking for {seconds} s; put controllers in pairing mode now.")));
                let found = bluetooth::scan(seconds)?;
                if found.is_empty() {
                    println!("No Bluetooth input devices found.");
                }
                for d in found {
                    let state = if d.connected { paint(GOOD, "connected") } else if d.paired { paint(DIM, "paired") } else { paint(ACCENT, "pairable") };
                    println!("  {}  {}  {state}", paint(BOLD, &d.address), d.name);
                }
            }
            BluetoothCmd::Pair { address } => {
                bluetooth::pair(&bluetooth::address(&address)?)?;
                done(format!("Paired {}. Receivers see it while it is connected.", paint(BOLD, &address)));
            }
            BluetoothCmd::Forget { address } => {
                bluetooth::forget(&bluetooth::address(&address)?)?;
                done(format!("Forgot {}.", paint(BOLD, &address)));
            }
        },
        #[cfg(not(any(target_os = "linux", windows)))]
        Cmd::Bluetooth(_) => anyhow::bail!("Bluetooth works on Linux and Windows senders"),
        Cmd::Session { state, source, ttl, port, hook } => {
            if let Err(e) = call(Request::Session { active: state == "start", source, ttl, port }) {
                anyhow::ensure!(hook, e);
                eprintln!("plugover: {e:#}");
            }
        }
        Cmd::Connect { device, relay, take } => {
            let found = cli::find_device(&status()?, relay.as_deref(), device.as_deref(), false, |d| d.state != api::DeviceState::Here)?;
            call(Request::Attach { relay: Some(found.relay), busid: found.busid.clone(), take, expected_owner: None })?;
            done(format!("Connected {}.", paint(BOLD, &found.title)));
        }
        Cmd::Desktop { device, state } => {
            let on = state == "on";
            let device = if is_id(&device) { device } else { cli::find_device(&status()?, None, Some(&device), true, |_| true)?.id };
            call(Request::Desktop { device: device.clone(), on })?;
            done(if on {
                format!("{} stays with this computer's desktop during streams.", paint(BOLD, &device))
            } else {
                format!("{} goes into the game when a stream runs it on its own screen.", paint(BOLD, &device))
            });
        }
        Cmd::Return { device, relay } => {
            let found = cli::find_device(&status()?, relay.as_deref(), device.as_deref(), false, |d| d.state == api::DeviceState::Here)?;
            call(Request::Detach { relay: Some(found.relay), busid: found.busid })?;
            done(format!("Returned {}. It stays with the sender until you connect it or a stream starts.", paint(BOLD, &found.title)));
        }
    }
    Ok(())
}

/// Started from Explorer rather than a terminal: the console window is ours alone.
#[cfg(windows)]
fn double_clicked() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 2];
    // SAFETY: the buffer is valid for the two entries we say it holds.
    unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 }
}

/// What `plugover auto` turns a device to.
const AUTO: [&str; 4] = ["on", "off", "always", "streams"];

/// Whether `s` is a vendor:product id such as 046d:c24f.
fn is_id(s: &str) -> bool {
    s.len() == 9 && s.as_bytes()[4] == b':' && s.chars().enumerate().all(|(i, c)| i == 4 || c.is_ascii_hexdigit())
}

/// Whether this computer is set up as the host, and as the relay.
fn roles() -> (bool, bool) {
    roles_with(&endpoint(), &config_dir().join("host.toml"), &relay_state())
}

/// The roles with settings here. An uninstalled role leaves its settings, so with both, the
/// installed ones count, unless none is, as in a build being worked on.
fn roles_with(endpoint: &Path, host_config: &Path, relay_state: &Path) -> (bool, bool) {
    match (endpoint.exists() || host_config.exists(), relay_state.exists()) {
        (true, true) => match setup::installed() {
            (false, false) => (true, true),
            (relay, host) => (host, relay),
        },
        found => found,
    }
}

/// The roles the window shows: the installed ones, as an uninstalled one may leave its settings, or
/// in a build being worked on, what has settings here.
fn window_roles() -> (bool, bool) {
    match setup::installed() {
        (false, false) => match roles() {
            (_, false) => (true, false),
            found => found,
        },
        // One for the cable belongs to root, and a window to who sits here.
        #[cfg(not(windows))]
        (true, true) if setup::cable() => (false, true),
        (relay, host) => (host, relay),
    }
}

/// `plugover` on its own: the mark, what to do next, and the commands.
fn welcome() {
    let (host, relay) = roles();
    let paired = || state::load::<state::HostConfig>(&config_dir().join("host.toml")).is_ok_and(|c| !c.relay.is_empty());
    let next = match (host, relay) {
        (false, false) => format!("Start with {}", cmd("plugover setup")),
        (true, _) if !paired() => format!("Next, pair a sender: {}", cmd("plugover pair")),
        _ => String::new(),
    };
    term::logo([String::new(), format!("{} {}", paint(BOLD, "plugover"), paint(DIM, proto::VERSION)), paint(DIM, ABOUT), next]);
    let help = command().render_help().ansi().to_string();
    // The first line says what Plugover is, which the mark already does.
    print!("{}", help.split_once("\n\n").map_or(help.as_str(), |(_, rest)| rest));
}

/// Commands by where they are used, in the order `plugover --help` lists them.
const HOST_COMMANDS: &[&str] = &["open", "status", "pair", "unpair", "connect", "return", "auto", "rename"];
const HOST_MORE: &[&str] = &[
    #[cfg(any(target_os = "linux", windows))]
    "automations",
    #[cfg(any(target_os = "linux", windows))]
    "run",
    #[cfg(any(target_os = "linux", windows))]
    "games",
    "desktop",
    "session",
    "settings",
    "discover",
    "quit",
];
const RELAY_COMMANDS: &[&str] = &["open", "status", "code", "unpair", "share", "allow", "deny", "bluetooth"];
const SHARED_COMMANDS: &[&str] = &["setup", "update", "doctor", "logs"];

/// The command line. Its help lists commands by role, and only for the roles set up here (all of
/// them when none is); the others still work.
fn command() -> clap::Command {
    let (host, relay) = roles();
    let cli = Cli::command();
    let heading = clap::builder::styling::Style::new().bold().underline();
    let mut listing = String::new();
    for (title, names, shown) in [
        ("Receiver", HOST_COMMANDS, host || !relay),
        ("Sender", RELAY_COMMANDS, relay || !host),
        ("More for the receiver", HOST_MORE, host || !relay),
        ("Setup and help", SHARED_COMMANDS, true),
    ] {
        if !shown {
            continue;
        }
        listing += &format!("{heading}{title}:{heading:#}\n");
        // status and unpair serve both roles; listed once when both are.
        let again = |n: &&&str| title == "Sender" && (host || !relay) && HOST_COMMANDS.contains(n);
        for name in names.iter().filter(|n| !again(n)) {
            let about = cli.find_subcommand(name).and_then(|c| c.get_about()).map(|a| a.to_string()).unwrap_or_default();
            listing += &format!("  {}{name:<12}{:#} {}\n", term::ACCENT.bold(), term::ACCENT.bold(), about.trim_end_matches('.'));
        }
        listing += "\n";
    }
    let template = format!("{{about-with-newline}}\n{{usage-heading}} {{usage}}\n\n{listing}{heading}Options:{heading:#}\n{{options}}\n\nGuide: {DOCS}");
    cli.help_template(template)
}

fn main() -> ExitCode {
    clap_complete::CompleteEnv::with_factory(Cli::command).complete();
    #[cfg(windows)]
    if env::args_os().len() == 1 && double_clicked() {
        #[cfg(feature = "window")]
        let args = setup::Args { window: true, ..Default::default() };
        #[cfg(not(feature = "window"))]
        let args = setup::Args { pause: true, ..Default::default() };
        return if setup::run(args).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    if env::args_os().len() == 1 {
        welcome();
        return ExitCode::SUCCESS;
    }
    let cli = Cli::from_arg_matches(&command().get_matches()).unwrap_or_else(|e| e.exit());
    let Err(e) = run(cli) else { return ExitCode::SUCCESS };
    if e.is::<setup::Reported>() {
        return ExitCode::FAILURE;
    }
    eprintln!("{} {e:#}", paint(BAD.bold(), "error:"));
    let denied = e.chain().any(|c| c.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied));
    if denied {
        eprintln!("  {} this needs more rights; {SUDO}", paint(DIM, "→"));
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod completion_tests {
    #[test]
    fn setup_takes_the_role_names_an_old_updater_passes() {
        use clap::Parser;
        for args in [&["setup", "--relay", "--yes"][..], &["setup", "--host", "--yes"], &["setup", "--sender"], &["setup", "--sender", "--receiver"]] {
            crate::Cli::try_parse_from([&["plugover"], args].concat()).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        }
    }

    #[test]
    fn what_was_typed_before_still_works() {
        use clap::Parser;
        for line in [
            "attach g29 --take", "detach g29", "label g29 --name Wheel", "label 0eb7:0020 --kind wheel", "auto g29 on --mode session", "pair 10.0.0.2 --code 123456",
            "share g29 on", "share --all", "share g29 off --with laptop", "share --with laptop", "share --with laptop --takeover off", "devices --json",
            // The Sunshine hook, which stays in its settings.
            "session start --hook --source sunshine --port 47990",
        ] {
            crate::Cli::try_parse_from(std::iter::once("plugover").chain(line.split(' '))).unwrap_or_else(|e| panic!("{line}: {e}"));
        }
    }

    #[test]
    fn help_lists_every_command_once() {
        use clap::CommandFactory;
        let listed = [super::HOST_COMMANDS, super::HOST_MORE, super::RELAY_COMMANDS, super::SHARED_COMMANDS].concat();
        for c in crate::Cli::command().get_subcommands().filter(|c| !c.is_hide_set()) {
            assert!(listed.contains(&c.get_name()), "{} is in no list", c.get_name());
        }
        for name in listed {
            assert!(crate::Cli::command().find_subcommand(name).is_some(), "there is no {name}");
        }
    }

    #[test]
    fn every_shell_gets_a_script() {
        use clap_complete::Shell;
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell, Shell::Elvish] {
            let script = String::from_utf8(super::completion(shell)).unwrap();
            assert!(script.contains("plugover"), "{shell}");
        }
    }
}
