//! Daily challenges (S17-T24): three small goals a day (easy, medium and hard), new at local
//! midnight, each worth XP, and a bonus for all three.
//!
//! - **Picked** from a pool ([`POOL`]), one of each tier, weighted towards what hasn't been done
//!   lately; one that can't be done (drawing time off, no practice tasks left) is never
//!   picked, and is swapped for another if it stops being possible during the day.
//! - **Progress** comes from what happens in the app ([`crate::xp::note`]): drawing minutes
//!   (S17-T23's active time), drills finished and their scores, practice tasks, a brush never
//!   used before, Check my drawing, timed pictures.
//! - **XP** goes in the ledger with an id per day and tier (`challenges:2026-12-18:easy`,
//!   `…:all`), so a challenge counts once whichever computer finishes it. The website keeps
//!   the days in order: a day already passed can't be started again by changing time zone.
//! - **A streak** of days with all three done; one missed day a week is a free rest day.
//!
//! Kept in `challenges.json` in the config folder.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// How hard a challenge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Easy,
    Medium,
    Hard,
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Easy, Tier::Medium, Tier::Hard];

    pub fn xp(self) -> u32 {
        match self {
            Tier::Easy => 20,
            Tier::Medium => 35,
            Tier::Hard => 50,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tier::Easy => "easy",
            Tier::Medium => "medium",
            Tier::Hard => "hard",
        }
    }
}

/// The bonus for all three in a day.
pub const BONUS_XP: u32 = 50;

/// What moves a challenge on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Need {
    /// minutes of drawing today (all of today's, as counted for XP)
    Minutes,
    /// drills finished
    Drills,
    /// a drill finished scoring at least this (1–10)
    DrillScore(f32),
    /// practice tasks done (Help › Practice…)
    Practice,
    /// strokes with a brush never used before
    NewBrush,
    /// drawings checked with Check my drawing
    Check,
    /// timed pictures drawn (Drills › Pictures: timed drawing, gesture sessions)
    Pictures,
}

/// Something that happened, for the challenges.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// today's minutes of drawing so far
    Minutes(u32),
    /// a drill finished, its average score
    Drill(f32),
    Practice,
    /// a stroke with this brush
    Brush(String),
    Check,
    Picture,
}

/// One kind of challenge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    pub id: &'static str,
    pub tier: Tier,
    pub text: &'static str,
    pub need: Need,
    pub target: u32,
}

const fn k(id: &'static str, tier: Tier, text: &'static str, need: Need, target: u32) -> Kind {
    Kind {
        id,
        tier,
        text,
        need,
        target,
    }
}

/// Every challenge there is.
pub const POOL: &[Kind] = &[
    k(
        "draw-10",
        Tier::Easy,
        "Draw for 10 minutes",
        Need::Minutes,
        10,
    ),
    k("drill-1", Tier::Easy, "Finish a drill", Need::Drills, 1),
    k(
        "practice-1",
        Tier::Easy,
        "Do a practice task (Help › Practice…)",
        Need::Practice,
        1,
    ),
    k(
        "brush-new",
        Tier::Easy,
        "Draw with a brush you've never used",
        Need::NewBrush,
        1,
    ),
    k(
        "draw-25",
        Tier::Medium,
        "Draw for 25 minutes",
        Need::Minutes,
        25,
    ),
    k(
        "drill-2",
        Tier::Medium,
        "Finish two drills",
        Need::Drills,
        2,
    ),
    k(
        "check-1",
        Tier::Medium,
        "Look at a drawing with Check my drawing",
        Need::Check,
        1,
    ),
    k(
        "pictures-5",
        Tier::Medium,
        "Draw 5 timed pictures (Drills › Pictures)",
        Need::Pictures,
        5,
    ),
    k("draw-60", Tier::Hard, "Draw for an hour", Need::Minutes, 60),
    k(
        "drill-7",
        Tier::Hard,
        "Score 7 or more in a drill",
        Need::DrillScore(7.0),
        1,
    ),
    k("drill-4", Tier::Hard, "Finish four drills", Need::Drills, 4),
    k(
        "practice-3",
        Tier::Hard,
        "Do three practice tasks",
        Need::Practice,
        3,
    ),
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    POOL.iter().find(|k| k.id == id)
}

/// What can be done right now (a challenge that can't is never picked).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Can {
    /// drawing time is counted (Settings › General)
    pub minutes: bool,
    /// practice tasks not done yet
    pub practice_left: usize,
}

