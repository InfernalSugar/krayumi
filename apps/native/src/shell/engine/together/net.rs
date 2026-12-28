//! The live session's own thread: `crates/share`'s [`Session`] on a small runtime of its
//! own, and `crates/together`'s [`Together`] (the shared project, edit for edit as the
//! current app keeps it) beside it, so nothing on the window's thread waits on the network
//! or does the session's bookkeeping.
//!
//! - **The canvas** is asked through [`port::RemotePort`]: the window answers between frames
//!   ([`super::serve`]); tiles are encoded, decoded and compared here.
//! - **The window's commands** (its changes, asks and answers, chat, cursors, live strokes)
//!   come in as [`Cmd`]s; what it should know goes out as [`In`]s.
//! - **Waking:** each message wakes the window ([`krayumi_window::Waker`]), so it
//!   neither polls nor sleeps past it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use krayumi_share::{Code, EndpointAddr, Event, Identity, Invite, Member, Relays, Session, Way};
use krayumi_together::{Notice, Out as TogetherOut, SavedMember, SavedShare, Together};
use serde_json::{Value, json};

use super::flow::Flow;
use super::port::{self, RemotePort, Stamp};

/// How to start.
#[derive(Debug, Clone)]
pub enum Start {
    Host,
    Join(String),
    /// back to a session after a break: join whoever of its members is online, or host it
    /// again (the current app's `rejoin`)
    Rejoin(Box<Saved>),
    /// keep a room for the others, on a server ([`super::keep`])
    Keep(Box<super::keep::Opening>),
}

/// A session kept to come back to (as the current app keeps it in the project file).
#[derive(Debug, Clone)]
pub struct Saved {
    pub share: SavedShare,
    /// a room kept on Krayumi's server (S17-T06): come back to it there, never by hosting
    /// it from here (that would make a second copy beside the room's)
    pub room: bool,
}

/// The session as the window knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// the whole invite (pp1-…)
    pub invite: String,
    /// what people send each other: a short code, or the whole invite where there's none
    pub code: Code,
    pub me: Member,
    /// in the order they came (the host first)
    pub members: Vec<Member>,
    pub host: bool,
}

impl Info {
    /// The code to show and send (None: it's still on its way).
    pub fn to_send(&self) -> Option<&str> {
        match &self.code {
            Code::Coming => None,
            Code::Short(c) => Some(c),
            Code::Long => Some(&self.invite),
        }
    }
}

/// The shared state the interface shows (layers, who may draw, asks).
#[derive(Debug, Clone, Default)]
pub struct SharedView {
    pub shared: krayumi_together::Shared,
    /// shared layer → the painter's layer
    pub ids: Vec<(String, u32)>,
    pub synced: bool,
    /// bytes `Together` keeps of the project's pixels (its copy of every drawing)
    pub cache_bytes: usize,
}

/// What reaches the window.
pub enum In {
    Started(Info),
    Failed(String),
    /// the canvas asked (answer it between frames)
    Ask(port::Ask),
    Shared(SharedView),
    /// the project as [`Cmd::Keep`] asked for it
    Kept(u64, Box<super::keep::Kept>),
    Note(String),
    /// someone's tiles came (their live preview can go)
    TilesCame(String),
    /// a check: this app's copy of a layer differed from its drawer's (asked for again),
    /// or the layer asked for again came whole (`done`)
    Mend {
        lid: String,
        from: String,
        done: bool,
    },
    Presence {
        from: String,
        body: Value,
        at_ns: u64,
    },
    Chat {
        from: String,
        text: String,
    },
    /// another member's notes (`notes_ui::from_wire`)
    Notes(Value),
    /// about reference pictures ([`super::refs`]): who from, and what
    Refs(String, Value),
    /// about a game being played ([`crate::shell::engine::games`]): who from, and what
    Play(String, Value),
    /// how the others are reached now
    Way(Option<Way>),
    /// the code to send others changed
    Code(Code),
    Joined(Member),
    Left(String),
    HostChanged {
        host: String,
        you: bool,
        members: Vec<Member>,
        invite: String,
    },
    /// the project came (joining): synced, and the frame the host is on (a native host's)
    Synced(Option<u32>),
    /// the session ended (`why`), and what to come back with
    Closed {
        why: Option<String>,
        saved: Option<Box<Saved>>,
    },
}

