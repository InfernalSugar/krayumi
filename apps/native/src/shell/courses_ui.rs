//! Courses in the app (S17-T13, [`crate::courses`]) and their certificates (S17-T28):
//!
//! - **Drills and lessons › Courses** ([`tab`]): the courses from the subscription's content
//!   packs, each with its progress; a course open shows its weeks, each step done or next (with
//!   a button that starts it: a lesson's reader, a drill), the checkpoint, and the final
//!   project. Someone without the subscription sees what courses are, and keeps any course
//!   they started and the certificates they earned.
//! - **In the background** ([`tick`]): lessons read and drills finished move the course on
//!   (only its next step counts), each step's XP; a passed final project asks krayumi.com for
//!   the certificate; progress goes to the account and comes from other computers.
//! - **The certificate**: its public page on krayumi.com, and a PDF saved from the app.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::courses::{self, Book, Certificate, Next, Progress};
use crate::shell::drills_ui::{para, row};
use crate::shell::kit;
use crate::state::{Action, State};

pub const OPEN: &str = "Courses: open ";
pub const BACK: &str = "Courses: back";
pub const START: &str = "Courses: start ";
pub const FINAL: &str = "Courses: final ";
pub const PDF: &str = "Courses: pdf ";
pub const PRACTISE: &str = "Courses: practise ";
/// (the engine takes the page's picture for a passed final project)
pub const PICTURE: &str = "Courses: picture ";

const SYNC_AFTER: Duration = Duration::from_secs(20);
const SYNC_EVERY: Duration = Duration::from_secs(10 * 60);

type Job<T> = Arc<Mutex<Option<T>>>;

#[derive(Debug, Clone, Default)]
pub struct CoursesUi {
    book: Option<Book>,
    dirty: bool,
    /// the course shown in the tab
    pub open: Option<String>,
    sync: Option<Job<Result<Vec<Progress>, String>>>,
    sync_at: Option<Instant>,
    cert: Option<(String, Job<Result<Certificate, String>>)>,
    /// courses whose certificate was refused (not asked again this session)
    cert_refused: Vec<String>,
    /// the final projects' pictures, by course (for the certificate)
    pub pictures: Vec<(String, Vec<u8>)>,
    pub note: String,
}

impl CoursesUi {
    pub fn book(&mut self) -> &mut Book {
        self.book.get_or_insert_with(|| {
            if cfg!(test) {
                Book::default()
            } else {
                courses::load()
            }
        })
    }
}

/// The courses there are: the subscription's packs' (none without it).
pub fn available() -> Vec<packs::Course> {
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Courses) {
        if let packs::Items::Courses(list) = p.items {
            out.extend(list);
        }
    }
    out
}

/// A course's final project was scored: whether it passed (then the course is finished).
pub fn final_scored(s: &mut State, course: &str, score: f32) -> bool {
    let now = crate::subscription::now_ms();
    let Some(p) = s.courses.book().get_mut(course) else {
        return false;
    };
    let passed = p.final_scored(score, now);
    let name = p.name.clone();
    s.courses.dirty = true;
    s.courses.sync_at = Some(Instant::now() + SYNC_AFTER);
    if passed {
        // (the page as it is: the certificate's picture)
        s.actions.push(Action::Other(format!("{PICTURE}{course}")));
        s.xp.party = Some((
            "Course finished!".into(),
            format!("{name} · your certificate is on its way"),
            Instant::now(),
        ));
    }
    passed
}

/// The courses' actions; whether `name` was one.
pub fn act(s: &mut State, name: &str) -> bool {
    if let Some(id) = name.strip_prefix(OPEN) {
        s.courses.open = Some(id.to_string());
    } else if name == BACK {
        s.courses.open = None;
    } else if let Some(id) = name.strip_prefix(START) {
        if !crate::looks::subscriber() {
            s.courses.note = "Courses come with the subscription.".into();
            return true;
        }
        if let Some(c) = available().into_iter().find(|c| c.id == id)
            && s.courses.book().get(id).is_none()
        {
            let p = Progress::start(&c, crate::subscription::now_ms());
            s.courses.book().progress.push(p);
            s.courses.dirty = true;
            s.courses.sync_at = Some(Instant::now() + SYNC_AFTER);
            crate::shell::tour::did(s, "courses:start");
        }
        s.courses.open = Some(id.to_string());
    } else if let Some(id) = name.strip_prefix(FINAL) {
        let Some(c) = s.courses.book().get(id).and_then(Progress::course) else {
            return true;
        };
        crate::shell::prompts_ui::start_final(s, id, &c.final_project);
    } else if let Some(key) = name.strip_prefix(PRACTISE) {
        if let Some((set, n)) = key.split_once('/') {
            s.drills.open = false;
            crate::shell::tour::practise(s, set, n.parse().unwrap_or(0));
        }
    } else if let Some(id) = name.strip_prefix(PDF) {
        save_pdf(s, id);
    } else {
        return false;
    }
    true
}

