//! The games' rules, on their own: whose turn it is, the word, the time, votes and points.
//! The host's app runs them ([`super`]); nothing here knows of the canvas or the network.
//! What they share is here, with Sketch It's; the others' are in [`super::battle`],
//! [`super::telephone`], [`super::spy`], [`super::memory`], [`super::copycat`] (Copycat and
//! Blind Guide), [`super::chain`] (Mashup and Flipbook) and [`super::finish`]; Sketch It in
//! two teams in [`super::teams`], Battle's silly rules in [`super::twist`].
//!
//! **Sketch It:**
//! - One **round** is everyone drawing once, in the order they came.
//! - Whoever draws **picks** one of a few words first ([`CHOICES`]; with one, it's dealt).
//! - **Hints:** letters of the word show as the time runs out ([`hint_times`]).
//! - **Guessing** right first is worth the most, each one after that less ([`place_points`]).
//! - **Drawing** is worth more the sooner each person gets it ([`quick_points`], averaged
//!   over the guessers, so it's as good with three players as with ten).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::chain::Page;
use super::twist::Twist;

/// How long the word shows after a turn.
pub const SHOW: Duration = Duration::from_secs(6);
/// How long the apps have to send their drawings once the time's up.
pub const HAND: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Sketch,
    Battle,
    Telephone,
    Spy,
    Memory,
    Copycat,
    Mashup,
    Flipbook,
    Guide,
    Finish,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Sketch,
        Kind::Battle,
        Kind::Telephone,
        Kind::Spy,
        Kind::Memory,
        Kind::Copycat,
        Kind::Mashup,
        Kind::Flipbook,
        Kind::Guide,
        Kind::Finish,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Sketch => "Sketch It",
            Kind::Battle => "Battle",
            Kind::Telephone => "Telephone",
            Kind::Spy => "Spy",
            Kind::Memory => "Memory",
            Kind::Copycat => "Copycat",
            Kind::Mashup => "Mashup",
            Kind::Flipbook => "Flipbook",
            Kind::Guide => "Blind Guide",
            Kind::Finish => "Finish It",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Sketch => "One draws a word, the others race to guess it.",
            Kind::Battle => "Everyone draws the same prompt. Vote for the best.",
            Kind::Telephone => "Draw, pass it on, and see what became of the word.",
            Kind::Spy => "A stroke at a time. One of you doesn't know the word.",
            Kind::Memory => "Draw what you saw. The least like it is out.",
            Kind::Copycat => "Everyone copies one picture. The closest wins.",
            Kind::Mashup => "A head, a body, legs: each drawn by someone else.",
            Kind::Flipbook => "Draw the next frame, then watch them all move.",
            Kind::Guide => "One describes a picture, the others draw it unseen.",
            Kind::Finish => "Turn the same squiggle into something. Then vote.",
        }
    }

    /// The fewest who can play it.
    pub fn fewest(self) -> usize {
        if self == Kind::Spy { 3 } else { 2 }
    }

    /// How many rounds the host picks from (in Memory: lives; in Flipbook: frames;
    /// Telephone and Mashup: just the one).
    pub fn rounds(self) -> &'static [u32] {
        match self {
            Kind::Sketch | Kind::Battle | Kind::Copycat | Kind::Finish => &[1, 2, 3, 5],
            Kind::Telephone => &[1],
            Kind::Spy => &[1, 2, 3, 5],
            Kind::Memory | Kind::Guide => &[1, 2, 3],
            // (a head, a body and legs)
            Kind::Mashup => &[3],
            Kind::Flipbook => &[4, 6, 8, 12],
        }
    }

    /// Seconds to draw: what the host picks from.
    pub fn seconds(self) -> &'static [u32] {
        match self {
            Kind::Sketch => &[60, 80, 100, 120],
            Kind::Battle => &[60, 120, 180, 300],
            Kind::Telephone => &[10, 20, 30, 45, 60],
            Kind::Spy => &[15, 30, 45, 60],
            Kind::Memory => &[20, 30, 45, 60],
            Kind::Copycat => &[30, 60, 90, 120],
            Kind::Mashup => &[30, 60, 90, 120],
            Kind::Flipbook => &[15, 30, 45, 60],
            Kind::Guide => &[60, 90, 120, 180],
            Kind::Finish => &[30, 60, 90, 120],
        }
    }

    /// Rounds and seconds, unless changed.
    pub fn usual(self) -> (u32, u32) {
        match self {
            Kind::Sketch => (2, 80),
            Kind::Battle => (2, 120),
            Kind::Telephone => (1, 20),
            Kind::Spy => (3, 30),
            Kind::Memory => (1, 30),
            Kind::Copycat => (3, 60),
            Kind::Mashup => (3, 60),
            Kind::Flipbook => (6, 30),
            Kind::Guide => (1, 120),
            Kind::Finish => (2, 60),
        }
    }

    /// It's drawn from a picture: a photo, or (the host's choice) a line picture.
    pub fn photos(self) -> bool {
        matches!(self, Kind::Memory | Kind::Copycat | Kind::Guide)
    }

    /// Each one's drawing stays on their own screen until it's shown.
    pub fn private(self) -> bool {
        !matches!(self, Kind::Sketch | Kind::Spy)
    }

    /// Everyone draws at once (but a guide), rather than one after another.
    pub fn at_once(self) -> bool {
        !matches!(self, Kind::Sketch | Kind::Telephone | Kind::Spy)
    }

    /// The game has a switch of its own: Battle's silly rules, Sketch It's teams.
    pub fn extra(self) -> Option<&'static str> {
        match self {
            Kind::Battle => Some("Silly rules"),
            Kind::Sketch => Some("Two teams"),
            _ => None,
        }
    }
}

/// How many words the drawer picks from, and how long they have (then one's picked for them).
pub const CHOICES: [u32; 5] = [1, 2, 3, 4, 5];
/// Spy: strokes each in a round, what the host picks from.
pub const STROKES: [u32; 5] = [1, 2, 3, 4, 5];
pub const PICK: Duration = Duration::from_secs(15);
/// The longest guess or name taken from someone else's app.
pub const MOST_CHARS: usize = 48;
/// The longest a picture's credit is.
pub const MOST_CREDIT: usize = 160;
/// The longest thing said (a guide has more to say than a guess).
pub const MOST_SAID: usize = 160;

/// Points for guessing right `place`th (0: first): 500, 400, 320… never none.
pub fn place_points(place: usize) -> u32 {
    let p = 500.0 * 0.8f64.powi(place.min(40) as i32);
    (((p / 5.0).round() * 5.0) as u32).max(5)
}

/// The drawer's points for one guesser who got it with this much of the time left (0 to 1).
pub fn quick_points(left: f32) -> f32 {
    100.0 + 400.0 * left.clamp(0.0, 1.0)
}

