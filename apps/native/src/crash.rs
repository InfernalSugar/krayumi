//! Crash handling (S18-T30): when the app panics, a crash report is written to the state
//! folder (`crashes/crash-<time>.txt`: what went wrong and where, the last things done in
//! the app, and the backtrace). The next start shows "Krayumi closed unexpectedly"
//! (`shell::crash_ui`), offering the work the recovery copies kept and, only if asked, a
//! bug report with the crash in it.
//!
//! A lost graphics device (the driver reset, the card went away) isn't a crash: the window
//! closes, the app opens it again and reopens the project from its last recovery copy
//! (`main`'s loop, [`is_device_lost`]).
//!
//! What the report holds: the app's version and system, the panic's message and place, the
//! names of the last things done ([`note`], the same keys practice checks: "key:save",
//! "file:Open…"), and the backtrace. Never a project, a file path or a name.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many of the last things done a report lists.
pub const KEPT_LINES: usize = 60;
/// How many reports are kept (the oldest go).
pub const KEPT_REPORTS: usize = 10;
/// The first line of the reason in a report.
const WHAT: &str = "What: ";

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// When this run started (for the lines' times).
fn since_start() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// Something done, for the next report (the last [`KEPT_LINES`] are kept).
pub fn note(line: impl AsRef<str>) {
    let t = since_start();
    // (never wait: a panic while the list is held mustn't stop the next one)
    if let Ok(mut l) = LINES.try_lock() {
        l.push_back(format!("{t:>9.1} s  {}", line.as_ref()));
        while l.len() > KEPT_LINES {
            l.pop_front();
        }
    }
}

/// The last things done, oldest first.
pub fn lines() -> Vec<String> {
    LINES
        .try_lock()
        .map(|l| l.iter().cloned().collect())
        .unwrap_or_default()
}

/// The folder the reports are kept in.
pub fn dir() -> PathBuf {
    crate::paths::state_dir().join("crashes")
}

/// The file naming the report not yet shown.
fn pending_file() -> PathBuf {
    dir().join("pending")
}

