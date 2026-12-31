//! Linked pictures in the app (File › Place linked picture…): a picture placed in the
//! middle of the canvas on a new layer, kept linked to its file. Every couple of seconds the
//! files are looked at; one changed on disk is read again (off the window's thread) and
//! drawn in the same place, fitted to the same box. Its description (`LayerProps::link`) is
//! `{"path", "modified" (ms), "x", "y", "w", "h"}`.
//!
//! A layered file (Photoshop, Clip Studio, Krita, Procreate) comes in as its layers, each a
//! layer here in a group named after the file, each linked: `"layer"` in its description is
//! which one (its groups' names and its own, and which of those of the same name), `"look"`
//! a fingerprint of its pixels as read. Read again, each of its layers that changed is
//! redrawn: only its pixels, in the drawing it came in as (a rig's own drawing, for a
//! rigged one), so its place in the stack, its bones and its keys stay as they were. A
//! layer that's gone from the file stays as it is here, and a new one is added on top. All
//! of it is one undo step, and every layer is an ordinary one to paint on.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{Value, json};

use super::Engine;
use super::files::listing::Pending;
use crate::state::State;

/// How often the linked files are looked at.
const EVERY: Duration = Duration::from_secs(2);
/// File › Place linked picture…
pub const PLACE: &str = "Place linked picture…";

/// A link: the file, when it was last changed as read, and the box its picture is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub path: PathBuf,
    pub modified: u64,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// a layered file's layer: which, and its pixels' fingerprint
    pub layer: Option<(String, String)>,
}

impl Link {
    pub fn spec(&self) -> String {
        let mut v = json!({
            "path": self.path.to_string_lossy(),
            "modified": self.modified,
            "x": self.x, "y": self.y, "w": self.w, "h": self.h,
        });
        if let Some((layer, look)) = &self.layer {
            v["layer"] = json!(layer);
            v["look"] = json!(look);
        }
        v.to_string()
    }

    pub fn parse(spec: &str) -> Option<Link> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let int = |k: &str| v.get(k).and_then(Value::as_i64);
        Some(Link {
            path: PathBuf::from(v.get("path")?.as_str()?),
            modified: v.get("modified").and_then(Value::as_u64).unwrap_or(0),
            x: int("x")? as i32,
            y: int("y")? as i32,
            w: u32::try_from(int("w")?).ok().filter(|w| *w > 0)?,
            h: u32::try_from(int("h")?).ok().filter(|h| *h > 0)?,
            layer: v.get("layer").and_then(Value::as_str).map(|l| {
                let look = v.get("look").and_then(Value::as_str).unwrap_or_default();
                (l.to_string(), look.to_string())
            }),
        })
    }
}

/// When a file last changed (ms since 1970; None: not there).
pub fn modified(path: &Path) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// A picture read for a link: straight RGBA8, fitted inside `w`×`h` (its own size if it
/// fits), and when its file changed.
type Read = Result<(u32, u32, Vec<u8>, u64), String>;

fn read(path: &Path, w: u32, h: u32) -> Read {
    let when = modified(path).ok_or_else(|| "the file is gone".to_string())?;
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let img = if img.width() > w || img.height() > h {
        img.resize(w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw(), when))
}

/// What's being read: a new placing, or a layer's file again.
pub enum Reading {
    Place(PathBuf, Pending<Read>),
    Again(u32, Link, Pending<Read>),
    PlaceLayers(PathBuf, Pending<ReadLayers>),
    LayersAgain(PathBuf, Pending<ReadLayers>),
}

/// Whether a layer's link is to a whole picture (not to a layer of a layered file; none:
/// no).
pub fn is_whole(link: &str) -> bool {
    Link::parse(link).is_some_and(|l| l.layer.is_none())
}

/// Whether a file's one of layers, placed layer by layer.
pub fn is_layered(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| LAYERED.contains(&x.to_ascii_lowercase().as_str()))
}

/// The layered files that can be linked.
pub const LAYERED: [&str; 5] = ["psd", "psb", "clip", "kra", "procreate"];

/// A layered file's layer, ready for the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct FileLayer {
    /// which it is: its groups' names and its own, and which of those of that name
    pub key: String,
    pub name: String,
    /// canvas-sized straight RGBA8 (its mask cut out of it)
    pub rgba: Vec<u8>,
    pub look: String,
    pub opacity: f32,
    pub blend: String,
    pub visible: bool,
    pub clip: bool,
}

