//! The relay's own window: what it may see and change here. Only root (administrators on Windows)
//! reaches this; a window running as someone else goes through `plugover relay-bridge`, which the
//! desktop asks a password for. On Android the screens are in the same process and ask directly.

use super::*;
#[cfg(not(target_os = "android"))]
use crate::hostd;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Loopback port of the Windows relay.
#[cfg(windows)]
const PORT: u16 = 7277;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Ask {
    Status,
    /// Turns a model (vendor:product) on or off, for every paired computer or for `host`.
    Share {
        device: String,
        on: bool,
        #[serde(default)]
        host: Option<String>,
    },
    /// Whether a model nobody turned on or off yet is shared.
    NewDevices { shared: bool },
    /// Whether `host` may take devices others have.
    Takeover { host: String, allow: bool },
    /// Whether `host` may manage this relay.
    Managing { host: String, allow: bool },
    Unpair { host: String },
    /// Opens pairing with a new code.
    Code { anywhere: bool },
    /// Takes a lent device back. The computer that has it may ask for it again while it is shared.
    TakeBack { busid: String },
    Manage { action: Action },
    Diagnose,
}

/// The relay as its own window shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Here {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Where other computers reach it.
    pub addresses: Vec<String>,
    pub new_devices: bool,
    pub devices: Vec<Shared>,
    pub computers: Vec<Computer>,
    pub pairing: Option<Pairing>,
    /// Tailscale runs here, and the firewall keeps its computers out.
    #[serde(default)]
    pub tailscale_shut: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// `blocked` says why it can never be shared.
    #[serde(flatten)]
    pub info: DeviceInfo,
    pub shared: bool,
    /// Where this computer uses the drive itself.
    #[serde(default)]
    pub used_here: Vec<String>,
    /// Ids of the paired computers that may not use it.
    #[serde(default)]
    pub not_for: Vec<String>,
}

