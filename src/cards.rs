//! Automations as a text that people and AI can write: devices, programs, days and times by the
//! names they go by. Reading one says which card and step is wrong, and what could stand there.

use crate::{
    api::Status,
    automations::{self as auto, Automation, Device, Named, Program, Step, When, Which},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use toml::{Table, Value};

pub const PAGE: &str = "https://wiktorekdev.github.io/plugover/automation-files.html";
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// What the names in a text can mean here.
#[derive(Default)]
pub struct Known {
    pub devices: Vec<Device>,
    /// Games come first.
    pub programs: Vec<Program>,
    pub senders: Vec<Named>,
    pub speakers: Vec<Named>,
}

impl Known {
    /// The devices senders have now, and those and the programs that automations here are about.
    pub fn new(status: &Status, programs: Vec<Program>, speakers: Vec<Named>, list: &[Automation]) -> Known {
        let senders = status.relays.iter().map(|r| Named { id: r.id.clone(), name: r.name.clone() }).collect();
        let mut known = Known { devices: Vec::new(), programs, senders, speakers };
        for r in &status.relays {
            for d in r.devices.iter().filter(|d| d.available_or_connected()) {
                let twin = r.devices.iter().any(|o| o.info.busid != d.info.busid && o.info.id == d.info.id);
                let (port, serial) = if twin { d.only_this() } else { (None, None) };
                known.devices.push(Device { relay: r.id.clone(), device: d.info.id.clone(), title: d.info.identity.title.clone(), kind: d.info.identity.kind, port, serial });
            }
        }
        for a in list {
            a.when.iter().for_each(|w| known.learn(w));
            known.learn_steps(&a.steps);
        }
        known
    }

    fn learn(&mut self, when: &When) {
        match when {
            When::Running { program: Some(p), .. } => self.learn_program(p),
            When::Online { sender: Some(s) } | When::Offline { sender: Some(s) } => learn(&mut self.senders, s),
            when => self.learn_device(when.device()),
        }
    }

    fn learn_device(&mut self, d: Option<&Which>) {
        if let Some(Which::One(d)) = d
            && !self.devices.iter().any(|k| (&k.relay, &k.device, &k.port, &k.serial) == (&d.relay, &d.device, &d.port, &d.serial))
        {
            self.devices.push(d.clone());
        }
    }

    fn learn_program(&mut self, p: &Program) {
        if p.id != Program::ANY && !self.programs.iter().any(|k| k.id == p.id) {
            self.programs.push(p.clone());
        }
    }

    fn learn_steps(&mut self, steps: &[Step]) {
        for s in steps {
            match s {
                Step::Connect { device } | Step::Disconnect { device } | Step::Reconnect { device } => self.learn_device(device.as_ref()),
                Step::Open { program: Some(p) } | Step::Close { program: Some(p) } => self.learn_program(p),
                Step::Output { speakers: Some(s) } => learn(&mut self.speakers, s),
                Step::If { ask, .. } | Step::Until { ask, .. } => ask.all().for_each(|w| self.learn(w)),
                _ => {}
            }
            s.parts().into_iter().for_each(|p| self.learn_steps(p));
        }
    }

    fn device(&self, name: &str) -> Result<Which> {
        match name {
            "any" => return Ok(Which::Any),
            "same" => return Ok(Which::Same),
            _ => {}
        }
        let small = name.to_lowercase();
        let by = |fits: &dyn Fn(&Device) -> bool| self.devices.iter().filter(|d| fits(d)).collect::<Vec<_>>();
        let found = [by(&|d| d.title.to_lowercase() == small), by(&|d| d.device == small || d.port.as_deref() == Some(name) || d.serial.as_deref() == Some(name)), by(&|d| d.title.to_lowercase().contains(&small))];
        match found.iter().find(|f| !f.is_empty()).map(Vec::as_slice) {
            Some([one]) => Ok(Which::One((*one).clone())),
            Some(several) => bail!("{name:?} can be {}. Copy the one you mean from plugover automations export, or choose it in the window", some(several.iter().map(|d| d.title.as_str()))),
            None => bail!("there is no device {name:?}. Here are {}, or \"any\" and \"same\"", some(self.devices.iter().map(|d| d.title.as_str()))),
        }
    }

    fn program(&self, name: &str) -> Result<Program> {
        if name == Program::ANY {
            return Ok(Program { id: Program::ANY.into(), name: "any game".into() });
        }
        let small = name.to_lowercase();
        if let Some(p) = self.programs.iter().find(|p| p.name.to_lowercase() == small || p.id == name) {
            return Ok(p.clone());
        }
        // A file, or the name of a process.
        if name.contains(['/', '\\']) || small.ends_with(".exe") {
            let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
            return Ok(Program { id: format!("program:{name}"), name: file.into() });
        }
        let close: Vec<&str> = self.programs.iter().map(|p| p.name.as_str()).filter(|p| p.to_lowercase().contains(&small) || small.split_whitespace().any(|w| w.len() > 2 && p.to_lowercase().contains(w))).collect();
        ensure!(close.is_empty(), "there is no program {name:?}. Close to it are {}", some(close.into_iter()));
        bail!("there is no program {name:?}; write its name as the window shows it, or the path of its file")
    }
}

fn learn(all: &mut Vec<Named>, one: &Named) {
    if !all.iter().any(|k| k.id == one.id) {
        all.push(one.clone());
    }
}

/// The one of these that goes by `name`, or by a part of it when no other does.
fn called(all: &[Named], what: &str, name: &str) -> Result<Named> {
    let small = name.to_lowercase();
    let by = |fits: &dyn Fn(&str) -> bool| all.iter().filter(|n| fits(&n.name.to_lowercase()) || n.id == name).collect::<Vec<_>>();
    let whole = by(&|n| n == small);
    let found = if whole.is_empty() { by(&|n| n.contains(&small)) } else { whole };
    match found[..] {
        [one] => Ok(one.clone()),
        [] => bail!("{name:?} is none of the {what} here: {}", some(all.iter().map(|n| n.name.as_str()))),
        _ => bail!("{name:?} can be {}. Write more of the name, or copy it from plugover automations export", some(found.iter().map(|n| n.name.as_str()))),
    }
}

/// A few of these, as a person would list them.
fn some<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut names: Vec<String> = names.map(|n| format!("{n:?}")).collect();
    names.dedup();
    let more = names.len().saturating_sub(8);
    names.truncate(8);
    match (names.len(), more) {
        (0, _) => "none now".into(),
        (_, 0) => names.join(", "),
        (_, more) => format!("{} and {more} more", names.join(", ")),
    }
}

