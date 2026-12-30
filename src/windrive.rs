//! A disk's PnP name tells us where it is plugged in. Its disk number tells us which
//! volumes use it, even those mounted in folders or without any mount point.

use crate::winhid::{instances, lineage, node, path, strings, wide};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::CM_GETIDLIST_FILTER_CLASS,
    Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumePathNamesForVolumeNameW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, QueryDosDeviceW,
    },
    System::{
        IO::DeviceIoControl,
        Ioctl::{
            DISK_EXTENT, FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
            VOLUME_DISK_EXTENTS,
        },
        ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW},
        Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
    },
};

const DISKS: &str = "{4d36e967-e325-11ce-bfc1-08002be10318}";

fn query(f: &File, code: u32, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    // SAFETY: synchronous handle, output buffer of the stated size, no input.
    if unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            code,
            ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut n,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(n as usize)
}

/// None for optical drives, and for a device whose disk Windows has not set up.
fn disks(usb: &str) -> Result<Vec<u32>> {
    let mut disks = Vec::new();
    for id in instances(DISKS, CM_GETIDLIST_FILTER_CLASS).context("could not list disks")? {
        let Some(n) = node(&id) else { continue };
        if !lineage(n).iter().any(|(_, name)| name.eq_ignore_ascii_case(usb)) {
            continue;
        }
        // Still being set up, so nothing on it is open yet.
        let Some(name) = path(&id, &GUID_DEVINTERFACE_DISK) else { continue };
        let f = File::options().access_mode(0).open(name)?;
        let mut buf = [0; size_of::<STORAGE_DEVICE_NUMBER>()];
        ensure!(query(&f, IOCTL_STORAGE_GET_DEVICE_NUMBER, &mut buf)? == buf.len(), "no disk number");
        disks.push(u32::from_le_bytes(buf[4..8].try_into().unwrap()));
    }
    Ok(disks)
}

fn volumes() -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    let mut buf = [0u16; 128];
    // SAFETY: both calls take the size in characters. Close the search even on failure.
    unsafe {
        let search = FindFirstVolumeW(buf.as_mut_ptr(), buf.len() as u32);
        if search == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        loop {
            names.push(String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())]));
            if FindNextVolumeW(search, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                let err = io::Error::last_os_error();
                FindVolumeClose(search);
                return if err.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                    Ok(names)
                } else {
                    Err(err)
                };
            }
        }
    }
}

fn system() -> Result<Vec<String>> {
    let mut paths = vec![std::env::var("SystemRoot")?];
    unsafe extern "system" fn page(ctx: *mut std::ffi::c_void, _: *mut ENUM_PAGE_FILE_INFORMATION, name: *const u16) -> i32 {
        // SAFETY: the synchronous callback receives our vector and a terminated file name.
        unsafe {
            let mut n = 0;
            while *name.add(n) != 0 {
                n += 1;
            }
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(name, n));
            (*ctx.cast::<Vec<String>>()).push(name.trim_start_matches(r"\??\").to_owned());
        }
        1
    }
    let mut buf = [0u16; 512];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: paths lives through enumeration. The registry buffer size is in bytes.
    unsafe {
        ensure!(K32EnumPageFilesW(Some(page), (&raw mut paths).cast()) != 0, "could not check page files");
        let r = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(r"SYSTEM\Setup").as_ptr(),
            wide("SystemPartition").as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        );
        ensure!(r == 0, "could not check the Windows boot partition");
    }
    paths.extend(strings(&buf));
    Ok(paths.into_iter().map(|p| p.to_uppercase()).collect())
}

pub struct Volume {
    name: String,
    pub mounts: Vec<String>,
    pub system: bool,
}

impl Volume {
    fn open(&self) -> Result<File> {
        Ok(File::options().read(true).write(true).open(self.name.trim_end_matches('\\'))?)
    }
}

pub fn inspect(usb: &str) -> Result<Vec<Volume>> {
    let disks = disks(usb)?;
    if disks.is_empty() {
        return Ok(Vec::new());
    }
    let system = system()?;
    let mut found = Vec::new();
    for name in volumes()? {
        let raw = name.trim_end_matches('\\');
        let f = match File::options().access_mode(0).open(raw) {
            Ok(f) => f,
            // Unplugged since the list was made.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let mut buf = [0u8; 8192];
        let n = match query(&f, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &mut buf) {
            Ok(n) => n,
            // Optical drives and empty card readers have no disk extents.
            Err(e) if matches!(e.raw_os_error(), Some(1 | 21 | 50)) => continue,
            Err(e) => return Err(e.into()),
        };
        let count = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        let off = std::mem::offset_of!(VOLUME_DISK_EXTENTS, Extents);
        ensure!(n >= off && count <= (n - off) / size_of::<DISK_EXTENT>(), "incomplete list of disks");
        let mut extents = buf[off..n]
            .as_chunks::<{ size_of::<DISK_EXTENT>() }>().0.iter()
            .take(count)
            .map(|b| u32::from_le_bytes(b[..4].try_into().unwrap()));
        if !extents.any(|d| disks.contains(&d)) {
            continue;
        }
        let mut paths = vec![0u16; 32768];
        let mut len = 0;
        // SAFETY: terminated volume name and output buffer in characters.
        if unsafe { GetVolumePathNamesForVolumeNameW(wide(&name).as_ptr(), paths.as_mut_ptr(), paths.len() as u32, &mut len) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let mut mounts = strings(&paths[..len as usize]);
        if mounts.is_empty() {
            mounts.push(name.clone());
        }
        let mut device = [0u16; 512];
        // SAFETY: QueryDosDevice takes the volume GUID without the namespace prefix or slash.
        let len = unsafe { QueryDosDeviceW(wide(raw.trim_start_matches(r"\\?\")).as_ptr(), device.as_mut_ptr(), device.len() as u32) };
        ensure!(len != 0, "could not identify the volume");
        let device = strings(&device)[0].to_uppercase();
        let essential = system
            .iter()
            .any(|s| s == &device || s.starts_with(&format!(r"{device}\")) || mounts.iter().any(|p| s.starts_with(&p.to_uppercase())));
        found.push(Volume {
            name,
            mounts,
            system: essential,
        });
    }
    Ok(found)
}

/// Makes sure nothing on the drive is open, and writes out what is not saved yet. All volumes are
/// locked before any is dismounted. The locks end here: Windows does not let go of a drive while
/// anyone, this program included, has a volume of it open. Until usbipd takes the drive, the next
/// use of a volume mounts it again.
pub fn prepare(volumes: &[Volume]) -> Result<()> {
    let mut locks = Vec::new();
    for v in volumes {
        let where_ = v.mounts.join(", ");
        ensure!(!v.system, "Windows runs from {where_}. Choose another drive");
        let f = v.open().with_context(|| format!("cannot open {where_}. Check the drive on the sender"))?;
        query(&f, FSCTL_LOCK_VOLUME, &mut []).with_context(|| format!("close files and windows using {where_} on the sender and try again"))?;
        f.sync_all()
            .with_context(|| format!("could not save changes on {where_}. Check the drive on the sender"))?;
        locks.push(f);
    }
    for f in &locks {
        query(f, FSCTL_DISMOUNT_VOLUME, &mut []).context("could not dismount the drive. Check it on the sender and try again")?;
    }
    Ok(())
}
