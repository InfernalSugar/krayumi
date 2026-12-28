//! Spy: everyone's told the word but one. Each in turn adds exactly one stroke to the same
//! drawing. Then they vote on who the spy is. Wrong (or no clear answer): the spy wins.
//! Right: the spy has one guess at the word, and still wins with it.

use std::time::{Duration, Instant};

use super::rules::{Fit, Game, Phase, fits};

pub const VOTE: Duration = Duration::from_secs(60);
pub const LAST_GUESS: Duration = Duration::from_secs(30);

impl Game {
    pub(super) fn spy_start(&mut self, now: Instant) {
        self.word = self.a_word();
        let i = self.random(self.order.len());
        self.spy = self.order[i].clone();
        self.ballots.clear();
        self.at_order = 0;
        // (one drawing for the whole game)
        self.view.page += 1;
        self.spy_turn(now);
    }

    fn spy_turn(&mut self, now: Instant) {
        loop {
            match self.order.get(self.at_order).cloned() {
                Some(id) if self.is_here(&id) => {
                    self.view.drawer = id;
                    self.view.turn += 1;
                    self.view.phase = Phase::Drawing;
                    self.ends = now + Duration::from_secs(self.view.secs as u64);
                    return;
                }
                Some(_) => self.at_order += 1,
                None if self.view.round < self.view.rounds => {
                    self.view.round += 1;
                    self.at_order = 0;
                }
                None => {
                    self.view.drawer.clear();
                    self.no_one_done();
                    self.view.phase = Phase::Voting;
                    self.ends = now + VOTE;
                    return;
                }
            }
        }
    }

    pub(super) fn spy_next(&mut self, now: Instant) {
        self.at_order += 1;
        self.spy_turn(now);
    }

    pub(super) fn spy_ballot(&self, from: &str, who: &str) -> Option<String> {
        (from != who && self.order.iter().any(|p| p == who)).then(|| who.to_string())
    }

    pub(super) fn spy_count(&mut self, now: Instant) {
        for p in &mut self.view.players {
            p.votes = self.ballots.iter().filter(|(_, to)| *to == p.id).count() as u32;
        }
        let most = self.view.players.iter().map(|p| p.votes).max().unwrap_or(0);
        let top: Vec<&str> = self
            .view
            .players
            .iter()
            .filter(|p| p.votes == most && most > 0)
            .map(|p| p.id.as_str())
            .collect();
        self.view.spy = self.spy.clone();
        // (a tie accuses nobody)
        self.view.caught = top == [self.spy.as_str()];
        if self.view.caught && self.is_here(&self.spy.clone()) {
            self.view.drawer = self.spy.clone();
            self.view.phase = Phase::Naming;
            self.ends = now + LAST_GUESS;
        } else {
            self.spy_end(!self.view.caught);
        }
    }

    pub(super) fn spy_named(&mut self, text: &str) {
        self.view.said = text.to_string();
        let right = fits(text, &self.word) == Fit::Right;
        self.spy_end(right);
    }

    pub(super) fn spy_end(&mut self, spy_wins: bool) {
        self.view.spy = self.spy.clone();
        self.view.spy_won = spy_wins;
        self.view.word = self.word.first().cloned().unwrap_or_default();
        self.view.used.push(self.view.word.clone());
        self.view.phase = Phase::Over;
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Kind, tests::playing};
    use super::*;

    /// Four players, their strokes done, about to vote.
    fn at_the_vote() -> (Game, Instant, String, Vec<String>) {
        let (mut g, now) = playing(Kind::Spy, 4);
        let spy = g.spy.clone();
        for i in 0..4 {
            let id = i.to_string();
            assert_eq!(
                (g.view.phase, g.view.drawer.as_str()),
                (Phase::Drawing, &*id)
            );
            let told = g.secret(&id);
            assert_eq!((told.spy, told.word.is_none()), (id == spy, id == spy));
            assert!(
                g.view.spy.is_empty() && g.view.word.is_empty(),
                "not given away"
            );
            assert!(!g.done("9", now) && g.done(&id, now), "submitted");
        }
        assert_eq!(g.view.phase, Phase::Voting, "one stroke each");
        let rest = (0..4)
            .map(|i| i.to_string())
            .filter(|i| *i != spy)
            .collect();
        (g, now, spy, rest)
    }

    fn accuse(g: &mut Game, spy: &str, rest: &[String], now: Instant) {
        assert!(!g.vote(spy, spy, now), "not yourself");
        for r in rest {
            assert!(g.vote(r, spy, now));
        }
        assert!(g.vote(spy, &rest[0], now));
    }

    #[test]
    fn found_and_without_the_word_the_spy_loses() {
        let (mut g, now, spy, rest) = at_the_vote();
        accuse(&mut g, &spy, &rest, now);
        assert_eq!((g.view.phase, &g.view.drawer), (Phase::Naming, &spy));
        assert!(
            g.view.word.is_empty(),
            "the word isn't out while they guess"
        );
        assert!(!g.name(&rest[0], "x", now));
        assert!(g.name(&spy, "zzz", now));
        assert_eq!((g.view.phase, g.view.spy_won), (Phase::Over, false));
        assert!(g.view.caught && !g.view.word.is_empty());
    }

    #[test]
    fn found_but_with_the_word_the_spy_wins() {
        let (mut g, now, spy, rest) = at_the_vote();
        accuse(&mut g, &spy, &rest, now);
        let word = g.word[0].to_uppercase();
        assert!(g.name(&spy, &word, now));
        assert!(g.view.spy_won && g.view.caught);
        // out of time: that's a guess too
        let (mut g, now, spy, rest) = at_the_vote();
        accuse(&mut g, &spy, &rest, now);
        assert!(g.tick(now + LAST_GUESS));
        assert_eq!((g.view.phase, g.view.spy_won), (Phase::Over, false));
    }

    #[test]
    fn the_wrong_one_a_tie_or_no_vote_and_the_spy_wins() {
        let (mut g, now, spy, rest) = at_the_vote();
        for id in [&spy, &rest[1], &rest[2]] {
            assert!(g.vote(id, &rest[0], now));
        }
        assert!(g.vote(&rest[0], &spy, now));
        assert!(g.view.spy_won && !g.view.caught && g.view.phase == Phase::Over);

        let (mut g, now, spy, rest) = at_the_vote();
        g.vote(&rest[0], &spy, now);
        g.vote(&rest[1], &spy, now);
        g.vote(&rest[2], &rest[0], now);
        g.vote(&spy, &rest[0], now);
        assert!(g.view.spy_won, "a tie");

        let (mut g, now, ..) = at_the_vote();
        assert!(g.tick(now + VOTE));
        assert!(g.view.spy_won, "nobody voted");
    }

    #[test]
    fn people_leaving() {
        let (mut g, now) = playing(Kind::Spy, 4);
        let spy = g.spy.clone();
        let others: Vec<String> = (0..4)
            .map(|i| i.to_string())
            .filter(|i| *i != spy)
            .collect();
        let mut h = g.clone();
        g.present(&others, now);
        assert_eq!(
            (g.view.phase, g.view.spy_won),
            (Phase::Over, false),
            "the spy ran"
        );
        // someone who comes part way only watches: they'd not know who's who
        h.join("late", "Late");
        assert!(!h.secret("late").spy && h.secret("late").word.is_none());
        assert!(!h.vote("late", &spy, now));
    }
}