// --------------------------------------------------------------------- reading

/// Reads automations. Their numbers are those in the text, or 0.
pub fn read(text: &str, known: &Known) -> Result<Vec<Automation>> {
    let mut whole: Table = toml::from_str(text).context("this is not a TOML file")?;
    let list = match whole.remove("automation") {
        Some(Value::Array(list)) => list,
        _ => bail!("there is no [[automation]] in it"),
    };
    ensure!(whole.is_empty(), "only [[automation]] can stand here, not {}", some(whole.keys().map(String::as_str)));
    list.into_iter().enumerate().map(|(i, a)| automation(a, known).with_context(|| format!("automation {}", i + 1))).collect()
}

fn automation(a: Value, known: &Known) -> Result<Automation> {
    let mut a = table(a)?;
    fields(&a, &["id", "on", "at", "when", "back", "steps"])?;
    if let Some(w) = a.remove("when") {
        a.insert("when".into(), when(w, known, false).context("when")?);
    }
    if let Some(s) = a.remove("steps") {
        a.insert("steps".into(), steps(s, known)?);
    }
    a.entry("id").or_insert(Value::Integer(0));
    a.entry("on").or_insert(Value::Boolean(true));
    Ok(Automation::deserialize(Value::Table(a))?)
}

fn table(v: Value) -> Result<Table> {
    match v {
        Value::Table(t) => Ok(t),
        other => bail!("{other} should be {{ … }}"),
    }
}

fn fields(t: &Table, all: &[&str]) -> Result<()> {
    match t.keys().find(|k| !all.contains(&k.as_str())) {
        Some(k) => bail!("nothing is called {k:?} here; there can be {}", some(all.iter().copied())),
        None => Ok(()),
    }
}

/// The names in it, as an automation keeps them. True when something was left blank on purpose, as in
/// a card that is not finished.
fn names(t: &mut Table, known: &Known) -> Result<bool> {
    let blank = t.values().any(|v| v.as_str() == Some(""));
    for key in ["device", "program", "sender", "speakers"] {
        if t.get(key).and_then(Value::as_str) == Some("") {
            t.remove(key);
        }
    }
    if let Some(Value::String(name)) = t.get("device") {
        let which = known.device(name)?;
        t.insert("device".into(), Value::try_from(which)?);
    }
    if let Some(Value::String(name)) = t.get("program") {
        let program = known.program(name)?;
        t.insert("program".into(), Value::try_from(program)?);
    }
    for (key, all) in [("sender", &known.senders), ("speakers", &known.speakers)] {
        if let Some(Value::String(name)) = t.get(key) {
            let one = called(all, &format!("{}s", key.trim_end_matches('s')), name)?;
            t.insert(key.into(), Value::try_from(one)?);
        }
    }
    Ok(blank)
}