/// The certificate saved as a PDF, beside the person's projects.
fn save_pdf(s: &mut State, id: &str) {
    let Some(p) = s.courses.book().get(id).cloned() else {
        return;
    };
    let Some(c) = p.certificate.clone() else {
        return;
    };
    let dir = if s.settings.project_folder.trim().is_empty() {
        crate::paths::state_dir()
    } else {
        std::path::PathBuf::from(&s.settings.project_folder)
    }
    .join("Certificates");
    let path = dir.join(format!("{}.pdf", p.course));
    let r = courses::certificate_pdf(&p, &c).and_then(|pdf| {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        crate::paths::write_atomic(&path, &pdf).map_err(|e| e.to_string())
    });
    if r.is_ok() {
        crate::shell::tour::did(s, "courses:pdf");
    }
    s.courses.note = match r {
        Ok(()) => format!("Saved: {}", path.display()),
        Err(e) => format!("The certificate wasn't saved: {e}"),
    };
}

/// Each pass: events moved into the courses (XP for each step), the certificate asked for,
/// progress synced with the account.
pub fn tick(f: &mut Frame, s: &mut State) {
    let now = Instant::now();
    let now_ms = crate::subscription::now_ms();
    let mut events = courses::take_events();
    // (a practice task the next step names, done before: it counts)
    if let Some(b) = &s.courses.book {
        for p in &b.progress {
            if let Next::Step(packs::CourseStep::Practice(k)) = p.next()
                && s.settings.practice_done.contains(&k)
                && !events.contains(&courses::Event::Practice(k.clone()))
            {
                events.push(courses::Event::Practice(k));
            }
        }
    }
    let linked = s.account.linked;
    let c = &mut s.courses;
    let book = c.book.get_or_insert_with(|| {
        if cfg!(test) {
            Book::default()
        } else {
            courses::load()
        }
    });
    for ev in &events {
        for p in &mut book.progress {
            if let Some(counted) = p.apply(ev, now_ms) {
                crate::xp::earn(
                    crate::xp::Source::Course,
                    counted.xp,
                    &format!("{}: {}", p.name, counted.what),
                    Some(&counted.key),
                );
                c.dirty = true;
                c.sync_at = Some(now + SYNC_AFTER);
            }
        }
    }
    // the website's answers
    if let Some(job) = c.sync.clone()
        && let Some(r) = job.lock().ok().and_then(|mut g| g.take())
    {
        c.sync = None;
        match r {
            Ok(theirs) => {
                if book.merge(theirs) {
                    c.dirty = true;
                }
            }
            Err(e) => crate::applog::warn(format!("courses didn't sync: {e}")),
        }
    } else if c.sync.is_some() {
        f.again_at(now + Duration::from_millis(500));
    }
    if let Some((id, job)) = c.cert.clone()
        && let Some(r) = job.lock().ok().and_then(|mut g| g.take())
    {
        c.cert = None;
        match r {
            Ok(cert) => {
                if let Some(p) = book.get_mut(&id) {
                    p.certificate = Some(cert);
                    p.updated_at = now_ms;
                }
                c.dirty = true;
                c.sync_at = Some(now + SYNC_AFTER);
            }
            Err(e) => {
                c.note = format!("The certificate wasn't issued: {e}");
                c.cert_refused.push(id);
            }
        }
    } else if c.cert.is_some() {
        f.again_at(now + Duration::from_millis(500));
    }
    if !linked || cfg!(test) {
        return;
    }
    // a finished course without its certificate: asked for (once at a time)
    if c.cert.is_none()
        && let Some(p) = book
            .progress
            .iter()
            .find(|p| {
                p.finished_at.is_some()
                    && p.certificate.is_none()
                    && !c.cert_refused.contains(&p.course)
            })
            .cloned()
        && let Some(account) = crate::community::load_account()
    {
        let job: Job<Result<Certificate, String>> = Arc::default();
        let out = job.clone();
        let site = crate::community::site();
        let pic = c
            .pictures
            .iter()
            .find(|(k, _)| *k == p.course)
            .map(|(_, b)| b.clone());
        let id = p.course.clone();
        if std::thread::Builder::new()
            .name("certificate".into())
            .spawn(move || {
                let r = courses::request_certificate(&site, &account.token, &p, "", pic.as_deref());
                if let Ok(mut g) = out.lock() {
                    *g = Some(r);
                }
            })
            .is_ok()
        {
            c.cert = Some((id, job));
        }
    }
    // progress to and from the account
    let due = *c.sync_at.get_or_insert(now + SYNC_AFTER);
    if c.sync.is_none() && now >= due {
        c.sync_at = Some(now + SYNC_EVERY);
        if let Some(account) = crate::community::load_account() {
            let mine = book.progress.clone();
            let job: Job<Result<Vec<Progress>, String>> = Arc::default();
            let out = job.clone();
            let site = crate::community::site();
            if std::thread::Builder::new()
                .name("courses".into())
                .spawn(move || {
                    let r = courses::sync(&site, &account.token, &mine);
                    if let Ok(mut g) = out.lock() {
                        *g = Some(r);
                    }
                })
                .is_ok()
            {
                c.sync = Some(job);
            }
        }
    } else if c.sync.is_none() {
        f.again_at(due);
    }
}

