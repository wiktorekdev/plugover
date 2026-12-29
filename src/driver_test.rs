//! The whole way of a device on Windows, through the real usbip-win2 driver: a made-up USB device
//! behind a stand-in for usbipd-win, lent by a relay and plugged in by a host, both real, and used
//! through Windows' own HID driver. It needs the driver installed and administrator rights, so
//! `cargo test` skips it; .github/workflows/driver.yml runs it.

use crate::{
    relay::Relay,
    state::{self, PairedHost, PairedRelay, RelayState},
    usbip::{self, ExportedDevice},
    usbipd, vhci,
};
use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// pid.codes' ids for tests.
const VID: u16 = 0x1209;
const PID: u16 = 0x0001;
const BUSID: &str = "1-2";
const REPORT: usize = 16;

/// A vendor-defined collection with one input and one output report of `REPORT` bytes, which
/// Windows leaves to whoever opens it.
const REPORT_DESCRIPTOR: [u8; 25] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, REPORT as u8, 0x09, 0x01, 0x81, 0x02, 0x09, 0x01, 0x91, 0x02, 0xc0,
];

fn descriptor(kind: u8, index: u8) -> Option<Vec<u8>> {
    let text = |s: &str| {
        let mut d = vec![2 + 2 * s.len() as u8, 3];
        d.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        d
    };
    let hid = [9, 0x21, 0x11, 0x01, 0, 1, 0x22, REPORT_DESCRIPTOR.len() as u8, 0];
    Some(match (kind, index) {
        (1, _) => vec![18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x09, 0x12, 0x01, 0x00, 0x00, 0x01, 1, 2, 0, 1],
        (2, _) => {
            let mut d = vec![9, 2, 41, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 3, 0, 0, 0];
            d.extend(hid);
            d.extend([7, 5, 0x81, 3, 64, 0, 1, 7, 5, 0x02, 3, 64, 0, 1]);
            d
        }
        (3, 0) => vec![4, 3, 0x09, 0x04],
        (3, 1) => text("Plugover"),
        (3, 2) => text("Test device"),
        (0x21, _) => hid.to_vec(),
        (0x22, _) => REPORT_DESCRIPTOR.to_vec(),
        _ => return None,
    })
}

/// Serves the made-up device over USB/IP, as usbipd-win would: whatever is written to it comes
/// back as its next input report.
fn serve(mut s: TcpStream) -> std::io::Result<()> {
    s.set_nodelay(true)?;
    let busid = usbip::read_import_request(&mut s)?;
    let dev = ExportedDevice {
        path: "test".into(), busid, busnum: 1, devnum: 2, speed: 2, vid: VID, pid: PID, bcd_device: 0x0100,
        class: 0, subclass: 0, protocol: 0, config_value: 1, num_configs: 1, num_interfaces: 1,
    };
    usbip::write_import_reply(&mut s, Some(&dev))?;
    let (mut waiting, mut echoes) = (VecDeque::<u32>::new(), VecDeque::<Vec<u8>>::new());
    loop {
        let mut h = [0u8; 48];
        s.read_exact(&mut h)?;
        let word = |i: usize| u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().unwrap());
        let (command, seq, to_host, endpoint, length) = (word(0), word(1), word(3) == 1, word(4), word(6) as usize);
        let answer = |s: &mut TcpStream, command: u32, seq: u32, status: i32, length: usize, data: &[u8]| {
            let mut m = Vec::new();
            for v in [command, seq, 0, 0, 0, status as u32, length as u32, 0, 0, 0, 0, 0] {
                m.extend(v.to_be_bytes());
            }
            m.extend(data);
            s.write_all(&m)
        };
        if command == 2 {
            // Unlink: -ECONNRESET when it was still waiting.
            let target = word(5);
            let was = waiting.len();
            waiting.retain(|w| *w != target);
            answer(&mut s, 4, seq, if waiting.len() < was { -104 } else { 0 }, 0, &[])?;
            continue;
        }
        let mut data = vec![0; if to_host { 0 } else { length }];
        s.read_exact(&mut data)?;
        match endpoint {
            0 => {
                let setup = &h[40..48];
                let wanted = usize::from(u16::from_le_bytes([setup[6], setup[7]]));
                match (to_host, setup[1]) {
                    (true, 6) => match descriptor(setup[3], setup[2]) {
                        Some(mut d) => {
                            d.truncate(wanted);
                            answer(&mut s, 3, seq, 0, d.len(), &d)?;
                        }
                        // -EPIPE: a stall.
                        None => answer(&mut s, 3, seq, -32, 0, &[])?,
                    },
                    (true, _) => answer(&mut s, 3, seq, 0, wanted.min(2), &[0, 0][..wanted.min(2)])?,
                    (false, _) => answer(&mut s, 3, seq, 0, length, &[])?,
                }
            }
            _ if to_host => waiting.push_back(seq),
            _ => {
                answer(&mut s, 3, seq, 0, length, &[])?;
                echoes.push_back(data);
            }
        }
        while !waiting.is_empty() && !echoes.is_empty() {
            let (seq, data) = (waiting.pop_front().unwrap(), echoes.pop_front().unwrap());
            answer(&mut s, 3, seq, 0, data.len(), &data)?;
        }
    }
}