/// Something that can start an automation or be asked, checked and with everything named.
fn when(v: Value, known: &Known, asked: bool) -> Result<Value> {
    let mut t = table(v)?;
    let blank = names(&mut t, known)?;
    for key in ["from", "to"] {
        if let Some(Value::String(time)) = t.get(key) {
            let minutes = auto::minutes(time).with_context(|| format!("{time:?} is no time; write it as \"18:30\""))?;
            t.insert(key.into(), Value::Integer(minutes.into()));
        }
    }
    if t.get("is").and_then(Value::as_str) == Some("time") {
        let on = match t.remove("days") {
            None => [true; 7],
            Some(d) => days(&d)?,
        };
        t.insert("days".into(), Value::try_from(on)?);
    }
    if t.get("is").and_then(Value::as_str) == Some("running") && !t.contains_key("game") {
        t.insert("game".into(), Value::Boolean(plays(&t)));
    }
    let given = t.clone();
    let w = When::deserialize(Value::Table(t))?;
    let kept = Value::try_from(&w)?;
    left_out(&given, &kept)?;
    match w {
        When::Shortcut { .. } | When::Wake | When::Start if asked => bail!("a step cannot ask about {}", given["is"]),
        When::Script(_) if !asked => bail!("a script starts nothing by itself; ask it in a step that is an \"if\""),
        _ if !asked && w.device() == Some(&Which::Same) => bail!("\"same\" is only for steps"),
        _ => {}
    }
    ensure!(blank || w.ready(), "it does not say which {}", match w { When::Running { .. } => "program", When::Online { .. } | When::Offline { .. } => "sender", When::Script(_) => "path", When::Shortcut { .. } => "keys", _ => "device" });
    Ok(kept)
}

/// Whether what runs is most likely a game, which changes only the words for it.
fn plays(t: &Table) -> bool {
    let id = t.get("program").and_then(|p| p.get("id")).and_then(Value::as_str).unwrap_or_default();
    !id.starts_with("menu:") && !id.starts_with("program:")
}

fn days(v: &Value) -> Result<[bool; 7]> {
    let one = |v: &Value| -> Result<usize> {
        let name = v.as_str().unwrap_or_default().to_lowercase();
        DAYS.iter().position(|d| name.starts_with(d)).with_context(|| format!("{v} is no day; there are {}", some(DAYS.into_iter())))
    };
    match v {
        Value::String(s) => match s.as_str() {
            "every day" => Ok([true; 7]),
            "weekdays" => Ok([true, true, true, true, true, false, false]),
            "weekends" => Ok([false, false, false, false, false, true, true]),
            _ => bail!("days are \"every day\", \"weekdays\", \"weekends\" or a list such as [\"mon\", \"fri\"]"),
        },
        Value::Array(list) if list.iter().all(Value::is_bool) => Ok(<[bool; 7]>::deserialize(v.clone())?),
        Value::Array(list) => {
            let mut on = [false; 7];
            for d in list {
                on[one(d)?] = true;
            }
            Ok(on)
        }
        other => bail!("{other} are no days"),
    }
}

fn steps(v: Value, known: &Known) -> Result<Value> {
    let Value::Array(list) = v else { bail!("steps should be a list: [ … ]") };
    let each = list.into_iter().enumerate().map(|(i, s)| step(s, known).with_context(|| format!("step {}", i + 1)));
    Ok(Value::Array(each.collect::<Result<_>>()?))
}

