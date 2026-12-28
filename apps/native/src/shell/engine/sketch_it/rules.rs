//! Sketch It's rules, on their own: who draws, the word, guesses and points. The host's app
//! runs them ([`super`]); nothing here knows of the canvas or the network.
//!
//! - One **round** is everyone drawing once, in the order they came.
//! - Whoever draws **picks** one of a few words first ([`CHOICES`]; with one, it's dealt).
//! - **Hints:** letters of the word show as the time runs out ([`hint_times`]).
//! - **Guessing** right first is worth the most, each one after that less ([`place_points`]).
//! - **Drawing** is worth more the sooner each person gets it ([`quick_points`], averaged
//!   over the guessers, so it's as good with three players as with ten).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How long the word shows after a turn.
pub const SHOW: Duration = Duration::from_secs(6);
/// What the host picks from.
pub const ROUNDS: [u32; 4] = [1, 2, 3, 5];
pub const SECONDS: [u32; 4] = [60, 80, 100, 120];
/// How many words the drawer picks from, and how long they have (then one's picked for them).
pub const CHOICES: [u32; 5] = [1, 2, 3, 4, 5];
pub const PICK: Duration = Duration::from_secs(15);
pub const FEWEST: usize = 2;
/// The longest guess or name taken from someone else's app.
pub const MOST_CHARS: usize = 48;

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
fn plain(text: &str) -> String {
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// waiting for people, before the first word
    #[default]
    Lobby,
    /// the drawer picks their word
    Picking,
    Drawing,
    /// the turn's over: the word shows
    Shown,
    Over,
}

impl Phase {
    fn key(self) -> &'static str {
        match self {
            Phase::Lobby => "lobby",
            Phase::Picking => "picking",
            Phase::Drawing => "drawing",
            Phase::Shown => "shown",
            Phase::Over => "over",
        }
    }

    fn read(k: &str) -> Option<Phase> {
        [
            Phase::Lobby,
            Phase::Picking,
            Phase::Drawing,
            Phase::Shown,
            Phase::Over,
        ]
        .into_iter()
        .find(|p| p.key() == k)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Player {
    pub id: String,
    pub name: String,
    pub score: u32,
    /// this turn: the place they guessed in (0: first)
    pub place: Option<u32>,
    /// this turn's points
    pub gain: u32,
    /// has drawn this round
    pub drew: bool,
    /// still in the session
    pub here: bool,
}

/// The game as everyone sees it: all but the word.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub phase: Phase,
    /// in the order they came
    pub players: Vec<Player>,
    pub round: u32,
    pub rounds: u32,
    /// seconds to draw
    pub secs: u32,
    /// words to pick from
    pub choices: u32,
    /// counts up with every turn
    pub turn: u32,
    pub drawer: String,
    /// the word hidden (but for its hints), or as it is once the turn's over
    pub word: String,
    /// what's left of this turn (or of the word showing), when this was said
    pub left: Duration,
    /// words that came up already (the next host doesn't deal them again)
    pub used: Vec<String>,
}

impl View {
    pub fn json(&self) -> Value {
        json!({
            "phase": self.phase.key(),
            "players": self.players.iter().map(|p| json!({
                "id": p.id, "name": p.name, "score": p.score, "place": p.place,
                "gain": p.gain, "drew": p.drew, "here": p.here,
            })).collect::<Vec<_>>(),
            "round": self.round, "rounds": self.rounds, "secs": self.secs,
            "choices": self.choices,
            "turn": self.turn, "drawer": self.drawer, "word": self.word,
            "left": self.left.as_millis() as u64, "used": self.used,
        })
    }

    /// As another app sent it (none: not one; long things cut).
    pub fn read(v: &Value) -> Option<View> {
        let text = |v: &Value, k: &str| -> String {
            v[k].as_str()
                .unwrap_or("")
                .chars()
                .take(MOST_CHARS * 2)
                .collect()
        };
        let num = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
        Some(View {
            phase: Phase::read(v["phase"].as_str()?)?,
            players: v["players"]
                .as_array()?
                .iter()
                .take(64)
                .map(|p| Player {
                    id: text(p, "id"),
                    name: name_of(&text(p, "name")),
                    score: num(p, "score"),
                    place: p["place"].as_u64().map(|n| n.min(64) as u32),
                    gain: num(p, "gain"),
                    drew: p["drew"].as_bool().unwrap_or(false),
                    here: p["here"].as_bool().unwrap_or(false),
                })
                .collect(),
            round: num(v, "round"),
            rounds: num(v, "rounds").clamp(1, 20),
            secs: num(v, "secs").clamp(10, 600),
            choices: num(v, "choices").clamp(1, CHOICES.len() as u32),
            turn: num(v, "turn"),
            drawer: text(v, "drawer"),
            word: text(v, "word"),
            left: Duration::from_millis(v["left"].as_u64().unwrap_or(0).min(600_000)),
            used: v["used"]
                .as_array()
                .map(|u| {
                    u.iter()
                        .take(2000)
                        .filter_map(Value::as_str)
                        .map(|w| w.chars().take(MOST_CHARS).collect())
                        .collect()
                })
                .unwrap_or_default(),
        })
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
    ends: Instant,
    /// the drawer's points so far, before they're shared out over the guessers
    quick: f32,
    seed: u64,
}

impl Game {
    pub fn new(rounds: u32, secs: u32, choices: u32, seed: u64) -> Game {
        Game {
            view: View {
                rounds,
                secs,
                choices,
                ..Default::default()
            },
            word: Vec::new(),
            offers: Vec::new(),
            hints: Vec::new(),
            ends: Instant::now(),
            quick: 0.0,
            seed,
        }
    }

