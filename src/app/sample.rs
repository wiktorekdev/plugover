//! Screens with made-up devices, for pictures and tests.

use super::{App, Page, settings};
use crate::{android::Allowed, relay::local::Pairing};
use serde_json::{Value, json};

type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[
    ("devices", |s| fill(s)),
    ("first", |s| {
        fill(s);
        let here = s.now.here.as_mut().unwrap();
        here.computers.clear();
        here.devices.clear();
    }),
    ("off", |s| {
        fill(s);
        s.now.settings.sharing = false;
        s.now.serving = false;
        let here = s.now.here.as_mut().unwrap();
        here.computers.iter_mut().for_each(|c| c.online = false);
        here.devices.iter_mut().for_each(|d| d.info.lent_to = None);
    }),
    ("allow", |s| {
        fill(s);
        s.now.waiting.insert("0-1.1.1.1.1".into());
        s.now.allowed = Some(Allowed { notifications: false, background: false, can_ask_background: true, can_add_tile: true });
    }),
    ("trouble", |s| {
        fill(s);
        s.now.serving = false;
        s.now.trouble = Some("Port 7275 is in use by another app.".into());
    }),
    ("device", |s| {
        fill(s);
        s.unfolded = Some("at-0-1.1.1.1.1".into());
    }),
    ("drive", |s| {
        fill(s);
        let drive = s.now.here.as_mut().unwrap().devices.iter_mut().find(|d| d.info.risk.is_some()).unwrap();
        drive.shared = true;
        s.unfolded = Some("at-0-1.1.1.4.1".into());
    }),
    ("alone", |s| {
        fill(s);
        let here = s.now.here.as_mut().unwrap();
        here.computers.clear();
        here.devices.iter_mut().for_each(|d| d.info.lent_to = None);
    }),
    ("many", |s| {
        fill(s);
        let here = s.now.here.as_mut().unwrap();
        for (nth, title, kind) in [(6, "HyperX Cloud II", "audio"), (7, "Thrustmaster TH8A", "shifter"), (8, "VKB Gladiator NXT", "joystick"), (9, "Logitech C920", "camera"), (10, "Fanatec CSL Pedals", "pedals"), (11, "Arduino Uno", "other")] {
            let mut d = here.devices[1].clone();
            d.info.busid = format!("0-1.1.1.{nth}.1");
            d.info.identity.title = title.into();
            d.info.identity.kind = serde_json::from_value(json!(kind)).unwrap();
            here.devices.push(d);
        }
    }),
    ("receiver", |s| {
        fill(s);
        s.unfolded = Some("pc".into());
    }),
    ("code", |s| {
        fill(s);
        s.now.here.as_mut().unwrap().pairing = Some(Pairing { code: "482915".into(), expires: crate::state::now() + 872, anywhere: false });
        s.open(Page::Code);
    }),
    ("phone", phone),
    ("phone-code", |s| {
        phone(s);
        s.now.here.as_mut().unwrap().pairing = Some(Pairing { code: "482915".into(), expires: crate::state::now() + 872, anywhere: false });
        s.open(Page::Code);
    }),
    ("expired", |s| {
        fill(s);
        s.open(Page::Code);
    }),
    ("settings", |s| {
        fill(s);
        s.settings.newer = Some("9.9.9".into());
        s.open(Page::Settings);
    }),
    ("name", |s| {
        fill(s);
        s.open(Page::Settings);
        settings::rename(s);
    }),
    ("log", |s| {
        fill(s);
        s.open(Page::Settings);
        s.settings.log = Some((0..40).map(|i| format!("09:{i:02}:11 Desktop PC (b7a3f21c90d4e586) connected from 192.168.1.20:51{i:03}, listening on every_long_word_there_is_in_this_line_without_spaces\n")).collect());
        s.open(Page::Log);
    }),
    ("question", |s| {
        fill(s);
        s.share(false);
    }),
    ("note", |s| {
        fill(s);
        s.note("Paired with Desktop PC");
    }),
];

/// A phone with a controller and a wheel, for the guide.
fn phone(s: &mut App) {
    fill(s);
    let here = s.now.here.as_mut().unwrap();
    here.name = "My phone".into();
    here.computers.truncate(1);
    here.devices.truncate(2);
    here.devices.iter_mut().for_each(|d| d.not_for.clear());
}

