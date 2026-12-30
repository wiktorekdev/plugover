//! Plugover has full rights on Windows. What it starts for someone gets only the rights of whoever
//! uses the desktop, as if they had started it themselves.

use super::Ended;
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    io::{Error, Read, Seek},
    mem::{size_of, zeroed},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ELEVATION_REQUIRED, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0},
        Globalization::{CP_OEMCP, MultiByteToWideChar},
        Security::{DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary},
        Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE},
        System::{
            Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
            SystemInformation::GetLocalTime,
            Threading::{
                CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, CreateProcessWithTokenW, GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_HIDE, SW_SHOWNORMAL},
    },
};

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Fails with what Windows says about the call before it.
fn worked(answer: i32) -> Result<()> {
    if answer == 0 { Err(Error::last_os_error().into()) } else { Ok(()) }
}

/// Today's number (0 is Monday) and the minute of the day, by this computer's clock.
pub fn today() -> (usize, u16) {
    // SAFETY: fills plain integers.
    let t = unsafe {
        let mut t = zeroed();
        GetLocalTime(&mut t);
        t
    };
    ((t.wDayOfWeek as usize + 6) % 7, t.wHour * 60 + t.wMinute)
}

// ------------------------------------------------------------- starting things

/// The token of a process.
fn token(process: HANDLE, access: u32) -> Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: the token is owned from here on.
    unsafe {
        worked(OpenProcessToken(process, access, &mut token))?;
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

fn full_rights() -> Result<bool> {
    // SAFETY: the pseudo handle of this process is always valid; `told` is as large as is said.
    unsafe {
        let mine = token(GetCurrentProcess(), TOKEN_QUERY)?;
        let (mut told, mut len) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0);
        worked(GetTokenInformation(mine.as_raw_handle(), TokenElevation, (&raw mut told).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut len))?;
        Ok(told.TokenIsElevated != 0)
    }
}

/// The rights of whoever uses the desktop, taken from the desktop itself. Right after signing in
/// that may not be there yet.
fn desktop() -> Result<OwnedHandle> {
    let mut left = 100;
    // SAFETY: takes nothing; the window's process is asked right after.
    let shell = loop {
        let w = unsafe { GetShellWindow() };
        if !w.is_null() {
            break w;
        }
        ensure!(left > 0, "Nobody is signed in on this computer's screen");
        left -= 1;
        thread::sleep(Duration::from_millis(200));
    };
    // SAFETY: every handle is owned as soon as it is there.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(shell, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        worked(i32::from(!process.is_null()))?;
        let process = OwnedHandle::from_raw_handle(process);
        let its = token(process.as_raw_handle(), TOKEN_DUPLICATE)?;
        let mut copy = null_mut();
        let access = TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;
        worked(DuplicateTokenEx(its.as_raw_handle(), access, null(), SecurityImpersonation, TokenPrimary, &mut copy))?;
        Ok(OwnedHandle::from_raw_handle(copy))
    }
}