/// Every word, each with the other ways to say it.
pub fn words() -> Vec<Vec<&'static str>> {
    include_str!("words.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .flat_map(|l| l.split(','))
        .map(|w| {
            w.split('|')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// A guess as it's compared: letters and digits only, without accents or "a", "an", "the".
pub(super) fn plain(text: &str) -> String {
    let low = text.to_lowercase();
    let mut words: Vec<&str> = low.split_whitespace().collect();
    if words.len() > 1 && matches!(words[0], "a" | "an" | "the") {
        words.remove(0);
    }
    words
        .concat()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// How many letters apart two words are (added, left out or changed).
fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != *y))
                .min(up + 1)
                .min(row[j] + 1);
            diagonal = up;
        }
    }
    row[b.len()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Right,
    /// a letter or so out
    Close,
    Wrong,
}

/// Whether `guess` is the word dealt (any way to say it; its plural is fine too).
pub fn fits(guess: &str, word: &[String]) -> Fit {
    let g = plain(guess);
    if g.is_empty() {
        return Fit::Wrong;
    }
    let mut close = false;
    for w in word.iter().map(|w| plain(w)) {
        let plural = |a: &str, b: &str| {
            a.strip_prefix(b)
                .is_some_and(|end| end == "s" || end == "es")
        };
        if g == w || plural(&g, &w) || plural(&w, &g) {
            return Fit::Right;
        }
        let far = apart(&g, &w);
        let n = w.chars().count();
        // (the word inside a sentence: not taken, or a list of animals would do, but not
        // shown to the others either)
        close |= (n >= 4 && far == 1) || (n >= 8 && far == 2) || (n >= 3 && g.contains(&w));
    }
    if close { Fit::Close } else { Fit::Wrong }
}

/// The word with its letters hidden, as the guessers see it (spaces and hyphens show).
pub fn hidden(word: &str) -> String {
    word.chars()
        .map(|c| if c.is_alphanumeric() { '_' } else { c })
        .collect()
}

/// When letters show, as parts of the time left, for a word of so many: none for the
/// shortest, up to three for a long one, between 40 % and 10 % left.
pub fn hint_times(letters: usize) -> Vec<f32> {
    match letters {
        0..=2 => vec![],
        3..=4 => vec![0.3],
        5..=7 => vec![0.4, 0.15],
        _ => vec![0.4, 0.25, 0.1],
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// waiting for people, and for the host to pick a game
    #[default]
    Lobby,
    /// Sketch It: the drawer picks their word
    Picking,
    /// Memory: the picture shows
    Looking,
    Drawing,
    /// the time's up: the drawings go to the host
    Handing,
    /// Telephone: the drawing goes to the next one; games with a photo: it's on its way
    Getting,
    Voting,
    /// one person says what the word was (Telephone's last, a spy found out)
    Naming,
    /// the turn's (or the vote's) result
    Shown,
    /// Telephone: every step, one by one
    Reveal,
    Over,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub score: u32,
    /// this turn: the place they guessed in, or their drawing came in (0: first)
    pub place: Option<u32>,
    /// this turn's points
    pub gain: u32,
    /// has drawn this round
    pub drew: bool,
    /// still in the session
    pub here: bool,
    /// what's waited for now is in: finished drawing, sent it, voted
    pub done: bool,
    /// votes for them
    pub votes: u32,
    /// only watches this game (came in the middle of it), or this turn
    pub sits: bool,
    /// Memory: lives left, and out of it (or never in it)
    pub lives: u32,
    pub out: bool,
    /// Sketch It in two teams: which (0 or 1)
    pub team: u32,
}

/// Battle: a drawing in the vote, whose it is once that's over. Memory: a drawing and its
/// score.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub by: String,
    pub votes: u32,
}

/// What only one person's told.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Secret {
    pub word: Option<String>,
    /// words to pick from
    pub offers: Vec<String>,
    /// they're the spy
    pub spy: bool,
    /// Battle: which of the drawings is theirs
    pub yours: Option<u32>,
    /// Blind Guide: which picture the guide describes, and (a photo) who made it
    pub seed: Option<u32>,
    pub credit: String,
}

/// The game as everyone sees it: nothing secret in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub kind: Kind,
    pub phase: Phase,
    /// in the order they came
    pub players: Vec<Player>,
    pub round: u32,
    pub rounds: u32,
    /// seconds to draw
    pub secs: u32,
    /// words to pick from
    pub choices: u32,
    /// counts up with every game started
    pub game: u32,
    /// counts up with every turn
    pub turn: u32,
    /// counts up when a blank page is wanted
    pub page: u32,
    pub drawer: String,
    /// Sketch It in two teams: the second team's
    pub drawer2: String,
    /// Battle: silly rules; Sketch It: two teams
    pub extra: bool,
    /// Battle: this round's silly rule
    pub twist: Twist,
    /// Mashup, Flipbook: every drawing there is so far
    pub pages: Vec<Page>,
    /// Sketch It: the word hidden (but for its hints); Battle: the prompt; else nothing,
    /// until it can be told
    pub word: String,
    /// what's left of this turn, when this was said (ms)
    pub left: u64,
    /// words that came up already (the next host doesn't deal them again)
    pub used: Vec<String>,
    pub entries: Vec<Entry>,
    /// Telephone: who drew each drawing, in order; which of them shows (or who's on, of all)
    pub steps: Vec<String>,
    pub step: u32,
    /// what the last one (or the spy) said the word was
    pub said: String,
    /// Spy, once it's over
    pub spy: String,
    pub caught: bool,
    pub spy_won: bool,
    /// Memory, Copycat, Blind Guide: how hard this round's picture is, and which it is
    /// (Blind Guide: once it's over; Finish It: which squiggle). Memory: who lost a life
    pub level: u32,
    pub seed: u32,
    pub loser: String,
    /// Memory, Copycat, Blind Guide: drawn from photos; this round's, by the key it's sent
    /// with (empty: a line picture), who made it (Blind Guide: once it's over), and once
    /// it's over what it was
    pub photos: bool,
    pub photo: String,
    pub credit: String,
    pub picture: String,
    /// Spy: strokes each in a round, and which of them it is
    pub strokes: u32,
    pub pass: u32,
    /// it ended before its end (the host left with the word)
    pub stopped: bool,
}

