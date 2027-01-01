//! Memory: a picture (a photo, [`super::photos`], or a line picture) shows for a few seconds, then everyone still in draws it from
//! memory, out of the others' sight. The app scores how alike they are
//! ([`drills::precise`], the drills' own scorer); the lowest loses a life, and is out with none left. Those tied for
//! the lowest draw again, only them. It gets harder every round. Whoever's out bets on who
//! goes next. The last one in wins.

use std::time::{Duration, Instant};

use drills::svg::{Pt, pt};

use super::rules::{Entry, Game, HAND, Kind, Phase, Player};

pub const RESULTS: Duration = Duration::from_secs(12);
/// Ties in a row before one of them goes by lot (blank pages would tie for ever).
const TIES: u32 = 2;

struct Picture {
    name: String,
    level: u32,
    lines: Vec<Vec<Pt>>,
}

/// A smooth line through points (Catmull-Rom).
pub(super) fn smooth(p: &[Pt]) -> Vec<Pt> {
    let closed = p.len() > 2 && p[0].x == p[p.len() - 1].x && p[0].y == p[p.len() - 1].y;
    let at = |i: isize| {
        let n = p.len() as isize;
        if closed {
            p[i.rem_euclid(n - 1) as usize]
        } else {
            p[i.clamp(0, n - 1) as usize]
        }
    };
    let mut out = vec![p[0]];
    for i in 0..p.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 1..=10 {
            let t = k as f64 / 10.0;
            let f = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push(pt(f(a.x, b.x, c.x, d.x), f(a.y, b.y, c.y, d.y)));
        }
    }
    out
}

fn pictures() -> Vec<Picture> {
    let read = |l: &str| -> Option<Picture> {
        let mut parts = l.split('|').map(str::trim);
        let (name, level) = parts.next()?.rsplit_once(' ')?;
        let level = level.parse().ok()?;
        let lines = parts
            .map(|s| {
                let (kind, rest) = s.split_once(' ')?;
                if kind == "O" {
                    let n: Vec<f64> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
                    let [x, y, rx, ry] = n[..] else { return None };
                    return Some(
                        (0..=40)
                            .map(|i| {
                                let a = i as f64 / 40.0 * std::f64::consts::TAU;
                                pt(x + rx * a.cos(), y + ry * a.sin())
                            })
                            .collect(),
                    );
                }
                let p: Vec<Pt> = rest
                    .split(' ')
                    .filter_map(|v| v.split_once(','))
                    .filter_map(|(x, y)| Some(pt(x.parse().ok()?, y.parse().ok()?)))
                    .collect();
                (p.len() > 1).then(|| if kind == "S" { smooth(&p) } else { p })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Picture {
            name: name.into(),
            level,
            lines,
        })
    };
    include_str!("pictures.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(read)
        .collect()
}

/// What a round's picture is made of: one simple thing, one with more to it, then two and
/// three things at once.
fn made_of(level: u32) -> &'static [u32] {
    match level {
        0 | 1 => &[1],
        2 => &[2],
        3 => &[1, 1],
        4 => &[1, 2],
        5 => &[2, 2],
        _ => &[2, 1, 2],
    }
}

/// The picture of a round, as lines on a page `w` × `h`: the same in every app.
pub fn picture(level: u32, seed: u32, w: f64, h: f64) -> Vec<Vec<Pt>> {
    laid_out(level, seed, w, h).0
}

/// What's in a round's picture ("sailing boat").
pub fn names(level: u32, seed: u32) -> Vec<String> {
    laid_out(level, seed, 100.0, 100.0).1
}

fn laid_out(level: u32, seed: u32, w: f64, h: f64) -> (Vec<Vec<Pt>>, Vec<String>) {
    let mut n = seed as u64;
    let mut random = |of: usize| {
        n = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = n;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % of.max(1) as u64) as usize
    };
    let all = pictures();
    let parts = made_of(level);
    let k = parts.len();
    // (side by side, each in a place of its own)
    let wide = w * 0.9 / k as f64;
    let mut out = Vec::new();
    let mut taken = Vec::new();
    for (i, want) in parts.iter().enumerate() {
        let of: Vec<usize> = (0..all.len())
            .filter(|j| all[*j].level == *want && !taken.contains(j))
            .collect();
        let j = of[random(of.len())];
        taken.push(j);
        let flip = random(2) == 1;
        let most = (h * 0.72).min(wide * 0.86);
        let side = most * (0.8 + random(21) as f64 / 100.0);
        let slack = |room: f64| (room - side).max(0.0);
        let x0 = w * 0.05 + wide * i as f64 + slack(wide) * (0.3 + random(41) as f64 / 100.0);
        let y0 = h * 0.08 + slack(h * 0.84) * (0.2 + random(61) as f64 / 100.0);
        for l in &all[j].lines {
            out.push(
                l.iter()
                    .map(|p| {
                        let x = if flip { 100.0 - p.x } else { p.x };
                        pt(x0 + x / 100.0 * side, y0 + p.y / 100.0 * side)
                    })
                    .collect(),
            );
        }
    }
    let names = taken.iter().map(|j| all[*j].name.clone()).collect();
    (out, names)
}

