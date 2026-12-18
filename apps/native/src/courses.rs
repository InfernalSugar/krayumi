//! Courses (S17-T13) and their certificates (S17-T28).
//!
//! - **A course** comes in a content pack (`packs::Kind::Courses`, for subscribers): weeks of
//!   lessons and drills **in order**, each week ending with a **checkpoint** (a drill to finish
//!   at a score), then a **final project**: a drawing from a prompt, scored by Check my
//!   drawing, that must reach the course's bar (tries as often as needed).
//! - **Progress** ([`Progress`]) keeps the course as it was when it was started (`def`), so an
//!   updated course never changes what someone already started needs. Only the next step
//!   counts: a lesson read or a drill finished out of order is simply practice.
//! - Each step gives XP once (`courses:<course>:<week>:<step>`); finishing the course asks
//!   krayumi.com for a **certificate** (a unique id and a public page anyone can check), which
//!   gives its own XP, badge and title. A certificate stays yours after the subscription ends.
//!
//! Kept in `courses.json` in the config folder, and with the account (`/api/app/courses`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use packs::{Course, CourseStep};

/// XP for a step, a checkpoint.
pub const STEP_XP: u32 = 20;
pub const CHECKPOINT_XP: u32 = 60;

/// Where someone is in a course.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Progress {
    pub course: String,
    pub name: String,
    pub version: u32,
    /// the course as it was when started
    pub def: Value,
    pub started_at: u64,
    /// the week under way (all done: the final project's turn)
    pub week: usize,
    /// the next step in it (its steps' count: the checkpoint's turn)
    pub step: usize,
    /// the final project's best score, and when it passed
    pub best: Option<f32>,
    pub finished_at: Option<u64>,
    /// the certificate krayumi.com gave
    pub certificate: Option<Certificate>,
    /// when it last changed (ms; the newest wins between computers)
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Certificate {
    pub id: String,
    pub url: String,
    /// the name on it
    pub name: String,
    pub issued_at: u64,
}

/// What comes next in a course.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Step(CourseStep),
    Checkpoint(CourseStep),
    Final,
    Done,
}

/// Something done that a course may count.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Lesson(String),
    /// a drill finished, its average (1–10)
    Drill(String, f32),
    /// a practice task done (`set/n`)
    Practice(String),
}

/// What [`Progress::apply`] counted: a step (its XP and id) or a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct Counted {
    pub what: String,
    pub xp: u32,
    /// once ever: `<course>:<week>:<step>`
    pub key: String,
}

impl Progress {
    pub fn start(c: &Course, now_ms: u64) -> Progress {
        Progress {
            course: c.id.clone(),
            name: c.name.clone(),
            version: c.version,
            def: c.def.clone(),
            started_at: now_ms,
            updated_at: now_ms,
            ..Default::default()
        }
    }

    /// The course this progress follows (its version as started).
    pub fn course(&self) -> Option<Course> {
        packs::parse_course(&self.def).ok()
    }

    pub fn next(&self) -> Next {
        let Some(c) = self.course() else {
            return Next::Done;
        };
        if self.finished_at.is_some() {
            return Next::Done;
        }
        match c.weeks.get(self.week) {
            None => Next::Final,
            Some(w) => match w.steps.get(self.step) {
                Some(s) => Next::Step(s.clone()),
                None => Next::Checkpoint(w.checkpoint.clone()),
            },
        }
    }

    /// Steps done and in all (the final project counts as one).
    pub fn done_of(&self) -> (usize, usize) {
        let Some(c) = self.course() else {
            return (0, 0);
        };
        let per: Vec<usize> = c.weeks.iter().map(|w| w.steps.len() + 1).collect();
        let total = per.iter().sum::<usize>() + 1;
        let before: usize = per.iter().take(self.week).sum();
        let done = if self.finished_at.is_some() {
            total
        } else {
            before + self.step.min(per.get(self.week).copied().unwrap_or(0))
        };
        (done, total)
    }

