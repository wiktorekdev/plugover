//! An Xbox One or Series controller on a cable, as Microsoft describes it in MS-GIPUSB. Unlike an
//! Xbox 360 one it has a Share button and motors in its triggers.
//!
//! The controller says hello until Windows asks what it can do, answers in pieces, and sends its
//! buttons once Windows starts it. The interface `OPT_OUT` is Microsoft's own way for a controller
//! on a PC to go without the authentication consoles ask for (section 5.1).

use std::time::{Duration, Instant};

const ACK: u8 = 0x01;
const HELLO: u8 = 0x02;
const STATUS: u8 = 0x03;
const METADATA: u8 = 0x04;
const STATE: u8 = 0x05;
const KEY: u8 = 0x07;
const MOTORS: u8 = 0x09;
const INPUT: u8 = 0x20;

/// Flags: a message of the protocol's own, one that wants an answer, a piece, the first one.
const SYSTEM: u8 = 0x20;
const ANSWER: u8 = 0x10;
const PIECE: u8 = 0x80;
const FIRST: u8 = 0x40;

/// What fits in one USB packet after the six bytes of a piece's header.
const PIECE_LEN: usize = 58;
/// Sticks, triggers and buttons, then 18 bytes for buttons of the console, of which Share is one.
const INPUT_LEN: usize = 14 + 18;

/// IController, IGamepad, INavigationController, IConsoleFunctionMap and the way out of
/// authentication.
const INTERFACES: [&str; 5] = [
    "9776ff56-9bfd-4581-ad45-b645bba526d6",
    "082e402c-07df-45e1-a5ab-a3127af197b5",
    "b8f31fe7-7386-40e9-a9f8-2f21263acfb7",
    "ecddd2fe-d387-4294-bd96-1a712e3dc77d",
    OPT_OUT,
];
const OPT_OUT: &str = "7a34ce77-7de2-45c6-8ca4-0042c08bd94a";

const HELLO_EVERY: Duration = Duration::from_millis(500);
/// A controller may take itself for started when Windows says nothing for this long.
const START_WITHIN: Duration = Duration::from_millis(500);
/// How often it says how it is, at first and once it has been at it for ten seconds.
const STATUS_EVERY: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(20)];
const AT_FIRST: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Arriving,
    /// Windows asked for the metadata, under this number.
    Describing(u8),
    /// Windows has the metadata.
    Described,
    Active,
    /// Windows wants nothing from it for now.
    Stopped,
}

/// What the motors shall do: bits for the right and left grip and the right and left trigger, the
/// strengths of the left and right trigger and the left and right grip in percent, then for how
/// long, after what, and how many times more. Report 3 has the same over Bluetooth.
pub type Motors = [u8; 8];
const STILL: Motors = [15, 0, 0, 0, 0, 0, 0, 0];

pub struct Gip {
    id: [u8; 8],
    vid: u16,
    pid: u16,
    metadata: Vec<u8>,
    stage: Stage,
    /// When the last hello or status went out, or the stage began.
    since: Option<Instant>,
    started: Instant,
    /// The last number given to a command and to an input report.
    commands: u8,
    inputs: u8,
    last: [u8; INPUT_LEN],
    guide: bool,
}

fn guid(s: &str) -> Vec<u8> {
    let mut b = hex::decode(s.replace('-', "")).expect("a constant");
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    b
}