/// How long the picture shows, and there is to draw it, in a round.
pub fn times(level: u32, secs: u32) -> (Duration, Duration) {
    let look = match level {
        0..=2 => 5,
        3..=5 => 4,
        _ => 3,
    };
    // (two or three things take longer to draw than one: only then does it get shorter)
    let less = level.saturating_sub(4) * 3;
    (
        Duration::from_secs(look),
        Duration::from_secs(secs.saturating_sub(less).max(secs / 2) as u64),
    )
}

/// How alike a drawing (a PNG's grey pixels, `w` × `h`) and the round's picture are, 0–100.
/// `loose`: this many times as far off is as good (1: with the picture in front of you).
pub fn mark(gray: &[u8], (w, h): (usize, usize), level: u32, seed: u32, loose: f64) -> u32 {
    let lines = picture(level, seed, w as f64, h as f64);
    // (by eye: where on the page, and how big, is nearly free)
    let page = ((w * h) as f64 / drills::score::ANALYSIS_PIXELS).sqrt();
    let rules = drills::precise::Rules {
        by_eye: true,
        loose: loose * page,
        filled: false,
        slack: 0.0,
    };
    drills::precise::from_lines(gray, w, h, &lines, &rules)
        .map_or(0, |l| (l.score * 100.0).round() as u32)
}

/// From memory: a little more room than the drills give.
pub const LOOSE: f64 = 1.4;

/// Still in, and drawing this round.
fn draws(p: &Player) -> bool {
    p.here && !p.out && !p.sits
}

impl Game {
    pub(super) fn memory_start(&mut self, now: Instant) {
        for p in &mut self.view.players {
            (p.lives, p.out) = (self.view.rounds, false);
        }
        self.view.round = 0;
        self.view.level = 0;
        self.ties = 0;
        self.ballots.clear();
        self.memory_round(now);
    }

    /// The next picture: for everyone still in, or (a tie) for those tied.
    fn memory_round(&mut self, now: Instant) {
        if self.ties == 0 {
            for p in &mut self.view.players {
                p.sits = false;
            }
            self.view.round += 1;
            self.view.level += 1;
            self.no_one_done();
        }
        for p in self.view.players.iter_mut().filter(|p| draws(p)) {
            p.done = false;
        }
        self.view.seed = self.fresh_seed(self.view.level);
        self.view.entries.clear();
        self.view.loser.clear();
        self.marks.clear();
        self.view.turn += 1;
        self.view.page += 1;
        self.picture_first(now);
    }

    pub(super) fn memory_look(&mut self, now: Instant) {
        self.view.phase = Phase::Looking;
        self.ends = now + times(self.view.level, self.view.secs).0;
    }

    pub(super) fn memory_draw(&mut self, now: Instant) {
        self.view.phase = Phase::Drawing;
        self.ends = now + times(self.view.level, self.view.secs).1;
    }

    pub(super) fn memory_hand(&mut self, now: Instant) {
        for p in self.view.players.iter_mut().filter(|p| draws(p)) {
            p.done = false;
        }
        self.view.phase = Phase::Handing;
        self.ends = now + HAND;
    }

    /// Everyone who draws this round is waited for no more.
    pub(super) fn memory_all_in(&self) -> bool {
        self.view
            .players
            .iter()
            .filter(|p| draws(p))
            .all(|p| p.done)
    }

    /// Someone's drawing, scored.
    pub fn marked(&mut self, from: &str, score: u32, now: Instant) -> bool {
        if self.view.kind != Kind::Memory {
            return self.copy_marked(from, score, now);
        }
        if self.view.phase != Phase::Handing || self.marks.iter().any(|m| m.0 == from) {
            return false;
        }
        let Some(p) = self.at(from).filter(|p| draws(p)) else {
            return false;
        };
        p.done = true;
        p.score = score;
        self.marks.push((from.to_string(), score));
        if self.memory_all_in() {
            self.memory_results(now);
        }
        true
    }