fn powershell(script: &str) -> String {
    let out = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The HID device Windows made of it, once it works.
fn hid_instance() -> Option<String> {
    let id = powershell(&format!("(Get-PnpDevice -PresentOnly -Status OK -ErrorAction SilentlyContinue | Where-Object InstanceId -like 'HID\\VID_{VID:04X}&PID_{PID:04X}*').InstanceId"));
    (!id.is_empty()).then_some(id)
}

fn within<T>(limit: Duration, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            println!("{what}: {:.1} s", start.elapsed().as_secs_f32());
            return v;
        }
        if start.elapsed() > limit {
            println!("{}", powershell(&format!("Get-PnpDevice | Where-Object InstanceId -like '*VID_{VID:04X}*' | Format-List InstanceId,Status,Problem,ProblemDescription")));
            panic!("{what}: not within {limit:?}");
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs the usbip-win2 driver and administrator rights"]
fn a_device_works_through_the_real_driver() {
    let root = std::env::temp_dir().join(format!("plugover-driver-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    // `usbipd state` says the device is there and already shared, so nothing gets bound.
    let state_file = root.join("state.json");
    fs::write(&state_file, format!(r#"{{"Devices":[{{"BusId":"{BUSID}","ClientIPAddress":null,"Description":"Test device","InstanceId":"USB\\VID_{VID:04X}&PID_{PID:04X}\\1","PersistedGuid":"x"}}]}}"#)).unwrap();
    let stand_in = root.join("usbipd.cmd");
    fs::write(&stand_in, format!("@type \"{}\"\r\n", state_file.display())).unwrap();
    // SAFETY: this test runs alone, and no other thread runs yet.
    unsafe { std::env::set_var("PLUGOVER_USBIPD", &stand_in) };
    let served = Arc::new(Mutex::new(0));
    let (usbipd, count) = (TcpListener::bind(("127.0.0.1", usbipd::PORT)).unwrap(), served.clone());
    thread::spawn(move || {
        for s in usbipd.incoming().flatten() {
            *count.lock().unwrap() += 1;
            thread::spawn(move || serve(s));
        }
    });

    let host = PairedHost { id: hex::encode([1u8; 8]), name: "desktop".into(), key: hex::encode([9u8; 32]) };
    state::save(&root.join("relay.toml"), &RelayState { id: "r1".into(), hosts: vec![host.clone()], ..Default::default() }).unwrap();
    let relay = Arc::new(Relay::open(root.join("sys"), root.join("relay.toml")).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let paired = PairedRelay {
        id: "r1".into(), name: "relay".into(), address: listener.local_addr().unwrap().to_string(), named: None, host_id: host.id, key: host.key,
    };
    thread::spawn(move || relay.accept(listener));

    for round in 1..=3 {
        println!("--- round {round}");
        let start = Instant::now();
        let a = vhci::attach(&root, &paired, BUSID, Some(VID)).unwrap();
        println!("attached to port {} in {:.1} s", a.port, start.elapsed().as_secs_f32());
        let id = within(Duration::from_secs(40), "Windows uses it", hid_instance);
        let path = format!(r"\\?\{}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}", id.replace('\\', "#"));
        let mut device = fs::File::options().read(true).write(true).open(&path).unwrap();
        let mut times = Vec::new();
        for n in 0..200u8 {
            // A report id of 0 goes in front.
            let mut out = [n; REPORT + 1];
            out[0] = 0;
            let sent = Instant::now();
            device.write_all(&out).unwrap();
            let mut back = [0u8; REPORT + 1];
            assert_eq!(device.read(&mut back).unwrap(), REPORT + 1);
            times.push(sent.elapsed());
            assert_eq!(back, out, "what went out comes back");
        }
        times.sort();
        println!("there and back: median {:?}, worst {:?}", times[times.len() / 2], times[times.len() - 1]);
        drop(device);
        assert!(vhci::alive(&root, &a));
        vhci::detach(&root, &a).unwrap();
        within(Duration::from_secs(20), "Windows lets go of it", || hid_instance().is_none().then_some(()));
        within(Duration::from_secs(10), "the connection ends", || (!vhci::alive(&root, &a)).then_some(()));
    }
    assert_eq!(*served.lock().unwrap(), 3);
    let _ = fs::remove_dir_all(root);
}
