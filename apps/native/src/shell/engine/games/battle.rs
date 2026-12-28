//! Battle: everyone draws the same prompt at once, out of the others' sight, then votes for
//! the best one. The most votes get the most points ([`super::rules::place_points`]), fewer
//! votes fewer, and none none. With silly rules on, each round has one ([`super::twist`]).
//!
//! Finish It is played the same, from a squiggle ([`super::finish`]) instead of a prompt.

use std::time::{Duration, Instant};

use super::rules::{Entry, Game, HAND, Kind, Phase, place_points};
use super::twist::Twist;

pub const VOTE: Duration = Duration::from_secs(45);
pub const RESULTS: Duration = Duration::from_secs(10);

pub fn prompts() -> Vec<&'static str> {
    include_str!("prompts.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

impl Game {
    pub(super) fn battle_round(&mut self, now: Instant) {
        if self.view.kind == Kind::Finish {
            self.view.seed = self.random(u32::MAX as usize) as u32;
        } else {
            self.battle_prompt();
        }
        self.view.twist = if self.view.kind == Kind::Battle && self.view.extra {
            // (never the same one twice running)
            let others: Vec<Twist> = Twist::ALL
                .into_iter()
                .filter(|t| *t != self.view.twist)
                .collect();
            others[self.random(others.len())]
        } else {
            Twist::None
        };
        for p in &mut self.view.players {
            (p.gain, p.votes, p.place, p.done, p.sits) = (0, 0, None, false, false);
        }
        self.view.entries.clear();
        self.authors.clear();
        self.ballots.clear();
        self.view.turn += 1;
        self.view.page += 1;
        self.view.phase = Phase::Drawing;
        self.ends = now + Duration::from_secs(self.view.secs as u64);
    }

    fn battle_prompt(&mut self) {
        let all = prompts();
        let mut left: Vec<&str> = all
            .iter()
            .copied()
            .filter(|p| !self.view.used.iter().any(|u| u == p))
            .collect();
        if left.is_empty() {
            left = all;
        }
        let i = self.random(left.len());
        self.view.word = left[i].to_string();
        self.view.used.push(left[i].to_string());
    }

    /// The pens down: each app sends its drawing.
    pub(super) fn battle_hand(&mut self, now: Instant) {
        self.no_one_done();
        self.view.phase = Phase::Handing;
        self.ends = now + HAND;
    }

    pub(super) fn battle_got(&mut self, from: &str, now: Instant) -> bool {
        if self.authors.iter().any(|a| a == from) {
            return false;
        }
        self.authors.push(from.to_string());
        if self.all_done() {
            self.battle_vote(now);
        }
        true
    }

    /// The drawings side by side, in no order anyone could tell whose is whose by.
    pub(super) fn battle_vote(&mut self, now: Instant) {
        for i in (1..self.authors.len()).rev() {
            let k = self.random(i + 1);
            self.authors.swap(i, k);
        }
        self.view.entries = vec![Entry::default(); self.authors.len()];
        self.no_one_done();
        self.view.phase = Phase::Voting;
        self.ends = now + VOTE;
        // (one drawing, or none: nothing to choose between)
        if self.authors.len() < 2 {
            self.battle_results(now);
        }
    }

    pub(super) fn battle_ballot(&mut self, from: &str, what: &str) -> Option<String> {
        let author = self.authors.get(what.parse::<usize>().ok()?)?;
        (author != from).then(|| author.clone())
    }

    pub(super) fn battle_results(&mut self, now: Instant) {
        let votes = |id: &String| self.ballots.iter().filter(|(_, to)| to == id).count() as u32;
        let count: Vec<u32> = self.authors.iter().map(votes).collect();
        self.view.entries = self
            .authors
            .iter()
            .zip(&count)
            .map(|(by, n)| Entry {
                by: by.clone(),
                votes: *n,
            })
            .collect();
        for (id, n) in self.authors.clone().iter().zip(&count) {
            // (as many votes: the same place, and the next one after them all)
            let place = count.iter().filter(|x| *x > n).count();
            let gain = if *n > 0 { place_points(place) } else { 0 };
            if let Some(p) = self.at(id) {
                (p.votes, p.gain) = (*n, gain);
                p.place = (*n > 0).then_some(place as u32);
                p.score += gain;
            }
        }
        self.view.phase = Phase::Shown;
        self.ends = now + RESULTS;
    }

    pub(super) fn battle_next(&mut self, now: Instant) {
        if self.view.round >= self.view.rounds {
            self.view.phase = Phase::Over;
            return;
        }
        self.view.round += 1;
        self.battle_round(now);
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing;
    use super::*;

    fn at_the_vote(n: usize) -> (Game, Instant) {
        let (mut g, now) = playing(Kind::Battle, n);
        assert_eq!(g.view.phase, Phase::Drawing);
        assert!(!g.view.word.is_empty(), "everyone's told the prompt");
        assert!(g.done("0", now) && !g.done("0", now), "once");
        assert!(!g.got("1", now), "no drawing before the time's up");
        assert!(g.tick(now + Duration::from_secs(g.view.secs as u64)));
        for i in 0..n {
            assert_eq!(g.view.phase, Phase::Handing);
            assert!(g.got(&i.to_string(), now));
        }
        assert_eq!(g.view.phase, Phase::Voting);
        assert!(g.view.entries.iter().all(|e| e.by.is_empty()), "no names");
        (g, now)
    }

    fn vote(g: &mut Game, from: &str, to: &str, now: Instant) -> bool {
        let n = g.authors.iter().position(|a| a == to).unwrap();
        g.vote(from, &n.to_string(), now)
    }

    #[test]
    fn plenty_of_prompts_each_once() {
        let mut p = prompts();
        assert!(p.len() >= 100, "{}", p.len());
        assert!(p.iter().all(|x| x.len() <= 40));
        p.sort_unstable();
        let n = p.len();
        p.dedup();
        assert_eq!(p.len(), n);
    }

    #[test]
    fn more_votes_more_points_and_none_for_none() {
        let (mut g, now) = at_the_vote(5);
        assert!(!vote(&mut g, "0", "0", now), "not for your own");
        assert!(!g.vote("0", "77", now) && !g.vote("9", "0", now));
        assert!(vote(&mut g, "0", "1", now));
        assert!(!vote(&mut g, "0", "2", now), "one each");
        for (from, to) in [("2", "1"), ("3", "1"), ("1", "2"), ("4", "2")] {
            assert!(vote(&mut g, from, to, now));
        }
        assert_eq!(g.view.phase, Phase::Shown, "everyone voted");
        let score = |i: usize| g.view.players[i].score;
        assert_eq!((score(1), score(2)), (500, 400));
        assert_eq!((score(0), score(3), score(4)), (0, 0, 0));
        assert!(g.view.entries.iter().all(|e| !e.by.is_empty()), "names now");
    }

    #[test]
    fn a_tie_pays_the_same_and_rounds_go_on() {
        let (mut g, now) = at_the_vote(3);
        for (from, to) in [("0", "1"), ("1", "2"), ("2", "0")] {
            assert!(vote(&mut g, from, to, now));
        }
        assert!(g.view.players.iter().all(|p| p.score == 500));
        let first = g.view.word.clone();
        assert!(g.tick(now + RESULTS));
        assert_eq!((g.view.round, g.view.phase), (2, Phase::Drawing));
        assert_ne!(g.view.word, first);
    }

    #[test]
    fn someone_leaving_or_not_answering_holds_nobody_up() {
        let (mut g, now) = playing(Kind::Battle, 3);
        for i in ["0", "1", "2"] {
            g.done(i, now);
        }
        assert_eq!(g.view.phase, Phase::Handing, "all done early");
        g.got("0", now);
        g.got("1", now);
        assert!(g.present(&["0".into(), "1".into()], now));
        assert_eq!(g.view.phase, Phase::Voting, "the one missing has gone");
        assert!(g.tick(now + HAND + VOTE), "nobody votes");
        assert_eq!(g.view.phase, Phase::Shown);
        assert!(g.view.players.iter().all(|p| p.score == 0));
    }

    #[test]
    fn a_silly_rule_a_round_when_asked_for() {
        let (g, _) = playing(Kind::Battle, 3);
        assert_eq!(g.view.twist, Twist::None, "off unless it's turned on");
        let mut now = Instant::now();
        let mut g = Game::new(Kind::Battle, 5);
        for i in ["0", "1", "2"] {
            g.join(i, i);
        }
        assert!(g.set("extra", 1) && g.set("rounds", 3));
        g.start(now);
        let mut last = Twist::None;
        for _ in 0..4 {
            assert!(g.view.twist != last && g.view.twist != Twist::None);
            last = g.view.twist;
            for _ in 0..3 {
                now += Duration::from_secs(400);
                g.tick(now);
            }
            assert_eq!(g.view.phase, Phase::Drawing);
        }
        // another game picked: it's off again
        g.view.phase = Phase::Lobby;
        g.set("kind", 0);
        assert!(!g.view.extra);
    }

    #[test]
    fn finish_it_deals_a_squiggle_and_is_voted_on() {
        let (mut g, now) = playing(Kind::Finish, 3);
        let seed = g.view.seed;
        assert!(g.view.word.is_empty() && g.view.phase == Phase::Drawing);
        for i in ["0", "1", "2"] {
            assert!(g.done(i, now));
        }
        for i in ["0", "1", "2"] {
            assert!(g.got(i, now));
        }
        for i in ["0", "1"] {
            assert!(vote(&mut g, i, "2", now));
        }
        assert!(vote(&mut g, "2", "0", now));
        assert_eq!(g.view.players[2].score, 500);
        assert!(g.tick(now + RESULTS));
        assert!(g.view.phase == Phase::Drawing && g.view.seed != seed);
    }
}
