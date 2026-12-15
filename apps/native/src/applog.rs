//! The app's log (#971): a small file each run, always on, that a bug report can carry
//! (only if the person turns it on in the report's window, seeing what goes).
//!
//! - **Where:** the state folder's `logs/` (`krayumi-<date>-<time>.log`, one a run). The
//!   last [`KEPT_RUNS`] runs are kept; a run's file stops at [`MAX_BYTES`] (a line says so).
//! - **What:** warnings, errors and notable events: the start (version, system), the GPU,
//!   a lost device, slow frames, saves and opens that failed, things not kept, a crash.
//!   Each line has the time since the start and how serious it is.
//! - **Never:** the drawing, a file's contents, or anything personal: the home folder is
//!   written as `~` ([`scrub`]); callers log what happened, not whose it is.
//! - Writing never stops the app: a log that can't be written is left off, quietly.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How many runs' logs are kept (the oldest go).
pub const KEPT_RUNS: usize = 6;
/// The most a run's log takes; past it, nothing more is written.
pub const MAX_BYTES: u64 = 2 << 20;
/// The most of the logs a bug report carries (the newest; the website's `MAX_LOG`).
pub const REPORT_CHARS: usize = 12_000;

/// How serious a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    fn word(self) -> &'static str {
        match self {
            Level::Info => "info ",
            Level::Warn => "WARN ",
            Level::Error => "ERROR",
        }
    }
}

struct Log {
    file: std::fs::File,
    path: PathBuf,
    written: u64,
    full: bool,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// The folder the logs are kept in.
pub fn dir() -> PathBuf {
    crate::paths::state_dir().join("logs")
}

/// When this run started (for the lines' times).
fn since_start() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// This run's log begun (the oldest past [`KEPT_RUNS`] let go), its first line the app's
/// version and the system. Quiet if it can't be.
pub fn start() {
    since_start();
    let dir = dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let name = format!("krayumi-{}.log", stamp());
    let path = dir.join(&name);
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    if let Ok(mut l) = LOG.lock() {
        *l = Some(Log {
            file,
            path,
            written: 0,
            full: false,
        });
    }
    prune(&dir, KEPT_RUNS);
    info(format!(
        "Krayumi {} started on {} ({})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    ));
}

/// A line of the log.
pub fn line(level: Level, what: impl AsRef<str>) {
    let t = since_start();
    let text = scrub(what.as_ref());
    // (never wait: a line from a panic while the log is held is left out)
    let Ok(mut g) = LOG.try_lock() else {
        return;
    };
    let Some(l) = g.as_mut() else {
        return;
    };
    if l.full {
        return;
    }
    let mut out = format!(
        "{t:>9.1} s  {}  {}\n",
        level.word(),
        text.replace('\n', " / ")
    );
    if l.written + out.len() as u64 > MAX_BYTES {
        out = format!(
            "{t:>9.1} s  {}  the log is full: nothing more is written this run\n",
            Level::Warn.word()
        );
        l.full = true;
    }
    if l.file.write_all(out.as_bytes()).is_ok() {
        l.written += out.len() as u64;
    }
}

pub fn info(what: impl AsRef<str>) {
    line(Level::Info, what);
}

pub fn warn(what: impl AsRef<str>) {
    line(Level::Warn, what);
}

pub fn error(what: impl AsRef<str>) {
    line(Level::Error, what);
}

/// This run's log file (None: there's none).
pub fn current() -> Option<PathBuf> {
    LOG.lock().ok()?.as_ref().map(|l| l.path.clone())
}

/// The logs kept, oldest first.
pub fn runs() -> Vec<PathBuf> {
    runs_in(&dir())
}

fn runs_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("krayumi-") && n.ends_with(".log"))
                })
                .collect()
        })
        .unwrap_or_default();
    // (the names sort as the times they started)
    v.sort();
    v
}

/// Logs past the newest `keep` let go.
fn prune(dir: &Path, keep: usize) {
    let runs = runs_in(dir);
    let n = runs.len().saturating_sub(keep);
    for p in &runs[..n] {
        let _ = std::fs::remove_file(p);
    }
}

