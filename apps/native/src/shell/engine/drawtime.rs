//! Drawing time (S19-T12): how long you've actually drawn, per day, per project and per
//! drill or skill, kept on this computer (`drawing-time.json` beside Settings) and shown on
//! the start page.
//!
//! Only drawing counts, not a window left open: each press on the canvas with a tool that
//! draws counts from the pen going down to it lifting, and the pause before it counts too
//! when it's short (looking at the drawing between strokes is drawing). A pause longer
//! than [`IDLE_SECS`] isn't counted at all. Settings › General turns it off; it never
//! asks for anything and never nags.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::state::{State, Tool};

/// A pause between strokes longer than this (seconds) is time away, not drawing.
pub const IDLE_SECS: f64 = 30.0;
/// One press counts at most this long (a pen left resting on the tablet).
pub const PRESS_MAX_SECS: f64 = 300.0;
/// Days kept (older ones go when it's saved).
pub const KEEP_DAYS: usize = 400;
/// How often a change is written (seconds), besides at quitting.
pub const SAVE_EVERY_SECS: f64 = 30.0;

/// One day's drawing: seconds in all, per project, per drill or skill.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Day {
    pub secs: f64,
    pub projects: BTreeMap<String, f64>,
    pub skills: BTreeMap<String, f64>,
}

/// Every day drawn, by its local date (`2026-12-12`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Log {
    pub days: BTreeMap<String, Day>,
}

impl Log {
    /// Read from its JSON (anything damaged: an empty log, never an error).
    pub fn parse(text: &str) -> Log {
        let mut l: Log = serde_json::from_str(text).unwrap_or_default();
        l.days.retain(|k, d| {
            fix(&mut d.secs);
            d.projects.values_mut().for_each(fix);
            d.skills.values_mut().for_each(fix);
            k.len() == 10 && date_of(k).is_some()
        });
        l
    }

    /// `secs` of drawing on `day`, in `project` and (in a drill) `skill`.
    pub fn add(&mut self, day: &str, secs: f64, project: &str, skill: Option<&str>) {
        if !(secs.is_finite() && secs > 0.0) {
            return;
        }
        let d = self.days.entry(day.to_string()).or_default();
        d.secs += secs;
        let project = if project.trim().is_empty() {
            "Untitled"
        } else {
            project.trim()
        };
        *d.projects.entry(project.to_string()).or_default() += secs;
        if let Some(k) = skill {
            *d.skills.entry(k.to_string()).or_default() += secs;
        }
    }

    /// Only the newest [`KEEP_DAYS`] days.
    pub fn trim(&mut self) {
        while self.days.len() > KEEP_DAYS {
            let Some(k) = self.days.keys().next().cloned() else {
                break;
            };
            self.days.remove(&k);
        }
    }

    /// Seconds drawn on `day`.
    pub fn on(&self, day: chrono::NaiveDate) -> f64 {
        self.days.get(&key(day)).map_or(0.0, |d| d.secs)
    }

    /// The `n` days up to and including `today`, oldest first: (day, seconds).
    pub fn last_days(&self, today: chrono::NaiveDate, n: u32) -> Vec<(chrono::NaiveDate, f64)> {
        (0..n)
            .rev()
            .map(|k| {
                let d = today - chrono::Days::new(k as u64);
                (d, self.on(d))
            })
            .collect()
    }

    /// Seconds drawn this week (Monday to `today`).
    pub fn this_week(&self, today: chrono::NaiveDate) -> f64 {
        use chrono::Datelike;
        let back = today.weekday().num_days_from_monday();
        self.last_days(today, back + 1).iter().map(|d| d.1).sum()
    }

    /// Days in a row with some drawing, counted back from today (or from yesterday, when
    /// today has none yet: the streak isn't broken until the day is over).
    pub fn streak(&self, today: chrono::NaiveDate) -> u32 {
        let drew = |d: chrono::NaiveDate| self.on(d) >= 1.0;
        let mut at = if drew(today) {
            today
        } else {
            today - chrono::Days::new(1)
        };
        let mut n = 0;
        while drew(at) && n < 10_000 {
            n += 1;
            at = at - chrono::Days::new(1);
        }
        n
    }

