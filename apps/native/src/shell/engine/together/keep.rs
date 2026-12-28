//! A room kept on a server (S17-T06): one more member of the session, always there, that
//! draws nothing and keeps the project for the others.
//!
//! - **Making one** ([`Opening::adopt`]): someone hosts a session as ever, and the keeper
//!   joins it with their code. Once it has the project, whoever hosted comes back as a
//!   guest and the keeper carries the session on: the same hand-over as when a host leaves.
//! - **On disk** ([`Kept`]): the project exactly as someone joining would be sent it (the
//!   `snap.*` messages), so putting it back is joining from the disk: one way in, the one
//!   every session uses.
//! - **Coming back** ([`back_to_room`]): people come back to the room itself, never by
//!   hosting it from their own app (that would split it in two).

use std::time::Duration;

use krayumi_share::{EndpointAddr, Identity, Invite, Member, Relays, Session};
use krayumi_together::{Out, Together};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::port::RemotePort;

/// Who the keeper's own copy goes to and comes from (no member has this id: theirs are
/// 64 hex digits).
const DISK: &str = "disk";
/// How long someone coming back keeps asking for the room (it may just be waking, or taking
/// the session over from them).
const BACK_WITHIN: Duration = Duration::from_secs(25);
/// How long the keeper looks for people who carried on without it (it was restarted).
const FIND_WITHIN: Duration = Duration::from_secs(12);

/// How a keeper starts.
#[derive(Debug, Clone, Default)]
pub struct Opening {
    /// join this session and keep it (a new room)
    pub adopt: Option<String>,
    /// the room as it was kept
    pub kept: Option<Kept>,
    /// how many people at once
    pub limit: usize,
}

/// A room's project on disk.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// the session's invite (its secret)
    pub code: String,
    /// how to reach who was in it when it was kept (they may have carried on alone)
    #[serde(default)]
    pub here: Vec<EndpointAddr>,
    /// the project, as a joiner is sent it
    pub messages: Vec<Value>,
}

impl Kept {
    /// Whether it's a whole project, from its beginning to its end. (One that isn't is never
    /// put on disk over one that is, nor opened.)
    pub fn whole(&self) -> bool {
        let k = |m: Option<&Value>| m.and_then(|m| m.get("k")?.as_str().map(str::to_string));
        k(self.messages.first()).as_deref() == Some("snap.begin")
            && k(self.messages.last()).as_deref() == Some("snap.end")
    }
}

/// The keeper's session: joined (a new room, or people who carried on without it), or
/// hosted again from what was kept (given back, to put in).
pub async fn enter(
    id: &Identity,
    o: &Opening,
    name: &str,
    relays: Relays,
) -> krayumi_share::Result<(Session, Option<Kept>)> {
    let (s, kept) = if let Some(k) = &o.kept {
        let invite = Invite::decode(&k.code)?;
        let mut others = invite.clone();
        others.addrs = k.here.clone();
        others.addrs.retain(|a| a.id.to_string() != id.id());
        let found = if others.addrs.is_empty() {
            None
        } else {
            tokio::time::timeout(
                FIND_WITHIN,
                Session::join(id, &others, name, relays.clone()),
            )
            .await
            .ok()
            .and_then(Result::ok)
        };
        match found {
            Some(s) => (s, None),
            None => (
                Session::host_again(id, &invite, name, relays).await?,
                Some(k.clone()),
            ),
        }
    } else {
        let code = o.adopt.as_deref().unwrap_or("");
        let invite = Invite::decode(code)?;
        (Session::join(id, &invite, name, relays).await?, None)
    };
    s.limit_guests(o.limit);
    // (people come in by the room's own code)
    s.no_short_code();
    Ok((s, kept))
}

/// Back to a room, for a person's app: asked for until it answers. (Right after a room is
/// made, the keeper may not have taken over yet from this very app.)
pub async fn back_to_room(
    id: &Identity,
    invite: &Invite,
    name: &str,
    relays: Relays,
) -> krayumi_share::Result<Session> {
    let until = tokio::time::Instant::now() + BACK_WITHIN;
    loop {
        match Session::join(id, invite, name, relays.clone()).await {
            Ok(s) => return Ok(s),
            Err(e) if tokio::time::Instant::now() >= until => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
}

/// The project put back into the keeper's empty canvas: joined, from the disk.
pub fn put_back(t: &mut Together, port: &mut RemotePort, k: Kept) {
    use krayumi_together::CanvasPort as _;
    let _ = port.layers();
    t.start_join(port, DISK);
    // (its question to the disk goes nowhere: the answer's here)
    let _ = t.take_out();
    for m in &k.messages {
        if m.get("k").and_then(Value::as_str) == Some("snap.begin") {
            let side = |k: &str| {
                m.get(k)
                    .and_then(Value::as_u64)
                    .filter(|v| (1..=16384).contains(v))
                    .map(|v| v as u32)
            };
            if let (Some(w), Some(h)) = (side("w"), side("h")) {
                port.new_doc(Some((w, h)));
            }
        }
        t.on_direct(port, DISK, m);
    }
}

/// The whole project, as a joiner would be sent it. None while the keeper hasn't it, or
/// while a change of its own is still on its way round (`Together` answers a joiner only
/// once that's back): asked again then.
pub fn take_all(
    t: &mut Together,
    port: &mut RemotePort,
    s: &Session,
    everyone: &[Member],
) -> Option<Kept> {
    if !t.synced() {
        return None;
    }
    t.on_direct(port, DISK, &json!({"k": "snap.req"}));
    let mut messages = Vec::new();
    for o in t.take_out() {
        match o {
            Out::Direct { to, mut body } if to == DISK => {
                if body.get("k").and_then(Value::as_str) == Some("snap.begin")
                    && let Some((w, h, f)) = port.doc()
                {
                    body["w"] = json!(w);
                    body["h"] = json!(h);
                    body["frame"] = json!(f);
                }
                messages.push(body);
            }
            // (nothing else waits: what did went out just before)
            Out::Direct { to, body } => {
                let _ = s.direct(&to, body);
            }
            Out::Edit(body) => {
                let _ = s.edit(body);
            }
        }
    }
    let me = &s.me().id;
    let now = s.members();
    let kept = Kept {
        code: s.invite().encode(),
        here: everyone
            .iter()
            .filter(|m| m.id != *me && now.iter().any(|n| n.id == m.id))
            .map(|m| m.addr.clone())
            .collect(),
        messages,
    };
    kept.whole().then_some(kept)
}