impl View {
    pub fn json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// As another app sent it (none: not one; long things cut).
    pub fn read(v: &Value) -> Option<View> {
        let mut x: View = serde_json::from_value(v.clone()).ok()?;
        let cut = |s: &mut String, n: usize| {
            if s.chars().count() > n {
                *s = s.chars().take(n).collect();
            }
        };
        x.players.truncate(64);
        for p in &mut x.players {
            cut(&mut p.id, 128);
            p.name = name_of(&p.name);
        }
        x.entries.truncate(64);
        x.steps.truncate(64);
        x.pages.truncate(1024);
        for p in &mut x.pages {
            cut(&mut p.by, 128);
        }
        for id in &mut x.steps {
            cut(id, 128);
        }
        x.used.truncate(2000);
        for w in &mut x.used {
            cut(w, MOST_CHARS);
        }
        cut(&mut x.word, MOST_CHARS);
        cut(&mut x.said, MOST_CHARS);
        cut(&mut x.drawer, 128);
        cut(&mut x.drawer2, 128);
        cut(&mut x.spy, 128);
        cut(&mut x.loser, 128);
        cut(&mut x.photo, 64);
        cut(&mut x.credit, MOST_CREDIT);
        cut(&mut x.picture, MOST_CHARS * 3);
        x.strokes = x.strokes.min(20);
        x.rounds = x.rounds.clamp(1, 20);
        x.secs = x.secs.clamp(5, 600);
        x.choices = x.choices.clamp(1, CHOICES.len() as u32);
        x.left = x.left.min(600_000);
        Some(x)
    }

    pub fn player(&self, id: &str) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    /// Enough people to start.
    pub fn enough(&self) -> bool {
        self.players.iter().filter(|p| p.here).count() >= self.fewest()
    }

    /// The fewest who can play it as it's set (two teams are two each).
    pub fn fewest(&self) -> usize {
        if self.teams() { 4 } else { self.kind.fewest() }
    }

    /// Sketch It, in two teams.
    pub fn teams(&self) -> bool {
        self.kind == Kind::Sketch && self.extra
    }

    /// Whether `id` is among those who draw this turn.
    pub fn draws(&self, id: &str) -> bool {
        if self.kind.at_once() {
            self.player(id).is_some_and(|p| p.here && !p.sits && !p.out)
                && !(self.kind == Kind::Guide && self.drawer == id)
        } else {
            self.drawer == id || (self.teams() && self.drawer2 == id)
        }
    }

    /// Two teams: what `who` draws is out of `me`'s sight.
    pub fn unseen(&self, me: &str, who: &str) -> bool {
        self.teams()
            && !matches!(self.phase, Phase::Lobby | Phase::Over)
            && match (self.player(me), self.player(who)) {
                (Some(a), Some(b)) => a.team != b.team,
                _ => false,
            }
    }

    /// The canvas is out of the others' sight.
    pub fn private(&self) -> bool {
        self.kind.private() && !matches!(self.phase, Phase::Lobby | Phase::Over)
    }
}

/// A name as it's shown.
pub fn name_of(n: &str) -> String {
    let n: String = n.trim().chars().take(24).collect();
    if n.is_empty() { "Someone".into() } else { n }
}

/// What came of a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// not theirs to guess now
    Nothing,
    Wrong,
    Close,
    Right,
}

/// The game, with the word: the host's.
#[derive(Debug, Clone)]
pub struct Game {
    pub view: View,
    /// the word dealt, and the other ways to say it
    pub word: Vec<String>,
    /// what the drawer picks from
    pub offers: Vec<Vec<String>>,
    /// letters still to show: when, and which
    hints: Vec<(Instant, usize)>,
    /// when this turn (or the word showing) ends
    pub(super) ends: Instant,
    /// whose turns come, and which it is (Telephone, Spy)
    pub(super) order: Vec<String>,
    pub(super) at_order: usize,
    pub(super) spy: String,
    /// Battle: whose each drawing in the vote is
    pub(super) authors: Vec<String>,
    /// (who voted, for whom)
    pub(super) ballots: Vec<(String, String)>,
    /// Memory: this round's scores, and ties in a row
    pub(super) marks: Vec<(String, u32)>,
    pub(super) ties: u32,
    /// the drawer's points so far, before they're shared out over the guessers
    pub(super) quick: f32,
    /// Copycat, Blind Guide: which picture it is
    pub(super) picture: u32,
    /// this round's photo, those found for the ones to come, and what the last few line
    /// pictures were of
    pub(super) photo: Option<super::photos::Photo>,
    pub(super) deck: Vec<super::photos::Photo>,
    pub(super) shown: Vec<String>,
    seed: u64,
}

impl Game {
    pub fn new(kind: Kind, seed: u64) -> Game {
        let mut g = Game::with(View::default(), seed, Instant::now());
        g.view.choices = 3;
        g.play(kind);
        g
    }

    fn with(view: View, seed: u64, now: Instant) -> Game {
        Game {
            view,
            word: Vec::new(),
            offers: Vec::new(),
            hints: Vec::new(),
            ends: now,
            order: Vec::new(),
            at_order: 0,
            spy: String::new(),
            authors: Vec::new(),
            ballots: Vec::new(),
            marks: Vec::new(),
            ties: 0,
            quick: 0.0,
            picture: 0,
            photo: None,
            deck: Vec::new(),
            shown: Vec::new(),
            seed,
        }
    }

    /// Which game it'll be, with its usual rounds and time.
    pub fn play(&mut self, kind: Kind) {
        self.view.kind = kind;
        self.view.extra = false;
        self.view.photos = kind.photos();
        self.view.strokes = 2;
        (self.view.rounds, self.view.secs) = kind.usual();
    }

    /// Back to picking a game (from the end of one).
    pub fn lobby(&mut self) -> bool {
        if self.view.phase != Phase::Over {
            return false;
        }
        self.view.phase = Phase::Lobby;
        self.view.players.retain(|p| p.here);
        for p in &mut self.view.players {
            *p = Player {
                id: std::mem::take(&mut p.id),
                name: std::mem::take(&mut p.name),
                here: true,
                ..Default::default()
            };
        }
        true
    }

    /// Goes on with a game whose host left. The word (and the drawings) went with them:
    /// that turn doesn't count, and the next one comes. A game that's all one word is over.
    pub fn carry_on(view: View, seed: u64, now: Instant) -> Game {
        let mut g = Game::with(view, seed, now);
        match (g.view.kind, g.view.phase) {
            (_, Phase::Lobby | Phase::Over) => {}
            // (all that's left to show is everyone's already)
            (Kind::Telephone, Phase::Reveal) => g.ends = now + super::telephone::STEP,
            (Kind::Mashup | Kind::Flipbook, _) => g.chain_carry_on(now),
            (Kind::Telephone, _) => g.stop(),
            (_, Phase::Shown) => g.ends = now + SHOW,
            _ => {
                // (what was guessed in it is taken back; its drawer's turn is used up)
                for p in &mut g.view.players {
                    p.score = p.score.saturating_sub(p.gain);
                    (p.gain, p.place, p.votes) = (0, None, 0);
                }
                g.view.word.clear();
                g.view.entries.clear();
                g.view.twist = Twist::None;
                g.view.phase = Phase::Shown;
                g.ends = now + SHOW;
            }
        }
        g
    }

