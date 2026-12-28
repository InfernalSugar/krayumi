//! The warm-up (M6-T07, #627): a short scored routine before you draw. A few timed rounds
//! picked from the warm-up drills (lines, curves, circles, ellipses, squares from every
//! angle, line weight, hatching, scribbled values, a gesture), played one after another in a drill tab of their own: each round is scored
//! when you press Done (or its time is up, with Timed rounds on), and Next brings the next. At the end, a one-line summary
//! against last week, the weekly trend and the days in a row; the tab is thrown away
//! unless you keep it.
//!
//! The routine is carried to its tab as a drill id: [`PREFIX`] then the rounds' drill ids,
//! comma-separated (`engine::drills` plays it).

use super::drills::{self as dr, DrillResult, DrillsUi};

/// The drills a warm-up picks from, in the order the choices show them: loose marks to
/// get the hand going (lines, curves, circles and ellipses, squares from every angle,
/// hatching, scribbled values, quick gestures). Placement tests (corner marks and the
/// like) aren't warm-ups: they're in the drills list.
pub const POOL: &[&str] = &[
    "ghosted-lines",
    "warm-flow-curves",
    "warm-circles",
    "ellipse-pages",
    "warm-squares-angles",
    "two-point-boxes",
    "angle-matching",
    "line-weight-pressure",
    "warm-hatching",
    "warm-scribble-values",
    "gesture-30-second",
];
/// A warm-up's lengths, in minutes.
pub const LENGTHS: [u32; 3] = [3, 5, 10];
/// The id a finished warm-up's average is kept under (with the drills' results).
pub const ID: &str = "warm-up";
/// A warm-up carried as a drill id.
pub const PREFIX: &str = "warm-up:";
/// A round's time when its drill has none of its own.
pub const ROUND_SECS: u32 = 40;
/// The most drills one warm-up uses.
const MOST_DRILLS: usize = 6;

const DAY_MS: u64 = 86_400_000;
const WEEK_MS: u64 = 7 * DAY_MS;

/// Rounds for a length: about 45 s a round, scoring included.
pub fn rounds_for(minutes: u32) -> usize {
    match minutes {
        0..=3 => 4,
        4..=5 => 6,
        _ => 12,
    }
}

/// The routine: `minutes` long, from the drills `chosen` (all of the pool when none are),
/// the weakest first when `weak` (their latest scores; one never played counts as middling),
/// otherwise in an order the seed shuffles. Up to four drills, taking turns.
pub fn plan(
    d: &mut DrillsUi,
    chosen: &[String],
    minutes: u32,
    weak: bool,
    seed: u32,
) -> Vec<String> {
    let mut ids: Vec<&str> = POOL
        .iter()
        .copied()
        .filter(|id| chosen.is_empty() || chosen.iter().any(|c| c == id))
        .filter(|id| drills::drill(id).is_some())
        .collect();
    if ids.is_empty() {
        ids = POOL.to_vec();
    }
    // a small shuffle of its own (the same seed, the same routine)
    let mut r = seed.max(1);
    let mut rnd = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    for i in (1..ids.len()).rev() {
        let j = (rnd() as usize) % (i + 1);
        ids.swap(i, j);
    }
    if weak {
        let score = |id: &str, d: &mut DrillsUi| dr::last(d, id).unwrap_or(5.0);
        let mut scored: Vec<(f64, &str)> = ids.iter().map(|id| (score(id, d), *id)).collect();
        // (stable: equal scores keep the shuffle's order)
        scored.sort_by(|a, b| a.0.total_cmp(&b.0));
        ids = scored.into_iter().map(|x| x.1).collect();
    }
    ids.truncate(MOST_DRILLS);
    let n = rounds_for(minutes);
    (0..n).map(|i| ids[i % ids.len()].to_string()).collect()
}

/// The routine as a drill id.
pub fn encode(plan: &[String]) -> String {
    format!("{PREFIX}{}", plan.join(","))
}

/// A routine from a drill id (None: not a warm-up, or nothing playable in it).
pub fn decode(id: &str) -> Option<Vec<String>> {
    let rest = id.strip_prefix(PREFIX)?;
    let plan: Vec<String> = rest
        .split(',')
        .map(str::trim)
        .filter(|x| drills::drill(x).is_some())
        .map(String::from)
        .collect();
    (!plan.is_empty()).then_some(plan)
}