/// Starts a command line as whoever uses the desktop. With `errors` its window is hidden and what
/// it says about failures goes there.
fn start(line: &str, dir: Option<&Path>, errors: Option<&File>) -> Result<OwnedHandle> {
    let mut command = wide(line);
    let dir = dir.map(wide);
    let dir = dir.as_ref().map_or(null(), |d| d.as_ptr());
    let nothing = OpenOptions::new().read(true).write(true).open("NUL")?;
    // SAFETY: plain integers and pointers that may be null.
    let mut how: STARTUPINFOW = unsafe { zeroed() };
    how.cb = size_of::<STARTUPINFOW>() as u32;
    how.dwFlags = STARTF_USESHOWWINDOW;
    how.wShowWindow = if errors.is_some() { SW_HIDE } else { SW_SHOWNORMAL } as u16;
    if let Some(errors) = errors {
        for h in [nothing.as_raw_handle(), errors.as_raw_handle()] {
            // SAFETY: an open handle.
            worked(unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
        }
        how.dwFlags |= STARTF_USESTDHANDLES;
        (how.hStdInput, how.hStdOutput, how.hStdError) = (nothing.as_raw_handle(), nothing.as_raw_handle(), errors.as_raw_handle());
    }
    let flags = CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT;
    let user = if full_rights()? { Some(desktop()?) } else { None };
    // SAFETY: every text is NUL-terminated and outlives the call, `command` may be written to, and
    // both handles of a new process are owned right away.
    unsafe {
        let mut made: PROCESS_INFORMATION = zeroed();
        worked(match &user {
            Some(user) => {
                let mut env: *mut c_void = null_mut();
                worked(CreateEnvironmentBlock(&mut env, user.as_raw_handle(), 0))?;
                let done = CreateProcessWithTokenW(user.as_raw_handle(), 0, null(), command.as_mut_ptr(), flags, env, dir, &how, &mut made);
                let why = Error::last_os_error();
                DestroyEnvironmentBlock(env);
                if done == 0 {
                    return Err(why.into());
                }
                done
            }
            None => CreateProcessW(null(), command.as_mut_ptr(), null(), null(), i32::from(errors.is_some()), flags, null(), dir, &how, &mut made),
        })?;
        drop(OwnedHandle::from_raw_handle(made.hThread));
        Ok(OwnedHandle::from_raw_handle(made.hProcess))
    }
}

/// Opens a program, a Start menu entry, an app from the Store or a store's address.
pub fn open(what: &[String]) -> Result<()> {
    let [first, args @ ..] = what else { bail!("there is nothing to open") };
    if first.contains("://") {
        // Takes the rest of the line as it is, without quotes.
        ensure!(!first.contains(char::is_whitespace), "{first} is no address");
        return start(&format!("rundll32.exe url.dll,FileProtocolHandler {first}"), None, None).map(drop);
    }
    let through_explorer = || start(&format!("explorer.exe {}", quoted(first)), None, None).map(drop);
    let path = Path::new(first);
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return through_explorer();
    }
    match start(&line(first, args), path.parent(), None) {
        // One that wants full rights has to ask for them, which Explorer does.
        Err(e) if e.downcast_ref::<Error>().and_then(Error::raw_os_error) == Some(ERROR_ELEVATION_REQUIRED as i32) => through_explorer(),
        done => done.map(drop),
    }
}

/// An argument as programs on Windows read it.
fn quoted(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"', '\n']) {
        return arg.into();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        if c == '"' {
            out.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

fn line(program: &str, args: &[String]) -> String {
    std::iter::once(format!("\"{program}\"")).chain(args.iter().map(|a| quoted(a))).collect::<Vec<_>>().join(" ")
}

/// An argument of a batch file, where nothing in it may become a command.
fn for_batch(arg: &str) -> Result<String> {
    ensure!(!arg.contains(['\r', '\n', '\0']), "a batch file takes no arguments of more than one line");
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push_str("\"\"");
            }
            // An expansion to nothing, which keeps a name in percent signs from being filled in.
            '%' => out.push_str("%%cd:~,%"),
            c => out.push(c),
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    Ok(out)
}

/// The command line that runs a script.
fn runs(file: &Path, args: &[String]) -> Result<String> {
    let path = file.to_str().context("Windows cannot run a file with this name")?;
    let with = |start: &str| std::iter::once(start.to_string()).chain(args.iter().map(|a| quoted(a))).collect::<Vec<_>>().join(" ");
    Ok(match file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
        "ps1" => with(&format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{path}\"")),
        "py" | "pyw" => with(&format!("py.exe \"{path}\"")),
        "exe" | "com" => line(path, args),
        "bat" | "cmd" => {
            let args = args.iter().map(|a| for_batch(a)).collect::<Result<Vec<_>>>()?;
            format!("cmd.exe /e:ON /v:OFF /d /c \"\"{}\" {}\"", path.replace('%', "%%cd:~,%"), args.join(" "))
        }
        _ => bail!("Windows runs only .ps1, .bat, .cmd, .py and .exe files"),
    })
}

