//! Badges and special icons (S17-T25): milestones, each with its own mark and tier.
//!
//! The website gives them, from the account's XP ledger (`apps/web/src/lib/server/badges.ts`
//! in Krayumi-Web: keep [`BADGES`] the same as its list), with their XP once; this computer
//! counts the same things from the XP it earns ([`Stats`]), so a badge shows at once, offline
//! and before an account is linked (its XP comes when the website sees it).
//!
//! Hidden badges show as "???" until earned. (Four marks are letters here where the website
//! draws a sign the app's font doesn't have: ✎ 1st, ↗ Link, ◎ 10!, ↺ Back.) Up to three earned badges can be pinned by the
//! name, and some unlock an icon to show by it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::xp::{Entry, Source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Bronze,
    Silver,
    Gold,
    Special,
}

impl Tier {
    /// The medal's colour and its mark's.
    pub fn colours(self) -> ([f32; 4], [f32; 4]) {
        let c = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
        match self {
            Tier::Bronze => (c(0xe8, 0xc4, 0xa0), c(0x5a, 0x34, 0x16)),
            Tier::Silver => (c(0xdf, 0xe3, 0xe8), c(0x3b, 0x43, 0x50)),
            Tier::Gold => (c(0xf6, 0xd9, 0x78), c(0x5c, 0x43, 0x00)),
            Tier::Special => (c(0xd9, 0xcb, 0xf3), c(0x3c, 0x2a, 0x6b)),
        }
    }
}

/// What a badge counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Minutes,
    Streak,
    Drills,
    Practice,
    ChallengeDays,
    Prompts,
    Level,
    Shares,
    BestDay,
    Perfect,
    Comeback,
    // community work: the website counts these from the community's own records
    Posts,
    LikesReceived,
    LikesGiven,
    Featured,
    Packs,
    Favourites,
    IdeasBuilt,
    /// course certificates (S17-T28)
    Certificates,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Badge {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub tier: Tier,
    pub mark: &'static str,
    pub xp: u32,
    pub stat: Stat,
    pub at: u64,
    pub hidden: bool,
    pub icon: bool,
}

#[allow(clippy::too_many_arguments)]
const fn b(
    id: &'static str,
    name: &'static str,
    about: &'static str,
    tier: Tier,
    mark: &'static str,
    xp: u32,
    stat: Stat,
    at: u64,
    hidden: bool,
    icon: bool,
) -> Badge {
    Badge {
        id,
        name,
        about,
        tier,
        mark,
        xp,
        stat,
        at,
        hidden,
        icon,
    }
}

use Stat::*;
use Tier::*;

