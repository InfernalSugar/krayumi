//! Drawing from real pictures (M6-T06 #626, its second step): the daily challenge, timed
//! drawing and gesture sessions, and the drills that are meant for a real picture (30-second
//! gesture, Contour in one minute, Blind contour) on one.
//!
//! The pictures come from the app's own reference finder (`engine::ref_find`): licence-clean
//! photos from Openverse (museums, libraries, NASA, national parks, Wikimedia Commons), with
//! their credit shown under them. They're fetched off the window's thread while the round's
//! card says so; offline, the finder's cache is used, and a drill falls back to its drawn
//! subject.
//!
//! - **Daily challenge:** one picture a day, picked from the date (the same search and the
//!   same pick for everyone on the same day: real life, animals and environment in turn, the
//!   calmer pictures first), remembered once picked so it can't change during the day.
//!   One round, untimed.
//! - **Timed drawing:** one picture of a category with a time limit (or none), as the
//!   website's.
//! - **Gesture session:** 5, 10 or 20 pictures, 30 seconds to 2 minutes each, one after
//!   another like a life-drawing class, scored as sketches; a summary at the end.
//!
//! A picture is fitted into the drill canvas on white (contain, centred), the way the
//! website places a reference, and the drawing is graded against it with the grader's
//! weights for its category (`grade-category.ts`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::drills::{H, PROMPT_H, PROMPT_W, W};
use super::ref_find::{self, Found};

/// A picture plan carried as a drill id.
pub const PREFIX: &str = "pictures:";
/// Results kept for the daily challenge, under `daily:<YYYY-MM-DD>`.
pub const DAILY_PREFIX: &str = "daily:";
pub const TIMED_ID: &str = "timed";
pub const GESTURE_ID: &str = "gesture";

/// The categories offered (the finder's photo categories, then master studies).
pub const CATEGORIES: [(&str, &str); 4] = [
    ("real-life", "Real life"),
    ("animals", "Animals"),
    ("environment", "Environment"),
    ("masters", "Master studies"),
];
/// The daily challenge's categories, a day each in turn.
const DAILY_CATEGORIES: [&str; 3] = ["real-life", "animals", "environment"];
/// Timed drawing's limits (0: none), the website's.
pub const TIME_LIMITS: [u32; 6] = [0, 30, 60, 120, 300, 600];
/// Gesture sessions: how many pictures, how long each.
pub const GESTURE_COUNTS: [u32; 3] = [5, 10, 20];
pub const GESTURE_TIMES: [u32; 3] = [30, 60, 120];

/// What's played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Daily,
    Timed {
        category: String,
        secs: u32,
    },
    Gesture {
        category: String,
        count: u32,
        secs: u32,
    },
}

fn known(category: &str) -> bool {
    CATEGORIES.iter().any(|c| c.0 == category)
}

/// The plan as a drill id.
pub fn encode(p: &Plan) -> String {
    match p {
        Plan::Daily => format!("{PREFIX}daily"),
        Plan::Timed { category, secs } => format!("{PREFIX}timed:{category}:{secs}"),
        Plan::Gesture {
            category,
            count,
            secs,
        } => format!("{PREFIX}gesture:{category}:{count}:{secs}"),
    }
}

/// A plan from a drill id (None: not one, or not a plan offered).
pub fn decode(id: &str) -> Option<Plan> {
    let rest = id.strip_prefix(PREFIX)?;
    let parts: Vec<&str> = rest.split(':').collect();
    match parts[..] {
        ["daily"] => Some(Plan::Daily),
        ["timed", c, s] => {
            let secs = s.parse().ok()?;
            (known(c) && TIME_LIMITS.contains(&secs)).then(|| Plan::Timed {
                category: c.into(),
                secs,
            })
        }
        ["gesture", c, n, s] => {
            let (count, secs) = (n.parse().ok()?, s.parse().ok()?);
            (known(c) && GESTURE_COUNTS.contains(&count) && GESTURE_TIMES.contains(&secs)).then(
                || Plan::Gesture {
                    category: c.into(),
                    count,
                    secs,
                },
            )
        }
        _ => None,
    }
}