/// Starts a script. What comes back waits for its end.
pub fn script(file: &Path, args: &[String]) -> Result<impl FnOnce() -> Result<Ended> + Send + use<>> {
    ensure!(file.is_file(), "{} is not there", file.display());
    let mut errors = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(std::env::temp_dir().join(format!("plugover-{}.log", hex::encode(crate::auth::random::<8>()))))?;
    let process = start(&runs(file, args)?, file.parent(), Some(&errors)).with_context(|| format!("starting {}", file.display()))?;
    // PowerShell says first what went wrong and then a lot about where.
    let powershell = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1"));
    Ok(move || {
        let mut code = 0;
        // SAFETY: the handle is open for as long as it is waited for.
        unsafe {
            ensure!(WaitForSingleObject(process.as_raw_handle(), INFINITE) == WAIT_OBJECT_0, "the script got lost");
            worked(GetExitCodeProcess(process.as_raw_handle(), &mut code))?;
        }
        let mut raw = Vec::new();
        errors.rewind()?;
        errors.take(64 * 1024).read_to_end(&mut raw)?;
        let text = console(raw);
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let said = if powershell { lines.next() } else { lines.next_back() };
        Ok(Ended { good: code == 0, said: said.map_or_else(|| format!("exit code {code}"), Into::into) })
    })
}

/// Text as console programs write it: in UTF-8, or in the old encoding of this computer's language.
fn console(raw: Vec<u8>) -> String {
    String::from_utf8(raw).unwrap_or_else(|e| {
        let raw = e.into_bytes();
        let mut out = vec![0u16; raw.len()];
        // SAFETY: one byte never becomes more than one unit in these encodings, so it fits.
        let n = unsafe { MultiByteToWideChar(CP_OEMCP, 0, raw.as_ptr(), raw.len() as i32, out.as_mut_ptr(), out.len() as i32) };
        String::from_utf16_lossy(&out[..n.max(0) as usize])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_arrive_as_they_were_written() {
        for (arg, want) in [("plain", "plain"), ("", "\"\""), ("two words", "\"two words\""), (r#"say "hi""#, r#""say \"hi\"""#), (r"C:\my dir\", r#""C:\my dir\\""#)] {
            assert_eq!(quoted(arg), want);
        }
        assert_eq!(for_batch("50% & more").unwrap(), "\"50%%cd:~,% & more\"");
        assert!(for_batch("a\nb").is_err());
        assert!(runs(Path::new(r"C:\a.txt"), &[]).is_err());
    }

    #[test]
    fn scripts_run_and_say_what_went_wrong() {
        let dir = std::env::temp_dir().join(format!("plugover-scripts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let args = ["Pad 1-2".to_string(), "50% & %PATH% \"x\"".into(), String::new()];
        for (name, text) in [
            ("a.bat", "@echo off\r\n> \"%~dp0a.bat.txt\" echo %~1\r\n>> \"%~dp0a.bat.txt\" echo %2\r\nif \"%~4\"==\"\" exit /b 0\r\nexit /b 9\r\n"),
            ("a b.ps1", "$args[0], $args[1], $args.Count | Set-Content \"$PSScriptRoot\\a b.ps1.txt\""),
        ] {
            let file = dir.join(name);
            std::fs::write(&file, text).unwrap();
            let ended = script(&file, &args).unwrap()().unwrap();
            assert!(ended.good, "{name}: {}", ended.said);
            let got = std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
            let want = if name == "a.bat" { "Pad 1-2|\"50% & %PATH% \"\"x\"\"\"" } else { "Pad 1-2|50% & %PATH% \"x\"|3" };
            assert_eq!(got.lines().map(str::trim_end).collect::<Vec<_>>().join("|"), want);
        }
        for (name, text) in [("bad.bat", "@echo first 1>&2\r\n@echo no such lamp 1>&2\r\n@exit /b 3\r\n"), ("bad.ps1", "throw 'no such lamp'")] {
            let file = dir.join(name);
            std::fs::write(&file, text).unwrap();
            let ended = script(&file, &[]).unwrap()().unwrap();
            assert!(!ended.good);
            assert_eq!(ended.said, "no such lamp", "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_clock_makes_sense() {
        let (day, minute) = today();
        assert!(day < 7 && minute < 24 * 60);
    }

    /// Run by driver.yml, on a computer where someone is signed in.
    #[test]
    #[ignore = "opens a program, and needs a desktop"]
    fn what_is_opened_runs_with_the_rights_of_the_desktop() {
        let full = full_rights().unwrap();
        std::println!("full rights: {full}");
        desktop().unwrap();
    }
}
