//! Setup on Windows: the USB/IP drivers, scheduled tasks that run Plugover as SYSTEM at boot, the
//! firewall and folder permissions. Windows' own tools do the work (PowerShell, msiexec, curl.exe);
//! setup runs elevated and relaunches itself that way when it is not.

use super::*;
use crate::term::{GOOD, WARN, cmd};
use anstream::println;
use std::io::Read;

const ARM: bool = cfg!(target_arch = "aarch64");
/// What the drivers' release files call this processor.
const ARCH: &str = if ARM { "arm64" } else { "x64" };
/// usbipd-win serves the relay's devices.
const USBIPD_VERSION: &str = "5.3.0";
const USBIPD_SHA: &str = if ARM { "efd7c4eb99b144c1623e616064a7b262f83d0994b0d7fde16c95d4b07528b24d" } else { "1c984914aec944de19b64eff232421439629699f8138e3ddc29301175bc6d938" };
/// usbip-win2 is the signed driver that plugs devices in on the host.
const USBIP_VERSION: &str = "0.9.8.1";
const USBIP_SHA: &str = if ARM { "cab7ff97f79275eeb5c5b8bb2eb3111ff6b6c4eead07d9bec9be5bd1e3a35800" } else { "38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a" };
/// Once a device was plugged in through this version, Windows cannot remove it until it restarts:
/// its installer, which the next one runs first, hangs (vadimgrn/usbip-win2#188).
const USBIP_STUCK: &str = "0.9.8.0";
/// How long the driver's installer may take; it needs about 20 seconds.
const USBIP_PATIENCE: Duration = Duration::from_secs(180);
const RELAY_TASK: &str = "Plugover relay";
const HOST_TASK: &str = "Plugover host";
/// Started by the Start menu entry and the icon. A task, because the window needs the rights the
/// host runs with to talk to it, and a task has them without asking each time.
const WINDOW_TASK: &str = "Plugover window";
const START_MENU: &str = r"Microsoft\Windows\Start Menu\Programs\Plugover.lnk";

/// What Windows Firewall calls the network this computer is on.
const LOCAL: &str = "LocalSubnet";

pub fn firewall_record() -> PathBuf {
    crate::program_data().join("firewall")
}

fn install_dir() -> PathBuf {
    std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| r"C:\Program Files".into()).join("Plugover")
}

fn installed_exe() -> PathBuf {
    install_dir().join("plugover.exe")
}

/// PowerShell that adds (`add`) or removes the install folder from the machine's PATH, so
/// `plugover` runs in any new terminal. The raw value keeps its %SystemRoot%-style entries, and
/// the dummy variable makes Windows tell running programs, Explorer included, that PATH changed.
fn path_script(add: bool) -> String {
    format!(
        "$dir = {dir}
         $k = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment', $true)
         $old = [string]$k.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
         $parts = @($old -split ';' | Where-Object {{ $_ -and $_.TrimEnd('\\') -ne $dir }})
         if ({add}) {{ $parts += $dir }}
         $new = $parts -join ';'
         if ($new -ne $old.TrimEnd(';')) {{
             $k.SetValue('Path', $new, 'ExpandString')
             [Environment]::SetEnvironmentVariable('PlugoverPathChanged', '1', 'User')
             [Environment]::SetEnvironmentVariable('PlugoverPathChanged', $null, 'User')
         }}\n",
        dir = q(install_dir()),
        add = if add { "$true" } else { "$false" },
    )
}

/// PowerShell that has every PowerShell here read our tab completion when it starts, or no longer:
/// a line in the profile all users share. One that runs no scripts, as Windows PowerShell on a
/// Windows nobody changed, would greet everyone with an error for it, so it is left alone.
fn completion_script(add: bool) -> String {
    format!(
        r#"$file = {file}
         $line = ". '" + $file.Replace("'", "''") + "' # Plugover's tab completion"
         # This process was told to run any script, and would pass that on. Started from PowerShell 7,
         # it would also pass on where that keeps its modules, which Windows PowerShell cannot load.
         $env:PSExecutionPolicyPreference = $null
         $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
         foreach ($shell in 'powershell.exe', 'pwsh.exe') {{
             try {{
                 $exe = (Get-Command $shell -ErrorAction SilentlyContinue).Source
                 if (-not $exe) {{ continue }}
                 $path, $policy = & $exe -NoProfile -NonInteractive -Command '$PROFILE.AllUsersAllHosts; [string](Get-ExecutionPolicy)'
                 $runs = $policy -in 'RemoteSigned', 'Unrestricted', 'Bypass'
                 $text = ''; $encoding = [Text.UTF8Encoding]::new($false)
                 if (Test-Path -LiteralPath $path) {{
                     $reader = [IO.StreamReader]::new($path, [Text.Encoding]::Default, $true)
                     try {{ $text = $reader.ReadToEnd(); $encoding = $reader.CurrentEncoding }} finally {{ $reader.Dispose() }}
                 }}
                 $rest = $text -replace "(?m)^\. '.*' # Plugover's tab completion\r?\n?", ''
                 $new = $rest
                 if ({add} -and $runs) {{
                     if ($rest -and -not $rest.EndsWith("`n")) {{ $new += "`r`n" }}
                     $new += "$line`r`n"
                 }}
                 if ($new -ceq $text) {{ continue }}
                 if ($new) {{ [IO.File]::WriteAllText($path, $new, $encoding) }} else {{ Remove-Item -LiteralPath $path }}
             }} catch {{
                 # PowerShell from the Microsoft Store keeps its profile where nobody may write.
                 "$shell has no tab completion: $_"
             }}
         }}
"#,
        file = q(install_dir().join("completion.ps1")),
        add = if add { "$true" } else { "$false" },
    )
}

/// Runs a PowerShell script. Passed encoded, so no quoting survives the command line by luck.
pub fn ps(script: &str) -> Result<String> {
    let script = encode(&format!("$ErrorActionPreference = 'Stop'\n$ProgressPreference = 'SilentlyContinue'\n{script}"));
    exec(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &script]))
}

const APP_ID: &str = r"HKLM:\SOFTWARE\Classes\AppUserModelId\Plugover";

/// Shows a notification to whoever is logged in and runs this. Windows PowerShell can, with
/// nothing more than what comes with Windows.
pub fn notify(title: &str, body: &str) -> Result<()> {
    ps(&format!(
        "$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
         $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent('ToastText02')
         $lines = $xml.GetElementsByTagName('text')
         $null = $lines.Item(0).AppendChild($xml.CreateTextNode({}))
         $null = $lines.Item(1).AppendChild($xml.CreateTextNode({}))
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Plugover').Show([Windows.UI.Notifications.ToastNotification]::new($xml))",
        q(title),
        q(body)
    ))
    .map(drop)
}

