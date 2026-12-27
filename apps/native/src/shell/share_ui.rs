//! File › Share link… (S17-T07, T08): the window that publishes a drawing, the animation or
//! the timelapse to its own krayumi.com page with a player ([`crate::share_links`]), and lists
//! the links already made (Your links): copy, open, make public or private, put on the
//! portfolio, take down. Making a link needs the subscription; managing one doesn't.
//! The engine makes the pictures ([`crate::shell::engine::share`]).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_ui::ui::{Frame, Kind as Button, Rect};

use crate::community;
use crate::share_links::{self as sl, Kind, Link, Meta, Mine, Problem};
use crate::shell::engine::export::ExportUi;
use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

const SIZE: (f32, f32) = (640.0, 780.0);
const NAME: &str = "dialog/share";
/// The window's tabs.
pub const TABS: [&str; 2] = ["Share", "Your links"];
/// The tabs with their icons (as [`TABS`] names them).
const TAB_ICONS: [(&str, &str); 2] = [
    ("M15 5l4 4-4 4 M19 9H9a5 5 0 0 0 0 10h2", "Share"),
    (
        "M9 15l6-6 M8 11l-2 2a3 3 0 0 0 4 4l2-2 M14 13l2-2a3 3 0 0 0-4-4l-2 2",
        "Your links",
    ),
];
const KINDS: [Kind; 3] = [Kind::Picture, Kind::Animation, Kind::Timelapse];

/// Where a share stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Step {
    #[default]
    Idle,
    /// an animation's frames being made: done and in all
    Rendering {
        done: u32,
        total: u32,
    },
    /// the pictures being made ready and sent
    Making,
    /// it's up
    Done(Link),
    Failed(String),
}

#[derive(Debug, Default)]
struct JobState {
    sent: usize,
    total: usize,
    done: Option<Result<Link, String>>,
}

/// A share being made ready and uploaded, on a thread of its own.
#[derive(Debug, Clone)]
pub struct Job(Arc<Mutex<JobState>>);

impl Job {
    /// `make` readies the pictures (on the thread: a big one takes a moment); then they're
    /// uploaded with the app's `token`.
    pub fn spawn(
        token: String,
        make: impl FnOnce() -> Result<(Meta, Vec<Vec<u8>>), String> + Send + 'static,
    ) -> Job {
        let st = Arc::new(Mutex::new(JobState::default()));
        let st2 = st.clone();
        let _ = std::thread::Builder::new()
            .name("share-link".into())
            .spawn(move || {
                let r = make().and_then(|(meta, frames)| {
                    let st3 = st2.clone();
                    sl::upload(&community::site(), &token, &meta, &frames, &move |n, of| {
                        if let Ok(mut g) = st3.lock() {
                            (g.sent, g.total) = (n, of);
                        }
                    })
                    .map_err(|p| p.say())
                });
                if let Ok(mut g) = st2.lock() {
                    g.done = Some(r);
                }
            });
        Job(st)
    }

    /// Pictures sent and in all (0 of 0: still readying them).
    pub fn progress(&self) -> (usize, usize) {
        self.0.lock().map_or((0, 0), |g| (g.sent, g.total))
    }

    /// Its answer, once (None: still going).
    pub fn done(&self) -> Option<Result<Link, String>> {
        self.0.lock().ok()?.done.take()
    }
}

/// What a Your links job found.
#[derive(Debug, Clone)]
enum Got {
    Listed(Mine),
    Changed(Link),
    Removed(String),
}

/// A Your links job (listing, changing, taking down), on a thread.
#[derive(Debug, Clone, Default)]
pub struct LinksJob(Arc<Mutex<Option<Result<Got, Problem>>>>);

impl LinksJob {
    fn spawn(job: impl FnOnce(&str, &str) -> Result<Got, Problem> + Send + 'static) -> LinksJob {
        let slot = LinksJob::default();
        let out = slot.0.clone();
        let Some(acct) = community::load_account() else {
            *slot.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(Problem::Unlinked));
            return slot;
        };
        let _ = std::thread::Builder::new()
            .name("share-links".into())
            .spawn(move || {
                let r = job(&community::site(), &acct.token);
                if let Ok(mut g) = out.lock() {
                    *g = Some(r);
                }
            });
        slot
    }

    fn done(&self) -> Option<Result<Got, Problem>> {
        self.0.lock().ok()?.take()
    }
}

