//! XP, points and levels (S17-T22): one ledger per account, on krayumi.com, fed from this
//! computer.
//!
//! - **Entries:** every award is an entry (its own id, its source, how much, when, the local
//!   day it counts for), so the total can be rebuilt and nothing counts twice. Anything in
//!   the app earns with [`earn`] (drills, practice tasks, drawing time; challenges, badges and
//!   courses later); the entry waits in [`Ledger::pending`] until the website takes it.
//! - **The website owns the total** (`/api/app/xp`): it checks each entry (a known source, a
//!   plausible amount, no time in the future, a cap per source per day) and keeps it once by
//!   its id, so two computers, or one sending twice, never double. A tampered `xp.json` can't
//!   raise the account's total past those caps.
//! - **Offline, or no account yet:** entries wait here and the bar counts them at once; they
//!   go up when the app is linked (claimed once: an entry the website took is gone from here).
//! - **Levels** ([`level_of`]): level n → n + 1 takes round(100 × n^1.5) XP, no cap. The
//!   highest level reached is kept, here and on the website: nobody goes down a level.
//!
//! Kept in `xp.json` in the config folder. The website's copy of the curve and the sources is
//! `apps/web/src/lib/server/xp.ts` in Krayumi-Web: keep them the same.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Where XP comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// drawing time: 1 XP a minute
    Time,
    /// a drill finished (a warm-up's drills too)
    Drill,
    /// a practice task or lesson step done the first time
    Lesson,
    /// a daily challenge (S17-T24)
    Challenge,
    /// a badge earned (S17-T25)
    Badge,
    /// a course step (S17-T28)
    Course,
    /// a course certificate (S17-T28)
    Certificate,
}

impl Source {
    /// The most one entry may give, and one day (the website's caps, `SOURCES` in xp.ts).
    pub fn caps(self) -> (u32, u32) {
        match self {
            Source::Time => (60, TIME_A_DAY),
            Source::Drill => (40, 600),
            Source::Lesson => (25, 600),
            Source::Challenge => (100, 400),
            Source::Badge => (250, 1000),
            Source::Course => (100, 600),
            Source::Certificate => (500, 1000),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::Time => "drawing time",
            Source::Drill => "drills",
            Source::Lesson => "practice",
            Source::Challenge => "challenges",
            Source::Badge => "badges",
            Source::Course => "courses",
            Source::Certificate => "certificates",
        }
    }

    fn of(name: &str) -> Option<Source> {
        serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
    }
}

/// Drawing time's XP a day, at most (4 hours; the time is still logged).
pub const TIME_A_DAY: u32 = 240;
/// Entries kept waiting at most (the oldest go first: weeks offline at most).
pub const PENDING_MAX: usize = 20_000;
/// Days of this computer's own XP kept by source (the day caps, today's breakdown).
const DAYS_KEPT: usize = 8;
/// Drawing minutes go into one entry once there are this many (and when XP is sent).
pub const TIME_CHUNK: u32 = 10;

// ── levels ──────────────────────────────────────────────────────────────────────────────

/// XP from level `n` to level `n + 1`.
pub fn step_of(n: u32) -> u64 {
    (100.0 * (n as f64).powf(1.5)).round() as u64
}

/// XP needed to reach level `n` (level 1: none).
pub fn xp_for(n: u32) -> u64 {
    (1..n).map(step_of).sum()
}

/// The level a total reaches.
pub fn level_of(total: u64) -> u32 {
    let mut n = 1;
    let mut need = 0;
    while n < 100_000 {
        need += step_of(n);
        if total < need {
            return n;
        }
        n += 1;
    }
    n
}

/// A level as shown: the level (never below `best`), XP into it and the XP it takes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Level {
    pub total: u64,
    pub level: u32,
    pub into: u64,
    pub step: u64,
}

pub fn level_view(total: u64, best: u32) -> Level {
    let level = level_of(total).max(best).max(1);
    let step = step_of(level);
    let into = total.saturating_sub(xp_for(level)).min(step);
    Level {
        total,
        level,
        into,
        step,
    }
}

// ── the ledger ──────────────────────────────────────────────────────────────────────────

/// One award.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub source: Source,
    pub amount: u32,
    /// when it was earned (ms since 1970)
    pub at: u64,
    /// the local day it counts for (`2026-12-18`)
    pub day: String,
    /// what it was for (a drill's id, a practice task's…)
    #[serde(rename = "ref", default)]
    pub what: String,
}