thread_local! {
    /// a panic on this thread is caught and said in words ([`caught`]): no report
    static CATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f`, a panic in it caught (the work of a file someone else made: a broken PDF, a
/// strange GIF) and given back as `Err(what)`: the app goes on and no crash report is
/// written for it.
pub fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    let was = CATCHING.with(|c| c.replace(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    CATCHING.with(|c| c.set(was));
    r.map_err(|p| {
        p.downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "it couldn’t be read".into())
    })
}

/// Writes a report when the app panics (then lets the usual message print).
pub fn install() {
    since_start();
    note(format!("started: Krayumi {}", env!("CARGO_PKG_VERSION")));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // (a panic [`caught`] where it happens: said in words there)
        if CATCHING.with(|c| c.get()) {
            return;
        }
        // (one report a run: a panic while writing it, or a second thread's, is left out)
        static WRITING: AtomicBool = AtomicBool::new(false);
        if !WRITING.swap(true, Ordering::AcqRel) {
            let what = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic with no message".into());
            let at = info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()))
                .unwrap_or_default();
            let thread = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            crate::applog::error(format!("crashed: {what} ({at}, thread {thread})"));
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let text = report_text(&what, &at, &thread, &lines(), &bt, now_secs());
            match write(&text) {
                Ok(p) => eprintln!("krayumi: a crash report was written to {}", p.display()),
                Err(e) => eprintln!("krayumi: the crash report couldn't be written ({e})"),
            }
        }
        before(info);
    }));
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A report's text.
pub fn report_text(
    what: &str,
    at: &str,
    thread: &str,
    lines: &[String],
    backtrace: &str,
    when: u64,
) -> String {
    let mut t = String::new();
    t.push_str(&format!(
        "Krayumi {} closed unexpectedly\n",
        env!("CARGO_PKG_VERSION")
    ));
    t.push_str(&format!("When: {when} (seconds since 1970, UTC)\n"));
    t.push_str(&format!(
        "System: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    t.push_str(&format!("Thread: {thread}\n"));
    t.push_str(&format!("Where: {at}\n"));
    // (the reason on one line: the window shows it)
    t.push_str(WHAT);
    t.push_str(&what.replace('\n', " "));
    t.push_str("\n\nThe last things done:\n");
    if lines.is_empty() {
        t.push_str("  (none)\n");
    }
    for l in lines {
        t.push_str(l);
        t.push('\n');
    }
    t.push_str("\nBacktrace:\n");
    t.push_str(backtrace);
    t.push('\n');
    t
}

/// Writes a report and marks it to be shown at the next start; the oldest beyond
/// [`KEPT_REPORTS`] go.
pub fn write(text: &str) -> std::io::Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(&d)?;
    let mut path = d.join(format!("crash-{}.txt", now_secs()));
    let mut n = 1;
    while path.exists() {
        path = d.join(format!("crash-{}-{n}.txt", now_secs()));
        n += 1;
    }
    std::fs::write(&path, text)?;
    std::fs::write(
        pending_file(),
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .as_bytes(),
    )?;
    let mut all = reports();
    while all.len() > KEPT_REPORTS {
        if let Some(old) = all.pop() {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(path)
}

/// Every report kept, newest first.
pub fn reports() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return Vec::new();
    };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt"))
        })
        .map(|p| {
            let t = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (t, p)
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    v.into_iter().map(|(_, p)| p).collect()
}

/// A report, read back.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Crash {
    pub path: PathBuf,
    /// the reason, on one line
    pub what: String,
    /// the whole report
    pub text: String,
}

/// Reads the report at `path`.
pub fn read(path: &std::path::Path) -> Option<Crash> {
    let text = std::fs::read_to_string(path).ok()?;
    let what = text
        .lines()
        .find_map(|l| l.strip_prefix(WHAT))
        .unwrap_or("")
        .to_string();
    Some(Crash {
        path: path.to_path_buf(),
        what,
        text,
    })
}

/// The report of a crash not yet shown (the last run's), if any.
pub fn pending() -> Option<Crash> {
    let name = std::fs::read_to_string(pending_file()).ok()?;
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return None;
    }
    read(&dir().join(name))
}

/// The pending report has been shown: the next start says nothing.
pub fn seen() {
    let _ = std::fs::remove_file(pending_file());
}

/// Whether an error is the graphics device lost (the driver reset, or the card went away).
pub fn is_device_lost(e: &(dyn std::error::Error + 'static)) -> bool {
    if let Some(g) = e.downcast_ref::<krayumi_gpu::Error>() {
        return g.device_lost();
    }
    if let Some(w) = e.downcast_ref::<krayumi_window::Error>() {
        return w.device_lost();
    }
    false
}

/// Whether the app should open its window again after losing the device: at most
/// [`RESTARTS`] times in [`RESTART_WINDOW`] (a card that keeps failing ends it).
pub fn may_restart(lost_at: &mut Vec<std::time::Instant>, now: std::time::Instant) -> bool {
    lost_at.retain(|t| now.duration_since(*t) < RESTART_WINDOW);
    lost_at.push(now);
    lost_at.len() <= RESTARTS
}

/// How often a lost device is recovered from in [`RESTART_WINDOW`].
pub const RESTARTS: usize = 3;
pub const RESTART_WINDOW: std::time::Duration = std::time::Duration::from_secs(120);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_what_where_and_what_was_done_and_is_read_back() {
        let d = std::env::temp_dir().join(format!("krayumi-crash-{}", std::process::id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.clone()));
        let text = report_text(
            "index out of bounds:\nthe len is 3",
            "src/shell/ring.rs:845",
            "main",
            &["      1.0 s  key:save".into()],
            "   0: krayumi::main",
            1_700_000_000,
        );
        assert!(text.contains("Where: src/shell/ring.rs:845"));
        assert!(text.contains("key:save"));
        assert!(text.contains("Backtrace:"));
        assert!(pending().is_none());
        let p = write(&text).unwrap();
        let c = pending().expect("shown at the next start");
        assert_eq!(c.path, p);
        assert_eq!(c.what, "index out of bounds: the len is 3", "on one line");
        seen();
        assert!(pending().is_none(), "once only");
        assert_eq!(
            reports(),
            std::slice::from_ref(&p),
            "the report itself is kept"
        );
        for _ in 0..KEPT_REPORTS + 3 {
            write("x").unwrap();
        }
        assert_eq!(reports().len(), KEPT_REPORTS, "the oldest go");
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn notes_keep_only_the_last_ones() {
        for i in 0..KEPT_LINES + 20 {
            note(format!("act:{i}"));
        }
        let l = lines();
        assert_eq!(l.len(), KEPT_LINES);
        assert!(
            l.last()
                .unwrap()
                .ends_with(&format!("act:{}", KEPT_LINES + 19))
        );
    }

    #[test]
    fn a_lost_device_is_told_apart_and_restarts_are_limited() {
        let lost = krayumi_gpu::Error::simulated_device_lost();
        assert!(is_device_lost(&lost));
        let other = krayumi_gpu::Error::simulated_out_of_memory();
        assert!(!is_device_lost(&other));
        let boxed: Box<dyn std::error::Error> = Box::new(krayumi_window::Error::Gpu(lost));
        assert!(is_device_lost(boxed.as_ref()));
        let now = std::time::Instant::now();
        let mut at = Vec::new();
        for _ in 0..RESTARTS {
            assert!(may_restart(&mut at, now));
        }
        assert!(!may_restart(&mut at, now), "a card that keeps failing");
        assert!(
            may_restart(&mut at, now + RESTART_WINDOW * 2),
            "later on, again"
        );
    }
}

#[cfg(test)]
mod caught_tests {
    /// A panic in a file's reading comes back in words, and the app goes on.
    #[test]
    fn a_caught_panic_is_said_in_words() {
        assert_eq!(super::caught(|| 3), Ok(3));
        let r: Result<(), String> = super::caught(|| panic!("a strange page"));
        assert_eq!(r, Err("a strange page".to_string()));
    }
}