/// Every badge (the website's list, in its order).
pub const BADGES: &[Badge] = &[
    b(
        "first-drawing",
        "First lines",
        "Your first minute of drawing",
        Bronze,
        "1st",
        25,
        Minutes,
        1,
        false,
        false,
    ),
    b(
        "hours-10",
        "10 hours",
        "10 hours of drawing",
        Bronze,
        "10h",
        100,
        Minutes,
        600,
        false,
        false,
    ),
    b(
        "hours-100",
        "100 hours",
        "100 hours of drawing",
        Silver,
        "100h",
        250,
        Minutes,
        6000,
        false,
        false,
    ),
    b(
        "hours-1000",
        "1000 hours",
        "1000 hours of drawing",
        Gold,
        "1kh",
        500,
        Minutes,
        60000,
        false,
        true,
    ),
    b(
        "streak-7",
        "A week",
        "Drew 7 days in a row",
        Bronze,
        "7d",
        100,
        Streak,
        7,
        false,
        false,
    ),
    b(
        "streak-30",
        "A month",
        "Drew 30 days in a row",
        Silver,
        "30d",
        250,
        Streak,
        30,
        false,
        false,
    ),
    b(
        "streak-365",
        "A year",
        "Drew 365 days in a row",
        Gold,
        "365",
        500,
        Streak,
        365,
        false,
        true,
    ),
    b(
        "drills-10",
        "Warming up",
        "10 drills finished",
        Bronze,
        "10",
        50,
        Drills,
        10,
        false,
        false,
    ),
    b(
        "drills-100",
        "Steady hand",
        "100 drills finished",
        Silver,
        "100",
        150,
        Drills,
        100,
        false,
        false,
    ),
    b(
        "drills-1000",
        "Drill master",
        "1000 drills finished",
        Gold,
        "1k",
        400,
        Drills,
        1000,
        false,
        true,
    ),
    b(
        "practice-10",
        "Learning the ropes",
        "10 practice tasks done",
        Bronze,
        "P",
        50,
        Practice,
        10,
        false,
        false,
    ),
    b(
        "practice-50",
        "Knows the app",
        "50 practice tasks done",
        Silver,
        "P+",
        150,
        Practice,
        50,
        false,
        false,
    ),
    b(
        "challenges-1",
        "All three",
        "All three daily challenges in a day",
        Bronze,
        "3",
        50,
        ChallengeDays,
        1,
        false,
        false,
    ),
    b(
        "challenges-30",
        "Thirty days of three",
        "All three daily challenges on 30 days",
        Silver,
        "30",
        200,
        ChallengeDays,
        30,
        false,
        false,
    ),
    b(
        "challenges-100",
        "Hundred days of three",
        "All three daily challenges on 100 days",
        Gold,
        "C",
        400,
        ChallengeDays,
        100,
        false,
        true,
    ),
    b(
        "prompts-1",
        "First prompt",
        "A drawing prompt drawn and scored",
        Bronze,
        "!",
        25,
        Prompts,
        1,
        false,
        false,
    ),
    b(
        "prompts-30",
        "Thirty prompts",
        "30 drawing prompts drawn",
        Silver,
        "30!",
        200,
        Prompts,
        30,
        false,
        false,
    ),
    b(
        "prompts-365",
        "A year of prompts",
        "365 drawing prompts drawn",
        Gold,
        "365!",
        500,
        Prompts,
        365,
        false,
        true,
    ),
    b(
        "level-5",
        "Level 5",
        "Reached level 5",
        Bronze,
        "L5",
        50,
        Level,
        5,
        false,
        false,
    ),
    b(
        "level-15",
        "Level 15",
        "Reached level 15",
        Silver,
        "L15",
        200,
        Level,
        15,
        false,
        false,
    ),
    b(
        "level-30",
        "Level 30",
        "Reached level 30",
        Gold,
        "L30",
        500,
        Level,
        30,
        false,
        true,
    ),
    b(
        "share-1",
        "Out there",
        "Your first share link",
        Bronze,
        "Link",
        50,
        Shares,
        1,
        false,
        false,
    ),
    b(
        "marathon",
        "Marathon",
        "Four hours of drawing in one day",
        Special,
        "4h",
        100,
        BestDay,
        240,
        true,
        true,
    ),
    b(
        "bullseye",
        "Bullseye",
        "A drill with a perfect score",
        Special,
        "10!",
        100,
        Perfect,
        1,
        true,
        true,
    ),
    b(
        "comeback",
        "Welcome back",
        "Back to drawing after a month away",
        Special,
        "Back",
        50,
        Comeback,
        1,
        true,
        false,
    ),
    // community work: sharing, being liked and featured, brushes others use, ideas built
    b(
        "post-1",
        "First post",
        "Shared a drawing in the community",
        Bronze,
        "Post",
        25,
        Posts,
        1,
        false,
        false,
    ),
    b(
        "posts-10",
        "Regular",
        "10 drawings shared in the community",
        Silver,
        "10P",
        100,
        Posts,
        10,
        false,
        false,
    ),
    b(
        "posts-50",
        "Gallery",
        "50 drawings shared in the community",
        Gold,
        "50P",
        300,
        Posts,
        50,
        false,
        true,
    ),
    b(
        "likes-10",
        "Liked",
        "10 likes from others on your drawings",
        Bronze,
        "+10",
        50,
        LikesReceived,
        10,
        false,
        false,
    ),
    b(
        "likes-100",
        "Well liked",
        "100 likes from others on your drawings",
        Silver,
        "+100",
        200,
        LikesReceived,
        100,
        false,
        false,
    ),
    b(
        "likes-1000",
        "Crowd favourite",
        "1000 likes from others on your drawings",
        Gold,
        "+1k",
        500,
        LikesReceived,
        1000,
        false,
        true,
    ),
    b(
        "featured-1",
        "Featured",
        "A drawing of yours picked for the week",
        Silver,
        "F",
        250,
        Featured,
        1,
        false,
        false,
    ),
    b(
        "featured-5",
        "Spotlight",
        "Five drawings picked for the week",
        Gold,
        "F5",
        500,
        Featured,
        5,
        false,
        true,
    ),
    b(
        "brushes-1",
        "Brush maker",
        "A brush pack shared in the community",
        Bronze,
        "B",
        50,
        Packs,
        1,
        false,
        false,
    ),
    b(
        "favs-10",
        "Collected",
        "Your brushes saved by 10 others",
        Silver,
        "B10",
        150,
        Favourites,
        10,
        false,
        false,
    ),
    b(
        "favs-100",
        "Brush legend",
        "Your brushes saved by 100 others",
        Gold,
        "B100",
        400,
        Favourites,
        100,
        false,
        true,
    ),
    b(
        "cheer-50",
        "Cheerleader",
        "Liked 50 drawings by others",
        Bronze,
        "Cheer",
        50,
        LikesGiven,
        50,
        false,
        false,
    ),
    b(
        "idea-built",
        "Had an idea",
        "An idea of yours was built into Krayumi",
        Special,
        "Idea",
        150,
        IdeasBuilt,
        1,
        true,
        true,
    ),
    // courses (S17-T28)
    b(
        "course-1",
        "Graduate",
        "Finished a course",
        Silver,
        "Grad",
        300,
        Certificates,
        1,
        false,
        true,
    ),
    b(
        "course-3",
        "Lifelong learner",
        "Finished three courses",
        Gold,
        "3Grad",
        600,
        Certificates,
        3,
        false,
        true,
    ),
];