    /// Over before its end.
    pub(super) fn stop(&mut self) {
        self.view.stopped = true;
        self.view.phase = Phase::Over;
    }

    /// The game as it is now, for everyone.
    pub fn seen(&self, now: Instant) -> View {
        View {
            left: self.ends.saturating_duration_since(now).as_millis() as u64,
            ..self.view.clone()
        }
    }

    /// What only `id` is told now.
    pub fn secret(&self, id: &str) -> Secret {
        let v = &self.view;
        let word = || self.word.first().cloned();
        let drawer = v.drawer == id || (v.teams() && v.drawer2 == id);
        let mut s = Secret::default();
        match (v.kind, v.phase) {
            (Kind::Sketch, Phase::Picking) if drawer => {
                s.offers = self
                    .offers
                    .iter()
                    .filter_map(|w| w.first().cloned())
                    .collect();
            }
            (Kind::Sketch, Phase::Drawing) if drawer => s.word = word(),
            (Kind::Telephone, Phase::Drawing) if drawer && v.steps.is_empty() => s.word = word(),
            (Kind::Guide, Phase::Drawing | Phase::Handing) if drawer => {
                s.seed = Some(self.picture);
                s.credit = self
                    .photo
                    .as_ref()
                    .map_or_else(String::new, |p| p.credit.clone());
            }
            (Kind::Battle | Kind::Finish, Phase::Voting) => {
                s.yours = self.authors.iter().position(|a| a == id).map(|i| i as u32);
            }
            (Kind::Spy, Phase::Drawing | Phase::Voting | Phase::Naming)
                if self.order.iter().any(|x| x == id) =>
            {
                s.spy = self.spy == id;
                s.word = word().filter(|_| !s.spy);
            }
            _ => {}
        }
        s
    }

    /// Battle: whose each drawing in the vote is.
    pub fn authors(&self) -> &[String] {
        &self.authors
    }

    pub(super) fn is_here(&self, id: &str) -> bool {
        self.view.player(id).is_some_and(|p| p.here)
    }

    pub(super) fn no_one_done(&mut self) {
        for p in &mut self.view.players {
            p.done = false;
        }
    }

    pub(super) fn all_done(&self) -> bool {
        self.view
            .players
            .iter()
            .filter(|p| p.here && !p.sits)
            .all(|p| p.done)
    }

    pub(super) fn at(&mut self, id: &str) -> Option<&mut Player> {
        self.view.players.iter_mut().find(|p| p.id == id)
    }

    pub fn here(&self) -> usize {
        self.view.players.iter().filter(|p| p.here).count()
    }

    /// Someone's app says it can play: they're in (or back, with their points).
    pub fn join(&mut self, id: &str, name: &str) -> bool {
        let name = name_of(name);
        if let Some(p) = self.at(id) {
            let news = !p.here || p.name != name;
            (p.here, p.name) = (true, name);
            return news;
        }
        let busy = !matches!(self.view.phase, Phase::Lobby | Phase::Over);
        if busy && self.view.kind == Kind::Telephone {
            self.order.push(id.into());
        }
        // (part way: a spy's game can't be joined, nor a vote on drawings already in)
        let sits = busy
            && match self.view.kind {
                Kind::Spy => true,
                Kind::Battle | Kind::Finish | Kind::Copycat | Kind::Guide => {
                    self.view.phase != Phase::Drawing
                }
                Kind::Mashup | Kind::Flipbook => true,
                _ => false,
            };
        let (team, score) = if busy && self.view.teams() {
            self.teams_place()
        } else {
            (0, 0)
        };
        self.view.players.push(Player {
            id: id.into(),
            team,
            score,
            name,
            here: true,
            sits,
            // (Memory's under way: they watch, and bet)
            out: busy && self.view.kind == Kind::Memory,
            ..Default::default()
        });
        true
    }

    /// Who's in the session now: anyone gone sits out. The drawer gone ends the turn.
    pub fn present(&mut self, ids: &[String], now: Instant) -> bool {
        let mut news = false;
        for p in &mut self.view.players {
            if p.here && !ids.contains(&p.id) {
                p.here = false;
                news = true;
            }
        }
        if !news {
            return false;
        }
        let drawer = !self.drawer_here();
        match (self.view.kind, self.view.phase) {
            (_, Phase::Lobby) => self.view.players.retain(|p| p.here),
            (_, Phase::Over | Phase::Reveal) => {}
            (Kind::Memory, _) => {
                self.memory_left(now);
                self.photo_checked(now);
            }
            (Kind::Mashup | Kind::Flipbook, _) => self.chain_left(now),
            (Kind::Sketch, _) if self.view.teams() => self.teams_left(now),
            // (a result showing is seen to its end)
            (Kind::Spy, Phase::Shown) => {}
            (Kind::Spy, _) if !self.is_here(&self.spy.clone()) => self.spy_end(false, now),
            (_, phase) if self.here() < 2 => {
                if self.view.kind == Kind::Sketch && phase == Phase::Drawing {
                    self.end_turn(now);
                }
                self.view.stopped = self.view.kind == Kind::Telephone;
                self.view.phase = Phase::Over;
            }
            // (nothing was drawn: straight on to the next one)
            (Kind::Sketch, Phase::Picking) if drawer => self.next_turn(now),
            (Kind::Sketch, Phase::Drawing) if drawer || self.all_got_it() => self.end_turn(now),
            // (nobody left who's seen the picture: the turn doesn't count)
            (Kind::Guide, Phase::Getting | Phase::Drawing | Phase::Handing) if drawer => {
                self.copy_void(now);
            }
            (Kind::Copycat | Kind::Guide, Phase::Getting) => self.photo_checked(now),
            (Kind::Battle | Kind::Finish | Kind::Spy | Kind::Copycat | Kind::Guide, _)
                if self.all_done() =>
            {
                self.everyone_done(now);
            }
            (Kind::Spy, Phase::Drawing) if drawer => self.spy_next(now),
            (Kind::Telephone, Phase::Drawing | Phase::Handing | Phase::Getting) if drawer => {
                self.telephone_pass(now);
            }
            (Kind::Telephone, Phase::Naming) if drawer => self.telephone_reveal(now),
            _ => {}
        }
        true
    }

    /// The last one waited for is in (or has gone).
    pub(super) fn everyone_done(&mut self, now: Instant) {
        match (self.view.kind, self.view.phase) {
            (Kind::Battle | Kind::Finish, Phase::Drawing) => self.battle_hand(now),
            (Kind::Battle | Kind::Finish, Phase::Handing) => self.battle_vote(now),
            (Kind::Battle | Kind::Finish, Phase::Voting) => self.battle_results(now),
            (Kind::Copycat | Kind::Guide, Phase::Drawing) => self.copy_hand(now),
            (Kind::Copycat | Kind::Guide, Phase::Handing) => self.copy_results(now),
            (Kind::Mashup | Kind::Flipbook, Phase::Getting) => self.chain_draw(now),
            (Kind::Mashup | Kind::Flipbook, Phase::Drawing) => self.chain_hand(now),
            (Kind::Mashup | Kind::Flipbook, Phase::Handing) => self.chain_next(now),
            (Kind::Spy, Phase::Voting) => self.spy_count(now),
            _ => {}
        }
    }

