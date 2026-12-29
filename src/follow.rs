//! Streaming apps Plugover follows by reading their logs: Parsec and Steam Remote Play, which
//! have no hook, and Sunshine and its forks, whose hook ends a stream only when the game quits.
//! The host daemon polls each one now and then; `poll` says whether a stream runs, `client` whether
//! Sunshine's client left or came back.

use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    // Parsec hosts only on Windows (and macOS).
    #[cfg_attr(not(windows), allow(dead_code))]
    Parsec,
    Steam,
    Sunshine,
}

/// One followed app.
pub struct App {
    kind: Kind,
    /// The log.
    pub path: PathBuf,
    /// How far the log is read.
    offset: u64,
    /// Last few bytes before the cursor. A replacement log may already be longer than the old one.
    tail: Vec<u8>,
    /// Parsec's connected clients; for Steam, whether a stream runs; for Sunshine, one entry per
    /// connected client.
    clients: Vec<String>,
    /// The source name its leases use.
    source: String,
    title: String,
    /// Sunshine: since when no client has been connected during a stream.
    left: Option<Instant>,
    /// Sunshine: the stream here was ended because its client left, and the game still runs.
    ended: bool,
}

impl App {
    fn new(kind: Kind, path: PathBuf, source: &str, title: &str) -> App {
        App { kind, path, offset: 0, tail: Vec::new(), clients: Vec::new(), source: source.into(), title: title.into(), left: None, ended: false }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whether its hook starts and ends streams, so that `client` applies rather than `poll`.
    pub fn hooked(&self) -> bool {
        self.kind == Kind::Sunshine
    }

    /// Whether a stream runs now; `None` when the log cannot be read.
    pub fn poll(&mut self) -> Option<bool> {
        self.read().ok()?;
        // A crash writes no end line, so a stream also ends with the app. Sunshine's hosts are
        // probed on their port instead.
        let process = match self.kind {
            Kind::Parsec => Some("parsecd"),
            Kind::Steam => Some("steam"),
            Kind::Sunshine => None,
        };
        if !self.clients.is_empty() && process.is_some_and(|p| !running(p)) {
            self.clients.clear();
        }
        Some(!self.clients.is_empty())
    }

    /// For Sunshine and its forks: the hook's end runs only when the game quits, not when the
    /// client goes away. `Some(false)` when no client has been connected for `grace` while this
    /// source holds a stream (`held`), `Some(true)` when one comes back to a stream ended that way.
    pub fn client(&mut self, held: bool, grace: Duration) -> Option<bool> {
        self.read().ok()?;
        if !self.clients.is_empty() {
            self.left = None;
            return std::mem::take(&mut self.ended).then_some(true);
        }
        if !held {
            self.left = None;
            return None;
        }
        if self.left.get_or_insert_with(Instant::now).elapsed() < grace {
            return None;
        }
        self.left = None;
        self.ended = true;
        Some(false)
    }

    /// Reads what the log gained since the last poll. A log that shrank was started anew.
    fn read(&mut self) -> std::io::Result<()> {
        let mut f = fs::File::open(&self.path)?;
        let len = f.metadata()?.len();
        let mut previous = [0; 256];
        let tail = &mut previous[..self.tail.len()];
        f.seek(SeekFrom::Start(self.offset - tail.len() as u64))?;
        if len < self.offset || {
            f.read_exact(tail)?;
            tail != self.tail
        } {
            self.offset = 0;
            self.clients.clear();
            self.tail.clear();
            self.left = None;
            f.rewind()?;
        }
        let mut new = Vec::new();
        f.take(len - self.offset).read_to_end(&mut new)?;
        // Only whole lines; a half-written one waits for the next poll.
        let whole = new.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        self.offset += whole as u64;
        if whole > 0 {
            self.tail.extend_from_slice(&new[whole.saturating_sub(previous.len())..whole]);
            self.tail.drain(..self.tail.len().saturating_sub(previous.len()));
        }
        for line in String::from_utf8_lossy(&new[..whole]).lines() {
            self.line(line);
        }
        Ok(())
    }

    fn line(&mut self, line: &str) {
        let line = line.trim_end();
        match self.kind {
            // `[I 2024-03-08 11:12:10] name#123 connected.`, and a start line when parsecd starts.
            Kind::Parsec => {
                if line.contains("===== Parsec: Started =====") {
                    self.clients.clear();
                } else if let Some(who) = line.strip_suffix(" disconnected.").and_then(|l| l.split("] ").nth(1)) {
                    self.clients.retain(|c| c != who);
                } else if let Some(who) = line.strip_suffix(" connected.").and_then(|l| l.split("] ").nth(1))
                    && !self.clients.iter().any(|c| c == who)
                {
                    self.clients.push(who.to_string());
                }
            }
            // `[2026-10-15 12:00:00][1.0] Streaming started to Steam Deck at 192.168.1.6:1, ...`.
            // The end differs by capture: PipeWire on Linux, the encoder on Windows.
            Kind::Steam => {
                if line.contains("] Streaming started to ") {
                    self.clients = vec!["client".into()];
                } else if line.contains("PipeWire: Deinitializing streaming") || line.contains("Encoding complete") {
                    self.clients.clear();
                }
            }
            // `[2026-10-15 12:00:00.000]: Info: CLIENT CONNECTED`, a line per client. A client that
            // vanished logs `<address>: Ping Timeout` instead of disconnecting; when the game ends,
            // every stream ends with it.
            // ponytail: a client logged both ways counts twice; a game ending resets the count.
            Kind::Sunshine => {
                if line.ends_with("CLIENT CONNECTED") {
                    self.clients.push(String::new());
                } else if line.ends_with("CLIENT DISCONNECTED") || line.ends_with(": Ping Timeout") {
                    self.clients.pop();
                } else if line.ends_with("Process terminated") {
                    self.clients.clear();
                }
            }
        }
    }
}

/// The apps installed here.
pub fn find() -> Vec<App> {
    let mut apps = Vec::new();
    // Only hosts with Plugover's hook: it starts their streams, the log only follows the client.
    for host in crate::sunshine::find() {
        if let Ok(conf) = fs::read_to_string(&host.config)
            && crate::sunshine::hooked(&conf)
        {
            apps.push(App::new(Kind::Sunshine, crate::sunshine::log(&host, &conf), &host.name, &host.title()));
        }
    }
    #[cfg(target_os = "linux")]
    {
        let home = crate::home();
        for steam in [".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"] {
            let log = home.join(steam).join("logs/streaming_log.txt");
            if log.is_file() {
                apps.push(App::new(Kind::Steam, log, "steam", "Steam Remote Play"));
                break;
            }
        }
    }
    #[cfg(windows)]
    {
        // Parsec hosts only on Windows (and macOS). A shared install logs under ProgramData, a
        // per-user one under that user's AppData; the daemon runs as SYSTEM, so it looks in each.
        let shared = std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join(r"Parsec\log.txt"));
        let users = fs::read_dir(r"C:\Users").into_iter().flatten().flatten().map(|u| u.path().join(r"AppData\Roaming\Parsec\log.txt"));
        // The one written last, when several users have it.
        let newest = shared.into_iter().chain(users).filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p))).max();
        if let Some((_, log)) = newest {
            apps.push(App::new(Kind::Parsec, log, "parsec", "Parsec"));
        }
        let steam = std::env::var_os("ProgramFiles(x86)").map(|d| PathBuf::from(d).join(r"Steam\logs\streaming_log.txt"));
        if let Some(log) = steam.filter(|p| p.is_file()) {
            apps.push(App::new(Kind::Steam, log, "steam", "Steam Remote Play"));
        }
    }
    apps
}