#[cfg(any(feature = "window", target_os = "android"))]
impl Shared {
    /// Which of the paired receivers may not use it, in words.
    pub fn kept_from(&self, here: &Here) -> Option<String> {
        let off: Vec<&Computer> = here.computers.iter().filter(|c| self.not_for.contains(&c.id)).collect();
        match off.as_slice() {
            [] => None,
            [one] => Some(format!("Not for {}", one.name)),
            more => Some(format!("Not for {} of {} receivers", more.len(), here.computers.len())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub free_only: bool,
    /// It may not manage this relay.
    #[serde(default)]
    pub no_manage: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pairing {
    pub code: String,
    /// Unix seconds.
    pub expires: u64,
    pub anywhere: bool,
}

#[cfg(not(target_os = "android"))]
/// Where the relay whose settings are at `state_path` listens: a socket on Linux, the token file on
/// Windows.
pub fn endpoint(state_path: &Path) -> PathBuf {
    if cfg!(windows) { state_path.with_file_name("api").join("relay-token") } else { state_path.with_file_name("relay.sock") }
}

impl Relay {
    /// Lets the window here in, on a thread of its own.
    #[cfg(not(target_os = "android"))]
    pub(super) fn listen_here(self: &Arc<Self>) -> Result<()> {
        let at = endpoint(&self.state_path);
        #[cfg(unix)]
        let (listener, token) = {
            use std::os::unix::{fs::PermissionsExt, net::UnixListener};
            let _ = fs::remove_file(&at);
            let listener = UnixListener::bind(&at).with_context(|| format!("listening on {}", at.display()))?;
            fs::set_permissions(&at, fs::Permissions::from_mode(0o600))?;
            (listener, None::<String>)
        };
        #[cfg(windows)]
        let (listener, token) = {
            let token = hex::encode(auth::random::<16>());
            fs::create_dir_all(at.parent().context("no folder for the token")?)?;
            fs::write(&at, &token).with_context(|| format!("writing {}", at.display()))?;
            (TcpListener::bind(("127.0.0.1", PORT)).with_context(|| format!("listening on 127.0.0.1:{PORT}"))?, Some(token))
        };
        let me = self.clone();
        thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (me, token) = (me.clone(), token.clone());
                thread::spawn(move || {
                    if let Ok(w) = conn.try_clone() {
                        me.answer_here(conn, w, token.as_deref());
                    }
                });
            }
        });
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    fn answer_here(&self, r: impl Read, mut w: impl Write, token: Option<&str>) {
        let mut r = BufReader::new(r);
        while let Ok(Some(line)) = proto::read_line(&mut r) {
            let reply = hostd::parse::<Ask>(&line, token)
                .and_then(|ask| self.do_here(ask))
                .and_then(hostd::reply)
                .unwrap_or_else(|e| json!({ "ok": false, "error": format!("{e:#}") }));
            if proto::send(&mut w, &reply).is_err() {
                break;
            }
        }
    }

    pub(crate) fn do_here(&self, ask: Ask) -> Result<Value> {
        let path = &self.state_path;
        match ask {
            Ask::Status => return Ok(serde_json::to_value(self.look_here()?)?),
            Ask::Share { device, on, host } => {
                let risk = self.risk_of(&device)?;
                share(path, host.as_deref(), Some(Change { device: &device, on, risk }))?;
            }
            Ask::NewDevices { shared } => {
                let here: Vec<String> = self.here(true)?.into_iter().filter(|d| d.risk.is_none() && d.identity.blocked.is_none()).map(|d| d.id).collect();
                state::update(path, |st: &mut RelayState| {
                    st.share_new(shared, &here);
                    Ok(())
                })?;
            }
            Ask::Takeover { host, allow } => drop(set_takeover(path, &host, allow)?),
            Ask::Managing { host, allow } => drop(set_managing(path, &host, allow)?),
            Ask::Unpair { host } => drop(unpair(path, &host)?),
            Ask::Code { anywhere } => drop(open_pairing(path, anywhere)?),
            Ask::TakeBack { busid } => {
                self.lent.lock().unwrap().get_mut(&busid).with_context(|| format!("no computer has {busid}"))?.taken = true;
                self.recalled.lock().unwrap().insert(busid);
                self.tend();
                self.bump();
            }
            Ask::Manage { action } => return self.manage(action, |_| Ok(())),
            #[cfg(target_os = "android")]
            Ask::Diagnose => return Ok(json!({ "healthy": true, "report": crate::android::log() })),
            #[cfg(not(target_os = "android"))]
            Ask::Diagnose => {
                let out = std::process::Command::new(std::env::current_exe()?).arg("doctor").arg("--state").arg(path).env("NO_COLOR", "1").env("PLUGOVER_FIXES", "1").output()?;
                let said = [out.stdout, out.stderr].concat();
                return Ok(json!({ "healthy": out.status.success(), "report": String::from_utf8_lossy(&said) }));
            }
        }
        Ok(json!({}))
    }

    /// Whether a model is one to share with care: as plugged in now, or as it was turned on.
    fn risk_of(&self, device: &str) -> Result<Option<Risk>> {
        if let Some(d) = self.here(false)?.into_iter().find(|d| d.id == device) {
            return Ok(d.risk);
        }
        Ok(self.state()?.risky.iter().any(|d| d == device).then_some(Risk::Storage))
    }

    pub(crate) fn look_here(&self) -> Result<Here> {
        let st = self.state()?;
        let plugged = self.devices()?;
        let devices = self
            .here(true)?
            .into_iter()
            .map(|info| Shared {
                shared: info.identity.blocked.is_none() && st.shares(&info.id, info.risk),
                used_here: match plugged.iter().find(|d| d.dev.busid == info.busid) {
                    Some(d) if info.risk == Some(Risk::Storage) => self.in_use_here(d).unwrap_or_default(),
                    _ => Vec::new(),
                },
                not_for: st.hosts.iter().filter(|h| !h.may_use(&info.id)).map(|h| h.id.clone()).collect(),
                info,
            })
            .collect();
        let online = self.online.lock().unwrap();
        let port = st.port.unwrap_or(proto::DEFAULT_PORT);
        Ok(Here {
            id: self.id.clone(),
            name: self.name.clone(),
            version: proto::VERSION.into(),
            addresses: net::addresses().into_iter().map(|ip| if port == proto::DEFAULT_PORT { ip.to_string() } else { SocketAddr::new(ip, port).to_string() }).collect(),
            new_devices: st.share.is_none(),
            devices,
            computers: st.hosts.iter().map(|h| Computer { id: h.id.clone(), name: h.name.clone(), online: online.get(&h.id).is_some_and(|n| *n > 0), free_only: h.free_only, no_manage: h.no_manage }).collect(),
            pairing: state::load::<PairingWindow>(&PairingWindow::path(&self.state_path)).ok().filter(PairingWindow::is_open).map(|w| Pairing { code: w.code, expires: w.expires, anywhere: w.anywhere }),
            // Android has no firewall of its own.
            #[cfg(target_os = "android")]
            tailscale_shut: false,
            #[cfg(not(target_os = "android"))]
            tailscale_shut: crate::setup::tailscale_shut(),
        })
    }
}

/// A host's control connection, counted while it lives.
pub(super) struct Online<'a>(&'a Relay, String);

impl<'a> Online<'a> {
    pub(super) fn new(relay: &'a Relay, host: &str) -> Self {
        *relay.online.lock().unwrap().entry(host.into()).or_default() += 1;
        Self(relay, host.into())
    }
}

impl Drop for Online<'_> {
    fn drop(&mut self) {
        if let Some(n) = self.0.online.lock().unwrap().get_mut(&self.1) {
            *n -= 1;
        }
    }
}