/// What the controller is and which messages it knows.
fn metadata() -> Vec<u8> {
    let mut body = Vec::new();
    let mut places = [0u16; 10];
    // Firmware 1.0, as in the hello.
    places[1] = 22;
    body.extend([1, 1, 0, 0, 0]);
    // No sound.
    places[2] = 22 + body.len() as u16;
    body.push(0);
    places[3] = 22 + body.len() as u16;
    let sent = [ACK, HELLO, STATUS, METADATA, 6, KEY];
    body.push(sent.len() as u8);
    body.extend(sent);
    places[4] = 22 + body.len() as u16;
    let taken = [ACK, METADATA, STATE, 6, 0x0a];
    body.push(taken.len() as u8);
    body.extend(taken);
    places[5] = 22 + body.len() as u16;
    let class = b"Windows.Xbox.Input.Gamepad";
    body.extend([1, class.len() as u8, 0]);
    body.extend(class);
    places[6] = 22 + body.len() as u16;
    body.push(INTERFACES.len() as u8);
    body.extend(INTERFACES.iter().flat_map(|i| guid(i)));
    places[0] = 22 + body.len() as u16;

    let mut m: Vec<u8> = [16u16, 1, 0, 0, 0, 0, 0, 0].into_iter().chain(places).chain([0]).flat_map(u16::to_le_bytes).collect();
    m.extend(body);
    // Sent up, and sent down.
    m.push(2);
    for (message, len, way) in [(INPUT, INPUT_LEN, 0x10), (MOTORS, 9, 0x08)] {
        let mut d = [0; 23];
        (d[0], d[2], d[3], d[5], d[7]) = (23, message, len as u8, 1, way);
        m.extend(d);
    }
    let len = (m.len() as u16).to_le_bytes();
    m[14..16].copy_from_slice(&len);
    m
}

impl Gip {
    pub fn new(address: [u8; 6], vid: u16, pid: u16) -> Self {
        // The last four bytes of a controller's own number are fixed.
        let id = [address[5], address[4], address[3], address[2], 0xfb, 0xff, 0, 0];
        Self { id, vid, pid, metadata: metadata(), stage: Stage::Arriving, since: None, started: Instant::now(), commands: 0, inputs: 0, last: [0; INPUT_LEN], guide: false }
    }

    fn command(&mut self, message: u8, body: &[u8]) -> Vec<u8> {
        self.commands = self.commands.checked_add(1).unwrap_or(1);
        [&[message, SYSTEM, self.commands, body.len() as u8], body].concat()
    }

    fn input(&mut self) -> Vec<u8> {
        self.inputs = self.inputs.checked_add(1).unwrap_or(1);
        [&[INPUT, 0, self.inputs, INPUT_LEN as u8], &self.last[..]].concat()
    }

    /// On a cable, with no battery.
    fn status(&mut self, on: bool) -> Vec<u8> {
        self.since = Some(Instant::now());
        self.command(STATUS, &[if on { 0x80 } else { 0 }, 0, 0, 0])
    }

    /// Piece of the metadata that starts at `at`; the empty one after the last says it was all.
    fn piece(&self, number: u8, at: usize) -> Vec<u8> {
        let all = self.metadata.len();
        let data = &self.metadata[at..all.min(at + PIECE_LEN)];
        let last = !data.is_empty() && at + data.len() == all;
        let flags = SYSTEM | PIECE | if at == 0 { FIRST } else { 0 } | if at == 0 || last { ANSWER } else { 0 };
        // The first piece has the whole length where the others have their place.
        let place = if at == 0 { all } else { at };
        let mut p = vec![METADATA, flags, number];
        // The header is six bytes: whichever number is small is stretched.
        if place < 0x80 {
            p.extend([data.len() as u8 | 0x80, 0, place as u8]);
        } else {
            p.extend([data.len() as u8, place as u8 | 0x80, (place >> 7) as u8]);
        }
        p.extend(data);
        p
    }

    fn start(&mut self) -> Vec<Vec<u8>> {
        (self.stage, self.started) = (Stage::Active, Instant::now());
        vec![self.status(true), self.input()]
    }

