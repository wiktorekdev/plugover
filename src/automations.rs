//! Automations: what Plugover does by itself when something happens here. This is what they are and
//! how they are kept; `hostd::automate` runs them and `window::automations` edits them.

use crate::state::{AutoRule, Mode};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct File {
    #[serde(default)]
    pub automation: Vec<Automation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: u32,
    #[serde(default)]
    pub on: bool,
    /// Where its card lies in the window.
    #[serde(default)]
    pub at: [f32; 2],
    /// What starts it. A card without it only keeps steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    /// How long after it is over things are put back, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// Something that happens, or that is so for a while. The latter can also be asked about by a step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum When {
    /// A game or another program runs.
    Running {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<Program>,
        /// It was chosen as a game, which only changes the words for it.
        #[serde(default)]
        game: bool,
    },
    /// Some streaming app streams, or this one.
    Streaming {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// Between two times, in minutes since midnight. Past midnight the days are those it began on.
    Time { from: u16, to: u16, days: [bool; 7] },
    /// A sender has the device, whoever uses it.
    Plugged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    /// Its sender is there and does not have the device, which it had before.
    Unplugged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    /// This computer is connected to the sender.
    Online {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender: Option<Named>,
    },
    /// The sender does not answer, which it did before.
    Offline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender: Option<Named>,
    },
    Battery {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
        under: u8,
    },
    Charging {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    /// A script ends without an error.
    Script(Script),
    /// Keys, such as `ctrl+alt+d`.
    Shortcut { keys: String },
    /// This computer wakes up from sleep.
    Wake,
    /// Someone signs in here.
    Start,
}

/// `1110` minutes is 18:30.
pub fn clock(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// The days someone chose, as briefly as people say them.
pub fn days(on: &[bool; 7]) -> String {
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    match on.map(u8::from) {
        [1, 1, 1, 1, 1, 1, 1] => "every day".into(),
        [1, 1, 1, 1, 1, 0, 0] => "on weekdays".into(),
        [0, 0, 0, 0, 0, 1, 1] => "at weekends".into(),
        _ => NAMES.iter().zip(on).filter(|(_, on)| **on).map(|(n, _)| *n).collect::<Vec<_>>().join(", "),
    }
}

/// `ctrl+alt+d` as it is printed on the keys.
pub fn keys(keys: &str) -> String {
    let name = |k: &str| match k {
        "super" => if cfg!(windows) { "Win" } else { "Super" }.to_string(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.chars().take(1).flat_map(char::to_uppercase).chain(k.chars().skip(1)).collect(),
    };
    keys.split('+').map(name).collect::<Vec<_>>().join(" + ")
}

/// How long, in the largest unit that fits.
#[cfg(any(target_os = "linux", windows, feature = "window", test))]
pub fn long(seconds: u32) -> String {
    match seconds {
        s if s > 0 && s % 3600 == 0 => format!("{} h", s / 3600),
        s if s > 0 && s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// Reads what someone typed for how long: `5`, `90 s`, `2 min`, `1 h`.
#[cfg(any(feature = "window", test))]
pub fn seconds(typed: &str) -> Option<u32> {
    let typed = typed.trim().to_lowercase();
    let end = typed.find(|c: char| !c.is_ascii_digit()).unwrap_or(typed.len());
    let n: u32 = typed[..end].parse().ok()?;
    let unit = match typed[end..].trim() {
        "" | "s" | "sec" | "second" | "seconds" => 1,
        "m" | "min" | "minute" | "minutes" => 60,
        "h" | "hour" | "hours" => 3600,
        _ => return None,
    };
    n.checked_mul(unit).filter(|s| *s <= 24 * 3600)
}

/// Reads a time of day: `18:30`, `7`, `7.05`.
pub fn minutes(typed: &str) -> Option<u16> {
    let (h, m) = typed.trim().split_once([':', '.']).unwrap_or((typed.trim(), "0"));
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl std::fmt::Display for When {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let device = |d: &Option<Which>| d.as_ref().map_or("a device", Which::title).to_string();
        let name = |s: &Option<Named>| s.as_ref().map_or("a sender", |s| &s.name).to_string();
        match self {
            When::Running { program, game } => write!(f, "{} {}", if *game { "playing" } else { "using" }, program.as_ref().map_or("a program", |p| &p.name)),
            When::Streaming { source } => write!(f, "streaming with {}", source.as_deref().unwrap_or("any app")),
            When::Time { from, to, days: on } => write!(f, "{} to {} {}", clock(*from), clock(*to), days(on)),
            When::Plugged { device: d } => write!(f, "{} is plugged in", device(d)),
            When::Unplugged { device: d } => write!(f, "{} is not plugged in", device(d)),
            When::Online { sender } => write!(f, "{} is online", name(sender)),
            When::Offline { sender } => write!(f, "{} is offline", name(sender)),
            When::Battery { device: d, under } => write!(f, "{} is under {under}%", device(d)),
            When::Charging { device: d } => write!(f, "{} is charging", device(d)),
            When::Script(s) => write!(f, "{} succeeds", s.path),
            When::Shortcut { keys: k } => write!(f, "{}", keys(k)),
            When::Wake => write!(f, "this computer wakes up"),
            When::Start => write!(f, "you sign in"),
        }
    }
}

impl When {
    /// The device it is about.
    pub fn device(&self) -> Option<&Which> {
        match self {
            When::Plugged { device } | When::Unplugged { device } | When::Battery { device, .. } | When::Charging { device } => device.as_ref(),
            _ => None,
        }
    }

    /// The same about another device.
    #[cfg(any(target_os = "linux", windows))]
    pub fn about(&self, d: &Device) -> When {
        let mut other = self.clone();
        if let When::Plugged { device } | When::Unplugged { device } | When::Battery { device, .. } | When::Charging { device } = &mut other {
            *device = Some(Which::One(d.clone()));
        }
        other
    }

    /// It is so for a while, so things can be put back when it is over.
    pub fn lasts(&self) -> bool {
        matches!(self, When::Running { .. } | When::Streaming { .. } | When::Time { .. } | When::Plugged { .. } | When::Unplugged { .. } | When::Online { .. } | When::Offline { .. } | When::Charging { .. })
    }

    /// What it is about was chosen.
    pub fn ready(&self) -> bool {
        match self {
            When::Running { program, .. } => program.is_some(),
            When::Plugged { device } | When::Unplugged { device } | When::Battery { device, .. } | When::Charging { device } => device.is_some(),
            When::Online { sender } | When::Offline { sender } => sender.is_some(),
            When::Script(s) => !s.path.is_empty(),
            When::Shortcut { keys } => !keys.is_empty(),
            When::Time { days, .. } => days.contains(&true),
            _ => true,
        }
    }

    /// Whether `minute` of `day` (0 is Monday) is between its two times.
    pub fn covers(from: u16, to: u16, days: &[bool; 7], day: usize, minute: u16) -> bool {
        let yesterday = days[(day + 6) % 7];
        match from.cmp(&to) {
            std::cmp::Ordering::Less => days[day] && (from..to).contains(&minute),
            std::cmp::Ordering::Equal => (days[day] && minute >= from) || (yesterday && minute < to),
            std::cmp::Ordering::Greater => (days[day] && minute >= from) || (yesterday && minute < to),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Step {
    Connect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    Disconnect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    /// Out and in again, for a device that hangs.
    Reconnect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<Which>,
    },
    Open {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<Program>,
    },
    Close {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<Program>,
    },
    /// Run without waiting for longer than a minute.
    Script {
        #[serde(flatten)]
        script: Script,
        /// Another one, run when what started the automation is over, whether steps are undone or
        /// not. Empty while it is wanted but not chosen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        then: Option<Script>,
    },
    /// Percent; 0 turns the sound off.
    Volume { percent: u8 },
    /// Where sound goes.
    Output {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speakers: Option<Named>,
    },
    Power { to: Power },
    Notify { text: String },
    /// Asks for a web address, as a browser would, and does nothing with the answer.
    Web { url: String },
    Wait { seconds: u32 },
    /// Waits for something, for `limit` seconds at most, when there is one. The steps after it are
    /// not done if it does not happen.
    Until {
        #[serde(flatten)]
        ask: Ask,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    If {
        #[serde(flatten)]
        ask: Ask,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        then: Vec<Step>,
        /// None when there is no such part.
        #[serde(default, rename = "else", skip_serializing_if = "Option::is_none")]
        other: Option<Vec<Step>>,
    },
}

impl Step {
    /// There is something to undo when its automation is over.
    #[cfg(feature = "window")]
    pub fn undone(&self) -> bool {
        match self {
            Step::Connect { .. } | Step::Disconnect { .. } | Step::Open { .. } | Step::Close { .. } | Step::Volume { .. } | Step::Output { .. } => true,
            Step::If { .. } => self.parts().into_iter().flatten().any(Step::undone),
            _ => false,
        }
    }

    pub fn ready(&self) -> bool {
        match self {
            Step::Connect { device } | Step::Disconnect { device } | Step::Reconnect { device } => device.is_some(),
            Step::Open { program } | Step::Close { program } => program.is_some(),
            Step::Output { speakers } => speakers.is_some(),
            Step::Script { script, .. } => !script.path.is_empty(),
            Step::Notify { text } => !text.trim().is_empty(),
            Step::Web { url } => url.starts_with("http://") || url.starts_with("https://"),
            Step::If { ask, .. } | Step::Until { ask, .. } => ask.all().all(When::ready),
            Step::Volume { .. } | Step::Power { .. } | Step::Wait { .. } => true,
        }
    }

    /// What it asks before it goes on.
    #[cfg(feature = "window")]
    pub fn ask(&self) -> Option<&Ask> {
        match self {
            Step::If { ask, .. } | Step::Until { ask, .. } => Some(ask),
            _ => None,
        }
    }

    #[cfg(feature = "window")]
    pub fn ask_mut(&mut self) -> Option<&mut Ask> {
        match self {
            Step::If { ask, .. } | Step::Until { ask, .. } => Some(ask),
            _ => None,
        }
    }

    /// The lists of steps inside it.
    pub fn parts(&self) -> Vec<&Vec<Step>> {
        match self {
            Step::If { then, other, .. } => std::iter::once(then).chain(other).collect(),
            _ => Vec::new(),
        }
    }

    #[cfg(feature = "window")]
    pub fn part_mut(&mut self, part: usize) -> Option<&mut Vec<Step>> {
        match self {
            Step::If { then, .. } if part == 0 => Some(then),
            Step::If { other, .. } if part == 1 => other.as_mut(),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub path: String,
    /// As they are typed in a terminal, with quotes around what has spaces and `{device}` and so on
    /// for what [`words_for`] gives.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
}

/// The arguments someone typed, one by one.
#[cfg(any(target_os = "linux", windows, test))]
pub fn split(line: &str) -> Vec<String> {
    let (mut all, mut word, mut quote) = (Vec::new(), None::<String>, None);
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => all.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    all
}

/// What can stand in braces in texts, addresses and arguments of an automation that starts so.
pub fn words_for(when: Option<&When>) -> &'static [&'static str] {
    match when {
        Some(When::Plugged { .. } | When::Battery { .. } | When::Charging { .. }) => &["device", "battery", "sender", "id"],
        Some(When::Unplugged { .. }) => &["device", "sender", "id"],
        Some(When::Online { .. } | When::Offline { .. }) => &["sender"],
        Some(When::Running { .. }) => &["program"],
        _ => &[],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    Lock,
    Sleep,
    Off,
}

/// A game or another program, as `games` knows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub id: String,
    pub name: String,
}

/// A sender, or speakers, by what tells them apart and what people call them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// What a step asks: one thing or more, and whether any one of them is enough.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    pub when: When,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<When>,
}

impl Ask {
    pub fn all(&self) -> impl Iterator<Item = &When> {
        std::iter::once(&self.when).chain(&self.also)
    }

    #[cfg(any(feature = "window", test))]
    pub fn one(when: When) -> Self {
        Self { any: false, when, also: Vec::new() }
    }

    #[cfg(feature = "window")]
    pub fn get_mut(&mut self, n: usize) -> Option<&mut When> {
        if n == 0 { Some(&mut self.when) } else { self.also.get_mut(n - 1) }
    }

    /// The first one always stays.
    #[cfg(feature = "window")]
    pub fn remove(&mut self, n: usize) {
        if n == 0 && !self.also.is_empty() {
            self.when = self.also.remove(0);
        } else if n > 0 && n <= self.also.len() {
            self.also.remove(n - 1);
        }
    }
}

impl Program {
    /// Any game of the stores; the applications menu also has launchers that always run.
    pub const ANY: &str = "any";
}

/// The device something is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub enum Which {
    /// Any of them; to disconnect, every one.
    Any,
    /// The one that started the automation.
    Same,
    One(Device),
}

/// `Which` as it is kept: a word, or the device.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Word(Word),
    One(Device),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Word {
    Any,
    Same,
}

impl From<Written> for Which {
    fn from(w: Written) -> Self {
        match w {
            Written::Word(Word::Any) => Which::Any,
            Written::Word(Word::Same) => Which::Same,
            Written::One(d) => Which::One(d),
        }
    }
}

impl From<Which> for Written {
    fn from(w: Which) -> Self {
        match w {
            Which::Any => Written::Word(Word::Any),
            Which::Same => Written::Word(Word::Same),
            Which::One(d) => Written::One(d),
        }
    }
}

impl Which {
    pub fn title(&self) -> &str {
        match self {
            Which::Any => "any device",
            Which::Same => "the same device",
            Which::One(d) => &d.title,
        }
    }
}

fn other() -> crate::catalog::Kind {
    crate::catalog::Kind::Other
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// The sender's id.
    pub relay: String,
    /// vendor:product.
    pub device: String,
    pub title: String,
    #[serde(default = "other")]
    pub kind: crate::catalog::Kind,
    /// Set to mean only the one at this port, or with this serial number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
}

impl Device {
    pub fn rule(&self) -> AutoRule {
        AutoRule { relay: self.relay.clone(), device: self.device.clone(), title: Some(self.title.clone()), port: self.port.clone(), serial: self.serial.clone(), mode: Mode::Always }
    }
}

/// How an automation is doing, for the window. A step is named by its place: its number in the
/// list, then for one inside another the part and its number there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Doing {
    pub id: u32,
    /// It started and is not over yet.
    pub running: bool,
    /// The step it is at now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<Vec<usize>>,
    /// What did not work the last time; an empty place is what starts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<(Vec<usize>, String)>,
}

pub fn check(list: &[Automation]) -> Result<()> {
    fn steps(list: &[Step], depth: usize) -> Result<usize> {
        ensure!(depth <= 8, "steps can be inside each other only 8 deep");
        list.iter().try_fold(0, |n, s| {
            if let Step::Wait { seconds } | Step::Until { limit: Some(seconds), .. } = s {
                ensure!(*seconds <= 24 * 3600, "a step waits a day at most");
            }
            if let Step::If { ask, .. } | Step::Until { ask, .. } = s {
                ensure!(ask.also.len() < 20, "a step can ask 20 things at most");
            }
            s.parts().into_iter().try_fold(n + 1, |n, p| Ok(n + steps(p, depth + 1)?))
        })
    }
    ensure!(list.len() <= 200, "there can be 200 automations at most");
    for (i, a) in list.iter().enumerate() {
        ensure!(!list[..i].iter().any(|o| o.id == a.id), "two automations have the number {}", a.id);
        ensure!(steps(&a.steps, 0)? <= 200, "an automation can have 200 steps at most");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_automation_loads_as_it_was() {
        let device = Device { relay: "r".into(), device: "046d:c24f".into(), title: "Logitech G29".into(), kind: crate::catalog::Kind::Wheel, port: None, serial: Some("A".into()) };
        let program = Program { id: "menu:simhub.desktop".into(), name: "SimHub".into() };
        let list = File {
            automation: vec![
                Automation {
                    id: 1,
                    on: true,
                    at: [12.0, 40.5],
                    when: Some(When::Running { program: Some(Program { id: "steam:730".into(), name: "Counter-Strike 2".into() }), game: true }),
                    back: Some(30),
                    steps: vec![
                        Step::Connect { device: Some(Which::One(device.clone())) },
                        Step::Reconnect { device: Some(Which::Same) },
                        Step::If {
                            ask: Ask { any: true, when: When::Charging { device: Some(Which::One(device)) }, also: vec![When::Unplugged { device: Some(Which::Same) }, When::Time { from: 0, to: 60, days: [true; 7] }] },
                            then: vec![Step::Wait { seconds: 5 }, Step::Open { program: Some(program) }],
                            other: Some(vec![Step::If { ask: Ask::one(When::Streaming { source: None }), then: vec![], other: None }, Step::Until { ask: Ask::one(When::Script(Script::default())), limit: Some(60) }]),
                        },
                        Step::Power { to: Power::Sleep },
                    ],
                },
                Automation { id: 2, on: false, at: [0.0; 2], when: Some(When::Time { from: 1080, to: 60, days: [true; 7] }), back: None, steps: vec![Step::Connect { device: None }] },
                Automation { id: 4, on: true, at: [0.0; 2], when: Some(When::Battery { device: Some(Which::Any), under: 15 }), back: None, steps: vec![] },
                Automation { id: 3, on: true, at: [0.0; 2], when: Some(When::Wake), back: None, steps: vec![] },
            ],
        };
        let text = toml::to_string_pretty(&list).unwrap();
        assert_eq!(toml::from_str::<File>(&text).unwrap().automation, list.automation, "{text}");
        check(&list.automation).unwrap();
        let mut twice = list.automation.clone();
        twice.push(twice[0].clone());
        assert!(check(&twice).is_err());
    }

    #[test]
    fn arguments_are_split_as_in_a_terminal() {
        assert_eq!(split("  --name \"{device} 2\" -v='a b'  '' x"), ["--name", "{device} 2", "-v=a b", "", "x"]);
        assert!(split("  ").is_empty());
        let step: Step = serde_json::from_str(r#"{"do":"script","path":"/a","then":{"path":"/b","args":"x"}}"#).unwrap();
        let Step::Script { script, then: Some(then) } = &step else { panic!("{step:?}") };
        assert_eq!((script.path.as_str(), script.args.as_str(), then.args.as_str()), ("/a", "", "x"));
        assert_eq!(toml::from_str::<Step>(&toml::to_string(&step).unwrap()).unwrap(), step);
    }

    #[test]
    fn times_are_read_as_people_type_them() {
        assert_eq!(["5", "90 s", "2min", "1 H", "x", "2 days", "9999999999"].map(seconds), [Some(5), Some(90), Some(120), Some(3600), None, None, None]);
        assert_eq!(["18:30", "7", "7.05", "24", "7:60", ""].map(minutes), [Some(1110), Some(420), Some(425), None, None, None]);
        assert_eq!([0, 90, 120, 7200].map(long), ["0 s", "90 s", "2 min", "2 h"]);
        assert_eq!(keys("ctrl+alt+d"), "Ctrl + Alt + D");
        assert_eq!(days(&[true, false, true, false, false, false, false]), "Mon, Wed");
    }

    #[test]
    fn a_time_past_midnight_belongs_to_the_day_it_began_on() {
        let friday = [false, false, false, false, true, false, false];
        let at = |from, to, day, minute| When::covers(from, to, &friday, day, minute);
        assert!(at(1080, 1380, 4, 1080) && !at(1080, 1380, 4, 1380), "the end is not part of it");
        assert!(!at(1080, 1380, 5, 1100));
        assert!(at(1320, 120, 4, 1400) && at(1320, 120, 5, 60));
        assert!(!at(1320, 120, 4, 60), "Friday's early hours are Thursday's evening");
        assert!(at(0, 0, 4, 700) && !at(0, 0, 5, 700), "the same time twice is the whole day");
    }
}