/// A round's time limit in a warm-up.
pub fn round_secs(drill: &drills::Drill) -> u32 {
    drill.seconds_per_round.unwrap_or(ROUND_SECS)
}

/// The end of a warm-up: what's said about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// "Steadier than last week: 7.2 → 7.8"
    pub line: String,
    /// the last four weeks' averages, oldest first (None: no warm-up that week)
    pub weeks: Vec<Option<f64>>,
    /// days in a row with a drill or a warm-up, today included
    pub streak: u32,
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// The summary for a warm-up that averaged `avg` at `now` (ms), from the results kept
/// before it.
pub fn summarise(before: &[DrillResult], avg: f64, now: u64) -> Summary {
    // (only on today's scale: an older, easier one would make this week look worse)
    let warmups: Vec<&DrillResult> = before
        .iter()
        .filter(|r| r.id == ID && r.scale == super::drills::SCALE)
        .collect();
    let in_week = |k: u64| -> Vec<f64> {
        // week k back: (now - (k+1)·7 days, now - k·7 days]
        let hi = now.saturating_sub(k * WEEK_MS);
        let lo = now.saturating_sub((k + 1) * WEEK_MS);
        warmups
            .iter()
            .filter(|r| r.at > lo && r.at <= hi)
            .map(|r| r.avg)
            .collect()
    };
    let last_week = mean(&in_week(1));
    let line = match last_week {
        Some(w) if avg > w + 0.05 => format!("Steadier than last week: {w:.1} → {avg:.1}"),
        Some(w) if avg < w - 0.05 => {
            format!("A little under last week: {w:.1} → {avg:.1}. Some days are like that.")
        }
        Some(w) => format!("As steady as last week: {w:.1} → {avg:.1}"),
        None => "Your first warm-up this week. Warm up next week to see the trend.".to_string(),
    };
    let mut weeks: Vec<Option<f64>> = (1..4).rev().map(|k| mean(&in_week(k))).collect();
    let mut this = in_week(0);
    this.push(avg);
    weeks.push(mean(&this));
    // the streak: days (counted back from today) with any result
    let today = now / DAY_MS;
    let days: std::collections::BTreeSet<u64> = before
        .iter()
        .map(|r| r.at / DAY_MS)
        .chain(std::iter::once(today))
        .collect();
    let mut streak = 0;
    while days.contains(&(today - streak as u64)) {
        streak += 1;
        if streak as u64 > today {
            break;
        }
    }
    Summary {
        line,
        weeks,
        streak,
    }
}

