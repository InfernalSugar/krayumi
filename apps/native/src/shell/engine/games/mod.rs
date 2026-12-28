//! **Games** (S16-T08) played in a live collaboration session ([`super::together`]), on a
//! canvas of their own: people join with the same code. One lobby, five games ([`Kind`]):
//! Sketch It, Battle, Telephone, Spy and Memory.
//!
//! - The **host's app** runs the game ([`rules::Game`]): it deals the words, keeps the time,
//!   counts guesses, votes and points, and tells everyone how things stand
//!   ([`rules::View`]). What's only for one person (their word, that they're the spy) goes
//!   to their app alone ([`rules::Secret`]).
//! - Messages go straight from app to app (`play`, [`is_one`]). An app says `hi` when it
//!   hears of a game, and is a player from then on: an older Krayumi never does.
//! - **The host leaving** hands the game over with the session: whoever's host next carries
//!   on from what everyone knew ([`rules::Game::carry_on`]).
//! - Everyone draws on their own layers, cleared whenever a blank page is wanted
//!   ([`rules::View::page`]), and only whoever's turn it is can draw ([`may_draw`]).
//! - In Battle and Telephone the canvas is **private** ([`rules::View::private`]): the
//!   session shares nothing of it, and the drawings go round as pictures ([`pictures`]).
//!
//! It trusts the people playing, as the session itself does: it's for friends with a code.

mod battle;
pub mod memory;
pub mod pictures;
pub mod rules;
mod spy;
mod telephone;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Engine;
use super::together::net::Cmd;
use crate::state::{Action, State, Tool};
use pictures::Pic;
use rules::{Game, Heard, Kind, Phase, Secret, View};

pub mod ops {
    /// the first word (again, once it's over)
    pub const START: &str = "Game: start";
    pub const GUESS: &str = "Game: guess";
    pub const LEAVE: &str = "Game: leave";
    /// + which of the words offered
    pub const PICK: &str = "Game: pick ";
    /// finished before the time (a stroke submitted, a drawing passed on)
    pub const DONE: &str = "Game: done";
    /// + a drawing's number, or a player's id
    pub const VOTE: &str = "Game: vote ";
    /// from the end of one, back to picking another
    pub const LOBBY: &str = "Game: lobby";
    /// + what ("kind", "rounds", "secs", "choices"), a space, which one
    pub const SET: &str = "Game: set ";
}

/// The canvas it's played on.
pub const CANVAS: (u32, u32) = (1280, 800);
/// Lines of guesses kept.
const LINES: usize = 60;
/// An app that isn't a player yet says hi again this often.
const HI_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// a guess that wasn't it
    Guess,
    /// they have it
    Right,
    /// yours was a letter or so out (only you're told)
    Close,
    /// something about the game
    Note,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub who: String,
    pub text: String,
    pub what: Said,
}

/// What the interface shows and changes ([`State::games`]).
#[derive(Debug, Clone)]
pub struct GamesUi {
    /// the game going on
    pub view: Option<View>,
    /// when its turn ends, on this computer's clock
    pub until: Instant,
    /// what only this person's told
    pub you: Secret,
    /// what they voted for
    pub voted: Option<String>,
    /// Spy: this turn's stroke is on the page
    pub stroke: bool,
    /// the drawings that came, by their key ([`key`])
    pub pics: HashMap<String, Pic>,
    pub guess: String,
    pub lines: Vec<Line>,
    /// a turn to guess in has begun: the guess field takes the keyboard
    pub focus: bool,
}

impl Default for GamesUi {
    fn default() -> GamesUi {
        GamesUi {
            view: None,
            until: Instant::now(),
            you: Secret::default(),
            voted: None,
            stroke: false,
            pics: HashMap::new(),
            guess: String::new(),
            lines: Vec::new(),
            focus: false,
        }
    }
}

impl GamesUi {
    fn line(&mut self, who: &str, text: &str, what: Said) {
        self.lines.push(Line {
            who: who.into(),
            text: text.into(),
            what,
        });
        let over = self.lines.len().saturating_sub(LINES);
        self.lines.drain(..over);
    }
}