/// What the website last said: the account's total and level, and a day's XP by source.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Site {
    pub total: u64,
    pub level: u32,
    pub day: String,
    pub today: Vec<(String, u64)>,
    /// the link it's for (its `linked_at`): another link starts over
    pub linked_at: u64,
    /// the account's badges (S17-T25), those pinned by the name, and the name's icon
    pub badges: Vec<String>,
    pub pins: Vec<String>,
    pub icon: Option<String>,
    /// the title chosen (S17-T27), and those unlocked
    pub title: Option<String>,
    pub titles: Vec<String>,
    /// the border round the picture (S17-T26), and those unlocked
    pub border: Option<String>,
    pub borders: Vec<String>,
}

/// This computer's side: entries waiting, what the website said, the highest level shown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ledger {
    pub pending: Vec<Entry>,
    pub site: Option<Site>,
    /// the highest level shown here (celebrated once)
    pub best: u32,
    /// this computer's XP by day and source (the last few days)
    pub days: BTreeMap<String, BTreeMap<Source, u32>>,
    /// drawing time: the day being counted, and its seconds not yet a whole minute
    pub time_seen: (String, f64),
    /// whole minutes drawn not yet in an entry (they count on the bar already)
    pub time_minutes: u32,
    /// what this computer's XP shows, for badges (S17-T25)
    pub stats: crate::badges::Stats,
    /// badges already told about (a new one shows a notice once)
    pub seen_badges: std::collections::BTreeSet<String>,
    /// badges looked at once (the first look tells of nothing)
    pub badges_looked: bool,
}

/// What [`Ledger::add`] made of an award.
#[derive(Debug, Clone, PartialEq)]
pub enum Added {
    /// kept (the XP it gives: less than asked when the day's cap is near)
    Kept(u32),
    /// nothing: the day's cap for its source is reached, or the id is waiting already
    Nothing,
}

impl Ledger {
    pub fn parse(text: &str) -> Ledger {
        let mut l: Ledger = serde_json::from_str(text).unwrap_or_default();
        l.pending
            .retain(|e| e.amount > 0 && e.amount <= e.source.caps().0 && valid_id(&e.id));
        l
    }

    /// Today's XP from this computer for `source`.
    /// Minutes of drawing time counted today (in entries and not yet).
    pub fn minutes_on(&self, day: &str) -> u32 {
        self.used(day, Source::Time)
            + if self.time_seen.0 == day {
                self.time_minutes
            } else {
                0
            }
    }

    fn used(&self, day: &str, source: Source) -> u32 {
        self.days
            .get(day)
            .and_then(|d| d.get(&source))
            .copied()
            .unwrap_or(0)
    }

    /// An award: kept to send, within its source's caps for the day.
    pub fn add(&mut self, mut e: Entry) -> Added {
        let (per, a_day) = e.source.caps();
        if !valid_id(&e.id) || self.pending.iter().any(|p| p.id == e.id) {
            return Added::Nothing;
        }
        let left = a_day.saturating_sub(self.used(&e.day, e.source));
        e.amount = e.amount.min(per).min(left);
        if e.amount == 0 {
            return Added::Nothing;
        }
        *self
            .days
            .entry(e.day.clone())
            .or_default()
            .entry(e.source)
            .or_default() += e.amount;
        while self.days.len() > DAYS_KEPT {
            let Some(k) = self.days.keys().next().cloned() else {
                break;
            };
            self.days.remove(&k);
        }
        let n = e.amount;
        self.stats.count(&e);
        self.pending.push(e);
        if self.pending.len() > PENDING_MAX {
            let over = self.pending.len() - PENDING_MAX;
            self.pending.drain(..over);
        }
        Added::Kept(n)
    }

    /// Drawing time: `secs` more of active drawing ([`ActiveClock`]) on `day`. Whole minutes
    /// become XP (an entry every [`TIME_CHUNK`] of them, or at [`Self::flush_time`]), up to
    /// [`TIME_A_DAY`] a day.
    pub fn active(&mut self, day: &str, secs: f64, now_ms: u64) {
        if !(secs.is_finite() && secs > 0.0) {
            return;
        }
        if self.time_seen.0 != day {
            // (a new day: what was left of the last one goes in first)
            self.flush_time(now_ms);
            self.time_seen = (day.to_string(), 0.0);
        }
        self.time_seen.1 += secs;
        if self.time_seen.1 < 60.0 {
            return;
        }
        let minutes = (self.time_seen.1 / 60.0).floor();
        self.time_seen.1 -= minutes * 60.0;
        let left = TIME_A_DAY
            .saturating_sub(self.used(day, Source::Time))
            .saturating_sub(self.time_minutes);
        self.time_minutes += (minutes as u32).min(left);
        if self.time_minutes >= TIME_CHUNK {
            self.flush_time(now_ms);
        }
    }

