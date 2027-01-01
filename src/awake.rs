//! While devices from here are in use, this computer does not fall asleep by itself. Someone at it
//! can still put it to sleep, and it sleeps as usual once nothing is lent.

use std::{
    thread,
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_secs(5);
/// Desktops that have been idle for long sleep the moment nothing stops them. A receiver that
/// loses its network or restarts gets this long to come back.
const LINGER: Duration = Duration::from_secs(120);

/// Something held while devices are in use, and let go when dropped.
pub trait Hold {
    fn new() -> Self;
    /// Called every few seconds, as what there is to hold may change (someone logs in).
    fn renew(&mut self);
}

/// Whether to hold on, by when something was last in use.
fn wanted(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|at| now.duration_since(at) < LINGER)
}

/// Holds an `H` for as long as `used` says something is in use.
pub fn hold_while<H: Hold>(used: impl Fn() -> bool + Send + 'static) {
    thread::spawn(move || {
        let (mut last, mut hold) = (None, None::<H>);
        loop {
            let now = Instant::now();
            if used() {
                last = Some(now);
            }
            if wanted(last, now) {
                hold.get_or_insert_with(H::new).renew();
            } else {
                hold = None;
            }
            thread::sleep(LOOK);
        }
    });
}

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

/// Every desktop has its own idle timer and asks only its own session whether it may sleep:
/// PowerDevil (KDE) and xfce4-power-manager offer org.freedesktop.PowerManagement, GNOME, Cinnamon
/// and MATE ask org.gnome.SessionManager, swayidle and hypridle ask logind, COSMIC its
/// screensaver. logind's `sleep` lock would stop them all, but also the power button, the lid and
/// "Sleep" in the menu. The sender runs as root outside every session, so it starts a helper in
/// each one (`plugover keep-awake`).
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use anyhow::{Context, Result, bail};
    use std::{collections::BTreeSet, env, path::PathBuf, process};
    use zbus::{Connection, OwnedObjectPath, Variant, fdo};

    const RENEW: Duration = Duration::from_secs(30);
    const WHY: &str = "A USB device plugged in here is in use";

    /// A lock held for as long as its file is open.
    type Lock = zbus::OwnedFd;

    async fn idle_lock(system: &Connection) -> Result<Lock> {
        let m = system
            .call_method(Some("org.freedesktop.login1"), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "Inhibit", &("idle", "Plugover", WHY, "block"))
            .await?;
        Ok(m.body().deserialize()?)
    }

    /// Whether a session has a desktop, or a login screen, with an idle timer of its own.
    fn desktop(class: &str, kind: &str, state: &str) -> bool {
        matches!(class, "user" | "greeter") && matches!(kind, "x11" | "wayland" | "mir") && state != "closing"
    }

    async fn desktops(system: &Connection) -> Result<BTreeSet<u32>> {
        let login = zbus::Proxy::new(system, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager").await?;
        let sessions: Vec<(String, u32, String, String, OwnedObjectPath)> = login.call("ListSessions", &()).await?;
        let mut uids = BTreeSet::new();
        for (_, uid, _, _, path) in sessions {
            let s = zbus::Proxy::new(system, "org.freedesktop.login1", path, "org.freedesktop.login1.Session").await?;
            // One that just ended has no properties any more.
            let (Ok(class), Ok(kind), Ok(state)) =
                (s.get_property::<String>("Class").await, s.get_property::<String>("Type").await, s.get_property::<String>("State").await)
            else {
                continue;
            };
            if desktop(&class, &kind, &state) {
                uids.insert(uid);
            }
        }
        Ok(uids)
    }

    /// What a sender holds: a helper in every desktop, or logind's own idle lock without any.
    pub struct Awake {
        bin: Option<PathBuf>,
        bus: Option<Connection>,
        helpers: BTreeSet<u32>,
        idle: Option<Lock>,
        renewed: Option<Instant>,
        failed: bool,
    }

    /// Of this process, so that a sender that restarts does not take the old one's helpers for its own.
    fn unit(uid: u32) -> String {
        format!("plugover-awake-{uid}-{}.service", process::id())
    }

    async fn manager(bus: &Connection) -> zbus::Result<zbus::Proxy<'_>> {
        zbus::Proxy::new(bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager").await
    }

    impl Awake {
        async fn look(&mut self) -> Result<()> {
            let bus = match &self.bus {
                Some(b) => b.clone(),
                None => self.bus.insert(Connection::system().await.context("connecting to the system bus")?).clone(),
            };
            let now = desktops(&bus).await.context("asking who is logged in")?;
            for gone in self.helpers.difference(&now) {
                let _ = stop(&bus, *gone).await;
            }
            self.helpers.retain(|u| now.contains(u));
            if now.is_empty() {
                if self.idle.is_none() {
                    self.idle = Some(idle_lock(&bus).await.context("asking logind to stay awake")?);
                }
                return Ok(());
            }
            self.idle = None;
            for uid in now {
                self.start(&bus, uid).await.with_context(|| format!("asking the desktop of user {uid} to stay awake"))?;
                self.helpers.insert(uid);
            }
            Ok(())
        }

        /// Also starts one that ended, and leaves one that runs.
        async fn start(&self, bus: &Connection, uid: u32) -> Result<()> {
            let bin = self.bin.as_deref().and_then(|p| p.to_str()).context("cannot tell where this program is")?;
            let us = bus.unique_name().context("no name on the system bus")?.to_string();
            let properties: Vec<(&str, Variant)> = vec![
                ("Description", "Keeps the computer awake while its USB devices are in use (Plugover)".into()),
                ("User", uid.to_string().into()),
                ("Environment", vec![format!("DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus")].into()),
                ("ExecStart", vec![(bin, vec![bin, "keep-awake", &us], false)].into()),
                ("NoNewPrivileges", true.into()),
                ("CollectMode", "inactive-or-failed".into()),
            ];
            let more: Vec<(&str, Vec<(&str, Variant)>)> = Vec::new();
            match manager(bus).await?.call_method("StartTransientUnit", &(unit(uid), "fail", properties, more)).await {
                Err(zbus::Error::MethodError(name, ..)) if name == "org.freedesktop.systemd1.UnitExists" => Ok(()),
                r => Ok(r.map(|_| ())?),
            }
        }
    }

    async fn stop(bus: &Connection, uid: u32) -> Result<()> {
        manager(bus).await?.call_method("StopUnit", &(unit(uid), "fail")).await?;
        Ok(())
    }

    impl Hold for Awake {
        fn new() -> Self {
            Awake { bin: env::current_exe().ok(), bus: None, helpers: BTreeSet::new(), idle: None, renewed: None, failed: false }
        }

        fn renew(&mut self) {
            if self.renewed.is_some_and(|at| at.elapsed() < RENEW) {
                return;
            }
            self.renewed = Some(Instant::now());
            match zbus::block_on(self.look()) {
                Ok(()) => self.failed = false,
                Err(e) => {
                    self.bus = None;
                    if !std::mem::replace(&mut self.failed, true) {
                        eprintln!("this computer may fall asleep while its devices are in use: {e:#}");
                    }
                }
            }
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            if let Some(bus) = &self.bus {
                for uid in &self.helpers {
                    let _ = zbus::block_on(stop(bus, *uid));
                }
            }
        }
    }

    /// Who decides about sleep in a session, and how to ask.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Desktop {
        PowerManagement,
        SessionManager,
    }

    impl Desktop {
        fn name(self) -> &'static str {
            match self {
                Desktop::PowerManagement => "org.freedesktop.PowerManagement",
                Desktop::SessionManager => "org.gnome.SessionManager",
            }
        }

        /// Held until this connection closes.
        async fn ask(self, session: &Connection) -> zbus::Result<()> {
            let name = Some(self.name());
            match self {
                Desktop::PowerManagement => {
                    session
                        .call_method(name, "/org/freedesktop/PowerManagement/Inhibit", Some("org.freedesktop.PowerManagement.Inhibit"), "Inhibit", &("Plugover", WHY))
                        .await?
                }
                // 4: the session may not be suspended.
                Desktop::SessionManager => session.call_method(name, "/org/gnome/SessionManager", name, "Inhibit", &("plugover", 0u32, WHY, 4u32)).await?,
            };
            Ok(())
        }
    }

    /// For desktops without a power manager of their own: what their idle timers look at.
    struct Plain {
        _idle: Option<Lock>,
        _screensaver: Option<Connection>,
    }

    impl Plain {
        async fn ask(system: &Connection) -> Result<Plain> {
            const SCREENSAVER: &str = "org.freedesktop.ScreenSaver";
            let session = Connection::session().await?;
            let asked = session.call_method(Some(SCREENSAVER), "/org/freedesktop/ScreenSaver", Some(SCREENSAVER), "Inhibit", &("Plugover", WHY)).await;
            let plain = Plain { _idle: idle_lock(system).await.ok(), _screensaver: asked.is_ok().then_some(session) };
            if plain._idle.is_none() && plain._screensaver.is_none() {
                bail!("nothing in this session can be asked to stay awake");
            }
            Ok(plain)
        }
    }

    /// Keeps the session of the user who runs this awake, until `sender` leaves the system bus.
    pub fn keep(sender: &str) -> Result<()> {
        let (system, session) = zbus::block_on(async { anyhow::Ok((Connection::system().await?, Connection::session().await?)) })?;
        let there = zbus::block_on(fdo::DBusProxy::new(&system))?;
        let here = zbus::block_on(fdo::DBusProxy::new(&session))?;
        let mut asked: Vec<(Desktop, String)> = Vec::new();
        let mut plain = None;
        while zbus::block_on(there.name_has_owner(sender.try_into()?))? {
            for desktop in [Desktop::PowerManagement, Desktop::SessionManager] {
                // The desktop may still be starting, or start over.
                let owner = zbus::block_on(here.get_name_owner(desktop.name().try_into()?)).ok().map(|o| o.to_string());
                if asked.iter().any(|(d, o)| *d == desktop && Some(o) == owner.as_ref()) {
                    continue;
                }
                asked.retain(|(d, _)| *d != desktop);
                let Some(owner) = owner else { continue };
                match zbus::block_on(desktop.ask(&session)) {
                    Ok(()) => asked.push((desktop, owner)),
                    Err(e) => eprintln!("{} does not stay awake: {e}", desktop.name()),
                }
            }
            if !asked.is_empty() {
                plain = None;
            } else if plain.is_none() {
                plain = Some(zbus::block_on(Plain::ask(&system))?);
            }
            // The session ends with its bus.
            zbus::block_on(here.get_id())?;
            thread::sleep(LOOK);
        }
        // A sender that restarts (an update) needs a moment to start its own.
        thread::sleep(LOOK * 4);
        Ok(())
    }

    #[cfg(test)]
    #[test]
    fn desktops_and_login_screens_get_a_helper() {
        assert!(desktop("user", "wayland", "active") && desktop("user", "x11", "online") && desktop("greeter", "wayland", "active"));
        assert!(!desktop("user", "tty", "active") && !desktop("manager", "unspecified", "active") && !desktop("user", "wayland", "closing"));
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::winhid::wide;
    use std::{collections::HashSet, ffi::c_void, ptr};
    use windows_sys::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
            NetworkManagement::WiFi::{WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, wlan_interface_state_connected, wlan_intf_opcode_media_streaming_mode},
            System::{
                LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
                Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest},
                Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
            },
        },
        core::GUID,
    };

    /// What a sender holds. `powercfg /requests` shows it.
    pub struct Awake {
        request: HANDLE,
        wifi: Streaming,
    }

    impl Hold for Awake {
        fn new() -> Self {
            let mut why = wide("A USB device plugged in here is in use (Plugover)");
            let context = REASON_CONTEXT { Version: 0, Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING, Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() } };
            // SAFETY: Windows copies the text before it returns; the handle is checked before use.
            let request = unsafe { PowerCreateRequest(&context) };
            // SAFETY: as above.
            if request == INVALID_HANDLE_VALUE || unsafe { PowerSetRequest(request, PowerRequestSystemRequired) } == 0 {
                eprintln!("this computer may fall asleep while its devices are in use: {}", std::io::Error::last_os_error());
            }
            Awake { request, wifi: Streaming::new() }
        }

        fn renew(&mut self) {
            self.wifi.renew();
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            if self.request != INVALID_HANDLE_VALUE {
                // SAFETY: closing the handle ends the request; nothing uses it after this.
                unsafe { CloseHandle(self.request) };
            }
        }
    }

    type Open = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
    type Close = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
    type Enum = unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32;
    type Set = unsafe extern "system" fn(HANDLE, *const GUID, i32, u32, *const c_void, *const c_void) -> u32;
    type Free = unsafe extern "system" fn(*const c_void);

    /// Windows' streaming mode for Wi-Fi: no search for other networks, which holds packets up for
    /// a moment every minute or so, and less power saving. Ends with the handle.
    pub struct Streaming {
        api: Option<(HANDLE, Close, Enum, Set, Free)>,
        /// Connected adapters it was set on.
        set: HashSet<u128>,
    }

    fn key(g: &GUID) -> u128 {
        let d = u64::from_be_bytes(g.data4);
        u128::from(g.data1) << 96 | u128::from(g.data2) << 80 | u128::from(g.data3) << 64 | u128::from(d)
    }

    impl Hold for Streaming {
        fn new() -> Self {
            // Windows Server comes without this library.
            // SAFETY: the types are those of wlanapi.h; the library stays loaded for good.
            let api = unsafe {
                let lib = LoadLibraryExW(wide("wlanapi.dll").as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                let find = |name: &std::ffi::CStr| (!lib.is_null()).then(|| GetProcAddress(lib, name.as_ptr().cast())).flatten();
                match (find(c"WlanOpenHandle"), find(c"WlanCloseHandle"), find(c"WlanEnumInterfaces"), find(c"WlanSetInterface"), find(c"WlanFreeMemory")) {
                    (Some(open), Some(close), Some(list), Some(set), Some(free)) => {
                        let (mut version, mut handle) = (0, ptr::null_mut());
                        // Fails while the Wi-Fi service is off, as on computers without Wi-Fi.
                        let open = std::mem::transmute::<unsafe extern "system" fn() -> isize, Open>(open);
                        (open(2, ptr::null(), &mut version, &mut handle) == 0).then(|| {
                            (
                                handle,
                                std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(close),
                                std::mem::transmute::<unsafe extern "system" fn() -> isize, Enum>(list),
                                std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(set),
                                std::mem::transmute::<unsafe extern "system" fn() -> isize, Free>(free),
                            )
                        })
                    }
                    _ => None,
                }
            };
            Streaming { api, set: HashSet::new() }
        }

        /// An adapter that connects again has lost the mode.
        fn renew(&mut self) {
            let Some((handle, _, list, set, free)) = self.api else { return };
            let mut found = ptr::null_mut::<WLAN_INTERFACE_INFO_LIST>();
            // SAFETY: on success `found` holds dwNumberOfItems entries, copied before it is freed.
            let adapters: Vec<WLAN_INTERFACE_INFO> = unsafe {
                if list(handle, ptr::null(), &mut found) != 0 || found.is_null() {
                    return;
                }
                let all = std::slice::from_raw_parts((&raw const (*found).InterfaceInfo).cast(), (*found).dwNumberOfItems as usize).to_vec();
                free(found.cast());
                all
            };
            for a in adapters {
                let key = key(&a.InterfaceGuid);
                if a.isState != wlan_interface_state_connected {
                    self.set.remove(&key);
                } else if self.set.insert(key) {
                    let on = 1i32;
                    // SAFETY: a BOOL, as this setting takes.
                    let r = unsafe { set(handle, &a.InterfaceGuid, wlan_intf_opcode_media_streaming_mode, 4, (&raw const on).cast(), ptr::null()) };
                    if r != 0 {
                        eprintln!("this Wi-Fi adapter has no streaming mode: {}", std::io::Error::from_raw_os_error(r as i32));
                    }
                }
            }
        }
    }

    impl Drop for Streaming {
        fn drop(&mut self) {
            if let Some((handle, close, ..)) = self.api {
                // SAFETY: nothing uses the handle after this.
                unsafe { close(handle, ptr::null()) };
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn windows_takes_the_request() {
        let mut a = Awake::new();
        assert_ne!(a.request, INVALID_HANDLE_VALUE);
        a.renew();
    }
}

#[cfg(test)]
#[test]
fn a_receiver_gets_time_to_come_back() {
    let now = Instant::now();
    assert!(!wanted(None, now));
    assert!(wanted(Some(now), now) && wanted(Some(now), now + LINGER / 2));
    assert!(!wanted(Some(now), now + LINGER));
}