/// "Real life".
pub fn category_name(id: &str) -> &str {
    CATEGORIES.iter().find(|c| c.0 == id).map_or(id, |c| c.1)
}

/// "30 seconds", "2 minutes".
pub fn time_label(secs: u32) -> String {
    match secs {
        0 => "No limit".into(),
        s if s < 60 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

impl Plan {
    pub fn rounds(&self) -> u32 {
        match self {
            Plan::Gesture { count, .. } => *count,
            _ => 1,
        }
    }

    /// Each round's time limit (None: untimed).
    pub fn limit(&self) -> Option<u32> {
        match self {
            Plan::Daily => None,
            Plan::Timed { secs, .. } => (*secs > 0).then_some(*secs),
            Plan::Gesture { secs, .. } => Some(*secs),
        }
    }

    /// Graded as a rough sketch (ADR-0007): proportions, big shapes and angles.
    pub fn sketch(&self) -> bool {
        matches!(self, Plan::Gesture { .. })
    }

    /// The brush its rounds start with (the drills' brushes: `drills::brush_of`).
    pub fn brush(&self) -> &'static str {
        if self.sketch() { "pen" } else { "pencil" }
    }

    pub fn name(&self) -> String {
        match self {
            Plan::Daily => "Daily challenge".into(),
            Plan::Timed { category, secs } => match secs {
                0 => format!("Drawing: {}", category_name(category)),
                _ => format!("Timed drawing: {}", category_name(category)),
            },
            Plan::Gesture { category, .. } => {
                format!("Gesture session: {}", category_name(category))
            }
        }
    }

    /// What a round asks, in one line, then its steps.
    pub fn blurb(&self) -> String {
        match self {
            Plan::Daily => {
                "Today's picture, the same for everyone: draw it as well as you can.".into()
            }
            Plan::Timed { secs: 0, .. } => "Draw the picture, taking your time.".into(),
            Plan::Timed { secs, .. } => format!(
                "Draw the picture before the time is up ({}).",
                time_label(*secs)
            ),
            Plan::Gesture { secs, .. } => format!(
                "Catch the pose or the big shapes in {}, then on to the next picture.",
                time_label(*secs)
            ),
        }
    }

    pub fn how_to(&self) -> Vec<String> {
        let v: &[&str] = match self {
            Plan::Gesture { .. } => &[
                "Find the line of action first: one long curve through the whole subject.",
                "Hang the big shapes on it with a few quick lines.",
                "No details: when the time's up it's scored, and Next brings the next picture.",
            ],
            _ => &[
                "Block in the big shapes and where they sit on the page first.",
                "Check the proportions and angles against the picture, then the outlines.",
                "Add light and dark last, then press Done.",
            ],
        };
        v.iter().map(|s| s.to_string()).collect()
    }

    /// The result's id in your results.
    pub fn result_id(&self, day: &str) -> String {
        match self {
            Plan::Daily => format!("{DAILY_PREFIX}{day}"),
            Plan::Timed { .. } => TIMED_ID.into(),
            Plan::Gesture { .. } => GESTURE_ID.into(),
        }
    }
}

/// A result's name in lists (None: not a picture result).
pub fn result_name(id: &str) -> Option<String> {
    if let Some(day) = id.strip_prefix(DAILY_PREFIX) {
        return Some(format!("Daily challenge ({day})"));
    }
    match id {
        TIMED_ID => Some("Timed drawing".into()),
        GESTURE_ID => Some("Gesture session".into()),
        _ => None,
    }
}

// ---------------------------------------------------------------- the pictures

/// A picture ready to draw: where it's from, it fitted into the canvas on white (grey, as the
/// grader takes it) and into the card (straight RGBA8, PROMPT_W × PROMPT_H).
#[derive(Debug, Clone)]
pub struct Pic {
    pub found: Found,
    pub gray: Arc<Vec<u8>>,
    pub prompt: Arc<Vec<u8>>,
}

/// `img` contain-fitted and centred on a white `w` × `h` (the website's `referencePixels`).
pub fn fit_on_white(img: &image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    let (iw, ih) = img.dimensions();
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    if iw == 0 || ih == 0 {
        return out;
    }
    let s = (w as f32 / iw as f32).min(h as f32 / ih as f32);
    let (dw, dh) = (
        ((iw as f32 * s).round() as u32).clamp(1, w),
        ((ih as f32 * s).round() as u32).clamp(1, h),
    );
    let small = image::imageops::resize(img, dw, dh, image::imageops::FilterType::Triangle);
    // (on white: a picture's transparent parts show as paper)
    for (x, y, p) in small.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        let px = out.get_pixel_mut(x + (w - dw) / 2, y + (h - dh) / 2);
        for c in 0..3 {
            px[c] = (p[c] as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        }
    }
    out
}

/// Grey, as the website's `toGray` (Rec. 601 luma).
pub fn to_gray(img: &image::RgbaImage) -> Vec<u8> {
    img.pixels()
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).round() as u8)
        .collect()
}