/// The results a finished warm-up keeps: each drill's rounds as that drill's result (so
/// its "last" score and the skill radar move), then the warm-up's own average.
pub fn results_of(plan: &[String], scores: &[f64], at: u64) -> Vec<DrillResult> {
    let mut out: Vec<DrillResult> = Vec::new();
    for (id, v) in plan.iter().zip(scores) {
        match out.iter_mut().find(|r| &r.id == id) {
            Some(r) => r.rounds.push(*v),
            None => out.push(DrillResult {
                id: id.clone(),
                at,
                avg: 0.0,
                rounds: vec![*v],
                scale: super::drills::SCALE,
            }),
        }
    }
    for r in &mut out {
        r.avg = round1(mean(&r.rounds).unwrap_or(1.0));
    }
    out.push(DrillResult {
        id: ID.into(),
        at,
        avg: round1(mean(scores).unwrap_or(1.0)),
        rounds: scores.to_vec(),
        scale: super::drills::SCALE,
    });
    out
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results from the first, easier scale aren't held against today's: no "a little under last
    /// week" for the same drawing. Files kept before there were scales read as the first.
    #[test]
    fn an_older_scale_isnt_compared_with() {
        let mut old = res(ID, 10 * DAY_MS, 9.6);
        old.scale = 1;
        let now = 17 * DAY_MS;
        let s = summarise(&[old.clone()], 7.0, now);
        assert!(s.line.starts_with("Your first warm-up"), "{}", s.line);
        old.scale = super::super::drills::SCALE;
        assert!(summarise(&[old], 7.0, now).line.contains("9.6"));
        let read: DrillResult =
            serde_json::from_str(r#"{"id":"a","at":1,"avg":9.0,"rounds":[9.0]}"#).unwrap();
        assert_eq!(read.scale, 1);
    }

    fn res(id: &str, at: u64, avg: f64) -> DrillResult {
        DrillResult {
            id: id.into(),
            at,
            avg,
            rounds: vec![avg],
            scale: crate::shell::engine::drills::SCALE,
        }
    }

    #[test]
    fn a_plan_has_the_lengths_rounds_and_at_most_six_drills() {
        let mut d = DrillsUi::default();
        for (m, n) in [(3, 4), (5, 6), (10, 12)] {
            let p = plan(&mut d, &[], m, false, 9);
            assert_eq!(p.len(), n);
            let distinct: std::collections::BTreeSet<_> = p.iter().collect();
            assert!(
                distinct.len() <= MOST_DRILLS && distinct.len() >= 3,
                "{p:?}"
            );
            assert!(p.iter().all(|id| POOL.contains(&id.as_str())));
        }
        assert_eq!(
            plan(&mut d, &[], 5, false, 9),
            plan(&mut d, &[], 5, false, 9)
        );
        // only the chosen drills
        let chosen = vec!["ellipse-pages".to_string(), "angle-matching".to_string()];
        let p = plan(&mut d, &chosen, 5, false, 3);
        assert!(p.iter().all(|id| chosen.contains(id)), "{p:?}");
        assert_ne!(p[0], p[1], "they take turns");
    }

    #[test]
    fn weak_spots_come_first() {
        let mut d = DrillsUi::default();
        let r = dr::results(&mut d);
        for id in POOL {
            r.push(res(id, 0, 8.0));
        }
        r.push(res("ellipse-pages", 1, 3.0));
        r.push(res("warm-hatching", 1, 4.0));
        let p = plan(&mut d, &[], 3, true, 77);
        assert_eq!(p[0], "ellipse-pages");
        assert_eq!(p[1], "warm-hatching");
    }

    /// Every warm-up drill is a drill with a target; corner marks isn't one any more.
    #[test]
    fn the_pool_is_warm_up_drills_only() {
        for id in POOL {
            assert!(drills::drill(id).is_some(), "{id}");
            assert!(drills::target(id, 3, 800.0, 600.0).is_some(), "{id}");
        }
        assert!(!POOL.contains(&"four-corner-marks"));
        assert!(POOL.contains(&"warm-squares-angles") && POOL.contains(&"warm-hatching"));
    }

    #[test]
    fn a_plan_round_trips_as_a_drill_id() {
        let p = vec!["ghosted-lines".to_string(), "ellipse-pages".to_string()];
        let id = encode(&p);
        assert_eq!(decode(&id), Some(p));
        assert_eq!(decode("ghosted-lines"), None);
        assert_eq!(decode("warm-up:nope"), None);
    }

    #[test]
    fn the_summary_compares_last_week_and_counts_the_days() {
        let now = 100 * DAY_MS + 3_600_000;
        let before = vec![
            res(ID, now - 9 * DAY_MS, 7.0),
            res(ID, now - 10 * DAY_MS, 7.4),
            res("ghosted-lines", now - DAY_MS, 6.0),
            res("ghosted-lines", now - 2 * DAY_MS, 6.0),
            res(ID, now - 25 * DAY_MS, 5.0),
        ];
        let s = summarise(&before, 7.8, now);
        assert_eq!(s.line, "Steadier than last week: 7.2 → 7.8");
        assert_eq!(s.weeks.len(), 4);
        assert_eq!(s.weeks[3], Some(7.8));
        assert_eq!(s.weeks[2].map(|v| (v * 10.0).round() / 10.0), Some(7.2));
        assert_eq!(s.weeks[0], Some(5.0));
        assert_eq!(s.streak, 3, "today, yesterday and the day before");
        let first = summarise(&[], 6.4, now);
        assert!(
            first.line.starts_with("Your first warm-up"),
            "{}",
            first.line
        );
        assert_eq!(first.streak, 1);
    }

    #[test]
    fn results_keep_each_drill_and_the_warm_up() {
        let p: Vec<String> = ["ghosted-lines", "ellipse-pages", "ghosted-lines"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let r = results_of(&p, &[8.0, 5.0, 6.0], 42);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].id.as_str(), r[0].avg), ("ghosted-lines", 7.0));
        assert_eq!((r[1].id.as_str(), r[1].avg), ("ellipse-pages", 5.0));
        assert_eq!((r[2].id.as_str(), r[2].avg), (ID, 6.3));
    }
}
