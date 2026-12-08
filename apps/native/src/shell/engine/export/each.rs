//! Exports written a file at a time, as the current app's "PSD per frame" and "PNG per
//! layer": a layered Photoshop file for each output frame, or each layer's frames as a PNG
//! sequence of its own (`name_Layer_0001.png`), through each cut's camera at the file's size.
//!
//! The window hands the writer's thread the layers once, then each frame's drawings a few
//! frames ahead of what's written (memory copies of their tiles); the thread shows each frame
//! in a painter of its own, writes its files (a frame held longer: the same file again), and
//! lets go of the drawings no later frame shows.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;

use super::Plan;
use super::psd::{Doc, Layers, Place};
use crate::shell::engine::Engine;

/// Which files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// a Photoshop file a frame
    Psd,
    /// a PNG sequence a layer
    Layers,
}

/// How many frames the window hands over ahead of what's written.
const AHEAD: u32 = 3;

/// From the window to the writer, in order.
enum Msg {
    /// a drawing: copied from the window's painter, or kept compressed out of it (decoded
    /// on the writer's thread)
    Drawing(u32, super::worker::Source),
    Frame {
        pairs: Vec<u32>,
        repeat: u32,
        cam: [f64; 4],
        forget: Vec<u32>,
    },
}

/// A file-a-time export under way.
pub struct EachRun {
    tx: Option<mpsc::Sender<Msg>>,
    /// the frames still to hand over (plan frames), and each drawing's last plan frame
    queue: VecDeque<usize>,
    plan: Plan,
    last_use: HashMap<u32, usize>,
    sent_drawings: std::collections::HashSet<u32>,
    /// plan frames handed over, output frames written
    handed: u32,
    pub written: Arc<AtomicU32>,
    pub cancel: Arc<AtomicBool>,
    pub done: mpsc::Receiver<Result<PathBuf, String>>,
    pub total: u32,
}

/// A file's name: `stem_0001.ext`, or `stem_Part_0001.ext` (at least 4 digits, more for a
/// long export), as the current app's `frameFile`.
pub fn frame_file(stem: &Path, n: u32, total: u32, ext: &str, part: &str) -> PathBuf {
    let digits = 4.max(total.to_string().len());
    let safe: String = part
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let safe = safe.trim();
    let base = stem
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = if safe.is_empty() {
        format!("{base}_{n:0digits$}.{ext}")
    } else {
        format!("{base}_{safe}_{n:0digits$}.{ext}")
    };
    stem.with_file_name(name)
}

/// The path without a `.psd` or `.png` ending: what the files are named from.
pub fn stem_of(path: &Path) -> PathBuf {
    match path.extension().and_then(|x| x.to_str()) {
        Some(x) if x.eq_ignore_ascii_case("psd") || x.eq_ignore_ascii_case("png") => {
            path.with_extension("")
        }
        _ => path.to_path_buf(),
    }
}

