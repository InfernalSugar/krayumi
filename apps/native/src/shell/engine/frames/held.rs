//! The frames a dissolve holds while the whole scene plays, made off the window's thread:
//! a painter of its own (the layers as they are when Play is pressed, each frame's drawings
//! copied out of the window's painter or decoded from where they're kept), each frame
//! composited small, in the order playback needs them, and sent back one at a time. Only
//! one frame's drawings are held at once; the painter goes when it's done.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use brush::{DrawingCopy, LayerProps, Painter};

use super::super::Engine;
use super::cuts::{self, HeldPic, Source};
use crate::state::State;

/// Where a drawing's pixels come from.
enum Pixels {
    Copy(Option<DrawingCopy>),
    Kept(super::store::Job),
}

/// A frame to make: which, its pairs, its drawings' pixels (each drawing with the first
/// frame showing it), its cut's camera.
/// (and its keyframed layers' looks)
/// (and the picture's key, when it's given: fast playback's, S23-T27)
/// (and its cut's finishing, S9-T04, when playback shows it)
type HeldJob = (
    Source,
    Vec<u32>,
    Vec<(u32, Pixels)>,
    cuts::Camera,
    Vec<(u32, brush::style::Motion)>,
    Option<u64>,
    Option<ppstudio::Finish>,
);