fn step(v: Value, known: &Known) -> Result<Value> {
    let mut t = table(v)?;
    let blank = names(&mut t, known)?;
    let what = t.get("do").and_then(Value::as_str).unwrap_or_default().to_string();
    if what == "if" || what == "until" {
        if let Some(w) = t.remove("when") {
            t.insert("when".into(), when(w, known, true).context("when")?);
        }
        if let Some(also) = t.remove("also") {
            let Value::Array(also) = also else { bail!("also should be a list: [ … ]") };
            let each = also.into_iter().enumerate().map(|(i, w)| when(w, known, true).with_context(|| format!("also {}", i + 1)));
            t.insert("also".into(), Value::Array(each.collect::<Result<_>>()?));
        }
        for part in ["then", "else"] {
            if let Some(s) = t.remove(part) {
                t.insert(part.into(), steps(s, known).context(part)?);
            }
        }
    }
    let given = t.clone();
    let s = Step::deserialize(Value::Table(t))?;
    let kept = Value::try_from(&s)?;
    left_out(&given, &kept)?;
    // What it asks was looked at already.
    ensure!(blank || matches!(s, Step::If { .. } | Step::Until { .. }) || s.ready(), "it does not say {}", match s { Step::Web { .. } => "an address that starts with http:// or https://", Step::Open { .. } | Step::Close { .. } => "which program", Step::Output { .. } => "which speakers", _ => "which device" });
    Ok(kept)
}

/// Fails about what nobody read, which is most likely a typo.
fn left_out(given: &Table, kept: &Value) -> Result<()> {
    let empty = |v: &Value| matches!(v, Value::Boolean(false)) || v.as_array().is_some_and(Vec::is_empty) || v.as_str().is_some_and(str::is_empty);
    match given.iter().find(|(k, v)| kept.get(k.as_str()).is_none() && !empty(v)) {
        Some((k, _)) => bail!("nothing is called {k:?} in {}", given.get("do").or_else(|| given.get("is")).map_or_else(|| "it".into(), |v| v.to_string())),
        None => Ok(()),
    }
}

/// Puts new automations into a list, with numbers of their own and below the cards there are.
pub fn add(list: &mut Vec<Automation>, new: Vec<Automation>) {
    fn rows(steps: &[Step]) -> f32 {
        steps.iter().map(|s| 1.0 + if s.parts().is_empty() { 0.0 } else { 2.0 } + s.parts().into_iter().map(|p| rows(p)).sum::<f32>()).sum()
    }
    let under = list.iter().map(|a| a.at[1] + 110.0 + 40.0 * rows(&a.steps)).fold(16.0, f32::max);
    for (i, a) in new.into_iter().enumerate() {
        let id = list.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        list.push(Automation { id, at: [16.0 + 308.0 * i as f32, under], ..a });
    }
}

// --------------------------------------------------------------------- writing

/// The automations as such a text.
pub fn write(list: &[Automation], known: &Known) -> Result<String> {
    let mut out = format!("# Automations of Plugover. What can stand here: {PAGE}\n");
    for a in list {
        out.push_str(&format!("\n[[automation]]\nid = {}\n", a.id));
        if !a.on {
            out.push_str("on = false\n");
        }
        out.push_str(&format!("at = [{}, {}]\n", a.at[0].round(), a.at[1].round()));
        if let Some(w) = &a.when {
            out.push_str(&format!("when = {}\n", inline(&named(Value::try_from(w)?, known), 0)));
        }
        if let Some(back) = a.back {
            out.push_str(&format!("back = {back}\n"));
        }
        out.push_str(&format!("steps = {}\n", inline(&named(Value::try_from(&a.steps)?, known), 0)));
    }
    Ok(out)
}

