//! Plugover has full rights on Windows. What it starts for someone gets only the rights of whoever
//! uses the desktop, as if they had started it themselves.

use super::{Ended, Output, Volume};
use crate::automations::Power;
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
    process::Command,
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
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree},
            Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
            Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState},
            Registry::{HKEY_CURRENT_USER, KEY_WRITE, REG_CREATED_NEW_KEY, REG_OPTION_VOLATILE, RegCloseKey, RegCreateKeyExW},
            Shutdown::LockWorkStation,
            SystemInformation::{GetLocalTime, GetTickCount64},
            Threading::{
                CREATE_NEW_CONSOLE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, CreateProcessWithTokenW, GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
            },
            WindowsProgramming::QueryUnbiasedInterruptTime,
        },
        UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, PostMessageW, SC_MONITORPOWER, SW_HIDE, SW_SHOWNORMAL, WM_SYSCOMMAND},
    },
    core::{GUID, HRESULT},
};

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Fails with what Windows says about the call before it.
fn worked(answer: i32) -> Result<()> {
    if answer == 0 { Err(Error::last_os_error().into()) } else { Ok(()) }
}

/// Seconds since this computer started, with and without the time it slept.
pub fn uptime() -> (u64, u64) {
    let mut awake = 0;
    // SAFETY: fills `awake`, in units of 100 ns; the other takes nothing.
    let boot = unsafe {
        QueryUnbiasedInterruptTime(&mut awake);
        GetTickCount64()
    };
    (boot / 1000, awake / 10_000_000)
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

/// True once after someone signed in, however often this daemon restarts. Windows forgets this key
/// when they sign out.
pub fn just_signed_in() -> bool {
    let (path, mut key, mut made) = (wide(r"Volatile Environment\Plugover"), null_mut(), 0);
    // SAFETY: `path` is NUL-terminated, and the key is closed when there is one.
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, null(), REG_OPTION_VOLATILE, KEY_WRITE, null(), &mut key, &mut made) != 0 {
            return false;
        }
        RegCloseKey(key);
    }
    made == REG_CREATED_NEW_KEY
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

// ----------------------------------------------------------------------- sound

/// A COM object: a pointer to a pointer to its functions.
struct Com(*mut *const *const c_void);

impl Com {
    /// Its function at place `n`.
    ///
    /// # Safety
    /// `F` has to be the type of that function.
    unsafe fn at<F: Copy>(&self, n: usize) -> F {
        // SAFETY: the caller knows the interface, and the object lives as long as `self`.
        unsafe { std::mem::transmute_copy(&*(*self.0).add(n)) }
    }

