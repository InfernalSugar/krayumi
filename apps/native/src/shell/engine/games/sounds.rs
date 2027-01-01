//! The games' sounds: soft bells, made here (no files). What just happened is told from how
//! the game stood before and stands now ([`cue`]), so everyone hears their own: their turn,
//! their guess, being out. Off with the speaker button beside the players
//! ([`crate::settings::Settings::game_sounds`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use krayumi_sound::player::{Cmd, Player, Voice};
use krayumi_sound::{Pcm, RATE};

use super::rules::{Kind, Phase, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// someone's come into the lobby
    Join,
    /// the game begins
    Start,
    /// a new round, or someone else's turn
    Round,
    /// this person's to draw, pick or answer
    Turn,
    /// theirs is in: submitted, passed on, voted, picked
    Lock,
    /// someone else's is
    Theirs,
    /// they guessed it
    Right,
    /// their guess was a letter or so out
    Close,
    /// each of the last seconds
    Tick,
    /// the time's up
    Up,
    /// something's shown: the word, the scores, the spy
    Show,
    /// they're out, or lost a life
    Out,
    /// it's over
    Win,
}

impl Cue {
    pub const ALL: [Cue; 13] = [
        Cue::Join,
        Cue::Start,
        Cue::Round,
        Cue::Turn,
        Cue::Lock,
        Cue::Theirs,
        Cue::Right,
        Cue::Close,
        Cue::Tick,
        Cue::Up,
        Cue::Show,
        Cue::Out,
        Cue::Win,
    ];

    /// Its bells: when each is struck (s), its note (Hz) and how loud (1: as loud as any).
    fn bells(self) -> &'static [(f32, f32, f32)] {
        const C5: f32 = 523.25;
        const D5: f32 = 587.33;
        const E5: f32 = 659.26;
        const G5: f32 = 783.99;
        const A5: f32 = 880.0;
        const C6: f32 = 1046.5;
        const E6: f32 = 1318.5;
        const G6: f32 = 1568.0;
        match self {
            Cue::Join => &[(0.0, G5, 0.5), (0.1, C6, 0.45)],
            Cue::Start => &[
                (0.0, C5, 0.8),
                (0.13, E5, 0.8),
                (0.26, G5, 0.8),
                (0.42, C6, 1.0),
            ],
            Cue::Round => &[(0.0, G5, 0.7), (0.14, C6, 0.8)],
            Cue::Turn => &[(0.0, E5, 0.8), (0.12, A5, 0.9), (0.24, E6, 0.8)],
            Cue::Lock => &[(0.0, C6, 0.6)],
            Cue::Theirs => &[(0.0, A5, 0.25)],
            Cue::Right => &[(0.0, C6, 0.8), (0.09, E6, 0.9), (0.18, G6, 0.9)],
            Cue::Close => &[(0.0, D5, 0.6), (0.13, D5, 0.5)],
            Cue::Tick => &[(0.0, E6, 0.2)],
            Cue::Up => &[(0.0, G5, 0.7), (0.16, C5, 0.8)],
            Cue::Show => &[(0.0, C5, 0.6), (0.05, G5, 0.6), (0.1, E6, 0.6)],
            Cue::Out => &[(0.0, E5, 0.7), (0.2, C5, 0.7)],
            Cue::Win => &[
                (0.0, C5, 0.7),
                (0.11, E5, 0.7),
                (0.22, G5, 0.7),
                (0.33, C6, 0.9),
                (0.5, E6, 0.7),
                (0.5, G5, 0.5),
            ],
        }
    }
}

/// How loud the loudest is (1: as loud as sound gets): under a voice call, not over it.
const GAIN: f32 = 0.16;
/// How long a bell rings.
const RINGS: f32 = 1.3;

