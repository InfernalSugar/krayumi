//! The endless daily challenge (S17-T21): a drawing prompt each day (a subject, a time limit,
//! a style), the same for everyone on the same day (UTC, as the daily picture), scored by
//! Check my drawing, with a streak and the results kept.
//!
//! - **The day's prompt** ([`generate`] with `n = 0`) is free for everyone, as the daily
//!   picture is (#626).
//! - **More prompts** after it (`n = 1, 2, …`, endless), the full history and the streak's
//!   stats come with the subscription.
//! - **The score** ([`score_of`]): Check my drawing's report as a mark out of 10: what it
//!   asks to fix takes off, by how much it matters.
//!
//! Prompts are made from the date alone, so they're the same on every computer and need no
//! connection. Results are kept in `prompts.json` in the config folder.

use serde::{Deserialize, Serialize};

/// What to draw.
const SUBJECTS: &[&str] = &[
    "a fox",
    "an old lighthouse",
    "a sleeping cat",
    "a knight's helmet",
    "a teapot",
    "a heron",
    "a market stall",
    "a pair of worn boots",
    "a dragon the size of a teacup",
    "a bicycle",
    "a tree that has stood for a thousand years",
    "your own hand",
    "a lantern",
    "a whale",
    "a robot gardener",
    "a stack of books",
    "a crow",
    "a mountain hut",
    "a jellyfish",
    "a street musician",
    "a snail",
    "a ship in a bottle",
    "an owl",
    "a bowl of fruit",
    "a train station",
    "a wizard's desk",
    "a horse",
    "a cup of coffee",
    "a frog",
    "a city rooftop",
    "a mushroom village",
    "a deer",
    "an armchair",
    "a hot-air balloon",
    "a koi fish",
    "a bridge",
    "a moth",
    "a castle gate",
    "a sleeping dog",
    "a cactus",
];

/// Where, or doing what.
const SETTINGS: &[&str] = &[
    "in the rain",
    "at dawn",
    "under a full moon",
    "seen from below",
    "seen from above",
    "in a storm",
    "half hidden in fog",
    "in deep snow",
    "on a windy day",
    "by candlelight",
    "reflected in water",
    "at the edge of a cliff",
    "in a crowded room",
    "after a long journey",
    "in midsummer heat",
    "as a tiny figure in a huge space",
    "close up, filling the page",
    "in three poses",
    "with the light behind it",
    "in autumn leaves",
];

/// How to draw it: (style, what it asks).
pub const STYLES: &[(&str, &str)] = &[
    ("Ink only", "no erasing: commit to every line"),
    ("Three values", "only light, middle and dark"),
    (
        "Silhouette first",
        "block in the dark shape, then add detail",
    ),
    ("One colour", "any one colour and its tints"),
    ("Gesture lines", "loose, fast lines that catch the movement"),
    ("Big brush", "a large brush only: no small details"),
    ("Contour", "one continuous line where you can"),
    (
        "Shapes first",
        "build it from simple boxes, balls and cylinders",
    ),
    ("Light and shadow", "make the light's direction clear"),
    ("Limited palette", "three colours at most"),
    ("Negative space", "draw the space around it"),
    ("Your own way", "any style you like"),
];

/// Time limits (minutes).
pub const MINUTES: [u32; 5] = [5, 10, 15, 20, 30];

/// A prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prompt {
    pub day: String,
    /// 0: the day's; 1, 2…: the ones after it
    pub n: u32,
    pub subject: String,
    pub setting: String,
    pub style: String,
    pub how: String,
    pub minutes: u32,
}

impl Default for Prompt {
    fn default() -> Self {
        Prompt {
            day: String::new(),
            n: 0,
            subject: String::new(),
            setting: String::new(),
            style: String::new(),
            how: String::new(),
            minutes: 10,
        }
    }
}

impl Prompt {
    /// "A fox, in the rain"
    pub fn what(&self) -> String {
        let mut s = if self.setting.is_empty() {
            self.subject.clone()
        } else {
            format!("{}, {}", self.subject, self.setting)
        };
        if let Some(c) = s.get(..1) {
            s = c.to_uppercase() + &s[1..];
        }
        s
    }