/// A script for `powershell -EncodedCommand`.
fn encode(script: &str) -> String {
    base64(&script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// A PowerShell single-quoted string.
fn q(s: impl AsRef<std::ffi::OsStr>) -> String {
    format!("'{}'", s.as_ref().to_string_lossy().replace('\'', "''"))
}

/// An elevated process carries the High integrity level (S-1-16-12288) among its groups.
fn is_admin() -> bool {
    probe_all("whoami", &["/groups"]).is_some_and(|g| g.contains("S-1-16-12288"))
}

fn probe_all(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Relaunches setup elevated in its own window when it is not.
pub fn prepare(args: &Args) -> Result<()> {
    if is_admin() {
        return Ok(());
    }
    // Relaunched already and still not elevated: asking again would loop.
    anyhow::ensure!(!args.elevated, "setup still has no administrator rights; run it from an administrator terminal");
    let me = std::env::current_exe()?;
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        args.push("setup".into());
    }
    args.extend(["--pause".into(), "--elevated".into()]);
    println!("\n  {}", paint(DIM, "Setup needs administrator rights; Windows asks for them now."));
    let args: Vec<String> = args.iter().map(q).collect();
    // Windows opens an elevated console program in the old console window, so setup asks for
    // Windows Terminal when it is there.
    let run = encode(&format!("& {} {}", q(&me), args.join(" ")));
    ps(&format!(
        "if (Get-Command wt.exe -ErrorAction SilentlyContinue) {{
             Start-Process -Verb RunAs -FilePath wt.exe -ArgumentList 'powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand {run}'
         }} else {{
             Start-Process -Verb RunAs -FilePath {} -ArgumentList {}
         }}",
        q(&me),
        args.join(",")
    ))
    .context("Windows did not give administrator rights")?;
    println!("  {}", paint(DIM, "Setup continues in the new window."));
    std::process::exit(0);
}

/// Starts the installer's window: first with administrator rights, which Windows asks for, then
/// with a console nobody sees, for the programs it runs.
#[cfg(feature = "window")]
pub fn open_installer() -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let me = std::env::current_exe()?;
    if !is_admin() {
        println!("\n  {}", paint(DIM, "Setup needs administrator rights; Windows asks for them now."));
        return ps(&format!("Start-Process -Verb RunAs -FilePath {} -ArgumentList 'setup','--window'", q(&me))).map(drop).context("Windows did not give administrator rights");
    }
    let quiet = Stdio::null;
    Command::new(me).args(["setup", "--window", "--elevated"]).stdin(quiet()).stdout(quiet()).stderr(quiet()).creation_flags(CREATE_NO_WINDOW).spawn().context("opening the window")?;
    Ok(())
}

/// Warns when Windows has to restart before what was installed works.
#[cfg(feature = "window")]
pub fn remind() {
    if RESTART.load(Ordering::SeqCst) {
        warn("Restart Windows once", "the USB drivers start working after that", None);
    }
}

pub fn get_root() -> Result<()> {
    Ok(())
}

pub fn os_name() -> String {
    probe("cmd", &["/c", "ver"]).filter(|v| !v.is_empty()).unwrap_or_else(|| "Windows".into())
}

fn task_exists(name: &str) -> bool {
    // Windows refuses an ordinary user the sender's task, which runs as SYSTEM, and so says it is there.
    let refused = || {
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
        fs::metadata(windows.join(r"System32\Tasks").join(name)).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
    };
    Command::new("schtasks").args(["/Query", "/TN", name]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) || refused()
}

/// Which roles are installed here.
pub fn installed() -> (bool, bool) {
    (task_exists(RELAY_TASK), task_exists(HOST_TASK))
}

pub fn service_binary(relay: bool) -> Option<PathBuf> {
    (is_me(&installed_exe()) && task_exists(if relay { RELAY_TASK } else { HOST_TASK })).then(installed_exe)
}

pub fn is_packaged() -> bool {
    false
}

/// Prints the end of the task's log file, and with `follow` whatever it writes next.
pub fn logs(role: Role, follow: bool, lines: usize) -> Result<()> {
    let path = crate::program_data().join(if role == Role::Relay { "relay.log" } else { "host.log" });
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let all: Vec<&str> = text.lines().collect();
    for l in &all[all.len().saturating_sub(lines)..] {
        println!("{l}");
    }
    if !follow {
        return Ok(());
    }
    let mut seen = text.len() as u64;
    loop {
        thread::sleep(Duration::from_millis(500));
        let len = fs::metadata(&path).map_or(seen, |m| m.len());
        if len > seen {
            let mut f = fs::File::open(&path)?;
            std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(seen))?;
            let mut more = String::new();
            f.read_to_string(&mut more)?;
            anstream::print!("{more}");
        }
        seen = len;
    }
}

/// One PowerShell run that collects everything `detect` needs, as key=value lines.
const DETECT: &str = r#"
$v = [Environment]::OSVersion.Version
"build=$($v.Build)"
"arm=$((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE -eq 'ARM64')"
"os=$((Get-CimInstance Win32_OperatingSystem).Caption)"
$u = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
    Where-Object { $_.DisplayName -like 'USBip*' -and $_.DisplayName -notlike 'usbipd*' } | Select-Object -First 1
if ($u) { "usbip=$($u.DisplayVersion)" }
$pf = (Get-Command punktfunk-host -ErrorAction SilentlyContinue).Source
if (-not $pf) {
    $pf = Get-ChildItem $env:ProgramFiles -Filter punktfunk-host.exe -Recurse -Depth 2 -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}
if ($pf) { "punktfunk=$pf" }
foreach ($t in 'Plugover relay', 'Plugover host') {
    if (Get-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue) { "task=$t" }
}
"#;

struct Detected {
    build: u32,
    /// An ARM64 Windows, which also runs programs for x64 but takes no such drivers.
    arm: bool,
    os: String,
    usbip: Option<String>,
    usbipd: Option<String>,
    punktfunk: Option<PathBuf>,
    relay_task: bool,
    host_task: bool,
}

fn detected() -> Result<Detected> {
    let out = ps(DETECT)?;
    let get = |key: &str| out.lines().find_map(|l| l.strip_prefix(&format!("{key}=")).map(|v| v.trim().to_string()));
    let tasks: Vec<&str> = out.lines().filter_map(|l| l.strip_prefix("task=")).map(str::trim).collect();
    let usbipd = crate::usbipd::exe();
    Ok(Detected {
        build: get("build").and_then(|b| b.parse().ok()).unwrap_or(0),
        arm: get("arm").is_some_and(|v| v.eq_ignore_ascii_case("true")),
        os: get("os").unwrap_or_else(|| "Windows".into()),
        usbip: get("usbip"),
        usbipd: usbipd.exists().then(|| probe(&usbipd, &["--version"])).flatten().map(|v| leading_version(&v)),
        punktfunk: get("punktfunk").map(PathBuf::from),
        relay_task: tasks.contains(&RELAY_TASK),
        host_task: tasks.contains(&HOST_TASK),
    })
}