    /// Something done: counted when it's the next step (or the checkpoint, at its score).
    pub fn apply(&mut self, ev: &Event, now_ms: u64) -> Option<Counted> {
        let matches = |s: &CourseStep, checkpoint: bool| match (s, ev) {
            (CourseStep::Lesson(a), Event::Lesson(b)) => a == b,
            (CourseStep::Practice(a), Event::Practice(b)) => a == b,
            (CourseStep::Drill { id, min }, Event::Drill(d, avg)) => {
                id == d && *avg >= min.unwrap_or(if checkpoint { 6.0 } else { 1.0 })
            }
            _ => false,
        };
        let (what, xp) = match self.next() {
            Next::Step(s) if matches(&s, false) => (describe(&s), STEP_XP),
            Next::Checkpoint(s) if matches(&s, true) => {
                (format!("Week {} checkpoint", self.week + 1), CHECKPOINT_XP)
            }
            _ => return None,
        };
        let key = format!("{}:{}:{}", self.course, self.week, self.step);
        let steps = self
            .course()
            .and_then(|c| c.weeks.get(self.week).map(|w| w.steps.len()))
            .unwrap_or(0);
        if self.step >= steps {
            self.week += 1;
            self.step = 0;
        } else {
            self.step += 1;
        }
        self.updated_at = now_ms;
        Some(Counted { what, xp, key })
    }

    /// The final project scored: whether it passed (the course is then finished).
    pub fn final_scored(&mut self, score: f32, now_ms: u64) -> bool {
        let Some(c) = self.course() else {
            return false;
        };
        if self.next() != Next::Final {
            return false;
        }
        self.best = Some(self.best.map_or(score, |b| b.max(score)));
        self.updated_at = now_ms;
        if score >= c.final_project.bar {
            self.finished_at = Some(now_ms);
            return true;
        }
        false
    }
}

/// A step in words ("Read Perspective basics", "Finish Two-point boxes at 6 or more").
pub fn describe(s: &CourseStep) -> String {
    match s {
        CourseStep::Lesson(id) => format!(
            "Read {}",
            drills::lessons::lesson(id).map_or(id.as_str(), |l| l.title.as_str())
        ),
        CourseStep::Practice(key) => format!(
            "Practise {}",
            crate::shell::tour::task_title(key).unwrap_or_else(|| key.clone())
        ),
        CourseStep::Drill { id, min } => {
            let name = drills::drill(id).map_or(id.as_str(), |d| d.name.as_str());
            match min {
                Some(m) => format!("Finish {name} at {m:.0} or more"),
                None => format!("Finish {name}"),
            }
        }
    }
}

/// Every course someone has started, and the one shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Book {
    pub progress: Vec<Progress>,
    /// the website's time of the last sync
    pub synced: u64,
}

impl Book {
    pub fn parse(text: &str) -> Book {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn get(&self, course: &str) -> Option<&Progress> {
        self.progress.iter().find(|p| p.course == course)
    }

    pub fn get_mut(&mut self, course: &str) -> Option<&mut Progress> {
        self.progress.iter_mut().find(|p| p.course == course)
    }

    /// Courses from another computer (the website's): the newer of each is kept.
    pub fn merge(&mut self, theirs: Vec<Progress>) -> bool {
        let mut changed = false;
        for t in theirs {
            match self.progress.iter_mut().find(|p| p.course == t.course) {
                Some(p) if t.updated_at > p.updated_at => {
                    // (a certificate is never lost to an older copy)
                    let cert = p.certificate.clone();
                    *p = t;
                    if p.certificate.is_none() {
                        p.certificate = cert;
                    }
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.progress.push(t);
                    changed = true;
                }
            }
        }
        changed
    }
}

// ── events from the app ─────────────────────────────────────────────────────────────────

static EVENTS: std::sync::Mutex<Vec<Event>> = std::sync::Mutex::new(Vec::new());

/// Something a course may count happened (taken on the window's next pass).
pub fn note(ev: Event) {
    if let Ok(mut q) = EVENTS.lock() {
        q.push(ev);
    }
}

pub fn take_events() -> Vec<Event> {
    EVENTS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

// ── the file ────────────────────────────────────────────────────────────────────────────

fn file() -> std::path::PathBuf {
    crate::paths::config_dir().join("courses.json")
}

pub fn load() -> Book {
    std::fs::read(file())
        .map(|b| Book::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

pub fn save(b: &Book) {
    let Ok(json) = serde_json::to_vec(b) else {
        return;
    };
    let path = file();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = crate::paths::write_atomic(&path, &json) {
        crate::applog::warn(format!("course progress wasn't kept ({e})"));
    }
}

// ── the website ─────────────────────────────────────────────────────────────────────────

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Said {
    message: String,
}

fn refused(mut r: ureq::http::Response<ureq::Body>) -> String {
    let code = r.status().as_u16();
    let said: Said = r.body_mut().read_json().unwrap_or_default();
    if said.message.is_empty() {
        format!("krayumi.com said no ({code})")
    } else {
        said.message
    }
}

/// Sends this computer's progress and brings the account's: the newer of each course wins.
pub fn sync(site: &str, token: &str, mine: &[Progress]) -> Result<Vec<Progress>, String> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Back {
        progress: Vec<Progress>,
    }
    let mut r = agent()
        .post(&format!("{site}/api/app/courses"))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(serde_json::json!({ "progress": mine }))
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    if r.status().as_u16() != 200 {
        return Err(refused(r));
    }
    r.body_mut()
        .read_json::<Back>()
        .map(|b| b.progress)
        .map_err(|e| e.to_string())
}

/// Asks for the certificate of a finished course: the name on it ("" : the account's), the
/// final project's picture (PNG) and score. Its id and public address.
pub fn request_certificate(
    site: &str,
    token: &str,
    p: &Progress,
    name: &str,
    picture: Option<&[u8]>,
) -> Result<Certificate, String> {
    use base64::Engine as _;
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Back {
        id: String,
        url: String,
        name: String,
        issued_at: u64,
    }
    let body = serde_json::json!({
        "course": p.course,
        "courseName": p.name,
        "version": p.version,
        "name": name,
        "score": p.best.unwrap_or(0.0),
        "finishedAt": p.finished_at.unwrap_or(0),
        "png": picture.map(|b| format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b)
        )),
    });
    let mut r = agent()
        .post(&format!("{site}/api/app/certificates"))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(body)
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    if r.status().as_u16() != 200 {
        return Err(refused(r));
    }
    let b: Back = r.body_mut().read_json().map_err(|e| e.to_string())?;
    Ok(Certificate {
        id: b.id,
        url: format!("{site}{}", b.url),
        name: b.name,
        issued_at: b.issued_at,
    })
}

// ── the certificate as a PDF ─────────────────────────────────────────────────────────────

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
}