    /// "15 minutes · Ink only: no erasing: commit to every line"
    pub fn rules(&self) -> String {
        format!("{} minutes · {}: {}", self.minutes, self.style, self.how)
    }
}

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A day's `n`th prompt: the same everywhere.
pub fn generate(day: &str, n: u32) -> Prompt {
    let mut h = day.bytes().fold(0x5eed_u64, |h, b| mix(h ^ b as u64));
    h = mix(h ^ (n as u64).wrapping_mul(0x1000_0000_01b3));
    let mut next = || {
        h = mix(h);
        h
    };
    let subject = SUBJECTS[(next() % SUBJECTS.len() as u64) as usize];
    let setting = SETTINGS[(next() % SETTINGS.len() as u64) as usize];
    let (style, how) = STYLES[(next() % STYLES.len() as u64) as usize];
    let minutes = MINUTES[(next() % MINUTES.len() as u64) as usize];
    Prompt {
        day: day.to_string(),
        n,
        subject: subject.to_string(),
        setting: setting.to_string(),
        style: style.to_string(),
        how: how.to_string(),
        minutes,
    }
}

/// Check my drawing's report as a mark out of 10 (halves): each thing to fix takes off by how
/// much it matters (0–1 → up to 2.5), praise gives a little back.
pub fn score_of(r: &critique::Report) -> f32 {
    let off: f32 = r.fixes.iter().map(|f| f.weight.clamp(0.0, 1.0) * 2.5).sum();
    let back = (r.praise.len() as f32 * 0.25).min(1.0);
    let s = (10.0 - off + back).clamp(1.0, 10.0);
    (s * 2.0).round() / 2.0
}

/// One prompt drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Done {
    pub prompt: Prompt,
    pub score: f32,
    /// how long it took (seconds)
    pub secs: u32,
    /// when (ms since 1970)
    pub at: u64,
}

/// Every prompt drawn, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct History {
    pub done: Vec<Done>,
}

/// Results kept at most.
const KEEP: usize = 3000;

impl History {
    pub fn parse(text: &str) -> History {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn add(&mut self, d: Done) {
        // (one result a prompt: drawn again, the better one stays)
        if let Some(old) = self
            .done
            .iter_mut()
            .find(|o| o.prompt.day == d.prompt.day && o.prompt.n == d.prompt.n)
        {
            if d.score > old.score {
                *old = d;
            }
            return;
        }
        self.done.push(d);
        if self.done.len() > KEEP {
            let over = self.done.len() - KEEP;
            self.done.drain(..over);
        }
    }

    /// The day's results, by prompt.
    pub fn on(&self, day: &str) -> Vec<&Done> {
        self.done.iter().filter(|d| d.prompt.day == day).collect()
    }

    /// The prompt to draw next today: the day's own, or the one after the last drawn.
    pub fn next_n(&self, day: &str) -> u32 {
        self.on(day)
            .iter()
            .map(|d| d.prompt.n + 1)
            .max()
            .unwrap_or(0)
    }

    fn drew(&self, day: &str) -> bool {
        self.done.iter().any(|d| d.prompt.day == day)
    }

    /// Days in a row with a prompt drawn, up to today (today not drawn yet doesn't break it).
    pub fn streak(&self, today: &str) -> u32 {
        let Ok(mut at) = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d") else {
            return 0;
        };
        let key = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
        if !self.drew(&key(at)) {
            at = at - chrono::Days::new(1);
        }
        let mut n = 0;
        while n < 5000 && self.drew(&key(at)) {
            n += 1;
            at = at - chrono::Days::new(1);
        }
        n
    }