/// What a bug report carries: this run's log and the one before it (a freeze or a crash
/// usually ended that one), the newest [`REPORT_CHARS`] of them. Empty: no logs.
pub fn for_report() -> String {
    let runs = runs();
    let cur = current();
    let mut parts: Vec<(String, String)> = Vec::new();
    // (the run before this one, then this one)
    let before = runs
        .iter()
        .rev()
        .find(|p| Some(*p) != cur.as_ref())
        .cloned();
    for (label, p) in [("The run before", before), ("This run", cur)] {
        if let Some(text) = p.and_then(|p| std::fs::read_to_string(p).ok())
            && !text.trim().is_empty()
        {
            parts.push((label.to_string(), text));
        }
    }
    let worst = worst_strokes();
    if worst.is_empty() {
        return newest(&parts, REPORT_CHARS);
    }
    // (the run's worst strokes first: kept whatever else is cut)
    let head = format!("== The slowest strokes this run ==\n{}", worst.join("\n"));
    let room = REPORT_CHARS.saturating_sub(head.chars().count() + 1);
    let rest = newest(&parts, room);
    if rest.is_empty() {
        head
    } else {
        format!("{head}\n{rest}")
    }
}

/// The parts (a heading and its text), the newest `most` characters of them: the oldest
/// lines go first, whole lines at a time.
fn newest(parts: &[(String, String)], most: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut room = most;
    for (head, text) in parts.iter().rev() {
        let mut lines: Vec<&str> = Vec::new();
        for l in text.lines().rev() {
            let n = l.chars().count() + 1;
            if n > room {
                room = 0;
                break;
            }
            room -= n;
            lines.push(l);
        }
        if lines.is_empty() {
            break;
        }
        lines.reverse();
        let head = format!("== {head} ==");
        room = room.saturating_sub(head.len() + 1);
        out.push(format!("{head}\n{}", lines.join("\n")));
        if room == 0 {
            break;
        }
    }
    out.reverse();
    out.join("\n")
}

/// `text` as the log keeps it: the home folder written `~`, so a path says nothing of whose
/// it is.
pub fn scrub(text: &str) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| h.to_string_lossy().into_owned())
        .filter(|h| h.len() > 1);
    match home {
        Some(h) => text.replace(&h, "~"),
        None => text.to_string(),
    }
}

/// Now as `YYYYMMDD-HHMMSS` (UTC): the run's file name, sorting as runs started.
fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days as i64);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Days since 1970-01-01 as a date (year, month, day).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Where a frame's time went, ms (the shell measures it as it makes the frame).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameParts {
    /// from when it was meant to start to handing it over
    pub work_ms: f64,
    /// of that: waking late, the interface's pass (layout and text), the GPU (a buffer to
    /// draw in, drawing), the brush working out dabs, handing the dabs to the GPU
    pub wake_ms: f64,
    pub pass_ms: f64,
    pub gpu_ms: f64,
    pub brush_ms: f64,
    pub flush_ms: f64,
    /// from the oldest pen sample it shows arriving to its being handed over (None: it
    /// shows none)
    pub latency_ms: Option<f64>,
    /// input events since the frame before
    pub events: u32,
}