    /// Takes what `ask` gives, or what went wrong.
    fn got(ask: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<Com> {
        let mut object = null_mut();
        good(ask(&mut object))?;
        ensure!(!object.is_null(), "Windows gave nothing back");
        Ok(Com(object.cast()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: Release is the third function of every COM object.
        unsafe { self.at::<unsafe extern "system" fn(*mut c_void) -> u32>(2)(self.0.cast()) };
    }
}

fn good(r: HRESULT) -> Result<()> {
    if r < 0 { Err(Error::from_raw_os_error(r).into()) } else { Ok(()) }
}

/// Everything sound can go to and come from (IMMDeviceEnumerator).
fn sound() -> Result<Com> {
    const DEVICES: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
    const DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
    // SAFETY: plain values, and `to` takes the object.
    unsafe {
        // Already done on this thread is fine.
        CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        Com::got(|to| CoCreateInstance(&DEVICES, null_mut(), CLSCTX_ALL, &DEVICE_ENUMERATOR, to))
    }
}

/// The default speakers (IMMDevice).
fn default_speakers(devices: &Com) -> Result<Com> {
    type GetDefault = unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT;
    // SAFETY: the place and type are those of mmdeviceapi.h: what plays (0) for the default use (0).
    Com::got(|to| unsafe { devices.at::<GetDefault>(4)(devices.0.cast(), 0, 0, to) }).context("This computer has no speakers")
}

/// The volume of the default speakers (IAudioEndpointVolume).
fn speakers() -> Result<Com> {
    const VOLUME: GUID = GUID::from_u128(0x5cdf2c82_841e_4546_9722_0cf74078229a);
    type Activate = unsafe extern "system" fn(*mut c_void, *const GUID, u32, *const c_void, *mut *mut c_void) -> HRESULT;
    let speakers = default_speakers(&sound()?)?;
    // SAFETY: the place and type are those of mmdeviceapi.h.
    Com::got(|to| unsafe { speakers.at::<Activate>(3)(speakers.0.cast(), &VOLUME, CLSCTX_ALL, null(), to) })
}

/// Takes a text Windows made, and frees it.
///
/// # Safety
/// `from` is null or a text that ends with a zero, made with CoTaskMemAlloc.
unsafe fn taken(from: *mut u16) -> String {
    if from.is_null() {
        return String::new();
    }
    // SAFETY: the caller promises that.
    unsafe {
        let n = (0..).take_while(|&i| *from.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(from, n));
        CoTaskMemFree(from.cast());
        text
    }
}

fn speakers_id(device: &Com) -> Result<String> {
    let mut id = null_mut();
    // SAFETY: GetId, by mmdeviceapi.h.
    unsafe {
        good(device.at::<unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT>(5)(device.0.cast(), &mut id))?;
        Ok(taken(id))
    }
}

/// What Windows calls them, such as `Headphones (USB Audio)`.
fn speakers_name(device: &Com) -> Result<String> {
    /// PROPERTYKEY and PROPVARIANT of propidlbase.h, the latter for a text only.
    #[repr(C)]
    struct Property(GUID, u32);
    #[repr(C)]
    struct Variant {
        kind: u16,
        _unused: [u16; 3],
        text: *mut u16,
        _more: usize,
    }
    const NAME: Property = Property(GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), 14);
    const TEXT: u16 = 31;
    type Store = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
    type GetValue = unsafe extern "system" fn(*mut c_void, *const Property, *mut Variant) -> HRESULT;
    let mut v = Variant { kind: 0, _unused: [0; 3], text: null_mut(), _more: 0 };
    // SAFETY: OpenPropertyStore for reading (0), by mmdeviceapi.h, and GetValue, by propsys.h.
    unsafe {
        let store = Com::got(|to| device.at::<Store>(4)(device.0.cast(), 0, to))?;
        good(store.at::<GetValue>(5)(store.0.cast(), &NAME, &mut v))?;
        ensure!(v.kind == TEXT, "these speakers have no name");
        Ok(taken(v.text))
    }
}

pub fn outputs() -> Result<Vec<Output>> {
    const ACTIVE: u32 = 1;
    type Enum = unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> HRESULT;
    type Item = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
    let devices = sound()?;
    let now = default_speakers(&devices).and_then(|d| speakers_id(&d)).ok();
    let (mut n, mut all) = (0u32, Vec::new());
    // SAFETY: EnumAudioEndpoints, GetCount and Item, by mmdeviceapi.h.
    unsafe {
        let list = Com::got(|to| devices.at::<Enum>(3)(devices.0.cast(), 0, ACTIVE, to))?;
        good(list.at::<unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT>(3)(list.0.cast(), &mut n))?;
        for i in 0..n {
            let d = Com::got(|to| list.at::<Item>(4)(list.0.cast(), i, to))?;
            let id = speakers_id(&d)?;
            all.push(Output { name: speakers_name(&d).unwrap_or_else(|_| id.clone()), now: now.as_ref() == Some(&id), id });
        }
    }
    Ok(all)
}

/// Windows documents no way for this. Everything that switches speakers uses this one
/// (IPolicyConfig), which has stayed the same since Windows 7.
pub fn set_output(id: &str) -> Result<()> {
    const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type SetDefault = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT;
    let id = wide(id);
    // SAFETY: SetDefaultEndpoint takes a text that ends with a zero, and a use.
    unsafe {
        CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        let policy = Com::got(|to| CoCreateInstance(&POLICY, null_mut(), CLSCTX_ALL, &POLICY_CONFIG, to))?;
        // Sounds (0) and music (1). Calls (2) have speakers of their own.
        for role in [0, 1] {
            good(policy.at::<SetDefault>(13)(policy.0.cast(), id.as_ptr(), role))?;
        }
    }
    Ok(())
}

pub fn volume() -> Result<Volume> {
    let (speakers, mut level, mut muted) = (speakers()?, 0f32, 0i32);
    // SAFETY: GetMasterVolumeLevelScalar and GetMute, by endpointvolume.h.
    unsafe {
        good(speakers.at::<unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT>(9)(speakers.0.cast(), &mut level))?;
        good(speakers.at::<unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT>(15)(speakers.0.cast(), &mut muted))?;
    }
    Ok(Volume { level: Some(level), muted: muted != 0 })
}

pub fn set_volume(to: &Volume) -> Result<()> {
    let speakers = speakers()?;
    // SAFETY: SetMasterVolumeLevelScalar and SetMute, by endpointvolume.h; nobody needs to know who
    // changed it.
    unsafe {
        if let Some(level) = to.level {
            good(speakers.at::<unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT>(7)(speakers.0.cast(), level.clamp(0.0, 1.0), null()))?;
        }
        good(speakers.at::<unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> HRESULT>(14)(speakers.0.cast(), i32::from(to.muted), null()))
    }
}

pub fn power(to: Power) -> Result<()> {
    // SAFETY: these take plain values, and `can` is filled in.
    unsafe {
        match to {
            Power::Lock => worked(LockWorkStation()),
            Power::Off => crate::setup::exec(Command::new("shutdown.exe").args(["/s", "/t", "0"])).map(drop),
            Power::Sleep => {
                let mut can: SYSTEM_POWER_CAPABILITIES = zeroed();
                // Newer laptops have no other sleep than the one that follows their screen.
                if GetPwrCapabilities(&mut can) && can.AoAc {
                    return worked(PostMessageW(GetShellWindow(), WM_SYSCOMMAND, SC_MONITORPOWER as usize, 2));
                }
                worked(SetSuspendState(false, false, false).into())
            }
        }
    }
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
        let ((boot, awake), (day, minute)) = (uptime(), today());
        assert!(boot > 0 && awake <= boot + 1 && day < 7 && minute < 24 * 60);
    }

    /// Run by driver.yml, on a computer where someone is signed in.
    #[test]
    #[ignore = "opens a program, and needs a desktop"]
    fn what_is_opened_runs_with_the_rights_of_the_desktop() {
        let full = full_rights().unwrap();
        std::println!("full rights: {full}, desktop: {:?}", desktop().map(drop));
        just_signed_in();
        assert!(!just_signed_in(), "only once");
        match volume() {
            Ok(was) => {
                set_volume(&Volume { level: Some(0.3), muted: false }).unwrap();
                let now = volume().unwrap();
                assert!((now.level.unwrap() - 0.3).abs() < 0.02 && !now.muted);
                set_volume(&Volume { level: None, muted: true }).unwrap();
                assert!(volume().unwrap().muted);
                set_volume(&was).unwrap();
            }
            Err(e) => std::println!("volume: {e:#}"),
        }
        match outputs() {
            Ok(all) => {
                std::println!("speakers: {all:?}");
                if let Some(now) = all.iter().find(|o| o.now) {
                    set_output(&now.id).unwrap();
                }
            }
            Err(e) => std::println!("speakers: {e:#}"),
        }
    }
}