/// "5.3.0+42.Branch.main" -> "5.3.0".
fn leading_version(s: &str) -> String {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|p| !p.is_empty()).unwrap_or_default().trim_matches('.').to_string()
}

fn older(have: Option<&str>, want: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    have.is_none_or(|h| parse(&leading_version(h)) < parse(want))
}

pub fn detect() -> Result<Found> {
    let d = detected()?;
    anyhow::ensure!(d.build >= 18362, "Plugover needs 64-bit Windows 10 1903 or newer");
    anyhow::ensure!(d.arm == ARM, "this plugover.exe is for the other kind of processor; get plugover-{}-windows-{}.exe", crate::proto::VERSION, if d.arm { "aarch64" } else { "x86_64" });
    let version = |task: bool| task.then(|| version_of(&installed_exe())).flatten().or(task.then(|| "?".into()));
    let (relay, host) = (version(d.relay_task), version(d.host_task));
    let mut lines = vec![line(Mark::Ok, d.os.clone(), format!("build {}", d.build))];
    let sunshine = crate::sunshine::find();
    lines.push(match &d.punktfunk {
        Some(_) => line(Mark::Ok, "punktfunk-host", "found"),
        None if sunshine.is_empty() => line(Mark::Todo, "punktfunk-host", "not found"),
        None => line(Mark::Ok, "punktfunk-host", "not here"),
    });
    for h in &sunshine {
        lines.push(line(Mark::Ok, h.title(), h.config.display().to_string()));
    }
    if let Some(v) = &d.usbipd {
        lines.push(line(Mark::Ok, format!("usbipd-win {v}"), "for the sender"));
    }
    if let Some(v) = &d.usbip {
        lines.push(line(Mark::Ok, format!("usbip-win2 {v}"), "for the receiver"));
    }
    for (role, v) in [("sender", &relay), ("receiver", &host)] {
        if let Some(v) = v {
            lines.push(line(Mark::Ok, format!("Plugover {role} {v}"), "installed"));
        }
    }
    if relay.is_none() && host.is_none() {
        lines.push(line(Mark::Todo, "Plugover", "not installed"));
    }
    Ok(Found { lines, punktfunk: d.punktfunk.is_some(), sunshine, relay, host })
}

pub fn plan(role: Role, found: &Found, ctx: &Ctx) -> Result<Plan> {
    let d = detected()?;
    match role {
        Role::Relay => plan_relay(found, &d, ctx),
        Role::Host => plan_host(found, &d),
        Role::Uninstall => plan_uninstall(found, ctx),
    }
}

fn install_line(installed: &Option<String>, what: &str) -> Line {
    match installed {
        Some(v) if v == VERSION => line(Mark::Todo, format!("Reinstall the {what} {VERSION}"), "already this version"),
        Some(v) => line(Mark::Todo, format!("Update the {what}"), format!("{v} → {VERSION}")),
        None => line(Mark::Todo, format!("Install the {what} {VERSION}"), format!("{}, starts with Windows", install_dir().display())),
    }
}

/// Downloads with Windows' own curl.exe and checks the pinned hash.
fn download(url: &str, sha: &str) -> Result<PathBuf> {
    let name = url.rsplit('/').next().unwrap_or("download");
    let path = std::env::temp_dir().join(name);
    exec(Command::new("curl.exe").args(["-fsSL", "--retry", "2", "-o"]).arg(&path).arg(url))?;
    check_sha256(&path, sha)?;
    Ok(path)
}

/// Set when an installed driver needs Windows restarted.
static RESTART: AtomicBool = AtomicBool::new(false);

fn install_usbipd() -> Result<()> {
    let url = format!("https://github.com/dorssel/usbipd-win/releases/download/v{USBIPD_VERSION}/usbipd-win_{USBIPD_VERSION}_{ARCH}.msi");
    let msi = download(&url, USBIPD_SHA)?;
    let status = Command::new("msiexec.exe").arg("/i").arg(&msi).args(["/qn", "/norestart"]).status()?;
    match status.code() {
        Some(0) => {}
        Some(3010) => RESTART.store(true, Ordering::SeqCst),
        code => bail!("the usbipd-win installer failed (exit code {code:?})"),
    }
    anyhow::ensure!(crate::usbipd::exe().exists(), "usbipd.exe is not where it should be after installing usbipd-win");
    Ok(())
}

fn download_usbip() -> Result<PathBuf> {
    download(&format!("https://github.com/vadimgrn/usbip-win2/releases/download/v.{USBIP_VERSION}/USBip-{USBIP_VERSION}-{ARCH}.exe"), USBIP_SHA)
}

fn install_usbip() -> Result<()> {
    let installer = download_usbip()?;
    // The installer replaces the driver, so nothing may be plugged in through it. A host that stops
    // gives its devices back.
    stop_plugover()?;
    if let Err(e) = run_usbip_installer(&installer) {
        // Whatever ran before goes on running.
        ps(&format!("foreach ($t in {}, {}) {{ Start-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue }}", q(RELAY_TASK), q(HOST_TASK)))?;
        return Err(e);
    }
    RESTART.store(true, Ordering::SeqCst);
    Ok(())
}

fn run_usbip_installer(installer: &Path) -> Result<()> {
    let run = || -> Result<std::process::ExitStatus> {
        let mut child = Command::new(installer).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/COMPONENTS=main,client"]).spawn()?;
        let began = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            anyhow::ensure!(began.elapsed() < USBIP_PATIENCE, "the usbip-win2 installer hangs; restart Windows and run setup again");
            thread::sleep(Duration::from_millis(200));
        }
    };
    let mut status = run()?;
    // Now and then it crashes itself (0xC0000374, a corrupted heap), with nobody knowing how far it
    // got. Installing over that works.
    if status.code().is_some_and(|c| c as u32 >= 0xc000_0000) {
        eprintln!("the usbip-win2 installer crashed ({:#x}), so it runs once more", status.code().unwrap_or_default());
        status = run()?;
    }
    anyhow::ensure!(status.success(), "the usbip-win2 installer failed (exit code {:?})", status.code());
    let now = usbip_version().context("usbip.exe is not where it should be after installing usbip-win2")?;
    anyhow::ensure!(!older(Some(&now), USBIP_VERSION), "usbip-win2 is still {now}; restart Windows and run setup again");
    Ok(())
}