/// What the window asks.
pub enum Cmd {
    Presence(Value),
    Chat(String),
    /// the notes, to each other member (`notes_ui::wire`)
    Notes(Value),
    /// something about reference pictures ([`super::refs`]), to one member or (None) each
    Refs(Option<String>, Value),
    /// something about a game, to one member or (None) each
    Play(Option<String>, Value),
    /// a game's drawing: (who to, its key, its PNG)
    PlayPicture(Vec<String>, String, Arc<Vec<u8>>),
    /// a reference picture someone asked for: (to, its file's name, its bytes)
    RefPicture(String, String, Arc<Vec<u8>>),
    /// the canvas changed here: the timeline (first), drawings that may have changed (an
    /// undo elsewhere), when the stroke ended (checks)
    Changed {
        timeline: bool,
        touched: Vec<u32>,
        t_ns: Option<u64>,
    },
    AddOwnLayer(String),
    DeleteLayer(u32),
    MoveOwn(String, u32),
    Ask(String),
    Grant(String, String, bool),
    Deny(String, String),
    Revoke(String, String),
    /// an edit as it is (checks: what another app would send)
    RawEdit(Value),
    /// things are quiet here: the layers only this app draws on are checked by everyone
    Check,
    /// every layer others draw on asked for again (the Resync button)
    Resync,
    /// checks: this app's copy of a layer lost, as if its tiles never came
    LoseLayer(String),
    /// a room's keeper: the whole project, to put on disk ([`In::Kept`], with this number:
    /// a later ask is never answered with an earlier copy)
    Keep(u64),
    Leave,
}

/// Bytes through the session (the edits' and messages' JSON, both ways), for `--stats`.
#[derive(Debug, Default)]
pub struct Bytes {
    pub sent: AtomicU64,
    pub received: AtomicU64,
    /// the canvas asked (calls), and how long the session's thread waited for its answers
    pub asks: AtomicU64,
    pub ask_wait_ns: AtomicU64,
    /// passing state (live strokes, cursors) goes from the window's thread straight out:
    /// never behind the session thread's work
    pub presencer: std::sync::Mutex<Option<krayumi_share::Presencer>>,
}

/// The session's thread, from the window's side.
pub struct Net {
    tx: tokio::sync::mpsc::UnboundedSender<Cmd>,
    /// passing state, to a thread of its own that sends it (the connections' locks and the
    /// encryption are never on the window's thread, nor behind the session thread's work)
    presence: mpsc::Sender<Value>,
    rx: mpsc::Receiver<In>,
    pub bytes: Arc<Bytes>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Where this computer's key is kept: the current app's place (the same computer is the
/// same member in either app), or `KRAYUMI_SHARE_DIR` (checks).
pub fn share_dir() -> Option<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("KRAYUMI_SHARE_DIR") {
        return Some(d.into());
    }
    // (the current app's data folder, wherever the system keeps it: `crate::paths`)
    Some(crate::paths::current_app_data_dir()?.join("share"))
}

/// This computer's key (`KRAYUMI_SHARE_PROFILE` picks another, to try two apps on one
/// computer), as the current app keeps it.
pub fn identity() -> Result<Identity, String> {
    let file = match std::env::var("KRAYUMI_SHARE_PROFILE") {
        Ok(p) if !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()) => {
            format!("key-{p}")
        }
        _ => "key".into(),
    };
    let dir = share_dir().ok_or("There's no place to keep this computer's key.")?;
    Identity::load_or_create(&dir.join(file)).map_err(|e| e.to_string())
}

/// The relays: `KRAYUMI_RELAY` (comma-separated URLs, or `off`: same network only), else
/// Settings' own relay (`own`), else iroh's public ones, as the current app. Checks always
/// run with none (`offline`: loopback only, never a public relay).
pub fn relays(offline: bool, own: &str) -> Relays {
    if offline {
        return Relays::Off;
    }
    match std::env::var("KRAYUMI_RELAY") {
        Ok(v) if v.trim() == "off" => Relays::Off,
        Ok(v) if !v.trim().is_empty() => {
            Relays::Custom(v.split(',').map(|s| s.trim().to_string()).collect())
        }
        _ => match clean_relay(own) {
            Some(r) => Relays::Custom(vec![r]),
            None => Relays::Iroh,
        },
    }
}

/// A relay's address as the person typed it, cleaned (the current app's `cleanRelay`):
/// https only, a host with a dot, its origin ("https://relay.example.com"); None otherwise.
pub fn clean_relay(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let rest = match t.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return None,
        None => t,
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.rsplit('@').next().unwrap_or("");
    let (name, port) = match host.split_once(':') {
        Some((n, p)) => (n, Some(p)),
        None => (host, None),
    };
    // (a port is a number to 65535; https's own, or none, isn't written)
    let port = match port {
        None | Some("") => None,
        Some(p) => match p.parse::<u16>() {
            Ok(443) => None,
            Ok(n) if p.bytes().all(|b| b.is_ascii_digit()) => Some(n),
            _ => return None,
        },
    };
    if !name.contains('.') || name.starts_with('.') || name.ends_with('.') {
        return None;
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return None;
    }
    let name = name.to_ascii_lowercase();
    Some(match port {
        Some(p) => format!("https://{name}:{p}"),
        None => format!("https://{name}"),
    })
}

