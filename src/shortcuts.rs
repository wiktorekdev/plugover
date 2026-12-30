//! Keys that work everywhere on the desktop, through its own settings (the GlobalShortcuts portal).
//! KDE, GNOME and Hyprland have it. The desktop asks once whether Plugover may have a key.

use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Condvar, Mutex},
    task::{Poll, Waker},
    thread,
    time::Duration,
};
use zbus::{Connection, Message, OwnedObjectPath, OwnedVariant, Proxy, Variant, export::futures_core::Stream};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";

/// Which automation has which keys.
type Keys = Vec<(u32, String)>;
type Bound = HashMap<String, OwnedVariant>;

#[derive(Default)]
struct State {
    wanted: Keys,
    /// Counts changes of `wanted`.
    edits: u64,
    problems: HashMap<u32, String>,
    waker: Option<Waker>,
}

#[derive(Default, Clone)]
pub struct Shortcuts(Arc<(Mutex<State>, Condvar)>);

impl Shortcuts {
    pub fn set(&self, wanted: Keys) {
        let mut s = self.0.0.lock().unwrap();
        if s.wanted != wanted {
            s.wanted = wanted;
            s.edits += 1;
            s.problems.clear();
            self.0.1.notify_all();
            if let Some(w) = s.waker.take() {
                w.wake();
            }
        }
    }

    /// Why the keys of this automation do nothing.
    pub fn problem(&self, id: u32) -> Option<String> {
        self.0.0.lock().unwrap().problems.get(&id).cloned()
    }

    /// Calls `pressed` with the automation whose keys were pressed, for as long as Plugover runs.
    pub fn start(&self, pressed: impl Fn(u32) + Send + 'static) {
        let me = self.clone();
        thread::spawn(move || {
            loop {
                let (wanted, edits) = {
                    let s = me.0.1.wait_while(me.0.0.lock().unwrap(), |s| s.wanted.is_empty()).unwrap();
                    (s.wanted.clone(), s.edits)
                };
                let ended = zbus::block_on(me.listen(&wanted, edits, &pressed));
                let mut s = me.0.0.lock().unwrap();
                if s.edits != edits {
                    continue;
                }
                let why = match ended {
                    Err(e) => format!("{e:#}"),
                    Ok(()) => "The desktop stopped sending shortcuts".into(),
                };
                if s.problems.is_empty() {
                    eprintln!("shortcuts: {why}");
                }
                s.problems = wanted.iter().map(|(id, _)| (*id, why.clone())).collect();
                // The desktop may only be starting.
                drop(me.0.1.wait_timeout_while(s, Duration::from_secs(30), |s| s.edits == edits).unwrap());
            }
        });
    }

    async fn listen(&self, wanted: &Keys, edits: u64, pressed: &impl Fn(u32)) -> Result<()> {
        let c = Connection::session().await.context("There is no desktop here")?;
        // Tells the portal which app this is, by its applications menu entry. Older ones take that
        // from the service's name.
        if let Ok(registry) = Proxy::new(&c, PORTAL, PATH, "org.freedesktop.host.portal.Registry").await {
            let _: zbus::Result<()> = registry.call("Register", &("plugover", HashMap::<&str, Variant>::new())).await;
        }
        let portal = Proxy::new(&c, PORTAL, PATH, SHORTCUTS).await?;
        ensure!(portal.get_property::<u32>("version").await.is_ok(), "This desktop does not let apps have shortcuts. Set one up in its settings, with the command plugover run {}", wanted[0].0);
        let mut presses = portal.receive_signal("Activated").await?;
        let made = ask(&c, |token| (portal.clone(), "CreateSession", HashMap::from([("handle_token", Variant::from(token)), ("session_handle_token", Variant::from(format!("plugover{edits}")))]))).await?;
        let session = made.get("session_handle").and_then(|v| String::try_from(v.clone()).ok()).context("the desktop started no session")?;
        let session = OwnedObjectPath::try_from(session)?;
        let list: Vec<(String, HashMap<&str, Variant>)> = wanted
            .iter()
            .map(|(id, keys)| (format!("automation-{id}"), HashMap::from([("description", Variant::from(format!("Automation {id}"))), ("preferred_trigger", Variant::from(trigger(keys)))])))
            .collect();
        let token = token();
        let answer = answer_to(&c, &token).await?;
        let _: OwnedObjectPath = portal.call("BindShortcuts", &(&session, list, "", HashMap::from([("handle_token", Variant::from(token))]))).await?;
        let bound = read(self.next(answer, edits).await)?;
        let Some(bound) = bound else { return Ok(()) };
        let bound: Vec<(String, Bound)> = bound.get("shortcuts").and_then(|v| v.clone().try_into().ok()).unwrap_or_default();
        {
            let mut s = self.0.0.lock().unwrap();
            for (id, keys) in wanted {
                let has = bound.iter().find(|(name, _)| *name == format!("automation-{id}")).and_then(|(_, b)| String::try_from(b.get("trigger_description")?.clone()).ok());
                match has.filter(|h| !h.is_empty()) {
                    Some(now) => eprintln!("shortcuts: {now} starts automation {id}"),
                    None => _ = s.problems.insert(*id, format!("The desktop did not give Plugover {}. Another app may have it; look in the desktop's shortcut settings.", crate::automations::keys(keys))),
                }
            }
        }
        while let Some(m) = self.take(&mut presses, edits).await {
            let (from, id): (OwnedObjectPath, String) = match m.body().deserialize::<(OwnedObjectPath, String, u64, Bound)>() {
                Ok((from, id, _, _)) => (from, id),
                Err(_) => continue,
            };
            if let Some(id) = id.strip_prefix("automation-").and_then(|id| id.parse().ok()).filter(|_| from == session) {
                pressed(id);
            }
        }
        Ok(())
    }