/// A layered file read: its layers from the bottom, the box its picture is in, when it
/// changed, and what didn't come in as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct FileLayers {
    pub layers: Vec<FileLayer>,
    pub at: (i32, i32, u32, u32),
    pub when: u64,
    pub notes: Vec<String>,
}

type ReadLayers = Result<FileLayers, String>;

/// Reads a layered file's layers for a `cw` × `ch` canvas (fitted inside it, centred).
pub fn read_layers(path: &Path, cw: u32, ch: u32) -> ReadLayers {
    use krayumi_export as x;
    let when = modified(path).ok_or_else(|| "the file is gone".to_string())?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let r = match ext.as_str() {
        "kra" => x::kra_read::read_kra(&bytes),
        "procreate" => x::procreate_read::read_procreate(&bytes),
        "clip" => x::clip_read::read_clip(&bytes),
        _ => x::psd_read::read_psd(&bytes),
    }?;
    // (still being saved: read again when it's whole)
    if modified(path) != Some(when) {
        return Err("the file is being saved".into());
    }
    let mut out = layers_of(&r, cw, ch);
    out.when = when;
    if out.layers.is_empty() {
        return Err("it has no layers with paint".into());
    }
    Ok(out)
}

/// A read file's painted layers on a `cw` × `ch` canvas.
pub fn layers_of(r: &krayumi_export::psd_read::ReadPsd, cw: u32, ch: u32) -> FileLayers {
    let k = (cw as f32 / r.width as f32)
        .min(ch as f32 / r.height as f32)
        .min(1.0);
    let (w, h) = (
        ((r.width as f32 * k).round() as u32).clamp(1, cw),
        ((r.height as f32 * k).round() as u32).clamp(1, ch),
    );
    let (x, y) = (((cw - w) / 2) as i32, ((ch - h) / 2) as i32);
    let mut notes = r.notes.clone();
    let mut seen: std::collections::BTreeMap<String, u32> = Default::default();
    let mut layers = Vec::new();
    for l in &r.layers {
        if l.adjust.is_some() {
            notes.push(format!("“{}” is an adjustment layer: left out.", l.name));
            continue;
        }
        // its groups, from the outermost: their names, and what they do to it
        let (mut path, mut opacity, mut visible) = (vec![l.name.clone()], l.opacity, l.visible);
        let mut g = l.group;
        for _ in 0..r.groups.len() {
            let Some(gr) = g.checked_sub(1).and_then(|i| r.groups.get(i)) else {
                break;
            };
            path.push(gr.name.clone());
            opacity *= gr.opacity;
            visible &= gr.visible;
            g = gr.parent;
        }
        path.reverse();
        let named = path.join("/");
        let n = seen.entry(named.clone()).or_insert(0);
        *n += 1;
        let key = format!("{named}#{n}");
        let want = (r.width * r.height * 4) as usize;
        if l.rgba.len() != want {
            continue;
        }
        let mut px = l.rgba.clone();
        if let Some(m) = l.mask.as_ref().filter(|m| m.len() * 4 == want) {
            for (p, m) in px.as_chunks_mut::<4>().0.iter_mut().zip(m) {
                p[3] = (p[3] as u32 * *m as u32 / 255) as u8;
            }
        }
        let rgba = on_canvas(px, (r.width, r.height), (w, h), (x, y), (cw, ch));
        let look = blake3::hash(&rgba).to_hex()[..16].to_string();
        layers.push(FileLayer {
            key,
            name: l.name.chars().take(60).collect(),
            rgba,
            look,
            opacity: opacity.clamp(0.0, 1.0),
            blend: l.blend.clone(),
            visible,
            clip: l.clip,
        });
    }
    FileLayers {
        layers,
        at: (x, y, w, h),
        when: 0,
        notes,
    }
}

