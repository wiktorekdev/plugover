//! Windows discovers both classic and LE devices as association endpoints.
//! Pairing needs consent on the sender's desktop, even with custom pairing.

use super::{NO_ADAPTER, Nearby, WINDOWS_NO_SERVICE};
use ::windows::{
    Devices::{
        Bluetooth::{BluetoothCacheMode, BluetoothDevice, BluetoothLEDevice, GenericAttributeProfile::GattCommunicationStatus},
        Enumeration::*,
    },
    Foundation::{IPropertyValue, TypedEventHandler},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Interface},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    ptr,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Devices::Bluetooth::*,
    Foundation::{ERROR_NO_MORE_ITEMS, WAIT_OBJECT_0},
    System::{
        Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
        IO::DeviceIoControl,
        RemoteDesktop::*,
        Threading::*,
    },
};

struct Runtime;
impl Runtime {
    fn start() -> Result<Self> {
        // SAFETY: this worker owns a matching uninitialization through Runtime.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: constructed on this thread after successful initialization.
        unsafe { RoUninitialize() };
    }
}

fn radio() -> Result<OwnedHandle> {
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let mut radio = ptr::null_mut();
    // SAFETY: valid search parameters, both returned handles are closed once.
    unsafe {
        let find = BluetoothFindFirstRadio(&params, &mut radio);
        if find.is_null() {
            let code = io::Error::last_os_error().raw_os_error();
            anyhow::bail!(if code == Some(ERROR_NO_MORE_ITEMS as i32) {
                NO_ADAPTER
            } else {
                WINDOWS_NO_SERVICE
            });
        }
        BluetoothFindRadioClose(find);
        Ok(OwnedHandle::from_raw_handle(radio))
    }
}

pub fn adapter(_: &Path) -> bool {
    radio().is_ok()
}

const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const MAJOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const APPEARANCE: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";
const SIGNAL: &str = "System.Devices.Aep.SignalStrength";
const CHARGE: &str = "System.Devices.BatteryLife";

struct Found {
    info: DeviceInformation,
    nearby: Nearby,
    le: bool,
    battery: Option<u8>,
}

fn read(info: DeviceInformation, le: bool) -> Option<Found> {
    let props = info.Properties().ok()?;
    let prop = |name: &str| props.Lookup(&HSTRING::from(name)).ok()?.cast::<IPropertyValue>().ok();
    let number = |name| {
        let p = prop(name)?;
        p.GetUInt16().ok().or_else(|| p.GetUInt32().ok()?.try_into().ok())
    };
    let address = super::address(&prop(ADDRESS)?.GetString().ok()?.to_string()).ok()?;
    if number(MAJOR) != Some(5) && number(APPEARANCE).map(|a| a >> 6) != Some(15) {
        return None;
    }
    let nearby = Nearby {
        name: info.Name().ok()?.to_string(),
        address,
        paired: info.Pairing().ok()?.IsPaired().ok()?,
        connected: prop(CONNECTED).and_then(|p| p.GetBoolean().ok()).unwrap_or(false),
        icon: String::new(),
        reconnect: None,
        rssi: prop(SIGNAL).and_then(|p| p.GetInt32().ok()?.try_into().ok()),
    };
    let battery = prop(CHARGE).and_then(|p| p.GetUInt8().ok()).filter(|b| *b <= 100);
    Some(Found { info, nearby, le, battery })
}

