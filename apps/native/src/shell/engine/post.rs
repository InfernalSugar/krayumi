//! File › Post to the community… (S24-T05): gathers what the post window shows and sends,
//! from the drawing as it is now: its picture (over white, at most
//! [`community_post::LONG_SIDE`] on its long side), its palette, and the brushes its strokes
//! used (the saved file's stroke log and the strokes painted since), each with the community
//! pack it came from. The window ([`crate::shell::post_ui`]) does the rest.

use std::sync::Arc;

use super::Engine;
use crate::community;
use crate::community_post as cp;
use crate::state::{Action, State};

/// The File menu's item.
pub const ITEM: &str = "Post to the community…";

/// The File menu's Post to the community…: the window, filled in from the drawing.
pub fn apply(e: &mut Engine, s: &mut State, a: &Action) -> bool {
    match a {
        Action::File(n) if n == ITEM => {
            open(e, s);
            true
        }
        _ => false,
    }
}

fn open(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let (w, h) = (e.painter.width(), e.painter.height());
    let (pw, ph, px) = shrink_to(e.painter.rgba(), w, h, cp::LONG_SIDE);
    // (what the maths checks see, for an entry in the monthly challenge: worked out beside
    // the window)
    let findings = Arc::new(std::sync::OnceLock::new());
    let input = super::check::input(e, s);
    let into = findings.clone();
    let _ = std::thread::Builder::new()
        .name("post-check".into())
        .spawn(move || {
            crate::priority::lower_this_thread(10);
            let _ = into.set(cp::notes_of(&critique::check(&input)));
        });
    let palette = cp::palette_of(&px);
    // the brushes: the saved file's log, then what was painted since
    let mut ids = e
        .files
        .doc
        .source
        .as_mut()
        .filter(|src| src.has("strokes.json"))
        .and_then(|src| src.entry("strokes.json", 512 << 20).ok())
        .map(|log| cp::brush_ids_in_log(&log))
        .unwrap_or_default();
    for st in e.strokelog.strokes() {
        if !st.eraser && !st.brush.is_empty() && !ids.contains(&st.brush) {
            ids.push(st.brush.clone());
        }
    }
    let installed: Vec<(String, Vec<String>)> = community::load_installed()
        .packs
        .into_iter()
        .map(|(id, p)| (id, p.brushes))
        .collect();
    let brushes = cp::with_packs(&ids, &installed);
    // an animation (more than one frame in this cut): its frames, written out by the export
    // and read back (the window says so meanwhile)
    s.post.moving = None;
    let mut wanted = s.export.clone();
    wanted.scope = 0;
    wanted.loop_only = false;
    wanted.pad = (0, 0);
    let saved = std::mem::replace(&mut s.export, wanted);
    let frames = super::export::out_frames_of(s, true).len();
    s.export = saved;
    if frames > 1 && s.post.collecting.is_none() {
        start_frames(e, s);
    }
    let p = &mut s.post;
    p.show(&s.project.name);
    p.findings = findings;
    p.picture = Some(Arc::new((pw, ph, px)));
    p.palette = palette;
    p.brushes = brushes
        .into_iter()
        .map(|b| {
            let name = crate::shell::engine::brushes::name(&b.id);
            (b, name, true)
        })
        .collect();
}

/// Writes this cut's frames out as PNGs into a folder of their own (the export, with its
/// settings put back once they're read: [`tick`]).
fn start_frames(e: &mut Engine, s: &mut State) {
    let dir = std::env::temp_dir().join(format!("krayumi-post-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let saved = Box::new(s.export.clone());
    let x = &mut s.export;
    x.format = super::export::Format::Png;
    x.files = super::export::Files::Usual;
    x.scope = 0;
    x.loop_only = false;
    x.pad = (0, 0);
    x.size = 3; // 1080p (frames are made smaller still when posted)
    x.transparent = false;
    x.show = 0;
    x.fps = 0;
    x.one_bit = false;
    x.print = false;
    x.status = super::export::Status::Idle;
    s.post.collecting = Some(crate::shell::post_ui::Collecting {
        dir: dir.clone(),
        saved,
    });
    super::export::start(e, s, dir.join("frame.png"));
}

/// Each pass: frames written out for a post are read back (in order), and the export's
/// settings put back.
pub fn tick(s: &mut State) {
    let Some(c) = s.post.collecting.as_ref() else {
        return;
    };
    let done = match &s.export.status {
        super::export::Status::Done(_) => true,
        super::export::Status::Running { .. } | super::export::Status::Asking => false,
        _ => true,
    };
    if !done {
        return;
    }
    let dir = c.dir.clone();
    let saved = c.saved.clone();
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "png"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let frames: Vec<Arc<(u32, u32, Vec<u8>)>> = files
        .iter()
        .take(cp::MAX_FRAMES)
        .filter_map(|p| image::open(p).ok())
        .map(|i| {
            let i = i.to_rgba8();
            Arc::new((i.width(), i.height(), i.into_raw()))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    s.export = *saved;
    s.export.status = super::export::Status::Idle;
    s.export_progress = None;
    s.post.collecting = None;
    if frames.len() > 1 {
        s.post.moving = Some(cp::Moving {
            fps: s.fps.max(1),
            frames,
        });
    }
}

/// Box-filtered to at most `side` on its long side.
fn shrink_to(src: &[u8], w: u32, h: u32, side: u32) -> (u32, u32, Vec<u8>) {
    let k = w.max(h).div_ceil(side).max(1);
    if k == 1 {
        return (w, h, src[..w as usize * h as usize * 4].to_vec());
    }
    let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        for ox in 0..ow {
            let mut acc = [0u32; 4];
            let mut n = 0;
            for y in (oy * k)..((oy + 1) * k).min(h) {
                for x in (ox * k)..((ox + 1) * k).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((oy * ow + ox) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    (ow, oh, out)
}
