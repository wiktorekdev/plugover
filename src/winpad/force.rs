//! DirectInput requires an exclusive acquisition and a top-level window of our own.
//! Use only the selected collection. Even two identical wheels have different paths.

use anyhow::{Context, Result, bail};
use std::{ffi::c_void, ptr, thread, time::Duration};
use windows::{
    Win32::{Devices::HumanInterfaceDevice::*, Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    core::{BOOL, GUID, Interface, w},
};

unsafe extern "system" fn collect(device: *mut DIDEVICEINSTANCEW, ctx: *mut c_void) -> BOOL {
    // SAFETY: EnumDevices calls synchronously with a device and our list.
    unsafe { (*ctx.cast::<Vec<GUID>>()).push((*device).guidInstance) };
    BOOL(1)
}

unsafe extern "system" fn actuator(obj: *mut DIDEVICEOBJECTINSTANCEW, ctx: *mut c_void) -> BOOL {
    // SAFETY: EnumObjects calls synchronously with an axis and our output.
    unsafe {
        if (*obj).dwFlags & DIDOI_FFACTUATOR != 0 {
            *ctx.cast::<Option<u32>>() = Some((*obj).dwType);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn find(path: &str) -> Result<(IDirectInputDevice8W, u32, GUID)> {
    let mut raw = ptr::null_mut();
    let mut ids = Vec::<GUID>::new();
    // SAFETY: the IID determines the returned owned interface. The list lives through enumeration.
    unsafe {
        let module = GetModuleHandleW(None)?;
        DirectInput8Create(module.into(), DIRECTINPUT_VERSION, &IDirectInput8W::IID, &mut raw, None)?;
        let di = IDirectInput8W::from_raw(raw);
        di.EnumDevices(
            DI8DEVCLASS_GAMECTRL,
            Some(collect),
            (&raw mut ids).cast(),
            DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK,
        )?;
        for id in ids {
            let mut device = None;
            if di.CreateDevice(&id, &mut device, None).is_err() {
                continue;
            }
            let Some(d) = device else { continue };
            let mut p = DIPROPGUIDANDPATH::default();
            p.diph.dwSize = size_of_val(&p) as u32;
            p.diph.dwHeaderSize = size_of::<DIPROPHEADER>() as u32;
            // DirectInput properties are small integer IDs cast to REFGUID (MAKEDIPROP).
            if d.GetProperty(12usize as *const GUID, &mut p.diph).is_err() {
                continue;
            }
            let name = String::from_utf16_lossy(p.wszPath.split(|&c| c == 0).next().unwrap_or_default());
            if !name.eq_ignore_ascii_case(path) {
                continue;
            }
            let mut axis = None::<u32>;
            d.EnumObjects(Some(actuator), (&raw mut axis).cast(), DIDFT_AXIS)?;
            let Some(axis) = axis else { continue };
            for kind in [GUID_ConstantForce, GUID_Sine] {
                let mut info = DIEFFECTINFOW {
                    dwSize: size_of::<DIEFFECTINFOW>() as u32,
                    ..Default::default()
                };
                if d.GetEffectInfo(&mut info, &kind).is_ok() {
                    return Ok((d, axis, kind));
                }
            }
        }
    }
    bail!("This device has no supported feedback effect. Check its driver on the receiver")
}

pub fn feedback(path: &str) -> Option<&'static str> {
    let (_, _, kind) = find(path).ok()?;
    Some(if kind == GUID_ConstantForce { "constant" } else { "rumble" })
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the creating thread owns this hidden window and the device has been released.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub fn pulse(path: &str, level: u8) -> Result<()> {
    // SAFETY: built-in class, no parent, menu or extra creation data.
    let window = Window(unsafe { CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None)? });
    let (d, mut axis, kind) = find(path)?;
    let mut object = DIOBJECTDATAFORMAT {
        dwType: axis,
        ..Default::default()
    };
    let mut format = DIDATAFORMAT {
        dwSize: size_of::<DIDATAFORMAT>() as u32,
        dwObjSize: size_of_val(&object) as u32,
        dwFlags: DIDF_ABSAXIS,
        dwDataSize: 4,
        dwNumObjs: 1,
        rgodf: &mut object,
    };
    // SAFETY: the data format describes a single axis returned by this device. The
    // window outlives d. DirectInput copies the parameters on creation.
    unsafe {
        d.SetDataFormat(&mut format)?;
        d.SetCooperativeLevel(window.0, DISCL_BACKGROUND | DISCL_EXCLUSIVE)?;
        d.Acquire().context("Close other programs using the controller and try again")?;
        let result = (|| -> Result<()> {
            let mut direction = 10_000i32;
            let mut constant = DICONSTANTFORCE {
                lMagnitude: i32::from(level) * 100,
            };
            let mut wave = DIPERIODIC {
                dwMagnitude: u32::from(level) * 100,
                dwPeriod: 20_000,
                ..Default::default()
            };
            // Use the effect's own strength. Leave global gain and autocenter alone.
            let (params, size) = if kind == GUID_ConstantForce {
                ((&raw mut constant).cast(), size_of_val(&constant))
            } else {
                ((&raw mut wave).cast(), size_of_val(&wave))
            };
            let mut spec = DIEFFECT {
                dwSize: size_of::<DIEFFECT>() as u32,
                dwFlags: DIEFF_OBJECTIDS | DIEFF_CARTESIAN,
                dwDuration: 180_000,
                dwGain: 10_000,
                dwTriggerButton: DIEB_NOTRIGGER,
                cAxes: 1,
                rgdwAxes: &mut axis,
                rglDirection: &mut direction,
                cbTypeSpecificParams: size as u32,
                lpvTypeSpecificParams: params,
                ..Default::default()
            };
            let mut effect = None;
            d.CreateEffect(&kind, &mut spec, &mut effect, None)?;
            let effect = effect.context("The driver did not create the feedback effect")?;
            let start = effect.Start(1, 0);
            if start.is_ok() {
                thread::sleep(Duration::from_millis(180));
            }
            let stop = effect.Stop();
            let unload = effect.Unload();
            start?;
            stop?;
            unload?;
            Ok(())
        })();
        let released = d.Unacquire();
        result?;
        released?;
    }
    Ok(())
}