/// Writes the courses when they changed (at a pass, and at quitting).
pub fn keep(s: &mut State) {
    if std::mem::take(&mut s.courses.dirty)
        && let Some(b) = &s.courses.book
    {
        courses::save(b);
    }
}

/// The Courses tab, at `y`; its height.
pub fn tab(f: &mut Frame, x: f32, y0: f32, rw: f32, s: &mut State, acts: &mut Vec<Action>) -> f32 {
    let t = f.theme();
    let mut y = y0;
    let note = s.courses.note.clone();
    let book = s.courses.book().clone();
    let list = available();
    let sub = crate::looks::subscriber();
    if let Some(id) = s.courses.open.clone()
        && let Some(p) = book.get(&id)
    {
        return course_view(f, x, y0, rw, p, &note, acts);
    }
    y += para(
        f,
        x,
        y,
        rw,
        "Courses are paths from start to finish over a few weeks: lessons and drills in order, a checkpoint at the end of each week, and a final project scored by Check my drawing. Finish one for a certificate you can share. The drills and lessons themselves stay free.",
        13.0,
        kit::subtle(),
        500,
    ) + 12.0;
    if !sub && list.is_empty() {
        y += para(
            f,
            x,
            y,
            rw,
            "Courses come with the subscription (Settings › Account). Courses you started and certificates you earned stay yours.",
            13.0,
            t.ink,
            600,
        ) + 12.0;
    }
    if !note.is_empty() {
        y += para(f, x, y, rw, &note, 12.0, t.coral, 600) + 8.0;
    }
    // the courses offered, then any started that the packs no longer have
    let mut shown: Vec<String> = Vec::new();
    for c in &list {
        shown.push(c.id.clone());
        let p = book.get(&c.id);
        let meta = match p {
            Some(p) if p.certificate.is_some() => "Finished: certificate issued".to_string(),
            Some(p) if p.finished_at.is_some() => "Finished: certificate on its way".to_string(),
            Some(p) => {
                let (d, n) = p.done_of();
                format!("{d} of {n} steps done")
            }
            None => format!("{} weeks  ·  {}", c.weeks.len(), c.about),
        };
        let (label, action) = match p {
            Some(_) => ("Open", format!("{OPEN}{}", c.id)),
            None => ("Start", format!("{START}{}", c.id)),
        };
        y += row(
            f,
            x,
            y,
            rw,
            &c.name,
            &meta,
            label,
            &format!("courses/{}", c.id),
            &format!("{label} {}", c.name),
            &mut || acts.push(Action::Other(action.clone())),
        );
    }
    for p in book.progress.iter().filter(|p| !shown.contains(&p.course)) {
        let (d, n) = p.done_of();
        y += row(
            f,
            x,
            y,
            rw,
            &p.name,
            &format!("{d} of {n} steps done"),
            "Open",
            &format!("courses/{}", p.course),
            &format!("Open {}", p.name),
            &mut || acts.push(Action::Other(format!("{OPEN}{}", p.course))),
        );
    }
    y - y0 + 12.0
}

