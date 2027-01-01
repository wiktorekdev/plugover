use super::*;
#[cfg(target_os = "linux")]
use super::remember::*;
use super::serve::*;

#[test]
fn requests_need_the_token_when_one_is_set() {
    assert!(matches!(parse(r#"{"op":"status"}"#, None), Ok(Request::Status)));
    assert!(parse::<Request>(r#"{"op":"status"}"#, Some("t")).is_err());
    assert!(parse::<Request>(r#"{"op":"status","token":"x"}"#, Some("t")).is_err());
    assert!(matches!(parse(r#"{"op":"status","token":"t"}"#, Some("t")), Ok(Request::Status)));
    assert!(parse::<Request>("POST / HTTP/1.1", Some("t")).is_err());
}

#[cfg(windows)]
#[test]
fn the_plugin_pipe_answers_and_names_the_plugins_package() {
    use sha2::{Digest, Sha256};
    use std::io::BufRead;
    let name: Vec<u8> = "punktfunk.plugin.plugover".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let hash = Sha256::digest(&name);
    let rids: Vec<String> = hash[..28].as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c).to_string()).collect();
    assert_eq!(pipe::PLUGIN_PACKAGE, format!("S-1-15-2-{}", rids.join("-")));

    let name = r"\\.\pipe\plugover-test";
    thread::spawn(move || {
        pipe::serve(name, |conn| {
            let mut line = String::new();
            BufReader::new(conn.try_clone()?).read_line(&mut line)?;
            (&conn).write_all(line.to_uppercase().as_bytes())
        })
    });
    for _ in 0..2 {
        let mut conn = loop {
            match fs::OpenOptions::new().read(true).write(true).open(name) {
                Ok(c) => break c,
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        };
        conn.write_all(b"hi\n").unwrap();
        let mut back = String::new();
        BufReader::new(conn).read_line(&mut back).unwrap();
        assert_eq!(back, "HI\n");
    }
}

#[test]
fn a_stream_runs_while_any_source_holds_a_lease() {
    // What the punktfunk plugin of 0.6 sends: no source, so it is punktfunk's lease.
    let Ok(Request::Session { active: true, source, ttl: None, port: None }) = parse::<Request>(r#"{"op":"session","active":true}"#, None) else { panic!() };
    assert_eq!(source, "punktfunk");

    let root = std::env::temp_dir().join(format!("plugover-hostd-leases-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let on = || d.session.load(Ordering::SeqCst);
    let session = |source: &str, active: bool| d.handle(Request::Session { active, source: source.into(), ttl: None, port: None }).unwrap();

    session("punktfunk", true);
    session("cli", true);
    assert_eq!(d.status().sessions, ["cli", "punktfunk"]);
    session("punktfunk", false);
    assert!(on(), "the CLI still says a stream runs");
    session("cli", false);
    assert!(!on() && d.status().sessions.is_empty());

    // Turned off mid-stream, a source's stream ends and later ones do nothing, until it is back on.
    // Devices that follow streams go back, though nothing reports streams any more.
    {
        let mut cfg = d.cfg.lock().unwrap();
        cfg.sources.clear();
        cfg.auto.push(rule("046d:c24f", state::Mode::Auto));
        d.heard.lock().unwrap().clear();
    }
    d.live.lock().unwrap().insert("r".into(), Snapshot {
        free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(),
        devices: vec![device("1-1", "046d:c24f")], version: proto::VERSION.into(),
    });
    let stays = || d.stays(&("r".into(), "1-1".into()), d.watching());
    d.set_ignored("parsec", true).unwrap();
    assert!(stays(), "an app that never streamed here changes nothing");
    d.set_ignored("parsec", false).unwrap();
    session("steam", true);
    d.set_ignored("steam", true).unwrap();
    assert!(!on() && !stays());
    session("steam", true);
    assert!(!on() && !d.heard_recently("steam"));
    assert!(state::load::<HostConfig>(&root.join("host.toml")).unwrap().ignored == ["steam"]);
    d.set_ignored("steam", false).unwrap();
    session("steam", true);
    assert!(on());
    session("steam", false);

    // A lease that is not renewed ends the stream by itself.
    d.set_session("sunshine", true, Some(Duration::from_millis(50)));
    assert!(on());
    thread::sleep(Duration::from_millis(80));
    d.reconcile();
    assert!(!on(), "the lease ran out");

    assert!(d.handle(Request::Session { active: true, source: String::new(), ttl: None, port: None }).is_err());
    assert!(d.handle(Request::Session { active: true, source: "x".into(), ttl: Some(u64::MAX), port: None }).is_err());
    let _ = fs::remove_dir_all(root);
}

fn device(busid: &str, id: &str) -> proto::DeviceInfo {
    proto::DeviceInfo {
        busid: busid.into(),
        id: id.into(),
        identity: catalog::Identity {
            title: "wheel".into(),
            name: "wheel".into(),
            maker: String::new(),
            kind: catalog::Kind::Wheel,
            source: catalog::Source::Unknown,
            blocked: None,
        },
        lent_to: None,
        reserved: false,
        recalled: false,
        serial: None,
        risk: None,
        battery: None,
    }
}

fn rule(device: &str, mode: state::Mode) -> AutoRule {
    AutoRule { relay: "r".into(), device: device.into(), title: None, port: None, serial: None, mode }
}

#[test]
fn device_names_follow_a_serial_or_stay_with_the_port() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-naming-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let open = || Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let daemon = open();
    let model = "046d:c24f";
    let paired = |id: &str| PairedRelay {
        id: id.into(), name: id.into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8),
        key: "00".repeat(32),
    };
    {
        let mut cfg = daemon.cfg.lock().unwrap();
        cfg.relay = vec![paired("r"), paired("other")];
        cfg.auto.push(AutoRule { port: Some("1-2".into()), ..rule(model, state::Mode::Session) });
    }
    daemon.handle(Request::Label { device: model.into(), name: Some("Wheel model".into()), kind: Some(catalog::Kind::Other) }).unwrap();

    let serial_pad = |busid: &str| proto::DeviceInfo { serial: Some("ABCD".into()), ..device(busid, model) };
    let snapshot = |relay: &str, devices: Vec<_>| Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![],
        bluetooth: false, relay_id: relay.into(), relay: relay.into(), devices, version: proto::VERSION.into(),
    };
    let show = |relay, devices| daemon.live.lock().unwrap().insert(relay, devices);
    show("r".into(), snapshot("r", vec![serial_pad("1-1"), device("1-2", model)]));
    show("other".into(), snapshot("other", vec![serial_pad("1-1"), device("1-2", model)]));
    let request = |busid: &str, serial: Option<&str>, name: Option<&str>| Request::DeviceName {
        relay: "r".into(), device: model.into(), busid: busid.into(), serial: serial.map(str::to_string), name: name.map(str::to_string),
    };
    let titles = || daemon.status().relays.into_iter().map(|relay| {
        relay.devices.into_iter().map(|d| d.info.identity.title).collect::<Vec<_>>()
    }).collect::<Vec<_>>();

    assert!(daemon.handle(request("1-1", None, Some("Stale selection"))).is_err());
    daemon.handle(request("1-1", Some("ABCD"), Some(" Driver "))).unwrap();
    daemon.handle(request("1-2", None, Some("Passenger"))).unwrap();
    assert_eq!(titles(), [vec!["Driver", "Passenger"], vec!["Wheel model", "Wheel model"]]);

    show("r".into(), snapshot("r", vec![device("1-1", model), serial_pad("1-3"), device("1-2", "045e:028e")]));
    assert_eq!(titles()[0], ["Wheel model", "Driver", "wheel"]);
    assert_eq!(daemon.status().relays[0].devices[1].info.identity.kind, catalog::Kind::Other);

    let restarted = open();
    let missing = &restarted.status().relays[0].missing[0];
    assert_eq!(missing.title, "Passenger");
    assert!(missing.named.is_some());
    restarted.handle(request("1-2", None, None)).unwrap();
    assert_eq!(restarted.status().relays[0].missing[0].title, "Wheel model");
    assert_eq!(restarted.cfg.lock().unwrap().device_name.len(), 1);
    restarted.handle(request("1-3", Some("ABCD"), None)).unwrap();
    assert!(restarted.cfg.lock().unwrap().device_name.is_empty());
    assert_eq!(restarted.cfg.lock().unwrap().label[0].name.as_deref(), Some("Wheel model"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_and_placeholder_serials_fall_back_to_ports() {
    let first = proto::DeviceInfo { serial: Some("SAME".into()), ..device("1-1", "046d:c24f") };
    let second = proto::DeviceInfo { busid: "1-2".into(), ..first.clone() };
    let saved = |port: &str, serial: Option<&str>| state::DeviceName {
        relay: "r".into(), device: first.id.clone(), port: port.into(),
        serial: serial.map(str::to_string), name: port.into(),
    };
    let serial_name = saved("1-1", Some("SAME"));
    let port_name = saved("1-2", None);
    let names = [serial_name.clone(), port_name.clone()];
    let twins = &[first.clone(), second.clone()];
    assert_eq!(device_name(&names, "r", &first, twins), (None, None));
    assert_eq!(device_name(&names, "r", &second, twins), (None, Some(&port_name)));
    assert_eq!(device_name(&names, "r", &second, std::slice::from_ref(&second)), (None, Some(&port_name)));
    assert_eq!(device_name(std::slice::from_ref(&port_name), "r", &second, std::slice::from_ref(&second)), (None, Some(&port_name)));

    assert_eq!(unique_serial(&first, std::slice::from_ref(&first)).as_deref(), Some("SAME"));
    let placeholder = proto::DeviceInfo { serial: Some(" 00000 ".into()), ..first };
    assert_eq!(unique_serial(&placeholder, std::slice::from_ref(&placeholder)), None);
}

#[cfg(target_os = "linux")]
#[test]
fn narrowing_auto_connect_releases_only_connections_that_lose_their_rule() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-auto-ports-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let vhci = root.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    fs::write(vhci.join("status"), "hub port sta\nhs 1 6\nhs 2 6\nhs 3 6\n").unwrap();
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let id = "046d:c24f";
    let devices = (1..=3).map(|p| device(&format!("1-{p}"), id)).collect();
    d.live.lock().unwrap().insert(
        "r".into(),
        Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices, version: proto::VERSION.into() },
    );
    {
        let mut cfg = d.cfg.lock().unwrap();
        cfg.relay.push(PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) });
        cfg.auto.push(rule(id, state::Mode::Always));
    }
    for (port, busid) in [(1, "1-1"), (2, "1-2"), (3, "1-3")] {
        d.attached.lock().unwrap().insert(("r".into(), busid.into()), vhci::Attachment { port, devid: 0, hid: None });
    }
    let slot = |busid: &str| ("r".to_string(), busid.to_string());
    d.manual.lock().unwrap().insert(slot("1-3"));

    let auto = |busid: &str, on, mode| d.handle(Request::Auto {
        relay: Some("r".into()), device: id.into(), on, port: Some(busid.into()), serial: None, mode,
    });
    assert!(auto("1-1", false, None).is_err(), "a port-specific disable cannot remove a model-wide rule");
    auto("1-1", true, None).unwrap();
    assert_eq!(fs::read_to_string(vhci.join("detach")).unwrap(), "2");
    assert_eq!(d.cfg.lock().unwrap().auto[0].mode, state::Mode::Always, "narrowing preserves the inherited mode");
    assert!(d.attached.lock().unwrap().contains_key(&slot("1-1")));
    assert!(d.attached.lock().unwrap().contains_key(&slot("1-3")), "a manual connection survives narrowing");

    {
        let mut live = d.live.lock().unwrap();
        let reserved = &mut live.get_mut("r").unwrap().devices[1];
        reserved.lent_to = Some(d.name.clone());
        reserved.reserved = true;
    }
    auto("1-2", true, Some(state::Mode::Always)).unwrap();
    let status = d.status();
    let rows = &status.relays[0].devices;
    assert!(rows[0].auto_port && rows[1].auto_port && !rows[2].auto);
    assert!(matches!(rows[1].state, api::DeviceState::Elsewhere), "a reservation is not a local attachment");

    auto("1-1", false, None).unwrap();
    assert!(d.attached.lock().unwrap().contains_key(&slot("1-1")), "it stays connected without its rule");
    assert!(d.manual.lock().unwrap().contains(&slot("1-1")), "as if connected by hand");
    let cfg: HostConfig = state::load(&root.join("host.toml")).unwrap();
    assert_eq!(cfg.auto.len(), 1);
    assert_eq!(cfg.auto[0].port.as_deref(), Some("1-2"));

    // A missing snapshot is not evidence that a tracked attachment was unplugged.
    d.attached.lock().unwrap().insert(slot("1-2"), vhci::Attachment { port: 2, devid: 0, hid: None });
    d.plugged(&slot("1-2"), id, None, None, true);
    d.live.lock().unwrap().remove("r");
    auto("1-2", false, None).unwrap();
    assert!(d.attached.lock().unwrap().contains_key(&slot("1-2")));
    assert!(d.manual.lock().unwrap().remove(&slot("1-2")));

    // A wheel may switch product ids before the control channel recovers.
    auto("1-2", true, Some(state::Mode::Always)).unwrap();
    let wheel = slot("1-2");
    d.plugged(&wheel, id, None, Some(catalog::Kind::Wheel), true);
    d.tracks.lock().unwrap().get_mut(&wheel).unwrap().dropped = Some(Instant::now());
    d.plugged(&wheel, "046d:c260", None, Some(catalog::Kind::Wheel), true);
    d.attached.lock().unwrap().insert(wheel.clone(), vhci::Attachment { port: 2, devid: 0, hid: None });
    d.set_session("cli", true, None);
    d.set_session("cli", false, None);
    assert!(d.attached.lock().unwrap().contains_key(&wheel), "Always survives a missing snapshot");
    auto("1-2", false, None).unwrap();
    assert!(d.attached.lock().unwrap().contains_key(&wheel) && d.manual.lock().unwrap().contains(&wheel), "removing the original rule leaves the wheel connected by hand");
    assert!(!d.tracks.lock().unwrap()[&wheel].always);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn modes_decide_when_a_device_is_wanted() {
    use state::Mode::*;
    let d = device("1-2", "046d:c24f");
    let slot = ("r".into(), d.busid.clone());
    let key = DeviceKey::seen(&d, std::slice::from_ref(&d));
    let want = |mode, session, watching| wanted(&[rule("046d:c24f", mode)], &slot, &key, &d, None, session, watching);
    assert_eq!(want(Auto, false, false), Some(true), "nothing reports streams: always");
    assert_eq!(want(Auto, false, true), None, "something does: only during streams");
    assert_eq!(want(Auto, true, true), Some(false));
    assert_eq!(want(Always, false, true), Some(true));
    assert_eq!(want(Session, false, false), None);
    assert_eq!(want(Session, true, false), Some(false));
    assert_eq!(wanted(&[], &slot, &key, &d, None, true, true), None, "no rule, nothing to follow");

    // The G29 comes back as another product; it keeps the mode it was plugged in with.
    let track = |always| Track { id: "046d:c294".into(), origin: None, serial: None, kind: None, dropped: Some(Instant::now()), always, recalled: false, history: api::History::default() };
    assert_eq!(wanted(&[], &slot, &key, &d, Some(&track(true)), false, true), Some(true));
    assert_eq!(wanted(&[], &slot, &key, &d, Some(&track(false)), false, true), None);
    assert_eq!(wanted(&[], &slot, &key, &d, Some(&track(false)), true, true), Some(false));
}

#[test]
fn sources_that_report_streams_are_remembered() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-watch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    assert!(!d.watching(), "a fresh receiver with nothing reporting streams");
    d.set_session("punktfunk", false, None);
    assert!(d.watching(), "a stop counts too: punktfunk is there, just not streaming");
    assert!(d.status().watching);
    // After a restart it has a while to speak up before auto devices connect outside streams.
    let again = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    assert_eq!(again.cfg.lock().unwrap().sources, ["punktfunk"]);
    assert!(again.watching());

    let mut again = again;
    Arc::get_mut(&mut again).unwrap().started = Instant::now() - WATCH;
    again.set_session("punktfunk", true, Some(Duration::ZERO));
    again.heard.lock().unwrap().clear();
    assert!(!again.status().session && again.watching(), "a lost plugin must not turn Auto into Always");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_slow_relay_does_not_hold_up_another() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-slow-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    // Two relays that take connections and never answer: each attach waits out the handshake.
    let mut held = Vec::new();
    for id in ["a", "b"] {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = l.local_addr().unwrap().to_string();
        held.push(l);
        let relay = PairedRelay { id: id.into(), name: id.into(), address, named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) };
        d.cfg.lock().unwrap().relay.push(relay);
        d.cfg.lock().unwrap().auto.push(AutoRule { relay: id.into(), ..rule("046d:c24f", state::Mode::Always) });
        let snap = Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: id.into(), relay: id.into(), devices: vec![device("1-1", "046d:c24f")], version: proto::VERSION.into() };
        d.live.lock().unwrap().insert(id.into(), snap);
    }
    let started = Instant::now();
    d.reconcile();
    assert_eq!(d.failed.lock().unwrap().len(), 2, "both were tried");
    assert!(started.elapsed() < crate::net::HANDSHAKE_TIMEOUT * 2 - Duration::from_secs(1), "side by side: {:?}", started.elapsed());
    drop(held);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_rule_for_one_serial_number_follows_that_device_to_any_port() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-serial-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let relay = PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) };
    d.cfg.lock().unwrap().relay.push(relay);
    let pad = |busid: &str, serial: &str| proto::DeviceInfo { serial: Some(serial.into()), ..device(busid, "054c:0ce6") };
    let show = |devices| {
        let snap = Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices, version: proto::VERSION.into() };
        d.live.lock().unwrap().insert("r".into(), snap);
    };
    show(vec![pad("1-1", "AAA"), pad("1-2", "BBB")]);
    let rule = |serial: &str, on, port: Option<&str>| Request::Auto {
        relay: None, device: "054c:0ce6".into(), on, port: port.map(Into::into), serial: Some(serial.into()), mode: Some(state::Mode::Session),
    };
    let auto = |serial: &str, on| rule(serial, on, None);
    assert!(d.handle(rule("AAA", true, Some("1-1"))).is_err(), "one port or one serial number");
    d.handle(auto("AAA", true)).unwrap();
    let rows = || d.status().relays.remove(0);
    let r = rows();
    assert!(r.devices[0].auto && r.devices[0].auto_serial && !r.devices[0].auto_port);
    assert!(!r.devices[1].auto, "its twin is not covered");

    show(vec![pad("1-1", "AAA"), pad("1-2", "AAA")]);
    let conflict = rows();
    assert!(conflict.devices.iter().all(|d| !d.auto));
    assert!(conflict.missing[0].ambiguous);
    assert!(d.handle(auto("AAA", true)).is_err());

    // Moved to another port, it is still the one; unplugged, it shows as missing by serial.
    show(vec![pad("1-3", "AAA"), pad("1-2", "BBB")]);
    assert!(rows().devices[0].auto && rows().devices[0].info.busid == "1-3");
    show(vec![pad("1-2", "BBB")]);
    let missing = rows().missing;
    assert_eq!((missing.len(), missing[0].serial.as_deref(), missing[0].port.as_deref()), (1, Some("AAA"), None));
    d.handle(auto("AAA", false)).unwrap();
    assert!(d.cfg.lock().unwrap().auto.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn a_restarted_daemon_takes_back_what_it_left_plugged_in() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-adopt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let vhci = root.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    let status = "hub port sta spd dev      sockfd local_busid\n\
                  hs  0001 006 002 00010005 000003 3-1\n\
                  hs  0002 006 002 00070002 000004 3-2\n";
    fs::write(vhci.join("status"), status).unwrap();
    let relay = PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) };
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    d.cfg.lock().unwrap().relay.push(relay.clone());
    state::save(&d.config_path, &*d.cfg.lock().unwrap()).unwrap();
    let slot = |b: &str| ("r".to_string(), b.to_string());
    d.attached.lock().unwrap().insert(slot("1-1"), vhci::Attachment { port: 1, devid: 0x0001_0005, hid: None });
    // Port 2 had ours, but punktfunk's pad took it after ours dropped out.
    d.attached.lock().unwrap().insert(slot("1-2"), vhci::Attachment { port: 2, devid: 0x0001_0006, hid: None });
    d.manual.lock().unwrap().insert(slot("1-1"));
    d.plugged(&slot("1-1"), "046d:c24f", Some("SN1".into()), None, false);
    d.remember();
    drop(d);

    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    d.adopt();
    assert_eq!(d.attached.lock().unwrap().keys().cloned().collect::<Vec<_>>(), [slot("1-1")], "only what is still ours");
    assert!(d.manual.lock().unwrap().contains(&slot("1-1")));
    assert_eq!(d.tracks.lock().unwrap()[&slot("1-1")].id, "046d:c24f");
    d.handle(Request::Detach { relay: None, busid: "1-1".into() }).unwrap();
    assert_eq!(fs::read_to_string(vhci.join("detach")).unwrap(), "1", "and it can be unplugged");
    let left: Remembered = state::load(&d.remembered_path()).unwrap();
    assert!(left.kept.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn a_stream_ending_keeps_only_what_stays_connected() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-end-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let vhci = root.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let devices = vec![device("1-1", "046d:c24f"), device("1-2", "046d:c266"), device("1-3", "0eb7:0e04")];
    d.live.lock().unwrap().insert(
        "r".into(),
        Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices, version: proto::VERSION.into() },
    );
    d.cfg.lock().unwrap().auto = vec![rule("046d:c24f", state::Mode::Always), rule("046d:c266", state::Mode::Auto)];
    for (port, busid) in [(1, "1-1"), (2, "1-2"), (3, "1-3")] {
        d.attached.lock().unwrap().insert(("r".into(), busid.into()), vhci::Attachment { port, devid: 0, hid: None });
    }
    d.manual.lock().unwrap().insert(("r".into(), "1-3".into()));

    d.set_session("punktfunk", true, None);
    d.set_session("punktfunk", false, None);
    let left: Vec<String> = d.attached.lock().unwrap().keys().map(|(_, b)| b.clone()).collect();
    assert_eq!(left, ["1-1"], "the always wheel stays; auto (punktfunk watches) and by-hand go back");
    assert!(d.manual.lock().unwrap().is_empty());
    let _ = fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn keyboards_go_into_a_streams_own_screen_only_during_it() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let root = std::env::temp_dir().join(format!("plugover-hostd-route-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (sys, runtime) = (root.join("sys"), root.join("run"));
    let vhci = sys.join("devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("status"), "hub port sta spd dev      sockfd local_busid\nhs  0003 006 002 00030002 000003 3-1\n").unwrap();
    // A keyboard node that sysfs lists but /dev/input does not have, so passing it on fails.
    let input = vhci.join("usb3/3-1/3-1:1.0/0003:046D:C31C.0001/input/input9999");
    fs::create_dir_all(input.join("capabilities")).unwrap();
    fs::write(input.join("capabilities/key"), "fffffffffffffffe").unwrap();
    fs::create_dir_all(sys.join("class/input")).unwrap();
    symlink(&input, sys.join("class/input/event9999")).unwrap();
    symlink(&input, input.join("device")).unwrap();
    fs::create_dir_all(&runtime).unwrap();
    let _screen = UnixListener::bind(runtime.join("gamescope-0-ei")).unwrap();

    let mut d = Daemon::open(sys, root.join("host.toml")).unwrap();
    Arc::get_mut(&mut d).unwrap().runtime = runtime;
    let relay = PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) };
    d.cfg.lock().unwrap().relay.push(relay);
    let mut kbd = device("1-2", "046d:c31c");
    kbd.identity.kind = catalog::Kind::Keyboard;
    d.live.lock().unwrap().insert("r".into(), Snapshot { free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices: vec![kbd], version: proto::VERSION.into() });
    d.attached.lock().unwrap().insert(("r".into(), "1-2".into()), vhci::Attachment { port: 3, devid: 0x0003_0002, hid: None });
    let status = || d.status().relays[0].devices[0].clone();

    d.route();
    assert!(d.routes.lock().unwrap().is_empty(), "no stream: the desktop keeps it");
    d.set_session("punktfunk", true, None);
    d.route();
    assert_eq!(d.routes.lock().unwrap().keys().collect::<Vec<_>>(), [Path::new("/dev/input/event9999")]);
    while !d.routes.lock().unwrap().values().all(|(_, f)| f.finished()) {
        thread::sleep(Duration::from_millis(10));
    }
    d.route();
    let st = status();
    assert!(st.routed.is_none());
    assert!(st.route_error.as_deref().is_some_and(|e| e.contains("cannot read /dev/input/event9999")), "{:?}", st.route_error);
    d.route();
    assert!(d.routes.lock().unwrap().is_empty(), "a failed node waits before it is tried again");

    // Kept with the desktop: not passed on, and no problem to show.
    d.handle(Request::Desktop { device: "046d:c31c".into(), on: true }).unwrap();
    let st = status();
    assert!(st.desktop && st.route_error.is_none() && d.routes.lock().unwrap().is_empty());
    d.handle(Request::Desktop { device: "046d:c31c".into(), on: false }).unwrap();
    assert!(!status().desktop && d.cfg.lock().unwrap().desktop.is_empty());

    d.set_session("punktfunk", false, None);
    d.route();
    assert!(status().route_error.is_none(), "the stream is over, and with it the problem");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_device_that_comes_back_with_another_id_is_followed() {
    let dev = |id: &str| device("1-2", id);
    let mut t = Track { id: "046d:c294".into(), origin: None, serial: None, kind: Some(catalog::Kind::Wheel), dropped: Some(Instant::now()), always: false, recalled: false, history: api::History::default() };
    let of = |id: &str, kind| {
        let mut d = dev(id);
        d.identity.kind = kind;
        d
    };
    assert!(t.follows(&of("046d:c24f", catalog::Kind::Wheel)), "same maker, new mode");
    assert!(t.follows(&of("046d:c24f", catalog::Kind::Other)), "a kind not known yet does not decide");
    assert!(!t.follows(&of("046d:c077", catalog::Kind::Mouse)), "the same maker's mouse, plugged in there meanwhile");
    assert!(t.follows(&dev("046d:c24f")), "same maker, new mode");
    assert!(!t.follows(&dev("045e:028e")), "another maker is another device");
    assert!(!t.follows(&dev("046d:c294")), "the same id is plugged in by its rule, if any");

    // With serial numbers on both sides, they decide.
    let with = |id: &str, serial: &str| proto::DeviceInfo { serial: Some(serial.into()), ..dev(id) };
    t.serial = Some("A00SA5292S0K9Z".into());
    assert!(t.follows(&with("046d:c24f", "A00SA5292S0K9Z")));
    assert!(!t.follows(&with("046d:c24f", "B11")), "another wheel of the same maker, plugged in there meanwhile");
    assert!(t.follows(&with("0eb7:0e04", "A00SA5292S0K9Z")), "the same device under another maker's id");
    assert!(t.follows(&dev("046d:c24f")), "the sender sent no serial: as before");
    t.dropped = Some(Instant::now() - FOLLOW);
    assert!(!t.follows(&dev("046d:c24f")), "too long ago");
}

#[cfg(target_os = "linux")]
#[test]
fn devices_that_will_not_unplug_stay_tracked_and_forget_unplugs() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let sys = root.join("sys");
    fs::create_dir_all(&sys).unwrap();
    let d = Daemon::open(sys.clone(), root.join("host.toml")).unwrap();
    let relay = PairedRelay { id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32) };
    d.cfg.lock().unwrap().relay.push(relay);
    let slot = ("r".to_string(), "1-2".to_string());
    d.attached.lock().unwrap().insert(slot.clone(), vhci::Attachment { port: 3, devid: 0, hid: None });

    // Plugged in again before the relay's list knows its id: the device keeps the old one.
    d.plugged(&slot, "054c:09cc", None, None, false);
    d.tracks.lock().unwrap().get_mut(&slot).unwrap().dropped = Some(Instant::now());
    d.plugged(&slot, "", None, None, false);
    assert_eq!(d.tracks.lock().unwrap()[&slot].id, "054c:09cc");

    // No vhci_hcd in this fake sysfs, so every detach fails.
    d.set_session("punktfunk", true, None);
    d.set_session("punktfunk", false, None);
    assert!(d.attached.lock().unwrap().contains_key(&slot), "a failed unplug at the end of a stream keeps the device");
    let req = || Request::Detach { relay: None, busid: "1-2".into() };
    assert!(d.handle(req()).is_err());
    assert!(d.attached.lock().unwrap().contains_key(&slot), "so does a failed detach by hand");
    assert!(d.handle(Request::Forget { relay: "rig".into() }).is_err());
    assert_eq!(d.status().relays.len(), 1, "the user can retry the return");

    let vhci = sys.join("devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    d.handle(Request::Forget { relay: "rig".into() }).unwrap();
    assert!(d.attached.lock().unwrap().is_empty(), "forgetting a sender unplugs its devices");
    assert_eq!(fs::read_to_string(vhci.join("detach")).unwrap(), "3");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_config_writes_leave_the_running_settings_intact() {
    let root = std::env::temp_dir().join(format!("plugover-save-failure-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let path = root.join("host.toml");
    let d = Daemon::open(root.join("sys"), path.clone()).unwrap();
    d.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:1".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    let config = || serde_json::to_value(&*d.cfg.lock().unwrap()).unwrap();
    let before = config();
    fs::create_dir_all(&path).unwrap(); // Cannot replace a directory with a file.
    for req in [
        Request::Forget { relay: "r".into() },
        Request::Label { device: "054c:0ce6".into(), name: Some("Pad".into()), kind: None },
        #[cfg(target_os = "linux")]
        Request::Desktop { device: "054c:0ce6".into(), on: true },
        Request::Session { source: "sunshine".into(), active: true, ttl: None, port: Some(47989) },
    ] {
        assert!(d.handle(req).is_err());
        assert_eq!(config(), before);
    }
    assert!(d.sessions().is_empty());
    fs::remove_dir(&path).unwrap();
    d.handle(Request::Forget { relay: "r".into() }).unwrap();
    assert!(d.relay("r").is_none());
    assert!(state::load::<HostConfig>(&path).unwrap().relay.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_new_lease_can_end_after_the_probe_threshold() {
    let root = std::env::temp_dir().join(format!("plugover-probe-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let mut misses = 0;
    for _ in 0..PROBE_MISSES {
        d.missed_probe("sunshine", 47989, &mut misses);
    }
    d.handle(Request::Session { source: "sunshine".into(), active: true, ttl: None, port: Some(47989) }).unwrap();
    d.missed_probe("sunshine", 47990, &mut misses);
    assert_eq!(d.sessions(), ["sunshine"]);
    d.missed_probe("sunshine", 47989, &mut misses);
    assert!(d.sessions().is_empty());
    assert!(!d.session.load(Ordering::SeqCst));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn editing_a_hook_updates_stream_detection_and_rolls_back_on_failure() {
    let dir = std::env::temp_dir().join(format!("plugover-edit-hook-{}",std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("host.toml");
    let d = Daemon::open(dir.join("sys"),path.clone()).unwrap();
    let host = crate::sunshine::Host { name:"sunshine".into(), config:dir.join("sunshine.conf"),flatpak:false };
    let exe = dir.join("plugover");
    fs::write(&host.config,"port = 47990\n").unwrap();
    fs::create_dir(&path).unwrap();
    assert!(d.follow_hook(&host,&exe).is_err());
    assert_eq!(fs::read_to_string(&host.config).unwrap(),"port = 47990\n");
    fs::remove_dir(&path).unwrap();
    d.follow_hook(&host,&exe).unwrap();
    assert!(d.watching());
    assert_eq!(d.cfg.lock().unwrap().watch["sunshine"],47990);
    d.set_session("sunshine",true,None);
    d.set_ignored("sunshine",true).unwrap();
    assert!(d.sessions().is_empty() && !d.session.load(Ordering::SeqCst), "turning it off ends its stream");
    d.set_session("sunshine",true,None);
    assert!(d.sessions().is_empty(), "the app still runs its commands");
    assert!(!d.follow_hook(&host,&exe).unwrap() && !d.ignores("sunshine"), "its commands never left, so no restart");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_new_release_check_replaces_the_previous_update_hint() {
    let dir = std::env::temp_dir().join(format!("plugover-release-{}", std::process::id()));
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    d.note_release("999.0.0");
    assert_eq!(d.status().update.as_deref(), Some("999.0.0"));
    d.note_release(proto::VERSION);
    assert!(d.status().update.is_none());
}

#[test]
fn renaming_a_relay_only_changes_the_host_label() {
    let dir = std::env::temp_dir().join(hex::encode(crate::auth::random::<10>()));
    let path = dir.join("host.toml");
    let daemon = Daemon::open(dir.join("sys"), path.clone()).unwrap();
    daemon.cfg.lock().unwrap().relay = ["rig","office"].map(|id| PairedRelay {
        id:id.into(), name:id.into(), address:"127.0.0.1:1".into(), named:None, wake: vec![],
        host_id:"00".repeat(8), key:"01".repeat(32),
    }).to_vec();
    let rename = |s: &str| daemon.handle(Request::RenameRelay { relay:"rig".into(), name:s.into() });
    assert!(rename("  ").is_err());
    assert!(rename("Office").is_err());
    rename("  Sim Rig  ").unwrap();
    let saved = state::load::<HostConfig>(&path).unwrap();
    assert_eq!(saved.relay[0].name,"Sim Rig");
    assert_eq!(saved.relay[0].id,"rig");
    assert_eq!(saved.relay[0].key,"01".repeat(32));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enabling_auto_during_a_stream_retries_the_selected_device_before_replying() {
    let dir = std::env::temp_dir().join(format!("plugover-auto-stream-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let daemon = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    let model = "054c:0ce6";
    // A closed local port gives us a real attach error without needing hardware.
    daemon.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:0".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    daemon.live.lock().unwrap().insert("r".into(), Snapshot {
        relay_id: "r".into(), relay: "rig".into(), version: proto::VERSION.into(), free_only: false, no_manage: false, using: false, wireless: false, wake: vec![],
        bluetooth: false, devices: vec![device("1-1", model), device("1-2", model)],
    });
    daemon.set_session("punktfunk", true, None);
    let slot = ("r".to_owned(), "1-1".to_owned());
    let other = ("r".to_owned(), "1-2".to_owned());
    for key in [&slot, &other] {
        daemon.hold(std::slice::from_ref(key));
        daemon.failed.lock().unwrap().insert(key.clone(), ("old failure".into(), Instant::now()));
    }
    let toggle = |on| daemon.handle(Request::Auto {
        relay: Some("r".into()), device: model.into(), on, port: Some("1-1".into()), serial: None, mode: None,
    }).unwrap();
    toggle(true);
    let rows = &daemon.status().relays[0].devices;
    assert!(rows[0].auto && !rows[1].auto);
    assert!(rows[0].error.as_ref().is_some_and(|e| e != "old failure"));
    let key = DeviceKey { model: model.into(), serial: None };
    assert!(!daemon.held.lock().unwrap().contains(&key.instance(&slot)));
    assert!(daemon.held.lock().unwrap().contains(&key.instance(&other)));
    assert_eq!(daemon.failed.lock().unwrap()[&other].0, "old failure");
    toggle(false);
    daemon.set_session("punktfunk", false, None);
    toggle(true);
    assert!(!daemon.failed.lock().unwrap().contains_key(&slot), "wait for the next stream");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
fn auto_during_a_stream_attaches_before_the_next_poll() {
    let dir = std::env::temp_dir().join(format!("plugover-auto-now-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let sys = dir.join("sys");
    let device_dir = sys.join("bus/usb/devices/1-2");
    let vhci = sys.join("devices/platform/vhci_hcd.0");
    fs::create_dir_all(&device_dir).unwrap();
    fs::create_dir_all(sys.join("bus/usb/drivers/usbip-host")).unwrap();
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("status"), "hub port sta\nhs 1 4\n").unwrap();
    for (name, value) in [("busnum","1"), ("devnum","5"), ("speed","12"), ("idVendor","046d"), ("idProduct","c24f")] {
        fs::write(device_dir.join(name),value).unwrap();
    }
    let pc = state::PairedHost {id: "01".repeat(8), key: "09".repeat(32), name: "PC".into(), ..Default::default()};
    let path = dir.join("relay.toml");
    state::save(&path, &state::RelayState { id: "r".into(), hosts: vec![pc.clone()], ..Default::default() }).unwrap();
    let relay = crate::relay::Relay::open(sys.clone(), path).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = thread::spawn(move || relay.accept_one(listener));
    let host = Daemon::open(sys, dir.join("host.toml")).unwrap();
    host.cfg.lock().unwrap().relay.push(PairedRelay {
        id:"r".into(), name:"Rig".into(), address, named:None, wake: vec![], host_id:pc.id, key:pc.key,
    });
    host.live.lock().unwrap().insert("r".into(),Snapshot {
        relay_id:"r".into(), relay:"Rig".into(), version:proto::VERSION.into(), free_only:false, no_manage:false, using:false, wireless:false, wake: vec![],
        bluetooth: false, devices:vec![device("1-2","046d:c24f")],
    });
    host.set_session("punktfunk",true,None);
    let auto = |on| host.handle(Request::Auto {
        relay: Some("r".into()), device:"046d:c24f".into(), on, port:None, serial:None, mode:None,
    }).unwrap();
    auto(true);
    let row = || host.status().relays.remove(0).devices.remove(0);
    assert!(matches!(row().state, api::DeviceState::Here), "{:?}",row().error);
    server.join().unwrap().unwrap();
    assert!(fs::read_to_string(vhci.join("attach")).unwrap().starts_with("1 "));
    fs::write(vhci.join("status"), "hub port sta\nhs 1 6\n").unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    auto(false);
    assert!(matches!(row().state, api::DeviceState::Here) && !row().auto);
    assert_eq!(fs::read_to_string(vhci.join("detach")).unwrap(), "", "it stays for the rest of the stream");
    host.set_session("punktfunk", false, None);
    assert_eq!(fs::read_to_string(vhci.join("detach")).unwrap(), "1", "and goes back after it, like one connected by hand");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn update_checks_can_be_turned_off_for_good() {
    let root = std::env::temp_dir().join(format!("plugover-hostd-updates-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let open = || Daemon::open(root.join("sys"), root.join("host.toml")).unwrap();
    let ask = |d: &Arc<Daemon>, body| d.handle(Request::App { action: "update-checks".into(), body }).unwrap()["on"] == true;
    let d = open();
    assert!(ask(&d, json!({})), "on unless someone turns it off");
    d.note_release("99.0.0");
    assert!(!ask(&d, json!({ "on": false })));
    assert_eq!(d.status().update, None, "nothing left to announce");
    assert!(!ask(&open(), json!({})), "still off after a restart");
    assert!(ask(&d, json!({ "on": true })));
    let _ = fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn returning_a_restricted_device_follows_it_across_ports() {
    let dir = std::env::temp_dir().join(format!("plugover-return-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vhci = dir.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    let model = "046d:c24f";
    let serial = Some("SN1".to_string());
    let slot = ("r".to_owned(), "1-1".to_owned());
    d.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:0".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    let show = |busid, blocked| {
        let mut w = device(busid, model);
        w.serial = serial.clone();
        w.identity.blocked = blocked;
        d.live.lock().unwrap().insert("r".into(), Snapshot {
            free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(),
            devices: vec![w], version: proto::VERSION.into(),
        });
    };
    d.cfg.lock().unwrap().auto = vec![
        AutoRule { port: Some("1-1".into()), ..rule(model, state::Mode::Session) },
        AutoRule { serial: serial.clone(), ..rule(model, state::Mode::Always) },
    ];
    d.plugged(&slot, model, serial.clone(), None, true);
    d.attached.lock().unwrap().insert(slot.clone(), vhci::Attachment { port: 1, devid: 0, hid: None });
    show("1-1", Some("not shared with this computer".into()));
    let status = d.status();
    let row = &status.relays[0].devices[0];
    assert!(row.overlap && row.always && row.mode == state::Mode::Always);
    assert_eq!(row.only_this(), (None, serial.clone()));
    let found = crate::cli::find_device(&status, None, Some("1-1"), false, |d| d.state == api::DeviceState::Here).unwrap();
    d.handle(Request::Detach { relay: Some(found.relay), busid: found.busid }).unwrap();
    show("1-2", None);
    d.reconcile();
    assert!(d.status().relays[0].devices[0].error.is_none(), "return holds on the new port");
    d.set_session("cli", true, None);
    d.reconcile();
    assert!(d.status().relays[0].devices[0].error.is_some(), "the next stream retries the closed test port");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_returned_device_is_free_before_its_relay_says_so() {
    let dir = std::env::temp_dir().join(format!("plugover-leaving-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vhci = dir.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    d.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:0".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    let slot = ("r".to_owned(), "1-1".to_owned());
    let has = |who: Option<&str>| {
        let mut pad = device("1-1", "045e:0719");
        pad.lent_to = who.map(Into::into);
        d.live.lock().unwrap().insert("r".into(), Snapshot {
            free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(),
            devices: vec![pad], version: proto::VERSION.into(),
        });
    };
    let row = || d.status().relays.remove(0).devices.remove(0);
    has(Some(&d.name));
    assert_eq!(row().state, api::DeviceState::Elsewhere, "nothing was returned here");
    d.attached.lock().unwrap().insert(slot, vhci::Attachment { port: 1, devid: 0, hid: None });
    d.handle(Request::Detach { relay: None, busid: "1-1".into() }).unwrap();
    assert_eq!((row().state, row().info.lent_to), (api::DeviceState::Free, None));
    has(Some("laptop"));
    assert_eq!(row().state, api::DeviceState::Elsewhere, "someone else was faster");
    // Connecting it again waits for the relay and is not refused as one that someone has.
    has(Some(&d.name));
    let again = thread::scope(|s| {
        let again = s.spawn(|| d.handle(Request::Attach { relay: None, busid: "1-1".into(), take: false, expected_owner: None }));
        thread::sleep(Duration::from_millis(200));
        assert!(!again.is_finished());
        has(None);
        format!("{:#}", again.join().unwrap().unwrap_err())
    });
    assert!(!again.contains("take it over"), "it was tried: {again}");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_wheel_that_switched_modes_keeps_the_rule_it_was_chosen_by() {
    let dir = std::env::temp_dir().join(format!("plugover-switched-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vhci = dir.join("sys/devices/platform/vhci_hcd.0");
    fs::create_dir_all(&vhci).unwrap();
    fs::write(vhci.join("detach"), "").unwrap();
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    let (before, after) = ("046d:c294", "046d:c24f");
    let slot = ("r".to_owned(), "1-1".to_owned());
    d.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:0".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    d.cfg.lock().unwrap().auto = vec![rule(before, state::Mode::Session)];
    let show = |id| {
        d.live.lock().unwrap().insert("r".into(), Snapshot {
            free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(),
            devices: vec![device("1-1", id)], version: proto::VERSION.into(),
        });
    };
    let wheel = Some(device("1-1", after).identity.kind);
    // The closed test port turns every attempt to connect into an error.
    let tried = || {
        d.failed.lock().unwrap().clear();
        d.reconcile();
        d.failed.lock().unwrap().contains_key(&slot)
    };
    d.plugged(&slot, before, None, wheel, false);
    d.tracks.lock().unwrap().get_mut(&slot).unwrap().dropped = Some(Instant::now());
    d.plugged(&slot, after, None, wheel, false);
    show(after);
    d.set_session("cli", true, None);
    d.tracks.lock().unwrap().get_mut(&slot).unwrap().dropped = Some(Instant::now());
    assert!(tried(), "a short loss of the network");
    d.tracks.lock().unwrap().get_mut(&slot).unwrap().dropped = None;
    d.set_session("cli", false, None);
    assert!(!tried(), "no stream");
    let st = d.status();
    assert!(st.relays[0].devices[0].auto && st.relays[0].missing.is_empty(), "it shows its rule while free");
    d.set_session("cli", true, None);
    assert!(tried(), "the next stream");

    d.hold(std::slice::from_ref(&slot));
    assert!(!tried(), "returned by hand");
    d.handle(Request::Auto { relay: Some("r".into()), device: before.into(), on: true, port: None, serial: None, mode: None }).unwrap();
    assert!(tried(), "turned on again");
    d.plugged(&slot, after, None, wheel, false);
    assert!(tried(), "it was connected by hand in between");

    show("046d:c262");
    assert!(!tried(), "another wheel on that port");
    show(after);
    d.cfg.lock().unwrap().auto.clear();
    assert!(!tried(), "the rule is gone");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn what_was_connected_by_hand_comes_back_after_a_dropout() {
    let dir = std::env::temp_dir().join(format!("plugover-missed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    let (wheel, other) = ("046d:c294", "045e:0719");
    let slot = ("r".to_owned(), "1-1".to_owned());
    d.cfg.lock().unwrap().relay.push(PairedRelay {
        id: "r".into(), name: "rig".into(), address: "127.0.0.1:0".into(), named: None, wake: vec![], host_id: "00".repeat(8), key: "00".repeat(32),
    });
    let show = |devices: Vec<proto::DeviceInfo>| {
        d.live.lock().unwrap().insert("r".into(), Snapshot {
            free_only: false, no_manage: false, using: false, wireless: false, wake: vec![], bluetooth: false, relay_id: "r".into(), relay: "rig".into(), devices, version: proto::VERSION.into(),
        });
    };
    let one = |id, lent_to: Option<&str>| {
        let mut one = device("1-1", id);
        one.lent_to = lent_to.map(Into::into);
        vec![one]
    };
    // No port of this fake system holds it, so the next look finds that it dropped out.
    let lose = || {
        d.plugged(&slot, wheel, None, None, false);
        d.manual.lock().unwrap().insert(slot.clone());
        d.attached.lock().unwrap().insert(slot.clone(), vhci::Attachment { port: 1, devid: 0, hid: None });
        show(one(wheel, Some(&d.name)));
        d.reconcile();
        assert!(!d.attached.lock().unwrap().contains_key(&slot));
    };
    // The closed test port turns every attempt to connect into an error.
    let tried = || {
        d.failed.lock().unwrap().clear();
        d.reconcile();
        d.failed.lock().unwrap().contains_key(&slot)
    };
    let waits = || d.missed.lock().unwrap().contains_key(&slot);

    lose();
    assert!(!tried() && waits(), "the sender has yet to notice");
    d.live.lock().unwrap().clear();
    assert!(!tried() && waits(), "the sender is away");
    show(one(wheel, None));
    assert!(tried() && waits(), "it is tried until it works");
    let status = d.status();
    assert!(status.relays[0].devices[0].returning && status.relays[0].devices[0].error.is_some());
    show(vec![]);
    assert!(!tried() && waits(), "a loose cable");
    show(one("046d:c24f", None));
    assert!(tried(), "a wheel that switched modes");
    show(vec![]);
    d.reconcile();
    *d.missed.lock().unwrap().get_mut(&slot).unwrap() = Instant::now().checked_sub(FOLLOW);
    assert!(!tried() && !waits(), "unplugged from the sender for good");

    lose();
    show(one(other, None));
    assert!(!tried() && !waits(), "another device on that port");
    lose();
    show(one(wheel, Some("laptop")));
    assert!(!tried() && !waits(), "someone else took it over");
    lose();
    let mut back = one(wheel, None);
    back[0].recalled = true;
    show(back.clone());
    assert!(!tried() && !waits(), "someone took it back at the sender");

    // The same for a rule: a device taken back stays there until the next stream.
    d.held.lock().unwrap().clear();
    d.tracks.lock().unwrap().clear();
    d.cfg.lock().unwrap().auto = vec![rule(wheel, state::Mode::Always)];
    assert!(!tried());
    d.set_session("cli", true, None);
    assert!(tried());
    d.set_session("cli", false, None);
    d.cfg.lock().unwrap().auto.clear();

    d.set_reconnects(false).unwrap();
    lose();
    show(one(wheel, None));
    assert!(!tried() && !waits(), "turned off");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pairing_again_keeps_the_name_a_sender_was_given() {
    let dir = std::env::temp_dir().join(format!("plugover-again-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("relay.toml");
    let relay = Arc::new(crate::relay::Relay::open(dir.join("sys"), path.clone()).unwrap());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let serving = relay.clone();
    thread::spawn(move || serving.accept(listener));
    let d = Daemon::open(dir.join("sys"), dir.join("host.toml")).unwrap();
    let pair = || {
        let code = crate::relay::open_pairing(&path, false).unwrap();
        d.handle(Request::Pair { address: address.clone(), code }).unwrap()["relay"].clone()
    };
    let id = pair()["id"].as_str().unwrap().to_owned();
    let key = || d.relay(&id).unwrap().key;
    let first = key();
    d.handle(Request::RenameRelay { relay: id.clone(), name: "Sim rig".into() }).unwrap();
    assert_eq!(pair()["name"], "Sim rig");
    assert_eq!(d.cfg.lock().unwrap().relay.len(), 1);
    assert_ne!(key(), first);
    relay.stop();
    d.handle(Request::Forget { relay: id }).unwrap();
    fs::remove_dir_all(dir).unwrap();
}
