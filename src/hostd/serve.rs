//! Where requests come in: a socket file on Linux; on Windows loopback TCP with a token for the
//! CLI and a named pipe for the plugin.

use super::*;

impl Daemon {
    pub(super) fn answer<S: Read + Write>(me: &Arc<Self>, read: S, write: S, token: Option<&str>) {
        Self::answer_some(me, read, write, token, |_| true);
    }

    /// Like `answer`, for a caller that may only ask what `allowed` says.
    pub(super) fn answer_some<S: Read + Write>(me: &Arc<Self>, read: S, mut write: S, token: Option<&str>, allowed: fn(&Request) -> bool) {
        let mut read = BufReader::new(read);
        while let Ok(Some(line)) = proto::read_line(&mut read) {
            let parsed = parse::<Request>(&line, token).and_then(|req| {
                anyhow::ensure!(allowed(&req), "not from here");
                Ok(req)
            });
            let reply = match parsed {
                Ok(req) => me.handle(req).unwrap_or_else(|e| json!({ "ok": false, "error": format!("{e:#}") })),
                Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
            };
            if proto::send(&mut write, &reply).is_err() {
                break;
            }
        }
    }

    #[cfg(unix)]
    pub(super) fn serve(self: Arc<Self>, socket: &Path) -> Result<()> {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        if let Some(dir) = socket.parent() {
            fs::create_dir_all(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        let _ = fs::remove_file(socket);
        let listener = UnixListener::bind(socket).with_context(|| format!("listening on {}", socket.display()))?;
        eprintln!("receiver daemon listening on {}", socket.display());
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let me = self.clone();
            thread::spawn(move || {
                if let Ok(w) = conn.try_clone() {
                    Self::answer(&me, conn, w, None);
                }
            });
        }
        Ok(())
    }

    /// `endpoint` is the token file; the token changes every start.
    #[cfg(windows)]
    pub(super) fn serve(self: Arc<Self>, endpoint: &Path) -> Result<()> {
        use std::net::TcpListener;
        let token = hex::encode(crate::auth::random::<16>());
        if let Some(dir) = endpoint.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(endpoint, &token).with_context(|| format!("writing {}", endpoint.display()))?;
        let me = self.clone();
        thread::spawn(move || {
            pipe::serve(PIPE, move |conn| {
                // The plugin only reports streams.
                Self::answer_some(&me, conn.try_clone()?, conn, None, |req| matches!(req, Request::Session { .. }));
                Ok(())
            })
        });
        let listener = TcpListener::bind(("127.0.0.1", API_PORT)).with_context(|| format!("listening on 127.0.0.1:{API_PORT}"))?;
        eprintln!("receiver daemon listening on 127.0.0.1:{API_PORT}");
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let (me, token) = (self.clone(), token.clone());
            thread::spawn(move || {
                if let Ok(w) = conn.try_clone() {
                    Self::answer(&me, conn, w, Some(&token));
                }
            });
        }
        Ok(())
    }
}

/// Loopback port of the Windows daemon.
#[cfg(windows)]
pub const API_PORT: u16 = 7276;

/// The punktfunk plugin's way in on Windows. Its AppContainer may not dial loopback or read the
/// token file, so the pipe's DACL is the credential and a connection needs no token.
#[cfg(windows)]
pub(super) const PIPE: &str = r"\\.\pipe\plugover-host";