/// The invite code in pasted text, short (`7M4P-K2QX`) or whole (`pp1-…`); anything around
/// it is dropped.
pub fn clean_invite(text: &str) -> Option<String> {
    let Some(i) = text.find("pp1-") else {
        return krayumi_share::clean_short(text);
    };
    let code: String = text[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (code.len() > 4).then_some(code)
}

impl Net {
    /// Hosts, joins or rejoins on a new thread; [`In::Started`] or [`In::Failed`] comes
    /// first. `stamp`: checks put the time each stroke ended on its tiles.
    pub fn start(
        start: Start,
        id: Identity,
        name: String,
        relays: Relays,
        waker: Option<krayumi_window::Waker>,
        stamp: bool,
    ) -> Net {
        let (tx, crx) = tokio::sync::mpsc::unbounded_channel();
        let (itx, rx) = mpsc::channel();
        let bytes = Arc::new(Bytes::default());
        let b = bytes.clone();
        let thread = std::thread::Builder::new()
            .name("together".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .thread_name("together-io")
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = itx.send(In::Failed(e.to_string()));
                        return;
                    }
                };
                let out = Out { tx: itx, waker };
                rt.block_on(run(start, id, name, relays, crx, out, b, stamp));
            })
            .ok();
        let (presence, prx) = mpsc::channel::<Value>();
        let pb = bytes.clone();
        let _ = std::thread::Builder::new()
            .name("together-presence".into())
            .spawn(move || {
                // (ends when the window's side is dropped)
                while let Ok(body) = prx.recv() {
                    let p = pb
                        .presencer
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone();
                    if let Some(p) = p {
                        p.send(body);
                    }
                }
            });
        Net {
            tx,
            presence,
            rx,
            bytes,
            thread,
        }
    }

    pub fn send(&self, c: Cmd) -> bool {
        if let Cmd::Presence(body) = c {
            if self
                .bytes
                .presencer
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_some()
            {
                return self.presence.send(body).is_ok();
            }
            return self.tx.send(Cmd::Presence(body)).is_ok();
        }
        self.tx.send(c).is_ok()
    }

    /// What's come (never waits).
    pub fn try_recv(&self) -> Option<In> {
        self.rx.try_recv().ok()
    }

    /// The next message, waited for at most `d`.
    pub fn recv_timeout(&self, d: Duration) -> Option<In> {
        self.rx.recv_timeout(d).ok()
    }

    /// Leaves: the thread closes the session (waited for at most `wait`; the canvas's
    /// questions meanwhile go unanswered). What to come back with, if it said.
    pub fn leave(mut self, wait: Duration) -> Option<Box<Saved>> {
        let _ = self.tx.send(Cmd::Leave);
        let mut saved = None;
        let until = std::time::Instant::now() + wait;
        loop {
            while let Ok(m) = self.rx.try_recv() {
                if let In::Closed { saved: Some(s), .. } = m {
                    saved = Some(s);
                }
            }
            let done = self.thread.as_ref().is_none_or(|t| t.is_finished());
            if done || std::time::Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if let Some(t) = self.thread.take()
            && t.is_finished()
        {
            let _ = t.join();
        }
        saved
    }
}

struct Out {
    tx: mpsc::Sender<In>,
    waker: Option<krayumi_window::Waker>,
}

impl Out {
    fn send(&self, i: In) -> bool {
        let ok = self.tx.send(i).is_ok();
        if let Some(w) = &self.waker {
            w.wake();
        }
        ok
    }
}

impl Clone for Out {
    fn clone(&self) -> Out {
        Out {
            tx: self.tx.clone(),
            waker: self.waker.clone(),
        }
    }
}

fn info_of(s: &Session) -> Info {
    Info {
        invite: s.invite().encode(),
        code: s.code().borrow().clone(),
        me: s.me().clone(),
        members: s.members(),
        host: s.is_host(),
    }
}

fn now_ns() -> u64 {
    krayumi_window::clock::now_ns()
}

