//! File › Share link… (S17-T07): the engine's side. The window ([`crate::shell::share_ui`])
//! asks to share; this makes the pictures from the drawing and hands them to a thread that
//! uploads them ([`crate::share_links::upload`]):
//!
//! - **Drawing:** the drawing as it looks now, over white.
//! - **Animation:** the cut, frame by frame, made by the app's own PNG export (as the view shows
//!   it, smaller when it's big) into a folder of the cache; the person's export settings are
//!   put back after. A held drawing goes once ([`crate::share_links::dedupe`]).
//! - **Timelapse:** the drawing being made, its pictures as the project keeps them.

use std::path::PathBuf;

use super::Engine;
use super::export::{self, Files, Status};
use crate::share_links::{self as sl, Kind, Meta};
use crate::shell::share_ui::{Job, Step};
use crate::state::{Action, State};

/// The File menu's item.
pub const ITEM: &str = "Share link…";
/// The window's Share.
pub const START: &str = "Share: start";

/// Where an animation's frames are made.
fn frames_dir() -> PathBuf {
    crate::paths::cache_dir().join("share-frames")
}

pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    match a {
        Action::File(n) if n == ITEM => {
            let frames = s.frames as usize;
            let pictures = e.timelapse.len();
            s.share.show(&s.project.name, frames, pictures);
            true
        }
        Action::Other(n) if n == START => {
            start(e, s);
            true
        }
        _ => false,
    }
}

/// What the window's settings say is coming, for `frames` pictures `w` × `h`.
fn meta(s: &State, w: u32, h: u32, frames: usize, timing: Vec<u32>, fps: f32) -> Meta {
    let u = &s.share;
    Meta {
        kind: u.kind,
        title: u.title.trim().to_string(),
        description: u.words.trim().to_string(),
        public: u.public,
        portfolio: u.public && u.portfolio,
        width: w,
        height: h,
        fps,
        frames,
        timing,
        loops: true,
    }
}

fn start(e: &mut Engine, s: &mut State) {
    if s.share.busy() {
        return;
    }
    let Some(acct) = crate::community::load_account() else {
        s.share.step = Step::Failed(sl::Problem::Unlinked.say());
        return;
    };
    match s.share.kind {
        Kind::Picture => {
            super::frames::catch_up(e, s);
            e.painter.flush();
            let (w, h) = (e.painter.width(), e.painter.height());
            let rgba = e.painter.rgba().to_vec();
            let base = meta(s, 0, 0, 1, vec![0], 1.0);
            s.share.step = Step::Making;
            s.share.job = Some(Job::spawn(acct.token, move || {
                let (pw, ph, png) = sl::picture(&rgba, w, h).ok_or_else(|| {
                    "This drawing is too big to share, even made smaller.".to_string()
                })?;
                Ok((
                    Meta {
                        width: pw,
                        height: ph,
                        ..base
                    },
                    vec![png],
                ))
            }));
        }
        Kind::Timelapse => {
            let n = e.timelapse.len();
            if n == 0 {
                s.share.step = Step::Failed(
                    "There's no timelapse yet: turn on Record timelapse in the canvas's menu, then draw."
                        .into(),
                );
                return;
            }
            let jpegs: Vec<Vec<u8>> = sl::evenly(n, sl::MAX_FRAMES)
                .into_iter()
                .filter_map(|i| crate::shell::player_ui::jpeg_of(e, s, i))
                .collect();
            // (a timelapse plays its pictures a little slower than an animation)
            let base = meta(s, 0, 0, 0, Vec::new(), 8.0);
            s.share.step = Step::Making;
            s.share.job = Some(Job::spawn(acct.token, move || {
                let (w, h, pngs) = sl::timelapse(&jpegs)
                    .ok_or_else(|| "The timelapse's pictures couldn't be read.".to_string())?;
                Ok((
                    Meta {
                        width: w,
                        height: h,
                        frames: pngs.len(),
                        timing: (0..pngs.len() as u32).collect(),
                        ..base
                    },
                    pngs,
                ))
            }));
        }
        Kind::Animation => {
            if s.export.busy() {
                s.share.step =
                    Step::Failed("An export is running: share when it's finished.".into());
                return;
            }
            let dir = frames_dir();
            let _ = std::fs::remove_dir_all(&dir);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                s.share.step = Step::Failed(format!("Couldn't make the frames: {e}"));
                return;
            }
            // the app's own PNG export, as the view shows the cut; the person's settings
            // put back when it's done
            s.share.export_was = Some(Box::new(s.export.clone()));
            let (w, h) = (e.painter.width(), e.painter.height());
            let x = &mut s.export;
            x.format = export::Format::Png;
            x.files = Files::Usual;
            x.scope = 0;
            x.loop_only = false;
            x.show = 2;
            x.transparent = false;
            x.fps = 0;
            x.once = false;
            x.print = false;
            x.one_bit = false;
            x.burn.on = false;
            x.pad = (0, 0);
            x.pass_now = None;
            x.passes.clear();
            x.pass_base = None;
            // (a big canvas made smaller: 720 tall, or half for a tall one)
            x.size = if w.max(h) <= 1600 {
                0
            } else if w >= h {
                2
            } else {
                1
            };
            s.share.step = Step::Rendering { done: 0, total: 0 };
            export::start(e, s, dir.join("frame.png"));
            if !matches!(s.export.status, Status::Running { .. }) {
                finish_render(s);
            }
        }
    }
}