/// The engine's share.
#[derive(Default)]
pub struct Games {
    /// a game was asked for: it opens once the session's up
    pub wanted: bool,
    /// one's going on in the session
    on: bool,
    /// the game itself, in the host's app
    pub game: Option<Game>,
    /// who was in the session when everyone was last told
    members: Vec<String>,
    /// the page this app's canvas was last cleared for
    cleared: u32,
    /// the turn this app sent its drawing in, and the one it said it has the last one's in
    sent: u32,
    readied: u32,
    /// Battle: the vote everyone was sent the drawings of
    dealt: u32,
    coming: pictures::Coming,
    /// the drawings the vote is on, by who drew them (the host's app)
    came: HashMap<String, Pic>,
    /// others' layers out of sight while the canvas is private
    hidden: Vec<u32>,
    hi_at: Option<Instant>,
    /// the host, while it's someone else: gone if this app takes over
    host: Option<String>,
}

/// Whether a direct message is about the game.
pub fn is_one(v: &Value) -> bool {
    v.get("k").and_then(Value::as_str) == Some("play")
}

fn me(s: &State) -> Option<String> {
    s.together.info.as_ref().map(|i| i.me.id.clone())
}

/// A drawing's key: Telephone's by its step, Battle's by its turn and number.
pub fn key(v: &View, n: usize) -> String {
    if matches!(v.kind, Kind::Battle | Kind::Memory) {
        format!("{}-{}-{n}", v.game, v.turn)
    } else {
        format!("{}-{n}", v.game)
    }
}

/// It's this person's turn to draw (in Battle and Memory, everyone's).
pub fn my_turn(s: &State) -> bool {
    let (Some(v), Some(me)) = (&s.games.view, me(s)) else {
        return false;
    };
    v.phase == Phase::Drawing
        && if matches!(v.kind, Kind::Battle | Kind::Memory) {
            v.player(&me)
                .is_some_and(|p| p.here && !p.done && !p.sits && !p.out)
        } else {
            v.drawer == me
        }
}

/// A press on the canvas may draw: their turn, and in Spy their one stroke not made yet,
/// with the brush.
pub fn may_draw(s: &State) -> bool {
    let Some(v) = &s.games.view else {
        return true;
    };
    my_turn(s) && (v.kind != Kind::Spy || (!s.games.stroke && s.tool == Tool::Brush))
}

fn spy(s: &State) -> bool {
    s.games.view.as_ref().is_some_and(|v| v.kind == Kind::Spy)
}

/// A press on the canvas is over: in Spy, that was the stroke.
pub fn pressed(s: &mut State) {
    if spy(s) && my_turn(s) {
        s.games.stroke = true;
    }
}

