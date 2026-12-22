//! Your profile in the app (S17-T29): the same as your page on krayumi.com, as you see it:
//! level, title, practice (drawing time, streaks, drills, skills), badges, certificates and
//! courses in progress, with what others may see switched on or off here (name and picture
//! always; the rest off to begin with) and a short bio. Opened from the level bar's card.
//! Needs the account linked: the profile lives on krayumi.com.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};
use serde::Deserialize;

use crate::shell::kit;
use crate::state::State;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Privacy {
    pub private: bool,
    pub bio: bool,
    pub stats: bool,
    pub badges: bool,
    pub certificates: bool,
    pub courses: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stats {
    pub minutes: u64,
    pub week: u64,
    pub streak: u32,
    pub best_streak: u32,
    pub drills: u32,
    pub challenge_days: u32,
    pub skills: Vec<Skill>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Skill {
    pub name: String,
    pub average: f32,
    pub drills: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Level {
    pub level: u32,
    pub total: u64,
    pub into: u64,
    pub step: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Cert {
    pub id: String,
    pub course: String,
    pub revoked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CourseLine {
    pub name: String,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BadgeLine {
    pub name: String,
}

/// Your profile, as krayumi.com sends it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub url: String,
    pub privacy: Option<Privacy>,
    pub level: Option<Level>,
    pub title: Option<String>,
    pub bio: Option<String>,
    pub stats: Option<Stats>,
    pub badges: Option<Vec<BadgeLine>>,
    pub badges_in_all: u32,
    pub certificates: Option<Vec<Cert>>,
    pub courses: Option<Vec<CourseLine>>,
}

type Job<T> = Arc<Mutex<Option<T>>>;

#[derive(Debug, Clone, Default)]
pub struct ProfileUi {
    pub open: bool,
    pub profile: Option<Profile>,
    fetching: Option<Job<Result<Profile, String>>>,
    saving: Option<Job<Result<(), String>>>,
    pub note: String,
    /// the bio being written
    pub bio: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into()
}

fn fetch(site: &str, token: &str) -> Result<Profile, String> {
    let mut r = agent()
        .get(&format!("{site}/api/app/profile"))
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    match r.status().as_u16() {
        200 => r.body_mut().read_json().map_err(|e| e.to_string()),
        401 => Err("Link your account first (Settings › Account).".into()),
        404 => Err("Profiles aren't open on krayumi.com yet.".into()),
        s => Err(format!("krayumi.com said no ({s})")),
    }
}

fn save(site: &str, token: &str, body: serde_json::Value) -> Result<(), String> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct No {
        message: String,
    }
    let mut r = agent()
        .post(&format!("{site}/api/app/profile"))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(body)
        .map_err(|e| format!("couldn't reach krayumi.com: {e}"))?;
    if r.status().as_u16() == 200 {
        return Ok(());
    }
    let no: No = r.body_mut().read_json().unwrap_or_default();
    Err(if no.message.is_empty() {
        format!("krayumi.com said no ({})", r.status().as_u16())
    } else {
        no.message
    })
}

/// Opens the window and asks krayumi.com for the profile.
pub fn open(s: &mut State) {
    s.profile.open = true;
    crate::shell::tour::did(s, "xp:profile");
    let Some(account) = crate::community::load_account() else {
        s.profile.note =
            "Your profile lives on krayumi.com: link your account first (Settings › Account)."
                .into();
        return;
    };
    let job: Job<Result<Profile, String>> = Arc::default();
    let out = job.clone();
    let site = crate::community::site();
    if std::thread::Builder::new()
        .name("profile".into())
        .spawn(move || {
            let r = fetch(&site, &account.token);
            if let Ok(mut g) = out.lock() {
                *g = Some(r);
            }
        })
        .is_ok()
    {
        s.profile.fetching = Some(job);
        s.profile.note = "Getting your profile…".into();
    }
}

fn send(s: &mut State, body: serde_json::Value) {
    let Some(account) = crate::community::load_account() else {
        return;
    };
    let job: Job<Result<(), String>> = Arc::default();
    let out = job.clone();
    let site = crate::community::site();
    if std::thread::Builder::new()
        .name("profile".into())
        .spawn(move || {
            let r = save(&site, &account.token, body);
            if let Ok(mut g) = out.lock() {
                *g = Some(r);
            }
        })
        .is_ok()
    {
        s.profile.saving = Some(job);
    }
}

fn hours(m: u64) -> String {
    if m >= 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// The window, while it's open.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.profile.open {
        return;
    }
    let now = Instant::now();
    if let Some(job) = s.profile.fetching.clone() {
        match job.lock().ok().and_then(|mut g| g.take()) {
            Some(Ok(p)) => {
                s.profile.fetching = None;
                s.profile.note.clear();
                s.profile.bio = p.bio.clone().unwrap_or_default();
                s.profile.profile = Some(p);
            }
            Some(Err(e)) => {
                s.profile.fetching = None;
                s.profile.note = e;
            }
            None => f.again_at(now + Duration::from_millis(300)),
        }
    }
    if let Some(job) = s.profile.saving.clone() {
        match job.lock().ok().and_then(|mut g| g.take()) {
            Some(Ok(())) => {
                s.profile.saving = None;
                s.profile.note = "Saved.".into();
            }
            Some(Err(e)) => {
                s.profile.saving = None;
                s.profile.note = e;
            }
            None => f.again_at(now + Duration::from_millis(300)),
        }
    }
    let t = f.theme();
    let w = 640.0f32.min(win.w - 32.0);
    // (signed out: only the way in, so a short window)
    let h = if s.profile.profile.is_some() {
        720.0f32
    } else {
        300.0
    }
    .min(win.h - 32.0);
    let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + (win.h - h) / 2.0, w, h);
    let p = s.profile.profile.clone();
    let note = s.profile.note.clone();
    let mut bio = s.profile.bio.clone();
    let mut close = false;
    let mut open_site = false;
    let mut save_bio = false;
    let mut privacy = p.as_ref().and_then(|p| p.privacy.clone());
    let linked = s.account.linked;
    let mut sign_in = false;
    let before = privacy.clone();
    f.overlay(|f| {
        let _ = f.interact(id("profile/card"), r);
        f.name_rect("window/Profile", r);
        // the design's window (#1161): 28 px corners, a shadow, the 28 px title
        f.put(
            Quad::rect(r.x, r.y + 12.0, r.w, r.h, t.shadow(0.4))
                .radius(28.0)
                .shadow(30.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        let inner = Rect::new(r.x + 32.0, r.y + 28.0, r.w - 64.0, r.h - 52.0);
        let head = f.lay_out("Your profile", &Style::display(28.0, t.ink).weight(800), None);
        f.put_text(&head, inner.x, inner.y + (36.0 - head.height) / 2.0);
        let cr = Rect::new(inner.right() - 36.0, inner.y, 36.0, 36.0);
        if kit::close_button(f, "profile/close", cr) || kit::esc(f) {
            close = true;
        }
        f.describe("profile/close", krayumi_ui::a11y::Role::Button, "Close your profile");
        // the footer: Open it on krayumi.com and Save, under a hairline
        let foot = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
        let body = Rect::new(inner.x, inner.y + 36.0 + 24.0, inner.w, foot.y - 18.0 - (inner.y + 60.0) - 18.0);
        // (it scrolls when it's taller than the room: measured last pass)
        let content = f.value("profile/content", body.h);
        f.column_in(body, 0.0, |f| {
        f.scroll_area("profile/scroll", body.h, content, |f| {
        let r0 = f.remaining();
        f.column_in(Rect::new(r0.x, r0.y, r0.w - 6.0, 4000.0), 18.0, |f| {
            let y0 = f.remaining().y;
            let line = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wgt: u16| {
                let w = f.remaining().w;
                let l = f.lay_out(text, &Style::body(size, c).weight(wgt), Some(w));
                let at = f.alloc(w, l.height);
                f.put_text(&l, at.x, at.y);
            };
            if !note.is_empty() {
                line(f, &note, 13.0, t.coral, 600);
            }
            let Some(p) = &p else {
                // (not signed in: the way to, right here)
                line(
                    f,
                    "Sign in to see your profile: your practice, badges and certificates, and what others see.",
                    15.0,
                    kit::subtle(),
                    500,
                );
                if !linked && f.button("profile/sign-in", "Sign in", Kind::Primary).clicked {
                    sign_in = true;
                }
                return;
            };
            let lvl = p.level.as_ref().map_or(String::new(), |l| {
                format!(" · Level {} · {} XP", l.level, l.total)
            });
            line(f, &format!("{}{lvl}", p.name), 18.0, t.ink, 800);
            if let Some(ti) = &p.title {
                line(f, ti, 13.0, kit::subtle(), 600);
            }
            // three tiles: skills, badges, certificates
            let skills = p.stats.as_ref().map_or(0, |st| st.skills.iter().filter(|k| k.drills > 0).count());
            let badges = p.badges.as_ref().map_or(0, |b| b.len());
            let certs = p.certificates.as_ref().map_or(0, |c| c.iter().filter(|c| !c.revoked).count());
            let tiles = [
                ("Skills", format!("{skills} skill{}", if skills == 1 { "" } else { "s" })),
                ("Badges", format!("{badges} of {}", p.badges_in_all)),
                ("Certificates", certs.to_string()),
            ];
            let row = f.alloc(0.0, 72.0);
            let tw = (row.w - 20.0) / 3.0;
            for (i, (k, v)) in tiles.iter().enumerate() {
                let tr = Rect::new(row.x + i as f32 * (tw + 10.0), row.y, tw, 72.0);
                f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, alpha(t.ink, 0.05)).radius(16.0));
                let kl = f.lay_out(k, &Style::body(13.0, kit::subtle()).weight(600), None);
                f.put_text(&kl, tr.x + 16.0, tr.y + 14.0);
                let vl = f.lay_out(v, &Style::body(18.0, t.ink).weight(700), Some(tw - 32.0));
                f.put_text(&vl, tr.x + 16.0, tr.y + 14.0 + kl.height + 4.0);
            }
            if let Some(st) = &p.stats {
                line(
                    f,
                    &format!(
                        "Drawing: {} in all, {} this week · {} days in a row (best {}) · {} drills",
                        hours(st.minutes),
                        hours(st.week),
                        st.streak,
                        st.best_streak,
                        st.drills,
                    ),
                    13.0,
                    kit::subtle(),
                    500,
                );
            }
            // a short bio
            line(f, "About me", 14.0, kit::subtle(), 600);
            let w = f.remaining().w;
            f.row(f.theme().control_height, |f| {
                f.text_field("profile/bio", &mut bio, "A few words about you", w);
            });
            // what others see
            if let Some(pv) = privacy.as_mut() {
                f.caption("Others see", "");
                for (key, label, on) in [
                    ("stats", "My practice and skills", &mut pv.stats),
                    ("badges", "All my badges", &mut pv.badges),
                    ("certificates", "My certificates", &mut pv.certificates),
                    ("courses", "Courses in progress", &mut pv.courses),
                    ("bio", "About me", &mut pv.bio),
                    ("private", "A private profile (nothing else)", &mut pv.private),
                ] {
                    f.toggle_hint(&format!("profile/show/{key}"), label, "", on);
                }
                line(f, "Your name and picture always show.", 13.0, kit::subtle(), 500);
            }
            let used = f.remaining().y - y0;
            if (f.value("profile/content", used) - used).abs() > 0.5 {
                f.set_value("profile/content", used);
                f.again_at(std::time::Instant::now());
            }
        });
        let _ = f.alloc(0.0, content);
        });
        });
        if p.is_some() {
            f.put(Quad::rect(r.x, foot.y - 18.0, r.w, 1.0, t.line));
            let bw = (foot.w - 10.0) / 2.0;
            let has_url = p.as_ref().is_some_and(|p| !p.url.is_empty());
            if kit::pill(
                f,
                "profile/site",
                Rect::new(foot.x, foot.y, bw, 44.0),
                "Open it on krayumi.com",
                Kind::Secondary,
                has_url,
            ) {
                open_site = true;
            }
            if kit::pill(
                f,
                "profile/bio/save",
                Rect::new(foot.x + bw + 10.0, foot.y, bw, 44.0),
                "Save",
                Kind::Primary,
                true,
            ) {
                save_bio = true;
            }
        }
    });
    s.profile.bio = bio.clone();
    if sign_in {
        crate::shell::account_ui::sign_in(s);
        s.profile.note = "Confirm in your browser, then open your profile again.".into();
    }
    if close {
        s.profile.open = false;
    }
    if open_site && let Some(p) = &s.profile.profile {
        crate::shell::account_ui::open_in_browser(&p.url);
    }
    if save_bio {
        s.profile.note = "Saving…".into();
        send(s, serde_json::json!({ "bio": bio }));
    }
    if privacy != before
        && let Some(pv) = privacy
    {
        if let Some(p) = s.profile.profile.as_mut() {
            p.privacy = Some(pv.clone());
        }
        send(
            s,
            serde_json::json!({ "privacy": {
                "private": pv.private, "bio": pv.bio, "stats": pv.stats,
                "badges": pv.badges, "certificates": pv.certificates, "courses": pv.courses
            }}),
        );
    }
}