/// A picture (straight RGBA8) made `to` big and laid at `at` on an empty canvas.
fn on_canvas(
    px: Vec<u8>,
    from: (u32, u32),
    to: (u32, u32),
    at: (i32, i32),
    canvas: (u32, u32),
) -> Vec<u8> {
    let px = if from == to {
        px
    } else {
        // (premultiplied while it's made smaller, so see-through edges don't darken)
        let mut pre = px;
        for p in pre.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c as u32 * a / 255) as u8;
            }
        }
        let Some(img) = image::RgbaImage::from_raw(from.0, from.1, pre) else {
            return vec![0; (canvas.0 * canvas.1 * 4) as usize];
        };
        let mut small =
            image::imageops::resize(&img, to.0, to.1, image::imageops::FilterType::Triangle)
                .into_raw();
        for p in small.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c as u32 * 255).checked_div(a).unwrap_or(0).min(255) as u8;
            }
        }
        small
    };
    if to == canvas {
        return px;
    }
    let mut out = vec![0u8; (canvas.0 * canvas.1 * 4) as usize];
    let row = to.0 as usize * 4;
    for (j, line) in px.chunks_exact(row).enumerate() {
        let o = ((at.1 as usize + j) * canvas.0 as usize + at.0 as usize) * 4;
        out[o..o + row].copy_from_slice(line);
    }
    out
}

/// Adds a file's layers above the active one, each linked. The new layers' ids, bottom up.
fn add_layers(
    e: &mut Engine,
    s: &mut State,
    path: &Path,
    all: &FileLayers,
    only: &[usize],
) -> Vec<u32> {
    let mut ids = Vec::new();
    let (cw, ch) = (e.painter.width(), e.painter.height());
    for &i in only {
        let l = &all.layers[i];
        let link = Link {
            path: path.to_path_buf(),
            modified: all.when,
            x: all.at.0,
            y: all.at.1,
            w: all.at.2,
            h: all.at.3,
            layer: Some((l.key.clone(), l.look.clone())),
        };
        let id = e
            .painter
            .add_linked_picture(&l.name, &link.spec(), 0, 0, cw, ch, &l.rgba);
        if id == 0 {
            s.project.note = "Some layers didn't fit: no more layers can be added.".into();
            break;
        }
        let was = e.painter.layers().iter().find(|x| x.id == id);
        if let Some(mut p) = was.map(|x| x.props.clone()) {
            p.opacity = l.opacity;
            p.visible = l.visible;
            // (the lowest has nothing of its own under it to clip to)
            p.clip = l.clip && !ids.is_empty();
            if let Some(b) = brush::Blend::parse(&l.blend) {
                p.blend = b;
            }
            e.painter.set_layer_props(id, p, true);
        }
        ids.push(id);
    }
    ids
}

/// The new layers on the timeline: each its drawing held all cut long, ready to rig.
fn on_timeline(e: &mut Engine, s: &mut State, ids: &[u32]) {
    super::frames::sync(e, s);
    let len = s.frames.max(1);
    for id in ids {
        let d = e.painter.layer_drawing(*id);
        if let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == *id) {
            t.kind = 'C';
            t.cels = vec![super::frames::Cel::new(d, len, super::frames::Mark::None)];
        }
        e.frames.mark_changed(d);
    }
    // (the layers and their place on the timeline: one undo step)
    e.frames.undo.join = true;
    super::frames::sync(e, s);
}

/// The drawing a linked file's layer came in as: a rigged layer's own (the one its bones
/// bend), else the first on its layer.
fn home_drawing(e: &Engine, s: &State, layer: u32) -> u32 {
    if let Some(r) = s.rigs.get(&layer).filter(|r| r.rest != 0) {
        return r.rest;
    }
    s.sheet
        .tracks
        .iter()
        .find(|t| t.layer == layer)
        .and_then(|t| t.cels.iter().map(|c| c.drawing).find(|d| *d != 0))
        .unwrap_or_else(|| e.painter.layer_drawing(layer))
}