/// Back to a session: whoever of its members is online, or hosting it again (share.rs's
/// `rejoin`).
async fn rejoin(
    id: &Identity,
    saved: &Saved,
    name: &str,
    relays: Relays,
) -> krayumi_share::Result<Session> {
    let mut invite = Invite::decode(&saved.share.code)?;
    for m in &saved.share.members {
        if let Ok(a) = serde_json::from_value::<EndpointAddr>(m.addr.clone())
            && a.id.to_string() != id.id()
            && !invite.addrs.iter().any(|x| x.id == a.id)
        {
            invite.addrs.push(a);
        }
    }
    invite.addrs.retain(|a| a.id.to_string() != id.id());
    if saved.room {
        return super::keep::back_to_room(id, &invite, name, relays).await;
    }
    if !invite.addrs.is_empty()
        && let Ok(Ok(s)) = tokio::time::timeout(
            Duration::from_secs(12),
            Session::join(id, &invite, name, relays.clone()),
        )
        .await
    {
        return Ok(s);
    }
    Session::host_again(id, &invite, name, relays).await
}

/// What `Together` queued: to the session (a native host's snapshot says the project's
/// size and frame too), its notices to the window.
struct Pump {
    out: Out,
    bytes: Arc<Bytes>,
    /// checks: when this app's last stroke ended, put on the tiles it sends
    stamp: bool,
    t_ns: Option<u64>,
}

impl Pump {
    fn flush(&mut self, t: &mut Together, s: &Session, port: &RemotePort) -> bool {
        let size = |v: &Value| v.to_string().len() as u64;
        let mut ok = true;
        let outs = t.take_out();
        wire_log(&outs);
        for o in outs {
            match o {
                TogetherOut::Edit(mut body) => {
                    if self.stamp
                        && let Some(ns) = self.t_ns
                        && body.get("k").and_then(Value::as_str) == Some("tiles")
                    {
                        body["t"] = json!(ns);
                    }
                    self.bytes.sent.fetch_add(size(&body), Ordering::Relaxed);
                    if s.edit(body).is_err() {
                        ok = false;
                    }
                }
                TogetherOut::Direct { to, mut body } => {
                    if body.get("k").and_then(Value::as_str) == Some("snap.begin")
                        && let Some((w, h, f)) = port.doc()
                    {
                        // (a native host's extras: the project's size and frame; the
                        // current app reads none of them)
                        body["w"] = json!(w);
                        body["h"] = json!(h);
                        body["frame"] = json!(f);
                    }
                    self.bytes.sent.fetch_add(size(&body), Ordering::Relaxed);
                    let _ = s.direct(&to, body);
                }
            }
        }
        let mut changed = false;
        for n in t.take_notices() {
            match n {
                Notice::Note(text) => {
                    self.out.send(In::Note(text));
                }
                Notice::Tiles { from } => {
                    self.out.send(In::TilesCame(from));
                }
                Notice::Changed => changed = true,
                Notice::Differed { lid, from } => {
                    self.out.send(In::Mend {
                        lid,
                        from,
                        done: false,
                    });
                }
                Notice::Mended { lid, from } => {
                    self.out.send(In::Mend {
                        lid,
                        from,
                        done: true,
                    });
                }
            }
        }
        if changed {
            self.view(t);
        }
        ok
    }

    fn view(&self, t: &Together) {
        self.out.send(In::Shared(SharedView {
            shared: t.shared.clone(),
            ids: t.ids.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            synced: t.synced(),
            cache_bytes: t.cache_bytes(),
        }));
    }
}

/// Checks: what this app sends, one line each (`KRAYUMI_WIRE_LOG`: where), without the
/// pixels: the kind, layer, drawing, how many tiles, and the timeline's tracks.
fn wire_log(outs: &[TogetherOut]) {
    use std::io::Write;
    let Some(path) = std::env::var_os("KRAYUMI_WIRE_LOG") else {
        return;
    };
    let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    for o in outs {
        let (to, b) = match o {
            TogetherOut::Edit(b) => (None, b),
            TogetherOut::Direct { to, body } => (Some(&to[..12.min(to.len())]), body),
        };
        let n = |k: &str| b.get(k).and_then(Value::as_array).map_or(0, Vec::len);
        let line = json!({
            "to": to, "k": b.get("k"), "lid": b.get("lid"), "did": b.get("did"),
            "set": n("set"), "clear": n("clear"),
            "tl": b.get("tl").map(|t| t["scenes"].as_array().map(|sc| sc.iter().map(|s|
                s["cuts"].as_array().map(|c| c.iter().map(|c| c["tracks"].clone()).collect::<Vec<_>>())
            ).collect::<Vec<_>>())),
            "layers": b.get("layers").map(|l| l.as_array().map(|a| a.iter().map(|x| (x["lid"].clone(), x["name"].clone())).collect::<Vec<_>>())),
            "ns": now_ns(),
        });
        let _ = writeln!(f, "{line}");
    }
}