    /// Goes on with a game whose host left: the word went with them, so that turn doesn't
    /// count, and the next one comes.
    pub fn carry_on(view: View, seed: u64, now: Instant) -> Game {
        let mut g = Game {
            view,
            word: Vec::new(),
            offers: Vec::new(),
            hints: Vec::new(),
            ends: now,
            quick: 0.0,
            seed,
        };
        if matches!(g.view.phase, Phase::Picking | Phase::Drawing) {
            // (what was guessed in it is taken back; its drawer's turn is used up)
            for p in &mut g.view.players {
                p.score = p.score.saturating_sub(p.gain);
                (p.gain, p.place) = (0, None);
            }
            g.view.word.clear();
            g.view.phase = Phase::Shown;
        }
        if g.view.phase == Phase::Shown {
            g.ends = now + SHOW;
        }
        g
    }

    /// The game as it is now, for everyone.
    pub fn seen(&self, now: Instant) -> View {
        View {
            left: self.ends.saturating_duration_since(now),
            ..self.view.clone()
        }
    }

    fn at(&mut self, id: &str) -> Option<&mut Player> {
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
        self.view.players.push(Player {
            id: id.into(),
            name,
            here: true,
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
        match self.view.phase {
            Phase::Lobby => self.view.players.retain(|p| p.here),
            Phase::Drawing if self.here() < FEWEST => {
                self.end_turn(now);
                self.view.phase = Phase::Over;
            }
            Phase::Picking | Phase::Shown if self.here() < FEWEST => self.view.phase = Phase::Over,
            // (nothing was drawn: straight on to the next one)
            Phase::Picking if !self.drawer_here() => self.next_turn(now),
            Phase::Drawing => {
                let gone = !self.drawer_here();
                if gone || self.all_got_it() {
                    self.end_turn(now);
                }
            }
            _ => {}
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
        if !matches!(self.view.phase, Phase::Lobby | Phase::Over) || self.here() < FEWEST {
            return false;
        }
        self.view.players.retain(|p| p.here);
        for p in &mut self.view.players {
            (p.score, p.drew) = (0, false);
        }
        self.view.round = 1;
        self.next_turn(now);
        true
    }

    fn random(&mut self, n: usize) -> usize {
        // (splitmix64)
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    /// The next person, with words to pick from, or the end.
    fn next_turn(&mut self, now: Instant) {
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
        while self.offers.len() < self.view.choices.max(1) as usize && !left.is_empty() {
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
        if self.view.phase != Phase::Drawing || from == self.view.drawer || now >= self.ends {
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
        let Some(p) = self.at(from).filter(|p| p.here && p.place.is_none()) else {
            return Heard::Nothing;
        };
        match fit {
            Fit::Wrong => return Heard::Wrong,
            Fit::Close => return Heard::Close,
            Fit::Right => {}
        }
        p.place = Some(place as u32);
        p.gain = place_points(place);
        p.score += p.gain;
        self.quick += quick_points(left);
        if self.all_got_it() {
            self.end_turn(now);
        }
        Heard::Right
    }

    /// The word shows, and the drawer has their points.
    fn end_turn(&mut self, now: Instant) {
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
        match self.view.phase {
            // (too long picking: one of them)
            Phase::Picking => {
                let i = self.random(self.offers.len());
                self.deal(i, now);
            }
            Phase::Drawing => self.end_turn(now),
            Phase::Shown => self.next_turn(now),
            Phase::Lobby | Phase::Over => return false,
        }
        true
    }

    /// When time next moves it on.
    pub fn due(&self) -> Option<Instant> {
        let hint = self.hints.first().map(|(at, _)| *at);
        match self.view.phase {
            Phase::Lobby | Phase::Over => None,
            Phase::Drawing => Some(hint.map_or(self.ends, |h| h.min(self.ends))),
            Phase::Picking | Phase::Shown => Some(self.ends),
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
mod tests {
    use super::*;

    fn game(n: usize, rounds: u32) -> (Game, Instant) {
        let now = Instant::now();
        let mut g = Game::new(rounds, 80, 1, 7);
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
            let mut g = Game::new(1, 80, n, 3);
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
                Duration::from_secs(80),
                "picking takes none of the drawing's time"
            );
            assert!(!g.pick("0", 0, now), "no second thoughts");
        }
        // not picking: one's picked; leaving instead: the next one's turn
        let mut g = Game::new(1, 80, 3, 3);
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
            let mut g = Game::new(1, 100, 1, seed);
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
