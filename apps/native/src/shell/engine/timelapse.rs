//! The timelapse, as the current app records it (`timelapse.ts`): a small picture of the
//! drawing after every change (once it has settled: not in the middle of a stroke or a
//! drag), kept with the project (`timelapse/<n>.jpg`, the manifest's times) after the
//! pictures the file already had; played as a film of the drawing being made.
//!
//! The picture is taken from the painter's own composite, shrunk on every core to at most
//! [`SAVED_MAX`] on its long side, and made a JPEG off the window's thread.

use std::sync::mpsc;

use rayon::prelude::*;

use super::Engine;
use crate::state::State;

/// The pictures' long side at most (the current app's saved size).
pub const SAVED_MAX: u32 = 540;
/// How long the drawing rests before its picture is taken.
pub const REST: std::time::Duration = std::time::Duration::from_millis(800);

/// Past this many pictures taken here, every other one is dropped (the film keeps its
/// whole length), as the current app thins them.
pub const FRAME_CAP: usize = 1200;

/// A picture: when it was taken (ms since 1970), its JPEG, its size.
#[derive(Debug, Clone)]
pub struct Picture {
    pub t: u64,
    pub jpeg: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

#[derive(Default)]
pub struct Timelapse {
    /// the pictures the project's file has (their times; read from it when needed)
    pub in_file: Vec<u64>,
    /// the pictures taken here since
    pub taken: Vec<Picture>,
    /// the painter's edits at the last picture (a change since: one is due)
    last_edits: Option<u64>,
    /// the painter's edits last seen, and when they changed
    seen: u64,
    changed_at: Option<std::time::Instant>,
    /// pictures being made JPEGs
    rx: Option<mpsc::Receiver<Picture>>,
    tx: Option<mpsc::Sender<Picture>>,
}

impl Timelapse {
    /// How many pictures in all.
    pub fn len(&self) -> usize {
        self.in_file.len() + self.taken.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Another document: its pictures are its file's.
    pub fn opened(&mut self, times: Vec<u64>) {
        self.in_file = times;
        self.taken.clear();
        self.last_edits = None;
        self.changed_at = None;
    }

    /// A save wrote the pictures taken at these times: they're in the file now (those
    /// taken since stay for the next).
    pub fn saved(&mut self, times: &[u64]) {
        let (wrote, rest): (Vec<Picture>, Vec<Picture>) =
            self.taken.drain(..).partition(|p| times.contains(&p.t));
        self.in_file.extend(wrote.iter().map(|p| p.t));
        self.taken = rest;
    }
}

/// `rgba` (`w`×`h`) shrunk to at most `max` on its long side over white paper, box-filtered
/// on every core: straight RGB, its size.
pub fn shrink(rgba: &[u8], w: u32, h: u32, max: u32) -> (Vec<u8>, u32, u32) {
    let k = (max as f32 / w.max(h) as f32).min(1.0);
    let (ow, oh) = (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    );
    let mut out = vec![0u8; (ow * oh * 3) as usize];
    out.par_chunks_mut((ow * 3) as usize)
        .enumerate()
        .for_each(|(oy, row)| {
            let y0 = (oy as u64 * h as u64 / oh as u64) as u32;
            let y1 = (((oy as u64 + 1) * h as u64 / oh as u64) as u32)
                .max(y0 + 1)
                .min(h);
            for ox in 0..ow {
                let x0 = (ox as u64 * w as u64 / ow as u64) as u32;
                let x1 = (((ox as u64 + 1) * w as u64 / ow as u64) as u32)
                    .max(x0 + 1)
                    .min(w);
                let mut acc = [0u32; 3];
                let mut n = 0u32;
                for y in y0..y1 {
                    let base = (y * w) as usize * 4;
                    for x in x0..x1 {
                        let p = &rgba[base + x as usize * 4..base + x as usize * 4 + 4];
                        // over white paper (as the current app's pictures are)
                        let a = p[3] as u32;
                        for c in 0..3 {
                            acc[c] += (p[c] as u32 * a + 255 * (255 - a)) / 255;
                        }
                        n += 1;
                    }
                }
                let i = ox as usize * 3;
                for c in 0..3 {
                    row[i + c] = (acc[c] / n.max(1)) as u8;
                }
            }
        });
    (out, ow, oh)
}

/// The drawing as it looks now, at most [`SAVED_MAX`] on its long side over white paper
/// (RGB, its size): the painter's own picture shrunk (it must be caught up: see [`tick`]).
pub fn picture(p: &brush::Painter) -> (Vec<u8>, u32, u32) {
    shrink(p.rgba(), p.width(), p.height(), SAVED_MAX)
}

/// Each frame: after a change that has settled, a picture of the drawing (while recording).
/// Pictures made JPEGs are kept.
pub fn tick(e: &mut Engine, s: &State) {
    if let Some(rx) = &e.timelapse.rx {
        while let Ok(p) = rx.try_recv() {
            e.timelapse.taken.push(p);
        }
        // (thinned as the current app thins them, all the pictures counted; not while a
        // save is writing those it took)
        if e.timelapse.len() > FRAME_CAP && e.timelapse.taken.len() > 2 && !e.files.is_saving() {
            let n = e.timelapse.taken.len();
            let mut i = 0;
            e.timelapse.taken.retain(|_| {
                let keep = i % 2 == 0 || i == n - 1;
                i += 1;
                keep
            });
        }
    }
    let edits = e.painter.edits();
    let Some(last) = e.timelapse.last_edits else {
        // (what the project opened with isn't a change)
        e.timelapse.last_edits = Some(edits);
        return;
    };
    // (the picture once the drawing has rested a moment: making it at 4K takes a tenth of a
    // second or so, not to be had between strokes)
    if e.timelapse.seen != edits {
        e.timelapse.seen = edits;
        e.timelapse.changed_at = Some(std::time::Instant::now());
    }
    if edits == last {
        return;
    }
    if !s.tooling.timelapse {
        // (not recording: this change has no picture)
        e.timelapse.last_edits = Some(edits);
        return;
    }
    let rested = e.timelapse.changed_at.is_some_and(|t| t.elapsed() >= REST);
    if !rested || e.is_stroking() {
        return;
    }
    if e.painter.transforming() || e.painter.text_layer() != 0 || s.adjust.is_some() {
        // (something still being decided: asked again in a while)
        e.timelapse.changed_at = Some(std::time::Instant::now());
        return;
    }
    // (the painter's own picture caught up while the window rests, a slice a tick: then
    // the picture costs only its shrinking, a few ms at 4K)
    if e.painter.stale_tiles() > 0 || e.painter.styles_pending() {
        return;
    }
    e.timelapse.last_edits = Some(edits);
    let (rgb, ow, oh) = picture(&e.painter);
    if e.timelapse.tx.is_none() {
        let (tx, rx) = mpsc::channel();
        e.timelapse.tx = Some(tx);
        e.timelapse.rx = Some(rx);
    }
    let Some(tx) = e.timelapse.tx.clone() else {
        return;
    };
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    rayon::spawn(move || {
        let mut jpeg = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75);
        if image::ImageEncoder::write_image(enc, &rgb, ow, oh, image::ExtendedColorType::Rgb8)
            .is_ok()
        {
            let _ = tx.send(Picture {
                t,
                jpeg,
                w: ow,
                h: oh,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_over_paper() {
        // 4×2, the left half black, the right half see-through
        let mut px = vec![0u8; 4 * 2 * 4];
        for y in 0..2 {
            for x in 0..2 {
                px[(y * 4 + x) * 4 + 3] = 255;
            }
        }
        let (out, w, h) = shrink(&px, 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [0, 0, 0, 255, 255, 255]);
        let (_, w, h) = shrink(&px, 4, 2, 540);
        assert_eq!((w, h), (4, 2), "never bigger");
    }
}

#[cfg(test)]
mod timing {
    /// The picture's cost on the window's thread at 4K, 10 layers painted (run in release,
    /// `--ignored`).
    #[test]
    #[ignore]
    fn capture_at_4k() {
        let mut p = brush::Painter::new(3840, 2160);
        let px: Vec<u8> = (0..3840u32 * 2160 * 4).map(|i| (i % 251) as u8).collect();
        for _ in 0..9 {
            p.add_layer_silent("x");
        }
        // (each layer painted all over: every tile there)
        let ids: Vec<u32> = p.layers().iter().map(|l| l.id).collect();
        let cover = vec![200u8; 3840 * 2160];
        for (k, id) in ids.into_iter().enumerate() {
            p.set_active_layer(id);
            p.fill_mask(&cover, [k as u8 * 20, 90, 200 - k as u8 * 10], 0.5);
        }
        p.flush();
        let _ = px;
        let mut best = f64::MAX;
        for _ in 0..10 {
            let t = std::time::Instant::now();
            let _ = super::picture(&p);
            best = best.min(t.elapsed().as_secs_f64() * 1e3);
        }
        eprintln!("4K picture (10 layers): {best:.2} ms (best of 10)");
    }
}

/// When [`tick`] next has a picture to take: once the drawing has rested.
pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    let t = e.timelapse.changed_at?;
    let due = t + REST;
    let waiting = e
        .timelapse
        .last_edits
        .is_some_and(|l| l != e.painter.edits());
    // (once due, the painter's catching up wakes the window until it can be taken)
    (waiting && due > std::time::Instant::now()).then_some(due)
}
