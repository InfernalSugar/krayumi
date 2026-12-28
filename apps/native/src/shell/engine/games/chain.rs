//! Mashup and Flipbook: everyone has a sheet, and the sheets go round. All draw at once,
//! each on someone else's sheet, seeing only a little of what's there: in Mashup the edge
//! of the part above (a head, a body, then legs), in Flipbook the frame before. Nobody
//! waits for a turn. At the end each sheet shows whole. There are no points.
//!
//! Whose drawing goes where is in the [`View`] ([`View::steps`]: whose sheet each is;
//! [`View::step`]: the part being drawn; [`View::pages`]), and every app has the drawings as
//! they're made, so another host can carry on.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::rules::{Game, HAND, Kind, Phase, View};
use super::telephone::GET;

/// The parts of a Mashup, from the top.
pub const PARTS: [&str; 3] = ["head", "body", "legs"];
/// How much of the part above shows at the top of the next page (of its height).
pub const EDGE: f32 = 0.1;
/// Flipbook's frames a second.
pub const FPS: u32 = 6;

/// A drawing that's in: which sheet it's on, which part (or frame) it is, and who drew it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub sheet: u32,
    pub part: u32,
    pub by: String,
}

impl View {
    /// The sheet `id` draws on in this part: their own first, then the next one's…
    pub fn sheet_of(&self, id: &str) -> Option<u32> {
        let i = self.steps.iter().position(|x| x == id)?;
        Some(((i + self.step as usize) % self.steps.len()) as u32)
    }

    /// The drawings on a sheet, in order.
    pub fn sheet(&self, sheet: u32) -> Vec<&Page> {
        let mut on: Vec<&Page> = self.pages.iter().filter(|p| p.sheet == sheet).collect();
        on.sort_by_key(|p| p.part);
        on
    }

    /// What `id` goes on from: the last drawing on their sheet before this part (none: the
    /// first, or whoever had it left).
    pub fn before(&self, id: &str) -> Option<&Page> {
        let on = self.sheet_of(id)?;
        self.sheet(on).into_iter().rfind(|p| p.part < self.step)
    }

    /// The sheets with something on them.
    pub fn sheets(&self) -> Vec<u32> {
        (0..self.steps.len() as u32)
            .filter(|s| self.pages.iter().any(|p| p.sheet == *s))
            .collect()
    }
}

/// How long a sheet with `n` drawings shows at the end.
pub fn shows(kind: Kind, n: usize) -> Duration {
    if kind == Kind::Mashup {
        return Duration::from_secs(7);
    }
    // (three times through, or more of a short one)
    let once = n.max(1) as f32 / FPS as f32;
    Duration::from_secs_f32(once * (5.0 / once).ceil().max(3.0))
}

impl Game {
    pub(super) fn chain_start(&mut self, now: Instant) {
        self.view.steps = self.order.clone();
        self.view.step = 0;
        self.chain_part(now);
    }

    fn chain_part(&mut self, now: Instant) {
        let on = self.view.steps.clone();
        for p in &mut self.view.players {
            p.sits = !on.contains(&p.id);
        }
        self.no_one_done();
        self.view.turn += 1;
        self.view.page += 1;
        if self.view.step == 0 {
            self.chain_draw(now);
        } else {
            self.view.phase = Phase::Getting;
            self.ends = now + GET;
        }
    }

    pub(super) fn chain_ready(&mut self, from: &str, now: Instant) -> bool {
        if self.view.phase != Phase::Getting {
            return false;
        }
        let Some(p) = self.at(from).filter(|p| p.here && !p.sits && !p.done) else {
            return false;
        };
        p.done = true;
        if self.all_done() {
            self.chain_draw(now);
        }
        true
    }

    pub(super) fn chain_draw(&mut self, now: Instant) {
        self.no_one_done();
        self.view.phase = Phase::Drawing;
        self.ends = now + Duration::from_secs(self.view.secs as u64);
    }

    pub(super) fn chain_hand(&mut self, now: Instant) {
        self.no_one_done();
        self.view.phase = Phase::Handing;
        self.ends = now + HAND;
    }

    /// A drawing came: on its sheet.
    pub(super) fn chain_got(&mut self, from: &str, now: Instant) -> bool {
        let Some(sheet) = self.view.sheet_of(from) else {
            return false;
        };
        let part = self.view.step;
        let Some(p) = self.at(from).filter(|p| !p.sits && !p.done) else {
            return false;
        };
        p.done = true;
        self.view.pages.push(Page {
            sheet,
            part,
            by: from.to_string(),
        });
        if self.all_done() {
            self.chain_next(now);
        }
        true
    }

    /// The sheets go round, or (all full) show.
    pub(super) fn chain_next(&mut self, now: Instant) {
        if self.view.step + 1 < self.view.rounds {
            self.view.step += 1;
            self.chain_part(now);
        } else {
            self.chain_reveal(now);
        }
    }

    fn chain_reveal(&mut self, now: Instant) {
        let Some(first) = self.view.sheets().first().copied() else {
            return self.stop();
        };
        self.view.phase = Phase::Reveal;
        self.chain_show(first, now);
    }

    fn chain_show(&mut self, sheet: u32, now: Instant) {
        self.view.step = sheet;
        self.ends = now + shows(self.view.kind, self.view.sheet(sheet).len());
    }

    pub(super) fn chain_step(&mut self, now: Instant) {
        let next = self.view.sheets().into_iter().find(|s| *s > self.view.step);
        match next {
            Some(s) => self.chain_show(s, now),
            None => self.view.phase = Phase::Over,
        }
    }

