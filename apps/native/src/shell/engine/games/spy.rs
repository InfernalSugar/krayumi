//! Spy: everyone's told the word but one. Each in turn adds exactly one stroke to the same
//! drawing, and when it's come round to the first again they go again, until everyone has
//! made all their strokes ([`super::rules::View::strokes`]). Then they vote on who the spy
//! is. Wrong (or no clear answer): the spy wins the round. Right: the spy has one guess at
//! the word, and still wins with it. Either way, who it was and the word show. The next
//! round has another word and another spy; the most points after the last one wins.

use std::time::{Duration, Instant};

use super::rules::{Fit, Game, Phase, fits};

pub const VOTE: Duration = Duration::from_secs(60);
pub const LAST_GUESS: Duration = Duration::from_secs(30);
/// How long the spy and the word show.
pub const REVEAL: Duration = Duration::from_secs(12);

/// Points: a spy nobody found; one found who knew the word; whoever voted for the spy when
/// that lost them the round; the others when it did, and when the spy got away.
const AWAY: u32 = 300;
const KNEW: u32 = 200;
const FOUND: u32 = 200;
const SAFE: u32 = 100;

impl Game {
    pub(super) fn spy_start(&mut self, now: Instant) {
        self.view.round = 0;
        self.spy_next_round(now);
    }

    /// Another word, another spy, a blank page; or the end.
    pub(super) fn spy_next_round(&mut self, now: Instant) {
        if self.view.round >= self.view.rounds || self.here() < self.view.kind.fewest() {
            self.view.drawer.clear();
            self.view.phase = Phase::Over;
            return;
        }
        self.view.round += 1;
        // (whoever came part way plays from here on)
        for p in &mut self.view.players {
            (p.gain, p.votes, p.done, p.sits) = (0, 0, false, false);
        }
        let here = self.view.players.iter().filter(|p| p.here);
        self.order = here.map(|p| p.id.clone()).collect();
        // (not always the same one first)
        let first = (self.view.round as usize - 1) % self.order.len();
        self.order.rotate_left(first);
        self.view.word.clear();
        self.view.said.clear();
        self.view.spy.clear();
        (self.view.caught, self.view.spy_won) = (false, false);
        self.word = self.a_word();
        let i = self.random(self.order.len());
        self.spy = self.order[i].clone();
        self.ballots.clear();
        self.at_order = 0;
        self.view.pass = 1;
        // (one drawing for the whole round)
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
                // (round to the first one again)
                None if self.view.pass < self.view.strokes => {
                    self.view.pass += 1;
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
            self.spy_end(!self.view.caught, now);
        }
    }

    pub(super) fn spy_named(&mut self, text: &str, now: Instant) {
        self.view.said = text.to_string();
        let right = fits(text, &self.word) == Fit::Right;
        self.spy_end(right, now);
    }

    /// The round's over: the spy and the word are told, and the points given.
    pub(super) fn spy_end(&mut self, spy_wins: bool, now: Instant) {
        self.view.spy = self.spy.clone();
        self.view.spy_won = spy_wins;
        self.view.word = self.word.first().cloned().unwrap_or_default();
        self.view.used.push(self.view.word.clone());
        self.view.drawer.clear();
        for id in self.order.clone() {
            let knew = self.ballots.iter().any(|b| b.0 == id && b.1 == self.spy);
            let gain = match (id == self.spy, spy_wins) {
                (true, true) if self.view.caught => KNEW,
                (true, true) => AWAY,
                (true, false) => 0,
                (false, false) if knew => FOUND,
                (false, false) => SAFE,
                // (right about who it was, all the same)
                (false, true) if knew => SAFE,
                (false, true) => 0,
            };
            if let Some(p) = self.at(&id).filter(|p| p.here) {
                p.gain = gain;
                p.score += gain;
            }
        }
        self.view.phase = Phase::Shown;
        self.ends = now + REVEAL;
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Kind, tests::playing};
    use super::*;

    /// `strokes` each made, in the order they go in.
    fn all_draw(g: &mut Game, strokes: u32, now: Instant) {
        let order = g.order.clone();
        let spy = g.spy.clone();
        for pass in 1..=strokes {
            for id in &order {
                assert_eq!(
                    (g.view.phase, g.view.drawer.as_str(), g.view.pass),
                    (Phase::Drawing, id.as_str(), pass)
                );
                let told = g.secret(id);
                assert_eq!((told.spy, told.word.is_none()), (*id == spy, *id == spy));
                assert!(
                    g.view.spy.is_empty() && g.view.word.is_empty(),
                    "not given away"
                );
                assert!(!g.done("9", now) && g.done(id, now), "submitted");
            }
        }
        assert_eq!(g.view.phase, Phase::Voting);
    }