impl Can {
    pub fn allows(&self, k: &Kind) -> bool {
        match k.need {
            Need::Minutes => self.minutes,
            Need::Practice => self.practice_left >= k.target as usize,
            _ => true,
        }
    }
}

/// One of the day's three.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Slot {
    pub kind: String,
    pub progress: u32,
    pub done: bool,
}

/// The day's challenges and what's kept between days.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Daily {
    /// the day they're for (`2026-12-18`, local)
    pub day: String,
    pub slots: Vec<Slot>,
    /// all three done (the bonus given)
    pub bonus: bool,
    /// days with all three done (here, or on another computer, from the website)
    pub done_days: BTreeSet<String>,
    /// each challenge's last day done (picking favours what hasn't been done lately)
    pub last_done: BTreeMap<String, String>,
    /// brushes drawn with (for "a brush you've never used")
    pub tried: BTreeSet<String>,
    /// this computer's own seed for picking
    pub seed: u64,
}

/// What a change did: challenges finished (their tier and text), and whether the bonus came.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Finished {
    pub slots: Vec<(Tier, &'static str)>,
    pub bonus: bool,
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let p = |d: &str| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
    Some((p(b)? - p(a)?).num_days())
}

/// A small steady random number from a seed (SplitMix64).
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn day_seed(day: &str, seed: u64) -> u64 {
    day.bytes().fold(mix(seed), |h, b| mix(h ^ b as u64))
}

impl Daily {
    pub fn parse(text: &str) -> Daily {
        let mut d: Daily = serde_json::from_str(text).unwrap_or_default();
        d.slots.retain(|s| kind(&s.kind).is_some());
        // (only the last year's days)
        while d.done_days.len() > 400 {
            d.done_days.pop_first();
        }
        d
    }

    /// How much a kind is wanted today: more the longer since it was last done.
    fn weight(&self, k: &Kind, day: &str) -> u64 {
        let since = self
            .last_done
            .get(k.id)
            .and_then(|d| days_between(d, day))
            .unwrap_or(7)
            .clamp(0, 7);
        1 + since as u64
    }

    /// One of `tier`'s challenges, not one of `taken`, by weight.
    fn pick_one(
        &self,
        tier: Tier,
        day: &str,
        can: &Can,
        taken: &[String],
        salt: u64,
    ) -> Option<String> {
        let options: Vec<&Kind> = POOL
            .iter()
            .filter(|k| k.tier == tier && can.allows(k) && !taken.iter().any(|t| t == k.id))
            .collect();
        let total: u64 = options.iter().map(|k| self.weight(k, day)).sum();
        if total == 0 {
            return None;
        }
        let mut r = mix(day_seed(day, self.seed) ^ salt) % total;
        for k in &options {
            let w = self.weight(k, day);
            if r < w {
                return Some(k.id.to_string());
            }
            r -= w;
        }
        options.last().map(|k| k.id.to_string())
    }

    /// The day's set, made when the day changes (a day gone back to, after a time zone
    /// change, keeps the set that was done: nothing is picked twice for one day). Challenges
    /// that can't be done any more are swapped.
    pub fn refresh(&mut self, day: &str, can: &Can) -> bool {
        let mut changed = false;
        if self.seed == 0 {
            self.seed = mix(crate::subscription::now_ms()) | 1;
            changed = true;
        }
        if self.day != day {
            // (back to a day already started: its set stays as it was)
            let back = days_between(&self.day, day).is_some_and(|n| n < 0);
            if back {
                return changed;
            }
            self.day = day.to_string();
            self.bonus = false;
            self.slots.clear();
            let mut taken = Vec::new();
            for (i, tier) in Tier::ALL.into_iter().enumerate() {
                if let Some(id) = self.pick_one(tier, day, can, &taken, i as u64) {
                    taken.push(id.clone());
                    self.slots.push(Slot {
                        kind: id,
                        ..Default::default()
                    });
                }
            }
            return true;
        }
        // (one that can't be done any more: another of its tier)
        for i in 0..self.slots.len() {
            let Some(k) = kind(&self.slots[i].kind) else {
                continue;
            };
            if self.slots[i].done || can.allows(k) {
                continue;
            }
            let taken: Vec<String> = self.slots.iter().map(|s| s.kind.clone()).collect();
            if let Some(id) = self.pick_one(k.tier, day, can, &taken, 100 + i as u64) {
                self.slots[i] = Slot {
                    kind: id,
                    ..Default::default()
                };
                changed = true;
            }
        }
        changed
    }

