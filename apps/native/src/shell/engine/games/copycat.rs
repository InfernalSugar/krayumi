//! Copycat and Blind Guide: a picture (Memory's: a photo or a line picture) to draw,
//! scored by how alike the drawing is. The score is the points.
//!
//! - **Copycat:** it stays beside the page, everyone copies it, and it gets harder every
//!   round.
//! - **Blind Guide:** one sees it and says what it looks like; the others draw what they
//!   hear. The guide gets the average of their scores. In a round everyone guides once.
//!   Which picture it is goes to the guide's app alone until the drawings are in.

use std::time::{Duration, Instant};

#[cfg(test)]
use super::memory;
use super::rules::{Entry, Game, HAND, Kind, Phase, SHOW, plain};

pub const RESULTS: Duration = Duration::from_secs(12);
/// Drawn from words alone: more room than from memory.
pub const HEARD: f64 = 2.2;

/// Whether a guide's words give the picture away: the name of something in it, or a word of
/// one.
pub fn gives_away(text: &str, names: &[String]) -> bool {
    let said: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .map(plain)
        .filter(|w| !w.is_empty())
        .collect();
    names.iter().any(|name| {
        // (in one: "snow man", "snow-man")
        said.concat().contains(&plain(name))
            || name
                .split_whitespace()
                .map(plain)
                .filter(|w| w.len() > 2)
                .any(|w| {
                    said.iter()
                        .any(|s| *s == w || *s == format!("{w}s") || *s == format!("{w}es"))
                })
    })
}

impl Game {
    pub(super) fn copy_start(&mut self, now: Instant) {
        self.view.round = u32::from(self.view.kind == Kind::Guide);
        self.copy_round(now);
    }

    /// Which picture this round's is, whoever's told (the host's app).
    pub fn picture(&self) -> u32 {
        self.picture
    }

    /// The next picture (or guide), or the end.
    fn copy_round(&mut self, now: Instant) {
        let guided = self.view.kind == Kind::Guide;
        if guided {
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
        } else {
            if self.view.round >= self.view.rounds {
                self.view.phase = Phase::Over;
                return;
            }
            self.view.round += 1;
        }
        for p in &mut self.view.players {
            (p.gain, p.place, p.done, p.sits) = (0, None, false, false);
        }
        self.view.level = if guided {
            1 + self.random(2) as u32
        } else {
            self.view.round + 1
        };
        self.picture = self.fresh_seed(self.view.level);
        self.view.seed = if guided { 0 } else { self.picture };
        self.view.entries.clear();
        self.marks.clear();
        self.view.turn += 1;
        self.view.page += 1;
        self.picture_first(now);
    }

    pub(super) fn copy_draw(&mut self, now: Instant) {
        self.guide_waits();
        self.view.phase = Phase::Drawing;
        self.ends = now + Duration::from_secs(self.view.secs as u64);
    }

    /// The guide has nothing to hand in.
    fn guide_waits(&mut self) {
        if self.view.kind == Kind::Guide {
            let d = self.view.drawer.clone();
            if let Some(p) = self.at(&d) {
                p.done = true;
            }
        }
    }

    pub(super) fn copy_hand(&mut self, now: Instant) {
        self.no_one_done();
        self.guide_waits();
        self.view.phase = Phase::Handing;
        self.ends = now + HAND;
    }

    /// Someone's drawing, scored.
    pub(super) fn copy_marked(&mut self, from: &str, score: u32, now: Instant) -> bool {
        if self.view.phase != Phase::Handing
            || !self.view.draws(from)
            || self.marks.iter().any(|m| m.0 == from)
        {
            return false;
        }
        self.marks.push((from.to_string(), score));
        if let Some(p) = self.at(from) {
            p.done = true;
        }
        if self.all_done() {
            self.copy_results(now);
        }
        true
    }

    pub(super) fn copy_results(&mut self, now: Instant) {
        let mut all = self.marks.clone();
        all.sort_by_key(|m| std::cmp::Reverse(m.1));
        for (id, n) in &all {
            let place = all.iter().filter(|m| m.1 > *n).count() as u32;
            if let Some(p) = self.at(id) {
                (p.gain, p.place) = (*n, Some(place));
                p.score += n;
            }
        }
        if self.view.kind == Kind::Guide && !all.is_empty() {
            let sum: u32 = all.iter().map(|m| m.1).sum();
            let gain = (sum as f32 / all.len() as f32).round() as u32;
            let d = self.view.drawer.clone();
            if let Some(p) = self.at(&d) {
                p.gain = gain;
                p.score += gain;
            }
        }
        self.view.entries = all
            .into_iter()
            .map(|(by, votes)| Entry { by, votes })
            .collect();
        self.view.seed = self.picture;
        self.picture_told();
        self.view.phase = Phase::Shown;
        self.ends = now + RESULTS;
    }