/// The certificate's page (A4 landscape) as SVG.
pub fn certificate_svg(p: &Progress, c: &Certificate, w: u32, h: u32) -> String {
    let (w, h) = (w as f32, h as f32);
    let day = chrono::DateTime::from_timestamp_millis(c.issued_at as i64)
        .map(|d| d.format("%-d %B %Y").to_string())
        .unwrap_or_default();
    let t = |y: f32, size: f32, weight: u32, fill: &str, text: &str| {
        format!(
            "<text x='{}' y='{y}' font-family='sans-serif' font-size='{size}' font-weight='{weight}' fill='{fill}' text-anchor='middle'>{}</text>",
            w / 2.0,
            esc(text)
        )
    };
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#FBF7F1'/>\
         <rect x='40' y='40' width='{}' height='{}' rx='24' fill='none' stroke='#F0715A' stroke-width='8'/>\
         <rect x='62' y='62' width='{}' height='{}' rx='16' fill='none' stroke='#16161A' stroke-opacity='0.2' stroke-width='2'/>",
        w - 80.0,
        h - 80.0,
        w - 124.0,
        h - 124.0
    );
    o.push_str(&t(
        h * 0.2,
        34.0,
        700,
        "#6B6670",
        "Krayumi · Certificate of completion",
    ));
    o.push_str(&t(h * 0.34, 64.0, 800, "#16161A", &c.name));
    o.push_str(&t(h * 0.44, 28.0, 500, "#16161A", "finished the course"));
    o.push_str(&t(h * 0.55, 52.0, 800, "#F0715A", &p.name));
    o.push_str(&t(
        h * 0.66,
        26.0,
        500,
        "#16161A",
        &format!(
            "Final project scored {:.1} / 10 · {day}",
            p.best.unwrap_or(0.0)
        ),
    ));
    o.push_str(&t(
        h * 0.84,
        22.0,
        500,
        "#6B6670",
        &format!("Check it's real: {}", c.url),
    ));
    o.push_str(&t(
        h * 0.89,
        20.0,
        500,
        "#6B6670",
        &format!("Certificate {}", c.id),
    ));
    o.push_str("</svg>");
    o
}