    /// Something happened on `day`: the challenges it moves on, and those it finished.
    pub fn apply(&mut self, ev: &Event, day: &str) -> Finished {
        let mut out = Finished::default();
        if self.day != day {
            return out;
        }
        let new_brush = match ev {
            Event::Brush(id) => self.tried.insert(id.clone()),
            _ => false,
        };
        for slot in &mut self.slots {
            let Some(k) = kind(&slot.kind) else {
                continue;
            };
            if slot.done {
                continue;
            }
            let p = match (k.need, ev) {
                (Need::Minutes, Event::Minutes(m)) => (*m).max(slot.progress),
                (Need::Drills, Event::Drill(_)) => slot.progress + 1,
                (Need::DrillScore(min), Event::Drill(avg)) if *avg >= min => slot.progress + 1,
                (Need::Practice, Event::Practice) => slot.progress + 1,
                (Need::NewBrush, Event::Brush(_)) if new_brush => slot.progress + 1,
                (Need::Check, Event::Check) => slot.progress + 1,
                (Need::Pictures, Event::Picture) => slot.progress + 1,
                _ => continue,
            };
            slot.progress = p.min(k.target);
            if slot.progress >= k.target {
                slot.done = true;
                self.last_done.insert(k.id.to_string(), day.to_string());
                out.slots.push((k.tier, k.text));
            }
        }
        if !self.bonus && self.slots.len() == 3 && self.slots.iter().all(|s| s.done) {
            self.bonus = true;
            self.done_days.insert(day.to_string());
            out.bonus = true;
        }
        out
    }

    /// Days in a row with all three done, up to `today` (today not done yet doesn't break
    /// it), one missed day a week forgiven; and whether this week's rest day is used.
    pub fn streak(&self, today: &str) -> (u32, bool) {
        let Ok(mut at) = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d") else {
            return (0, false);
        };
        let key = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
        if !self.done_days.contains(&key(at)) {
            at = at - chrono::Days::new(1);
        }
        let mut n = 0;
        // (a missed day is a rest day only between done days, and a week after the last one)
        let mut rest: Option<u32> = None;
        let mut maybe: Option<u32> = None;
        let mut recent = false;
        for i in 0..800u32 {
            if self.done_days.contains(&key(at)) {
                if let Some(m) = maybe.take() {
                    rest = Some(m);
                    recent |= m < 7;
                }
                n += 1;
            } else if maybe.is_some() || rest.is_some_and(|r| i - r < 7) {
                break;
            } else {
                maybe = Some(i);
            }
            at = at - chrono::Days::new(1);
        }
        (n, recent)
    }

    /// Challenge days from the website (all three done on any computer).
    pub fn merge_days(&mut self, days: &[String]) -> bool {
        let before = self.done_days.len();
        self.done_days.extend(days.iter().cloned());
        self.done_days.len() != before
    }
}

// ── the file ────────────────────────────────────────────────────────────────────────────

fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("challenges.json")
}