/// Starts writing `plan`'s frames as `kind` files named from `path`, `out` big; `hidden`
/// layers left out (a stage's pass).
#[allow(clippy::too_many_arguments)]
pub fn start(
    e: &Engine,
    kind: Kind,
    path: &Path,
    plan: Plan,
    out: (u32, u32),
    transparent: bool,
    hidden: &[u32],
    meta: Vec<(String, String)>,
    dpi: Option<f64>,
) -> EachRun {
    let mut layers: Layers = super::psd::copy_layers(e, hidden);
    layers.dpi = dpi;
    let total = plan.total();
    let mut last_use = HashMap::new();
    for (i, f) in plan.frames.iter().enumerate() {
        for d in f.pairs.chunks(2).map(|c| c[1]).filter(|d| *d != 0) {
            last_use.insert(d, i);
        }
    }
    // a file a layer: only layers with something on a frame exported, not left out
    let used: Vec<u32> = plan
        .frames
        .iter()
        .flat_map(|f| f.pairs.chunks(2).filter(|c| c[1] != 0).map(|c| c[0]))
        .filter(|l| !hidden.contains(l))
        .collect();
    let (tx, rx) = mpsc::channel::<Msg>();
    let (done_tx, done) = mpsc::channel();
    let written = Arc::new(AtomicU32::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let stem = stem_of(path);
    let (w2, c2) = (written.clone(), cancel.clone());
    let spawned = std::thread::Builder::new()
        .name("export-each".into())
        .spawn(move || {
            let r = write_all(
                kind,
                &stem,
                layers,
                &rx,
                (out, transparent, total),
                &used,
                &meta,
                &w2,
                &c2,
            );
            let _ = done_tx.send(r);
        });
    let tx = match spawned {
        Ok(_) => Some(tx),
        Err(_) => None,
    };
    EachRun {
        tx,
        queue: (0..plan.frames.len()).collect(),
        plan,
        last_use,
        sent_drawings: Default::default(),
        handed: 0,
        written,
        cancel,
        done,
        total,
    }
}

impl EachRun {
    /// Hands the writer the next frames (and their drawings) while it's fewer than
    /// [`AHEAD`] frames behind.
    pub fn feed(&mut self, e: &Engine) {
        let Some(tx) = &self.tx else { return };
        // (not while a stroke or a move is half done: the drawing isn't what it'll be)
        if e.is_stroking() || e.float.is_some() || e.painter.transforming() {
            return;
        }
        let written_frames = self.frames_written();
        while self.handed < written_frames + AHEAD {
            let Some(i) = self.queue.pop_front() else {
                // (all handed over: the channel closes, the writer finishes)
                self.tx = None;
                return;
            };
            let f = &self.plan.frames[i];
            for d in f.pairs.chunks(2).map(|c| c[1]).filter(|d| *d != 0) {
                if !self.sent_drawings.insert(d) {
                    continue;
                }
                // (one put away compressed: the writer decodes it)
                let src = if e.painter.has_drawing(d) {
                    e.painter
                        .drawing_copy(d)
                        .map(|c| super::worker::Source::Copy(Some(c)))
                } else {
                    e.frames.store.job(d).map(super::worker::Source::Kept)
                };
                if let Some(src) = src {
                    let _ = tx.send(Msg::Drawing(d, src));
                }
            }
            let forget: Vec<u32> = f
                .pairs
                .chunks(2)
                .map(|c| c[1])
                .filter(|d| *d != 0 && self.last_use.get(d) == Some(&i))
                .collect();
            let cam = self.plan.cameras.get(f.cam).copied().unwrap_or([
                0.0,
                0.0,
                e.painter.width() as f64,
                e.painter.height() as f64,
            ]);
            let _ = tx.send(Msg::Frame {
                pairs: f.pairs.clone(),
                repeat: f.repeat,
                cam,
                forget,
            });
            self.handed += 1;
        }
    }

    /// Plan frames written so far (from output frames written).
    fn frames_written(&self) -> u32 {
        let mut out = self.written.load(Ordering::Relaxed);
        let mut n = 0;
        for f in &self.plan.frames {
            if out < f.repeat {
                break;
            }
            out -= f.repeat;
            n += 1;
        }
        n
    }
}

#[allow(clippy::too_many_arguments)]
fn write_all(
    kind: Kind,
    stem: &Path,
    layers: Layers,
    rx: &mpsc::Receiver<Msg>,
    (out, transparent, total): ((u32, u32), bool, u32),
    used: &[u32],
    meta: &[(String, String)],
    written: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let mut doc = Doc::new(layers);
    let layer_files: Vec<(usize, u32, String)> = doc
        .paint_layers()
        .into_iter()
        .filter(|(_, id, _)| used.contains(id))
        .collect();
    let mut n = 0u32;
    let mut last = PathBuf::new();
    while let Ok(m) = rx.recv() {
        if cancel.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        let (pairs, repeat, cam, forget) = match m {
            Msg::Drawing(d, src) => {
                if let Some(c) = src.pixels(None) {
                    doc.put(d, c);
                }
                continue;
            }
            Msg::Frame {
                pairs,
                repeat,
                cam,
                forget,
            } => (pairs, repeat, cam, forget),
        };
        doc.show(&pairs);
        let place = Some(Place {
            cam,
            out,
            transparent,
        });
        // the files of this frame, written for its first output frame and copied for the
        // rest it's held for
        let first = n + 1;
        let mut made: Vec<(PathBuf, String, &'static str)> = Vec::new();
        match kind {
            Kind::Psd => {
                let p = frame_file(stem, first, total, "psd", "");
                let r = std::fs::File::create(&p)
                    .map_err(|e| e.to_string())
                    .and_then(|f| doc.write_psd(std::io::BufWriter::new(f), place));
                if let Err(err) = r {
                    // (no half-written file left behind)
                    let _ = std::fs::remove_file(&p);
                    return Err(err);
                }
                made.push((p, String::new(), "psd"));
            }
            Kind::Layers => {
                for (i, _, name) in &layer_files {
                    let (px, w, h) = doc.layer_pixels(*i, place);
                    let p = frame_file(stem, first, total, "png", name);
                    if let Err(err) = krayumi_export::write_png(&p, &px, w, h, meta, doc.space) {
                        let _ = std::fs::remove_file(&p);
                        return Err(err);
                    }
                    made.push((p, name.clone(), "png"));
                }
            }
        }
        for k in 1..repeat {
            for (p, part, ext) in &made {
                let to = frame_file(stem, first + k, total, ext, part);
                std::fs::copy(p, &to).map_err(|e| e.to_string())?;
                last = to;
            }
        }
        if repeat <= 1
            && let Some((p, ..)) = made.last()
        {
            last = p.clone();
        }
        n += repeat;
        written.store(n, Ordering::Relaxed);
        for d in forget {
            doc.forget(d);
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(String::new());
    }
    if n == 0 {
        return Err("Nothing to export.".into());
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_named_as_the_current_app_names_them() {
        let stem = Path::new("/x/Walk cycle");
        assert_eq!(
            frame_file(stem, 7, 120, "psd", ""),
            Path::new("/x/Walk cycle_0007.psd")
        );
        assert_eq!(
            frame_file(stem, 7, 12000, "png", "Line: art"),
            Path::new("/x/Walk cycle_Line- art_00007.png")
        );
        assert_eq!(stem_of(Path::new("/x/a.PSD")), Path::new("/x/a"));
        assert_eq!(stem_of(Path::new("/x/a.mov")), Path::new("/x/a.mov"));
    }
}