/// A cue's sound.
pub fn make(c: Cue) -> Pcm {
    let bells = c.bells();
    let last = bells.iter().map(|b| b.0).fold(0.0, f32::max);
    let n = ((last + RINGS) * RATE as f32) as usize;
    let mut out = vec![0f32; n];
    for (at, hz, loud) in bells {
        let from = (at * RATE as f32) as usize;
        for (i, o) in out[from..].iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            // (a small bell: the note, and what rings over it, gone sooner the higher it is)
            let ring = [
                (1.0, 1.0, 0.34),
                (2.0, 0.28, 0.2),
                (3.01, 0.1, 0.11),
                (4.2, 0.04, 0.06),
            ];
            let v: f32 = ring
                .iter()
                .map(|(k, a, d)| a * (-t / d).exp() * (std::f32::consts::TAU * hz * k * t).sin())
                .sum();
            // (struck softly, and quite gone at its end)
            let edge = (t / 0.006).min(1.0) * ((RINGS - t) / 0.1).clamp(0.0, 1.0);
            *o += v * edge * loud * GAIN;
        }
    }
    Pcm {
        left: out,
        right: None,
    }
}

/// What to hear when the game goes from `was` to `v`, for the person `me`.
pub fn cue(was: Option<&View>, v: &View, me: &str) -> Option<Cue> {
    let Some(was) = was else {
        return Some(Cue::Join);
    };
    let here = |v: &View| v.players.iter().filter(|p| p.here).count();
    if v.phase == Phase::Lobby {
        return (was.phase == Phase::Lobby && here(v) > here(was)).then_some(Cue::Join);
    }
    if v.game != was.game {
        return Some(Cue::Start);
    }
    let on = v.drawer == me || (v.teams() && v.drawer2 == me);
    if (v.phase, v.turn) != (was.phase, was.turn) {
        return match v.phase {
            Phase::Lobby | Phase::Getting => None,
            Phase::Picking if on => Some(Cue::Turn),
            Phase::Picking => Some(Cue::Round),
            Phase::Looking => Some(Cue::Round),
            // (picked, and off they go)
            Phase::Drawing if was.phase == Phase::Picking => (!on).then_some(Cue::Round),
            // (the picture's gone: now)
            Phase::Drawing if v.kind == Kind::Memory => Some(Cue::Turn),
            Phase::Drawing if !v.kind.at_once() && on => Some(Cue::Turn),
            Phase::Drawing if v.kind == Kind::Spy && v.round == was.round => Some(Cue::Theirs),
            Phase::Drawing => Some(Cue::Round),
            Phase::Handing => Some(Cue::Up),
            Phase::Naming if on => Some(Cue::Turn),
            Phase::Shown if v.kind == Kind::Memory && v.loser == me => Some(Cue::Out),
            Phase::Voting | Phase::Naming | Phase::Shown | Phase::Reveal => Some(Cue::Show),
            Phase::Over => Some(Cue::Win),
        };
    }
    if v.step != was.step && v.phase == Phase::Reveal {
        return Some(Cue::Show);
    }
    // the same turn: someone guessed it, or theirs is in
    let count = |v: &View, me: &str, not: bool| {
        let of = v.players.iter().filter(|p| (p.id == me) != not);
        let (mut got, mut done) = (0, 0);
        for p in of {
            got += usize::from(p.place.is_some());
            done += usize::from(p.done);
        }
        (got, done)
    };
    let ((g0, _), (g1, _)) = (count(was, me, false), count(v, me, false));
    let ((o0, d0), (o1, d1)) = (count(was, me, true), count(v, me, true));
    let in_hand = matches!(v.phase, Phase::Drawing | Phase::Voting);
    if in_hand && g1 > g0 {
        Some(Cue::Right)
    } else if in_hand && (o1 > o0 || d1 > d0) {
        Some(Cue::Theirs)
    } else {
        None
    }
}

/// Plays them (each app its own).
#[derive(Default)]
pub struct Sounds {
    player: Option<Player>,
    made: HashMap<Cue, Arc<Pcm>>,
    /// still ringing: what, and since when
    ringing: Vec<(Arc<Pcm>, Instant)>,
}