    /// Minutes drawn and not yet in an entry go into one.
    pub fn flush_time(&mut self, now_ms: u64) {
        if self.time_minutes == 0 || self.time_seen.0.is_empty() {
            return;
        }
        let mut n = std::mem::take(&mut self.time_minutes);
        let day = self.time_seen.0.clone();
        // (an entry gives at most an hour)
        while n > 0 {
            let chunk = n.min(Source::Time.caps().0);
            n -= chunk;
            let _ = self.add(entry(Source::Time, chunk, &day, "", now_ms, None));
        }
    }

    /// The total as shown: the website's, and what's waiting to go up.
    pub fn total(&self) -> u64 {
        let waiting: u64 = self.pending.iter().map(|e| e.amount as u64).sum();
        self.site.as_ref().map_or(0, |s| s.total) + waiting + self.time_minutes as u64
    }

    /// The level as shown (never below the highest reached, here or on the website).
    pub fn level(&self) -> Level {
        let site = self.site.as_ref().map_or(1, |s| s.level);
        level_view(self.total(), self.best.max(site))
    }

    /// A new level reached since the last look: it's kept, and returned once to celebrate.
    pub fn level_up(&mut self) -> Option<u32> {
        let l = self.level().level;
        if l > self.best {
            let first = self.best == 0;
            self.best = l;
            // (the first look: the level as it stands, no party)
            return (!first).then_some(l);
        }
        None
    }

    /// `day`'s XP by source, most first: the website's for the account, and what's waiting
    /// here (or this computer's own, with no account).
    pub fn today(&self, day: &str) -> Vec<(Source, u64)> {
        let mut m: BTreeMap<Source, u64> = BTreeMap::new();
        match self.site.as_ref().filter(|s| s.day == day) {
            Some(s) => {
                for (name, xp) in &s.today {
                    if let Some(src) = Source::of(name) {
                        *m.entry(src).or_default() += xp;
                    }
                }
                for e in self.pending.iter().filter(|e| e.day == day) {
                    *m.entry(e.source).or_default() += e.amount as u64;
                }
            }
            None => {
                for (src, n) in self.days.get(day).into_iter().flatten() {
                    *m.entry(*src).or_default() += *n as u64;
                }
            }
        }
        if self.time_seen.0 == day && self.time_minutes > 0 {
            *m.entry(Source::Time).or_default() += self.time_minutes as u64;
        }
        let mut v: Vec<(Source, u64)> = m.into_iter().filter(|x| x.1 > 0).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// The website's answer put in: the entries it took or refused are done with.
    pub fn took(&mut self, r: &Reply, linked_at: u64) {
        let gone: std::collections::BTreeSet<&str> = r
            .taken
            .iter()
            .map(|t| t.id.as_str())
            .chain(r.refused.iter().map(|t| t.id.as_str()))
            .collect();
        self.pending.retain(|e| !gone.contains(e.id.as_str()));
        self.site = Some(Site {
            total: r.total,
            level: r.level,
            day: r.day.clone(),
            today: r.today.iter().map(|t| (t.source.clone(), t.xp)).collect(),
            linked_at,
            badges: r.badges.iter().map(|b| b.id.clone()).collect(),
            pins: r.pins.clone(),
            icon: r.icon.clone(),
            title: r.title.clone(),
            titles: r.titles.clone(),
            border: r.border.clone(),
            borders: r.borders.clone(),
        });
    }

    /// The badges earned: the account's (the website's word) and what this computer's XP
    /// shows (offline, or before linking).
    pub fn badges(&self) -> std::collections::BTreeSet<String> {
        let mut out: std::collections::BTreeSet<String> = self
            .stats
            .earned(self.level().level)
            .into_iter()
            .map(str::to_string)
            .collect();
        if let Some(s) = &self.site {
            out.extend(s.badges.iter().cloned());
        }
        out
    }

    /// Badges earned since the last look (the first look: none, they're all just noted).
    pub fn new_badges(&mut self) -> Vec<String> {
        let all = self.badges();
        let fresh: Vec<String> = all.difference(&self.seen_badges).cloned().collect();
        self.seen_badges = all;
        if !self.badges_looked {
            self.badges_looked = true;
            return Vec::new();
        }
        fresh
    }

    /// The account unlinked, or another linked: the website's numbers are forgotten.
    pub fn unlinked(&mut self) {
        self.site = None;
        self.best = level_of(self.total());
    }
}

/// An id the website takes (letters, digits and `:._-/`, 4 to 80 long).
pub fn valid_id(id: &str) -> bool {
    (4..=80).contains(&id.len())
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":._-/".contains(&b))
}