    /// Someone's finished before the time: their stroke's in, their drawing's ready.
    pub fn done(&mut self, from: &str, now: Instant) -> bool {
        if self.view.phase != Phase::Drawing || !self.is_here(from) {
            return false;
        }
        match self.view.kind {
            Kind::Battle
            | Kind::Finish
            | Kind::Copycat
            | Kind::Guide
            | Kind::Mashup
            | Kind::Flipbook => {
                let Some(p) = self.at(from).filter(|p| !p.done && !p.sits) else {
                    return false;
                };
                p.done = true;
                if self.all_done() {
                    self.everyone_done(now);
                }
            }
            Kind::Memory => {
                let Some(p) = self.at(from).filter(|p| !p.done && !p.sits && !p.out) else {
                    return false;
                };
                p.done = true;
                if self.memory_all_in() {
                    self.memory_hand(now);
                }
            }
            Kind::Telephone if from == self.view.drawer => self.telephone_hand(now),
            Kind::Spy if from == self.view.drawer => self.spy_next(now),
            _ => return false,
        }
        true
    }

    /// Someone's drawing is here.
    pub fn got(&mut self, from: &str, now: Instant) -> bool {
        if self.view.phase != Phase::Handing || !self.is_here(from) {
            return false;
        }
        match self.view.kind {
            Kind::Battle | Kind::Finish => {
                let Some(p) = self.at(from).filter(|p| !p.sits) else {
                    return false;
                };
                p.done = true;
                self.battle_got(from, now)
            }
            Kind::Mashup | Kind::Flipbook => self.chain_got(from, now),
            Kind::Telephone => self.telephone_got(from, now),
            _ => false,
        }
    }

    /// Someone has the drawing they go on from in front of them.
    pub fn ready(&mut self, from: &str, now: Instant) -> bool {
        if matches!(self.view.kind, Kind::Mashup | Kind::Flipbook) {
            return self.chain_ready(from, now);
        }
        if self.view.kind.photos() {
            return self.has_photo(from, now);
        }
        if self.view.phase != Phase::Getting || from != self.view.drawer {
            return false;
        }
        self.telephone_draw(now);
        true
    }

    /// A vote: for a drawing (its number), for who the spy is or who's out next (their id).
    pub fn vote(&mut self, from: &str, what: &str, now: Instant) -> bool {
        if self.view.kind == Kind::Memory {
            return self.memory_bet(from, what);
        }
        let may = self
            .view
            .player(from)
            .is_some_and(|p| p.here && !p.done && !p.sits);
        if self.view.phase != Phase::Voting || !may {
            return false;
        }
        let to = match self.view.kind {
            Kind::Battle | Kind::Finish => self.battle_ballot(from, what),
            Kind::Spy => self.spy_ballot(from, what),
            _ => None,
        };
        let Some(to) = to else {
            return false;
        };
        self.ballots.push((from.to_string(), to));
        if let Some(p) = self.at(from) {
            p.done = true;
        }
        if self.all_done() {
            self.everyone_done(now);
        }
        true
    }

    /// Telephone's last, or the spy found out, says what the word was: once.
    pub fn name(&mut self, from: &str, text: &str, now: Instant) -> bool {
        if self.view.phase != Phase::Naming || from != self.view.drawer || text.trim().is_empty() {
            return false;
        }
        if self.view.kind == Kind::Spy {
            self.spy_named(text, now);
        } else {
            self.view.said = text.to_string();
            self.telephone_reveal(now);
        }
        true
    }

    fn drawer_here(&self) -> bool {
        let d = &self.view.drawer;
        self.view.players.iter().any(|p| p.id == *d && p.here)
    }

    fn all_got_it(&self) -> bool {
        self.view
            .players
            .iter()
            .filter(|p| p.here && p.id != self.view.drawer)
            .all(|p| p.place.is_some())
    }

    /// The first word (again, once it's over: everyone from nothing).
    pub fn start(&mut self, now: Instant) -> bool {
        if !matches!(self.view.phase, Phase::Lobby | Phase::Over) || !self.view.enough() {
            return false;
        }
        self.view.players.retain(|p| p.here);
        for p in &mut self.view.players {
            (p.score, p.drew, p.gain, p.place) = (0, false, 0, None);
            (p.votes, p.done, p.sits) = (0, false, false);
            (p.lives, p.out) = (0, false);
        }
        self.view.loser.clear();
        self.photo = None;
        self.view.photo.clear();
        self.view.credit.clear();
        self.view.picture.clear();
        self.view.pass = 0;
        self.order = self.view.players.iter().map(|p| p.id.clone()).collect();
        self.view.round = 1;
        self.view.game += 1;
        self.view.entries.clear();
        self.view.steps.clear();
        self.view.step = 0;
        self.view.word.clear();
        self.view.said.clear();
        self.view.spy.clear();
        self.view.drawer.clear();
        self.view.drawer2.clear();
        self.view.pages.clear();
        self.view.twist = Twist::None;
        (self.view.caught, self.view.spy_won, self.view.stopped) = (false, false, false);
        match self.view.kind {
            Kind::Sketch if self.view.teams() => self.teams_start(now),
            Kind::Sketch => self.next_turn(now),
            Kind::Battle | Kind::Finish => self.battle_round(now),
            Kind::Copycat | Kind::Guide => self.copy_start(now),
            Kind::Mashup | Kind::Flipbook => self.chain_start(now),
            Kind::Telephone => self.telephone_start(now),
            Kind::Spy => self.spy_start(now),
            Kind::Memory => self.memory_start(now),
        }
        true
    }

    /// Changed by the host before a game (what they can pick from: the kind's own).
    pub fn set(&mut self, what: &str, i: usize) -> bool {
        let k = self.view.kind;
        if self.view.phase != Phase::Lobby {
            return false;
        }
        match what {
            "kind" => {
                let Some(k) = Kind::ALL.get(i) else {
                    return false;
                };
                self.play(*k);
            }
            "rounds" => self.view.rounds = *k.rounds().get(i).unwrap_or(&self.view.rounds),
            "secs" => self.view.secs = *k.seconds().get(i).unwrap_or(&self.view.secs),
            "choices" => self.view.choices = *CHOICES.get(i).unwrap_or(&self.view.choices),
            "strokes" => self.view.strokes = *STROKES.get(i).unwrap_or(&self.view.strokes),
            "photos" => self.view.photos = k.photos() && i == 0,
            "extra" => self.view.extra = k.extra().is_some() && i == 1,
            _ => return false,
        }
        true
    }