    /// Per project over the `n` days up to `today`, most first.
    pub fn projects(&self, today: chrono::NaiveDate, n: u32) -> Vec<(String, f64)> {
        self.sum_over(today, n, |d| &d.projects)
    }

    /// Per drill or skill over the `n` days up to `today`, most first.
    pub fn skills(&self, today: chrono::NaiveDate, n: u32) -> Vec<(String, f64)> {
        self.sum_over(today, n, |d| &d.skills)
    }

    fn sum_over(
        &self,
        today: chrono::NaiveDate,
        n: u32,
        of: impl Fn(&Day) -> &BTreeMap<String, f64>,
    ) -> Vec<(String, f64)> {
        let mut m: BTreeMap<String, f64> = BTreeMap::new();
        for k in 0..n {
            if let Some(d) = self.days.get(&key(today - chrono::Days::new(k as u64))) {
                for (name, v) in of(d) {
                    *m.entry(name.clone()).or_default() += v;
                }
            }
        }
        let mut v: Vec<(String, f64)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }
}

fn fix(v: &mut f64) {
    if !(v.is_finite() && *v >= 0.0) {
        *v = 0.0;
    }
}

/// A day's key: its date as `YYYY-MM-DD`.
pub fn key(d: chrono::NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn date_of(k: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(k, "%Y-%m-%d").ok()
}

/// Today, on this computer's clock.
pub fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// "6 h 20 m", "45 m", "under a minute".
pub fn shown(secs: f64) -> String {
    let m = (secs / 60.0).floor() as u64;
    match (m / 60, m % 60) {
        (0, 0) if secs > 0.0 => "under a minute".into(),
        (0, m) => format!("{m} m"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} m"),
    }
}

/// The counter: the log (read when first needed) and the press under way.
#[derive(Debug, Clone, Default)]
pub struct Tracker {
    log: Option<Log>,
    /// the press under way: when it began (seconds on the steady clock)
    down: Option<f64>,
    /// when the last press ended
    last_up: Option<f64>,
    /// counted since it was last written
    pub dirty: bool,
    /// when it was last written (steady clock seconds)
    pub saved_at: f64,
    /// presses counted (for practice)
    pub counted: u32,
}

fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("drawing-time.json")
}

/// A tool whose press on the canvas is drawing (not looking around or picking).
pub fn draws(t: Tool) -> bool {
    !matches!(t, Tool::Hand | Tool::Measure | Tool::Eyedropper)
}

/// The steady clock in seconds (since the first call).
pub fn clock() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

impl Tracker {
    /// The log, read from disk the first time.
    pub fn log(&mut self) -> &mut Log {
        self.log.get_or_insert_with(|| {
            std::fs::read(file())
                .map(|b| Log::parse(&String::from_utf8_lossy(&b)))
                .unwrap_or_default()
        })
    }

    /// A log given (checks and previews: nothing is read).
    pub fn with_log(log: Log) -> Tracker {
        Tracker {
            log: Some(log),
            ..Default::default()
        }
    }

    /// The pen went down at `now` (steady clock seconds): the pause before it counts if
    /// it was short.
    pub fn down(&mut self, now: f64, day: &str, project: &str, skill: Option<&str>) {
        if let Some(up) = self.last_up.take() {
            let gap = now - up;
            if (0.0..=IDLE_SECS).contains(&gap) {
                self.log().add(day, gap, project, skill);
                self.dirty = true;
            }
        }
        self.down = Some(now);
    }

    /// The pen lifted at `now`: the press counts.
    pub fn up(&mut self, now: f64, day: &str, project: &str, skill: Option<&str>) {
        let Some(at) = self.down.take() else {
            return;
        };
        let secs = (now - at).clamp(0.0, PRESS_MAX_SECS);
        self.log().add(day, secs, project, skill);
        self.last_up = Some(now);
        self.dirty = true;
        self.counted += 1;
    }

    /// Writes the log if it changed (on another thread; `force`: whatever the time).
    pub fn save(&mut self, now: f64, force: bool) {
        if !self.dirty || (!force && now - self.saved_at < SAVE_EVERY_SECS) {
            return;
        }
        let Some(log) = self.log.as_mut() else {
            return;
        };
        log.trim();
        let Ok(json) = serde_json::to_string(log) else {
            return;
        };
        self.dirty = false;
        self.saved_at = now;
        let path = file();
        let write = move || {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = crate::paths::write_atomic(&path, json.as_bytes()) {
                eprintln!("krayumi: drawing time wasn't kept ({e})");
                crate::applog::warn(format!("drawing time wasn't kept ({e})"));
            }
        };
        if force {
            write();
        } else {
            std::thread::spawn(write);
        }
    }
}