/// The same with names in place of what only computers can tell apart, where a name is enough.
fn named(v: Value, known: &Known) -> Value {
    match v {
        Value::Array(list) => Value::Array(list.into_iter().map(|v| named(v, known)).collect()),
        Value::Table(mut t) => {
            if let Some(d) = t.get("device").and_then(|d| Which::deserialize(d.clone()).ok())
                && let Which::One(one) = &d
                && let Ok(Which::One(found)) = known.device(&one.title)
                && (&found.relay, &found.device, &found.port, &found.serial) == (&one.relay, &one.device, &one.port, &one.serial)
            {
                t.insert("device".into(), one.title.clone().into());
            }
            let what = t.get("do").or_else(|| t.get("is")).and_then(Value::as_str).unwrap_or_default();
            for (key, those) in [("device", &["connect", "disconnect", "reconnect", "plugged", "unplugged", "battery", "charging"][..]), ("program", &["open", "close", "running"][..]), ("sender", &["online", "offline"][..]), ("speakers", &["output"][..])] {
                if those.contains(&what) && !t.contains_key(key) {
                    t.insert(key.into(), "".into());
                    break;
                }
            }
            if t.get("game").and_then(Value::as_bool).is_some_and(|g| g == plays(&t)) {
                t.remove("game");
            }
            if let Some(p) = t.get("program").and_then(|p| Program::deserialize(p.clone()).ok()) {
                let name = if p.id == Program::ANY { p.id.clone() } else { p.id.strip_prefix("program:").unwrap_or(&p.name).to_string() };
                if known.program(&name).is_ok_and(|found| found.id == p.id) {
                    t.insert("program".into(), name.into());
                }
            }
            for (key, all) in [("sender", &known.senders), ("speakers", &known.speakers)] {
                if let Some(one) = t.get(key).and_then(|n| Named::deserialize(n.clone()).ok())
                    && called(all, "", &one.name).is_ok_and(|found| found.id == one.id)
                {
                    t.insert(key.into(), one.name.into());
                }
            }
            if t.get("is").and_then(Value::as_str) == Some("time") {
                for key in ["from", "to"] {
                    if let Some(at) = t.get(key).and_then(Value::as_integer) {
                        t.insert(key.into(), auto::clock(at as u16).into());
                    }
                }
                let on: Vec<bool> = t.get("days").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_bool).collect();
                let days = match on[..] {
                    [true, true, true, true, true, true, true] => "every day".into(),
                    [true, true, true, true, true, false, false] => "weekdays".into(),
                    [false, false, false, false, false, true, true] => "weekends".into(),
                    _ => Value::Array(DAYS.iter().zip(&on).filter(|(_, on)| **on).map(|(d, _)| (*d).into()).collect()),
                };
                t.insert("days".into(), days);
            }
            Value::Table(t.into_iter().map(|(k, v)| (k, if v.is_table() || v.is_array() { named(v, known) } else { v })).collect())
        }
        other => other,
    }
}