/// An award as an entry. `once`: an id of its own for something that counts only once ever
/// (a practice task), so two computers can't both earn it; otherwise a new id.
pub fn entry(
    source: Source,
    amount: u32,
    day: &str,
    what: &str,
    now_ms: u64,
    once: Option<&str>,
) -> Entry {
    let id = match once {
        Some(key) => {
            let clean: String = key
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || ":._-/".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let id = format!("{}:{clean}", source.name().replace(' ', "-"));
            if valid_id(&id) {
                id
            } else {
                format!("once:{}", &hex(&Sha256::digest(key.as_bytes()))[..40])
            }
        }
        None => new_id(now_ms),
    };
    Entry {
        id,
        source,
        amount,
        at: now_ms,
        day: day.to_string(),
        what: what.chars().take(120).collect(),
    }
}

fn hex(b: &[u8]) -> String {
    crate::community::hex(b)
}

/// A new id: never the same twice, on this computer or another.
fn new_id(now_ms: u64) -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seed = format!(
        "{now_ms}/{nanos}/{n}/{}/{}",
        std::process::id(),
        crate::settings_sync::device_name()
    );
    format!("x-{}", &hex(&Sha256::digest(seed.as_bytes()))[..32])
}

// ── active drawing time (S17-T23) ───────────────────────────────────────────────────────

/// Time with nothing done that still counts (looking at a reference, thinking), seconds.
pub const IDLE_GRACE: f64 = 180.0;
/// The window unfocused or minimised: counting stops this long after (alt-tabbing to a
/// reference is fine).
pub const UNFOCUSED_GRACE: f64 = 60.0;
/// One press counts at most this long (a pen resting on the tablet).
pub const PRESS_MAX: f64 = 300.0;
/// The wall clock ahead of (or behind) the steady clock by more than this since the last look:
/// the computer slept, or the clock was changed. The time between isn't counted.
pub const GAP: f64 = 20.0;
/// Undo and redo in a row past this many aren't activity (an undo/redo loop changes nothing).
pub const UNDO_RUN: u32 = 4;
/// Strokes remembered to notice one repeated.
const RECENT_STROKES: usize = 8;

/// Active drawing time, for XP: anything done in the app is activity (strokes, erasing,
/// panning, zooming, picking colours and brushes, layers, undo…). Counting carries on for
/// [`IDLE_GRACE`] after the last of it, then pauses until the next; the pause beyond that
/// isn't counted. Times are the steady clock's seconds (`drawtime::clock`).
#[derive(Debug, Clone, Default)]
pub struct ActiveClock {
    /// the last activity
    last: Option<f64>,
    /// counting began again here (after a pause)
    resumed: f64,
    /// counted up to here
    counted_to: Option<f64>,
    /// the last look at the wall clock: (steady, wall) seconds
    wall_seen: Option<(f64, f64)>,
    /// a press under way: when it began, and its path's fingerprint so far
    press: Option<(f64, u64, (i32, i32))>,
    /// the window lost focus here
    unfocused: Option<f64>,
    /// undo and redo in a row
    undo_run: u32,
    /// the last strokes' fingerprints
    recent: std::collections::VecDeque<u64>,
    /// seconds counted not yet taken
    owed: f64,
}

impl ActiveClock {
    /// Until when the time counts (none: never yet).
    fn horizon(&self) -> Option<f64> {
        let mut h = self.last.map(|t| t + IDLE_GRACE);
        if let Some((at, ..)) = self.press {
            h = Some(h.map_or(at + PRESS_MAX, |h| h.max(at + PRESS_MAX)));
        }
        match (h, self.unfocused) {
            (Some(h), Some(u)) => Some(h.min(u + UNFOCUSED_GRACE)),
            (h, _) => h,
        }
    }

    /// Whether it's counting at `now`.
    pub fn running(&self, now: f64) -> bool {
        self.horizon().is_some_and(|h| now < h)
    }

    fn wake(&mut self, now: f64) {
        // (paused: counting starts again from here, never from before)
        if !self.running(now) {
            self.settle(now);
            self.resumed = now;
        }
    }

    /// Something done in the app (not undo or redo, not a canvas press).
    pub fn act(&mut self, now: f64) {
        self.wake(now);
        self.undo_run = 0;
        self.last = Some(self.last.map_or(now, |l| l.max(now)));
    }

    /// An undo or a redo: activity, unless it's one of many in a row.
    pub fn undo(&mut self, now: f64) {
        self.undo_run += 1;
        if self.undo_run <= UNDO_RUN {
            self.wake(now);
            self.last = Some(self.last.map_or(now, |l| l.max(now)));
        }
    }

