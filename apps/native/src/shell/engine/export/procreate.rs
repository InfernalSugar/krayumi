//! File › Save a copy as Procreate…: the project as a .procreate (`krayumi_export::
//! procreate_write`), on a thread of its own. One frame: its layers and groups as they are.
//! An animation (the cut has more than one frame): each frame a group of its layers' drawings
//! for Procreate's Animation Assist, held as long as it shows (frames that repeat the one
//! before are one frame, held), at the project's frame rate.

use std::path::PathBuf;
use std::sync::mpsc;

use krayumi_export::procreate_write::{WriteAnimation, WriteDoc, WriteItem, WriteLayer};

use super::psd::{Doc, copy_layers};
use super::worker::Source;
use super::{Plan, PlanFrame};
use crate::shell::engine::Engine;
use crate::state::State;

/// The layers showing as written items (bottom first); with `groups`, in their folders
/// (nested ones in their outermost: Procreate keeps groups one deep); `held` on each layer.
fn items(doc: &Doc, groups: bool, held: u32) -> Vec<WriteItem> {
    let mut out: Vec<WriteItem> = Vec::new();
    // (the outermost group each layer is in)
    let top = |mut g: u32| -> u32 {
        for _ in 0..64 {
            match doc.groups().iter().find(|x| x.id == g) {
                Some(x) if x.parent != 0 => g = x.parent,
                _ => break,
            }
        }
        g
    };
    for (i, _, name) in doc.paint_layers() {
        let (props, g, mask) = doc.layer_meta(i);
        let (rgba, _, _) = doc.layer_pixels(i, None);
        let l = WriteItem::Layer(WriteLayer {
            name,
            rgba,
            opacity: props.opacity,
            blend: props.blend.as_str().into(),
            hidden: !props.visible,
            clip: props.clip,
            alpha_lock: props.alpha_lock,
            mask,
            held,
        });
        let g = if groups { top(g) } else { 0 };
        match (g, out.last_mut()) {
            (0, _) => out.push(l),
            (g, Some(WriteItem::Group { children, held, .. })) if *held == g => children.push(l),
            (g, _) => {
                let info = doc.groups().iter().find(|x| x.id == g);
                out.push(WriteItem::Group {
                    name: info.map_or("Group".into(), |x| x.name.clone()),
                    opacity: info.map_or(1.0, |x| x.opacity),
                    hidden: info.is_some_and(|x| !x.visible),
                    // (the group's id, kept here while the list is made: set to 0 below)
                    held: g,
                    children: vec![l],
                });
            }
        }
    }
    for it in out.iter_mut() {
        if let WriteItem::Group { held: h, .. } = it {
            *h = 0;
        }
    }
    out
}

/// A small PNG of the picture, for the file's preview.
fn thumbnail(rgba: &[u8], (w, h): (u32, u32)) -> Vec<u8> {
    let Some(img) = image::RgbaImage::from_raw(w, h, rgba.to_vec()) else {
        return Vec::new();
    };
    let k = (512.0 / w.max(h) as f32).min(1.0);
    let small = image::imageops::thumbnail(
        &img,
        ((w as f32 * k) as u32).max(1),
        ((h as f32 * k) as u32).max(1),
    );
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = small.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// Starts writing the project to `path` (.procreate); the result comes back once.
pub fn start(e: &Engine, s: &State, path: PathBuf) -> mpsc::Receiver<Result<PathBuf, String>> {
    let p = &e.painter;
    let mut layers = copy_layers(e, &[]);
    layers.dpi = s.print_dpi.map(f64::from);
    let dpi = s.dpi();
    // the frames: the cut's, held as they show; or the frame showing
    let frames: Vec<PlanFrame> = if s.frames > 1 {
        Plan::new(s, 0, s.frames - 1).frames
    } else {
        let mut pairs = Vec::new();
        for l in p.layers() {
            pairs.extend([l.id, p.layer_drawing(l.id)]);
        }
        vec![PlanFrame {
            pairs,
            repeat: 1,
            ..Default::default()
        }]
    };
    let animated = frames.len() > 1 || s.frames > 1;
    // (every frame's layers are held whole while the file is made: a cut too long for that
    // is refused, not written half)
    let paint = p
        .layers()
        .iter()
        .filter(|l| l.props.adjust.is_none())
        .count() as u64;
    let need = frames.len() as u64 * paint.max(1) * p.width() as u64 * p.height() as u64 * 4;
    if need > 6 << 30 {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(Err(format!(
            "the animation is too long for one Procreate file here ({} frames of {} layers): export part of it",
            frames.len(),
            paint
        )));
        return rx;
    }
    let mut drawings: Vec<(u32, Source)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for f in &frames {
        for d in f.pairs.chunks(2).map(|c| c[1]).filter(|d| *d != 0) {
            if !seen.insert(d) {
                continue;
            }
            let src = if p.has_drawing(d) {
                p.drawing_copy(d).map(|c| Source::Copy(Some(c)))
            } else {
                e.frames.store.job(d).map(Source::Kept)
            };
            if let Some(src) = src {
                drawings.push((d, src));
            }
        }
    }
    let fps = s.fps.max(1);
    let name = s.project.name.clone();
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("export-procreate".into())
        .spawn(move || {
            let r = (|| -> Result<PathBuf, String> {
                let mut doc = Doc::new(layers);
                for (d, src) in drawings {
                    if let Some(c) = src.pixels(None) {
                        doc.put(d, c);
                    }
                }
                let size = doc.size();
                let mut items = Vec::new();
                let mut composite = Vec::new();
                if animated {
                    for (k, f) in frames.iter().enumerate() {
                        doc.show(&f.pairs);
                        if k == 0 {
                            composite = doc.composite();
                        }
                        items.push(WriteItem::Group {
                            name: format!("Frame {}", k + 1),
                            opacity: 1.0,
                            hidden: false,
                            held: f.repeat.max(1) - 1,
                            children: self::items(&doc, false, 0),
                        });
                    }
                } else {
                    doc.show(&frames[0].pairs);
                    composite = doc.composite();
                    items = self::items(&doc, true, 0);
                }
                let bytes = krayumi_export::procreate_write::write_procreate(&WriteDoc {
                    width: size.0,
                    height: size.1,
                    dpi,
                    name,
                    items,
                    thumbnail_png: thumbnail(&composite, size),
                    composite,
                    background: [1.0, 1.0, 1.0],
                    background_hidden: true,
                    animation: animated.then_some(WriteAnimation {
                        fps,
                        onion_frames: 1,
                        onion_opacity: 0.5,
                        playback: 1,
                    }),
                })?;
                crate::paths::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
                Ok(path)
            })();
            let _ = tx.send(r);
        });
    if let Err(err) = spawned {
        let (tx, rx2) = mpsc::channel();
        let _ = tx.send(Err(err.to_string()));
        return rx2;
    }
    rx
}
