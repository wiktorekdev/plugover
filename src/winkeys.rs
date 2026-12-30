//! Keys that work everywhere on Windows.

use std::{
    collections::HashMap,
    mem::zeroed,
    ptr::null_mut,
    sync::{Arc, Mutex},
    thread,
};
use windows_sys::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_DELETE, VK_DOWN, VK_END, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
            VK_RIGHT, VK_SPACE, VK_UP, VkKeyScanW,
        },
        WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY},
    },
};

/// Which automation has which keys.
type Keys = Vec<(u32, String)>;

#[derive(Default)]
struct State {
    wanted: Keys,
    problems: HashMap<u32, String>,
    /// Who has the keys: Windows gives them to one thread.
    thread: Option<u32>,
}

#[derive(Default, Clone)]
pub struct Shortcuts(Arc<Mutex<State>>);

impl Shortcuts {
    pub fn set(&self, wanted: Keys) {
        let mut s = self.0.lock().unwrap();
        if s.wanted != wanted {
            s.wanted = wanted;
            s.problems.clear();
            if let Some(id) = s.thread {
                // SAFETY: only wakes the thread below.
                unsafe { PostThreadMessageW(id, WM_APP, 0, 0) };
            }
        }
    }

    /// Why the keys of this automation do nothing.
    pub fn problem(&self, id: u32) -> Option<String> {
        self.0.lock().unwrap().problems.get(&id).cloned()
    }

    /// Calls `pressed` with the automation whose keys were pressed, for as long as Plugover runs.
    pub fn start(&self, pressed: impl Fn(u32) + Send + 'static) {
        let me = self.clone();
        thread::spawn(move || {
            // SAFETY: `m` is filled in before it is read, and all keys belong to this thread.
            unsafe {
                let mut m: MSG = zeroed();
                // From here on this thread can be woken.
                PeekMessageW(&mut m, null_mut(), WM_APP, WM_APP, PM_NOREMOVE);
                me.0.lock().unwrap().thread = Some(GetCurrentThreadId());
                let mut held = me.take(Vec::new());
                while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                    match m.message {
                        WM_APP => held = me.take(held),
                        WM_HOTKEY => pressed(m.wParam as u32),
                        _ => {}
                    }
                }
            }
        });
    }

    /// Gives back the keys of before and takes those that are wanted now.
    fn take(&self, before: Vec<u32>) -> Vec<u32> {
        for id in before {
            // SAFETY: only this thread took it.
            unsafe { UnregisterHotKey(null_mut(), id as i32) };
        }
        let mut s = self.0.lock().unwrap();
        let mut held = Vec::new();
        for (id, keys) in s.wanted.clone() {
            let name = crate::automations::keys(&keys);
            let why = match numbers(&keys) {
                None => format!("This keyboard has no {name}"),
                // SAFETY: takes plain values.
                Some((with, key)) => match unsafe { RegisterHotKey(null_mut(), id as i32, with | MOD_NOREPEAT, key) } {
                    // SAFETY: takes nothing.
                    0 if unsafe { GetLastError() } == ERROR_HOTKEY_ALREADY_REGISTERED => format!("Another app has {name}. Choose other keys, or change them there."),
                    0 => format!("Windows did not give Plugover {name}. Choose other keys."),
                    _ => {
                        eprintln!("shortcuts: {name} starts automation {id}");
                        held.push(id);
                        continue;
                    }
                },
            };
            eprintln!("shortcuts: {why}");
            s.problems.insert(id, why);
        }
        held
    }
}

/// `ctrl+alt+d` as Windows counts keys: what is held, and the key.
fn numbers(keys: &str) -> Option<(u32, u32)> {
    let (mut with, mut key) = (0, None);
    for k in keys.split('+') {
        match k {
            "ctrl" => with |= MOD_CONTROL,
            "alt" => with |= MOD_ALT,
            "shift" => with |= MOD_SHIFT,
            "super" => with |= MOD_WIN,
            k => key = Some(k),
        }
    }
    let key = match key? {
        "space" => VK_SPACE,
        "enter" => VK_RETURN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "insert" => VK_INSERT,
        "delete" => VK_DELETE,
        k => {
            let mut letters = k.encode_utf16();
            match (letters.next()?, letters.next()) {
                (c, None) => {
                    // SAFETY: takes a plain value.
                    let found = unsafe { VkKeyScanW(c) };
                    if found == -1 {
                        return None;
                    }
                    found as u16 & 0xff
                }
                _ => VK_F1 + k.strip_prefix('f')?.parse::<u16>().ok().filter(|n| (1..=24).contains(n))? - 1,
            }
        }
    };
    Some((with, key.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn keys_have_the_numbers_of_windows() {
        for (keys, want) in [("ctrl+alt+d", (MOD_CONTROL | MOD_ALT, 0x44)), ("super+f9", (MOD_WIN, 0x78)), ("ctrl+shift+pageup", (MOD_CONTROL | MOD_SHIFT, 0x21)), ("f24", (0, 0x87))] {
            assert_eq!(numbers(keys), Some(want), "{keys}");
        }
        assert_eq!(numbers("ctrl+f25"), None);
        assert_eq!(numbers("ctrl"), None);
    }

    /// Run by driver.yml, on a computer where someone is signed in.
    #[test]
    #[ignore = "presses keys, and needs a desktop"]
    fn pressed_keys_arrive() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, VK_CONTROL, keybd_event};
        let (tx, rx) = mpsc::channel();
        let shortcuts = Shortcuts::default();
        shortcuts.set(vec![(7, "ctrl+f22".into())]);
        shortcuts.start(move |id| tx.send(id).unwrap());
        thread::sleep(Duration::from_millis(500));
        let press = |n: u16| {
            for (key, how) in [(VK_CONTROL, 0), (VK_F1 + n - 1, 0), (VK_F1 + n - 1, KEYEVENTF_KEYUP), (VK_CONTROL, KEYEVENTF_KEYUP)] {
                // SAFETY: takes plain values.
                unsafe { keybd_event(key as u8, 0, how, 0) };
            }
        };
        press(22);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(7));
        // Someone else asks for the same keys.
        let other = Shortcuts::default();
        other.set(vec![(8, "ctrl+f22".into())]);
        other.start(|_| {});
        thread::sleep(Duration::from_millis(500));
        assert_eq!(other.problem(8).as_deref(), Some("Another app has Ctrl + F22. Choose other keys, or change them there."));
        // Changed keys take the place of the ones before.
        shortcuts.set(vec![(9, "ctrl+f21".into())]);
        thread::sleep(Duration::from_millis(500));
        press(22);
        press(21);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(9));
    }
}
