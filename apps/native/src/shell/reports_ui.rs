//! Monthly progress reports in the app (S17-T14):
//!
//! - **What's sent** ([`note_check`], [`tick`]): each time Check my drawing looks at a
//!   drawing, which checks found something and how much it mattered (never the drawing), to
//!   the account while it's linked, for the report. Drawing time and drills are already in the
//!   XP ledger.
//! - **The report** ([`block`]): Drills and lessons › Progress › Monthly report: this month
//!   (or the one before) from krayumi.com, for subscribers: drawing time, drills against last
//!   month, what Check my drawing finds more or less often, and three drills to focus on (each
//!   with its Start button).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_ui::ui::{Frame, Kind, Rect};
use serde::{Deserialize, Serialize};

use crate::shell::drills_ui::{para, row};
use crate::shell::kit;
use crate::state::{Action, State};

pub const FETCH: &str = "Report: month ";

/// One check's run, as sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub at: u64,
    /// each check that found something: the most it mattered (0–1)
    pub fixes: BTreeMap<String, f32>,
}

static PENDING: Mutex<Vec<Run>> = Mutex::new(Vec::new());

/// Check my drawing looked at a drawing (its report): kept to send.
pub fn note_check(r: &critique::Report) {
    let mut fixes: BTreeMap<String, f32> = BTreeMap::new();
    for f in &r.fixes {
        let w = fixes.entry(f.check.to_string()).or_default();
        *w = w.max(f.weight.clamp(0.0, 1.0));
    }
    let at = crate::subscription::now_ms();
    let id = format!("c-{at}-{:08x}", rand_bits(at));
    if let Ok(mut q) = PENDING.lock() {
        q.push(Run { id, at, fixes });
        let n = q.len();
        if n > 500 {
            q.drain(..n - 500);
        }
    }
}

fn rand_bits(seed: u64) -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    (seed as u32) ^ nanos ^ std::process::id().rotate_left(13)
}