    /// What to send by itself, asked for every now and then.
    pub fn tick(&mut self) -> Vec<Vec<u8>> {
        let passed = |limit| self.since.is_none_or(|s| s.elapsed() >= limit);
        match self.stage {
            Stage::Arriving if passed(HELLO_EVERY) => {
                self.since = Some(Instant::now());
                let mut hello = self.id.to_vec();
                // Its ids, firmware 1.0.0.0, hardware 1.0, and 1.0 of three protocols.
                hello.extend([self.vid, self.pid, 1, 0, 0, 0].into_iter().flat_map(u16::to_le_bytes));
                hello.extend([1, 0].repeat(4));
                vec![self.command(HELLO, &hello)]
            }
            Stage::Described if passed(START_WITHIN) => self.start(),
            // What is held as it starts comes too early for Windows, so that is said again.
            Stage::Active if self.started.elapsed() < AT_FIRST && passed(STATUS_EVERY[0]) => vec![self.status(true), self.input()],
            Stage::Active if passed(STATUS_EVERY[1]) => vec![self.status(true)],
            _ => Vec::new(),
        }
    }

    /// Takes a message from Windows.
    pub fn take(&mut self, m: &[u8]) -> (Vec<Vec<u8>>, Option<Motors>) {
        let [message, flags, number, len, body @ ..] = m else { return Default::default() };
        let mut answers = Vec::new();
        if flags & (ANSWER | PIECE) == ANSWER {
            answers.push([&[ACK, SYSTEM, *number, 9], &[0, *message, flags & SYSTEM, *len, 0, 0, 0, 0, 0][..]].concat());
        }
        match (*message, body) {
            // A new question starts the answer over.
            (METADATA, _) => {
                self.commands = self.commands.checked_add(1).unwrap_or(1);
                self.stage = Stage::Describing(self.commands);
                answers.push(self.piece(self.commands, 0));
            }
            (ACK, [_, METADATA, _, got0, got1, ..]) => {
                if let Stage::Describing(sent) = self.stage
                    && sent == *number
                {
                    let mut at = usize::from(u16::from_le_bytes([*got0, *got1]));
                    if at == self.metadata.len() {
                        answers.push(self.piece(sent, at));
                        (self.stage, self.since) = (Stage::Described, Some(Instant::now()));
                    }
                    while at < self.metadata.len() {
                        answers.push(self.piece(sent, at));
                        at += PIECE_LEN;
                    }
                }
            }
            (STATE, [0, ..]) => answers.extend(self.start()),
            (STATE, [1, ..]) => {
                self.stage = Stage::Stopped;
                return (answers, Some(STILL));
            }
            // Off, and reset.
            (STATE, [off @ (4 | 7), ..]) => {
                answers.push(self.status(false));
                self.stage = if *off == 7 { Stage::Arriving } else { Stage::Stopped };
                return (answers, Some(STILL));
            }
            // Another program has the controller now.
            (STATE, [5, ..]) => return (answers, Some(STILL)),
            (MOTORS, [0, motors @ ..]) if motors.len() >= 8 => return (answers, motors[..8].try_into().ok()),
            _ => {}
        }
        (answers, None)
    }