impl Sounds {
    pub fn play(&mut self, cues: &[Cue], now: Instant) {
        if cues.is_empty() {
            return;
        }
        let long = |p: &Arc<Pcm>| Duration::from_secs_f64(p.len() as f64 / RATE as f64);
        self.ringing.retain(|(p, t)| now < *t + long(p));
        for c in cues {
            let p = self.made.entry(*c).or_insert_with(|| Arc::new(make(*c)));
            self.ringing.push((p.clone(), now));
        }
        // (a snippet takes the place of the one before: what still rings goes on in it)
        let since =
            |t: Instant| (now.saturating_duration_since(t).as_secs_f64() * RATE as f64) as i64;
        let voices: Vec<Voice> = self
            .ringing
            .iter()
            .map(|(p, t)| Voice {
                pcm: p.clone(),
                start: -since(*t),
                gain: 1.0,
                env: Arc::default(),
            })
            .collect();
        let left = |v: &Voice| v.pcm.len() as i64 + v.start;
        let len = voices.iter().map(left).max().unwrap_or(0).max(1) as u32;
        let player = self
            .player
            .get_or_insert_with(|| Player::new(super::super::sound::output(), false));
        player.collect();
        player.send(Cmd::Snippet { voices, at: 0, len });
    }

    /// Once a loop: the output rests while nothing rings.
    pub fn rest(&mut self, now: Instant) {
        let Some(p) = self.player.as_mut().filter(|p| p.running()) else {
            return;
        };
        let last = self.ringing.iter().map(|r| r.1).max();
        if last.is_none_or(|t| now > t + Duration::from_secs(4)) {
            self.ringing.clear();
            p.run(false);
        }
    }

    /// Opened before it's needed: the first bell isn't late.
    pub fn prepare(&mut self) {
        self.player
            .get_or_insert_with(|| Player::new(super::super::sound::output(), false))
            .prepare();
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing;
    use super::*;

    #[test]
    fn they_are_soft_short_and_all_different() {
        let mut all: Vec<Vec<f32>> = Vec::new();
        for c in Cue::ALL {
            let p = make(c);
            let top = p.left.iter().fold(0f32, |a, v| a.max(v.abs()));
            assert!(top > 0.02 && top < 0.45, "{c:?}: {top}");
            assert!(p.len() < 2 * RATE as usize, "{c:?}");
            // (no click at either end)
            assert!(p.left[0].abs() < 1e-3 && p.left[p.len() - 1].abs() < 1e-3);
            assert!(!all.contains(&p.left), "{c:?} is another's");
            all.push(p.left);
        }
    }

    #[test]
    fn everyone_hears_their_own() {
        let (mut g, now) = playing(Kind::Spy, 3);
        let v = g.view.clone();
        let first = v.drawer.clone();
        let other = v.players.iter().find(|p| p.id != first).unwrap().id.clone();
        assert_eq!(cue(None, &v, "0"), Some(Cue::Join));
        let lobby = View {
            phase: Phase::Lobby,
            game: 0,
            ..v.clone()
        };
        assert_eq!(cue(Some(&lobby), &v, "0"), Some(Cue::Start));
        assert_eq!(cue(Some(&v), &v, "0"), None, "nothing happened");
        g.done(&first, now);
        let next = g.view.drawer.clone();
        assert_eq!(cue(Some(&v), &g.view, &next), Some(Cue::Turn));
        assert_eq!(cue(Some(&v), &g.view, &first), Some(Cue::Theirs));
        let was = g.view.clone();
        g.spy_end(true, now);
        assert_eq!(cue(Some(&was), &g.view, &other), Some(Cue::Show));

        // Sketch It: who guessed it, and the others
        let v = View {
            kind: Kind::Sketch,
            phase: Phase::Drawing,
            drawer: "0".into(),
            ..v
        };
        let mut w = v.clone();
        w.players[1].place = Some(0);
        assert_eq!(cue(Some(&v), &w, "1"), Some(Cue::Right));
        assert_eq!(cue(Some(&v), &w, "2"), Some(Cue::Theirs));
    }

    #[test]
    fn a_bell_goes_on_under_the_next() {
        let mut s = Sounds::default();
        let now = Instant::now();
        s.play(&[Cue::Start], now);
        s.play(&[Cue::Tick], now + Duration::from_millis(300));
        assert_eq!(s.ringing.len(), 2);
        s.play(&[Cue::Tick], now + Duration::from_secs(5));
        assert_eq!(s.ringing.len(), 1, "the first ones are over");
        s.rest(now + Duration::from_secs(60));
        assert!(!s.player.as_ref().unwrap().running());
    }
}