/// What the press counts towards: the project's name and, in a drill, its drill (a
/// warm-up: the round's).
fn what(s: &State) -> (String, Option<String>) {
    let skill = s.drills.session.as_ref().map(|d| match &d.warmup {
        Some(w) => w
            .plan
            .get(d.round as usize)
            .cloned()
            .unwrap_or_else(|| d.id.clone()),
        None => d.id.clone(),
    });
    let project = match &skill {
        Some(_) => "Drills".to_string(),
        None => s.project.name.clone(),
    };
    (project, skill)
}

/// A pause from drawing this long (seconds) is a break: the reminder starts over.
pub const BREAK_RESET: f64 = 300.0;
/// The reminder's choices (minutes of drawing; 0: off).
pub const BREAK_EVERY: [u32; 6] = [0, 20, 30, 45, 60, 90];
/// "Remind me later" puts it off this long (minutes of drawing).
pub const SNOOZE_MINUTES: f64 = 10.0;

/// Break reminders (S15-T18): drawing since the last break, counted as drawing time is (a
/// press and the short pause before it), whether or not drawing time is kept; a pause of
/// [`BREAK_RESET`] is a break. Due after Settings' minutes, it's shown when the pen lifts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Breaks {
    /// seconds drawn since the last break
    pub drawn: f64,
    down: Option<f64>,
    last_up: Option<f64>,
    /// seconds drawn when it's next due (0: Settings' minutes)
    due_at: f64,
    /// the reminder showing
    pub showing: bool,
}

impl Breaks {
    /// A press on the canvas (`down`) or its end at `now`, reminding every `every` minutes
    /// of drawing (0: never).
    pub fn press(&mut self, now: f64, down: bool, every: u32) {
        if down {
            if let Some(up) = self.last_up.take() {
                let gap = now - up;
                if gap >= BREAK_RESET {
                    self.rested();
                } else if (0.0..=IDLE_SECS).contains(&gap) {
                    self.drawn += gap;
                }
            }
            self.down = Some(now);
            return;
        }
        let Some(at) = self.down.take() else {
            return;
        };
        self.drawn += (now - at).clamp(0.0, PRESS_MAX_SECS);
        self.last_up = Some(now);
        let due = if self.due_at > 0.0 {
            self.due_at
        } else {
            every as f64 * 60.0
        };
        if every > 0 && !self.showing && self.drawn >= due {
            self.showing = true;
        }
    }

    /// A break taken: counting starts again.
    pub fn rested(&mut self) {
        self.drawn = 0.0;
        self.due_at = 0.0;
        self.showing = false;
    }

    /// Reminded again after [`SNOOZE_MINUTES`] more of drawing.
    pub fn snooze(&mut self) {
        self.showing = false;
        self.due_at = self.drawn + SNOOZE_MINUTES * 60.0;
    }
}

/// A press on the canvas (`down`) or its end: counted, when Settings counts drawing time
/// and the tool draws; and towards the break reminder.
pub fn press(s: &mut State, down: bool) {
    if down && !draws(s.tool) {
        return;
    }
    s.breaks.press(clock(), down, s.settings.break_every);
    if !s.settings.drawing_time {
        return;
    }
    let (project, skill) = what(s);
    let day = key(today());
    let now = clock();
    if down {
        s.drawtime.down(now, &day, &project, skill.as_deref());
    } else {
        s.drawtime.up(now, &day, &project, skill.as_deref());
    }
}

/// A name a drill or skill id shows as ("ellipse-pages" → "Ellipse pages").
pub fn skill_name(id: &str) -> String {
    drills::drill(id)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| {
            let mut t = id.replace(['-', '_'], " ");
            if let Some(c) = t.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            t
        })
}