/// Whether a process by this name runs.
fn running(name: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_dir("/proc")
            .map(|d| d.flatten().any(|p| fs::read_to_string(p.path().join("comm")).is_ok_and(|c| c.trim_end() == name)))
            .unwrap_or(true)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let image = format!("{name}.exe");
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {image}"), "/NH", "/FO", "CSV"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            // When it cannot tell, the stream goes on.
            .map_or(true, |o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&image.to_ascii_lowercase()))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = name;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn feed(kind: Kind, lines: &[&str]) -> bool {
        let mut a = App::new(kind, PathBuf::new(), "test", "Test");
        for l in lines {
            a.line(l);
        }
        !a.clients.is_empty()
    }

    #[test]
    fn parsec_counts_clients_and_restarts() {
        let on = "[I 2024-03-08 11:12:10] withlqs#9877093 connected.";
        let off = "[I 2024-03-08 11:12:13] withlqs#9877093 disconnected.";
        let other = "[I 2024-03-08 11:12:11] friend#1 connected.";
        assert!(feed(Kind::Parsec, &[on]));
        assert!(!feed(Kind::Parsec, &[on, off]));
        assert!(feed(Kind::Parsec, &[on, other, off]), "one client left");
        assert!(!feed(Kind::Parsec, &[on, "[I 2024-03-08 12:00:00] ===== Parsec: Started ====="]));
        assert!(!feed(Kind::Parsec, &["[D 2024-03-08 11:12:10] Virtual Display Driver State: OK"]));
    }

    #[test]
    fn steam_starts_and_ends() {
        let on = "[2026-10-15 12:00:00][1.0] Streaming started to Samsung Steam TV 1.1.0 at 192.168.1.6:1, audio channels = 2, MTU = 1468";
        assert!(feed(Kind::Steam, &[on]));
        assert!(!feed(Kind::Steam, &[on, "[2026-10-15 12:10:00][601.0] PipeWire: Deinitializing streaming"]));
        assert!(!feed(Kind::Steam, &["[2026-09-14 22:37:19][9711.39] Game Recording - game stopped [gameid=2406770]"]));
    }

    #[test]
    fn sunshine_counts_clients() {
        let on = "[2026-12-07 20:00:00.000]: Info: CLIENT CONNECTED";
        let off = "[2026-12-07 20:10:00.000]: Info: CLIENT DISCONNECTED";
        let gone = "[2026-12-07 20:10:00.000]: Info: 192.168.1.6: Ping Timeout";
        assert!(feed(Kind::Sunshine, &[on]));
        assert!(!feed(Kind::Sunshine, &[on, off]));
        assert!(!feed(Kind::Sunshine, &[on, gone]), "a client that vanished");
        assert!(feed(Kind::Sunshine, &[on, on, off]), "one client left");
        assert!(!feed(Kind::Sunshine, &[on, on, "[2026-12-07 20:20:00.000]: Info: Process terminated"]));
        assert!(!feed(Kind::Sunshine, &["[2026-12-07 20:00:00.000]: Error: Initial Ping Timeout", off]), "never below none");
    }

    #[test]
    fn sunshine_ends_a_stream_when_its_client_stays_away_and_brings_it_back() {
        let dir = std::env::temp_dir().join(format!("plugover-follow-sunshine-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("sunshine.log");
        let add = |line: &str| fs::OpenOptions::new().create(true).append(true).open(&log).unwrap().write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut a = App::new(Kind::Sunshine, log.clone(), "sunshine", "Sunshine");
        let now = Duration::ZERO;
        add("Info: CLIENT CONNECTED");
        assert_eq!(a.client(true, now), None, "streaming with a client");
        add("Info: CLIENT DISCONNECTED");
        assert_eq!(a.client(true, Duration::from_secs(60)), None, "not away long enough");
        assert_eq!(a.client(true, now), Some(false), "away long enough");
        assert_eq!(a.client(false, now), None, "said once");
        add("Info: CLIENT CONNECTED");
        assert_eq!(a.client(false, now), Some(true), "back to the same game");
        assert_eq!(a.client(true, now), None, "said once");
        add("Info: CLIENT DISCONNECTED");
        assert_eq!(a.client(false, now), None, "the hook already ended the stream");
        add("Info: CLIENT CONNECTED");
        assert_eq!(a.client(true, now), None, "a new stream the hook started");
        fs::remove_file(&log).unwrap();
        add(&"new log ".repeat(50));
        add("Info: CLIENT CONNECTED");
        add("Info: CLIENT DISCONNECTED");
        assert_eq!(a.client(true, now), Some(false), "a longer replacement log forgets old clients");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn logs_are_followed_across_polls_and_restarts() {
        let dir = std::env::temp_dir().join(format!("plugover-follow-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log.txt");
        fs::write(&log, "[I 2024-03-08 11:12:10] a#1 conn").unwrap();
        let mut a = App::new(Kind::Parsec, log.clone(), "parsec", "Parsec");
        a.read().unwrap();
        assert!(a.clients.is_empty(), "half a line waits");
        fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(b"ected.\n").unwrap();
        a.read().unwrap();
        assert_eq!(a.clients, ["a#1"]);
        fs::write(&log, "x\n").unwrap();
        a.read().unwrap();
        assert!(a.clients.is_empty(), "a new, shorter log starts over");
        let _ = fs::remove_dir_all(&dir);
    }
}