/// Said when only an administrator may reach the relay and nobody was asked to be one.
#[cfg(all(any(feature = "window", test), not(target_os = "android")))]
pub const LOCKED: &str = "this needs an administrator";

/// An open way to the relay on this computer.
#[cfg(all(any(feature = "window", test), not(target_os = "android")))]
pub struct Link {
    r: BufReader<Box<dyn Read + Send>>,
    w: Box<dyn Write + Send>,
    token: Option<String>,
    bridge: Option<std::process::Child>,
}

#[cfg(all(any(feature = "window", test), not(target_os = "android")))]
impl Link {
    /// Connects to the relay. Without the rights for that, `bridge` is run as root, for which the
    /// desktop asks for a password.
    pub fn open(state_path: &Path, bridge: Option<&Path>) -> Result<Self> {
        let at = endpoint(state_path);
        #[cfg(windows)]
        {
            let _ = bridge;
            let token = fs::read_to_string(&at).context("the sender is not running")?;
            let s = TcpStream::connect(("127.0.0.1", PORT)).context("the sender is not running")?;
            Ok(Self { r: BufReader::new(Box::new(s.try_clone()?)), w: Box::new(s), token: Some(token), bridge: None })
        }
        #[cfg(unix)]
        match std::os::unix::net::UnixStream::connect(&at) {
            Ok(s) => Ok(Self { r: BufReader::new(Box::new(s.try_clone()?)), w: Box::new(s), token: None, bridge: None }),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Self::through(bridge.context(LOCKED)?, &["relay-bridge"]),
            Err(e) => Err(anyhow!(e).context("the sender on this computer does not answer; it may be stopped, or older than 0.20")),
        }
    }

    /// Sets the sender up on this computer, and stays as the way to it: one password for both.
    #[cfg(all(unix, feature = "window"))]
    pub fn set_up(program: &Path) -> Result<Self> {
        Self::through(program, &["relay-bridge", "--setup"])
    }

    /// Runs `program` as root, for which the desktop asks for a password.
    #[cfg(unix)]
    fn through(program: &Path, args: &[&str]) -> Result<Self> {
        let mut child = std::process::Command::new("pkexec")
            .arg(program)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => anyhow!("this system has no pkexec, which asks for the password; the plugover commands on this computer do the same with sudo"),
                _ => anyhow!(e).context("asking for the password"),
            })?;
        let (r, w) = (child.stdout.take().context("no way to read")?, child.stdin.take().context("no way to write")?);
        Ok(Self { r: BufReader::new(Box::new(r)), w: Box::new(w), token: None, bridge: Some(child) })
    }

    /// Asks one thing. The outer error means the link is gone, the inner one that the relay said no.
    pub fn ask<T: serde::de::DeserializeOwned>(&mut self, ask: &Ask) -> Result<Result<T, String>> {
        let mut msg = serde_json::to_value(ask)?;
        if let Some(token) = &self.token {
            msg["token"] = token.trim().into();
        }
        let answer = proto::send(&mut self.w, &msg).map_err(anyhow::Error::from).and_then(|()| Ok(proto::recv::<Value>(&mut self.r)?));
        let answer = answer.map_err(|e| match self.bridge.take().and_then(|mut c| c.wait().ok()).and_then(|s| s.code()) {
            // What pkexec says when the question was closed, or nobody could be asked.
            Some(126) => anyhow!("The password was not given."),
            Some(127) => anyhow!("This desktop did not allow it. The plugover commands on this computer do the same with sudo."),
            _ => e.context("the sender on this computer stopped answering"),
        })?;
        Ok(match answer["ok"] == true {
            true => Ok(serde_json::from_value(answer).context("the sender answered something this version does not understand")?),
            false => Err(answer["error"].as_str().unwrap_or("request failed").into()),
        })
    }
}

/// `plugover setup --sender` with its words kept from this process's output, where answers go.
#[cfg(all(unix, not(target_os = "android")))]
fn set_up(state_path: &Path) -> Result<()> {
    let done = std::process::Command::new(std::env::current_exe()?).args(["setup", "--sender", "--yes"]).stdin(std::process::Stdio::null()).output()?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        let why = said.lines().map(str::trim).find_map(|l| l.strip_prefix("error: ")).unwrap_or("setup did not finish");
        return Err(anyhow!("{why}"));
    }
    crate::setup::wait_for("the sender", || std::os::unix::net::UnixStream::connect(endpoint(state_path)).is_ok())
}