    /// Four players, their strokes done, about to vote.
    fn at_the_vote() -> (Game, Instant, String, Vec<String>) {
        let (mut g, now) = playing(Kind::Spy, 4);
        all_draw(&mut g, 2, now);
        let spy = g.spy.clone();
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

    fn score(g: &Game, id: &str) -> u32 {
        g.view.player(id).unwrap().score
    }

    #[test]
    fn it_goes_round_until_everyone_has_made_their_strokes() {
        let mut g = Game::new(Kind::Spy, 3);
        for i in 0..3 {
            g.join(&i.to_string(), "P");
        }
        assert!(g.set("strokes", 2) && g.set("rounds", 1));
        assert_eq!((g.view.strokes, g.view.rounds), (3, 2));
        let mut now = Instant::now();
        assert!(g.start(now));
        let page = g.view.page;
        let mut words = Vec::new();
        for round in 1..=2 {
            assert_eq!(g.view.round, round);
            all_draw(&mut g, 3, now);
            assert_eq!(g.view.page, page + round - 1, "one page a round");
            now += VOTE;
            assert!(g.tick(now));
            // told to everyone, every round
            assert_eq!((g.view.phase, &g.view.spy), (Phase::Shown, &g.spy));
            assert!(!g.view.word.is_empty());
            words.push(g.view.word.clone());
            now += REVEAL;
            assert!(g.tick(now));
        }
        assert_eq!(g.view.phase, Phase::Over);
        assert_ne!(words[0], words[1]);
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
        assert_eq!((g.view.phase, g.view.spy_won), (Phase::Shown, false));
        assert!(g.view.caught && !g.view.word.is_empty());
        assert_eq!((score(&g, &spy), score(&g, &rest[0])), (0, FOUND));
    }

    #[test]
    fn found_but_with_the_word_the_spy_wins() {
        let (mut g, now, spy, rest) = at_the_vote();
        accuse(&mut g, &spy, &rest, now);
        let word = g.word[0].to_uppercase();
        assert!(g.name(&spy, &word, now));
        assert!(g.view.spy_won && g.view.caught);
        assert_eq!((score(&g, &spy), score(&g, &rest[0])), (KNEW, SAFE));
        // out of time: that's a guess too
        let (mut g, now, spy, rest) = at_the_vote();
        accuse(&mut g, &spy, &rest, now);
        assert!(g.tick(now + LAST_GUESS));
        assert_eq!((g.view.phase, g.view.spy_won), (Phase::Shown, false));
    }

    #[test]
    fn the_wrong_one_a_tie_or_no_vote_and_the_spy_wins() {
        let (mut g, now, spy, rest) = at_the_vote();
        for id in [&spy, &rest[1], &rest[2]] {
            assert!(g.vote(id, &rest[0], now));
        }
        assert!(g.vote(&rest[0], &spy, now));
        assert!(g.view.spy_won && !g.view.caught && g.view.phase == Phase::Shown);
        assert_eq!(score(&g, &spy), AWAY);
        assert_eq!((score(&g, &rest[0]), score(&g, &rest[1])), (SAFE, 0));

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
            (Phase::Shown, false),
            "the spy ran"
        );
        assert!(!g.view.word.is_empty());
        // three are still enough for the next round, two aren't
        let mut two = g.clone();
        assert!(g.tick(now + REVEAL));
        assert_eq!((g.view.phase, g.view.round), (Phase::Drawing, 2));
        assert!(!g.order.contains(&spy));
        two.present(&others[..2], now);
        assert!(two.tick(now + REVEAL));
        assert_eq!(two.view.phase, Phase::Over);
        // someone who comes part way only watches until the next round
        h.join("late", "Late");
        assert!(!h.secret("late").spy && h.secret("late").word.is_none());
        assert!(!h.vote("late", &spy, now));
        h.spy_end(true, now);
        assert!(h.tick(now + REVEAL));
        assert!(h.order.contains(&"late".to_string()));
    }

    /// The host left with the word: that round doesn't count, and the next one comes.
    #[test]
    fn the_host_leaving_ends_only_the_round() {
        let (g, now) = playing(Kind::Spy, 4);
        let mut n = Game::carry_on(g.view.clone(), 5, now);
        assert_eq!((n.view.phase, n.view.stopped), (Phase::Shown, false));
        assert!(n.view.word.is_empty() && n.view.spy.is_empty());
        n.present(&["1".into(), "2".into(), "3".into()], now);
        assert!(n.tick(now + Duration::from_secs(60)));
        assert_eq!((n.view.phase, n.view.round), (Phase::Drawing, 2));
        assert_eq!(n.order.len(), 3);
    }
}
