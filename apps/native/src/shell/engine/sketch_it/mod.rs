//! **Sketch It** (S16-T08): one person draws the word they were dealt, the others guess it.
//! It's played in a live collaboration session on a canvas of its own ([`super::together`]):
//! people join with the same code, and strokes go round as they always do.
//!
//! - The **host's app** runs the game ([`rules::Game`]): it deals the words, hears the
//!   guesses, counts the points and tells everyone how things stand ([`rules::View`]). Only
//!   the drawer's app is told the word; the others get it once the turn's over.
//! - Messages go straight from app to app (`play`, [`is_one`]). An app says `hi` when it
//!   hears of a game, and is a player from then on: an older Krayumi never does.
//! - **The host leaving** hands the game over with the session: whoever's host next carries
//!   on from what everyone knew ([`rules::Game::carry_on`]).
//! - Each turn, everyone's own layers are cleared, and only the drawer can draw.
//!
//! It trusts the people playing, as the session itself does: it's for friends with a code.

pub mod rules;

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Engine;
use super::together::net::Cmd;
use crate::state::{Action, State, Tool};
use rules::{Game, Heard, Phase, View};

pub mod ops {
    /// the first word (again, once it's over)
    pub const START: &str = "Sketch It: start";
    pub const GUESS: &str = "Sketch It: guess";
    pub const LEAVE: &str = "Sketch It: leave";
    /// + which of the words offered
    pub const PICK: &str = "Sketch It: pick ";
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

/// What the interface shows and changes ([`State::sketch_it`]).
#[derive(Debug, Clone)]
pub struct SketchItUi {
    /// what the host picked, in [`rules::ROUNDS`], [`rules::SECONDS`] and
    /// [`rules::CHOICES`]
    pub rounds: usize,
    pub secs: usize,
    pub choices: usize,
    /// the game going on
    pub view: Option<View>,
    /// when its turn ends, on this computer's clock
    pub until: Instant,
    /// the word dealt to this person
    pub word: Option<String>,
    /// the words this person picks from
    pub offers: Vec<String>,
    pub guess: String,
    pub lines: Vec<Line>,
    /// a turn to guess in has begun: the guess field takes the keyboard
    pub focus: bool,
}

impl Default for SketchItUi {
    fn default() -> SketchItUi {
        SketchItUi {
            rounds: 1,
            secs: 1,
            choices: 2,
            view: None,
            until: Instant::now(),
            word: None,
            offers: Vec::new(),
            guess: String::new(),
            lines: Vec::new(),
            focus: false,
        }
    }
}

impl SketchItUi {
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
pub struct SketchIt {
    /// a game was asked for: it opens once the session's up
    pub wanted: bool,
    /// one's going on in the session
    on: bool,
    /// the game itself, in the host's app
    pub game: Option<Game>,
    /// who was in the session when everyone was last told
    members: Vec<String>,
    /// the turn this app's canvas was last cleared for
    cleared: u32,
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

/// It's this person's turn to draw.
pub fn my_turn(s: &State) -> bool {
    s.sketch_it
        .view
        .as_ref()
        .is_some_and(|v| v.phase == Phase::Drawing && Some(&v.drawer) == me(s).as_ref())
}

/// A game's on and it isn't this person's turn: the canvas is to look at.
pub fn looking(s: &State) -> bool {
    s.sketch_it.view.is_some() && !my_turn(s)
}

/// Whether an action would draw while someone else does.
pub fn refuses(s: &State, a: &Action) -> bool {
    looking(s)
        && match a {
            Action::Undo | Action::Redo | Action::NewLayer => true,
            Action::Other(n) => matches!(n.as_str(), "Paste" | "Paste in place" | "Cut" | "Clear"),
            _ => false,
        }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        ops::START => {
            let now = Instant::now();
            if e.sketch_it.game.as_mut().is_some_and(|g| g.start(now)) {
                s.sketch_it.lines.clear();
                publish(e, s, now);
            }
        }
        ops::GUESS => {
            let text: String = s
                .sketch_it
                .guess
                .trim()
                .chars()
                .take(rules::MOST_CHARS)
                .collect();
            s.sketch_it.guess.clear();
            let (Some(id), false) = (me(s), text.is_empty()) else {
                return true;
            };
            if e.sketch_it.game.is_some() {
                hear(e, s, &id, &text);
            } else if let Some(host) = e.together.host_id.clone() {
                e.together.send(Cmd::Play(
                    Some(host),
                    json!({"k": "play", "m": "guess", "text": text}),
                ));
            }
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
        n if n.starts_with(ops::PICK) => {
            let (Some(id), Ok(i)) = (me(s), n[ops::PICK.len()..].parse::<usize>()) else {
                return true;
            };
            if e.sketch_it.game.is_some() {
                picked(e, s, &id, i);
            } else if let Some(host) = e.together.host_id.clone() {
                e.together.send(Cmd::Play(
                    Some(host),
                    json!({"k": "play", "m": "pick", "i": i}),
                ));
            }
        }
        _ => return false,
    }
    true
}

/// The drawer's word, in the host's app.
fn picked(e: &mut Engine, s: &mut State, from: &str, i: usize) {
    let now = Instant::now();
    if e.sketch_it
        .game
        .as_mut()
        .is_some_and(|g| g.pick(from, i, now))
    {
        publish(e, s, now);
    }
}

/// The game's away.
fn over(e: &mut Engine, s: &mut State) {
    e.sketch_it = SketchIt::default();
    s.sketch_it = SketchItUi {
        rounds: s.sketch_it.rounds,
        secs: s.sketch_it.secs,
        choices: s.sketch_it.choices,
        ..Default::default()
    };
}

/// A guess, in the host's app.
fn hear(e: &mut Engine, s: &mut State, from: &str, text: &str) {
    let now = Instant::now();
    let Some(g) = e.sketch_it.game.as_mut() else {
        return;
    };
    let heard = g.guess(from, text, now);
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
    s.sketch_it.line(&who, &text, what);
}

/// Everyone's told how things stand, and the drawer their word (or the ones to pick from).
fn publish(e: &mut Engine, s: &mut State, now: Instant) {
    let Some(g) = &e.sketch_it.game else {
        return;
    };
    let v = g.seen(now);
    let word = g.word.first().cloned().unwrap_or_default();
    let offers: Vec<String> = g.offers.iter().filter_map(|w| w.first().cloned()).collect();
    if v.phase == Phase::Picking {
        if me(s).as_ref() == Some(&v.drawer) {
            s.sketch_it.offers = offers;
        } else {
            e.together.send(Cmd::Play(
                Some(v.drawer.clone()),
                json!({"k": "play", "m": "offer", "words": offers}),
            ));
        }
    }
    // (the word first: the drawer's never left wondering)
    if v.phase == Phase::Drawing {
        if me(s).as_ref() == Some(&v.drawer) {
            s.sketch_it.word = Some(word);
        } else {
            e.together.send(Cmd::Play(
                Some(v.drawer.clone()),
                json!({"k": "play", "m": "word", "word": word}),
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
    let x = &mut s.sketch_it;
    // (the turn being drawn: it begins once the word's picked)
    let turn = x
        .view
        .as_ref()
        .filter(|o| o.phase == Phase::Drawing)
        .map_or(0, |o| o.turn);
    x.until = now + v.left;
    let new = v.phase == Phase::Drawing && turn != v.turn;
    if v.phase != Phase::Drawing {
        x.word = None;
    }
    if matches!(v.phase, Phase::Lobby | Phase::Shown | Phase::Over)
        || (v.phase == Phase::Drawing && turn != v.turn)
    {
        x.offers.clear();
    }
    if new {
        x.guess.clear();
        let who = v
            .players
            .iter()
            .find(|p| p.id == v.drawer)
            .map_or_else(String::new, |p| p.name.clone());
        x.line("", &format!("{who} is drawing"), Said::Note);
    }
    x.view = Some(v);
    if new {
        let mine = my_turn(s);
        s.sketch_it.focus = !mine;
        // (the whole page, whatever was zoomed into)
        s.home.fit_view = true;
        if mine {
            s.tool = Tool::Brush;
        }
    }
}

/// A message about the game. Whether something shows.
pub fn take(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let m = v["m"].as_str().unwrap_or("");
    if e.sketch_it.game.is_some() {
        match m {
            "hi" => {
                let name = s.together.member_name(from);
                if let Some(g) = e.sketch_it.game.as_mut()
                    && g.view.players.len() < 64
                    && g.join(from, &name)
                {
                    publish(e, s, Instant::now());
                }
            }
            "pick" => {
                let i = v["i"].as_u64().unwrap_or(u64::MAX);
                picked(e, s, from, usize::try_from(i).unwrap_or(usize::MAX));
            }
            "guess" => {
                let text: String = v["text"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .take(rules::MOST_CHARS)
                    .collect();
                hear(e, s, from, &text);
            }
            _ => return false,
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
        "word" => {
            s.sketch_it.word = v["word"]
                .as_str()
                .map(|w| w.chars().take(rules::MOST_CHARS).collect());
        }
        "offer" => {
            s.sketch_it.offers = v["words"]
                .as_array()
                .map(|w| {
                    w.iter()
                        .filter_map(Value::as_str)
                        .take(rules::CHOICES.len())
                        .map(|w| w.chars().take(rules::MOST_CHARS).collect())
                        .collect()
                })
                .unwrap_or_default();
        }
        "said" => said(s, v),
        _ => return false,
    }
    true
}

/// Once a loop, after the session's own. Whether something changed on screen.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    if !e.together.live() {
        if s.together.busy || !(e.sketch_it.wanted || e.sketch_it.on) {
            return false;
        }
        // (it couldn't be opened, or the session was lost: the window that says so)
        s.together.open = true;
        if s.sketch_it.view.is_some() {
            nothing_to_save(e, s);
        }
        over(e, s);
        return true;
    }
    e.sketch_it.on = s.sketch_it.view.is_some();
    let Some(info) = s.together.info.clone() else {
        return false;
    };
    let ids: Vec<String> = info.members.iter().map(|m| m.id.clone()).collect();
    let mut news = false;
    if !info.host {
        // (someone else's to run now)
        e.sketch_it.game = None;
        e.sketch_it.host = e.together.host_id.clone();
    } else if e.sketch_it.game.is_none() {
        if std::mem::take(&mut e.sketch_it.wanted) {
            let ui = &s.sketch_it;
            let mut g = Game::new(
                rules::ROUNDS[ui.rounds.min(rules::ROUNDS.len() - 1)],
                rules::SECONDS[ui.secs.min(rules::SECONDS.len() - 1)],
                rules::CHOICES[ui.choices.min(rules::CHOICES.len() - 1)],
                seed(),
            );
            g.join(&info.me.id, &info.me.name);
            e.sketch_it.game = Some(g);
            news = true;
        } else if let Some(v) = s.sketch_it.view.clone() {
            let lost = matches!(v.phase, Phase::Picking | Phase::Drawing);
            let mut g = Game::carry_on(v, seed(), now);
            // (only the one who left: the others come over to this app in the next moments)
            let left = e.sketch_it.host.take();
            let still: Vec<String> = g
                .view
                .players
                .iter()
                .map(|p| p.id.clone())
                .filter(|id| Some(id) != left.as_ref())
                .collect();
            g.present(&still, now);
            e.sketch_it.game = Some(g);
            if lost {
                s.sketch_it
                    .line("", "The host left: that word doesn't count", Said::Note);
            }
            news = true;
        }
    }
    // (just taken over, and the others not here yet: the game waits for them)
    let waits = e.together.alone_since.is_some();
    if let Some(g) = e.sketch_it.game.as_mut().filter(|_| !waits) {
        news |= g.present(&ids, now);
        news |= g.tick(now);
        // (someone came: they hear of the game)
        news |= e.sketch_it.members != ids;
    }
    if news {
        e.sketch_it.members = ids;
        publish(e, s, now);
    }
    let Some(v) = &s.sketch_it.view else {
        return news;
    };
    let playing = v.players.iter().any(|p| p.id == info.me.id && p.here);
    let (turn, drawing) = (v.turn, v.phase == Phase::Drawing);
    if !info.host && !playing && e.sketch_it.hi_at.is_none_or(|t| now >= t + HI_EVERY) {
        e.sketch_it.hi_at = Some(now);
        e.together.send(Cmd::Play(
            e.together.host_id.clone(),
            json!({"k": "play", "m": "hi"}),
        ));
    }
    // (a new word: a blank page; a stroke under way when the turn ended goes)
    if !my_turn(s) && e.is_stroking() {
        e.abandon_stroke();
    }
    if drawing && e.sketch_it.cleared != turn && e.together.synced() && s.together.synced {
        e.sketch_it.cleared = turn;
        blank(e, s);
        news = true;
    }
    if s.project.unsaved && !e.is_stroking() {
        nothing_to_save(e, s);
    }
    news
}

/// When [`tick`] next has something to do.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    let x = &e.sketch_it;
    if let Some(g) = &x.game {
        return g.due().filter(|_| e.together.alone_since.is_none());
    }
    let v = s.sketch_it.view.as_ref()?;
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
        .filter(|id| {
            e.together
                .lid_of(*id)
                .is_some_and(|l| e.together.view.shared.owns(l, &e.together.me))
                && e.together.may_draw(*id)
        })
        .collect();
    let all = vec![255u8; (e.painter.width() * e.painter.height()) as usize];
    for id in &mine {
        super::tools::colour::activate(e, s, *id);
        e.painter.erase_mask(&all);
    }
    // (undo never reaches back into another turn)
    e.painter.clear_history();
}