/// A layered file read for the first time: its layers in a group of its name.
fn place_layers(e: &mut Engine, s: &mut State, path: &Path, all: &FileLayers) {
    let name = path
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let depth = e.painter.undo_depth();
    let every: Vec<usize> = (0..all.layers.len()).collect();
    let ids = add_layers(e, s, path, all, &every);
    let Some(&top) = ids.last() else {
        return;
    };
    let g = e.painter.group_layers(&ids);
    if g != 0 {
        e.painter.commit_group(g, &name, true, 1.0);
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    super::tools::colour::activate(e, s, top);
    on_timeline(e, s, &ids);
    s.project.unsaved = true;
    s.project.note = format!(
        "{name}: {} layers, linked to the file. {}",
        ids.len(),
        all.notes.join(" ")
    )
    .trim_end()
    .to_string();
}

/// A layered file read again: the layers that changed redrawn, the new ones added.
fn update_layers(e: &mut Engine, s: &mut State, path: &Path, all: &FileLayers) -> bool {
    let mine: Vec<(u32, Link)> = links(e)
        .into_iter()
        .filter(|(_, l)| l.path == path && l.layer.is_some())
        .collect();
    let mut redraw = Vec::new();
    let (mut changed, mut rigged) = (Vec::new(), false);
    let mut gone = 0;
    let key_of = |l: &Link| l.layer.as_ref().map(|x| x.0.clone()).unwrap_or_default();
    for (id, l) in &mine {
        let key = key_of(l);
        let mut next = Link {
            modified: all.when,
            ..l.clone()
        };
        let now = all.layers.iter().find(|x| x.key == key);
        let look = l.layer.as_ref().map_or("", |x| x.1.as_str());
        let mut px = None;
        match now {
            Some(n) if n.look != look => {
                next.layer = Some((key, n.look.clone()));
                (next.x, next.y, next.w, next.h) = all.at;
                px = Some(n.rgba.clone());
                changed.push(n.name.clone());
                rigged |= s.rigs.get(id).is_some_and(|r| r.drive().span().is_some());
            }
            Some(_) => {}
            None => gone += 1,
        }
        redraw.push((*id, home_drawing(e, s, *id), next.spec(), px));
    }
    let fresh: Vec<usize> = (0..all.layers.len())
        .filter(|i| !mine.iter().any(|(_, l)| key_of(l) == all.layers[*i].key))
        .collect();
    let drawings: Vec<u32> = redraw
        .iter()
        .filter(|r| r.3.is_some())
        .map(|r| r.1)
        .collect();
    super::frames::load_drawings(e, &drawings);
    let depth = e.painter.undo_depth();
    if !e.painter.link_redraw_layers(redraw) {
        return false;
    }
    for d in &drawings {
        e.frames.mark_changed(*d);
    }
    if !fresh.is_empty() {
        // (in the file's own group, on top of its layers)
        let was = e.painter.active_layer();
        if let Some(top) = e
            .painter
            .layers()
            .iter()
            .rfind(|l| mine.iter().any(|(id, _)| *id == l.id))
            .map(|l| l.id)
        {
            e.painter.set_active_layer(top);
        }
        let ids = add_layers(e, s, path, all, &fresh);
        while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
        on_timeline(e, s, &ids);
        super::tools::colour::activate(e, s, was);
    }
    if changed.is_empty() && fresh.is_empty() {
        return false;
    }
    s.project.unsaved = true;
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut note = match changed.len() {
        0 => format!("{file} changed:"),
        1 => format!("{file} changed: “{}” updated.", changed[0]),
        n => format!("{file} changed: {n} layers updated."),
    };
    if !fresh.is_empty() {
        note += &format!(" {} new.", fresh.len());
    }
    if gone > 0 {
        note += &format!(" {gone} no longer in the file: kept here.");
    }
    if rigged {
        note += " Open Bones and click Make the frames to use the new drawing.";
    }
    s.project.note = note;
    true
}

/// Every linked layer, and its link.
fn links(e: &Engine) -> Vec<(u32, Link)> {
    e.painter
        .layers()
        .iter()
        .filter_map(|l| Some((l.id, Link::parse(&l.props.link)?)))
        .collect()
}

/// The links' own state (in the engine).
#[derive(Default)]
pub struct Links {
    pub reading: Option<Reading>,
    looked: Option<Instant>,
    /// files said to be missing (said once)
    missing: Vec<PathBuf>,
}

/// Place the picture at `path` as a new linked layer (read off the window's thread).
pub fn place(e: &mut Engine, path: PathBuf) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let p = path.clone();
    if is_layered(&path) {
        let read = Pending::start(move || read_layers(&p, w, h));
        e.links.reading = Some(Reading::PlaceLayers(path, read));
        return;
    }
    e.links.reading = Some(Reading::Place(path, Pending::start(move || read(&p, w, h))));
}