    /// The guide left: on to the next one.
    pub(super) fn copy_void(&mut self, now: Instant) {
        self.marks.clear();
        self.view.entries.clear();
        self.view.phase = Phase::Shown;
        self.ends = now + SHOW;
    }

    pub(super) fn copy_next(&mut self, now: Instant) {
        self.copy_round(now);
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing;
    use super::*;

    #[test]
    fn the_closest_copy_gets_the_most() {
        let (mut g, mut now) = playing(Kind::Copycat, 3);
        let mut levels = Vec::new();
        for round in 1..=3 {
            assert_eq!((g.view.round, g.view.phase), (round, Phase::Drawing));
            levels.push(g.view.level);
            assert_eq!(g.view.seed, g.picture(), "everyone sees it");
            for i in ["0", "1", "2"] {
                assert!(!g.marked(i, 50, now), "not before the time's up");
                assert!(g.done(i, now) && !g.done(i, now));
            }
            for (i, n) in [("0", 70), ("1", 90), ("2", 40)] {
                assert!(g.marked(i, n, now) && !g.marked(i, 99, now));
            }
            assert_eq!(g.view.phase, Phase::Shown);
            assert_eq!(g.view.entries[0].by, "1", "best first");
            now += RESULTS;
            assert!(g.tick(now));
        }
        assert_eq!(g.view.phase, Phase::Over);
        assert!(levels.windows(2).all(|w| w[1] > w[0]), "harder");
        let score = |i: usize| g.view.players[i].score;
        assert_eq!([score(0), score(1), score(2)], [210, 270, 120]);
    }

    #[test]
    fn everyone_guides_once_and_only_the_guide_knows() {
        let (mut g, mut now) = playing(Kind::Guide, 3);
        for i in 0..3 {
            let guide = i.to_string();
            assert_eq!(g.view.drawer, guide);
            for k in 0..3 {
                let told = g.secret(&k.to_string()).seed;
                assert_eq!(told, (k == i).then_some(g.picture()));
            }
            assert_eq!(g.view.seed, 0, "not in what everyone's sent");
            assert!(!g.done(&guide, now) && !g.view.draws(&guide));
            let rest: Vec<String> = (0..3).filter(|k| *k != i).map(|k| k.to_string()).collect();
            for id in &rest {
                assert!(g.done(id, now));
            }
            assert_eq!(g.view.phase, Phase::Handing, "nobody waits for the guide");
            assert!(!g.marked(&guide, 100, now));
            assert!(g.marked(&rest[0], 60, now) && g.marked(&rest[1], 81, now));
            assert_eq!(g.view.player(&guide).unwrap().gain, 71, "the average");
            assert_eq!(g.view.seed, g.picture(), "and now it shows");
            now += RESULTS;
            assert!(g.tick(now));
        }
        assert_eq!(g.view.phase, Phase::Over);
    }

    #[test]
    fn leaving_holds_nobody_up() {
        let ids = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (mut g, now) = playing(Kind::Guide, 4);
        g.present(&ids(&["1", "2", "3"]), now);
        assert_eq!(g.view.phase, Phase::Shown, "the guide's gone");
        assert!(g.view.entries.is_empty() && g.tick(now + SHOW));
        assert_eq!(g.view.drawer, "1");
        g.done("2", now);
        g.present(&ids(&["1", "2"]), now);
        assert_eq!(g.view.phase, Phase::Handing, "the last one drawing left");
        // nothing came in time: nobody scores
        assert!(g.tick(now + HAND + SHOW));
        assert_eq!(g.view.phase, Phase::Shown);
        assert!(g.view.players.iter().all(|p| p.score == 0));
    }

    #[test]
    fn the_guide_cant_say_what_it_is() {
        let find = |want: &str| {
            (0..4000)
                .find(|s| memory::names(1, *s) == [want])
                .expect("one of the pictures")
        };
        let boat = find("sailing boat");
        for t in ["it's a boat", "BOATS!", "sailing-boat", "a sailingboat"] {
            assert!(gives_away(t, &memory::names(1, boat)), "{t}");
        }
        for t in ["a triangle on a stick", "wide at the top", ""] {
            assert!(!gives_away(t, &memory::names(1, boat)), "{t}");
        }
        assert!(gives_away("snow man", &memory::names(1, find("snowman"))));
        assert!(!gives_away(
            "a keyhole shape",
            &memory::names(1, find("cup"))
        ));
    }
}