/// Joins this process's input and output to the relay's socket, for a window without its rights.
/// `setup`: there is no relay yet, so it is set up first.
#[cfg(all(unix, not(target_os = "android")))]
pub fn bridge(state_path: &Path, setup: bool) -> Result<()> {
    use std::os::unix::net::UnixStream;
    let (mut asked, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
    if setup && let Err(e) = set_up(state_path) {
        proto::read_line(&mut asked)?;
        writeln!(out, "{}", json!({ "ok": false, "error": format!("{e:#}") }))?;
        return Ok(());
    }
    // An update restarts the relay. The window should not ask for the password again after that.
    let mut open: Option<BufReader<UnixStream>> = None;
    while let Some(line) = proto::read_line(&mut asked)? {
        let mut pass = || -> Result<String> {
            if open.is_none() {
                open = Some(BufReader::new(UnixStream::connect(endpoint(state_path)).context("the sender is not running")?));
            }
            let s = open.as_mut().unwrap();
            s.get_mut().write_all(line.as_bytes())?;
            proto::read_line(s)?.context("the sender is restarting")
        };
        let answer = pass().unwrap_or_else(|e| {
            open = None;
            format!("{}\n", json!({ "ok": false, "error": format!("{e:#}") }))
        });
        out.write_all(answer.as_bytes())?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_window_here_shares_and_pairs_through_the_socket() {
        let root = std::env::temp_dir().join(format!("plugover-here-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (busid, id) in [("1-1", "c24f"), ("1-2", "c294")] {
            let dev = root.join("sys/bus/usb/devices").join(busid);
            let iface = dev.join(format!("{busid}:1.0"));
            fs::create_dir_all(&iface).unwrap();
            fs::write(iface.join("bInterfaceClass"), "03").unwrap();
            for (f, v) in [("busnum", "1"), ("devnum", "5"), ("speed", "480"), ("idVendor", "046d"), ("idProduct", id)] {
                fs::write(dev.join(f), v).unwrap();
            }
        }
        let rules = root.join("relay.toml");
        let laptop = PairedHost { id: hex::encode([2; 8]), name: "laptop".into(), key: hex::encode([2; 32]), ..Default::default() };
        state::save(&rules, &RelayState { id: "r1".into(), hosts: vec![laptop.clone()], ..Default::default() }).unwrap();
        let relay = Arc::new(Relay::open(root.join("sys"), rules.clone()).unwrap());
        relay.listen_here().unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(endpoint(&rules)).unwrap().permissions().mode() & 0o777, 0o600);

        let mut link = Link::open(&rules, None).unwrap();
        let mut told = |ask: Ask| {
            link.ask::<Value>(&ask).unwrap()?;
            Ok::<Here, String>(link.ask::<Here>(&Ask::Status).unwrap().unwrap())
        };
        let shared = |h: &Here| h.devices.iter().map(|d| d.shared).collect::<Vec<_>>();
        let wheel = || "046d:c24f".to_string();
        let start = told(Ask::Status).unwrap();
        assert!(start.new_devices && shared(&start) == [true, true] && !start.computers[0].online && start.pairing.is_none());

        let off = told(Ask::Share { device: wheel(), on: false, host: None }).unwrap();
        assert!(off.new_devices && shared(&off) == [false, true]);
        let fixed = told(Ask::NewDevices { shared: false }).unwrap();
        assert!(!fixed.new_devices && shared(&fixed) == [false, true], "what was shared stays so");
        assert_eq!(relay.state().unwrap().share.as_deref(), Some(&["046d:c294".to_string()][..]));
        let again = told(Ask::NewDevices { shared: true }).unwrap();
        assert!(again.new_devices && shared(&again) == [false, true], "and what was not");

        let narrowed = told(Ask::Share { device: "046d:c294".into(), on: false, host: Some(laptop.id.clone()) }).unwrap();
        assert_eq!((shared(&narrowed), &narrowed.devices[1].not_for), (vec![false, true], &vec![laptop.id.clone()]));
        assert!(told(Ask::Takeover { host: laptop.id.clone(), allow: false }).unwrap().computers[0].free_only);
        assert!(told(Ask::Managing { host: laptop.id.clone(), allow: false }).unwrap().computers[0].no_manage);
        let code = told(Ask::Code { anywhere: true }).unwrap().pairing.unwrap();
        assert!(code.code.len() == 6 && code.anywhere && code.expires > state::now());
        assert!(told(Ask::TakeBack { busid: "1-1".into() }).unwrap_err().contains("no computer has 1-1"));
        assert!(told(Ask::Unpair { host: laptop.id }).unwrap().computers.is_empty());

        let counted = Online::new(&relay, "a");
        assert_eq!(relay.online.lock().unwrap()["a"], 1);
        drop(counted);
        assert_eq!(relay.online.lock().unwrap()["a"], 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_token_is_asked_for_where_anyone_can_connect() {
        let line = r#"{"op":"status"}"#;
        assert!(hostd::parse::<Ask>(line, Some("secret")).is_err());
        assert!(hostd::parse::<Ask>(r#"{"op":"status","token":"secret"}"#, Some("secret")).is_ok());
    }
}