    /// Reports for the driver when the controls changed: `buttons` as in an input report, both
    /// triggers from 0 to 1023, both sticks with up and right the largest, Share and the Xbox button.
    pub fn held(&mut self, buttons: u16, triggers: [u16; 2], sticks: [i16; 4], share: bool, guide: bool) -> Vec<Vec<u8>> {
        let mut now = [0; INPUT_LEN];
        now[..2].copy_from_slice(&buttons.to_le_bytes());
        let axes = triggers.into_iter().chain(sticks.map(|s| s as u16));
        for (to, v) in now[2..14].as_chunks_mut::<2>().0.iter_mut().zip(axes) {
            *to = v.to_le_bytes();
        }
        now[14] = u8::from(share);
        let mut reports = Vec::new();
        let changed = std::mem::replace(&mut self.last, now) != now;
        let pressed = std::mem::replace(&mut self.guide, guide) != guide;
        if self.stage == Stage::Active {
            if changed {
                reports.push(self.input());
            }
            if pressed {
                reports.push(self.command(KEY, &[u8::from(guide), 0x5b]));
            }
        }
        reports
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_learns_what_it_is_and_starts_it() {
        let mut g = Gip::new([1, 2, 3, 4, 5, 6], 0x045e, 0x0b12);
        let hello = g.tick().remove(0);
        assert_eq!((hello.len(), &hello[..4], &hello[4..16]), (32, &[2, 0x20, 1, 28][..], &[6, 5, 4, 3, 0xfb, 0xff, 0, 0, 0x5e, 4, 0x12, 0x0b][..]));
        assert!(g.tick().is_empty());
        // Nothing is sent before Windows asks for it.
        assert!(g.held(1, [0; 2], [0; 4], false, true).is_empty());

        // Asked twice, it starts over, and what Windows says about the first answer is of no use.
        g.take(&[4, 0x20, 1, 0]);
        let first = g.take(&[4, 0x20, 2, 0]).0.remove(0);
        let all = usize::from(first[4] & 0x7f) | usize::from(first[5]) << 7;
        assert_eq!((first.len(), first[1], first[3], all), (64, 0xf0, 58, g.metadata.len()));
        let ack = |number: u8, got: usize| [&[1, 0x20, number, 9, 0, 4, 0x20][..], &(got as u16).to_le_bytes(), &[0; 4]].concat();
        assert!(g.take(&ack(first[2] - 1, 58)).0.is_empty());
        let mut seen = first[6..].to_vec();
        for p in g.take(&ack(first[2], 58)).0 {
            // One of both numbers takes two bytes.
            let (len, at) = if p[3] & 0x80 != 0 { (p[3] & 0x7f, usize::from(p[5])) } else { (p[3], usize::from(p[4] & 0x7f) | usize::from(p[5]) << 7) };
            assert_eq!((p[0], p[2], at, p.len()), (4, first[2], seen.len(), 6 + usize::from(len)));
            seen.extend(&p[6..]);
            assert_eq!(p[1], if seen.len() == all { 0xb0 } else { 0xa0 });
        }
        assert_eq!(seen, g.metadata);
        let end = g.take(&ack(first[2], all)).0;
        assert_eq!(end, [[4, 0xa0, first[2], 0, first[4], first[5]]]);

        let started = g.take(&[5, 0x20, 3, 1, 0]).0;
        assert_eq!((started[0][0], started[0][4]), (3, 0x80));
        assert_eq!((started[1].len(), &started[1][..5]), (36, &[0x20, 0, 1, 32, 1][..]));
        let both = g.held(0x10, [1023, 0], [-1, 0, 0, 0], true, false);
        assert_eq!((&both[0][4..10], both[0][10], both[0][18]), (&[0x10, 0, 0xff, 3, 0, 0][..], 0xff, 1));
        assert_eq!((both[1][0], &both[1][3..]), (7, &[2, 0, 0x5b][..]));
        assert!(g.held(0x10, [1023, 0], [-1, 0, 0, 0], true, false).is_empty());

        assert_eq!(g.take(&[9, 0, 1, 9, 0, 15, 1, 2, 3, 4, 255, 0, 235]).1, Some([15, 1, 2, 3, 4, 255, 0, 235]));
        assert_eq!(g.take(&[5, 0x20, 4, 1, 1]).1, Some(STILL));
        assert!(g.tick().is_empty() && g.held(0, [0; 2], [0; 4], false, false).is_empty());
    }

    #[test]
    fn the_metadata_points_at_its_parts() {
        let m = metadata();
        let place = |n: usize| 16 + usize::from(u16::from_le_bytes([m[16 + 2 * n], m[17 + 2 * n]]));
        assert_eq!(usize::from(u16::from_le_bytes([m[14], m[15]])), m.len());
        assert_eq!(m[place(1)..place(2)], [1, 1, 0, 0, 0]);
        assert_eq!((m[place(3)], m[place(4)]), (6, 5));
        assert_eq!(m[place(5) + 3..place(6)], *b"Windows.Xbox.Input.Gamepad");
        assert_eq!((m[place(6)], &m[place(6) + 1..place(6) + 5]), (5, &[0x56, 0xff, 0x76, 0x97][..]));
        assert_eq!((m[place(0)], m.len() - place(0)), (2, 1 + 2 * 23));
    }
}