impl FrameParts {
    /// The parts in words, the biggest first ("brush 12 ms, GPU 8 ms, …").
    fn said(&self) -> String {
        let rest = (self.work_ms
            - self.wake_ms
            - self.pass_ms
            - self.gpu_ms
            - self.brush_ms
            - self.flush_ms)
            .max(0.0);
        let mut parts = [
            ("brush", self.brush_ms),
            ("dabs to the GPU", self.flush_ms),
            ("interface", self.pass_ms),
            ("GPU", self.gpu_ms),
            ("waking", self.wake_ms),
            ("the rest", rest),
        ];
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        parts
            .iter()
            .filter(|p| p.1 >= 0.5)
            .map(|(n, ms)| format!("{n} {ms:.0} ms"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Slow frames, said once in a while (not one line a frame): how many there were and the
/// slowest, with where its time went, since the last line.
#[derive(Debug, Default)]
pub struct SlowFrames {
    count: u32,
    worst: Option<FrameParts>,
    said_at: Option<std::time::Instant>,
}

impl SlowFrames {
    /// How often a line is written, at most.
    const EVERY: std::time::Duration = std::time::Duration::from_secs(5);

    /// A frame (where a refresh is `refresh_ms`): slow past twice that.
    pub fn frame(&mut self, p: &FrameParts, refresh_ms: f64) {
        if refresh_ms <= 0.0 || p.work_ms <= 2.0 * refresh_ms {
            return;
        }
        self.count += 1;
        if self.worst.is_none_or(|w| p.work_ms > w.work_ms) {
            self.worst = Some(*p);
        }
        let now = std::time::Instant::now();
        if self.said_at.is_none_or(|t| now - t >= Self::EVERY)
            && let Some(w) = self.worst.take()
        {
            warn(format!(
                "slow frames: {} over {:.0} ms, the slowest {:.0} ms ({})",
                self.count,
                2.0 * refresh_ms,
                w.work_ms,
                w.said()
            ));
            self.count = 0;
            self.said_at = Some(now);
        }
    }
}

/// A stroke's lag, counted frame by frame while it's drawn and said in one line as it ends
/// (#965): how long the pen's samples took to show (median, 95th percentile, worst), the
/// frames and the slowest, the most samples waiting for one frame, and the time the brush
/// took against the GPU's. Nothing's counted between strokes.
#[derive(Debug, Default)]
pub struct StrokeLag {
    latencies: Vec<f32>,
    frames: u32,
    slowest: Option<FrameParts>,
    most_waiting: u32,
    brush_ms: f64,
    flush_ms: f64,
    gpu_ms: f64,
}

/// The worst strokes this run (by their 95th percentile), for a bug report.
static WORST: Mutex<Vec<(f32, String)>> = Mutex::new(Vec::new());
/// How many of them are kept.
const WORST_KEPT: usize = 3;

impl StrokeLag {
    /// A frame made while a stroke's drawn.
    pub fn frame(&mut self, p: &FrameParts) {
        self.frames += 1;
        if let Some(l) = p.latency_ms {
            self.latencies.push(l as f32);
        }
        if self.slowest.is_none_or(|w| p.work_ms > w.work_ms) {
            self.slowest = Some(*p);
        }
        self.most_waiting = self.most_waiting.max(p.events);
        self.brush_ms += p.brush_ms;
        self.flush_ms += p.flush_ms;
        self.gpu_ms += p.gpu_ms;
    }

    /// The stroke over (with brush `brush` at `size` px, painted by `by`: "the GPU", "the
    /// CPU (why)", #960): its line, written to the log and kept among the run's worst if
    /// it's one; counting starts again. None: no frames.
    pub fn end(&mut self, brush: &str, size: f32, by: &str) -> Option<String> {
        let me = std::mem::take(self);
        let slowest = me.slowest?;
        let mut l = me.latencies;
        l.sort_by(f32::total_cmp);
        let at = |q: f32| -> f32 {
            if l.is_empty() {
                return 0.0;
            }
            l[((l.len() - 1) as f32 * q).round() as usize]
        };
        let (median, p95, worst) = (at(0.5), at(0.95), at(1.0));
        let line = format!(
            "stroke: {brush} at {size:.0} px; pen to frame {median:.0}/{p95:.0}/{worst:.0} ms \
             (median/95%/worst); {} frames, the slowest {:.0} ms ({}); at most {} samples a \
             frame; brush {:.0} ms, dabs to the GPU {:.0} ms, GPU {:.0} ms{}",
            me.frames,
            slowest.work_ms,
            slowest.said(),
            me.most_waiting,
            me.brush_ms,
            me.flush_ms,
            me.gpu_ms,
            if by.is_empty() {
                String::new()
            } else {
                format!("; painted by {by}")
            },
        );
        info(&line);
        if let Ok(mut w) = WORST.try_lock() {
            w.push((p95, line.clone()));
            w.sort_by(|a, b| b.0.total_cmp(&a.0));
            w.truncate(WORST_KEPT);
        }
        Some(line)
    }
}

/// The run's worst strokes so far (the slowest to show first), as lines.
pub fn worst_strokes() -> Vec<String> {
    WORST
        .try_lock()
        .map(|w| w.iter().map(|(_, l)| l.clone()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_carries_the_newest_lines_whole() {
        let parts = vec![
            ("The run before".to_string(), "a1\na2\na3".to_string()),
            ("This run".to_string(), "b1\nb2".to_string()),
        ];
        let all = newest(&parts, 1000);
        assert_eq!(
            all,
            "== The run before ==\na1\na2\na3\n== This run ==\nb1\nb2"
        );
        // (little room: the newest lines of this run, whole)
        let some = newest(&parts, 6);
        assert!(some.ends_with("b1\nb2"), "{some}");
        assert!(!some.contains("a1"), "{some}");
    }

    #[test]
    fn the_home_folder_isnt_written() {
        let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) else {
            return;
        };
        let h = h.to_string_lossy().into_owned();
        if h.len() <= 1 {
            return;
        }
        let s = scrub(&format!("couldn't read {h}/Pictures/x.kra"));
        assert_eq!(s, "couldn't read ~/Pictures/x.kra");
    }

    #[test]
    fn dates_are_counted_right() {
        assert_eq!(civil(0), (1970, 1, 1));
        // 2026-12-15
        assert_eq!(civil(20_802), (2026, 12, 15));
        // a leap day
        assert_eq!(civil(19_782), (2024, 2, 29));
    }

    #[test]
    fn only_the_last_runs_are_kept() {
        let dir = std::env::temp_dir().join(format!("krayumi-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..9 {
            std::fs::write(dir.join(format!("krayumi-20261215-0000{i:02}.log")), "x").unwrap();
        }
        std::fs::write(dir.join("other.txt"), "kept").unwrap();
        prune(&dir, 3);
        let left = runs_in(&dir);
        assert_eq!(left.len(), 3);
        assert!(left[0].ends_with("krayumi-20261215-000006.log"));
        assert!(dir.join("other.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_frames_are_said_now_and_then() {
        let f = |ms: f64| FrameParts {
            work_ms: ms,
            brush_ms: ms / 2.0,
            ..Default::default()
        };
        let mut s = SlowFrames::default();
        s.frame(&f(10.0), 16.7);
        assert_eq!(s.count, 0, "not slow");
        s.frame(&f(50.0), 16.7);
        // (said at once: the count starts again)
        assert_eq!(s.count, 0);
        s.frame(&f(60.0), 16.7);
        s.frame(&f(70.0), 16.7);
        assert_eq!(s.count, 2, "held till the next line");
        assert_eq!(s.worst.map(|w| w.work_ms), Some(70.0));
    }

    #[test]
    fn a_frames_time_is_said_biggest_first() {
        let p = FrameParts {
            work_ms: 40.0,
            brush_ms: 20.0,
            gpu_ms: 8.0,
            pass_ms: 2.0,
            ..Default::default()
        };
        assert_eq!(
            p.said(),
            "brush 20 ms, the rest 10 ms, GPU 8 ms, interface 2 ms"
        );
    }

    #[test]
    fn a_strokes_lag_is_one_line() {
        let mut s = StrokeLag::default();
        assert_eq!(s.end("pencil", 10.0, "the GPU"), None, "no frames, no line");
        for i in 0..100 {
            s.frame(&FrameParts {
                work_ms: 5.0 + (i % 10) as f64,
                brush_ms: 1.0,
                gpu_ms: 2.0,
                latency_ms: Some(10.0 + i as f64),
                events: 4 + (i % 3),
                ..Default::default()
            });
        }
        let line = s
            .end(
                "deevad-2b-pencil",
                24.4,
                "the CPU (a clone stroke in a soft selection)",
            )
            .unwrap();
        assert!(
            line.ends_with("; painted by the CPU (a clone stroke in a soft selection)"),
            "{line}"
        );
        assert!(
            line.starts_with("stroke: deevad-2b-pencil at 24 px;"),
            "{line}"
        );
        assert!(line.contains("pen to frame 60/104/109 ms"), "{line}");
        assert!(line.contains("100 frames, the slowest 14 ms"), "{line}");
        assert!(line.contains("at most 6 samples a frame"), "{line}");
        assert!(
            line.contains("brush 100 ms, dabs to the GPU 0 ms, GPU 200 ms"),
            "{line}"
        );
        assert_eq!(s.frames, 0, "counting starts again");
    }

    /// Counting a stroke costs next to nothing (it runs every frame while drawing).
    #[test]
    fn counting_a_stroke_is_cheap() {
        let mut s = StrokeLag::default();
        let p = FrameParts {
            work_ms: 8.0,
            latency_ms: Some(12.0),
            events: 4,
            ..Default::default()
        };
        let t = std::time::Instant::now();
        for _ in 0..10_000 {
            s.frame(&p);
        }
        let took = t.elapsed();
        assert!(
            took < std::time::Duration::from_millis(20),
            "10,000 frames counted in {took:?}"
        );
    }
}