/// A course open: its weeks, steps (done, next, to come), checkpoint and final project.
fn course_view(
    f: &mut Frame,
    x: f32,
    y0: f32,
    rw: f32,
    p: &Progress,
    note: &str,
    acts: &mut Vec<Action>,
) -> f32 {
    let t = f.theme();
    let mut y = y0;
    let bw = kit::pill_width(f, "‹ All courses");
    if kit::pill(
        f,
        "courses/back",
        Rect::new(x, y, bw, 32.0),
        "‹ All courses",
        Kind::Ghost,
        true,
    ) {
        acts.push(Action::Other(BACK.into()));
    }
    f.describe(
        "courses/back",
        krayumi_ui::a11y::Role::Button,
        "All courses",
    );
    y += 42.0;
    y += para(f, x, y, rw, &p.name, 22.0, t.ink, 800) + 4.0;
    let (d, n) = p.done_of();
    y += para(
        f,
        x,
        y,
        rw,
        &format!("{d} of {n} steps done"),
        13.0,
        kit::subtle(),
        500,
    ) + 10.0;
    if !note.is_empty() {
        y += para(f, x, y, rw, note, 12.0, t.coral, 600) + 8.0;
    }
    let Some(c) = p.course() else {
        return y - y0;
    };
    let next = p.next();
    for (wi, w) in c.weeks.iter().enumerate() {
        let title = if w.title.is_empty() {
            format!("Week {}", wi + 1)
        } else {
            format!("Week {}: {}", wi + 1, w.title)
        };
        y += para(f, x, y, rw, &title, 16.0, t.ink, 800) + 6.0;
        let items = w
            .steps
            .iter()
            .enumerate()
            .map(|(si, st)| (si, st.clone(), false))
            .chain(std::iter::once((w.steps.len(), w.checkpoint.clone(), true)));
        for (si, st, checkpoint) in items {
            let done = wi < p.week || (wi == p.week && si < p.step) || p.finished_at.is_some();
            let is_next = wi == p.week && si == p.step && !matches!(next, Next::Final | Next::Done);
            let mut text = courses::describe(&st);
            if checkpoint {
                text = format!("Checkpoint: {text}");
            }
            let mark = if done {
                "Done"
            } else if is_next {
                "Next"
            } else {
                "To come"
            };
            if is_next {
                let action = match &st {
                    packs::CourseStep::Lesson(id) => {
                        format!("{}{id}", crate::shell::engine::drills::LESSON)
                    }
                    packs::CourseStep::Drill { id, .. } => {
                        format!("{}{id}", crate::shell::engine::drills::START)
                    }
                    packs::CourseStep::Practice(key) => format!("{PRACTISE}{key}"),
                };
                let label = match st {
                    packs::CourseStep::Lesson(_) => "Read",
                    packs::CourseStep::Practice(_) => "Practise",
                    _ => "Start",
                };
                y += row(
                    f,
                    x,
                    y,
                    rw,
                    &text,
                    mark,
                    label,
                    &format!("courses/step/{wi}/{si}"),
                    &format!("{label}: {text}"),
                    &mut || acts.push(Action::Other(action.clone())),
                );
            } else {
                y += para(
                    f,
                    x + 10.0,
                    y,
                    rw - 10.0,
                    &format!("{mark}  ·  {text}"),
                    13.0,
                    if done { kit::subtle() } else { t.ink },
                    500,
                ) + 6.0;
            }
        }
        y += 8.0;
    }
    y += para(f, x, y, rw, "Final project", 16.0, t.ink, 800) + 6.0;
    let fp = &c.final_project;
    let meta = format!(
        "{} minutes, scored by Check my drawing: {:.1} or more to pass{}",
        fp.minutes,
        fp.bar,
        p.best
            .map_or(String::new(), |b| format!("  ·  best so far {b:.1}"))
    );
    match next {
        Next::Final => {
            y += row(
                f,
                x,
                y,
                rw,
                &fp.prompt,
                &meta,
                "Start",
                "courses/final",
                "Start the final project",
                &mut || acts.push(Action::Other(format!("{FINAL}{}", p.course))),
            );
        }
        _ => {
            y += para(
                f,
                x + 10.0,
                y,
                rw - 10.0,
                &format!("{}  ·  {meta}", fp.prompt),
                13.0,
                kit::subtle(),
                500,
            ) + 6.0;
        }
    }
    // the certificate
    if let Some(cert) = &p.certificate {
        y += 10.0;
        y += row(
            f,
            x,
            y,
            rw,
            "Your certificate",
            &format!("Anyone can check it: {}", cert.url),
            "Save as PDF",
            "courses/pdf",
            "Save the certificate as a PDF",
            &mut || acts.push(Action::Other(format!("{PDF}{}", p.course))),
        );
    } else if p.finished_at.is_some() {
        y += para(
            f,
            x,
            y + 10.0,
            rw,
            "Finished! Your certificate comes from krayumi.com while your account is linked (Settings › Account).",
            13.0,
            t.ink,
            600,
        ) + 16.0;
    }
    y - y0 + 12.0
}
