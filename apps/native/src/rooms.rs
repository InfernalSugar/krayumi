//! Rooms that stay online (S17-T06), the app's side: what it asks krayumi.com about them.
//! A subscriber keeps a session they host online (it moves into a room on Krayumi's
//! server); anyone with a room's code (`kr-…`) comes into it, any day, with no account.
//!
//! The talks with the website are the hub's ([`crate::shell::hub::net`]); [`tick`] sends
//! what the Live collaboration window asked for and turns the answers into the together
//! part's actions ([`crate::shell::engine::together::ops`]). The room itself is
//! [`crate::room`].

use serde::Deserialize;
use serde_json::{Value, json};

use crate::shell::engine::together::ops;
use crate::state::{Action, State};

/// One of the account's rooms, as the website lists them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RoomItem {
    pub id: String,
    pub name: String,
    pub code: String,
    /// who's in it now
    pub here: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Listed {
    on: bool,
    rooms: Vec<RoomItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Opened {
    code: String,
    invite: String,
}

/// The window's side of rooms.
#[derive(Debug, Clone, Default)]
pub struct RoomsUi {
    /// the account's rooms (None: not asked for yet)
    pub list: Option<Vec<RoomItem>>,
    /// the website runs rooms
    pub on: bool,
    /// a room to open: its code
    pub open: Option<String>,
    /// opening the room this app was just in (what was drawn since goes with it)
    pub back: bool,
    /// keep the session hosted here online
    pub keep: bool,
    /// what's being waited for, in words
    pub busy: Option<&'static str>,
}

const LIST: &str = "rooms/list";
const OPEN: &str = "rooms/open";
const NEW: &str = "rooms/new";

/// The room's code in pasted text (`kr-` and 26 letters and digits), or None.
pub fn clean_code(text: &str) -> Option<String> {
    let t = text.to_ascii_lowercase();
    let i = t.find("kr-")?;
    let body: String = t[i + 3..]
        .chars()
        .take_while(|c| matches!(c, 'a'..='z' | '2'..='7'))
        .collect();
    (body.len() == 26).then(|| format!("kr-{body}"))
}

/// Each pass while the window's open or something's waited for: asks sent, answers taken.
pub fn tick(s: &mut State) {
    let net = &mut s.hub.net;
    let r = &mut s.together.rooms;
    if (s.together.open || s.together.start.open)
        && s.account.linked
        && r.list.is_none()
        && !net.busy(LIST)
    {
        net.get(LIST, "/api/app/rooms");
    }
    if let Some(a) = net.take(LIST) {
        // (no subscription part on the site, or offline: no rooms to show, nothing to say)
        let l: Listed = a
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        r.on = l.on;
        r.list = Some(l.rooms);
    }
    if let Some(code) = r.open.take() {
        r.busy = Some("Opening the room…");
        s.together.error.clear();
        net.post_open(OPEN, "/api/app/rooms/open", json!({"code": code}));
    }
    if std::mem::take(&mut r.keep)
        && let Some(info) = &s.together.info
        && info.host
    {
        r.busy = Some("Putting it online…");
        s.together.error.clear();
        net.post(
            NEW,
            "/api/app/rooms",
            json!({"name": s.project.name, "invite": info.invite}),
        );
    }
    let read = |v: Value| serde_json::from_value::<Opened>(v).unwrap_or_default();
    let go = |s: &mut State, op: &str, a: Result<Opened, String>| {
        s.together.rooms.busy = None;
        match a {
            Ok(o) if clean_code(&o.code).is_some() && o.invite.starts_with("pp1-") => {
                s.actions
                    .push(Action::Other(format!("{op}{} {}", o.code, o.invite)));
            }
            Ok(_) => s.together.error = "krayumi.com answered something unexpected.".into(),
            Err(e) => s.together.error = e,
        }
    };
    if let Some(a) = s.hub.net.take(OPEN) {
        let op = if std::mem::take(&mut s.together.rooms.back) {
            ops::BACK
        } else {
            ops::ROOM
        };
        go(s, op, a.map(read));
    }
    if let Some(a) = s.hub.net.take(NEW) {
        // (the list has one more)
        s.together.rooms.list = None;
        go(
            s,
            ops::KEEP,
            a.map(|v| read(v.get("room").cloned().unwrap_or_default())),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::clean_code;

    #[test]
    fn a_rooms_code_is_found_in_pasted_text() {
        let c = "kr-abcdefghijklmnopqrstuvwxyz";
        assert_eq!(clean_code(c).as_deref(), Some(c));
        assert_eq!(
            clean_code(&format!("come in: {} !", c.to_uppercase())).as_deref(),
            Some(c)
        );
        assert_eq!(clean_code("kr-short"), None);
        assert_eq!(clean_code("pp1-Ah7qs"), None);
    }
}