/// The certificate as a one-page PDF (A4 landscape).
pub fn certificate_pdf(p: &Progress, c: &Certificate) -> Result<Vec<u8>, String> {
    let (w, h) = (1754u32, 1240u32);
    let px = drills::render::rasterize(&certificate_svg(p, c, w, h), w, h)
        .ok_or("the certificate couldn't be drawn")?;
    let mut doc = krayumi_export::PdfPages::new(w, h, colour::Space::Srgb)
        .on_paper((krayumi_export::A4_POINTS.1, krayumi_export::A4_POINTS.0));
    doc.add(&px);
    Ok(doc.finish(&[
        ("Title".into(), format!("{} — certificate", p.name)),
        ("Creator".into(), "Krayumi".into()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn course() -> Course {
        packs::parse_course(&json!({
            "id": "perspective", "name": "Perspective", "version": 1,
            "weeks": [
                { "title": "One point",
                  "steps": [{ "lesson": "perspective-basics" }, { "drill": "cube-in-perspective" }],
                  "checkpoint": { "drill": "cube-in-perspective", "min": 6.0 } },
                { "title": "Two points",
                  "steps": [{ "drill": "two-point-boxes" }],
                  "checkpoint": { "drill": "two-point-boxes", "min": 7.0 } }
            ],
            "final": { "prompt": "A street corner", "minutes": 30, "bar": 7 }
        }))
        .unwrap()
    }

    #[test]
    fn steps_count_in_order_then_the_checkpoint_at_its_score() {
        let mut p = Progress::start(&course(), 1);
        assert_eq!(p.done_of(), (0, 6));
        // (a drill out of order: practice, not a step)
        assert_eq!(
            p.apply(&Event::Drill("cube-in-perspective".into(), 9.0), 2),
            None
        );
        let c = p
            .apply(&Event::Lesson("perspective-basics".into()), 2)
            .unwrap();
        assert_eq!((c.xp, c.key.as_str()), (STEP_XP, "perspective:0:0"));
        assert!(
            p.apply(&Event::Drill("cube-in-perspective".into(), 3.0), 3)
                .is_some()
        );
        // the checkpoint: a 5 isn't enough, a 6 is
        assert_eq!(
            p.next(),
            Next::Checkpoint(course().weeks[0].checkpoint.clone())
        );
        assert_eq!(
            p.apply(&Event::Drill("cube-in-perspective".into(), 5.0), 4),
            None
        );
        let c = p
            .apply(&Event::Drill("cube-in-perspective".into(), 6.0), 4)
            .unwrap();
        assert_eq!(
            (c.xp, c.what.as_str()),
            (CHECKPOINT_XP, "Week 1 checkpoint")
        );
        assert_eq!((p.week, p.step), (1, 0));
        p.apply(&Event::Drill("two-point-boxes".into(), 4.0), 5);
        p.apply(&Event::Drill("two-point-boxes".into(), 7.5), 6);
        assert_eq!(p.next(), Next::Final);
        assert_eq!(p.done_of(), (5, 6));
        // the final project: tries until it reaches the bar
        assert!(!p.final_scored(6.0, 7));
        assert!(p.final_scored(8.0, 8));
        assert_eq!(
            (p.next(), p.best, p.done_of()),
            (Next::Done, Some(8.0), (6, 6))
        );
    }

    #[test]
    fn an_updated_course_keeps_the_version_started() {
        let mut p = Progress::start(&course(), 1);
        // (the pack's course now has a third week: this progress still has two)
        assert_eq!(p.course().unwrap().weeks.len(), 2);
        p.week = 2;
        assert_eq!(p.next(), Next::Final);
    }

    #[test]
    fn the_newer_copy_wins_and_a_certificate_is_kept() {
        let mut b = Book::default();
        let mut mine = Progress::start(&course(), 10);
        mine.certificate = Some(Certificate {
            id: "abc".into(),
            ..Default::default()
        });
        b.progress.push(mine);
        let mut theirs = Progress::start(&course(), 5);
        theirs.updated_at = 20;
        theirs.week = 1;
        assert!(b.merge(vec![theirs]));
        let p = b.get("perspective").unwrap();
        assert_eq!(p.week, 1);
        assert_eq!(p.certificate.as_ref().unwrap().id, "abc");
    }

    #[test]
    fn the_certificate_page() {
        let mut p = Progress::start(&course(), 1);
        p.best = Some(8.5);
        let c = Certificate {
            id: "k7x2".into(),
            url: "https://krayumi.com/certificates/k7x2".into(),
            name: "Amy <Lee>".into(),
            issued_at: 1_797_595_200_000,
        };
        let svg = certificate_svg(&p, &c, 1754, 1240);
        assert!(svg.contains("Amy &lt;Lee&gt;") && svg.contains("8.5 / 10"));
        assert!(svg.contains("certificates/k7x2"));
    }
}