/// Held frames being made.
pub struct Making {
    pub rx: mpsc::Receiver<(Source, Arc<HeldPic>)>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Making {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl std::fmt::Debug for Making {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Making")
    }
}

/// The longest side of a held frame (it's shown fitted to the canvas card).
pub const SIDE: u32 = 1280;

/// Starts making `want` (in that order) on another thread.
pub fn start(e: &Engine, s: &State, want: Vec<Source>) -> Option<Making> {
    let frames = want
        .into_iter()
        .map(|src| (src, cuts::pairs_at(s, src), None))
        .collect();
    start_with(e, s, frames, None)
}

/// Starts making `frames` (each its source, what it shows, and its picture's key if given),
/// in that order, on another thread, `k` times smaller than the canvas (None: at most
/// [`SIDE`]).
pub fn start_with(
    e: &Engine,
    s: &State,
    frames: Vec<(Source, Vec<u32>, Option<u64>)>,
    k: Option<u32>,
) -> Option<Making> {
    if frames.is_empty() {
        return None;
    }
    let p = &e.painter;
    let (w, h) = (p.width(), p.height());
    let k = k.unwrap_or_else(|| w.max(h).div_ceil(SIDE)).max(1);
    let layers: Vec<(u32, LayerProps, Option<DrawingCopy>)> = p
        .layers()
        .iter()
        .map(|l| {
            // (each frame's own motion, not the one on show)
            let mut props = l.props.clone();
            props.style.motion = None;
            (l.id, props, p.mask_copy(l.id))
        })
        .collect();
    // each frame: its pairs and its drawings' pixels (each drawing once, with the first frame
    // that shows it)
    let mut seen: HashSet<u32> = HashSet::new();
    let mut jobs: Vec<HeldJob> = Vec::new();
    for (src, pairs, key) in frames {
        let mut px = Vec::new();
        for d in pairs.chunks(2).map(|c| c[1]).filter(|d| *d != 0) {
            if !seen.insert(d) {
                continue;
            }
            let pix = if p.has_drawing(d) {
                Pixels::Copy(p.drawing_copy(d))
            } else {
                match e.frames.store.job(d) {
                    Some(j) => Pixels::Kept(j),
                    None => Pixels::Copy(None),
                }
            };
            px.push((d, pix));
        }
        jobs.push((
            src,
            pairs,
            px,
            cuts::camera_at(s, src.0, src.1, src.2),
            crate::shell::engine::motion::motions_in(s, (src.0, src.1), src.2),
            key,
            crate::shell::engine::finish::shows_playing(s)
                .then(|| crate::shell::engine::finish::finish_of(s, (src.0, src.1)).cloned())
                .flatten(),
        ));
    }
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let edits = p.edits();
    let roles = s.roles.clone();
    std::thread::Builder::new()
        .name("held-frames".into())
        .spawn(move || {
            lower_priority();
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(2)
                .start_handler(|_| lower_priority())
                .build()
                .ok();
            let run = || make(w, h, k, layers, jobs, &tx, &stop, (edits, &roles));
            match &pool {
                Some(p) => p.install(run),
                None => run(),
            }
            drop(pool);
            // (the drawings decoded for it are freed: their memory back to the system, not
            // kept by the allocator for the rest of the play)
            give_back();
        })
        .ok()?;
    Some(Making { rx, cancel })
}

#[allow(clippy::too_many_arguments)]
fn make(
    w: u32,
    h: u32,
    k: u32,
    layers: Vec<(u32, LayerProps, Option<DrawingCopy>)>,
    jobs: Vec<HeldJob>,
    tx: &mpsc::Sender<(Source, Arc<HeldPic>)>,
    stop: &AtomicBool,
    (edits, roles): (u64, &std::collections::BTreeMap<u32, String>),
) {
    let mut p = Painter::new(w, h);
    p.set_undo_limit(brush::UNDO_LIMIT_RANGE.start().to_owned());
    let mut ids = std::collections::HashMap::new();
    for (i, (id, props, mask)) in layers.into_iter().enumerate() {
        let lid = if i == 0 {
            p.layers()[0].id
        } else {
            p.add_layer(&props.name)
        };
        p.set_layer_props(lid, props, false);
        if let Some(m) = mask {
            p.put_mask_copy(lid, m);
        }
        ids.insert(id, lid);
    }
    p.clear_history();
    let froles = crate::shell::engine::finish::Roles::of(ids.iter().map(|(w, l)| (*l, *w)), roles);
    let pairs_all: Vec<(Source, Vec<u32>, cuts::Camera)> =
        jobs.iter().map(|j| (j.0, j.1.clone(), j.3)).collect();
    let mut held: Vec<u32> = Vec::new();
    // the bottom layers alike from frame to frame, composited once
    let mut keep = brush::FrameKeep::new();
    for (i, (src, pairs, px, camera, motion, given, fin)) in jobs.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        for (d, pix) in px {
            let copy = match pix {
                Pixels::Copy(c) => c,
                Pixels::Kept(j) => {
                    Some(DrawingCopy::from_decoded(j.decode())).filter(|c| !c.is_empty())
                }
            };
            if let Some(c) = copy {
                p.put_drawing_copy(d, c);
                keep.forget_drawing(d);
                held.push(d);
            }
        }
        let local: Vec<u32> = pairs
            .chunks(2)
            .filter_map(|c| Some([*ids.get(&c[0])?, c[1]]))
            .flatten()
            .collect();
        let moved: Vec<(u32, brush::style::Motion)> = motion
            .iter()
            .filter_map(|(l, m)| Some((*ids.get(l)?, *m)))
            .collect();
        let mut rgba = p.render_frame_kept(&mut keep, &local, k, &[], &moved);
        let (pw, ph) = p.frame_size(k);
        // finished as the cut says (S9-T04): the canvas's part, then the camera's frame's
        if let Some(f) = &fin {
            rgba = crate::shell::engine::finish::canvas_stage(
                rgba,
                (pw, ph),
                k,
                f,
                &froles,
                false,
                &|hidden| p.render_frame_alpha_moved(&local, k, hidden, &moved),
            );
            crate::shell::engine::finish::in_camera(
                &mut rgba,
                (pw, ph),
                k,
                [camera.x, camera.y, camera.w, camera.h],
                f,
                src.2,
            );
        }
        let key = given.unwrap_or_else(|| {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            (src, edits).hash(&mut hs);
            format!("{fin:?}").hash(&mut hs);
            // (keys changed: another picture)
            for (l, m) in &motion {
                (l, m.opacity.to_bits(), m.dx.to_bits(), m.dy.to_bits()).hash(&mut hs);
                (m.scale.to_bits(), m.angle.to_bits()).hash(&mut hs);
            }
            hs.finish()
        });
        let pic = Arc::new(HeldPic {
            key,
            w: pw,
            h: ph,
            rgba,
            camera,
        });
        if tx.send((src, pic)).is_err() {
            return;
        }
        // (drawings no later frame shows: let go)
        let later: Vec<(Source, Vec<u32>, cuts::Camera)> = pairs_all[i + 1..].to_vec();
        held.retain(|d| {
            let wanted = later.iter().any(|j| j.1.chunks(2).any(|c| c[1] == *d));
            if !wanted {
                let _ = p.take_drawing_copy(*d);
                keep.forget_drawing(*d);
            }
            wanted
        });
    }
}

/// Freed memory back to the system (glibc keeps what's freed for later otherwise).
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: glibc's own call; it only releases free memory
    unsafe {
        libc::malloc_trim(0);
    }
}

/// This thread runs below the window's.
fn lower_priority() {
    crate::priority::lower_this_thread(krayumi_export::BACKGROUND_NICE);
}
