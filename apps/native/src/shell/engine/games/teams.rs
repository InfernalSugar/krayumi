//! Sketch It in two teams: both teams get the same word, each has someone drawing it, and
//! the first team to guess its own drawer's takes the points. Neither sees the other's
//! drawing or guesses while it's on. Everyone in a team has the team's points.

use std::time::Instant;

use super::rules::{Game, Phase, quick_points};

pub const NAMES: [&str; 2] = ["Red", "Blue"];

impl Game {
    /// The teams, dealt: as many in each as there can be.
    pub(super) fn teams_start(&mut self, now: Instant) {
        let n = self.view.players.len();
        let mut order: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let k = self.random(i + 1);
            order.swap(i, k);
        }
        for (k, i) in order.into_iter().enumerate() {
            self.view.players[i].team = k as u32 % 2;
        }
        self.teams_turn(now);
    }

    fn in_team(&self, team: u32) -> usize {
        self.view
            .players
            .iter()
            .filter(|p| p.here && p.team == team)
            .count()
    }

    /// Someone who comes part way: the smaller team, and its points.
    pub(super) fn teams_place(&self) -> (u32, u32) {
        let team = u32::from(self.in_team(1) < self.in_team(0));
        let of = self.view.players.iter().filter(|p| p.team == team);
        (team, of.map(|p| p.score).max().unwrap_or(0))
    }

    /// The next one of each team draws the next word. A round is everyone having drawn (in
    /// the smaller team someone may draw twice).
    pub(super) fn teams_turn(&mut self, now: Instant) {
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
        let mut two = [String::new(), String::new()];
        for (team, id) in two.iter_mut().enumerate() {
            let of: Vec<usize> = (0..self.view.players.len())
                .filter(|i| {
                    let p = &self.view.players[*i];
                    p.here && p.team == team as u32
                })
                .collect();
            if of.is_empty() {
                return self.stop();
            }
            let fresh = of.iter().copied().find(|i| !self.view.players[*i].drew);
            let i = match fresh {
                Some(i) => i,
                None => of[self.random(of.len())],
            };
            self.view.players[i].drew = true;
            *id = self.view.players[i].id.clone();
        }
        [self.view.drawer, self.view.drawer2] = two;
        self.offer(1, now);
    }

    /// Someone guessed their team's: points for all of the team, more the sooner it was.
    pub(super) fn teams_right(&mut self, from: &str, left: f32, now: Instant) {
        let Some(team) = self.view.player(from).map(|p| p.team) else {
            return;
        };
        let gain = (quick_points(left) / 5.0).round() as u32 * 5;
        for p in self.view.players.iter_mut().filter(|p| p.team == team) {
            p.gain = gain;
            p.score += gain;
        }
        if let Some(p) = self.at(from) {
            p.place = Some(0);
        }
        self.end_turn(now);
    }

    /// Someone left: a team needs one to draw and one to guess.
    pub(super) fn teams_left(&mut self, now: Instant) {
        if self.in_team(0) < 2 || self.in_team(1) < 2 {
            self.stop();
        } else if self.view.phase == Phase::Drawing
            && !(self.is_here(&self.view.drawer) && self.is_here(&self.view.drawer2))
        {
            self.end_turn(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Heard, Kind, SHOW};
    use super::*;

    fn game(n: usize) -> (Game, Instant) {
        let now = Instant::now();
        let mut g = Game::new(Kind::Sketch, 9);
        assert!(g.set("extra", 1));
        g.view.rounds = 1;
        for i in 0..n {
            assert!(i >= 4 || !g.start(now), "two each at the least");
            g.join(&i.to_string(), &i.to_string());
        }
        assert!(g.start(now));
        (g, now)
    }

    fn guesser(g: &Game, team: u32) -> String {
        let v = &g.view;
        let p = v.players.iter().find(|p| p.team == team && !v.draws(&p.id));
        p.unwrap().id.clone()
    }

    #[test]
    fn the_first_team_to_get_it_takes_the_points() {
        let (mut g, now) = game(4);
        assert_eq!((g.in_team(0), g.in_team(1)), (2, 2));
        assert_eq!(g.view.phase, Phase::Drawing, "no picking: it's one word");
        let word = g.word[0].clone();
        let (a, b) = (g.view.drawer.clone(), g.view.drawer2.clone());
        for p in g.view.players.clone() {
            let told = g.secret(&p.id).word;
            assert_eq!(told.is_some(), p.id == a || p.id == b, "both drawers");
        }
        assert_eq!(g.guess(&a, &word, now), Heard::Nothing);
        assert_eq!(g.guess(&b, &word, now), Heard::Nothing);
        let (x, y) = (guesser(&g, 0), guesser(&g, 1));
        assert!(g.view.unseen(&x, &b) && !g.view.unseen(&x, &a));
        assert_eq!(g.guess(&x, "zzz", now), Heard::Wrong);
        assert_eq!(g.guess(&y, &word, now), Heard::Right);
        assert_eq!(g.view.phase, Phase::Shown, "the other team's too late");
        for p in &g.view.players {
            assert_eq!(p.score, if p.team == 1 { 500 } else { 0 });
        }
        // everyone draws once, then it's over
        assert!(g.tick(now + SHOW));
        assert!(g.view.draws(&x) && g.view.draws(&y));
        let mut t = now;
        for _ in 0..2 {
            t += std::time::Duration::from_secs(300);
            assert!(g.tick(t));
        }
        assert_eq!(g.view.phase, Phase::Over);
    }

    #[test]
    fn coming_and_going() {
        let (mut g, now) = game(5);
        let small = u32::from(g.in_team(1) < g.in_team(0));
        for p in g.view.players.iter_mut().filter(|p| p.team == small) {
            p.score = 300;
        }
        g.join("late", "Late");
        let p = g.view.player("late").unwrap();
        assert_eq!((p.team, p.score), (small, 300));
        // a drawer goes: the word shows, and the next ones draw
        let gone = g.view.drawer.clone();
        let rest = |g: &Game, no: &[String]| -> Vec<String> {
            let all = g.view.players.iter().filter(|p| p.here);
            all.map(|p| p.id.clone())
                .filter(|i| !no.contains(i))
                .collect()
        };
        let ids = rest(&g, &[gone]);
        g.present(&ids, now);
        assert_eq!(g.view.phase, Phase::Shown);
        assert!(g.tick(now + SHOW));
        assert_eq!(g.view.phase, Phase::Drawing);
        // a team of one can't play
        let one: Vec<String> = g
            .view
            .players
            .iter()
            .filter(|p| p.here && p.team == 0)
            .skip(1)
            .map(|p| p.id.clone())
            .collect();
        let ids = rest(&g, &one);
        g.present(&ids, now);
        assert!(g.view.phase == Phase::Over && g.view.stopped);
    }
}