/// Each tick: a reading done is drawn; every couple of seconds the linked files are looked
/// at, and the first one changed is read again. Whether the picture may have changed.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    if let Some(r) = e.links.reading.take() {
        match r {
            Reading::Place(path, p) => match p.take() {
                None => e.links.reading = Some(Reading::Place(path, p)),
                Some(Err(err)) => s.project.note = format!("Couldn’t place that picture: {err}"),
                Some(Ok((w, h, rgba, when))) => {
                    let (cw, ch) = (e.painter.width() as i32, e.painter.height() as i32);
                    let link = Link {
                        path: path.clone(),
                        modified: when,
                        x: (cw - w as i32) / 2,
                        y: (ch - h as i32) / 2,
                        w,
                        h,
                        layer: None,
                    };
                    let name = path
                        .file_stem()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let id = e.painter.add_linked_picture(
                        &name,
                        &link.spec(),
                        link.x,
                        link.y,
                        w,
                        h,
                        &rgba,
                    );
                    if id == 0 {
                        s.project.note = "No more layers can be added.".into();
                    } else {
                        super::tools::colour::activate(e, s, id);
                        super::frames::adopt(e, s, id);
                        s.project.note = format!("{name}: linked to its file");
                    }
                    return true;
                }
            },
            Reading::PlaceLayers(path, p) => match p.take() {
                None => e.links.reading = Some(Reading::PlaceLayers(path, p)),
                Some(Err(err)) => s.project.note = format!("Couldn’t place that file: {err}"),
                Some(Ok(all)) => {
                    place_layers(e, s, &path, &all);
                    return true;
                }
            },
            // (couldn't be read, half saved perhaps: looked at again next time)
            Reading::LayersAgain(path, p) => match p.take() {
                None => e.links.reading = Some(Reading::LayersAgain(path, p)),
                Some(Err(_)) => {}
                Some(Ok(all)) => return update_layers(e, s, &path, &all),
            },
            Reading::Again(id, link, p) => match p.take() {
                None => e.links.reading = Some(Reading::Again(id, link, p)),
                Some(Err(_)) => {}
                Some(Ok((w, h, rgba, when))) => {
                    // (in the middle of its box)
                    let x = link.x + (link.w as i32 - w as i32) / 2;
                    let y = link.y + (link.h as i32 - h as i32) / 2;
                    let next = Link {
                        modified: when,
                        ..link
                    };
                    if e.painter.link_redraw(id, &next.spec(), x, y, w, h, &rgba) {
                        e.frames.mark_changed(e.painter.layer_drawing(id));
                        s.project.unsaved = true;
                        return true;
                    }
                }
            },
        }
        return false;
    }
    if e.links.looked.is_some_and(|t| now < t + EVERY) {
        return false;
    }
    e.links.looked = Some(now);
    for (id, link) in links(e) {
        match modified(&link.path) {
            None => {
                if !e.links.missing.contains(&link.path) {
                    s.project.note = format!(
                        "A linked picture’s file is missing: {}",
                        link.path.display()
                    );
                    e.links.missing.push(link.path.clone());
                }
            }
            Some(t) if t != link.modified => {
                e.links.missing.retain(|p| *p != link.path);
                if link.layer.is_some() {
                    let (w, h) = (e.painter.width(), e.painter.height());
                    let p = link.path.clone();
                    let read = Pending::start(move || read_layers(&p, w, h));
                    e.links.reading = Some(Reading::LayersAgain(link.path, read));
                    return false;
                }
                let (p, w, h) = (link.path.clone(), link.w, link.h);
                e.links.reading = Some(Reading::Again(
                    id,
                    link,
                    Pending::start(move || read(&p, w, h)),
                ));
                return false;
            }
            Some(_) => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_goes_through_its_description() {
        let l = Link {
            path: "/tmp/sky.png".into(),
            modified: 1_700_000_000_123,
            x: -10,
            y: 20,
            w: 300,
            h: 200,
            layer: None,
        };
        let part = Link {
            layer: Some(("Body/Arm \"L\"#1".into(), "00ff".into())),
            ..l.clone()
        };
        assert_eq!(Link::parse(&part.spec()), Some(part));
        assert_eq!(Link::parse(&l.spec()), Some(l));
        assert!(Link::parse("{}").is_none());
        assert!(Link::parse(r#"{"path":"a","x":0,"y":0,"w":0,"h":5}"#).is_none());
    }
}