pub fn badge(id: &str) -> Option<&'static Badge> {
    BADGES.iter().find(|b| b.id == id)
}

/// What this computer's XP shows (kept with the ledger).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stats {
    pub minutes: u64,
    /// days with drawing time
    pub days: BTreeSet<String>,
    /// drawing time's XP by day, the most in one day
    pub best_day: u32,
    pub drills: u32,
    pub practice: u32,
    pub challenge_days: u32,
    pub prompts: u32,
    pub perfect: u32,
    /// today's drawing minutes so far (for the best day)
    day_minutes: (String, u32),
}

impl Stats {
    /// An entry kept: what it adds.
    pub fn count(&mut self, e: &Entry) {
        match e.source {
            Source::Time => {
                self.minutes += e.amount as u64;
                self.days.insert(e.day.clone());
                if self.day_minutes.0 != e.day {
                    self.day_minutes = (e.day.clone(), 0);
                }
                self.day_minutes.1 += e.amount;
                self.best_day = self.best_day.max(self.day_minutes.1);
            }
            Source::Drill => {
                self.drills += 1;
                // (a drill's XP is 10 + twice its score: 30 is a perfect 10)
                if e.amount >= 30 {
                    self.perfect += 1;
                }
            }
            Source::Lesson => self.practice += 1,
            Source::Challenge if e.id.starts_with("challenges:prompt:") => self.prompts += 1,
            Source::Challenge if e.id.ends_with(":all") => self.challenge_days += 1,
            _ => {}
        }
    }

    /// The longest run of days in a row, and whether there's a gap of a month or more.
    pub fn runs(&self) -> (u64, bool) {
        let days: Vec<chrono::NaiveDate> = self
            .days
            .iter()
            .filter_map(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
            .collect();
        let (mut best, mut run, mut back) = (0u64, 0u64, false);
        for (i, d) in days.iter().enumerate() {
            let gap = if i > 0 {
                (*d - days[i - 1]).num_days()
            } else {
                0
            };
            run = if i > 0 && gap == 1 { run + 1 } else { 1 };
            back |= gap >= 30;
            best = best.max(run);
        }
        (best, back)
    }

    /// A stat's value (`level`: the level now).
    pub fn value(&self, stat: Stat, level: u32) -> u64 {
        match stat {
            Minutes => self.minutes,
            Streak => self.runs().0,
            Drills => self.drills as u64,
            Practice => self.practice as u64,
            ChallengeDays => self.challenge_days as u64,
            Prompts => self.prompts as u64,
            Level => level as u64,
            // (share links and community work are the website's to count)
            Shares | Posts | LikesReceived | LikesGiven | Featured | Packs | Favourites
            | IdeasBuilt | Certificates => 0,
            BestDay => self.best_day as u64,
            Perfect => self.perfect as u64,
            Comeback => self.runs().1 as u64,
        }
    }

    /// The badges this computer's XP has earned.
    pub fn earned(&self, level: u32) -> Vec<&'static str> {
        BADGES
            .iter()
            .filter(|b| self.value(b.stat, level) >= b.at)
            .map(|b| b.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xp::entry;

    #[test]
    fn the_list_is_whole() {
        let ids: BTreeSet<&str> = BADGES.iter().map(|b| b.id).collect();
        assert_eq!(ids.len(), BADGES.len(), "ids unique");
        assert_eq!(BADGES.len(), 40, "the website's list has 40 too");
        assert!(BADGES.iter().all(|b| !b.mark.is_empty() && b.xp > 0));
        assert_eq!(BADGES.iter().filter(|b| b.hidden).count(), 4);
    }

    #[test]
    fn counted_from_the_xp_earned() {
        let mut s = Stats::default();
        for d in 11..=17 {
            s.count(&entry(
                Source::Time,
                30,
                &format!("2026-12-{d}"),
                "",
                0,
                None,
            ));
        }
        for _ in 0..10 {
            s.count(&entry(Source::Drill, 20, "2026-12-17", "", 0, None));
        }
        s.count(&entry(Source::Drill, 30, "2026-12-17", "", 0, None));
        s.count(&entry(
            Source::Challenge,
            50,
            "2026-12-17",
            "",
            0,
            Some("2026-12-17:all"),
        ));
        s.count(&entry(
            Source::Challenge,
            30,
            "2026-12-17",
            "",
            0,
            Some("prompt:2026-12-17:0"),
        ));
        let got = s.earned(5);
        for id in [
            "first-drawing",
            "streak-7",
            "drills-10",
            "bullseye",
            "challenges-1",
            "prompts-1",
            "level-5",
        ] {
            assert!(got.contains(&id), "{id}: {got:?}");
        }
        assert!(!got.contains(&"hours-10"), "210 minutes isn't 10 hours");
        assert!(!got.contains(&"marathon"));
        assert_eq!(s.runs(), (7, false));
        // (back after a month away)
        s.count(&entry(Source::Time, 5, "2027-02-01", "", 0, None));
        assert!(s.earned(1).contains(&"comeback"));
    }
}