/// Each tick: an animation's frames being made, followed; when they're made, uploaded.
pub fn tick(_e: &mut Engine, s: &mut State) -> bool {
    if !matches!(s.share.step, Step::Rendering { .. }) {
        return false;
    }
    match s.export.status.clone() {
        Status::Running { done, total } => {
            let now = Step::Rendering { done, total };
            let changed = s.share.step != now;
            s.share.step = now;
            changed
        }
        _ => {
            finish_render(s);
            true
        }
    }
}

/// The export ended: the person's settings back, then the frames uploaded (or why not).
fn finish_render(s: &mut State) {
    let status = s.export.status.clone();
    if let Some(was) = s.share.export_was.take() {
        s.export = *was;
    }
    s.export_progress = None;
    let failed = match status {
        Status::Done(_) => None,
        Status::Failed(m) => Some(format!("The frames couldn't be made: {m}")),
        _ => Some("Making the frames was stopped.".into()),
    };
    if let Some(m) = failed {
        s.share.step = Step::Failed(m);
        return;
    }
    let Some(acct) = crate::community::load_account() else {
        s.share.step = Step::Failed(sl::Problem::Unlinked.say());
        return;
    };
    let fps = s.fps.max(1) as f32;
    let base = meta(s, 0, 0, 0, Vec::new(), fps);
    s.share.step = Step::Making;
    s.share.job = Some(Job::spawn(acct.token, move || {
        let dir = frames_dir();
        let all = sl::exported_frames(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        if all.is_empty() {
            return Err("No frames were made.".into());
        }
        let (w, h) = image::load_from_memory(&all[0])
            .map(|i| (i.width(), i.height()))
            .map_err(|e| e.to_string())?;
        let (pngs, timing) = sl::dedupe(all);
        if pngs.len() > sl::MAX_FRAMES {
            return Err(format!(
                "This animation has {} different frames: a share link takes at most {}.",
                pngs.len(),
                sl::MAX_FRAMES
            ));
        }
        if let Some(big) = pngs.iter().position(|p| p.len() > sl::MAX_FRAME_BYTES) {
            return Err(format!(
                "Frame {} is too big to share (over 4 MB).",
                timing.iter().position(|t| *t as usize == big).unwrap_or(0) + 1
            ));
        }
        Ok((
            Meta {
                width: w,
                height: h,
                frames: pngs.len(),
                timing,
                ..base
            },
            pngs,
        ))
    }));
}