    /// The pen down on the canvas at (x, y).
    pub fn down(&mut self, now: f64, x: f32, y: f32) {
        self.wake(now);
        self.press = Some((now, 0xcbf2_9ce4_8422_2325, (i32::MIN, i32::MIN)));
        self.moved(x, y);
    }

    /// The pen moved while down.
    pub fn moved(&mut self, x: f32, y: f32) {
        if let Some((_, fp, cell)) = &mut self.press {
            // (on a 4-pixel grid: the same stroke drawn again lands on the same cells)
            let c = ((x / 4.0).round() as i32, (y / 4.0).round() as i32);
            if c != *cell {
                *cell = c;
                for v in [c.0, c.1] {
                    for b in v.to_le_bytes() {
                        *fp = (*fp ^ b as u64).wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
        }
    }

    /// The pen lifted: the press counted (at most [`PRESS_MAX`]); a stroke that repeats a
    /// recent one exactly isn't activity past its own press.
    pub fn up(&mut self, now: f64) {
        let Some((at, fp, _)) = self.press else {
            return;
        };
        self.settle(now);
        self.press = None;
        let end = now.min(at + PRESS_MAX);
        if self.recent.contains(&fp) {
            // (the press itself counted while it lasted; no grace after it)
            self.last = Some(
                self.last
                    .map_or(end - IDLE_GRACE, |l| l.max(end - IDLE_GRACE)),
            );
            return;
        }
        self.recent.push_back(fp);
        if self.recent.len() > RECENT_STROKES {
            self.recent.pop_front();
        }
        self.undo_run = 0;
        self.last = Some(self.last.map_or(end, |l| l.max(end)));
    }

    /// The window gained or lost focus (minimised: lost).
    pub fn focus(&mut self, now: f64, on: bool) {
        self.settle(now);
        self.unfocused = if on { None } else { Some(now) };
    }

    /// The wall clock now (seconds), beside the steady clock's `now`: a jump between them
    /// since the last look (asleep, the clock changed) drops the time since then.
    pub fn wall(&mut self, now: f64, wall: f64) {
        if let Some((s0, w0)) = self.wall_seen.replace((now, wall))
            && ((wall - w0) - (now - s0)).abs() > GAP
        {
            self.counted_to = Some(now);
        }
    }

    /// Counts up to `now` into what's owed.
    fn settle(&mut self, now: f64) {
        let from = self.counted_to.unwrap_or(now).max(self.resumed);
        self.counted_to = Some(now.max(from));
        if let Some(h) = self.horizon() {
            let to = now.min(h);
            if to > from {
                self.owed += to - from;
            }
        }
    }

    /// The seconds counted since the last call (nothing needs to wake for it: time to a pause
    /// is counted at the next call).
    pub fn tick(&mut self, now: f64) -> f64 {
        self.settle(now);
        std::mem::take(&mut self.owed)
    }
}

// ── awards from anywhere in the app ─────────────────────────────────────────────────────

static EARNED: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// Something earned XP (taken into the ledger on the window's next pass). `once`: see
/// [`entry`].
pub fn earn(source: Source, amount: u32, what: &str, once: Option<&str>) {
    let day = crate::shell::engine::drawtime::key(crate::shell::engine::drawtime::today());
    let e = entry(
        source,
        amount,
        &day,
        what,
        crate::subscription::now_ms(),
        once,
    );
    if let Ok(mut q) = EARNED.lock() {
        q.push(e);
    }
}

/// Awards waiting to go in the ledger.
/// Something happened that daily challenges count ([`crate::challenges`]); taken on the
/// window's next pass.
pub fn note(ev: crate::challenges::Event) {
    if let Ok(mut q) = NOTES.lock() {
        q.push(ev);
    }
}

static NOTES: Mutex<Vec<crate::challenges::Event>> = Mutex::new(Vec::new());

/// Events waiting for the challenges.
pub fn take_notes() -> Vec<crate::challenges::Event> {
    NOTES
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

pub fn take_earned() -> Vec<Entry> {
    EARNED
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

/// A drill's XP by its average score (1 to 10): 12 to 30.
pub fn drill_xp(avg: f32) -> u32 {
    10 + (avg.clamp(1.0, 10.0) * 2.0).round() as u32
}

/// A practice task's XP.
pub const LESSON_XP: u32 = 10;

// ── the file ────────────────────────────────────────────────────────────────────────────

fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("xp.json")
}

pub fn load() -> Ledger {
    std::fs::read(file())
        .map(|b| Ledger::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

pub fn save(l: &Ledger) {
    let Ok(json) = serde_json::to_vec(l) else {
        return;
    };
    let path = file();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = crate::paths::write_atomic(&path, &json) {
        crate::applog::warn(format!("XP wasn't kept ({e})"));
    }
}

// ── the website ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Taken {
    pub id: String,
    pub amount: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DayXp {
    pub source: String,
    pub xp: u64,
}

/// The website's answer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub taken: Vec<Taken>,
    pub refused: Vec<Taken>,
    pub total: u64,
    pub level: u32,
    pub day: String,
    pub today: Vec<DayXp>,
    /// days with all three daily challenges done, on any computer (S17-T24)
    #[serde(rename = "challengeDays")]
    pub challenge_days: Vec<String>,
    /// the account's badges (S17-T25), the pinned ones and the name's icon
    pub badges: Vec<EarnedBadge>,
    pub pins: Vec<String>,
    pub icon: Option<String>,
    /// the title chosen and those unlocked (S17-T27)
    pub title: Option<String>,
    pub titles: Vec<String>,
    /// the border chosen and those unlocked (S17-T26)
    pub border: Option<String>,
    pub borders: Vec<String>,
}

/// A badge the account has, and when.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct EarnedBadge {
    pub id: String,
    pub at: u64,
}

/// Sends the badges to show by the name (S17-T25): `pins` (up to three) and the `icon`
/// ("": none). Runs off the window's thread.
pub fn send_shown(
    site: &str,
    token: &str,
    pins: &[String],
    icon: &str,
    title: &str,
) -> Result<(), String> {
    let body = serde_json::json!({ "pins": pins, "icon": icon, "title": title });
    let r = crate::community::agent(30)
        .post(&format!("{site}/api/app/badges"))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(&body);
    match r {
        Ok(r) if r.status().as_u16() == 200 => Ok(()),
        Ok(r) => Err(format!("krayumi.com said no ({})", r.status().as_u16())),
        Err(e) => Err(format!("couldn't reach krayumi.com: {e}")),
    }
}

/// Why XP didn't go up.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Unlinked,
    Other(String),
}

/// Sends waiting entries (up to 500; none: just asks) and gets the account's level and
/// `day`'s XP. Runs off the window's thread.
pub fn send(site: &str, token: &str, entries: &[Entry], day: &str) -> Result<Reply, Problem> {
    let agent = crate::community::agent(30);
    let auth = format!("Bearer {token}");
    let status = |s: u16| match s {
        401 => Problem::Unlinked,
        404 => Problem::Other("XP isn't open on krayumi.com yet".into()),
        s => Problem::Other(format!("krayumi.com said no ({s})")),
    };
    let mut r = if entries.is_empty() {
        agent
            .get(&format!("{site}/api/app/xp?day={day}"))
            .header("authorization", &auth)
            .call()
    } else {
        let body = serde_json::json!({ "entries": &entries[..entries.len().min(500)], "day": day });
        agent
            .post(&format!("{site}/api/app/xp"))
            .header("authorization", &auth)
            .send_json(&body)
    }
    .map_err(|e| match e {
        ureq::Error::StatusCode(s) => status(s),
        e => Problem::Other(format!("couldn't reach krayumi.com: {e}")),
    })?;
    if r.status().as_u16() != 200 {
        return Err(status(r.status().as_u16()));
    }
    r.body_mut()
        .read_json()
        .map_err(|e| Problem::Other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_797_595_200_000;

    #[test]
    fn levels_match_the_website() {
        assert_eq!(
            [1, 2, 3, 4].map(step_of),
            [100, 283, 520, 800],
            "quick at first"
        );
        assert_eq!((xp_for(1), xp_for(2), xp_for(3)), (0, 100, 383));
        // (the same numbers as xp.test.ts on the website)
        assert_eq!(xp_for(10), 11_106);
        assert_eq!(xp_for(50), 689_513);
        assert_eq!(level_of(99), 1);
        assert_eq!(level_of(100), 2);
        assert_eq!(level_of(xp_for(250)), 250);
        let v = level_view(150, 1);
        assert_eq!((v.level, v.into, v.step), (2, 50, 283));
        assert_eq!(level_view(150, 4).level, 4, "never below the best");
    }

    fn drill(l: &mut Ledger, n: u32) -> Added {
        l.add(entry(Source::Drill, n, "2026-12-18", "lines", NOW, None))
    }

    #[test]
    fn waiting_xp_counts_at_once_and_the_website_takes_it_once() {
        let mut l = Ledger::default();
        assert_eq!(drill(&mut l, 30), Added::Kept(30));
        assert_eq!(drill(&mut l, 30), Added::Kept(30));
        assert_eq!(l.total(), 60);
        // (the website took both; the account had 500 from another computer)
        let ids: Vec<Taken> = l
            .pending
            .iter()
            .map(|e| Taken {
                id: e.id.clone(),
                amount: e.amount as u64,
            })
            .collect();
        let r = Reply {
            taken: ids,
            total: 560,
            level: 3,
            day: "2026-12-18".into(),
            today: vec![
                DayXp {
                    source: "drill".into(),
                    xp: 60,
                },
                DayXp {
                    source: "time".into(),
                    xp: 90,
                },
            ],
            ..Default::default()
        };
        l.took(&r, 1);
        assert!(l.pending.is_empty());
        assert_eq!(l.total(), 560, "not doubled");
        assert_eq!(l.level().level, 3);
        assert_eq!(
            l.today("2026-12-18"),
            vec![(Source::Time, 90), (Source::Drill, 60)]
        );
        // (one more here, not sent yet: on top)
        drill(&mut l, 20);
        assert_eq!(l.total(), 580);
        assert_eq!(l.today("2026-12-18")[1], (Source::Drill, 80));
    }

    #[test]
    fn the_same_award_twice_counts_once_and_caps_hold() {
        let mut l = Ledger::default();
        let once = entry(
            Source::Lesson,
            LESSON_XP,
            "2026-12-18",
            "Layers 1",
            NOW,
            Some("layers/1"),
        );
        assert_eq!(once.id, "practice:layers/1");
        assert_eq!(l.add(once.clone()), Added::Kept(10));
        assert_eq!(l.add(once), Added::Nothing);
        // (one entry: at most 40 for a drill)
        assert_eq!(drill(&mut l, 999), Added::Kept(40));
        for _ in 0..20 {
            drill(&mut l, 40);
        }
        assert_eq!(l.used("2026-12-18", Source::Drill), 600, "a day's cap");
        assert_eq!(drill(&mut l, 40), Added::Nothing);
        // (an odd key still makes an id the website takes)
        let odd = entry(Source::Lesson, 5, "2026-12-18", "", NOW, Some("é#ø 💥"));
        assert!(valid_id(&odd.id), "{}", odd.id);
    }

    #[test]
    fn drawing_minutes_become_xp_capped_at_four_hours() {
        let mut l = Ledger::default();
        l.active("2026-12-18", 7.0 * 60.0 + 30.0, NOW);
        assert_eq!(l.time_minutes, 7);
        assert_eq!(l.total(), 7, "shown before it's an entry");
        assert!(l.pending.is_empty());
        l.active("2026-12-18", 4.0 * 60.0 + 30.0, NOW);
        assert_eq!(l.pending.len(), 1, "ten minutes: an entry");
        assert_eq!(l.pending[0].amount, 12);
        // (a whole day: four hours of XP, an hour an entry at most)
        l.active("2026-12-18", 10.0 * 3600.0, NOW);
        l.flush_time(NOW);
        assert_eq!(l.used("2026-12-18", Source::Time), TIME_A_DAY);
        assert!(l.pending.iter().all(|e| e.amount <= 60));
        // (the next day starts from nothing; the last one's leftovers went in)
        l.active("2026-12-19", 120.0, NOW + 86_400_000);
        assert_eq!(l.time_minutes, 2);
        assert_eq!(l.today("2026-12-19"), vec![(Source::Time, 2)]);
    }

    /// Ticks every 5 s from `from` to `to`, the seconds counted.
    fn run(c: &mut ActiveClock, from: f64, to: f64) -> f64 {
        let mut t = from;
        let mut sum = 0.0;
        while t <= to {
            sum += c.tick(t);
            t += 5.0;
        }
        sum
    }

    #[test]
    fn an_hour_of_drawing_with_pauses_counts_whole() {
        let mut c = ActiveClock::default();
        let mut sum = 0.0;
        // a stroke every 40 s for an hour, each a little different, and a 2½-minute look
        // at a reference in the middle
        let mut t = 0.0;
        let mut i = 0;
        while t < 3600.0 {
            c.down(t, i as f32 * 9.0, 0.0);
            c.moved(i as f32 * 9.0 + 40.0, 30.0);
            sum += c.tick(t + 2.0);
            c.up(t + 2.0);
            // (the app ticks every few seconds while it counts)
            let next = t + if i == 40 { 150.0 } else { 40.0 };
            sum += run(&mut c, t + 5.0, next - 1.0);
            t = next;
            i += 1;
        }
        sum += c.tick(t);
        assert!((sum - t).abs() < 1.0, "{sum} of {t}");
    }

    #[test]
    fn left_alone_it_stops_within_three_minutes_and_starts_again_at_once() {
        let mut c = ActiveClock::default();
        c.act(0.0);
        let sum = run(&mut c, 0.0, 1200.0);
        assert!((sum - IDLE_GRACE).abs() < 0.01, "{sum}");
        assert!(!c.running(1200.0));
        // (no ticks while paused; the next action counts from itself, not from the pause)
        c.act(2000.0);
        assert!(c.running(2000.0));
        let sum = c.tick(2003.0);
        assert!((sum - 3.0).abs() < 0.01, "{sum}");
    }

    #[test]
    fn unfocused_it_stops_after_a_minute() {
        let mut c = ActiveClock::default();
        c.act(0.0);
        c.tick(10.0);
        c.focus(10.0, false);
        let sum = run(&mut c, 15.0, 300.0);
        assert!((sum - UNFOCUSED_GRACE).abs() < 0.01, "{sum}");
        c.focus(300.0, true);
        assert!(!c.running(300.0), "coming back isn't activity");
    }

    #[test]
    fn sleep_and_clock_jumps_add_nothing() {
        let mut c = ActiveClock::default();
        c.wall(0.0, 1_000_000.0);
        c.act(0.0);
        assert!((c.tick(5.0) - 5.0).abs() < 0.01);
        // (asleep an hour: the steady clock moved 10 s, the wall clock an hour)
        c.wall(15.0, 1_003_610.0);
        assert_eq!(c.tick(15.0), 0.0);
        // (the clock put back a day)
        c.act(20.0);
        c.wall(30.0, 1_003_620.0 - 86_400.0);
        assert_eq!(c.tick(30.0), 0.0);
        // (then counting goes on as usual)
        c.wall(40.0, 1_003_630.0 - 86_400.0);
        assert!((c.tick(40.0) - 10.0).abs() < 0.01);
    }

    #[test]
    fn idle_time_is_counted_without_waking() {
        let mut c = ActiveClock::default();
        c.act(0.0);
        // (no call for twenty minutes: the three minutes' grace, no more)
        assert!((c.tick(1200.0) - IDLE_GRACE).abs() < 0.01);
    }

    #[test]
    fn a_resting_pen_counts_five_minutes_at_most() {
        let mut c = ActiveClock::default();
        c.down(0.0, 10.0, 10.0);
        let sum = run(&mut c, 0.0, 1000.0);
        assert!((sum - PRESS_MAX).abs() < 0.01, "{sum}");
    }

    #[test]
    fn repeated_strokes_and_undo_loops_arent_activity() {
        let mut c = ActiveClock::default();
        let stroke = |c: &mut ActiveClock, t: f64| {
            c.down(t, 0.0, 0.0);
            c.moved(100.0, 50.0);
            c.up(t + 1.0);
        };
        stroke(&mut c, 0.0);
        assert!(c.running(100.0), "a new stroke: three minutes' grace");
        let mut c = ActiveClock::default();
        stroke(&mut c, 0.0);
        stroke(&mut c, 400.0);
        assert!(!c.running(450.0), "the same stroke again: no grace");
        // undo, redo, undo, redo… past a few, nothing
        let mut c = ActiveClock::default();
        for k in 0..20 {
            c.undo(k as f64 * 60.0);
        }
        assert!(!c.running(20.0 * 60.0 + 10.0), "a loop of undos");
        c.act(1300.0);
        c.undo(1310.0);
        assert!(c.running(1310.0 + 170.0), "an undo after real work counts");
    }

    #[test]
    fn a_level_up_is_celebrated_once_and_levels_never_drop() {
        let mut l = Ledger::default();
        assert_eq!(l.level_up(), None, "the first look");
        drill(&mut l, 40);
        drill(&mut l, 40);
        assert_eq!(l.level_up(), None);
        drill(&mut l, 40);
        assert_eq!(l.level_up(), Some(2));
        assert_eq!(l.level_up(), None);
        // (the website's total came back lower: the level stays)
        l.took(
            &Reply {
                taken: l
                    .pending
                    .iter()
                    .map(|e| Taken {
                        id: e.id.clone(),
                        amount: 0,
                    })
                    .collect(),
                total: 50,
                level: 2,
                ..Default::default()
            },
            1,
        );
        assert_eq!(l.level().level, 2);
    }

    #[test]
    fn a_tampered_file_is_cleaned() {
        let mut l = Ledger::default();
        drill(&mut l, 30);
        let mut json: serde_json::Value = serde_json::to_value(&l).unwrap();
        json["pending"][0]["amount"] = 99999.into();
        json["pending"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "id": "bad id!", "source": "drill", "amount": 5, "at": NOW, "day": "2026-12-18" }));
        let back = Ledger::parse(&json.to_string());
        assert!(back.pending.is_empty());
        assert_eq!(Ledger::parse("not json"), Ledger::default());
    }
}