    /// The scores, and who loses a life. (No drawing came: none scored.)
    pub(super) fn memory_results(&mut self, now: Instant) {
        let mut all: Vec<(String, u32)> = self
            .view
            .players
            .iter()
            .filter(|p| draws(p))
            .map(|p| {
                let m = self.marks.iter().find(|m| m.0 == p.id);
                (p.id.clone(), m.map_or(0, |m| m.1))
            })
            .collect();
        all.sort_by_key(|m| std::cmp::Reverse(m.1));
        self.view.entries = all
            .iter()
            .map(|(by, n)| Entry {
                by: by.clone(),
                votes: *n,
            })
            .collect();
        self.view.phase = Phase::Shown;
        self.picture_told();
        self.ends = now + RESULTS;
        let low = all.last().map_or(0, |m| m.1);
        let last: Vec<String> = all
            .into_iter()
            .filter(|m| m.1 == low)
            .map(|m| m.0)
            .collect();
        if last.is_empty() {
            return;
        }
        if last.len() > 1 && self.ties < TIES {
            self.ties += 1;
            for p in self.view.players.iter_mut().filter(|p| draws(p)) {
                p.sits = !last.contains(&p.id);
            }
            return;
        }
        self.ties = 0;
        let i = self.random(last.len());
        self.memory_loses(&last[i].clone());
        // the bets
        for (from, to) in std::mem::take(&mut self.ballots) {
            if to == last[i]
                && let Some(p) = self.at(&from)
            {
                p.votes += 1;
            }
        }
    }

    fn memory_loses(&mut self, id: &str) {
        self.view.loser = id.to_string();
        let left = self.memory_in();
        if let Some(p) = self.at(id) {
            p.lives = p.lives.saturating_sub(1);
            if p.lives == 0 {
                p.out = true;
                p.place = Some(left as u32 - 1);
            }
        }
    }

    /// How many are still in.
    fn memory_in(&self) -> usize {
        self.view.players.iter().filter(|p| !p.out).count()
    }

    pub(super) fn memory_next(&mut self, now: Instant) {
        if self.memory_in() <= 1 {
            self.memory_end();
        } else {
            self.memory_round(now);
        }
    }

    fn memory_end(&mut self) {
        for p in self.view.players.iter_mut().filter(|p| !p.out) {
            p.place = Some(0);
        }
        self.view.phase = Phase::Over;
    }

    /// Someone left: they're out, and nobody waits for them.
    pub(super) fn memory_left(&mut self, now: Instant) {
        while let Some(i) = self.view.players.iter().position(|p| !p.here && !p.out) {
            let left = self.memory_in() as u32;
            let p = &mut self.view.players[i];
            (p.out, p.lives, p.place) = (true, 0, Some(left - 1));
        }
        if self.memory_in() <= 1 {
            // (a result showing is seen to its end)
            if self.view.phase != Phase::Shown {
                self.memory_end();
            }
            return;
        }
        // (those tied all gone but one, or gone: the tie's settled)
        let tied = self.view.players.iter().filter(|p| draws(p)).count();
        if self.ties > 0 && tied < 2 && self.view.phase != Phase::Shown {
            self.ties = 0;
            self.memory_round(now);
        } else if self.memory_all_in() {
            match self.view.phase {
                Phase::Drawing => self.memory_hand(now),
                Phase::Handing => self.memory_results(now),
                _ => {}
            }
        }
    }