fn saved_of(t: &Together, s: &Session, everyone: &[Member]) -> Box<Saved> {
    let members: Vec<SavedMember> = everyone
        .iter()
        .map(|m| SavedMember {
            id: m.id.clone(),
            name: m.name.clone(),
            addr: serde_json::to_value(&m.addr).unwrap_or(Value::Null),
        })
        .collect();
    Box::new(Saved {
        share: t.save(&s.invite().encode(), &members),
        room: false,
    })
}

/// Whether how the others are reached differs enough to say so.
fn changed_way(was: Option<Way>, now: Option<Way>) -> bool {
    match (was, now) {
        (Some(a), Some(b)) => {
            a.relay != b.relay || a.rtt.abs_diff(b.rtt) > Duration::from_millis(40)
        }
        (a, b) => a.is_some() != b.is_some(),
    }
}

/// The next pieces of what's big, as far as there's room on the connection: the drawing's
/// tiles first, then reference pictures.
fn send_big(
    t: &mut Together,
    pump: &mut Pump,
    s: &Session,
    port: &RemotePort,
    flow: &mut Flow,
    parts: &mut VecDeque<(String, Value)>,
) {
    if !t.has_to_go() && parts.is_empty() {
        return;
    }
    let me = &s.me().id;
    let others: Vec<String> = s
        .members()
        .into_iter()
        .map(|m| m.id)
        .filter(|id| id != me)
        .collect();
    while flow.room() > 0 {
        let (n, to) = if t.has_to_go() {
            // (no one here: it only goes in the session's record, all at once)
            let room = if others.is_empty() {
                usize::MAX
            } else {
                flow.piece()
            };
            let n = t.trickle(room);
            tokio::task::block_in_place(|| pump.flush(t, s, port));
            (n, others.clone())
        } else if let Some((to, body)) = parts.pop_front() {
            let n = body.to_string().len();
            pump.bytes.sent.fetch_add(n as u64, Ordering::Relaxed);
            let _ = s.direct(&to, body);
            (n, vec![to])
        } else {
            break;
        };
        if n == 0 {
            continue;
        }
        let (n, ask) = flow.sent(n, &to, Instant::now());
        for m in ask {
            let _ = s.direct(&m, json!({"k": "flow", "n": n}));
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    start: Start,
    id: Identity,
    name: String,
    relays: Relays,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<Cmd>,
    out: Out,
    bytes: Arc<Bytes>,
    stamp: bool,
) {
    let (joining, restore) = match &start {
        Start::Host => (false, None),
        Start::Join(_) => (true, None),
        Start::Rejoin(saved) => (false, Some(saved.clone())),
        Start::Keep(_) => (true, None),
    };
    let mut kept = None;
    let s = match &start {
        Start::Host => Session::host(&id, &name, relays).await,
        Start::Join(code) if !code.starts_with("pp1-") => {
            Session::join_short(&id, code, &name, relays).await
        }
        Start::Join(code) => match Invite::decode(code) {
            Ok(inv) => Session::join(&id, &inv, &name, relays).await,
            Err(e) => Err(e),
        },
        Start::Rejoin(saved) => rejoin(&id, saved, &name, relays).await,
        Start::Keep(o) => super::keep::enter(&id, o, &name, relays)
            .await
            .map(|(s, k)| {
                kept = k;
                s
            }),
    };
    let mut s = match s {
        Ok(s) => s,
        Err(e) => {
            out.send(In::Failed(e.to_string()));
            return;
        }
    };
    let mut code = s.code();
    code.mark_unchanged();
    let info = info_of(&s);
    *bytes.presencer.lock().unwrap_or_else(|p| p.into_inner()) = Some(s.presencer());
    if !out.send(In::Started(info.clone())) {
        s.close().await;
        return;
    }
    let asker = out.clone();
    let mut port = RemotePort::new(move |a| asker.send(In::Ask(a)));
    port.bytes = Some(bytes.clone());
    let mut t = Together::new(&info.me.id, &info.me.name);
    if matches!(start, Start::Keep(_)) {
        t.keep_only();
    }
    let mut pump = Pump {
        out: out.clone(),
        bytes: bytes.clone(),
        stamp,
        t_ns: None,
    };
    // everyone who's been in it, to come back to later
    let mut everyone: Vec<Member> = info.members.clone();
    let host = info.members.first().map(|m| m.id.clone());
    tokio::task::block_in_place(|| {
        if let Some(saved) = &restore {
            t.restore(&mut port, &saved.share);
            match &host {
                Some(h) if !info.host => t.rejoin(h),
                _ => t.resume_host(&mut port),
            }
        } else if let Some(k) = kept.take() {
            super::keep::put_back(&mut t, &mut port, k);
        } else if joining {
            // (the project here stays, put aside: hidden and locked, as the current app
            // keeps its own when joining)
            if let Some(h) = &host {
                t.start_join(&mut port, h);
            }
        } else {
            t.start_host(&mut port);
        }
        pump.flush(&mut t, &s, &port);
        pump.view(&t);
    });
    let mut was_synced = t.synced();
    if was_synced {
        out.send(In::Synced(None));
    }
    let size = |v: &Value| v.to_string().len() as u64;
    let mut snap_frame: Option<u32> = None;
    let mut why: Option<String> = None;
    // a room's copy for the disk is wanted
    let mut keep: Option<u64> = None;
    // what couldn't go into a busy canvas is tried again (a stroke ended, …)
    let mut again = tokio::time::interval(Duration::from_millis(30));
    again.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // what's big goes a piece at a time ([`super::flow`]): a picture's tiles, and the
    // pieces of reference pictures (who to, the piece), some still being made smaller
    t.trickle_big(true);
    // (roughly first only by relay)
    t.rough_first(false);
    let mut flow = Flow::default();
    for m in s.members().iter().filter(|m| m.id != s.me().id) {
        let _ = s.direct(&m.id, json!({"k": "flowed", "n": super::flow::HELLO}));
    }
    let mut parts: VecDeque<(String, Value)> = VecDeque::new();
    let mut readying = tokio::task::JoinSet::new();
    let mut way: Option<Way> = None;
    let mut way_at = Instant::now();
    loop {
        tokio::select! {
            _ = again.tick() => {
                flow.tick(Instant::now());
                send_big(&mut t, &mut pump, &s, &port, &mut flow, &mut parts);
                if way_at.elapsed() >= Duration::from_secs(1) {
                    way_at = Instant::now();
                    let now = s.way();
                    if changed_way(way, now) {
                        way = now;
                        if let Some(w) = now {
                            t.rough_first(w.relay);
                            flow.quick(!w.relay);
                        }
                        out.send(In::Way(now));
                    }
                }
                // (a big picture's tiles came, decoded on threads of their own and freed on
                // the window's: what they used goes back to the system once they've stopped)
                if port.untrimmed > 16 << 20
                    && port.put_at.is_some_and(|t| t.elapsed() > Duration::from_millis(300))
                {
                    port.untrimmed = 0;
                    crate::priority::give_back_memory();
                }
                if t.waiting() {
                    tokio::task::block_in_place(|| {
                        t.retry(&mut port);
                        pump.flush(&mut t, &s, &port);
                    });
                }
                // (a room's copy for the disk: asked for until it's whole)
                if let Some(n) = keep {
                    let k = tokio::task::block_in_place(|| {
                        pump.flush(&mut t, &s, &port);
                        super::keep::take_all(&mut t, &mut port, &s, &everyone)
                    });
                    if let Some(k) = k {
                        keep = None;
                        out.send(In::Kept(n, Box::new(k)));
                    }
                }
            }
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break };
                if matches!(cmd, Cmd::Leave) {
                    break;
                }
                match cmd {
                    Cmd::Presence(body) => s.presence(body),
                    Cmd::RawEdit(body) => {
                        let _ = s.edit(body);
                    }
                    Cmd::Notes(body) => {
                        for m in s.members() {
                            if m.id != s.me().id {
                                bytes.sent.fetch_add(size(&body), Ordering::Relaxed);
                                let _ = s.direct(&m.id, body.clone());
                            }
                        }
                    }
                    Cmd::Refs(to, body) | Cmd::Play(to, body) => {
                        for m in s.members() {
                            if m.id != s.me().id && to.as_ref().is_none_or(|t| *t == m.id) {
                                bytes.sent.fetch_add(size(&body), Ordering::Relaxed);
                                let _ = s.direct(&m.id, body.clone());
                            }
                        }
                    }
                    Cmd::PlayPicture(to, key, png) => {
                        let all = crate::shell::engine::games::pictures::parts(&key, &png);
                        for m in to {
                            parts.extend(all.iter().map(|p| (m.clone(), p.clone())));
                        }
                    }
                    Cmd::RefPicture(to, file, px) => {
                        // (made smaller on a thread of its own: a big one takes a while)
                        readying.spawn_blocking(move || {
                            super::refs::parts(&file, px)
                                .into_iter()
                                .map(|p| (to.clone(), p))
                                .collect::<Vec<_>>()
                        });
                    }
                    Cmd::Chat(text) => {
                        for m in s.members() {
                            if m.id != s.me().id {
                                let body = json!({"k": "chat", "text": text});
                                bytes.sent.fetch_add(size(&body), Ordering::Relaxed);
                                let _ = s.direct(&m.id, body);
                            }
                        }
                    }
                    cmd => tokio::task::block_in_place(|| {
                        match cmd {
                            Cmd::Changed { timeline, touched, t_ns } => {
                                if t_ns.is_some() {
                                    pump.t_ns = t_ns;
                                }
                                if timeline {
                                    t.timeline_changed(&mut port);
                                }
                                t.touch(&touched);
                                let known = t.ids.len();
                                t.local_changed(&mut port);
                                // (a layer made here meanwhile, by a paste or an import:
                                // the timeline above went without it, and where its drawing
                                // shows would otherwise come a round trip later, behind all
                                // its pixels)
                                if timeline && t.ids.len() > known {
                                    t.timeline_changed(&mut port);
                                }
                            }
                            Cmd::AddOwnLayer(n) => t.add_own_layer(&n, false),
                            Cmd::DeleteLayer(id) => {
                                let _ = t.delete_layer(&mut port, id);
                            }
                            Cmd::MoveOwn(lid, to) => t.move_own(&lid, to),
                            Cmd::Ask(lid) => t.ask(&lid),
                            Cmd::Grant(lid, to, h) => t.grant(&lid, &to, h),
                            Cmd::Deny(lid, to) => t.deny(&lid, &to),
                            Cmd::Revoke(lid, to) => t.revoke(&lid, &to),
                            Cmd::Check => t.check(&mut port),
                            Cmd::Resync => t.resync(),
                            Cmd::LoseLayer(lid) => t.lose_layer_for_checks(&mut port, &lid),
                            Cmd::Keep(n) => keep = Some(n),
                            _ => {}
                        }
                        if !pump.flush(&mut t, &s, &port) {
                            why = Some("The session has ended.".into());
                        }
                    }),
                }
                if why.is_some() {
                    break;
                }
                send_big(&mut t, &mut pump, &s, &port, &mut flow, &mut parts);
            }
            Ok(()) = code.changed() => {
                out.send(In::Code(code.borrow_and_update().clone()));
            }
            Some(r) = readying.join_next() => {
                parts.extend(r.into_iter().flatten());
                send_big(&mut t, &mut pump, &s, &port, &mut flow, &mut parts);
            }
            ev = s.next_event() => {
                let Some(e) = ev else { break };
                let at_ns = now_ns();
                match e {
                    Event::Edit { seq, from, body } => {
                        bytes.received.fetch_add(size(&body), Ordering::Relaxed);
                        let sent_ns = body.get("t").and_then(Value::as_u64);
                        port.stamp = Some(Stamp { kind: "tiles", from: from.clone(), received_ns: at_ns, sent_ns });
                        tokio::task::block_in_place(|| {
                            t.on_edit(&mut port, seq, &from, &body);
                            pump.flush(&mut t, &s, &port);
                            // (access and asks shown as they are now)
                            if body.get("k").and_then(Value::as_str) != Some("tiles") {
                                pump.view(&t);
                            }
                        });
                        port.stamp = None;
                    }
                    Event::Direct { from, body } => {
                        bytes.received.fetch_add(size(&body), Ordering::Relaxed);
                        if let Some(text) = krayumi_together::chat::chat_text(&body) {
                            out.send(In::Chat { from, text });
                        } else if body.get("k").and_then(Value::as_str) == Some("notes") {
                            out.send(In::Notes(body));
                        } else if body.get("k").and_then(Value::as_str) == Some("flow") {
                            // (a piece of something big came: say so, at once past what's
                            // queued to go, and in the queue should that be lost)
                            let n = body.get("n");
                            s.presence(json!({"flowed": n, "to": from}));
                            let _ = s.direct(&from, json!({"k": "flowed", "n": n}));
                        } else if body.get("k").and_then(Value::as_str) == Some("flowed") {
                            if let Some(n) = body.get("n").and_then(Value::as_u64) {
                                flow.came(&from, n, Instant::now());
                            }
                            send_big(&mut t, &mut pump, &s, &port, &mut flow, &mut parts);
                        } else if crate::shell::engine::games::is_one(&body) {
                            out.send(In::Play(from, body));
                        } else if super::refs::is_one(&body) {
                            out.send(In::Refs(from, body));
                        } else {
                            let k = body.get("k").and_then(Value::as_str).unwrap_or("");
                            if k == "snap.begin" && !t.synced() {
                                // a native host says the project's size and frame
                                let w = body.get("w").and_then(Value::as_u64);
                                let h = body.get("h").and_then(Value::as_u64);
                                if let (Some(w), Some(h)) = (w, h)
                                    && joining
                                    && (1..=16384).contains(&w)
                                    && (1..=16384).contains(&h)
                                    && port.doc().is_some_and(|(cw, ch, _)| (cw, ch) != (w as u32, h as u32))
                                {
                                    tokio::task::block_in_place(|| port.new_doc(Some((w as u32, h as u32))));
                                }
                                snap_frame = body.get("frame").and_then(Value::as_u64).map(|f| f as u32);
                            }
                            port.stamp = Some(Stamp { kind: "snapshot", from: from.clone(), received_ns: at_ns, sent_ns: None });
                            tokio::task::block_in_place(|| {
                                t.on_direct(&mut port, &from, &body);
                                pump.flush(&mut t, &s, &port);
                            });
                            port.stamp = None;
                        }
                    }
                    Event::Presence { from, body } if body.get("flowed").is_some() => {
                        if body.get("to").and_then(Value::as_str) == Some(s.me().id.as_str())
                            && let Some(n) = body.get("flowed").and_then(Value::as_u64)
                        {
                            flow.came(&from, n, Instant::now());
                            send_big(&mut t, &mut pump, &s, &port, &mut flow, &mut parts);
                        }
                    }
                    Event::Presence { from, body } => {
                        out.send(In::Presence { from, body, at_ns });
                    }
                    Event::Joined(m) => {
                        if !everyone.iter().any(|x| x.id == m.id) {
                            everyone.push(m.clone());
                        }
                        let _ = s.direct(&m.id, json!({"k": "flowed", "n": super::flow::HELLO}));
                        out.send(In::Joined(m));
                    }
                    Event::Left { id } => {
                        flow.left(&id);
                        parts.retain(|(to, _)| *to != id);
                        out.send(In::Left(id));
                    }
                    Event::HostChanged { host, members } => {
                        out.send(In::HostChanged {
                            you: host == s.me().id,
                            host,
                            members,
                            invite: s.invite().encode(),
                        });
                    }
                    Event::Closed { reason } => {
                        why = Some(reason);
                        break;
                    }
                }
                if !was_synced && t.synced() {
                    was_synced = true;
                    // (joining went through every drawing once: what it used for that goes
                    // back to the system)
                    crate::priority::give_back_memory();
                    out.send(In::Synced(snap_frame.take()));
                }
            }
        }
    }
    let saved = saved_of(&t, &s, &everyone);
    *bytes.presencer.lock().unwrap_or_else(|p| p.into_inner()) = None;
    out.send(In::Closed {
        why,
        saved: Some(saved),
    });
    s.close().await;
}