#[cfg(windows)]
pub(super) mod pipe {
    use std::{fs::File, io, os::windows::io::FromRawHandle, ptr, thread, time::Duration};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE},
        Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT},
    };

    /// The AppContainer package of punktfunk's `plugover` plugin, `punktfunk.plugin.plugover`:
    /// SHA-256 of the name, as DeriveAppContainerSidFromAppContainerName does it.
    pub const PLUGIN_PACKAGE: &str = "S-1-15-2-3093401335-3438397477-857312563-170376724-2049339860-2358065718-3618005222";

    /// SYSTEM and Administrators in full; LOCAL SERVICE, the account punktfunk runs plugins
    /// under, and the plugin's package may read and write. A container's open is checked
    /// against both of the last, as punktfunk's own plugin pipe is.
    pub fn sddl() -> String {
        format!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FRFW;;;LS)(A;;FRFW;;;{PLUGIN_PACKAGE})")
    }

    /// Accept connections on `name` forever, each handed to `answer` on its own thread.
    pub fn serve(name: &str, answer: impl Fn(File) -> io::Result<()> + Clone + Send + 'static) {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let sddl: Vec<u16> = sddl().encode_utf16().chain([0]).collect();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: `sddl` is NUL-terminated. `sd` is never freed: every instance is made from it.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, ptr::null_mut()) } == 0 {
            eprintln!("the punktfunk plugin's pipe is not served: {}", io::Error::last_os_error());
            return;
        }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let mut first = true;
        loop {
            // The first instance claims the name, so nobody else can serve it to the plugin.
            let flags = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
            // SAFETY: `name` is NUL-terminated and `sa` outlives the call, which copies it.
            let h = unsafe { CreateNamedPipeW(name.as_ptr(), flags, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, &sa) };
            if h == INVALID_HANDLE_VALUE {
                eprintln!("the punktfunk plugin's pipe: {}; trying again", io::Error::last_os_error());
                thread::sleep(Duration::from_secs(5));
                continue;
            }
            first = false;
            // SAFETY: `h` is a pipe instance this loop owns.
            if unsafe { ConnectNamedPipe(h, ptr::null_mut()) } == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
                unsafe { CloseHandle(h) };
                continue;
            }
            // SAFETY: the handle is ours alone; the File closes it.
            let conn = unsafe { File::from_raw_handle(h) };
            let answer = answer.clone();
            thread::spawn(move || answer(conn));
        }
    }
}

/// A browser can be tricked into sending lines to a loopback port, but it cannot read the token
/// file, so on Windows every request must carry the token.
pub fn parse<T: serde::de::DeserializeOwned>(line: &str, token: Option<&str>) -> Result<T> {
    let v: Value = serde_json::from_str(line).context("bad request")?;
    if let Some(want) = token
        && v.get("token").and_then(Value::as_str) != Some(want)
    {
        bail!("missing or wrong token");
    }
    serde_json::from_value(v).context("bad request")
}

/// A successful answer: the value's fields plus `"ok": true`.
pub fn reply(value: impl Serialize) -> Result<Value> {
    let mut v = serde_json::to_value(value)?;
    v["ok"] = json!(true);
    Ok(v)
}

/// One request to a running daemon, read back as `T`.
pub fn ask<T: serde::de::DeserializeOwned>(endpoint: &Path, req: &Request) -> Result<T> {
    serde_json::from_value(call(endpoint, req)?).context("the receiver daemon answered something this version does not understand")
}

/// One request to a running daemon.
pub fn call(endpoint: &Path, req: &Request) -> Result<Value> {
    #[allow(unused_mut)]
    let mut msg = serde_json::to_value(req)?;
    #[cfg(unix)]
    let s = std::os::unix::net::UnixStream::connect(endpoint).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => anyhow::anyhow!("only root may talk to the receiver here; run this with sudo"),
        _ => anyhow::anyhow!("the receiver daemon is not running ({}: {e}); start `plugover host`", endpoint.display()),
    })?;
    #[cfg(windows)]
    let s = {
        let token = fs::read_to_string(endpoint).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => anyhow::anyhow!("only administrators may talk to the receiver daemon; run this in an administrator terminal"),
            _ => anyhow::anyhow!("the receiver daemon is not running (no token file)"),
        })?;
        msg["token"] = json!(token.trim());
        std::net::TcpStream::connect(("127.0.0.1", API_PORT)).context("the receiver daemon is not running")?
    };
    // The window asks for this all the time and has to notice a daemon that hangs.
    if matches!(req, Request::Status) {
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
    }
    let mut w = s.try_clone()?;
    proto::send(&mut w, &msg)?;
    let reply: Value = proto::recv(&mut BufReader::new(s))?;
    if reply["ok"] != json!(true) {
        bail!("{}", reply["error"].as_str().unwrap_or("request failed"));
    }
    Ok(reply)
}
