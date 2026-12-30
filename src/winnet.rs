//! The adapter a connection uses, including lower interfaces Windows reports for a bridge.

fn below(mut indices: Vec<u32>, links: &[(u32, u32)]) -> Vec<u32> {
    let mut at = 0;
    while at < indices.len() {
        for &(upper, lower) in links {
            if upper == indices[at] && lower != 0 && !indices.contains(&lower) {
                indices.push(lower);
            }
        }
        at += 1;
    }
    indices
}

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::{
        usbipd::Device,
        winhid::{instances, lineage, node, wide},
    };
    use anyhow::{Context, Result, ensure};
    use std::{net::IpAddr, ptr};
    use windows_sys::Win32::{
        Devices::DeviceAndDriverInstallation::{CM_GETIDLIST_FILTER_CLASS, CM_Open_DevNode_Key, CM_REGISTRY_SOFTWARE, CR_SUCCESS, RegDisposition_OpenExisting},
        NetworkManagement::IpHelper::{ConvertInterfaceGuidToLuid, ConvertInterfaceLuidToIndex, FreeMibTable, GetIfStackTable},
        System::{
            Com::CLSIDFromString,
            Registry::{KEY_QUERY_VALUE, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW},
        },
    };

    const NET: &str = "{4d36e972-e325-11ce-bfc1-08002be10318}";

    fn adapters() -> Result<Vec<String>> {
        instances(NET, CM_GETIDLIST_FILTER_CLASS).context("could not list network adapters on the sender")
    }

    fn on(adapter: &str, usb: &str) -> bool {
        node(adapter).is_some_and(|n| lineage(n).iter().any(|(_, id)| id.eq_ignore_ascii_case(usb)))
    }

    pub fn identify(devices: &mut [Device]) -> Result<()> {
        for a in adapters()? {
            let Some(n) = node(&a) else { continue };
            let chain = lineage(n);
            if let Some(d) = devices.iter_mut().find(|d| chain.iter().any(|(_, id)| id.eq_ignore_ascii_case(&d.instance_id))) {
                if let Some(i) = d.dev.interfaces.first_mut() {
                    i.net = true;
                } else {
                    d.dev.interfaces.push(crate::sysfs::Interface {
                        class: 0,
                        subclass: 0,
                        protocol: 0,
                        hid: None,
                        net: true,
                    });
                }
            }
        }
        Ok(())
    }

    fn index(n: u32) -> Option<u32> {
        let mut key = ptr::null_mut();
        let mut buf = [0u16; 64];
        let mut size = size_of_val(&buf) as u32;
        let (mut guid, mut luid, mut i) = (Default::default(), Default::default(), 0);
        // SAFETY: the key stays open through the read. The buffer size is in bytes and
        // RegGetValueW terminates a successful string. Each conversion fills the next input.
        unsafe {
            if CM_Open_DevNode_Key(n, KEY_QUERY_VALUE, 0, RegDisposition_OpenExisting, &mut key, CM_REGISTRY_SOFTWARE) != CR_SUCCESS {
                return None;
            }
            let r = RegGetValueW(
                key,
                ptr::null(),
                wide("NetCfgInstanceId").as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            );
            RegCloseKey(key);
            (r == 0
                && CLSIDFromString(buf.as_ptr(), &mut guid) == 0
                && ConvertInterfaceGuidToLuid(&guid, &mut luid) == 0
                && ConvertInterfaceLuidToIndex(&luid, &mut i) == 0)
                .then_some(i)
        }
    }

    fn stack() -> Option<Vec<(u32, u32)>> {
        let mut table = ptr::null_mut();
        // SAFETY: Windows allocates NumEntries rows. Copy them before freeing the table.
        unsafe {
            if GetIfStackTable(&mut table) != 0 {
                return None;
            }
            let rows = std::slice::from_raw_parts(
                (&raw const (*table).Table).cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IFSTACK_ROW>(),
                (*table).NumEntries as usize,
            );
            let links = rows.iter().map(|r| (r.HigherLayerInterfaceIndex, r.LowerLayerInterfaceIndex)).collect();
            FreeMibTable(table.cast());
            Some(links)
        }
    }

    pub fn reached(ip: IpAddr, usb: &str) -> Result<bool> {
        if ip.to_canonical().is_loopback() {
            return Ok(false);
        }
        // Losing the connection also loses the way to return the device. Refuse an
        // unidentified adapter, including one Windows is still setting up.
        let why = "cannot tell which network adapter connects these computers. Check the sender's network connection and try again";
        let local: Vec<_> = if_addrs::get_if_addrs()?
            .iter()
            .filter(|a| a.ip() == ip.to_canonical())
            .filter_map(|a| a.index)
            .collect();
        ensure!(!local.is_empty(), why);
        let used = below(local, &stack().context(why)?);
        let mut found = false;
        for a in adapters()?.iter().filter(|a| on(a, usb)) {
            found = true;
            if used.contains(&node(a).and_then(index).context(why)?) {
                return Ok(true);
            }
        }
        ensure!(found, why);
        Ok(false)
    }

    #[cfg(test)]
    pub fn check_stack() {
        assert!(
            if_addrs::get_if_addrs()
                .unwrap()
                .iter()
                .filter(|i| !i.ip().is_loopback())
                .any(|i| adapters().unwrap().iter().any(|a| reached(i.ip(), a).unwrap_or(false)))
        );
    }
}

#[test]
fn follows_both_branches_and_stops_at_cycles() {
    assert_eq!(below(vec![1], &[(2, 4), (1, 2), (1, 3), (3, 1), (3, 0), (5, 6)]), [1, 2, 3, 4]);
}