    /// A word that hasn't come up yet.
    pub(super) fn a_word(&mut self) -> Vec<String> {
        let all = words();
        let fresh = |w: &&Vec<&str>| !self.view.used.iter().any(|u| u == w[0]);
        let mut left: Vec<_> = all.iter().filter(fresh).collect();
        if left.is_empty() {
            left = all.iter().collect();
        }
        let i = self.random(left.len());
        left[i].iter().map(|w| w.to_string()).collect()
    }

    pub(super) fn random(&mut self, n: usize) -> usize {
        // (splitmix64)
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    /// The next person, with words to pick from, or the end.
    fn next_turn(&mut self, now: Instant) {
        if self.view.teams() {
            return self.teams_turn(now);
        }
        for p in &mut self.view.players {
            (p.gain, p.place) = (0, None);
        }
        if !self.view.players.iter().any(|p| p.here && !p.drew) {
            if self.view.round >= self.view.rounds {
                self.view.phase = Phase::Over;
                return;
            }
            self.view.round += 1;
            for p in &mut self.view.players {
                p.drew = false;
            }
        }
        let Some(p) = self.view.players.iter_mut().find(|p| p.here && !p.drew) else {
            self.view.phase = Phase::Over;
            return;
        };
        p.drew = true;
        self.view.drawer = p.id.clone();
        self.offer(self.view.choices, now);
    }

    /// A new turn, with `n` words to pick from (one: it's dealt).
    pub(super) fn offer(&mut self, n: u32, now: Instant) {
        let all = words();
        let mut left: Vec<_> = all
            .iter()
            .filter(|w| !self.view.used.iter().any(|u| u == w[0]))
            .collect();
        if left.is_empty() {
            self.view.used.clear();
            left = all.iter().collect();
        }
        self.offers.clear();
        while self.offers.len() < n.max(1) as usize && !left.is_empty() {
            let i = self.random(left.len());
            let w = left.swap_remove(i);
            self.offers.push(w.iter().map(|w| w.to_string()).collect());
        }
        self.word.clear();
        self.view.word.clear();
        self.hints.clear();
        self.view.turn += 1;
        self.quick = 0.0;
        if self.offers.len() < 2 {
            self.deal(0, now);
            return;
        }
        self.view.phase = Phase::Picking;
        self.ends = now + PICK;
    }

    /// The drawer picked a word: they draw it.
    pub fn pick(&mut self, from: &str, i: usize, now: Instant) -> bool {
        if self.view.phase != Phase::Picking || from != self.view.drawer || i >= self.offers.len() {
            return false;
        }
        self.deal(i, now);
        true
    }

    fn deal(&mut self, i: usize, now: Instant) {
        self.word = self.offers.swap_remove(i);
        self.offers.clear();
        self.view.word = hidden(&self.word[0]);
        self.view.page += 1;
        self.view.phase = Phase::Drawing;
        let secs = self.view.secs as f32;
        self.ends = now + Duration::from_secs(self.view.secs as u64);
        // (which letters show, and when: any of them, each once)
        let mut letters: Vec<usize> = self.word[0]
            .chars()
            .enumerate()
            .filter(|(_, c)| c.is_alphanumeric())
            .map(|(i, _)| i)
            .collect();
        self.hints.clear();
        for left in hint_times(letters.len()) {
            let k = self.random(letters.len());
            let at = now + Duration::from_secs_f32(secs * (1.0 - left));
            self.hints.push((at, letters.swap_remove(k)));
        }
    }

    /// The letters due now show. Whether any did.
    fn hint(&mut self, now: Instant) -> bool {
        let mut any = false;
        while let Some((_, i)) = self.hints.first().copied().filter(|(at, _)| now >= *at) {
            self.hints.remove(0);
            let Some(c) = self.word.first().and_then(|w| w.chars().nth(i)) else {
                continue;
            };
            self.view.word = self
                .view
                .word
                .chars()
                .enumerate()
                .map(|(k, x)| if k == i { c } else { x })
                .collect();
            any = true;
        }
        any
    }

    pub fn guess(&mut self, from: &str, text: &str, now: Instant) -> Heard {
        if self.view.kind != Kind::Sketch
            || self.view.phase != Phase::Drawing
            || self.view.draws(from)
            || now >= self.ends
        {
            return Heard::Nothing;
        }
        let place = self
            .view
            .players
            .iter()
            .filter(|p| p.place.is_some())
            .count();
        let left = self.ends.saturating_duration_since(now).as_secs_f32() / self.view.secs as f32;
        let fit = fits(text, &self.word);
        let may = |p: &Player| p.here && p.place.is_none();
        if !self.view.player(from).is_some_and(may) {
            return Heard::Nothing;
        }
        match fit {
            Fit::Wrong => return Heard::Wrong,
            Fit::Close => return Heard::Close,
            Fit::Right => {}
        }
        if self.view.teams() {
            self.teams_right(from, left, now);
            return Heard::Right;
        }
        if let Some(p) = self.at(from) {
            p.place = Some(place as u32);
            p.gain = place_points(place);
            p.score += p.gain;
        }
        self.quick += quick_points(left);
        if self.all_got_it() {
            self.end_turn(now);
        }
        Heard::Right
    }

    /// The word shows, and the drawer has their points.
    pub(super) fn end_turn(&mut self, now: Instant) {
        if self.view.teams() {
            return self.word_shows(now);
        }
        let drawer = self.view.drawer.clone();
        let guessers = self
            .view
            .players
            .iter()
            .filter(|p| p.id != drawer && (p.here || p.place.is_some()))
            .count();
        let gain = (self.quick / guessers.max(1) as f32 / 5.0).round() as u32 * 5;
        if let Some(p) = self.at(&drawer) {
            p.gain = gain;
            p.score += gain;
        }
        self.word_shows(now);
    }

    fn word_shows(&mut self, now: Instant) {
        self.view.word = self.word.first().cloned().unwrap_or_default();
        // (only now: everyone gets the list, and the word mustn't be in it while it's drawn)
        self.view.used.push(self.view.word.clone());
        self.view.phase = Phase::Shown;
        self.ends = now + SHOW;
    }

    /// Whether time moved it on.
    pub fn tick(&mut self, now: Instant) -> bool {
        if now < self.ends {
            return self.view.phase == Phase::Drawing && self.hint(now);
        }
        match (self.view.kind, self.view.phase) {
            (_, Phase::Lobby | Phase::Over) => return false,
            // (too long picking: one of them)
            (_, Phase::Picking) => {
                let i = self.random(self.offers.len());
                self.deal(i, now);
            }
            (Kind::Sketch, Phase::Drawing) => self.end_turn(now),
            (Kind::Sketch, _) => self.next_turn(now),
            // (the photo never came, or didn't get to everyone)
            (k, Phase::Getting) if k.photos() => self.picture_shows(now),
            (Kind::Battle | Kind::Finish, Phase::Shown) => self.battle_next(now),
            (Kind::Copycat | Kind::Guide, Phase::Shown) => self.copy_next(now),
            (Kind::Mashup | Kind::Flipbook, Phase::Reveal) => self.chain_step(now),
            (
                Kind::Battle
                | Kind::Finish
                | Kind::Copycat
                | Kind::Guide
                | Kind::Mashup
                | Kind::Flipbook,
                _,
            ) => self.everyone_done(now),
            (Kind::Telephone, Phase::Drawing) => self.telephone_hand(now),
            // (a drawing that never came, or never got there: passed over)
            (Kind::Telephone, Phase::Handing | Phase::Getting) => self.telephone_pass(now),
            (Kind::Telephone, Phase::Reveal) => self.telephone_step(now),
            (Kind::Telephone, _) => self.telephone_reveal(now),
            (Kind::Memory, Phase::Looking) => self.memory_draw(now),
            (Kind::Memory, Phase::Drawing) => self.memory_hand(now),
            (Kind::Memory, Phase::Handing) => self.memory_results(now),
            (Kind::Memory, _) => self.memory_next(now),
            (Kind::Spy, Phase::Drawing) => self.spy_next(now),
            (Kind::Spy, Phase::Voting) => self.spy_count(now),
            (Kind::Spy, Phase::Shown) => self.spy_next_round(now),
            (Kind::Spy, _) => self.spy_end(false, now),
        }
        true
    }

    /// When time next moves it on.
    pub fn due(&self) -> Option<Instant> {
        let hint = self.hints.first().map(|(at, _)| *at);
        match self.view.phase {
            Phase::Lobby | Phase::Over => None,
            Phase::Drawing => Some(hint.map_or(self.ends, |h| h.min(self.ends))),
            _ => Some(self.ends),
        }
    }
}

/// The players, best first (the same points: in the order they came).
pub fn ranked(players: &[Player]) -> Vec<&Player> {
    let mut out: Vec<&Player> = players.iter().collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.score));
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// `n` players ("0", "1"…) in a game just started.
    pub fn playing(kind: Kind, n: usize) -> (Game, Instant) {
        playing_with(kind, n, false)
    }

    /// With photos to draw from, or line pictures.
    pub fn playing_with(kind: Kind, n: usize, photos: bool) -> (Game, Instant) {
        let now = Instant::now();
        let mut g = Game::new(kind, 7);
        g.view.photos = photos;
        for i in 0..n {
            g.join(&i.to_string(), &format!("P{i}"));
        }
        assert!(g.start(now));
        (g, now)
    }

    /// Sketch It with `rounds` rounds of `secs` seconds and `choices` words.
    fn sketch(rounds: u32, secs: u32, choices: u32, seed: u64) -> Game {
        let mut g = Game::new(Kind::Sketch, seed);
        (g.view.rounds, g.view.secs, g.view.choices) = (rounds, secs, choices);
        g
    }

    fn game(n: usize, rounds: u32) -> (Game, Instant) {
        let now = Instant::now();
        let mut g = sketch(rounds, 80, 1, 7);
        for i in 0..n {
            g.join(&i.to_string(), &format!("P{i}"));
        }
        assert!(g.start(now));
        (g, now)
    }

    fn score(g: &Game, id: &str) -> u32 {
        g.view.players.iter().find(|p| p.id == id).unwrap().score
    }

    #[test]
    fn about_five_hundred_words_or_more_each_its_own() {
        let all = words();
        assert!(all.len() >= 500, "{}", all.len());
        let mut seen = std::collections::HashSet::new();
        for w in &all {
            assert!(seen.insert(plain(w[0])), "twice: {}", w[0]);
            for x in w {
                assert!(!plain(x).is_empty() && x.len() <= 24, "{x:?}");
            }
        }
    }

    #[test]
    fn a_guess_is_taken_however_its_typed() {
        let w = |s: &str| s.split('|').map(String::from).collect::<Vec<_>>();
        for (g, word) in [
            ("ICE CREAM", "ice cream"),
            ("icecream", "ice cream"),
            ("a cat", "cat"),
            ("cats", "cat"),
            ("sock", "socks"),
            ("tshirt", "t-shirt|shirt"),
            ("tv", "television|tv"),
            ("piñata", "pinata"),
        ] {
            assert_eq!(fits(g, &w(word)), Fit::Right, "{g} for {word}");
        }
        assert_eq!(fits("girafe", &w("giraffe")), Fit::Close);
        assert_eq!(fits("cot", &w("cat")), Fit::Wrong, "short words: no hint");
        assert_eq!(fits("dog", &w("cat")), Fit::Wrong);
        assert_eq!(fits("dog cat cow", &w("cat")), Fit::Close, "one at a time");
        assert_eq!(fits("  ", &w("cat")), Fit::Wrong);
        assert_eq!(hidden("jack-in-the-box"), "____-__-___-___");
        assert_eq!(hidden("ice cream"), "___ _____");
    }

    #[test]
    fn the_first_to_guess_gets_the_most_and_each_after_less() {
        let p: Vec<u32> = (0..12).map(place_points).collect();
        assert_eq!(p[..3], [500, 400, 320]);
        assert!(p.windows(2).all(|w| w[1] < w[0]), "{p:?}");

        let (mut g, now) = game(4, 1);
        let word = g.word[0].clone();
        assert_eq!(g.view.drawer, "0");
        assert_eq!(g.guess("0", &word, now), Heard::Nothing, "not the drawer");
        assert_eq!(g.guess("9", &word, now), Heard::Nothing, "not a player");
        assert_eq!(g.guess("1", "nothing like it", now), Heard::Wrong);
        for id in ["2", "1", "3"] {
            assert_eq!(g.guess(id, &word, now), Heard::Right);
            assert_eq!(g.guess(id, &word, now), Heard::Nothing, "once each");
        }
        assert_eq!(
            [score(&g, "2"), score(&g, "1"), score(&g, "3")],
            [500, 400, 320]
        );
        assert_eq!(
            g.view.phase,
            Phase::Shown,
            "everyone has it: the turn's over"
        );
        assert_eq!(g.view.word, word);
    }

    #[test]
    fn the_sooner_its_guessed_the_more_the_drawer_gets() {
        let drawn = |after: u64| {
            let (mut g, now) = game(2, 1);
            let word = g.word[0].clone();
            g.guess("1", &word, now + Duration::from_secs(after));
            score(&g, "0")
        };
        assert_eq!(drawn(0), 500);
        assert!(drawn(5) > drawn(20) && drawn(20) > drawn(70) && drawn(70) > 0);
        // nobody got it: nothing
        let (mut g, now) = game(3, 1);
        g.tick(now + Duration::from_secs(79));
        assert_eq!(g.view.phase, Phase::Drawing);
        assert!(g.tick(now + Duration::from_secs(80)));
        assert_eq!((score(&g, "0"), g.view.phase), (0, Phase::Shown));
    }

    #[test]
    fn everyone_draws_once_a_round_then_its_over() {
        let (mut g, mut now) = game(3, 2);
        let mut drew = Vec::new();
        while g.view.phase != Phase::Over {
            if g.view.phase == Phase::Drawing {
                drew.push(g.view.drawer.clone());
                assert!(!g.view.word.contains(&g.word[0]), "the word's hidden");
            }
            now += Duration::from_secs(200);
            assert!(g.tick(now));
        }
        assert_eq!(drew, ["0", "1", "2", "0", "1", "2"]);
        let mut used = g.view.used.clone();
        used.sort();
        used.dedup();
        assert_eq!(used.len(), 6, "no word twice");
        assert!(g.start(now), "again");
        assert_eq!((g.view.round, score(&g, "1")), (1, 0));
    }

    #[test]
    fn the_drawer_picks_from_as_many_words_as_asked() {
        let now = Instant::now();
        for n in CHOICES {
            let mut g = sketch(1, 80, n, 3);
            g.join("0", "A");
            g.join("1", "B");
            g.start(now);
            if n == 1 {
                assert_eq!(g.view.phase, Phase::Drawing, "one: it's dealt");
                continue;
            }
            assert_eq!((g.view.phase, g.offers.len()), (Phase::Picking, n as usize));
            let mut each: Vec<_> = g.offers.clone();
            each.sort();
            each.dedup();
            assert_eq!(each.len(), n as usize, "all different");
            let want = g.offers[1].clone();
            assert!(!g.pick("1", 1, now), "not someone else");
            assert!(!g.pick("0", 9, now));
            assert_eq!(g.guess("1", &want[0], now), Heard::Nothing, "not yet");
            assert!(g.pick("0", 1, now + Duration::from_secs(5)));
            assert_eq!((&g.word, g.view.phase), (&want, Phase::Drawing));
            assert_eq!(
                g.seen(now + Duration::from_secs(5)).left,
                80_000,
                "picking takes none of the drawing's time"
            );
            assert!(!g.pick("0", 0, now), "no second thoughts");
        }
        // not picking: one's picked; leaving instead: the next one's turn
        let mut g = sketch(1, 80, 3, 3);
        for i in ["0", "1", "2"] {
            g.join(i, i);
        }
        g.start(now);
        let mut h = g.clone();
        assert!(g.tick(now + PICK));
        assert_eq!(g.view.phase, Phase::Drawing);
        h.present(&["1".into(), "2".into()], now);
        assert_eq!(
            (h.view.phase, h.view.drawer.as_str()),
            (Phase::Picking, "1")
        );
    }

    #[test]
    fn letters_show_as_the_time_runs_out() {
        for seed in 0..40 {
            let now = Instant::now();
            let mut g = sketch(1, 100, 1, seed);
            g.join("0", "A");
            g.join("1", "B");
            g.start(now);
            let word = g.word[0].clone();
            let n = word.chars().filter(|c| c.is_alphanumeric()).count();
            let shown = |g: &Game| {
                let s = g.view.word.chars().filter(|c| c.is_alphanumeric()).count();
                // (each where it is in the word)
                for (a, b) in g.view.word.chars().zip(word.chars()) {
                    assert!(a == b || a == '_', "{} for {word}", g.view.word);
                }
                s
            };
            g.tick(now + Duration::from_secs(59));
            assert_eq!(shown(&g), 0, "none in the first half");
            while let Some(at) = g.due().filter(|at| *at < now + Duration::from_secs(100)) {
                assert!(g.tick(at), "it's told when one shows");
            }
            assert_eq!(shown(&g), hint_times(n).len());
            assert!(shown(&g) < n, "never the whole word: {word}");
        }
    }

    #[test]
    fn the_host_picks_the_game_and_its_settings() {
        let mut g = Game::new(Kind::Sketch, 1);
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            assert!(g.set("kind", i));
            assert_eq!((g.view.kind, (g.view.rounds, g.view.secs)), (k, k.usual()));
            assert!(k.rounds().contains(&k.usual().0) && k.seconds().contains(&k.usual().1));
            assert!(g.set("secs", 0));
            assert_eq!(g.view.secs, k.seconds()[0]);
        }
        assert!(!g.set("kind", 99) && !g.set("else", 0));
        for i in ["0", "1"] {
            g.join(i, i);
        }
        g.set("kind", 3);
        assert!(!g.start(Instant::now()), "a spy needs three");
        g.set("kind", 1);
        assert!(
            g.start(Instant::now()) && !g.set("kind", 0),
            "not in the middle"
        );
        g.view.phase = Phase::Over;
        g.at("0").unwrap().score = 9;
        assert!(g.lobby() && !g.lobby());
        assert_eq!((g.view.phase, g.view.players[0].score), (Phase::Lobby, 0));
    }

    #[test]
    fn people_come_and_go() {
        let ids = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (mut g, now) = game(3, 1);
        // the drawer goes: the turn ends, the next one draws
        assert!(g.present(&ids(&["1", "2"]), now));
        assert_eq!(g.view.phase, Phase::Shown);
        g.tick(now + SHOW);
        assert_eq!(g.view.drawer, "1");
        // someone comes part way: they guess, and draw this round too
        g.join("3", "Late");
        let word = g.word[0].clone();
        assert_eq!(g.guess("3", &word, now + SHOW), Heard::Right);
        // the only one still guessing goes: nothing to wait for
        assert!(g.present(&ids(&["1", "3"]), now + SHOW));
        assert_eq!(g.view.phase, Phase::Shown);
        // back with their points; then alone: over
        assert!(g.join("0", "P0"));
        assert!(g.present(&ids(&["1"]), now + SHOW));
        assert_eq!(g.view.phase, Phase::Over);
        assert!(!g.start(now), "not alone");
    }

    #[test]
    fn a_new_host_carries_on_without_the_word() {
        let (mut g, now) = game(3, 2);
        let word = g.word[0].clone();
        g.guess("1", &word, now);
        let sent = g.seen(now).json();
        assert!(!sent.to_string().contains(&format!("\"{word}\"")), "{sent}");
        let v = View::read(&sent).unwrap();
        assert_eq!(v, g.seen(now), "read as it was sent");
        let mut h = Game::carry_on(v, 1, now);
        assert_eq!((h.view.phase, score(&h, "1")), (Phase::Shown, 0));
        assert!(h.tick(now + SHOW));
        assert_eq!(
            (h.view.phase, h.view.drawer.as_str()),
            (Phase::Drawing, "1")
        );
    }
}