/// The report, as krayumi.com sends it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Report {
    pub month: String,
    pub minutes: u64,
    pub minutes_before: u64,
    pub days_drawn: u32,
    pub drills: Vec<DrillTrend>,
    pub check_runs: u32,
    pub checks: Vec<CheckTrend>,
    pub challenge_days: u32,
    pub focus: Vec<Focus>,
    pub empty: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DrillTrend {
    pub drill: String,
    pub rounds: u32,
    pub average: f32,
    pub before: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CheckTrend {
    pub check: String,
    pub name: String,
    pub trend: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Focus {
    pub drill: String,
    pub why: String,
}

type Job<T> = Arc<Mutex<Option<T>>>;

#[derive(Debug, Clone, Default)]
pub struct ReportsUi {
    sending: Option<Job<Result<(), String>>>,
    sent_at: Option<Instant>,
    fetching: Option<Job<Result<Report, String>>>,
    pub report: Option<Report>,
    pub note: String,
    /// the month asked for
    pub month: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into()
}

fn send(site: &str, token: &str, runs: &[Run]) -> Result<(), String> {
    let r = agent()
        .post(&format!("{site}/api/app/checks"))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(serde_json::json!({ "runs": runs }))
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() == 200 {
        Ok(())
    } else {
        Err(format!("krayumi.com said no ({})", r.status().as_u16()))
    }
}

fn fetch(site: &str, token: &str, month: &str) -> Result<Report, String> {
    let mut r = agent()
        .get(&format!("{site}/api/app/report?month={month}"))
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    match r.status().as_u16() {
        200 => r.body_mut().read_json().map_err(|e| e.to_string()),
        401 => Err("Link your account first (Settings › Account).".into()),
        403 => Err("Monthly reports come with the subscription.".into()),
        404 => Err("Reports aren't open on krayumi.com yet.".into()),
        s => Err(format!("krayumi.com said no ({s})")),
    }
}

/// This month, as YYYY-MM.
pub fn this_month() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

/// The month before `m` (YYYY-MM).
pub fn month_before(m: &str) -> String {
    let (y, mo) = m.split_once('-').unwrap_or(("2026", "01"));
    let (y, mo): (i32, u32) = (y.parse().unwrap_or(2026), mo.parse().unwrap_or(1));
    if mo <= 1 {
        format!("{}-12", y - 1)
    } else {
        format!("{y}-{:02}", mo - 1)
    }
}

/// The report's actions; whether `name` was one.
pub fn act(s: &mut State, name: &str) -> bool {
    let Some(month) = name.strip_prefix(FETCH) else {
        return false;
    };
    s.reports.month = month.to_string();
    let Some(account) = crate::community::load_account() else {
        s.reports.note = "Link your account first (Settings › Account).".into();
        return true;
    };
    let job: Job<Result<Report, String>> = Arc::default();
    let out = job.clone();
    let site = crate::community::site();
    let m = month.to_string();
    if std::thread::Builder::new()
        .name("report".into())
        .spawn(move || {
            let r = fetch(&site, &account.token, &m);
            if let Ok(mut g) = out.lock() {
                *g = Some(r);
            }
        })
        .is_ok()
    {
        s.reports.fetching = Some(job);
        s.reports.note = "Getting the report…".into();
        crate::shell::tour::did(s, "report:open");
    }
    true
}

/// Each pass: check runs sent (a little after they come), the report's answer taken.
pub fn tick(f: &mut Frame, s: &mut State) {
    let now = Instant::now();
    let r = &mut s.reports;
    if let Some(job) = r.fetching.clone() {
        match job.lock().ok().and_then(|mut g| g.take()) {
            Some(Ok(rep)) => {
                r.fetching = None;
                r.note.clear();
                r.report = Some(rep);
            }
            Some(Err(e)) => {
                r.fetching = None;
                r.note = e;
            }
            None => f.again_at(now + Duration::from_millis(400)),
        }
    }
    if let Some(job) = r.sending.clone()
        && let Some(res) = job.lock().ok().and_then(|mut g| g.take())
    {
        r.sending = None;
        if let Err(e) = res {
            crate::applog::warn(format!("check results weren't sent: {e}"));
        }
    }
    if !s.account.linked || cfg!(test) || r.sending.is_some() {
        return;
    }
    if r.sent_at.is_some_and(|t| now - t < Duration::from_secs(60)) {
        return;
    }
    let runs: Vec<Run> = PENDING
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default();
    if runs.is_empty() {
        return;
    }
    let Some(account) = crate::community::load_account() else {
        // (not linked after all: kept for later)
        if let Ok(mut q) = PENDING.lock() {
            q.extend(runs);
        }
        return;
    };
    r.sent_at = Some(now);
    let job: Job<Result<(), String>> = Arc::default();
    let out = job.clone();
    let site = crate::community::site();
    let back = runs.clone();
    let spawned = std::thread::Builder::new()
        .name("checks".into())
        .spawn(move || {
            let res = send(&site, &account.token, &runs);
            // (not taken: tried again later)
            if res.is_err()
                && let Ok(mut q) = PENDING.lock()
            {
                q.extend(back);
            }
            if let Ok(mut g) = out.lock() {
                *g = Some(res);
            }
        });
    if spawned.is_ok() {
        r.sending = Some(job);
    }
}

fn hours(m: u64) -> String {
    if m >= 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// Drills and lessons › Progress › Monthly report, at `y`; its height.
pub fn block(
    f: &mut Frame,
    x: f32,
    y0: f32,
    rw: f32,
    s: &mut State,
    acts: &mut Vec<Action>,
) -> f32 {
    let t = f.theme();
    let mut y = y0 + 10.0;
    y += para(f, x, y, rw, "Monthly report", 16.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        rw,
        "Your month summed up from what your app synced with your account: drawing time, drills against last month, what Check my drawing finds more or less often, and three drills to focus on. With the subscription.",
        12.5,
        kit::subtle(),
        500,
    ) + 8.0;
    let month = if s.reports.month.is_empty() {
        this_month()
    } else {
        s.reports.month.clone()
    };
    let mut bx = x;
    for (label, m, name) in [
        ("This month", this_month(), "drills/report/this"),
        (
            "The month before",
            month_before(&month),
            "drills/report/before",
        ),
    ] {
        let bw = kit::pill_width(f, label);
        if kit::pill(
            f,
            name,
            Rect::new(bx, y, bw, 32.0),
            label,
            Kind::Ghost,
            true,
        ) {
            acts.push(Action::Other(format!("{FETCH}{m}")));
        }
        f.describe(name, krayumi_ui::a11y::Role::Button, label);
        bx += bw + 8.0;
    }
    y += 40.0;
    if !s.reports.note.is_empty() {
        y += para(f, x, y, rw, &s.reports.note.clone(), 12.5, t.coral, 600) + 6.0;
    }
    let Some(r) = s.reports.report.clone() else {
        return y - y0;
    };
    y += para(f, x, y, rw, &r.month, 14.0, t.ink, 800) + 4.0;
    if r.empty {
        y += para(
            f,
            x,
            y,
            rw,
            "Nothing synced for this month yet: draw, do drills and use Check my drawing with your account linked.",
            13.0,
            kit::subtle(),
            500,
        ) + 6.0;
        return y - y0;
    }
    let line = format!(
        "Drew {} on {} days (last month {}) · all three daily challenges on {} days",
        hours(r.minutes),
        r.days_drawn,
        hours(r.minutes_before),
        r.challenge_days
    );
    y += para(f, x, y, rw, &line, 13.0, t.ink, 600) + 6.0;
    for d in r.drills.iter().take(6) {
        let name = drills::drill(&d.drill).map_or(d.drill.as_str(), |x| x.name.as_str());
        let then = d
            .before
            .map_or(String::new(), |b| format!(" (last month {b:.1})"));
        y += para(
            f,
            x + 10.0,
            y,
            rw - 10.0,
            &format!("{name}: {} done, average {:.1}{then}", d.rounds, d.average),
            12.5,
            t.ink,
            500,
        ) + 3.0;
    }
    if !r.checks.is_empty() {
        y += 4.0;
        let words = |t: &str| match t {
            "better" => "less often",
            "worse" => "more often",
            "new" => "new this month",
            _ => "about the same",
        };
        let list: Vec<String> = r
            .checks
            .iter()
            .map(|c| format!("{} {}", c.name, words(&c.trend)))
            .collect();
        y += para(
            f,
            x,
            y,
            rw,
            &format!(
                "Check my drawing ({} checks): {}",
                r.check_runs,
                list.join(" · ")
            ),
            12.5,
            t.ink,
            500,
        ) + 6.0;
    }
    y += para(f, x, y + 4.0, rw, "Focus on next", 14.0, t.ink, 800) + 8.0;
    for fo in &r.focus {
        let Some(d) = drills::drill(&fo.drill) else {
            continue;
        };
        let id = fo.drill.clone();
        y += row(
            f,
            x,
            y,
            rw,
            &d.name,
            &fo.why,
            "Start",
            &format!("drills/report/{id}"),
            &format!("Start {}", d.name),
            &mut || {
                acts.push(Action::Other(format!(
                    "{}{id}",
                    crate::shell::engine::drills::START
                )))
            },
        );
    }
    y - y0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_and_what_a_check_sends() {
        assert_eq!(month_before("2027-01"), "2026-12");
        assert_eq!(month_before("2026-12"), "2026-11");
        let r = critique::Report {
            fixes: vec![
                critique::Finding {
                    check: "wobble",
                    weight: 0.3,
                    title: String::new(),
                    tip: String::new(),
                    marks: Vec::new(),
                },
                critique::Finding {
                    check: "wobble",
                    weight: 0.7,
                    title: String::new(),
                    tip: String::new(),
                    marks: Vec::new(),
                },
            ],
            ..Default::default()
        };
        note_check(&r);
        let q = PENDING.lock().unwrap();
        let last = q.last().unwrap();
        assert_eq!(last.fixes.get("wobble"), Some(&0.7));
        assert!(last.id.starts_with("c-"));
    }
}