/// The window's state (in [`State::share`]).
#[derive(Debug, Clone, Default)]
pub struct ShareUi {
    pub open: bool,
    was: bool,
    /// [`TABS`]
    pub tab: usize,
    pub kind: Kind,
    pub title: String,
    pub words: String,
    /// anyone may find it (else: a private link)
    pub public: bool,
    /// on the portfolio (public ones only)
    pub portfolio: bool,
    /// the cut's frames and the timelapse's pictures, when the window opened
    pub frames: usize,
    pub pictures: usize,
    pub step: Step,
    pub job: Option<Job>,
    /// the person's export settings, while an animation's frames are made
    pub export_was: Option<Box<ExportUi>>,
    /// Your links: the list, and what the last change said
    pub mine: Option<Mine>,
    pub links_note: String,
    links_job: Option<LinksJob>,
}

impl ShareUi {
    /// Opens the window: a fresh form (titled after the project) after a link went up; the
    /// animation picked when there is one.
    pub fn show(&mut self, project: &str, frames: usize, pictures: usize) {
        if matches!(self.step, Step::Done(_) | Step::Failed(_)) || self.title.is_empty() {
            if !self.busy() {
                self.step = Step::Idle;
            }
            self.title = project.chars().take(sl::MAX_TITLE).collect();
            self.words.clear();
            self.kind = if frames > 1 {
                Kind::Animation
            } else {
                Kind::Picture
            };
        }
        self.frames = frames;
        self.pictures = pictures;
        self.open = true;
        self.mine = None;
    }

    /// Readying or sending.
    pub fn busy(&self) -> bool {
        matches!(self.step, Step::Rendering { .. } | Step::Making)
    }

    /// Why the picked kind can't go now (None: it can).
    pub fn unavailable(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Animation if self.frames <= 1 => {
                Some("This cut has one frame: share it as a drawing, or add frames first.")
            }
            Kind::Timelapse if self.pictures == 0 => Some(
                "There's no timelapse yet: turn on Record timelapse in the canvas's menu, then draw.",
            ),
            _ => None,
        }
    }
}

/// A Your links change, sent on a thread.
fn change(s: &mut State, id: String, what: serde_json::Value) {
    s.share.links_note = "Changing it…".into();
    s.share.links_job = Some(LinksJob::spawn(move |site, token| {
        sl::update(site, token, &id, &what).map(Got::Changed)
    }));
}

/// Each pass: the jobs' answers taken.
fn poll(f: &mut Frame, s: &mut State) {
    let u = &mut s.share;
    if let Some(job) = u.job.clone() {
        match job.done() {
            Some(Ok(link)) => {
                u.job = None;
                u.step = Step::Done(link);
                u.mine = None;
            }
            Some(Err(why)) => {
                u.job = None;
                u.step = Step::Failed(why);
            }
            None => f.again_at(Instant::now() + Duration::from_millis(200)),
        }
    }
    if matches!(u.step, Step::Rendering { .. }) {
        f.again_at(Instant::now() + Duration::from_millis(200));
    }
    if let Some(j) = u.links_job.clone() {
        match j.done() {
            Some(r) => {
                u.links_job = None;
                match r {
                    Ok(Got::Listed(m)) => {
                        u.mine = Some(m);
                        u.links_note.clear();
                    }
                    Ok(Got::Changed(l)) => {
                        if let Some(m) = &mut u.mine
                            && let Some(x) = m.shares.iter_mut().find(|x| x.id == l.id)
                        {
                            *x = l;
                        }
                        u.links_note = "Changed.".into();
                    }
                    Ok(Got::Removed(id)) => {
                        if let Some(m) = &mut u.mine {
                            m.shares.retain(|x| x.id != id);
                        }
                        u.links_note = "Taken down: its page and pictures are gone.".into();
                    }
                    Err(Problem::Unlinked) => {
                        u.links_note = Problem::Unlinked.say();
                        s.account.linked = false;
                    }
                    Err(p) => u.links_note = p.say(),
                }
            }
            None => f.again_at(Instant::now() + Duration::from_millis(200)),
        }
    }
}