/// Help's preview of the start page's card: sample days (some missed, today's coral),
/// the week's total and a per-project list, as an SVG `w` × `h`.
pub fn sample_svg(w: u32, h: u32) -> String {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap_or_default();
    let mut log = Log::default();
    // (a made-up month: a few days off, longer weekends)
    for k in 0..30u64 {
        let d = today - chrono::Days::new(k);
        let m = [
            45, 50, 80, 30, 25, 0, 0, 60, 95, 40, 20, 0, 35, 50, 110, 70, 0, 25, 30, 45, 0, 15, 60,
            90, 40, 0, 20, 30, 55, 75,
        ][k as usize] as f64;
        let p = ["Fox", "City at night", "Fox", "Sketchbook"][(k % 4) as usize];
        log.add(&key(d), m * 60.0, p, None);
        if k % 5 == 0 {
            log.add(&key(d), 600.0, "Drills", Some("ellipse-pages"));
        }
    }
    let (w, h) = (w as f32, h as f32);
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>"
    );
    let text = |o: &mut String, x: f32, y: f32, size: f32, weight: u32, fill: &str, t: &str| {
        o.push_str(&format!(
            "<text x='{x}' y='{y}' font-family='sans-serif' font-size='{size}' font-weight='{weight}' fill='{fill}'>{t}</text>"
        ));
    };
    text(&mut o, 14.0, 24.0, 15.0, 800, "#16161A", "Drawing time");
    let line = format!(
        "This week: {} · Today: {} · {} days in a row",
        shown(log.this_week(today)),
        shown(log.on(today)),
        log.streak(today)
    );
    text(&mut o, 14.0, 44.0, 11.0, 700, "#16161A", &line);
    let days = log.last_days(today, 30);
    let most = days.iter().map(|d| d.1).fold(60.0, f64::max);
    let (cx, cy, cw, ch) = (14.0, 56.0, w - 28.0, h * 0.42);
    let bw = (cw - 29.0 * 3.0) / 30.0;
    for (i, (d, secs)) in days.iter().enumerate() {
        if *secs <= 0.0 {
            continue;
        }
        let bh = (*secs / most) as f32 * ch;
        let fill = if *d == today { "#E8492F" } else { "#B9B4AD" };
        o.push_str(&format!(
            "<rect x='{}' y='{}' width='{bw}' height='{bh}' rx='2' fill='{fill}'/>",
            cx + i as f32 * (bw + 3.0),
            cy + ch - bh
        ));
    }
    o.push_str(&format!(
        "<rect x='{cx}' y='{}' width='{cw}' height='1' fill='#16161A' opacity='0.15'/>",
        cy + ch
    ));
    let mut y = cy + ch + 20.0;
    text(&mut o, 14.0, y, 10.0, 700, "#7A746C", "Per project");
    for (name, secs) in log.projects(today, 30).iter().take(3) {
        y += 15.0;
        text(&mut o, 14.0, y, 11.0, 600, "#16161A", name);
        text(
            &mut o,
            w * 0.5 - 50.0,
            y,
            11.0,
            500,
            "#16161A",
            &shown(*secs),
        );
    }
    o.push_str("</svg>");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> chrono::NaiveDate {
        date_of(s).unwrap()
    }

    #[test]
    fn presses_and_short_pauses_count_long_pauses_dont() {
        let mut t = Tracker::with_log(Log::default());
        let day = "2026-12-12";
        // a 5 s stroke, a 10 s look, a 4 s stroke: 19 s
        t.down(100.0, day, "Fox", None);
        t.up(105.0, day, "Fox", None);
        t.down(115.0, day, "Fox", None);
        t.up(119.0, day, "Fox", None);
        // away for ten minutes, then a 2 s stroke: only the stroke
        t.down(719.0, day, "Fox", None);
        t.up(721.0, day, "Fox", None);
        let log = t.log().clone();
        assert!((log.on(d(day)) - 21.0).abs() < 1e-9);
        assert_eq!(log.days[day].projects["Fox"], 21.0);
        assert!(log.days[day].skills.is_empty());
        assert_eq!(t.counted, 3);
        // a pen resting on the tablet for an hour counts five minutes
        t.down(800.0, day, "Fox", None);
        t.up(4400.0, day, "Fox", None);
        assert!((t.log().on(d(day)) - 21.0 - PRESS_MAX_SECS).abs() < 1e-9);
    }

    #[test]
    fn days_weeks_streaks_projects_and_skills() {
        let mut l = Log::default();
        l.add("2026-12-07", 3600.0, "Fox", None); // Monday
        l.add("2026-12-08", 1800.0, "Fox", None);
        l.add("2026-12-10", 600.0, "Drills", Some("ellipse-pages"));
        l.add("2026-12-11", 1200.0, "City", None);
        l.add("2026-12-12", 60.0, "", None);
        let today = d("2026-12-12");
        assert_eq!(l.this_week(today), 3600.0 + 1800.0 + 600.0 + 1200.0 + 60.0);
        assert_eq!(l.streak(today), 3);
        // nothing yet today: yesterday's streak still stands
        assert_eq!(l.streak(d("2026-12-13")), 3);
        assert_eq!(l.streak(d("2026-12-14")), 0);
        let days = l.last_days(today, 30);
        assert_eq!(days.len(), 30);
        assert_eq!(days[29], (today, 60.0));
        assert_eq!(days[0].0, d("2026-11-13"));
        let p = l.projects(today, 30);
        assert_eq!(p[0], ("Fox".into(), 5400.0));
        assert!(p.iter().any(|x| x.0 == "Untitled"));
        assert_eq!(l.skills(today, 30), vec![("ellipse-pages".into(), 600.0)]);
        assert_eq!(shown(6.0 * 3600.0 + 20.0 * 60.0), "6 h 20 m");
        assert_eq!(shown(45.0 * 60.0 + 10.0), "45 m");
        assert_eq!(shown(7200.0), "2 h");
        assert_eq!(shown(20.0), "under a minute");
    }

    #[test]
    fn a_damaged_file_is_an_empty_log_and_old_days_go() {
        assert_eq!(Log::parse("not json"), Log::default());
        let l = Log::parse(r#"{"days":{"nonsense":{"secs":5},"2026-12-01":{"secs":-3}}}"#);
        assert_eq!(l.days.len(), 1);
        assert_eq!(l.days["2026-12-01"].secs, 0.0);
        let mut big = Log::default();
        let start = d("2024-01-01");
        for k in 0..(KEEP_DAYS as u64 + 20) {
            big.add(&key(start + chrono::Days::new(k)), 60.0, "A", None);
        }
        big.trim();
        assert_eq!(big.days.len(), KEEP_DAYS);
        assert!(!big.days.contains_key("2024-01-01"));
        let json = serde_json::to_string(&big).unwrap();
        assert_eq!(Log::parse(&json), big);
    }

    /// S15-T18: the reminder comes after the minutes of drawing (not of the window being
    /// open), when the pen lifts; a five-minute pause is a break; later puts it off.
    #[test]
    fn a_break_is_due_after_drawing_and_a_pause_counts_as_one() {
        let mut b = Breaks::default();
        // 20 minutes: strokes of 20 s with 10 s between, 40 of them
        let mut t = 0.0;
        let stroke = |b: &mut Breaks, t: &mut f64| {
            b.press(*t, true, 20);
            *t += 20.0;
            b.press(*t, false, 20);
            *t += 10.0;
        };
        for _ in 0..39 {
            stroke(&mut b, &mut t);
        }
        assert!(!b.showing, "{} s", b.drawn);
        // (a long look away isn't drawing)
        t += 120.0;
        stroke(&mut b, &mut t);
        assert!(!b.showing, "{} s", b.drawn);
        for _ in 0..2 {
            stroke(&mut b, &mut t);
        }
        assert!(b.showing && b.drawn >= 1200.0, "{} s", b.drawn);
        // later: ten more minutes
        b.snooze();
        assert!(!b.showing);
        for _ in 0..19 {
            stroke(&mut b, &mut t);
        }
        assert!(!b.showing);
        for _ in 0..2 {
            stroke(&mut b, &mut t);
        }
        assert!(b.showing);
        // a five-minute pause: a break taken
        t += BREAK_RESET + 1.0;
        b.press(t, true, 20);
        assert!(!b.showing && b.drawn == 0.0);
        // off: never
        let mut off = Breaks::default();
        for _ in 0..200 {
            off.press(t, true, 0);
            t += 30.0;
            off.press(t, false, 0);
        }
        assert!(!off.showing);
    }
}