fn devices(seconds: u64) -> Result<Vec<Found>> {
    radio()?;
    let properties: windows_collections::IIterable<HSTRING> = [ADDRESS, CONNECTED, MAJOR, APPEARANCE, SIGNAL, CHARGE].map(HSTRING::from).to_vec().into();
    let mut found = BTreeMap::new();
    let kind = DeviceInformationKind::AssociationEndpoint;
    let mut watchers = Vec::new();
    let incoming = Arc::new(Mutex::new(Vec::new()));
    for le in [false, true] {
        let query = |paired| {
            if le {
                BluetoothLEDevice::GetDeviceSelectorFromPairingState(paired)
            } else {
                BluetoothDevice::GetDeviceSelectorFromPairingState(paired)
            }
        };
        let paired = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&query(true)?, &properties, kind)?
            .join()
            .context(WINDOWS_NO_SERVICE)?;
        for info in paired {
            if let Some(item) = read(info, le) {
                found.insert(item.nearby.address.clone(), item);
            }
        }
        if seconds == 0 {
            continue;
        }
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&query(false)?, &properties, kind)?;
        let queue = incoming.clone();
        let token = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, item| {
            if let Some(item) = item.as_ref() {
                queue.lock().unwrap().push((item.clone(), le));
            }
            Ok(())
        }))?;
        watcher.Start()?;
        watchers.push((watcher, token));
    }
    if seconds != 0 {
        thread::sleep(Duration::from_secs(seconds));
    }
    for (watcher, token) in watchers {
        watcher.Stop()?;
        watcher.RemoveAdded(token)?;
    }
    for (info, le) in incoming.lock().unwrap().drain(..) {
        if let Some(item) = read(info, le) {
            found.entry(item.nearby.address.clone()).or_insert(item);
        }
    }
    Ok(found.into_values().collect())
}

pub fn scan(seconds: u64) -> Result<Vec<Nearby>> {
    let _runtime = Runtime::start()?;
    Ok(devices(seconds)?.into_iter().map(|d| d.nearby).collect())
}
pub fn known() -> Result<Vec<Nearby>> {
    scan(0)
}

pub fn batteries() -> Result<HashMap<String, u8>> {
    let _runtime = Runtime::start()?;
    Ok(devices(0)?
        .into_iter()
        .filter_map(|d| Some((d.nearby.address.replace(':', "").to_ascii_lowercase(), d.battery?)))
        .collect())
}

fn paired(address: &str) -> Result<Found> {
    devices(0)?
        .into_iter()
        .find(|d| d.nearby.address == address && d.nearby.paired)
        .context("Pair this input device with the sender first")
}

fn number(address: &str) -> Result<u64> {
    Ok(u64::from_str_radix(&super::address(address)?.replace(':', ""), 16)?)
}

fn connect(device: &Found) -> Result<()> {
    if device.nearby.connected {
        return Ok(());
    }
    let address = number(&device.nearby.address)?;
    if device.le {
        let d = BluetoothLEDevice::FromIdAsync(&device.info.Id()?)?.join()?;
        let services = d.GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
        ensure!(services.Status()? == GattCommunicationStatus::Success, "Wake the device and try again");
    } else {
        let radio = radio()?;
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        info.Address.Anonymous.ullLong = address;
        let hid = windows_sys::core::GUID::from_u128(0x00001124_0000_1000_8000_00805f9b34fb);
        // SAFETY: initialized address, radio stays open. Enable only the HID service of an existing bond.
        unsafe {
            ensure!(
                BluetoothGetDeviceInfo(radio.as_raw_handle(), &mut info) == 0 && info.fAuthenticated != 0,
                "Pair the device with the sender first"
            );
            BluetoothSetServiceState(radio.as_raw_handle(), &info, &hid, BLUETOOTH_SERVICE_ENABLE);
        }
    }
    for _ in 0..15 {
        thread::sleep(Duration::from_millis(300));
        if paired(&device.nearby.address)?.nearby.connected {
            return Ok(());
        }
    }
    anyhow::bail!("Windows could not connect. Wake the device or connect it in Bluetooth settings on the sender")
}

pub fn reconnect(path: &Path, targets: &[String]) {
    let Ok(_runtime) = Runtime::start() else { return };
    let Ok(known) = devices(0) else { return };
    for d in known {
        let addr = &d.nearby.address;
        if d.nearby.paired
            && !d.nearby.connected
            && targets.contains(addr)
            && crate::state::load::<crate::state::RelayState>(path).is_ok_and(|s| s.reconnect.contains(addr))
        {
            let _ = connect(&d);
        }
    }
}