/// The window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.share.open {
        return;
    }
    poll(f, s);
    let linked = s.account.linked || community::load_account().is_some();
    let subscribed = crate::looks::subscriber();
    // Your links: asked for the first time it shows
    if s.share.tab == 1 && linked && s.share.mine.is_none() && s.share.links_job.is_none() {
        s.share.links_note = "Getting your links…".into();
        s.share.links_job = Some(LinksJob::spawn(|site, token| {
            sl::list(site, token).map(Got::Listed)
        }));
    }
    let mut open = s.share.open;
    let mut was = s.share.was;
    let mut done = false;
    let mut start = false;
    let mut to_account = false;
    let mut subscribe = false;
    let mut browse: Option<String> = None;
    let mut copy: Option<String> = None;
    let mut changes: Vec<(String, serde_json::Value)> = Vec::new();
    let mut remove: Option<String> = None;
    let u = &mut s.share;
    kit::modal(f, NAME, &mut open, &mut was, win, SIZE, "Share link", |f| {
        let t = f.theme();
        let w = f.remaining().w;
        if !linked {
            kit::text(
                f,
                "Share links need your krayumi.com account. Link this app to it in Settings › Account, then come back here.",
                14.0,
                subtle(),
                500,
            );
            f.alloc(0.0, 8.0);
            to_account = kit::button(
                f,
                "dialog/share/link",
                "Link my account…",
                Button::Primary,
                true,
            );
            done = kit::button(f, "dialog/share/close", "Close", Button::Secondary, true);
            return;
        }
        let r = f.alloc(w, 74.0);
        kit::icon_choices(f, "dialog/share/tab", r, &TAB_ICONS, &mut u.tab);
        if u.tab == 1 {
            links_tab(f, u, &mut browse, &mut copy, &mut changes, &mut remove);
            done = kit::button(f, "dialog/share/close", "Close", Button::Secondary, true);
            return;
        }
        // a link that went up
        if let Step::Done(link) = &u.step {
            kit::text(
                f,
                "It's up! Anyone with the link can see it.",
                17.0,
                t.ink,
                700,
            );
            kit::text(f, &link.url, 14.0, t.ink, 600);
            kit::text(
                f,
                if link.public && link.portfolio {
                    "It's public and on your portfolio. Change it or take it down any time in Your links."
                } else if link.public {
                    "It's public. Change it or take it down any time in Your links."
                } else {
                    "It's a private link: only people you give it to can see it. Take it down any time in Your links."
                },
                13.0,
                subtle(),
                500,
            );
            f.alloc(0.0, 8.0);
            if kit::button(
                f,
                "dialog/share/copy",
                "Copy the link",
                Button::Primary,
                true,
            ) {
                copy = Some(link.url.clone());
            }
            if kit::button(f, "dialog/share/open", "Open it", Button::Secondary, true) {
                browse = Some(link.url.clone());
            }
            if kit::button(
                f,
                "dialog/share/again",
                "Share something else",
                Button::Secondary,
                true,
            ) {
                u.step = Step::Idle;
            }
            done = kit::button(f, "dialog/share/done", "Done", Button::Ghost, true);
            return;
        }
        if !subscribed {
            kit::text(
                f,
                "Share links come with the subscription: a drawing, an animation or a timelapse on its own krayumi.com page, with a player, and your portfolio. Links you already made stay yours to manage in Your links.",
                14.0,
                subtle(),
                500,
            );
            f.alloc(0.0, 8.0);
            subscribe = kit::button(
                f,
                "dialog/share/subscribe",
                "See the subscription",
                Button::Primary,
                true,
            );
            done = kit::button(f, "dialog/share/close", "Close", Button::Secondary, true);
            return;
        }
        let busy = u.busy();
        kit::text(f, "What to share", 13.0, t.ink, 700);
        let names: Vec<&str> = KINDS.iter().map(|k| k.name()).collect();
        let mut k = KINDS.iter().position(|x| *x == u.kind).unwrap_or(0);
        let r = f.alloc(w, 48.0);
        if kit::choices(f, "dialog/share/kind", r, &names, &mut k) && !busy {
            u.kind = KINDS[k];
        }
        kit::text(
            f,
            match u.kind {
                Kind::Picture => "The drawing as it looks now.",
                Kind::Animation => {
                    "The cut, frame by frame, with a player: play, pause and step through it."
                }
                Kind::Timelapse => "The drawing being made, from its timelapse.",
            },
            12.0,
            subtle(),
            500,
        );
        kit::text(f, "Title", 13.0, t.ink, 700);
        f.text_field("dialog/share/title", &mut u.title, "Give it a name", w);
        kit::text(f, "About it (optional)", 13.0, t.ink, 700);
        f.text_area(
            "dialog/share/words",
            &mut u.words,
            "What it is, how you made it",
            w,
            80.0,
        );
        f.toggle(
            "dialog/share/public",
            "Public: shown on your portfolio if you like, and findable",
            &mut u.public,
        );
        if u.public {
            f.toggle(
                "dialog/share/portfolio",
                "On my portfolio",
                &mut u.portfolio,
            );
        } else {
            kit::text(
                f,
                "A private link: only people you give the link to can see it.",
                12.0,
                subtle(),
                500,
            );
        }
        kit::text(
            f,
            "Only work you made yourself. Krayumi checks the pictures before the link works.",
            12.0,
            subtle(),
            500,
        );
        let say = match &u.step {
            Step::Rendering { done, total } if *total > 0 => {
                Some((format!("Making the frames: {done} of {total}…"), t.ink))
            }
            Step::Rendering { .. } => Some(("Making the frames…".into(), t.ink)),
            Step::Making => Some((
                match u.job.as_ref().map(Job::progress) {
                    Some((sent, of)) if of > 0 => format!("Sending: {sent} of {of} pictures…"),
                    _ => "Getting it ready…".into(),
                },
                t.ink,
            )),
            Step::Failed(why) => Some((why.clone(), t.coral)),
            _ => u.unavailable().map(|w| (w.to_string(), subtle())),
        };
        if let Some((text, colour)) = say {
            kit::text(f, &text, 13.0, colour, 600);
        }
        let ready = sl::ready(&u.title, &u.words);
        let row = f.alloc(0.0, 44.0);
        let text = if busy { "Sharing…" } else { "Share" };
        let pw = kit::pill_width(f, text);
        let cw = kit::pill_width(f, "Close");
        let pr = Rect::new(row.right() - pw, row.y, pw, 44.0);
        let cr = Rect::new(pr.x - 10.0 - cw, row.y, cw, 44.0);
        if kit::pill(
            f,
            "dialog/share/close",
            cr,
            "Close",
            Button::Secondary,
            true,
        ) {
            done = true;
        }
        let ok = ready.is_ok() && !busy && u.unavailable().is_none();
        if kit::pill(f, "dialog/share/send", pr, text, Button::Primary, ok) {
            start = true;
        }
        if let Err(why) = ready {
            let l = f.lay_out(
                why,
                &krayumi_ui::text::Style::body(12.0, subtle()).weight(500),
                None,
            );
            f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
        }
    });
    if start {
        s.share.step = Step::Idle;
        s.actions
            .push(Action::Other(crate::shell::engine::share::START.into()));
        f.unfocus();
    }
    for (id, what) in changes {
        change(s, id, what);
    }
    if let Some(id) = remove {
        s.share.links_note = "Taking it down…".into();
        s.share.links_job = Some(LinksJob::spawn(move |site, token| {
            sl::remove(site, token, &id).map(|_| Got::Removed(id))
        }));
    }
    if let Some(url) = copy {
        s.copy_text = Some(url);
        s.project.note = "The link is copied.".into();
    }
    if let Some(url) = browse {
        crate::shell::account_ui::open_in_browser(&url);
    }
    if subscribe {
        crate::shell::account_ui::open_in_browser(&format!("{}/subscribe", community::site()));
    }
    if to_account {
        done = true;
        s.dialogs.settings.open = true;
        s.dialogs.settings.section = crate::shell::account_ui::section_index();
    }
    if done {
        open = false;
        was = false;
        f.close();
    }
    s.share.open = open;
    s.share.was = was;
}