    async fn next(&self, mut from: impl Stream<Item = Message> + Unpin, edits: u64) -> Option<Message> {
        self.take(&mut from, edits).await
    }

    /// The next message, or none when other keys are wanted meanwhile.
    async fn take(&self, from: &mut (impl Stream<Item = Message> + Unpin), edits: u64) -> Option<Message> {
        poll_fn(|cx| {
            {
                let mut s = self.0.0.lock().unwrap();
                if s.edits != edits {
                    return Poll::Ready(None);
                }
                s.waker = Some(cx.waker().clone());
            }
            Pin::new(&mut *from).poll_next(cx)
        })
        .await
    }
}

fn token() -> String {
    format!("plugover{}", hex::encode(crate::auth::random::<6>()))
}

/// Where the portal will answer the request with this token.
async fn answer_to(c: &Connection, token: &str) -> Result<impl Stream<Item = Message> + Unpin + use<>> {
    let me = c.unique_name().context("no name on the bus")?.trim_start_matches(':').replace('.', "_");
    let request = Proxy::new(c, PORTAL, format!("{PATH}/request/{me}/{token}"), "org.freedesktop.portal.Request").await?;
    Ok(request.receive_signal("Response").await?)
}

fn read(answer: Option<Message>) -> Result<Option<Bound>> {
    let Some(m) = answer else { return Ok(None) };
    let (code, results): (u32, Bound) = m.body().deserialize()?;
    ensure!(code == 0, "The desktop was not allowed to give Plugover this shortcut");
    Ok(Some(results))
}

async fn ask<'a>(c: &Connection, request: impl FnOnce(String) -> (Proxy<'a>, &'static str, HashMap<&'static str, Variant<'static>>)) -> Result<Bound> {
    let token = token();
    let mut answer = answer_to(c, &token).await?;
    let (portal, method, options) = request(token);
    let _: OwnedObjectPath = portal.call(method, &(options,)).await?;
    read(poll_fn(|cx| Pin::new(&mut answer).poll_next(cx)).await)?.context("the desktop did not answer")
}

/// `ctrl+alt+d` as the portal writes it (the shortcuts specification): `CTRL+ALT+d`, with the
/// keys' xkb names.
fn trigger(keys: &str) -> String {
    let name = |k: &str| match k {
        "ctrl" => "CTRL".into(),
        "alt" => "ALT".into(),
        "shift" => "SHIFT".into(),
        "super" => "LOGO".into(),
        "enter" => "Return".into(),
        "escape" => "Escape".into(),
        "pageup" => "Page_Up".into(),
        "pagedown" => "Page_Down".into(),
        "minus" | "-" => "minus".into(),
        "=" => "equal".into(),
        "," | "comma" => "comma".into(),
        "." => "period".into(),
        "/" => "slash".into(),
        k if k.chars().count() == 1 => k.to_lowercase(),
        k if k.starts_with('f') && k[1..].parse::<u8>().is_ok() => k.to_uppercase(),
        "space" => "space".into(),
        k => k.chars().take(1).flat_map(char::to_uppercase).chain(k.chars().skip(1)).collect::<String>(),
    };
    keys.split('+').map(name).collect::<Vec<String>>().join("+")
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_are_written_as_the_portal_wants_them() {
        for (keys, want) in [("ctrl+alt+d", "CTRL+ALT+d"), ("super+f9", "LOGO+F9"), ("ctrl+shift+pageup", "CTRL+SHIFT+Page_Up"), ("alt+space", "ALT+space")] {
            assert_eq!(super::trigger(keys), want);
        }
    }
}