    /// The longest streak ever.
    pub fn best_streak(&self) -> u32 {
        let mut days: Vec<chrono::NaiveDate> = self
            .done
            .iter()
            .filter_map(|d| chrono::NaiveDate::parse_from_str(&d.prompt.day, "%Y-%m-%d").ok())
            .collect();
        days.sort();
        days.dedup();
        let (mut best, mut run) = (0, 0);
        for (i, d) in days.iter().enumerate() {
            run = if i > 0 && *d - days[i - 1] == chrono::Duration::days(1) {
                run + 1
            } else {
                1
            };
            best = best.max(run);
        }
        best
    }

    /// The average score, and how many prompts were drawn.
    pub fn average(&self) -> (f32, usize) {
        let n = self.done.len();
        if n == 0 {
            return (0.0, 0);
        }
        (self.done.iter().map(|d| d.score).sum::<f32>() / n as f32, n)
    }
}

// ── the file ────────────────────────────────────────────────────────────────────────────

fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("prompts.json")
}

pub fn load() -> History {
    std::fs::read(file())
        .map(|b| History::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

pub fn save(h: &History) {
    let Ok(json) = serde_json::to_vec(h) else {
        return;
    };
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = crate::paths::write_atomic(&path, &json) {
        crate::applog::warn(format!("drawing prompts weren't kept ({e})"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_days_prompts_are_the_same_everywhere_and_endless() {
        let a = generate("2026-12-18", 0);
        assert_eq!(a, generate("2026-12-18", 0));
        assert!(MINUTES.contains(&a.minutes));
        assert!(
            a.what().chars().next().unwrap().is_uppercase(),
            "{}",
            a.what()
        );
        assert!(a.rules().contains(&a.style));
        // (more prompts differ from it, and days differ)
        let more: std::collections::BTreeSet<String> =
            (0..30).map(|n| generate("2026-12-18", n).what()).collect();
        assert!(more.len() > 20);
        let days: std::collections::BTreeSet<String> = (1..29)
            .map(|d| generate(&format!("2026-12-{d:02}"), 0).what())
            .collect();
        assert!(days.len() > 20);
    }

    fn finding(w: f32) -> critique::Finding {
        critique::Finding {
            check: "wobble",
            weight: w,
            title: String::new(),
            tip: String::new(),
            marks: Vec::new(),
        }
    }

    #[test]
    fn the_score_comes_from_check_my_drawing() {
        let clean = critique::Report::default();
        assert_eq!(score_of(&clean), 10.0);
        let some = critique::Report {
            fixes: vec![finding(0.4), finding(0.2)],
            praise: vec!["Clean lines".into()],
            ..Default::default()
        };
        // 10 − 1.5 + 0.25 = 8.75 → 9 (halves)
        assert_eq!(score_of(&some), 9.0);
        let bad = critique::Report {
            fixes: (0..10).map(|_| finding(1.0)).collect(),
            ..Default::default()
        };
        assert_eq!(score_of(&bad), 1.0);
    }

    fn done(day: &str, n: u32, score: f32) -> Done {
        Done {
            prompt: generate(day, n),
            score,
            secs: 600,
            at: 0,
        }
    }

    #[test]
    fn history_streaks_and_the_next_prompt() {
        let mut h = History::default();
        assert_eq!(h.next_n("2026-12-18"), 0);
        for d in ["2026-12-14", "2026-12-15", "2026-12-17"] {
            h.add(done(d, 0, 6.0));
        }
        h.add(done("2026-12-18", 0, 7.0));
        h.add(done("2026-12-18", 1, 8.0));
        assert_eq!(h.next_n("2026-12-18"), 2);
        assert_eq!(h.streak("2026-12-18"), 2);
        assert_eq!(h.streak("2026-12-19"), 2, "today not drawn yet");
        assert_eq!(h.best_streak(), 2);
        // (drawn again: the better one stays, once)
        h.add(done("2026-12-18", 0, 9.0));
        h.add(done("2026-12-18", 0, 5.0));
        assert_eq!(h.on("2026-12-18").len(), 2);
        assert_eq!(h.on("2026-12-18")[0].score, 9.0);
        let (avg, n) = h.average();
        assert_eq!(n, 5);
        assert!((avg - (6.0 * 3.0 + 9.0 + 8.0) / 5.0).abs() < 0.01);
    }
}