pub fn fill(s: &mut App) {
    let device = |title: &str, kind: &str, id: &str, nth: u8, extra: Value| {
        let mut d = json!({
            "title":title,"name":title,"maker":title.split(' ').next(),"kind":kind,"source":"catalog","blocked":null,
            "id":id,"busid":format!("0-1.1.1.{nth}.1"),"lent_to":null,"shared":true
        });
        d.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
        d
    };
    s.own_name = "SHIELD".into();
    s.now.here = Some(serde_json::from_value(json!({
        "id":"shield","name":"Living Room Shield","version":crate::proto::VERSION,"addresses":["192.168.1.42"],"new_devices":true,"pairing":null,
        "devices":[
            device("Logitech G29 Driving Force", "wheel", "046d:c24f", 1, json!({"lent_to":"Desktop PC"})),
            device("DualSense Wireless Controller", "gamepad", "054c:0ce6", 2, json!({"not_for":["laptop"]})),
            device("Thrustmaster T-LCM", "pedals", "044f:b371", 3, json!({"shared":false})),
            device("SanDisk Ultra", "other", "0781:5581", 4, json!({"shared":false,"risk":"storage","used_here":["SanDisk USB drive"],"serial":"4C530001"})),
            device("USB Hub", "other", "2109:2817", 5, json!({"blocked":"USB hub","shared":false})),
        ],
        "computers":[{"id":"pc","name":"Desktop PC","online":true,"free_only":false},{"id":"laptop","name":"Laptop","online":false,"free_only":true}]
    })).expect("the sample is valid"));
    s.now.allowed = Some(Allowed { notifications: true, background: true, can_ask_background: true, can_add_tile: !crate::android::television() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Theme, home, view};
    use rune::{Env, Key, KeyEvent, Runtime};
    use std::collections::{BTreeSet, HashMap, VecDeque};

    const TV: (f32, f32) = (960.0, 540.0);
    const PHONE: (f32, f32) = (412.0, 892.0);

    fn app(scene: &str) -> App {
        let mut s = App::new(None);
        SCENES.iter().find(|(name, _)| *name == scene).expect("a known scene").1(&mut s);
        s
    }

    fn settle(rt: &mut Runtime<App>) {
        for _ in 0..4 {
            rt.frame(0.5);
        }
    }

    fn show(s: App, size: (f32, f32)) -> Runtime<App> {
        let mut rt = Runtime::new(s, view, size, Env { system_dark: true, scale: 1.0 });
        // In the app's own font, or what fits would depend on the fonts of this computer.
        let app = super::super::spec();
        for font in app.fonts {
            rt.add_static_font(font);
        }
        rt.set_font_families(app.families.0, app.families.1);
        settle(&mut rt);
        rt
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent { key, mods: Default::default() });
        settle(rt);
    }

    fn focused(rt: &Runtime<App>) -> Option<String> {
        rt.elements().into_iter().find(|e| e.focused).map(|e| e.path)
    }

    #[test]
    fn every_screen_draws_from_a_small_phone_to_a_television() {
        for (name, scene) in SCENES {
            for (size, tv, theme) in [((320.0, 568.0), false, Theme::Light), (PHONE, false, Theme::Dark), ((892.0, 412.0), false, Theme::Dark), (TV, true, Theme::System)] {
                let mut s = App::new(None);
                scene(&mut s);
                (s.tv, s.now.settings.theme) = (tv, theme);
                let rt = show(s, size);
                for e in rt.elements().iter().filter(|e| e.focusable && !e.inert) {
                    let [x, _, w, h] = e.rect;
                    assert!(x >= -0.5 && x + w <= size.0 + 0.5, "{name} at {size:?}: {} is cut off", e.path);
                    assert!(w >= 44.0 && h >= 44.0 || e.role != "button", "{name} at {size:?}: {} is too small to hit", e.path);
                }
            }
        }
    }

    const KEYS: [Key; 4] = [Key::Down, Key::Up, Key::Right, Key::Left];

    /// The way to the nearest key that was not pressed yet, with that key at its end.
    fn untried(leads: &HashMap<String, [Option<String>; 4]>, from: &str) -> Option<Vec<usize>> {
        let mut seen = BTreeSet::from([from]);
        let mut todo = VecDeque::from([(from, Vec::new())]);
        while let Some((at, way)) = todo.pop_front() {
            for (i, next) in leads[at].iter().enumerate() {
                let mut way = way.clone();
                way.push(i);
                match next {
                    None => return Some(way),
                    Some(next) if seen.insert(next) => todo.push_back((next, way)),
                    Some(_) => {}
                }
            }
        }
        None
    }

    /// Goes everywhere the arrows lead, and sees whether that is everything.
    #[test]
    fn a_remote_reaches_everything() {
        for (name, _) in SCENES {
            for size in [TV, PHONE] {
                let mut s = app(name);
                s.tv = size == TV;
                let mut rt = show(s, size);
                // The first press only shows where the focus is.
                press(&mut rt, Key::Down);
                let all: BTreeSet<String> = rt.elements().into_iter().filter(|e| e.focusable && !e.inert && !e.disabled).map(|e| e.path).collect();
                let start = focused(&rt).unwrap_or_else(|| panic!("{name} at {size:?}: nothing is focused"));
                // Where each key leads, learned by walking to the nearest key not yet tried.
                let mut leads: HashMap<String, [Option<String>; 4]> = HashMap::from([(start.clone(), Default::default())]);
                let mut at = start.clone();
                while let Some(way) = untried(&leads, &at) {
                    for i in way {
                        rt.key(KeyEvent { key: KEYS[i].clone(), mods: Default::default() });
                        rt.frame(0.4);
                        rt.frame(0.4);
                        let next = focused(&rt).unwrap_or_else(|| panic!("{name} at {size:?}: {:?} from {at} loses the focus", KEYS[i]));
                        leads.get_mut(&at).unwrap()[i] = Some(next.clone());
                        leads.entry(next.clone()).or_default();
                        at = next;
                    }
                }
                let seen: BTreeSet<String> = leads.keys().cloned().collect();
                let missed: Vec<_> = all.difference(&seen).collect();
                assert!(missed.is_empty(), "{name} at {size:?}: no way from {start} to {missed:?}");
            }
        }
    }

    #[test]
    fn back_closes_one_thing_at_a_time_and_the_focus_returns() {
        let mut rt = show(app("devices"), TV);
        rt.click("settings");
        settle(&mut rt);
        assert_eq!(rt.state.pages, [Page::Settings]);
        press(&mut rt, Key::Escape);
        assert!(rt.state.pages.is_empty());
        assert!(focused(&rt).unwrap().ends_with("tabs/settings"), "{:?}", focused(&rt));
        rt.click("pc");
        settle(&mut rt);
        rt.click("unpair");
        settle(&mut rt);
        assert!(rt.state.question.is_some());
        assert!(focused(&rt).is_some_and(|f| f.contains("no")), "the safe answer is first");
        press(&mut rt, Key::Escape);
        assert!(rt.state.question.is_none());
        assert!(focused(&rt).unwrap().ends_with("/unpair"), "{:?}", focused(&rt));
    }

    #[test]
    fn a_television_shows_the_focus_from_the_start() {
        let mut s = app("devices");
        s.tv = true;
        let mut rt = show(s, TV);
        rt.update(|s, tx| tx.focus_when_shown(home::start(s), true));
        settle(&mut rt);
        let at = rt.elements().into_iter().find(|e| e.focused).unwrap();
        assert!(at.focus_visible && at.path.ends_with("/at-0-1.1.1.1.1"), "{}", at.path);
    }

    #[test]
    fn pairing_ends_with_a_word_and_leads_back() {
        let mut s = app("first");
        s.tv = true;
        s.now.here.as_mut().unwrap().pairing = app("code").now.here.unwrap().pairing;
        let mut rt = show(s, TV);
        rt.update(|s, tx| tx.focus_when_shown(home::start(s), true));
        settle(&mut rt);
        assert!(focused(&rt).unwrap().ends_with("/add"), "{:?}", focused(&rt));
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.pages, [Page::Code]);
        press(&mut rt, Key::Escape);
        assert!(focused(&rt).unwrap().ends_with("/add"), "{:?}", focused(&rt));
        press(&mut rt, Key::Enter);
        let mut paired = app("devices").now;
        paired.here.as_mut().unwrap().computers.pop();
        rt.update(|s, tx| s.take(paired, tx));
        settle(&mut rt);
        assert!(rt.state.pages.is_empty(), "the code did its work");
        assert_eq!(rt.state.notes[0].what, "Paired with Desktop PC");
        assert!(focused(&rt).unwrap().ends_with("/add"), "{:?}", focused(&rt));
    }

    #[test]
    fn the_focus_goes_to_the_start_when_what_had_it_is_gone() {
        let mut s = app("devices");
        s.tv = true;
        let mut rt = show(s, TV);
        rt.click("at-0-1.1.1.1.1");
        settle(&mut rt);
        assert_eq!(rt.state.unfolded.as_deref(), Some("at-0-1.1.1.1.1"));
        let mut now = rt.state.now.clone();
        now.here.as_mut().unwrap().devices.remove(0);
        rt.update(|s, tx| s.take(now, tx));
        settle(&mut rt);
        assert!(rt.state.unfolded.is_none());
        let first = home::start(&rt.state);
        assert!(focused(&rt).unwrap().ends_with(&first), "{:?}", focused(&rt));
    }

    #[test]
    fn the_focus_is_seen_again_after_typing() {
        let mut s = app("settings");
        s.tv = true;
        let mut rt = show(s, TV);
        rt.update(|_, tx| tx.focus_when_shown("rename", true));
        settle(&mut rt);
        press(&mut rt, Key::Enter);
        rt.ime(rune::Ime::Commit("!".into()));
        settle(&mut rt);
        assert_eq!(rt.state.settings.typed(), "Living Room Shield!");
        press(&mut rt, Key::Escape);
        let at = rt.elements().into_iter().find(|e| e.focused).unwrap();
        assert!(at.focus_visible && at.path.ends_with("/rename"), "{}", at.path);
    }

    #[test]
    fn a_drive_is_shared_only_after_a_warning() {
        for (nth, asks) in [(3, false), (4, true)] {
            let mut rt = show(app("devices"), PHONE);
            rt.click(&format!("share-0-1.1.1.{nth}.1"));
            settle(&mut rt);
            assert_eq!(rt.state.question.is_some(), asks);
            assert_eq!(rt.state.turned.is_empty(), asks);
        }
    }

    #[test]
    fn a_device_android_did_not_allow_asks_instead_of_being_shared() {
        let rt = show(app("allow"), PHONE);
        let has = |end: &str| rt.elements().iter().any(|e| e.path.ends_with(end));
        assert!(has("allow-0-1.1.1.1.1") && !has("share-0-1.1.1.1.1"));
        assert!(has("share-0-1.1.1.2.1") && !has("allow-0-1.1.1.2.1"));
    }
}