/// Your links: each link with Copy, Open, public or private, on the portfolio, Take down;
/// the portfolio's own page; the space they use.
fn links_tab(
    f: &mut Frame,
    u: &mut ShareUi,
    browse: &mut Option<String>,
    copy: &mut Option<String>,
    changes: &mut Vec<(String, serde_json::Value)>,
    remove: &mut Option<String>,
) {
    let t = f.theme();
    if !u.links_note.is_empty() {
        kit::text(f, &u.links_note, 13.0, t.ink, 600);
    }
    let Some(m) = &u.mine else {
        return;
    };
    if !m.portfolio.is_empty()
        && kit::button(
            f,
            "dialog/share/portfolio-page",
            "Open my portfolio",
            Button::Secondary,
            true,
        )
    {
        *browse = Some(m.portfolio.clone());
    }
    if m.space > 0 {
        kit::text(
            f,
            &format!(
                "Your links use {:.0} MB of {:.0} GB.",
                m.used as f64 / 1e6,
                m.space as f64 / 1e9
            ),
            12.0,
            subtle(),
            500,
        );
    }
    if m.shares.is_empty() {
        kit::text(f, "No share links yet.", 14.0, subtle(), 500);
        return;
    }
    for (i, l) in m.shares.iter().enumerate().take(100) {
        f.alloc(0.0, 6.0);
        let state = match (l.public, l.portfolio, l.featured) {
            (true, true, true) => "public · on your portfolio · featured",
            (true, true, false) => "public · on your portfolio",
            (true, false, _) => "public",
            _ => "private link",
        };
        kit::text(f, &l.title, 15.0, t.ink, 700);
        kit::text(
            f,
            &format!("{} · {state}", l.kind.name()),
            12.0,
            subtle(),
            500,
        );
        let mut public = l.public;
        if f.toggle(&format!("dialog/share/l/{i}/public"), "Public", &mut public)
            .changed
        {
            changes.push((l.id.clone(), serde_json::json!({ "public": public })));
        }
        if l.public {
            let mut on = l.portfolio;
            if f.toggle(
                &format!("dialog/share/l/{i}/portfolio"),
                "On my portfolio",
                &mut on,
            )
            .changed
            {
                changes.push((l.id.clone(), serde_json::json!({ "portfolio": on })));
            }
        }
        let row = f.alloc(0.0, 44.0);
        let mut x = row.x;
        let mut pill = |f: &mut Frame, id: &str, text: &str, kind: Button| -> bool {
            let pw = kit::pill_width(f, text);
            let hit = kit::pill(f, id, Rect::new(x, row.y, pw, 44.0), text, kind, true);
            x += pw + 8.0;
            hit
        };
        if pill(
            f,
            &format!("dialog/share/l/{i}/copy"),
            "Copy link",
            Button::Secondary,
        ) {
            *copy = Some(l.url.clone());
        }
        if pill(
            f,
            &format!("dialog/share/l/{i}/open"),
            "Open",
            Button::Secondary,
        ) {
            *browse = Some(l.url.clone());
        }
        if pill(
            f,
            &format!("dialog/share/l/{i}/down"),
            "Take down",
            Button::Ghost,
        ) {
            *remove = Some(l.id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_form_picks_the_animation_when_there_is_one() {
        let mut u = ShareUi::default();
        u.show("Bounce", 24, 0);
        assert_eq!((u.kind, u.title.as_str()), (Kind::Animation, "Bounce"));
        assert!(!u.public, "private unless chosen");
        u.title = "Mine".into();
        u.show("Other", 1, 0);
        assert_eq!(u.title, "Mine", "an unsent form keeps what was typed");
        u.kind = Kind::Timelapse;
        assert!(u.unavailable().is_some(), "no timelapse yet");
        u.step = Step::Done(Link::default());
        u.show("Next", 1, 3);
        assert_eq!((u.kind, u.title.as_str()), (Kind::Picture, "Next"));
        assert_eq!(u.step, Step::Idle);
    }

    #[test]
    fn a_job_readies_then_says_why_it_failed() {
        let job = Job::spawn("t".into(), || Err("too big".to_string()));
        let mut out = None;
        for _ in 0..200 {
            out = job.done();
            if out.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(out, Some(Err("too big".to_string())));
    }
}