pub fn disconnect(address: &str) -> Result<()> {
    let _runtime = Runtime::start()?;
    if !paired(address)?.nearby.connected {
        return Ok(());
    }
    let radio = radio()?;
    let addr = number(address)?;
    let mut n = 0;
    // SAFETY: IOCTL_BTH_DISCONNECT_DEVICE takes one BTH_ADDR and no output.
    let result = unsafe {
        DeviceIoControl(
            radio.as_raw_handle(),
            0x41000c,
            (&raw const addr).cast(),
            8,
            ptr::null_mut(),
            0,
            &mut n,
            ptr::null_mut(),
        )
    };
    ensure!(
        result != 0,
        "Windows could not disconnect this device. Turn it off or disconnect it on the sender"
    );
    Ok(())
}

pub fn forget(address: &str) -> Result<()> {
    let _runtime = Runtime::start()?;
    let status = paired(address)?.info.Pairing()?.UnpairAsync()?.join()?.Status()?;
    ensure!(
        matches!(status, DeviceUnpairingResultStatus::Unpaired | DeviceUnpairingResultStatus::AlreadyUnpaired),
        "Remove the device in Bluetooth settings on the sender"
    );
    Ok(())
}

pub fn pair(address: &str) -> Result<()> {
    let address = super::address(address)?;
    let _runtime = Runtime::start()?;
    if let Some(d) = devices(0)?.into_iter().find(|d| d.nearby.address == address) {
        return connect(&d);
    }
    let mut session = 0;
    // SAFETY: current process and writable session number.
    ensure!(
        unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } != 0,
        "Could not find the sender's desktop"
    );
    if session == 0 {
        return ask_user(&address);
    }
    let d = devices(6)?
        .into_iter()
        .find(|d| d.nearby.address == address)
        .context("Put the input device in pairing mode and try again")?;
    let result = d.info.Pairing()?.PairAsync()?.join()?.Status()?;
    ensure!(
        matches!(result, DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired),
        "Confirm pairing on the sender or pair it in Bluetooth settings"
    );
    Ok(())
}

// WinRT always obtains desktop consent, even for ConfirmOnly. Run our own
// pairing command as the signed-in user, never show a dialog in session zero.
fn ask_user(address: &str) -> Result<()> {
    use crate::winhid::wide;
    let exe = std::env::current_exe()?;
    let path = exe.to_str().context("Cannot read the path to Plugover")?;
    let mut args = wide(&format!(r#""{path}" bluetooth pair {address}"#));
    let mut desktop = wide(r"winsta0\default");
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop.as_mut_ptr(),
        ..Default::default()
    };
    let mut made = PROCESS_INFORMATION::default();
    let mut token = ptr::null_mut();
    let mut env = ptr::null_mut();
    // SAFETY: only the validated address varies. All strings are terminated.
    // The process inherits no handles or environment from the service.
    unsafe {
        ensure!(
            WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &mut token) != 0,
            "Windows asks on the sender whether to pair. Sign in there and try again"
        );
        let user = OwnedHandle::from_raw_handle(token);
        ensure!(
            CreateEnvironmentBlock(&mut env, user.as_raw_handle(), 0) != 0,
            "Could not open the signed-in user's environment"
        );
        let ok = CreateProcessAsUserW(
            user.as_raw_handle(),
            wide(path).as_ptr(),
            args.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            env,
            ptr::null(),
            &startup,
            &mut made,
        );
        DestroyEnvironmentBlock(env);
        ensure!(ok != 0, "Open Bluetooth settings on the sender and pair the device there");
        let _thread = OwnedHandle::from_raw_handle(made.hThread);
        let process = OwnedHandle::from_raw_handle(made.hProcess);
        let mut code = 1;
        ensure!(
            WaitForSingleObject(process.as_raw_handle(), 50000) == WAIT_OBJECT_0 && GetExitCodeProcess(process.as_raw_handle(), &mut code) != 0 && code == 0,
            "Pairing did not finish. Check Bluetooth settings on the sender"
        );
    }
    Ok(())
}