/// Says that the driver is to be replaced once Windows restarted: for how many seconds Windows had
/// run when that was last put off.
fn postponed() -> PathBuf {
    crate::program_data().join("driver-update")
}

fn kept_installer() -> PathBuf {
    crate::program_data().join(format!("USBip-{USBIP_VERSION}-{ARCH}.exe"))
}

/// Seconds since Windows started; shutting down with fast startup does not end that, and does not
/// unload the driver either.
fn uptime() -> u64 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() / 1000 }
}

/// Keeps the installer for the host's first start after Windows restarts, when nothing has been
/// plugged in through the old driver yet.
fn postpone_usbip() -> Result<()> {
    let installer = download_usbip()?;
    fs::copy(&installer, kept_installer()).context("keeping the driver's installer")?;
    fs::write(postponed(), uptime().to_string())?;
    RESTART.store(true, Ordering::SeqCst);
    Ok(())
}

/// Whether the driver waits for Windows to restart.
pub fn usbip_postponed() -> bool {
    postponed().exists()
}

/// Windows restarted since the note was written if it has run for less time than it had then. A
/// restart that this misses (nobody logged in for long) shows next time.
fn restarted(then: &str, now: u64) -> bool {
    then.trim().parse::<u64>().is_ok_and(|then| now < then)
}

/// Replaces the driver when that waited for a restart. The host calls this before it plugs anything
/// in, and runs on with whatever driver there is when it fails.
pub fn finish_usbip() {
    let Ok(then) = fs::read_to_string(postponed()) else { return };
    let now = uptime();
    if usbip_version().is_some_and(|v| usbip_outdated(&v)) {
        if !restarted(&then, now) {
            let _ = fs::write(postponed(), now.to_string());
            eprintln!("usbip-win2 gets updated to {USBIP_VERSION} once Windows restarts");
            return;
        }
        eprintln!("updating usbip-win2 to {USBIP_VERSION}");
        match check_sha256(&kept_installer(), USBIP_SHA).and_then(|()| run_usbip_installer(&kept_installer())) {
            Ok(()) => eprintln!("usbip-win2 is up to date"),
            Err(e) => eprintln!("could not update usbip-win2: {e:#}"),
        }
    }
    let _ = fs::remove_file(postponed());
    let _ = fs::remove_file(kept_installer());
}

/// The version of usbip-win2 installed here, if any.
pub fn usbip_version() -> Option<String> {
    let exe = crate::vhci::usbip_exe();
    exe.exists().then(|| probe(&exe, &["--version"])).flatten().map(|v| leading_version(&v)).filter(|v| !v.is_empty())
}

/// Whether the driver here is older than the one this release was made for.
pub fn usbip_outdated(version: &str) -> bool {
    older(Some(version), USBIP_VERSION)
}

/// Stops the host and the relay here, and any window.
fn stop_plugover() -> Result<()> {
    ps(&format!(
        "foreach ($t in {}, {}) {{ Stop-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue }}
         Get-Process plugover -ErrorAction SilentlyContinue | Where-Object Id -ne {} | Stop-Process -Force
         Start-Sleep -Milliseconds 500",
        q(RELAY_TASK),
        q(HOST_TASK),
        std::process::id()
    ))
    .map(drop)
}

/// Stops one role, whatever started it, and leaves the other and the window alone.
fn stop_role(task: &str, arg: &str) -> Result<()> {
    ps(&format!(
        "Stop-ScheduledTask -TaskName {} -ErrorAction SilentlyContinue
         Get-CimInstance Win32_Process -Filter \"Name='plugover.exe'\" | Where-Object {{ $_.CommandLine -match 'plugover\\.exe\"?\\s+{arg}(\\s|$)' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}
         Start-Sleep -Milliseconds 500",
        q(task)
    ))
    .map(drop)
}

pub fn binary(_role: Role) -> PathBuf {
    installed_exe()
}

pub fn delete(file: &Path) {
    let _ = fs::remove_file(file);
}

/// Copies this program into Program Files, which nothing may be running from then. Set up again by
/// the installed one, only the role it is about stops.
fn install_self(role: Role) -> Result<()> {
    fs::create_dir_all(install_dir())?;
    if is_me(&installed_exe()) {
        match role {
            Role::Relay => stop_role(RELAY_TASK, "relay")?,
            _ => stop_role(HOST_TASK, "host")?,
        }
    } else {
        stop_plugover()?;
        let old = previous(&installed_exe());
        if worth_keeping(&installed_exe()) && !is_me(&old) {
            fs::copy(installed_exe(), old).context("keeping the version that runs now")?;
        }
        fs::copy(std::env::current_exe()?, installed_exe()).context("copying plugover.exe into Program Files")?;
    }
    ps(&path_script(true)).context("adding Plugover to PATH")?;
    fs::write(install_dir().join("completion.ps1"), crate::completion(clap_complete::Shell::PowerShell))?;
    print!("{}", ps(&completion_script(true)).context("adding tab completion to PowerShell")?);
    // Keys and the host daemon's token stay readable by SYSTEM and administrators only. The
    // punktfunk plugin reaches the daemon over its own pipe, so LOCAL SERVICE loses the read on
    // the api folder that older versions gave it.
    let data = crate::program_data();
    let api = data.join("api");
    fs::create_dir_all(&api)?;
    ps(&format!(
        "icacls {} /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' | Out-Null
         icacls {} /remove:g '*S-1-5-19' | Out-Null",
        q(&data),
        q(&api)
    ))
    .map(drop)
}