/// A value in one line, except that each step has a line of its own.
fn inline(v: &Value, deep: usize) -> String {
    match v {
        Value::Array(list) if list.iter().any(|v| v.get("do").is_some()) => {
            let pad = "    ".repeat(deep + 1);
            let lines: String = list.iter().map(|v| format!("{pad}{},\n", inline(v, deep + 1))).collect();
            format!("[\n{lines}{}]", "    ".repeat(deep))
        }
        Value::Array(list) => format!("[{}]", list.iter().map(|v| inline(v, deep)).collect::<Vec<_>>().join(", ")),
        Value::Table(t) => {
            const FIRST: [&str; 8] = ["do", "is", "device", "program", "sender", "speakers", "path", "when"];
            const LAST: [&str; 2] = ["then", "else"];
            let place = |k: &str| FIRST.iter().position(|f| *f == k).unwrap_or_else(|| 10 + LAST.iter().position(|l| *l == k).map_or(0, |n| n + 1));
            let mut all: Vec<_> = t.iter().collect();
            all.sort_by_key(|(k, _)| place(k));
            let parts = all.into_iter().map(|(k, v)| format!("{k} = {}", inline(v, deep)));
            format!("{{ {} }}", parts.collect::<Vec<_>>().join(", "))
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        let device = |title: &str, id: &str, port: Option<&str>| Device { relay: "aa".into(), device: id.into(), title: title.into(), kind: crate::catalog::Kind::Gamepad, port: port.map(Into::into), serial: None };
        let program = |id: &str, name: &str| Program { id: id.into(), name: name.into() };
        Known {
            devices: vec![device("Logitech G29", "046d:c24f", None), device("DualSense", "054c:0ce6", Some("1-1")), device("DualSense", "054c:0ce6", Some("1-2"))],
            programs: vec![program("steam:1849250", "EA SPORTS WRC"), program("menu:simhub.desktop", "SimHub")],
            senders: vec![Named { id: "aa".into(), name: "Sim Rig".into() }],
            speakers: vec![Named { id: "hdmi".into(), name: "Screen".into() }, Named { id: "usb.1".into(), name: "Headphones".into() }, Named { id: "usb.2".into(), name: "Headphones Pro".into() }],
        }
    }

    const TEXT: &str = r#"
[[automation]]
when = { is = "running", program = "ea sports wrc" }
back = 0
steps = [
    { do = "connect", device = "g29" },
    { do = "until", when = { is = "running", program = "SimHub" }, limit = 60 },
    # Quiet in the evening.
    { do = "if", when = { is = "time", from = "20:00", to = "7:30", days = ["mon", "Friday"] }, any = true, also = [{ is = "plugged", device = "any" }], then = [
        { do = "volume", percent = 30 },
    ], else = [
        { do = "script", path = "/home/a/b.sh", args = "'{program}' \"x\"" },
    ] },
]

[[automation]]
on = false
when = { is = "battery", device = "1-2", under = 15 }
steps = [{ do = "disconnect", device = "same" }, { do = "open", program = "/opt/x/run" }]

[[automation]]
when = { is = "online", sender = "sim rig" }
steps = [{ do = "output", speakers = "headphones" }, { do = "output", speakers = "scr" }]
"#;

    #[test]
    fn what_was_written_is_read_and_written_the_same() {
        let known = known();
        let mut list = Vec::new();
        add(&mut list, read(TEXT, &known).unwrap());
        assert_eq!(list.iter().map(|a| (a.id, a.on)).collect::<Vec<_>>(), [(1, true), (2, false), (3, true)]);
        assert!(matches!(&list[0].when, Some(When::Running { program: Some(p), .. }) if p.id == "steam:1849250"));
        assert!(matches!(&list[1].when, Some(When::Battery { device: Some(Which::One(d)), under: 15 }) if d.port.as_deref() == Some("1-2")));
        assert!(matches!(&list[1].steps[1], Step::Open { program: Some(p) } if p.id == "program:/opt/x/run" && p.name == "run"));
        let text = write(&list, &known).unwrap();
        assert!(text.contains(r#"{ do = "connect", device = "Logitech G29" }"#), "{text}");
        assert!(text.contains(r#"when = { is = "time", days = ["mon", "fri"], from = "20:00", to = "07:30" }"#), "{text}");
        assert!(text.contains(r#"port = "1-2""#), "a name that two have is not enough: {text}");
        assert!(text.contains(r#"when = { is = "online", sender = "Sim Rig" }"#), "{text}");
        assert!(text.contains(r#"{ do = "output", speakers = "Screen" }"#), "{text}");
        assert_eq!(read(&text, &known).unwrap(), list, "{text}");
        // A card that is not finished stays that way.
        let half = vec![Automation { id: 3, on: true, at: [0.0; 2], when: Some(When::Charging { device: None }), back: None, steps: vec![Step::Open { program: None }, Step::If { ask: auto::Ask::one(When::Script(Default::default())), then: vec![], other: Some(vec![]) }] }];
        assert_eq!(read(&write(&half, &known).unwrap(), &known).unwrap(), half);
        // Where the names mean nothing, what is kept still does.
        let far = write(&list, &Known::default()).unwrap();
        assert_eq!(read(&far, &Known::default()).unwrap(), list, "{far}");
    }

    #[test]
    fn a_mistake_says_where_it_is() {
        let known = known();
        for (find, put, want) in [
            ("\"g29\"", "\"G92\"", "automation 1: step 1: there is no device \"G92\". Here are"),
            ("\"g29\"", "\"DualSense\"", "step 1: \"DualSense\" can be"),
            ("\"volume\"", "\"volum\"", "automation 1: step 3: then: step 1: unknown variant `volum`, expected one of `connect`"),
            ("percent = 30", "percents = 30", "missing field `percent`"),
            ("limit = 60", "limt = 60", "automation 1: step 2: nothing is called \"limt\" in \"until\""),
            ("\"SimHub\"", "\"Sim Hub Pro\"", "there is no program \"Sim Hub Pro\". Close to it are \"SimHub\""),
            ("\"sim rig\"", "\"Laptop\"", "automation 3: when: \"Laptop\" is none of the senders here: \"Sim Rig\""),
            ("\"scr\"", "\"pho\"", "automation 3: step 2: \"pho\" can be \"Headphones\", \"Headphones Pro\""),
            ("\"7:30\"", "\"7.30 pm\"", "step 3: when: \"7.30 pm\" is no time"),
            ("\"Friday\"", "\"freitag\"", "\"freitag\" is no day"),
            ("on = false", "off = true", "automation 2: nothing is called \"off\" here"),
            ("is = \"plugged\", device = \"any\"", "is = \"wake\"", "step 3: also 1: a step cannot ask about \"wake\""),
            (", program = \"SimHub\"", "", "step 2: when: it does not say which program"),
        ] {
            assert!(TEXT.contains(find));
            let error = format!("{:#}", read(&TEXT.replace(find, put), &known).unwrap_err());
            assert!(error.contains(want), "{error}");
        }
        let page = include_str!("../docs/automation-files.md").replace("\r\n", "\n");
        let example = page.split("```toml\n").nth(1).unwrap().split("```").next().unwrap();
        assert_eq!(read(example, &known).unwrap().len(), 2, "the example in the docs");
        let error = format!("{:#}", read("[[automation]\n", &known).unwrap_err());
        assert!(error.contains("line 1"), "{error}");
    }
}