    /// A bet by someone who isn't drawing: who goes next. One until someone has.
    pub(super) fn memory_bet(&mut self, from: &str, who: &str) -> bool {
        let open = matches!(self.view.phase, Phase::Looking | Phase::Drawing);
        let may = self.view.player(from).is_some_and(|p| p.here && p.out);
        let on = self.view.player(who).is_some_and(|p| !p.out && p.here);
        if !open || !may || !on || self.ballots.iter().any(|b| b.0 == from) {
            return false;
        }
        self.ballots.push((from.to_string(), who.to_string()));
        if let Some(p) = self.at(from) {
            p.done = true;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing;
    use super::*;

    /// A round played: each one's score as given.
    fn round(g: &mut Game, now: &mut Instant, scores: &[(&str, u32)]) {
        assert_eq!(g.view.phase, Phase::Looking);
        *now += Duration::from_secs(9);
        assert!(g.tick(*now));
        assert_eq!(g.view.phase, Phase::Drawing);
        *now += Duration::from_secs(99);
        assert!(g.tick(*now));
        for (id, n) in scores {
            assert_eq!(g.view.phase, Phase::Handing, "waiting for {id}");
            assert!(g.marked(id, *n, *now), "{id}");
        }
        assert_eq!(g.view.phase, Phase::Shown);
    }

    fn next(g: &mut Game, now: &mut Instant) {
        *now += RESULTS;
        assert!(g.tick(*now));
    }

    #[test]
    fn the_lowest_goes_until_ones_left() {
        let (mut g, mut now) = playing(Kind::Memory, 4);
        let (level, seed) = (g.view.level, g.view.seed);
        round(
            &mut g,
            &mut now,
            &[("0", 80), ("1", 60), ("2", 40), ("3", 90)],
        );
        assert_eq!(g.view.loser, "2");
        assert_eq!(g.view.entries[0].by, "3", "best first");
        next(&mut g, &mut now);
        assert!(
            g.view.level > level && g.view.seed != seed,
            "another, harder"
        );
        assert!(!g.memory_bet("0", "1"), "only those out bet");
        assert!(g.vote("2", "1", now) && !g.vote("2", "0", now), "one each");
        round(&mut g, &mut now, &[("0", 80), ("1", 60), ("3", 90)]);
        assert_eq!(g.view.player("2").unwrap().votes, 1, "the right bet");
        next(&mut g, &mut now);
        round(&mut g, &mut now, &[("0", 80), ("3", 79)]);
        next(&mut g, &mut now);
        assert_eq!(g.view.phase, Phase::Over);
        let place = |id: &str| g.view.player(id).unwrap().place;
        assert_eq!(
            ["0", "3", "1", "2"].map(place),
            [Some(0), Some(1), Some(2), Some(3)]
        );
    }

    #[test]
    fn a_tie_is_drawn_again_by_those_tied() {
        let (mut g, mut now) = playing(Kind::Memory, 3);
        let level = g.view.level;
        round(&mut g, &mut now, &[("0", 50), ("1", 50), ("2", 70)]);
        assert!(g.view.loser.is_empty(), "nobody yet");
        next(&mut g, &mut now);
        assert_eq!((g.view.level, g.view.round), (level, 1), "no harder for it");
        assert!(!g.marked("2", 1, now));
        round(&mut g, &mut now, &[("0", 50), ("1", 51)]);
        assert_eq!(g.view.loser, "0");
        next(&mut g, &mut now);
        // blank pages would tie for ever: by lot in the end
        for _ in 0..TIES {
            round(&mut g, &mut now, &[("1", 0), ("2", 0)]);
            assert!(g.view.loser.is_empty());
            next(&mut g, &mut now);
        }
        round(&mut g, &mut now, &[("1", 0), ("2", 0)]);
        assert!(!g.view.loser.is_empty());
    }

    #[test]
    fn lives_and_people_leaving() {
        let now = Instant::now();
        let mut g = Game::new(Kind::Memory, 3);
        g.view.rounds = 2;
        g.view.photos = false;
        for i in ["0", "1", "2"] {
            g.join(i, i);
        }
        g.start(now);
        let mut now = now;
        round(&mut g, &mut now, &[("0", 10), ("1", 50), ("2", 70)]);
        assert_eq!(
            (g.view.loser.as_str(), g.view.player("0").unwrap().out),
            ("0", false)
        );
        next(&mut g, &mut now);
        round(&mut g, &mut now, &[("0", 10), ("1", 50), ("2", 70)]);
        assert!(g.view.player("0").unwrap().out, "both lives gone");
        next(&mut g, &mut now);
        // someone comes: they watch, and may bet
        g.join("9", "late");
        assert!(g.vote("9", "1", now) && !g.marked("9", 99, now));
        g.present(&["0".into(), "1".into(), "9".into()], now);
        assert_eq!(g.view.phase, Phase::Over, "one left in");
        assert_eq!(g.view.player("1").unwrap().place, Some(0));
    }

    #[test]
    fn the_pictures_are_all_there_and_fit_the_page() {
        let all = pictures();
        let lines = include_str!("pictures.txt").lines();
        assert_eq!(all.len(), lines.filter(|l| !l.starts_with('#')).count());
        for want in [1, 2] {
            assert!(all.iter().filter(|p| p.level == want).count() >= 10);
        }
        for level in 1..9 {
            for seed in 0..60 {
                let p = picture(level, seed, 1280.0, 800.0);
                assert_eq!(p.len(), picture(level, seed, 1280.0, 800.0).len());
                for q in p.iter().flatten() {
                    assert!(
                        (10.0..1270.0).contains(&q.x) && (10.0..790.0).contains(&q.y),
                        "{level} {seed}: {q:?}"
                    );
                }
            }
            let (look, draw) = times(level, 30);
            let (l2, d2) = times(level + 1, 30);
            assert!(l2 <= look && d2 <= draw && d2.as_secs() >= 15);
        }
    }
}