#[cfg(test)]
mod tests {
    use super::clean_relay;

    #[test]
    fn a_relay_is_cleaned_as_the_current_app_cleans_it() {
        assert_eq!(clean_relay(""), None);
        assert_eq!(
            clean_relay(" relay.example.com/x?y "),
            Some("https://relay.example.com".into())
        );
        assert_eq!(
            clean_relay("https://Relay.Example.com:8443/"),
            Some("https://relay.example.com:8443".into())
        );
        assert_eq!(clean_relay("http://relay.example.com"), None, "https only");
        assert_eq!(clean_relay("localhost"), None, "a name with a dot");
        assert_eq!(clean_relay("https://bad host.com"), None);
        // (its port as a URL's origin has it: a number, https's own left out)
        assert_eq!(
            clean_relay("relay.example.com:443/x"),
            Some("https://relay.example.com".into())
        );
        assert_eq!(clean_relay("relay.example.com:http"), None);
        assert_eq!(clean_relay("relay.example.com:70000"), None);
        assert_eq!(
            clean_relay("https://me@relay.example.com:8443"),
            Some("https://relay.example.com:8443".into())
        );
    }

    use super::*;

    #[test]
    fn the_short_code_is_what_people_send() {
        let id = Identity::generate();
        let me = Member {
            id: id.id(),
            name: "Ana".into(),
            addr: EndpointAddr::new(id.id().parse().unwrap()),
            badge: false,
        };
        let mut i = Info {
            invite: "pp1-whole".into(),
            code: Code::Coming,
            members: vec![me.clone()],
            me,
            host: true,
        };
        assert_eq!(i.to_send(), None, "nothing to send yet");
        i.code = Code::Short("7M4P-K2QX".into());
        assert_eq!(i.to_send(), Some("7M4P-K2QX"));
        i.code = Code::Long;
        assert_eq!(i.to_send(), Some("pp1-whole"));
    }

    #[test]
    fn invites_are_found_in_pasted_text() {
        assert_eq!(
            clean_invite("join me: pp1-AbC_d-9 thanks").as_deref(),
            Some("pp1-AbC_d-9")
        );
        assert_eq!(
            clean_invite("join me: 7m4p-k2qx!").as_deref(),
            Some("7M4P-K2QX")
        );
        assert_eq!(clean_invite("nothing here"), None);
    }
}