/// Runs `plugover <arg>` as SYSTEM at boot, restarting it if it stops, and starts it now.
fn register_task(name: &str, arg: &str, log: &str) -> Result<()> {
    let exe = installed_exe();
    let log = crate::program_data().join(log);
    ps(&format!(
        "$action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument ('/c \"\"' + {exe} + '\" {arg} >> \"' + {log} + '\" 2>&1\"')
         $trigger = New-ScheduledTaskTrigger -AtStartup
         $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable `
             -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1)
         $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
         Register-ScheduledTask -TaskName {name} -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
         Start-ScheduledTask -TaskName {name}",
        exe = q(&exe),
        log = q(&log),
        name = q(name),
    ))
    .map(drop)
}

/// Registers the host to run in the session of the person at this computer, where it can show its
/// icon, from their login on. An administrator's tasks run with full rights without asking each
/// time. For anyone else, and while nobody is logged in (an update can come then), it runs as
/// SYSTEM from startup instead, without an icon.
fn register_host() -> Result<()> {
    let user = administrator_here();
    if user.is_empty() {
        warn("Plugover runs without its icon", "nobody with administrator rights is logged in", Some("log in as an administrator and run setup again to get it"));
        return register_task(HOST_TASK, "host", "host.log");
    }
    // Someone who turned "Start at login" off keeps it off. conhost fails while Windows still loads
    // the desktop, however long that takes, so it gets a few tries. A running host ignores the rest.
    ps(&format!(
        "$old = Get-ScheduledTask -TaskName {host} -ErrorAction SilentlyContinue
         $enabled = -not $old -or $old.Triggers[0].Enabled
         $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
         $principal = New-ScheduledTaskPrincipal -UserId {user} -LogonType Interactive -RunLevel Highest
         $triggers = foreach ($delay in 'PT10S', 'PT25S', 'PT40S', 'PT1M') {{
             $trigger = New-ScheduledTaskTrigger -AtLogOn -User {user}
             $trigger.Delay = $delay
             $trigger.Enabled = $enabled
             $trigger
         }}
         $action = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument ('--headless \"' + {exe} + '\" host --supervise')
         Register-ScheduledTask -TaskName {host} -Action $action -Trigger $triggers -Settings $settings -Principal $principal -Force | Out-Null
         $null = New-Item -Force {app}
         $null = New-ItemProperty -Force {app} -Name DisplayName -Value 'Plugover'
         Start-ScheduledTask -TaskName {host}",
        host = q(HOST_TASK),
        user = q(&user),
        exe = q(installed_exe()),
        app = q(APP_ID),
    ))?;
    register_window(&user)
}

fn start_menu() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into()).join(START_MENU)
}

/// Who is at this computer, when that is an administrator; else nothing.
fn administrator_here() -> String {
    ps("$user = (Get-CimInstance Win32_ComputerSystem).UserName
         if ($user -and ((Get-LocalGroupMember -SID 'S-1-5-32-544').Name -contains $user)) { $user }")
        .unwrap_or_default()
        .trim()
        .into()
}

/// The window's task, which opens it with full rights without asking each time, and the Start menu
/// entry that runs it.
fn register_window(user: &str) -> Result<()> {
    ps(&format!(
        "$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
         $principal = New-ScheduledTaskPrincipal -UserId {user} -LogonType Interactive -RunLevel Highest
         $action = New-ScheduledTaskAction -Execute 'conhost.exe' -Argument ('--headless \"' + {exe} + '\" window')
         Register-ScheduledTask -TaskName {window} -Action $action -Settings $settings -Principal $principal -Force | Out-Null
         $link = (New-Object -ComObject WScript.Shell).CreateShortcut({shortcut})
         $link.TargetPath = 'conhost.exe'
         $link.Arguments = '--headless schtasks.exe /Run /TN \"' + {window} + '\"'
         $link.IconLocation = {exe}
         $link.Description = 'Plugover'
         $link.Save()",
        window = q(WINDOW_TASK),
        user = q(user),
        exe = q(installed_exe()),
        shortcut = q(start_menu()),
    ))
    .map(drop)
}

/// What the task runs: the host, its output in the log, again after a crash and not after it quit.
pub fn supervise() -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    loop {
        let log = fs::OpenOptions::new().create(true).append(true).open(crate::program_data().join("host.log"))?;
        let status = Command::new(std::env::current_exe()?)
            .arg("host")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        if status.success() {
            return Ok(());
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn run_task(name: &str) -> Result<()> {
    anyhow::ensure!(task_exists(name), "Plugover is not set up here for whoever is logged in; run {} as an administrator", cmd("plugover setup"));
    exec(Command::new("schtasks").args(["/Run", "/TN", name])).map(drop)
}

/// Asking Windows takes a second or so, and only this process changes it.
static AUTOSTART: std::sync::Mutex<Option<Option<bool>>> = std::sync::Mutex::new(None);

/// Whether the host starts at login; `None` when setup did not install it.
pub fn autostart() -> Option<bool> {
    *AUTOSTART.lock().unwrap().get_or_insert_with(|| {
        let enabled = ps(&format!("(Get-ScheduledTask -TaskName {}).Triggers[0].Enabled", q(HOST_TASK))).ok()?;
        Some(enabled.trim() == "True")
    })
}

pub fn set_autostart(on: bool) -> Result<()> {
    ps(&format!(
        "$task = Get-ScheduledTask -TaskName {}
         foreach ($trigger in $task.Triggers) {{ $trigger.Enabled = ${on} }}
         Set-ScheduledTask -InputObject $task | Out-Null",
        q(HOST_TASK)
    ))?;
    *AUTOSTART.lock().unwrap() = Some(Some(on));
    Ok(())
}

pub fn open_window() -> Result<()> {
    run_task(WINDOW_TASK)
}

pub fn open(_socket: &Path) -> Result<()> {
    open_window()
}

/// Starts the host when the window opens and it does not run.
#[cfg(feature = "window")]
pub fn start_if_stopped(socket: &Path) -> Result<()> {
    let up = || crate::hostd::call(socket, &crate::hostd::Request::Status).is_ok();
    if up() {
        return Ok(());
    }
    run_task(HOST_TASK)?;
    wait_for("Plugover", up)
}

/// What the window's Fix buttons do, each as setup does it. The words go to the person who asked.
pub fn fix(what: &str) -> Result<&'static str> {
    match what {
        "relay" => {
            exec(Command::new("schtasks").args(["/Run", "/TN", RELAY_TASK]))?;
            wait_for("the sender", relay_answers)?;
        }
        "usbipd" => install_usbipd()?,
        "usbip" => install_usbip()?,
        "tailscale" => relay_firewall(&Opened::read().context("setup has not opened the firewall here")?.and_tailscale())?,
        _ => bail!("nothing to fix is called {what}"),
    }
    Ok(if RESTART.load(Ordering::SeqCst) { "Restart Windows once to finish it." } else { "" })
}

/// The other role beside the one here, for the window. Answers what is left to do.
#[cfg(feature = "window")]
fn add(role: Role) -> Result<String> {
    super::guided::carry_out(role, super::guided::plan(role, false)?, |_| ())?;
    Ok(std::mem::take(&mut *crate::term::WARNED.lock().unwrap()).join("\n"))
}

#[cfg(feature = "window")]
pub fn add_host() -> Result<String> {
    add(Role::Host)
}

#[cfg(feature = "window")]
pub fn add_relay() -> Result<String> {
    add(Role::Relay)
}

/// Takes one role away and leaves the other. Pairings and settings stay.
#[cfg(feature = "window")]
pub fn remove_role(role: Role) -> Result<()> {
    super::guided::carry_out(Role::Uninstall, super::guided::without(role)?, |_| ())
}

/// The window has every right already.
#[cfg(feature = "window")]
pub fn run_fix(what: &str) -> Result<String> {
    fix(what).map(str::to_string)
}

fn firewall_rule(name: &str, rule: &str) -> String {
    format!(
        "Remove-NetFirewallRule -DisplayName {n} -ErrorAction SilentlyContinue
         New-NetFirewallRule -DisplayName {n} -Direction Inbound {rule} -Profile Any | Out-Null\n",
        n = q(name)
    )
}

// --- Relay -------------------------------------------------------------------------------------

fn plan_relay(found: &Found, d: &Detected, ctx: &Ctx) -> Result<Plan> {
    let mut lines = Vec::new();
    let need_usbipd = older(d.usbipd.as_deref(), USBIPD_VERSION);
    lines.push(if need_usbipd {
        line(Mark::Todo, format!("Install usbipd-win {USBIPD_VERSION}"), "serves the devices; from its GitHub release, checksum pinned")
    } else {
        line(Mark::Ok, "usbipd-win", "up to date")
    });
    lines.push(install_line(&found.relay, "sender"));
    // Windows knows the local network by itself; --lan narrows or widens it.
    let before = Opened::read();
    let further = remote_networks(ctx, &before)?;
    let lan = match &ctx.args.lan {
        Some(l) => networks(l)?,
        None => before.map(|o| o.lan).filter(|l| !l.is_empty()).unwrap_or_else(|| vec![LOCAL.into()]),
    };
    let open = Opened { firewall: "windows".into(), lan, remote: further.clone() };
    let from = [&open.lan[..], &open.remote].concat().join(", ").replace(LOCAL, "the local network");
    lines.push(line(Mark::Todo, "Set up the firewall", format!("Plugover on TCP 7275 from {from}; usbipd's own port 3240 blocked")));
    if open_to_all(&further) {
        lines.push(line(Mark::Warn, "Any address on the internet can reach the sender", "it still pairs only with receivers that have the code"));
    }
    let new_code = found.relay.is_none() || (ctx.interactive && !ctx.args.yes && ctx.confirm("Print a new pairing code at the end?", false)?);
    if new_code {
        lines.push(line(Mark::Todo, "Print a pairing code", "you type it on the receiver"));
    }

    let mut notices: Vec<Notice> = update_notice(&found.relay).into_iter().collect();
    if need_usbipd {
        notices.push(notice(About::Program, "Installs usbipd-win", "A free program that shares USB devices. Plugover needs it."));
    }
    let from = if further.is_empty() { "your local network" } else { "your local network and VPN" };
    notices.push(notice(About::Firewall, "Lets your other computers in", format!("Opens the Windows firewall for Plugover, for {from} only.")));

    let mut steps: Vec<(String, Action)> = Vec::new();
    if need_usbipd {
        steps.push((format!("Installing usbipd-win {USBIPD_VERSION}"), Box::new(install_usbipd)));
    }
    steps.push((format!("Installing plugover {VERSION}"), Box::new(|| install_self(Role::Relay))));
    steps.push(("Setting up the firewall".into(), Box::new(move || relay_firewall(&open))));
    steps.push(("Starting the sender".into(), Box::new(|| register_task(RELAY_TASK, "relay", "relay.log"))));
    if found.host.is_none() {
        lines.push(line(Mark::Todo, "Add Plugover to the Start menu", "its window chooses what this sender shares"));
        steps.push(("Adding Plugover to the Start menu".into(), Box::new(|| {
            let user = administrator_here();
            if user.is_empty() {
                warn("Plugover is not in the Start menu", "nobody with administrator rights is logged in", Some("log in as an administrator and run setup again to get it"));
                return Ok(());
            }
            register_window(&user)
        })));
    } else {
        // Replacing the program stopped it.
        steps.push(("Starting the receiver daemon again".into(), Box::new(|| run_task(HOST_TASK))));
    }
    steps.push(("Checking that the sender answers".into(), Box::new(|| wait_for("the sender", relay_answers))));
    let after: Action = Box::new(move || {
        restart_note("usbipd-win starts");
        if new_code {
            crate::cli::print_code(&crate::relay::open_pairing(&crate::relay_state(), false)?, false);
            println!("\n  {}", paint(DIM, "For a new code later, run \"plugover code\" in an administrator terminal."));
        } else {
            ok("The sender is up to date", "pairings are kept");
        }
        println!("\n  {} on the receiver, open Plugover, or run {}.", paint(DIM, "Next:"), cmd("plugover pair"));
        Ok(())
    });
    Ok(Plan { lines, notices, steps, root: true, after })
}

/// Said when another version is replaced.
fn update_notice(installed: &Option<String>) -> Option<Notice> {
    let old = installed.as_ref().filter(|v| *v != VERSION && *v != "?")?;
    Some(notice(About::Update, format!("Updates Plugover {old} to {VERSION}"), "Pairings and settings stay."))
}

/// usbipd has no authentication of its own: anyone who reaches its port could skip pairing. Only
/// Plugover talks to it, over loopback, which Windows Firewall does not filter.
fn relay_firewall(open: &Opened) -> Result<()> {
    let exe = q(installed_exe());
    let remote = open.lan.iter().chain(&open.remote).flat_map(|n| for_windows(n)).map(q).collect::<Vec<_>>().join(",");
    let mut script = String::from("Get-NetFirewallRule -DisplayName 'usbipd' -ErrorAction SilentlyContinue | Disable-NetFirewallRule\n");
    script += &firewall_rule("Plugover (block usbipd)", "-Protocol TCP -LocalPort 3240 -Action Block");
    script += &firewall_rule("Plugover (mDNS)", &format!("-Program {exe} -Protocol UDP -LocalPort 5353 -Action Allow"));
    script += &firewall_rule("Plugover relay", &format!("-Program {exe} -Protocol TCP -LocalPort 7275 -RemoteAddress {remote} -Action Allow"));
    script += "if ((Get-NetFirewallProfile | Where-Object { -not $_.Enabled }).Count -gt 0) { 'firewall-off' }";
    let said = ps(&script)?;
    fs::write(firewall_record(), open.text())?;
    if said.contains("firewall-off") {
        warn("Windows Firewall is off for some networks", "there, usbipd's port 3240 is reachable without pairing", None);
    }
    Ok(())
}

/// Windows Firewall takes no network of every address, but does take its two halves.
fn for_windows(network: &str) -> Vec<&str> {
    match network {
        "0.0.0.0/0" => vec!["0.0.0.0/1", "128.0.0.0/1"],
        "::/0" => vec!["::/1", "8000::/1"],
        n => vec![n],
    }
}

fn restart_note(what: &str) {
    if RESTART.load(Ordering::SeqCst) {
        println!("  {} {}", paint(WARN.bold(), "!"), paint(WARN, format!("Restart Windows once so {what}.")));
    }
}

// --- Host --------------------------------------------------------------------------------------

fn plan_host(found: &Found, d: &Detected) -> Result<Plan> {
    let mut lines = Vec::new();
    let need_usbip = older(d.usbip.as_deref(), USBIP_VERSION);
    let postpone = d.usbip.as_deref().is_some_and(|v| leading_version(v) == USBIP_STUCK);
    lines.push(if postpone {
        line(Mark::Todo, format!("Update usbip-win2 to {USBIP_VERSION}"), "after you restart Windows; until then the driver here stays in use")
    } else if need_usbip {
        line(Mark::Todo, format!("Install usbip-win2 {USBIP_VERSION}"), "the USB/IP driver; from its GitHub release, checksum pinned")
    } else {
        line(Mark::Ok, "usbip-win2", "up to date")
    });
    lines.push(install_line(&found.host, "receiver"));
    let punktfunk = d.punktfunk.clone();
    lines.push(match (&punktfunk, PLUGIN.is_empty()) {
        (Some(_), false) => line(Mark::Todo, "Add the Plugover plugin to punktfunk", "it tells Plugover when a stream runs"),
        (Some(_), true) => line(Mark::Warn, "This build has no punktfunk plugin inside", "release builds from scripts/build.sh do"),
        (None, _) if !found.sunshine.is_empty() => line(Mark::Ok, "Plugover in the Start menu", "with an icon in the notification area while it runs"),
        (None, _) => line(Mark::Warn, "No streaming app found", "devices you turn on stay connected; run setup again after installing one"),
    });

    let mut notices: Vec<Notice> = update_notice(&found.host).into_iter().collect();
    if postpone {
        notices.push(notice(About::Program, "Updates the USB driver after you restart Windows", "Until then the one you have stays in use."));
    } else if need_usbip {
        notices.push(notice(About::Program, "Installs the usbip-win2 driver", "With it, devices from the other computer work as if they were plugged in here."));
    }
    if punktfunk.is_some() && !PLUGIN.is_empty() {
        notices.push(notice(About::Streams, "Adds a plugin to punktfunk", "Devices then connect by themselves when a stream starts."));
    }
    for h in found.sunshine.iter().filter(|h| fs::read_to_string(&h.config).is_ok_and(|c| !crate::sunshine::hooked(&c))) {
        let app = h.title();
        notices.push(notice(About::Streams, format!("Adds a command to {app}'s settings"), format!("Devices then connect by themselves when a stream starts. Restart {app} afterwards.")));
    }
    if punktfunk.is_none() && found.sunshine.is_empty() {
        notices.push(notice(About::Streams, "Found no streaming app", "Devices you turn on stay connected all the time. Open this again after you install one."));
    }

    let mut steps: Vec<(String, Action)> = Vec::new();
    if need_usbip && !postpone {
        steps.push((format!("Installing usbip-win2 {USBIP_VERSION}"), Box::new(install_usbip)));
    }
    steps.push((format!("Installing plugover {VERSION}"), Box::new(|| install_self(Role::Host))));
    if postpone {
        steps.push((format!("Getting usbip-win2 {USBIP_VERSION} ready for the restart"), Box::new(postpone_usbip)));
    }
    steps.push((
        "Letting mDNS through the firewall".into(),
        Box::new(|| ps(&firewall_rule("Plugover (mDNS)", &format!("-Program {} -Protocol UDP -LocalPort 5353 -Action Allow", q(installed_exe())))).map(drop)),
    ));
    steps.push(("Starting the receiver daemon".into(), Box::new(register_host)));
    if let Some(pf) = punktfunk.filter(|_| !PLUGIN.is_empty()) {
        steps.push(("Adding the punktfunk plugin".into(), Box::new(move || add_plugin(&pf))));
    }
    steps.push((
        "Checking that the receiver daemon answers".into(),
        Box::new(|| wait_for("the receiver daemon", || crate::hostd::call(&crate::endpoint(), &crate::hostd::Request::Status).is_ok())),
    ));
    super::hook_streaming_hosts(found, &installed_exe(), &mut lines, &mut steps);
    if found.relay.is_some() {
        // Replacing the program stopped it.
        steps.push(("Starting the sender again".into(), Box::new(|| run_task(RELAY_TASK))));
    }
    let after: Action = Box::new(|| {
        restart_note("the USB/IP driver loads");
        crate::doctor::checks(&crate::endpoint(), &crate::config_dir().join("host.toml"), &crate::relay_state());
        next_steps_host();
        Ok(())
    });
    Ok(Plan { lines, notices, steps, root: true, after })
}

fn add_plugin(punktfunk: &Path) -> Result<()> {
    // The runner re-resolves packages from inside its own tree, so the package lives there.
    let vendor = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into()).join(r"punktfunk\plugins\vendor");
    fs::create_dir_all(&vendor)?;
    let path = vendor.join(plugin_file());
    fs::write(&path, PLUGIN)?;
    // punktfunk takes a spec without a '/' for one of its own package names.
    let spec = path.to_string_lossy().replace('\\', "/");
    exec(Command::new(punktfunk).args(["plugins", "add", &spec, "--allow-public-registry"]))?;
    super::drop_old_plugins(&path);
    exec(Command::new(punktfunk).args(["plugins", "enable"])).map(drop)
}

// --- Uninstall ---------------------------------------------------------------------------------

fn plan_uninstall(found: &Found, ctx: &Ctx) -> Result<Plan> {
    let (relay, host) = ctx.removing(found)?;
    // Both roles share one plugover.exe; it goes only with the last of them.
    let everything = relay == found.relay.is_some() && host == found.host.is_some();
    let mut lines = Vec::new();
    for (role, removed, there) in [("sender", relay, found.relay.is_some()), ("receiver", host, found.host.is_some())] {
        if removed {
            lines.push(line(Mark::Todo, format!("Remove the {role}"), "its task and firewall rules"));
        } else if there {
            lines.push(line(Mark::Ok, format!("Keep the {role}"), "still installed"));
        }
    }
    if everything {
        lines.push(line(Mark::Todo, "Remove plugover.exe", install_dir().display().to_string()));
    }
    let purge = ctx.args.purge || (!ctx.args.yes && ctx.interactive && ctx.confirm("Also delete pairings and settings?", false)?);
    if purge {
        lines.push(line(Mark::Todo, "Delete pairings and settings", "you pair again after reinstalling"));
    }
    let notices = vec![notice(About::Removal, "Removes Plugover", "With its service, Start menu entry and firewall rules. The USB drivers it installed stay.")];
    let steps: Vec<(String, Action)> = vec![("Removing Plugover".into(), Box::new(move || remove(relay, host, everything, purge)))];
    let after: Action = Box::new(move || {
        let done = if everything { "Plugover is gone." } else if relay { "The sender is gone." } else { "The receiver is gone." };
        println!("  {}", paint(GOOD.bold(), done));
        println!("  {}", paint(DIM, "usbipd-win and usbip-win2 stay installed; remove them in Settings > Apps if nothing else uses them."));
        Ok(())
    });
    Ok(Plan { lines, notices, steps, root: true, after })
}

/// Removes the relay, the host or both; `everything` when nothing of Plugover stays.
fn remove(relay: bool, host: bool, everything: bool, purge: bool) -> Result<()> {
    if host {
        super::unhook_streaming_hosts();
    }
    let mut script = String::new();
    for (task, on) in [(RELAY_TASK, relay), (HOST_TASK, host)] {
        if on {
            script += &format!(
                "Stop-ScheduledTask -TaskName {t} -ErrorAction SilentlyContinue
                 Unregister-ScheduledTask -TaskName {t} -Confirm:$false -ErrorAction SilentlyContinue\n",
                t = q(task)
            );
        }
    }
    if host {
        let _ = fs::remove_file(postponed());
        let _ = fs::remove_file(kept_installer());
        script += &format!(
            "Remove-Item {} -ErrorAction SilentlyContinue
             Get-CimInstance Win32_Process -Filter \"Name='plugover.exe'\" |
                 Where-Object {{ $_.ProcessId -ne {} -and $_.CommandLine -match 'plugover\\.exe\"? +(host|window)\\b' }} |
                 ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}\n",
            q(APP_ID),
            std::process::id()
        );
    }
    if everything {
        // Either role has a window.
        script += &format!(
            "Unregister-ScheduledTask -TaskName {} -Confirm:$false -ErrorAction SilentlyContinue
             Remove-Item {} -ErrorAction SilentlyContinue\n",
            q(WINDOW_TASK),
            q(start_menu())
        );
        script += &path_script(false);
        script += &completion_script(false);
        // Either role adds it.
        script += "Remove-NetFirewallRule -DisplayName 'Plugover (mDNS)' -ErrorAction SilentlyContinue\n";
        script += &format!("Get-Process plugover -ErrorAction SilentlyContinue | Where-Object Id -ne {} | Stop-Process -Force\n", std::process::id());
    }
    if relay {
        // Setup turned usbipd's own rule off; leave usbipd-win as it was before Plugover.
        script += "foreach ($n in 'Plugover (block usbipd)', 'Plugover relay') {
             Remove-NetFirewallRule -DisplayName $n -ErrorAction SilentlyContinue
         }
         Get-NetFirewallRule -DisplayName 'usbipd' -ErrorAction SilentlyContinue | Enable-NetFirewallRule\n";
        let _ = fs::remove_file(firewall_record());
    }
    if host {
        script += "$pf = (Get-Command punktfunk-host -ErrorAction SilentlyContinue).Source
         if ($pf) { & $pf plugins remove punktfunk-plugin-plugover 2>&1 | Out-Null }
         Remove-Item (Join-Path $env:ProgramData 'punktfunk\\plugins\\vendor\\punktfunk-plugin-plugover-*.tgz') -ErrorAction SilentlyContinue\n";
    }
    if purge {
        let data = crate::program_data();
        // The other role keeps its own files.
        let gone = match (everything, relay) {
            (true, _) => vec![data],
            (false, true) => {
                let (state, window) = (crate::relay_state(), crate::state::PairingWindow::path(&crate::relay_state()));
                vec![state.with_extension("lock"), window.with_extension("lock"), crate::relay::local::endpoint(&state), state, window]
            }
            (false, false) => vec![data.join("host.toml"), data.join("host.lock"), data.join("host.plugged.toml"), data.join("automations.toml"), data.join("automations.unread.toml"), data.join("window.toml"), data.join("battery.toml"), crate::endpoint()],
        };
        for path in gone {
            script += &format!("Remove-Item -Recurse -Force {} -ErrorAction SilentlyContinue\n", q(path));
        }
    }
    if host {
        script += "Remove-Item 'HKLM:\\SOFTWARE\\Plugover' -ErrorAction SilentlyContinue\n";
    }
    ps(&script)?;
    if !everything {
        return Ok(());
    }
    let mut last = None;
    for e in fs::read_dir(install_dir()).into_iter().flatten().flatten() {
        if is_me(&e.path()) {
            last = Some(e.path());
        } else {
            let _ = fs::remove_file(e.path());
        }
    }
    match last {
        Some(me) => delete_after_this(&me),
        None => {
            let _ = fs::remove_dir(install_dir());
            Ok(())
        }
    }
}

/// A running program cannot delete itself, so another one waits for its end and does it, unless setup
/// put Plugover back by then.
fn delete_after_this(me: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "Wait-Process -Id {} -ErrorAction SilentlyContinue
         if (-not (Get-ScheduledTask -TaskName {}, {} -ErrorAction SilentlyContinue)) {{
             Remove-Item {} -Force
             Remove-Item {}
         }}",
        std::process::id(),
        q(RELAY_TASK),
        q(HOST_TASK),
        q(me),
        q(install_dir())
    );
    let quiet = Stdio::null;
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode(&script)])
        .current_dir(std::env::temp_dir())
        .stdin(quiet()).stdout(quiet()).stderr(quiet())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("deleting plugover.exe once setup ends")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "shows a notification, and needs Plugover set up here"]
    fn windows_takes_a_notification() {
        notify("It's a test", "Two words & <three>").unwrap();
        let kept = ps("$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
             [Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('Plugover') | ForEach-Object { $_.Content.GetXml() }").unwrap();
        std::println!("{kept}");
        assert!(kept.contains("It's a test") && kept.contains("Two words &amp; &lt;three&gt;"));
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn only_a_restart_makes_windows_younger() {
        assert!(restarted("5000", 40));
        assert!(!restarted("5000", 5000));
        assert!(!restarted("5000", 9000));
        assert!(!restarted("", 40), "a note that cannot be read proves nothing");
    }

    #[test]
    fn compares_versions() {
        assert_eq!(leading_version("5.3.0+42.Branch.main.Sha.abc"), "5.3.0");
        assert!(older(None, "5.3.0"));
        assert!(older(Some("5.2.0"), "5.3.0"));
        assert!(!older(Some("5.3.0"), "5.3.0"));
        assert!(!older(Some("0.9.10.0"), "0.9.8.0"));
    }
}