/// A picture made ready from its bytes.
pub fn pic_of(found: Found, bytes: &[u8]) -> Option<Pic> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let canvas = fit_on_white(&img, W, H);
    let prompt = fit_on_white(&img, PROMPT_W, PROMPT_H);
    Some(Pic {
        found,
        gray: Arc::new(to_gray(&canvas)),
        prompt: Arc::new(prompt.into_raw()),
    })
}

/// What a fetch wants.
#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    /// today's picture
    Daily(String),
    /// `n` pictures of a category
    Some { category: String, n: u32, seed: u64 },
    /// `n` pictures for a drill: animals or people (the website's drills)
    ForDrill { n: u32, seed: u64 },
}

/// Pictures being fetched off the window's thread: those in so far, how many are wanted,
/// whether it's over, why it failed.
#[derive(Debug, Default)]
pub struct Fetch {
    pub got: Vec<Pic>,
    pub want: u32,
    pub done: bool,
    pub error: Option<String>,
    pub cancel: AtomicBool,
}

pub type Fetching = Arc<Mutex<Fetch>>;

/// Starts fetching (in tests, nothing is fetched: it fails at once, as offline with an
/// empty cache).
pub fn start(want: Want) -> Fetching {
    let n = match &want {
        Want::Daily(_) => 1,
        Want::Some { n, .. } | Want::ForDrill { n, .. } => *n,
    };
    let f: Fetching = Arc::new(Mutex::new(Fetch {
        want: n,
        ..Default::default()
    }));
    if cfg!(test) {
        if let Ok(mut g) = f.lock() {
            g.done = true;
            g.error = Some("no pictures in tests".into());
        }
        return f;
    }
    let out = f.clone();
    std::thread::Builder::new()
        .name("pictures".into())
        .spawn(move || run(want, out))
        .ok();
    f
}

/// Stopped, or enough pictures in.
fn over(f: &Fetching, want: usize) -> bool {
    match f.lock() {
        Ok(g) => g.cancel.load(Ordering::Relaxed) || g.got.len() >= want,
        Err(_) => true,
    }
}