    /// Someone left: nobody waits for them. With one left, what there is shows.
    pub(super) fn chain_left(&mut self, now: Instant) {
        let on = |p: &&super::rules::Player| p.here && !p.sits;
        if self.view.players.iter().filter(on).count() < 2 {
            self.chain_reveal(now);
        } else if self.all_done() {
            self.everyone_done(now);
        }
    }

    /// A new host: this part again (the ones before it are in everyone's app).
    pub(super) fn chain_carry_on(&mut self, now: Instant) {
        if self.view.phase == Phase::Reveal {
            return self.chain_show(self.view.step, now);
        }
        let part = self.view.step;
        self.view.pages.retain(|p| p.part < part);
        self.chain_part(now);
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing;
    use super::*;

    fn all(g: &mut Game, now: Instant, does: fn(&mut Game, &str, Instant) -> bool) {
        let on: Vec<String> = g
            .view
            .players
            .iter()
            .filter(|p| p.here && !p.sits)
            .map(|p| p.id.clone())
            .collect();
        for id in on {
            assert!(does(g, &id, now), "{id} in {:?}", g.view.phase);
        }
    }

    #[test]
    fn the_sheets_go_round_and_nobody_waits() {
        for (kind, n) in [
            (Kind::Mashup, 2),
            (Kind::Mashup, 4),
            (Kind::Flipbook, 3),
            (Kind::Flipbook, 5),
        ] {
            let (mut g, now) = playing(kind, n);
            let parts = g.view.rounds;
            for part in 0..parts {
                assert_eq!(g.view.step, part);
                let mut on: Vec<u32> = (0..n)
                    .map(|i| g.view.sheet_of(&i.to_string()).unwrap())
                    .collect();
                for i in 0..n {
                    let me = i.to_string();
                    let b = g.view.before(&me);
                    assert_eq!(b.is_some(), part > 0);
                    assert!(b.is_none_or(|b| b.by != me && b.part + 1 == part));
                }
                on.sort_unstable();
                assert_eq!(on, (0..n as u32).collect::<Vec<_>>(), "one each");
                if part > 0 {
                    assert_eq!(g.view.phase, Phase::Getting);
                    all(&mut g, now, Game::ready);
                }
                assert_eq!(g.view.phase, Phase::Drawing);
                all(&mut g, now, Game::done);
                assert_eq!(g.view.phase, Phase::Handing);
                all(&mut g, now, Game::got);
            }
            assert_eq!(g.view.phase, Phase::Reveal);
            assert_eq!(g.view.pages.len(), n * parts as usize);
            let mut t = now;
            for s in 0..n as u32 {
                assert_eq!((g.view.step, g.view.phase), (s, Phase::Reveal));
                let of: Vec<u32> = g.view.sheet(s).iter().map(|p| p.part).collect();
                assert_eq!(of, (0..parts).collect::<Vec<_>>());
                t += Duration::from_secs(60);
                assert!(g.tick(t));
            }
            assert_eq!(g.view.phase, Phase::Over);
        }
    }

    #[test]
    fn leaving_late_or_silent_holds_nobody_up() {
        let (mut g, now) = playing(Kind::Mashup, 3);
        // nobody presses anything: time does it
        assert!(g.tick(now + Duration::from_secs(60)));
        assert!(g.got("0", now) && !g.got("0", now) && g.got("1", now));
        g.present(&["0".into(), "1".into()], now);
        assert_eq!((g.view.phase, g.view.step), (Phase::Getting, 1));
        // (what the one who left had is a sheet without its head)
        let who = ["0", "1"].iter().filter(|i| g.view.before(i).is_none());
        assert_eq!(who.count(), 1);
        // someone new only watches
        g.join("9", "late");
        assert!(!g.view.draws("9") && !g.ready("9", now));
        assert!(g.tick(now + GET), "a drawing that never got there");
        assert_eq!(g.view.phase, Phase::Drawing);
        g.present(&["0".into(), "9".into()], now);
        assert_eq!(g.view.phase, Phase::Reveal, "what there is shows");
        assert!(!g.view.stopped);
        let (mut g, now) = playing(Kind::Flipbook, 2);
        g.present(&["0".into()], now);
        assert!(g.view.phase == Phase::Over && g.view.stopped, "nothing to");
    }

    #[test]
    fn another_host_does_the_part_again() {
        let (mut g, now) = playing(Kind::Flipbook, 3);
        all(&mut g, now, Game::done);
        all(&mut g, now, Game::got);
        all(&mut g, now, Game::ready);
        all(&mut g, now, Game::done);
        assert!(g.got("1", now));
        let v = View::read(&g.seen(now).json()).unwrap();
        let mut h = Game::carry_on(v, 3, now);
        assert_eq!((h.view.phase, h.view.step), (Phase::Getting, 1));
        assert_eq!(h.view.pages.len(), 3, "the first frames are kept");
        h.present(&["1".into(), "2".into()], now);
        all(&mut h, now, Game::ready);
        assert_eq!(h.view.phase, Phase::Drawing);
    }

    #[test]
    fn a_short_flipbook_goes_round_more() {
        assert!(shows(Kind::Flipbook, 1).as_secs_f32() >= 4.9);
        assert_eq!(shows(Kind::Flipbook, 12), Duration::from_secs(6));
        for n in 1..13 {
            let loops = shows(Kind::Flipbook, n).as_secs_f32() * FPS as f32 / n as f32;
            assert!((loops - loops.round()).abs() < 1e-3, "it ends at its end");
        }
    }
}