/// Whether an action would draw out of turn (or, in Spy, more than a stroke).
pub fn refuses(s: &State, a: &Action) -> bool {
    if s.games.view.is_none() {
        return false;
    }
    match a {
        // (one page, one layer each)
        Action::NewLayer => true,
        // (the stroke can be taken back and made again until it's submitted)
        Action::Undo => !my_turn(s) || (spy(s) && !s.games.stroke),
        Action::Redo => !my_turn(s) || spy(s),
        Action::Other(n) => {
            matches!(n.as_str(), "Paste" | "Paste in place" | "Cut" | "Clear")
                && (!my_turn(s) || spy(s))
                // (asking for the others' layers again would show what's private)
                || (n == super::together::ops::RESYNC
                    && s.games.view.as_ref().is_some_and(View::private))
        }
        _ => false,
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

/// Something this person did, to the host's app (this one, or theirs).
fn tell_host(e: &mut Engine, s: &mut State, mut v: Value) {
    v["k"] = json!("play");
    if e.games.game.is_some() {
        if let Some(id) = me(s) {
            asked(e, s, &id, &v);
        }
    } else if let Some(host) = e.together.host_id.clone() {
        e.together.send(Cmd::Play(Some(host), v));
    }
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let now = Instant::now();
    match name {
        ops::START => {
            if e.games.game.as_mut().is_some_and(|g| g.start(now)) {
                publish(e, s, now);
            }
        }
        ops::LOBBY => {
            if e.games.game.as_mut().is_some_and(Game::lobby) {
                publish(e, s, now);
            }
        }
        ops::GUESS => {
            let text = short(&s.games.guess);
            s.games.guess.clear();
            if !text.is_empty() {
                tell_host(e, s, json!({"m": "guess", "text": text}));
            }
        }
        ops::DONE => {
            if e.is_stroking() || (spy(s) && !s.games.stroke) {
                return true;
            }
            tell_host(e, s, json!({"m": "done"}));
        }
        ops::LEAVE => {
            super::together::leave(e, s, None);
            over(e, s);
            // (a game's canvas isn't work to save, or to come back to)
            e.together.saved = None;
            s.together.can_rejoin = false;
            nothing_to_save(e, s);
            s.home.show_from_studio();
        }
        n => {
            if let Some(i) = n.strip_prefix(ops::PICK) {
                tell_host(e, s, json!({"m": "pick", "i": i.parse::<u64>().ok()}));
            } else if let Some(to) = n.strip_prefix(ops::VOTE) {
                s.games.voted = Some(to.to_string());
                tell_host(e, s, json!({"m": "vote", "for": to}));
            } else if let Some((what, i)) = n
                .strip_prefix(ops::SET)
                .and_then(|x| x.split_once(' '))
                .and_then(|(w, i)| Some((w, i.parse().ok()?)))
            {
                if e.games.game.as_mut().is_some_and(|g| g.set(what, i)) {
                    publish(e, s, now);
                }
            } else {
                return false;
            }
        }
    }
    true
}

/// Text from someone, no longer than it may be.
fn short(t: &str) -> String {
    t.trim().chars().take(rules::MOST_CHARS).collect()
}

/// What a player did, in the host's app. Whether something shows.
fn asked(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let now = Instant::now();
    let name = s.together.member_name(from);
    let Some(g) = e.games.game.as_mut() else {
        return false;
    };
    let news = match v["m"].as_str().unwrap_or("") {
        "hi" => g.view.players.len() < 64 && g.join(from, &name),
        "pick" => v["i"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .is_some_and(|i| g.pick(from, i, now)),
        "done" => g.done(from, now),
        "ready" => g.ready(from, now),
        "vote" => v["for"].as_str().is_some_and(|x| g.vote(from, x, now)),
        "guess" => {
            let text = short(v["text"].as_str().unwrap_or(""));
            if g.view.phase == Phase::Naming && g.view.drawer == from {
                g.name(from, &text, now)
            } else {
                hear(e, s, from, &text);
                return true;
            }
        }
        _ => false,
    };
    if news {
        publish(e, s, now);
    }
    news
}

/// The game's away.
fn over(e: &mut Engine, s: &mut State) {
    if e.together.private {
        in_sight(e);
        e.together.private = false;
    }
    e.games = Games::default();
    s.games = GamesUi::default();
}

/// A guess, in the host's app.
fn hear(e: &mut Engine, s: &mut State, from: &str, text: &str) {
    let now = Instant::now();
    let Some(g) = e.games.game.as_mut() else {
        return;
    };
    // (in the other games it's only talk)
    let heard = if g.view.kind == Kind::Sketch && g.view.phase == Phase::Drawing {
        g.guess(from, text, now)
    } else if !text.is_empty() && g.view.player(from).is_some_and(|p| p.here) {
        Heard::Wrong
    } else {
        Heard::Nothing
    };
    let (what, text) = match heard {
        Heard::Nothing => return,
        Heard::Wrong => ("guess", text),
        // (the word itself isn't said: the others are still guessing)
        Heard::Right => ("right", ""),
        Heard::Close => ("close", text),
    };
    let who = s.together.member_name(from);
    let v = json!({"k": "play", "m": "said", "who": who, "what": what, "text": text});
    let mine = me(s).as_deref() == Some(from);
    if heard == Heard::Close {
        if mine {
            said(s, &v);
        } else {
            e.together.send(Cmd::Play(Some(from.into()), v));
        }
        return;
    }
    said(s, &v);
    e.together.send(Cmd::Play(None, v));
    if heard == Heard::Right {
        publish(e, s, now);
    }
}

fn said(s: &mut State, v: &Value) {
    let what = match v["what"].as_str() {
        Some("guess") => Said::Guess,
        Some("right") => Said::Right,
        Some("close") => Said::Close,
        _ => return,
    };
    let text: String = v["text"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(rules::MOST_CHARS)
        .collect();
    let who = rules::name_of(v["who"].as_str().unwrap_or(""));
    s.games.line(&who, &text, what);
}

/// Everyone's told how things stand, and each what's only for them.
fn publish(e: &mut Engine, s: &mut State, now: Instant) {
    let Some(g) = &e.games.game else {
        return;
    };
    let v = g.seen(now);
    let mine = me(s);
    // (their own first: nobody's left wondering what to draw)
    for p in v.players.iter().filter(|p| p.here) {
        let you = g.secret(&p.id);
        if mine.as_ref() == Some(&p.id) {
            s.games.you = you;
        } else {
            e.together.send(Cmd::Play(
                Some(p.id.clone()),
                json!({"k": "play", "m": "you", "v": you}),
            ));
        }
    }
    e.together.send(Cmd::Play(
        None,
        json!({"k": "play", "m": "state", "v": v.json()}),
    ));
    see(s, v, now);
}

/// How things stand now, shown.
fn see(s: &mut State, v: View, now: Instant) {
    let x = &mut s.games;
    // (a turn at drawing: it begins once the word's picked, or the drawing's there)
    let was = x.view.as_ref().map(|o| (o.phase, o.turn, o.game));
    x.until = now + Duration::from_millis(v.left);
    let begins = v.phase == Phase::Drawing && was != Some((v.phase, v.turn, v.game));
    if was.is_none_or(|w| w.2 != v.game) {
        // (another game: nothing of the last one)
        x.pics.clear();
        x.lines.clear();
    }
    if was.is_none_or(|w| w.0 != v.phase) {
        // (Memory's bets are made while the others look and draw)
        if v.kind != Kind::Memory || v.phase == Phase::Shown {
            x.voted = None;
        }
        x.focus = v.phase == Phase::Naming;
    }
    let who = v
        .player(&v.drawer)
        .map_or_else(String::new, |p| p.name.clone());
    let kind = v.kind;
    if begins {
        x.stroke = false;
        if kind == Kind::Sketch {
            x.guess.clear();
        }
        if !matches!(kind, Kind::Battle | Kind::Memory) {
            x.line("", &format!("{who} is drawing"), Said::Note);
        }
    }
    x.view = Some(v);
    if begins {
        let mine = my_turn(s);
        s.games.focus = !mine && kind == Kind::Sketch;
        // (the whole page, whatever was zoomed into)
        s.home.fit_view = true;
        if mine {
            s.tool = Tool::Brush;
        }
        // (Spy: each one's strokes in their own colour)
        if mine
            && kind == Kind::Spy
            && let (Some(v), Some(id)) = (&s.games.view, me(s))
        {
            s.colour = colour_of(v, &id);
        }
    }
}

/// A player's colour: by their place among the players, so no two of the first eight share
/// one.
pub fn colour_of(v: &View, id: &str) -> [f32; 4] {
    const C: [u32; 8] = [
        0xe4572e, 0x2e86ab, 0x2a9d8f, 0x7b2cbf, 0xef8a17, 0xc9184a, 0x3a5a40, 0x8d6e63,
    ];
    let i = v.players.iter().position(|p| p.id == id).unwrap_or(0);
    krayumi_ui::theme::hex(C[i % C.len()])
}

/// A message about the game. Whether something shows.
pub fn take(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let m = v["m"].as_str().unwrap_or("");
    if e.games.game.is_some() {
        if m != "pic" {
            return asked(e, s, from, v);
        }
        if let Some((_, png)) = e.games.coming.take(from, v)
            && let Some(pic) = pictures::read(png)
        {
            drawing_came(e, s, from, pic);
        }
        return true;
    }
    // (only the host says how the game stands)
    if e.together.host_id.as_deref() != Some(from) {
        return false;
    }
    match m {
        "state" => {
            let Some(view) = View::read(&v["v"]) else {
                return false;
            };
            see(s, view, Instant::now());
        }
        "you" => {
            let mut you: Secret = serde_json::from_value(v["v"].clone()).unwrap_or_default();
            you.word = you.word.map(|w| short(&w));
            you.offers.truncate(rules::CHOICES.len());
            for w in &mut you.offers {
                *w = short(w);
            }
            s.games.you = you;
        }
        "pic" => {
            let Some((key, png)) = e.games.coming.take(from, v) else {
                return false;
            };
            if let Some(pic) = pictures::read(png)
                && s.games.pics.len() < 128
            {
                s.games.pics.insert(key, pic);
            }
        }
        "said" => said(s, v),
        _ => return false,
    }
    true
}

/// Everyone else in the game.
fn others(s: &State) -> Vec<String> {
    let mine = me(s);
    s.games.view.as_ref().map_or_else(Vec::new, |v| {
        v.players
            .iter()
            .filter(|p| p.here && Some(&p.id) != mine.as_ref())
            .map(|p| p.id.clone())
            .collect()
    })
}

/// A player's drawing, in the host's app.
fn drawing_came(e: &mut Engine, s: &mut State, from: &str, pic: Pic) {
    let now = Instant::now();
    let Some(g) = e.games.game.as_mut() else {
        return;
    };
    let (kind, n) = (g.view.kind, g.view.steps.len());
    let score = (kind == Kind::Memory).then(|| {
        // (from the drawing as it came, not the small one that shows)
        let (w, h, px) = pictures::whole(&pic.png).unwrap_or_default();
        let gray = drills::score::to_gray(&px);
        memory::mark(&gray, w as usize, h as usize, g.view.level, g.view.seed)
    });
    // (kept before it counts: the last one in opens the vote)
    let before = e.games.came.insert(from.to_string(), pic.clone());
    let counted = match score {
        Some(n) => g.marked(from, n, now),
        None => g.got(from, now),
    };
    if !counted {
        match before {
            Some(p) => e.games.came.insert(from.to_string(), p),
            None => e.games.came.remove(from),
        };
        return;
    }
    if kind == Kind::Telephone {
        // (to everyone: the next one draws on it, and the rest have it for the end)
        let k = key(&g.view, n);
        e.together
            .send(Cmd::PlayPicture(others(s), k.clone(), pic.png.clone()));
        s.games.pics.insert(k, pic);
    }
    publish(e, s, now);
}

/// Battle's drawings (and Memory's), to everyone, once they're to be seen (the host's app).
fn deal_drawings(e: &mut Engine, s: &mut State) {
    let Some(g) = &e.games.game else {
        return;
    };
    let v = &g.view;
    if !matches!(v.kind, Kind::Battle | Kind::Memory)
        || !matches!(v.phase, Phase::Voting | Phase::Shown)
        || e.games.dealt == v.turn
    {
        return;
    }
    e.games.dealt = v.turn;
    let to = others(s);
    // (Memory's are signed already)
    let by: Vec<String> = if v.kind == Kind::Memory {
        v.entries.iter().map(|x| x.by.clone()).collect()
    } else {
        g.authors().to_vec()
    };
    for (n, id) in by.iter().enumerate() {
        let Some(pic) = e.games.came.get(id).cloned() else {
            continue;
        };
        let k = key(v, n);
        e.together
            .send(Cmd::PlayPicture(to.clone(), k.clone(), pic.png.clone()));
        s.games.pics.insert(k, pic);
    }
    e.games.came.clear();
}

/// This app's canvas as a PNG (smaller when it's only to look at).
fn my_drawing(e: &mut Engine, s: &State, kind: Kind) -> Option<Vec<u8>> {
    if e.is_stroking() {
        return None;
    }
    e.gpu_late_now();
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width(), e.painter.height());
    let to = match kind {
        Kind::Battle | Kind::Memory => (w * 5 / 8, h * 5 / 8),
        _ => (w, h),
    };
    crate::share_links::png_of(e.painter.rgba(), w, h, to.0, to.1)
}

/// The drawings' comings and goings, once a loop.
fn pass_drawings(e: &mut Engine, s: &mut State) -> bool {
    let (Some(v), Some(id)) = (s.games.view.clone(), me(s)) else {
        return false;
    };
    // the time's up (or I'm done): mine goes to the host
    let mine = v.phase == Phase::Handing
        && match v.kind {
            Kind::Battle | Kind::Memory => {
                v.player(&id).is_some_and(|p| p.here && !p.sits && !p.out)
            }
            _ => v.drawer == id,
        };
    if mine && e.games.sent != v.turn {
        e.games.sent = v.turn;
        let png = my_drawing(e, s, v.kind);
        if let Some(png) = png {
            if e.games.game.is_some() {
                if let Some(pic) = pictures::read(png) {
                    drawing_came(e, s, &id, pic);
                }
            } else if let Some(host) = e.together.host_id.clone() {
                e.together
                    .send(Cmd::PlayPicture(vec![host], "mine".into(), Arc::new(png)));
            }
        }
        return true;
    }
    // the last one's drawing, onto my page (blank by now)
    if v.phase == Phase::Getting
        && v.drawer == id
        && e.games.readied != v.turn
        && e.games.cleared == v.page
        && let Some(pic) = v
            .steps
            .len()
            .checked_sub(1)
            .and_then(|n| s.games.pics.get(&key(&v, n)))
        && let Some(px) = pictures::pixels(&pic.png, e.painter.width(), e.painter.height())
    {
        e.games.readied = v.turn;
        let layer = e.painter.active_layer();
        e.painter.replace_layer_rgba(layer, &px, false);
        e.painter.clear_history();
        super::frames::sync(e, s);
        tell_host(e, s, json!({"m": "ready"}));
        return true;
    }
    false
}

/// The canvas out of the others' sight, and theirs out of this one's, or back.
fn keep_private(e: &mut Engine, s: &mut State) {
    let want = s.games.view.as_ref().is_some_and(View::private);
    if want {
        e.together.private = true;
        // (any that came since, too)
        let theirs: Vec<u32> = e
            .painter
            .layers()
            .iter()
            .filter(|l| l.props.visible && !is_mine(e, l.id))
            .map(|l| l.id)
            .collect();
        for id in theirs {
            show(e, id, false);
            e.games.hidden.push(id);
        }
    } else if e.together.private {
        // (nothing of it is left to share when sharing starts again)
        blank(e, s);
        in_sight(e);
        e.together.private = false;
    }
}

fn show(e: &mut Engine, id: u32, on: bool) {
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.visible = on;
        e.painter.set_layer_props(id, p, false);
    }
}

fn in_sight(e: &mut Engine) {
    for id in std::mem::take(&mut e.games.hidden) {
        show(e, id, true);
    }
}

fn is_mine(e: &Engine, id: u32) -> bool {
    e.together
        .lid_of(id)
        .is_some_and(|l| e.together.view.shared.owns(l, &e.together.me))
        && e.together.may_draw(id)
}

/// Once a loop, after the session's own. Whether something changed on screen.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    if !e.together.live() {
        if s.together.busy || !(e.games.wanted || e.games.on) {
            return false;
        }
        // (it couldn't be opened, or the session was lost: the window that says so)
        s.together.open = true;
        if s.games.view.is_some() {
            nothing_to_save(e, s);
        }
        over(e, s);
        return true;
    }
    e.games.on = s.games.view.is_some();
    let Some(info) = s.together.info.clone() else {
        return false;
    };
    let ids: Vec<String> = info.members.iter().map(|m| m.id.clone()).collect();
    let mut news = false;
    if !info.host {
        // (someone else's to run now)
        e.games.game = None;
        e.games.host = e.together.host_id.clone();
    } else if e.games.game.is_none() {
        if std::mem::take(&mut e.games.wanted) {
            let mut g = Game::new(Kind::Sketch, seed());
            g.join(&info.me.id, &info.me.name);
            e.games.game = Some(g);
            news = true;
        } else if let Some(v) = s.games.view.clone() {
            let lost = !matches!(v.phase, Phase::Lobby | Phase::Shown | Phase::Over);
            let mut g = Game::carry_on(v, seed(), now);
            // (only the one who left: the others come over to this app in the next moments)
            let left = e.games.host.take();
            let still: Vec<String> = g
                .view
                .players
                .iter()
                .map(|p| p.id.clone())
                .filter(|id| Some(id) != left.as_ref())
                .collect();
            g.present(&still, now);
            e.games.game = Some(g);
            if lost {
                s.games
                    .line("", "The host left: that turn doesn't count", Said::Note);
            }
            news = true;
        }
    }
    // (just taken over, and the others not here yet: the game waits for them)
    let waits = e.together.alone_since.is_some();
    if let Some(g) = e.games.game.as_mut().filter(|_| !waits) {
        news |= g.present(&ids, now);
        news |= g.tick(now);
        // (someone came: they hear of the game)
        news |= e.games.members != ids;
    }
    if news {
        e.games.members = ids;
        publish(e, s, now);
    }
    let Some(v) = &s.games.view else {
        return news;
    };
    let playing = v.players.iter().any(|p| p.id == info.me.id && p.here);
    let (page, on) = (v.page, v.phase != Phase::Lobby);
    if !info.host && !playing && e.games.hi_at.is_none_or(|t| now >= t + HI_EVERY) {
        e.games.hi_at = Some(now);
        e.together.send(Cmd::Play(
            e.together.host_id.clone(),
            json!({"k": "play", "m": "hi"}),
        ));
    }
    // (a stroke under way when the turn ended goes)
    if !my_turn(s) && e.is_stroking() {
        e.abandon_stroke();
    }
    if e.together.synced() && s.together.synced {
        keep_private(e, s);
        if on && e.games.cleared != page {
            e.games.cleared = page;
            blank(e, s);
            news = true;
        }
        news |= pass_drawings(e, s);
        deal_drawings(e, s);
    }
    if s.project.unsaved && !e.is_stroking() {
        nothing_to_save(e, s);
    }
    news
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    let x = &e.games;
    if let Some(g) = &x.game {
        return g.due().filter(|_| e.together.alone_since.is_none());
    }
    let v = s.games.view.as_ref()?;
    let id = me(s)?;
    let playing = v.players.iter().any(|p| p.id == id && p.here);
    (!playing).then(|| x.hi_at.map_or_else(Instant::now, |t| t + HI_EVERY))
}

/// A game's drawings aren't work: nothing asks to save them.
fn nothing_to_save(e: &mut Engine, s: &mut State) {
    // (the layers as they are now, a session's end unlocking them: else that's a change)
    super::frames::sync(e, s);
    super::files::mark_saved(e, s);
    s.project.unsaved = false;
}

/// This person's own layers cleared (the others clear theirs), and one of them picked.
fn blank(e: &mut Engine, s: &mut State) {
    if e.is_stroking() {
        e.abandon_stroke();
    }
    e.forget_shape(s);
    e.painter.flush();
    let mine: Vec<u32> = e
        .painter
        .layers()
        .iter()
        .map(|l| l.id)
        .filter(|id| is_mine(e, *id))
        .collect();
    let all = vec![255u8; (e.painter.width() * e.painter.height()) as usize];
    for id in &mine {
        super::tools::colour::activate(e, s, *id);
        e.painter.erase_mask(&all);
    }
    // (undo never reaches back into another turn)
    e.painter.clear_history();
}