fn run(want: Want, f: Fetching) {
    let finish = |error: Option<String>| {
        if let Ok(mut g) = f.lock() {
            g.done = true;
            if g.got.is_empty() {
                g.error = error.or_else(|| Some("no pictures found".into()));
            }
        }
    };
    let candidates: Vec<Found> = match &want {
        Want::Daily(day) => match daily_pick(day) {
            Ok(found) => vec![found],
            Err(e) => return finish(Some(e)),
        },
        Want::Some { category, n, seed } => several(&[category.as_str()], *n, *seed),
        Want::ForDrill { n, seed } => several(&["animals", "real-life"], *n, *seed),
    };
    let want_n = f.lock().map(|g| g.want as usize).unwrap_or(0);
    let mut last_err = None;
    for found in candidates {
        if over(&f, want_n) {
            break;
        }
        match ref_find::fetch(&found).and_then(|b| pic_of(found, &b).ok_or("not a picture".into()))
        {
            Ok(p) => {
                if let Ok(mut g) = f.lock() {
                    g.got.push(p);
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    finish(last_err);
}

/// About `n` different pictures of the categories (more than wanted, as a few may not
/// download), from random searches.
fn several(categories: &[&str], n: u32, seed: u64) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let want = n as usize + 3;
    let mut seed = seed | 1;
    for i in 0..6 {
        if out.len() >= want {
            break;
        }
        let cat = categories[i % categories.len()];
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        for f in ref_find::random(cat, want - out.len(), seed >> 1) {
            if !out.iter().any(|o| o.id == f.id) {
                out.push(f);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the daily challenge

const DAY_MS: i64 = 86_400_000;

/// Today's date (UTC, as the website's daily challenge): "YYYY-MM-DD".
pub fn today() -> String {
    day_of(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
    )
}

/// The UTC date at `ms` since the epoch.
pub fn day_of(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.date_naive().format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Days since 1970-01-01 of a "YYYY-MM-DD".
fn day_number(day: &str) -> Option<i64> {
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?;
    Some((d - epoch).num_days())
}

/// The day before.
fn prev(day: &str) -> String {
    day_number(day).map_or_else(String::new, |n| day_of((n - 1) * DAY_MS))
}

/// The website's mulberry32: a day's numbers, the same everywhere.
fn mulberry32(mut seed: u32) -> impl FnMut() -> u32 {
    move || {
        seed = seed.wrapping_add(0x6d2b_79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        t ^ (t >> 14)
    }
}

/// How a day's picture is searched for: its category, its search, and the number that
/// picks it among the results.
pub fn daily_search(day: &str) -> Option<(&'static str, String, u32)> {
    let n = day_number(day)?;
    let category = DAILY_CATEGORIES[n.rem_euclid(DAILY_CATEGORIES.len() as i64) as usize];
    let mut rand = mulberry32((n as u32).wrapping_mul(7919));
    let topics = ref_find::topics(category);
    let topic = topics.get(rand() as usize % topics.len().max(1))?;
    let q = topic
        .queries
        .get(rand() as usize % topic.queries.len().max(1))?
        .clone();
    Some((category, q, rand()))
}

/// The day's pick among `results`: by id, the calmer ones (Beginner and Easy) if any.
pub fn pick_daily(mut results: Vec<Found>, pick: u32) -> Option<Found> {
    results.sort_by(|a, b| a.id.cmp(&b.id));
    let calm: Vec<Found> = results
        .iter()
        .filter(|f| (1..=2).contains(&f.tier))
        .cloned()
        .collect();
    let pool = if calm.is_empty() { results } else { calm };
    let i = pick as usize % pool.len().max(1);
    pool.into_iter().nth(i)
}

/// Remembered once picked (config `daily-picture.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Remembered {
    day: String,
    found: Found,
}

fn remembered_path() -> std::path::PathBuf {
    crate::paths::config_dir().join("daily-picture.json")
}

/// The day's picture: remembered, or searched for and remembered. (Blocking.)
pub fn daily_pick(day: &str) -> Result<Found, String> {
    if let Some(r) = std::fs::read(remembered_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Remembered>(&b).ok())
        .filter(|r| r.day == day)
    {
        return Ok(r.found);
    }
    let (category, q, pick) = daily_search(day).ok_or("no search for the day")?;
    let (results, offline, why) = ref_find::find(&q, category, 1);
    let found = pick_daily(results, pick)
        .ok_or_else(|| why.unwrap_or_else(|| "no picture found for today".into()))?;
    // (offline, the cache's pick may not be everyone's: it isn't kept, so it's searched
    // again next time)
    if !offline
        && let Ok(b) = serde_json::to_vec(&Remembered {
            day: day.into(),
            found: found.clone(),
        })
    {
        let _ = crate::paths::write_atomic(&remembered_path(), &b);
    }
    Ok(found)
}

/// Days in a row with the daily challenge done, up to today (or yesterday, if today's is
/// still to do).
pub fn daily_streak(ids: &[&str], today: &str) -> u32 {
    let done = |d: &str| ids.iter().any(|i| i.strip_prefix(DAILY_PREFIX) == Some(d));
    let mut d = if done(today) {
        today.to_string()
    } else {
        prev(today)
    };
    let mut n = 0;
    while !d.is_empty() && done(&d) {
        n += 1;
        d = prev(&d);
    }
    n
}

// ---------------------------------------------------------------- grading

/// The grader's category for a picture's (the website's `gradeCategory`).
pub fn grade_category(category: &str) -> (grader::Category, &'static str) {
    match category {
        "animals" => (grader::Category::Animals, "animals"),
        "environment" => (grader::Category::Environment, "environment"),
        "anime" | "cartoon" => (grader::Category::Anime, "anime"),
        "real-life" | "masters" => (grader::Category::RealLife, "real-life"),
        _ => (grader::Category::Fundamentals, "fundamentals"),
    }
}

/// A drawing of a picture, scored.
#[derive(Debug, Clone)]
pub struct Graded {
    pub score: f64,
    pub tips: Vec<drills::tell::Tip>,
    pub praise: Option<String>,
    pub shown: drills::precise::Shown,
}

/// A drawing (grey, W × H) scored against a picture, by the drills' own measure
/// (`drills::score::grade_picture`). None: nothing drawn.
pub fn grade(
    drawing: &[u8],
    pic: &Pic,
    strokes: Vec<grader::Stroke>,
    sketch: bool,
) -> Option<Graded> {
    // (ink on the paper, whatever made it: Fill leaves no strokes)
    if drawing.iter().filter(|v| **v < 240).count() < 12 {
        return None;
    }
    let (category, _) = grade_category(&pic.found.category);
    let d = grader::Gray::new(W, H, drawing.to_vec()).ok()?;
    let r = grader::Gray::new(W, H, pic.gray.to_vec()).ok()?;
    let opts = grader::GradeOptions {
        category,
        mode: if sketch {
            grader::Mode::Sketch
        } else {
            grader::Mode::Finished
        },
        strokes,
        ..Default::default()
    };
    let r = drills::score::grade_picture(&d, &r, &opts).ok()?;
    let mut tips = r.tips;
    if tips.is_empty() && r.grade.score < 3.0 {
        tips.push(drills::tell::not_it());
    }
    Some(Graded {
        score: ((r.grade.score as f64) * 10.0).round() / 10.0,
        tips,
        praise: r.praise,
        shown: r.shown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_round_trip_and_unknown_ones_are_refused() {
        for p in [
            Plan::Daily,
            Plan::Timed {
                category: "animals".into(),
                secs: 120,
            },
            Plan::Timed {
                category: "masters".into(),
                secs: 0,
            },
            Plan::Gesture {
                category: "real-life".into(),
                count: 10,
                secs: 30,
            },
        ] {
            assert_eq!(decode(&encode(&p)), Some(p));
        }
        assert_eq!(decode("pictures:timed:animals:45"), None);
        assert_eq!(decode("pictures:gesture:space:5:30"), None);
        assert_eq!(decode("ghosted-lines"), None);
    }

    #[test]
    fn rounds_and_limits() {
        let g = Plan::Gesture {
            category: "animals".into(),
            count: 5,
            secs: 60,
        };
        assert_eq!((g.rounds(), g.limit(), g.sketch()), (5, Some(60), true));
        assert_eq!(Plan::Daily.limit(), None);
        let t = Plan::Timed {
            category: "animals".into(),
            secs: 0,
        };
        assert_eq!((t.rounds(), t.limit(), t.sketch()), (1, None, false));
    }

    /// The website's mulberry32, the same numbers (the first of seed 1 is 0.6270739405881613).
    #[test]
    fn mulberry_matches_the_websites() {
        let mut r = mulberry32(1);
        assert_eq!(r(), 2_693_262_067);
    }

    #[test]
    fn the_day_picks_the_same_search_and_turns_categories() {
        let a = daily_search("2026-12-15").unwrap();
        assert_eq!(daily_search("2026-12-15").unwrap(), a);
        let cats: Vec<&str> = ["2026-12-15", "2026-12-16", "2026-12-17"]
            .iter()
            .map(|d| daily_search(d).unwrap().0)
            .collect();
        let mut sorted = cats.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 3, "{cats:?}");
        assert!(daily_search("not a day").is_none());
    }

    #[test]
    fn the_daily_pick_prefers_calm_pictures_whatever_the_order() {
        let f = |id: &str, tier: u8| Found {
            id: id.into(),
            tier,
            ..Default::default()
        };
        let a = vec![f("c", 4), f("a", 1), f("b", 2), f("d", 3)];
        let mut b = a.clone();
        b.reverse();
        for pick in 0..6 {
            let x = pick_daily(a.clone(), pick).unwrap();
            assert_eq!(x.id, pick_daily(b.clone(), pick).unwrap().id);
            assert!(x.tier <= 2);
        }
        assert_eq!(pick_daily(vec![f("z", 4)], 7).unwrap().id, "z");
        assert!(pick_daily(Vec::new(), 0).is_none());
    }

    #[test]
    fn streaks_count_days_in_a_row() {
        let ids = [
            "daily:2026-12-13",
            "daily:2026-12-14",
            "timed",
            "daily:2026-12-10",
        ];
        assert_eq!(daily_streak(&ids, "2026-12-14"), 2);
        // today still to do: up to yesterday
        assert_eq!(daily_streak(&ids, "2026-12-15"), 2);
        assert_eq!(daily_streak(&ids, "2026-12-17"), 0);
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(prev("2027-01-01"), "2026-12-31");
    }

    #[test]
    fn a_picture_is_fitted_centred_on_white() {
        // a tall black picture: black in the middle columns, white at the sides
        let img = image::RgbaImage::from_pixel(10, 30, image::Rgba([0, 0, 0, 255]));
        let out = fit_on_white(&img, 80, 60);
        assert_eq!(out.get_pixel(40, 30)[0], 0);
        assert_eq!(out.get_pixel(2, 30)[0], 255);
        assert_eq!(out.get_pixel(77, 30)[0], 255);
        let g = to_gray(&out);
        assert_eq!(g.len(), 80 * 60);
    }

    #[test]
    fn a_drawing_like_the_picture_beats_a_scribble_and_blank_is_nothing() {
        // the picture: a dark disc on white
        let mut img = image::RgbaImage::from_pixel(W, H, image::Rgba([255, 255, 255, 255]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (dx, dy) = (x as f32 - 400.0, y as f32 - 300.0);
            if (dx * dx + dy * dy).sqrt() < 150.0 {
                *p = image::Rgba([30, 30, 30, 255]);
            }
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img.clone())
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let pic = pic_of(Found::default(), &bytes).unwrap();
        let stroke = |pts: Vec<(f32, f32)>| grader::Stroke {
            brush_id: "x".into(),
            eraser: false,
            points: pts
                .into_iter()
                .enumerate()
                .map(|(i, (x, y))| grader::StrokePoint {
                    x,
                    y,
                    pressure: 0.5,
                    t: i as f64 * 16.0,
                })
                .collect(),
        };
        // the picture itself, drawn round its edge
        let good = (*pic.gray).clone();
        let pts: Vec<(f32, f32)> = (0..=360)
            .map(|i| {
                let a = (i as f32).to_radians();
                (400.0 + 150.0 * a.cos(), 300.0 + 150.0 * a.sin())
            })
            .collect();
        let g = grade(&good, &pic, vec![stroke(pts)], false).unwrap().score;
        // a scribble in a corner
        let mut bad = vec![255u8; (W * H) as usize];
        for x in 20..120 {
            bad[(40 * W + x) as usize] = 20;
        }
        let b = grade(
            &bad,
            &pic,
            vec![stroke(vec![(20.0, 40.0), (120.0, 40.0)])],
            false,
        )
        .unwrap();
        assert!(g > 9.0 && b.score < 2.0, "{g} vs {}", b.score);
        assert!(!b.tips.is_empty(), "and it's said why");
        // (no strokes: Fill leaves none, and it's a drawing; blank paper is nothing)
        assert!(grade(&bad, &pic, Vec::new(), false).is_some());
        let paper = vec![255; bad.len()];
        assert!(grade(&paper, &pic, Vec::new(), false).is_none());
    }
}
