//! Telephone: the first person draws a word. Each one after gets the drawing, not the word,
//! works out what it is and draws on. The last says what it is in the end; then every step
//! shows, one by one, from the word to what became of it.

use std::time::{Duration, Instant};

use super::rules::{Game, HAND, Phase};

/// How long the last one has to say what it is, each step shows, and the next one's app has
/// to get the drawing (a slow connection).
pub const NAME: Duration = Duration::from_secs(30);
pub const STEP: Duration = Duration::from_secs(5);
pub const GET: Duration = Duration::from_secs(45);

impl Game {
    pub(super) fn telephone_start(&mut self, now: Instant) {
        self.word = self.a_word();
        self.at_order = 0;
        self.telephone_turn(now);
    }

    /// The one at `at_order` (or the next still here) draws; past the last: what is it?
    fn telephone_turn(&mut self, now: Instant) {
        while self
            .order
            .get(self.at_order)
            .is_some_and(|id| !self.is_here(id))
        {
            self.at_order += 1;
        }
        self.view.step = self.at_order as u32;
        let Some(id) = self.order.get(self.at_order).cloned() else {
            return self.telephone_name(now);
        };
        self.view.drawer = id;
        self.view.turn += 1;
        self.view.page += 1;
        if self.view.steps.is_empty() {
            self.telephone_draw(now);
        } else {
            self.view.phase = Phase::Getting;
            self.ends = now + GET;
        }
    }

    pub(super) fn telephone_draw(&mut self, now: Instant) {
        self.view.phase = Phase::Drawing;
        self.ends = now + Duration::from_secs(self.view.secs as u64);
    }

    pub(super) fn telephone_hand(&mut self, now: Instant) {
        self.view.phase = Phase::Handing;
        self.ends = now + HAND;
    }

    /// The drawing came: on to the next.
    pub(super) fn telephone_got(&mut self, from: &str, now: Instant) -> bool {
        if from != self.view.drawer {
            return false;
        }
        self.view.steps.push(from.to_string());
        self.telephone_pass(now);
        true
    }

    /// On to the next, with the last drawing there is.
    pub(super) fn telephone_pass(&mut self, now: Instant) {
        self.at_order += 1;
        self.telephone_turn(now);
    }

    fn telephone_name(&mut self, now: Instant) {
        match self.view.steps.last().cloned() {
            None => self.stop(),
            Some(id) if self.is_here(&id) => {
                self.view.drawer = id;
                self.view.phase = Phase::Naming;
                self.ends = now + NAME;
            }
            Some(_) => self.telephone_reveal(now),
        }
    }

    pub(super) fn telephone_reveal(&mut self, now: Instant) {
        self.view.word = self.word.first().cloned().unwrap_or_default();
        self.view.used.push(self.view.word.clone());
        self.view.phase = Phase::Reveal;
        self.view.step = 0;
        self.ends = now + STEP;
    }

    pub(super) fn telephone_step(&mut self, now: Instant) {
        if self.view.step as usize + 1 < self.view.steps.len() {
            self.view.step += 1;
            // (the last one stays longer: what they said it was is there too)
            let last = self.view.step as usize + 1 == self.view.steps.len();
            self.ends = now + if last { STEP * 2 } else { STEP };
        } else {
            self.view.phase = Phase::Over;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Kind, tests::playing};
    use super::*;

    #[test]
    fn the_drawing_goes_from_one_to_the_next_then_shows_step_by_step() {
        let (mut g, mut now) = playing(Kind::Telephone, 3);
        let word = g.word[0].clone();
        assert_eq!(g.view.secs, 20, "twenty seconds each, unless changed");
        for i in 0..3 {
            let id = i.to_string();
            assert_eq!(g.view.drawer, id);
            for k in 0..3 {
                let told = g.secret(&k.to_string()).word;
                assert_eq!(told.is_some(), i == 0 && k == 0, "only the first is told");
            }
            if i > 0 {
                assert_eq!(g.view.phase, Phase::Getting, "the drawing on its way");
                assert!(!g.ready("0", now) || i == 0);
                assert!(g.ready(&id, now));
            }
            assert_eq!(g.view.phase, Phase::Drawing);
            assert!(g.view.word.is_empty(), "the word isn't out");
            now += Duration::from_secs(20);
            assert!(g.tick(now));
            assert_eq!(g.view.phase, Phase::Handing);
            assert!(!g.got("9", now) && g.got(&id, now));
        }
        assert_eq!((g.view.phase, g.view.drawer.as_str()), (Phase::Naming, "2"));
        assert!(!g.name("0", "a hat", now), "only the last says");
        assert!(g.name("2", "a hat", now));
        assert_eq!(
            (g.view.phase, g.view.said.as_str()),
            (Phase::Reveal, "a hat")
        );
        assert_eq!(g.view.word, word);
        for i in 0..3 {
            assert_eq!(
                (g.view.step, g.view.steps[i].clone()),
                (i as u32, i.to_string())
            );
            now += STEP * 2;
            assert!(g.tick(now));
        }
        assert_eq!(g.view.phase, Phase::Over);
    }

    #[test]
    fn someone_leaving_is_passed_over() {
        let ids = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // the first goes before drawing anything: the next is told the word
        let (mut g, now) = playing(Kind::Telephone, 4);
        g.present(&ids(&["1", "2", "3"]), now);
        assert_eq!(
            (g.view.phase, g.view.drawer.as_str()),
            (Phase::Drawing, "1")
        );
        assert!(g.secret("1").word.is_some());
        assert!(g.done("1", now) && g.got("1", now), "passed on early");
        // the next one's app never gets it: on to the one after, with the same drawing
        assert_eq!(g.view.drawer, "2");
        assert!(g.tick(now + GET));
        assert_eq!(
            (g.view.phase, g.view.drawer.as_str()),
            (Phase::Getting, "3")
        );
        assert_eq!(g.view.steps, ["1"]);
        g.ready("3", now);
        g.done("3", now);
        g.got("3", now);
        // the last goes without saying: it shows all the same
        g.present(&ids(&["1", "2"]), now);
        assert_eq!(g.view.phase, Phase::Reveal);
    }
}