pub fn load() -> Daily {
    std::fs::read(file())
        .map(|b| Daily::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

pub fn save(d: &Daily) {
    let Ok(json) = serde_json::to_vec(d) else {
        return;
    };
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = crate::paths::write_atomic(&path, &json) {
        crate::applog::warn(format!("daily challenges weren't kept ({e})"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAN: Can = Can {
        minutes: true,
        practice_left: 50,
    };

    fn fresh(day: &str) -> Daily {
        let mut d = Daily {
            seed: 42,
            ..Default::default()
        };
        d.refresh(day, &CAN);
        d
    }

    #[test]
    fn three_a_day_one_of_each_tier() {
        let d = fresh("2026-12-18");
        let tiers: Vec<Tier> = d
            .slots
            .iter()
            .map(|s| kind(&s.kind).unwrap().tier)
            .collect();
        assert_eq!(tiers, Tier::ALL);
        // (the same day, the same set; another day may differ)
        assert_eq!(fresh("2026-12-18").slots, d.slots);
        let days: BTreeSet<Vec<String>> = (10..28)
            .map(|n| {
                fresh(&format!("2026-12-{n}"))
                    .slots
                    .iter()
                    .map(|s| s.kind.clone())
                    .collect()
            })
            .collect();
        assert!(days.len() > 3, "the sets vary from day to day");
    }

    #[test]
    fn what_cant_be_done_isnt_picked_and_is_swapped() {
        let none = Can {
            minutes: false,
            practice_left: 0,
        };
        for n in 10..28 {
            let mut d = Daily {
                seed: 7,
                ..Default::default()
            };
            d.refresh(&format!("2026-12-{n}"), &none);
            for s in &d.slots {
                let k = kind(&s.kind).unwrap();
                assert!(
                    !matches!(k.need, Need::Minutes | Need::Practice),
                    "{}",
                    k.id
                );
            }
        }
        // (a minutes one, then drawing time turned off: swapped)
        let mut d = Daily {
            seed: 1,
            day: "2026-12-18".into(),
            slots: vec![
                Slot {
                    kind: "draw-10".into(),
                    ..Default::default()
                },
                Slot {
                    kind: "drill-2".into(),
                    ..Default::default()
                },
                Slot {
                    kind: "drill-4".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(d.refresh("2026-12-18", &none));
        assert_ne!(d.slots[0].kind, "draw-10");
        assert_eq!(kind(&d.slots[0].kind).unwrap().tier, Tier::Easy);
    }

    #[test]
    fn progress_finishes_challenges_and_all_three_give_the_bonus() {
        let mut d = Daily {
            seed: 1,
            day: "2026-12-18".into(),
            slots: ["draw-10", "drill-2", "drill-7"]
                .map(|k| Slot {
                    kind: k.into(),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        let day = "2026-12-18";
        assert_eq!(d.apply(&Event::Minutes(4), day), Finished::default());
        assert_eq!(d.slots[0].progress, 4);
        let f = d.apply(&Event::Minutes(12), day);
        assert_eq!(f.slots, vec![(Tier::Easy, "Draw for 10 minutes")]);
        assert_eq!(d.slots[0].progress, 10);
        // (a drill scoring 5: one of two, not the 7+)
        d.apply(&Event::Drill(5.0), day);
        assert_eq!((d.slots[1].progress, d.slots[2].progress), (1, 0));
        let f = d.apply(&Event::Drill(8.0), day);
        assert_eq!(f.slots.len(), 2);
        assert!(f.bonus);
        assert!(d.done_days.contains(day));
        // (nothing counts twice)
        assert_eq!(d.apply(&Event::Drill(9.0), day), Finished::default());
        // (another day's event: nothing)
        assert_eq!(
            d.apply(&Event::Minutes(99), "2026-12-19"),
            Finished::default()
        );
    }

    #[test]
    fn a_new_brush_only_once() {
        let mut d = Daily {
            day: "2026-12-18".into(),
            slots: vec![Slot {
                kind: "brush-new".into(),
                ..Default::default()
            }],
            tried: ["pencil".to_string()].into(),
            ..Default::default()
        };
        assert!(
            d.apply(&Event::Brush("pencil".into()), "2026-12-18")
                .slots
                .is_empty()
        );
        assert_eq!(
            d.apply(&Event::Brush("ink".into()), "2026-12-18")
                .slots
                .len(),
            1
        );
    }

    #[test]
    fn going_back_a_day_keeps_the_done_set() {
        let mut d = fresh("2026-12-19");
        let set = d.slots.clone();
        // (a time zone change: yesterday again)
        assert!(!d.refresh("2026-12-18", &CAN));
        assert_eq!((d.day.as_str(), &d.slots), ("2026-12-19", &set));
        // (and its events don't count either)
        assert_eq!(
            d.apply(&Event::Drill(9.0), "2026-12-18"),
            Finished::default()
        );
    }

    #[test]
    fn a_streak_forgives_one_day_a_week() {
        let with = |days: &[&str]| Daily {
            done_days: days.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        // (today not done yet: the streak runs to yesterday)
        let d = with(&["2026-12-15", "2026-12-16", "2026-12-17"]);
        assert_eq!(d.streak("2026-12-18"), (3, false));
        // (the 16th missed: a rest day)
        let d = with(&["2026-12-14", "2026-12-15", "2026-12-17", "2026-12-18"]);
        assert_eq!(d.streak("2026-12-18"), (4, true));
        // (two missed in a week: it stops at the second)
        let d = with(&["2026-12-12", "2026-12-14", "2026-12-16", "2026-12-17"]);
        assert_eq!(d.streak("2026-12-18").0, 3);
        // (nothing at all)
        assert_eq!(with(&[]).streak("2026-12-18"), (0, false));
        // (two days ago, then yesterday missed: still on, the rest day used)
        let d = with(&["2026-12-15", "2026-12-16"]);
        assert_eq!(d.streak("2026-12-18"), (2, true));
    }
}
