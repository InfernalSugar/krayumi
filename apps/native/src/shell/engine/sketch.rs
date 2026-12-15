//! The sketchbook (S15-T14): an endless page. A project of its own kind, made from the
//! start page, with no edges: draw anywhere, pan forever, zoom from 1 % to 6400 %.
//!
//! It's an ordinary project underneath (the painter, its layers, brushes, undo, the History
//! panel all work as they do), with three differences:
//!
//! - its painter is **unbounded** ([`brush::Painter::set_unbounded`]): it paints anywhere,
//!   and tells which tiles changed;
//! - what shows is the sketchbook's own picture ([`viewport::Pyramid`]): the changed tiles
//!   go into it, and a view the size of the canvas card is put together from it each time
//!   the drawing or the view changes. The card shows that picture 1:1, so the canvas's own
//!   pan and zoom (wheel, pinch, keys) are taken into the sketchbook's view every frame
//!   ([`absorb`]) and the canvas's view is put back to 1:1;
//! - it's saved as a sketchbook file (`.krsketch`: only the drawn tiles, [`save_to`]).
//!
//! Frames: drag out an area to export it as a picture or to send it, its layers kept, to a
//! new project in a tab of its own, where every tool works.
//!
//! Tools that need edges (selections, fills, transforms, filters…) aren't in a sketchbook
//! yet: picking one says so.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use viewport::{Pyramid, View};

use super::Engine;
use crate::state::{Action, State, Tool};

/// The sketchbook file's extension and its format's name.
pub const EXT: &str = "krsketch";
pub const FORMAT: &str = "krayumi-sketchbook";
pub const VERSION: u32 = 1;
/// The painter's own small canvas (its picture is never shown).
const PAINTER_SIDE: u32 = 256;
/// The biggest frame exported or sent (each side, px).
pub const FRAME_MAX: u32 = 8192;
/// Paper.
const PAPER: [u8; 3] = [255, 255, 255];
/// The start page's and New menu's action.
pub const NEW: &str = "New sketchbook";

/// What the interface shows of the sketchbook (in [`State::sketch`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SketchUi {
    pub on: bool,
    /// the view (middle, zoom) as it is now, and what's drawn's box (document px)
    pub cx: f64,
    pub cy: f64,
    pub zoom: f32,
    pub bounds: Option<(f64, f64, f64, f64)>,
    /// framing: drags draw a frame instead of paint
    pub framing: bool,
    /// the frame (document px: x0, y0, x1, y1)
    pub frame: Option<(f64, f64, f64, f64)>,
    /// tiles drawn, and their bytes (shown in the bar)
    pub tiles: usize,
    /// this sketchbook's own number (kept in its file): a frame sent from it knows where to
    /// go back
    pub uid: u64,
    /// this project is a frame sent from a sketchbook: which, where, and its name
    pub from: Option<FromSketch>,
}

/// Where a project made from a sketchbook's frame came from.
#[derive(Debug, Clone, PartialEq)]
pub struct FromSketch {
    pub uid: u64,
    pub x0: i64,
    pub y0: i64,
    pub name: String,
    /// the sketchbook's layer each of the frame's came from (by the frame file's layer
    /// order: its layer id − 1)
    pub layers: Vec<u32>,
}

fn new_uid() -> u64 {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let h = blake3::hash(format!("{}-{n}", std::process::id()).as_bytes());
    u64::from_le_bytes(h.as_bytes()[..8].try_into().unwrap_or([1; 8])).max(1)
}

/// The engine's side.
pub struct Sketch {
    pub view: View,
    pub pyramid: Pyramid,
    /// what was put together last (the view and the picture's change count) and its pixels
    shown: Option<(View, u64)>,
    changes: u64,
    buf: Vec<u8>,
    /// the layers' look last seen (a change to one shows everywhere it has paint)
    looks: String,
    /// a frame being dragged out: where it started
    framing_from: Option<(f64, f64)>,
    /// strokes painted on the GPU: a window of the page there (a painting-only compositor,
    /// made at the first stroke, [`gpu_link`]), and the tiles of the stroke under way put up
    /// so far, as (source, tile)
    pub gpu: Option<super::GpuLink>,
    stroke_put: std::collections::HashSet<(u64, (i32, i32))>,
}

impl std::fmt::Debug for Sketch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sketch")
            .field("view", &self.view)
            .field("pyramid", &self.pyramid)
            .finish()
    }
}

impl Sketch {
    fn new() -> Sketch {
        Sketch {
            view: View {
                cx: 0.0,
                cy: 0.0,
                zoom: 1.0,
                w: 1,
                h: 1,
            },
            pyramid: Pyramid::new(),
            shown: None,
            changes: 0,
            buf: Vec::new(),
            looks: String::new(),
            framing_from: None,
            gpu: None,
            stroke_put: Default::default(),
        }
    }
}

/// The GPU's window on the page, each side (px): strokes are painted there while they stay
/// in it (the painter takes over one that leaves it).
const GPU_WINDOW: u32 = 16384;
/// What the window may take of the GPU's memory, its tiles and buffers together.
const GPU_BUDGET: u64 = 512 << 20;

/// What a sketchbook's strokes are painted through on the GPU: its own painting-only
/// compositor (made now if it isn't yet). None without a GPU.
pub fn gpu_link(e: &mut Engine) -> Option<super::GpuLink> {
    let gpu = e.gpu_link.as_ref()?.gpu.clone();
    let sk = e.sketch.as_mut()?;
    if sk.gpu.is_none() {
        let c = krayumi_gpu::Compositor::painting_only(
            &gpu,
            GPU_WINDOW,
            GPU_WINDOW,
            brush::srgb_table(),
            GPU_BUDGET,
        )
        .ok()?;
        sk.gpu = Some(super::GpuLink {
            gpu,
            comp: std::rc::Rc::new(std::cell::RefCell::new(Some(c))),
        });
    }
    sk.gpu.clone()
}

/// The tiles a batch of dabs reaches, and what its smudging reads (#960), one more all
/// round (a box: x0, y0, x1, y1).
fn reach(b: &brush::gpu_dabs::GpuDabs) -> Option<(i32, i32, i32, i32)> {
    b.words
        .iter()
        .map(|w| krayumi_gpu::dab_reach(w, &b.smudge))
        .chain(b.samples.iter().map(|s| {
            let (x, y) = (s[0] as i32, s[1] as i32);
            (x, y, x, y)
        }))
        .reduce(|a, t| (a.0.min(t.0), a.1.min(t.1), a.2.max(t.2), a.3.max(t.3)))
        .map(|(x0, y0, x1, y1)| (x0 - 1, y0 - 1, x1 + 1, y1 + 1))
}

/// A GPU stroke's batch of dabs made ready on the sketchbook's window: the window placed
/// over the stroke where it begins (`first`), and every tile the batch reaches put up as the
/// painter has it (once a stroke). False: the batch reaches past the window, or the GPU
/// hasn't room (the painter paints the stroke from here).
pub fn gpu_prepare(e: &mut Engine, b: &brush::gpu_dabs::GpuDabs, src: u64, first: bool) -> bool {
    let Some(link) = e.sketch.as_ref().and_then(|sk| sk.gpu.clone()) else {
        return false;
    };
    let Some((x0, y0, x1, y1)) = reach(b) else {
        return true;
    };
    let Ok(mut c) = link.comp.try_borrow_mut() else {
        return false;
    };
    let Some(c) = c.as_mut() else {
        return false;
    };
    let Some(sk) = e.sketch.as_mut() else {
        return false;
    };
    if first {
        sk.stroke_put.clear();
    }
    let inside = |c: &krayumi_gpu::Compositor| c.places((x0, y0)) && c.places((x1, y1));
    if !inside(c) {
        if !first {
            return false;
        }
        // (a stroke begun outside the window: the window moves to it, centred)
        let half = (GPU_WINDOW / 64 / 2) as i32;
        if c.set_origin(((x0 + x1) / 2 - half, (y0 + y1) / 2 - half))
            .is_err()
            || !inside(c)
        {
            return false;
        }
    }
    if !c.holds(src) {
        c.start(src);
        sk.stroke_put.retain(|(s, _)| *s != src);
    }
    for ty in y0..=y1 {
        for tx in x0..=x1 {
            if !sk.stroke_put.insert((src, (tx, ty))) {
                continue;
            }
            // (as the painter has it: unchanged since it was last put, it isn't sent again)
            let px = e.painter.painted_tile(b.layer, (tx, ty));
            if c.put_tile(&link.gpu, src, (tx, ty), px).is_err() {
                sk.stroke_put.remove(&(src, (tx, ty)));
                return false;
            }
        }
    }
    true
}

/// The tiles of the stroke under way that are on the GPU (None: not a sketchbook).
pub fn gpu_put(e: &Engine) -> Option<std::collections::HashSet<(i32, i32)>> {
    let sk = e.sketch.as_ref()?;
    Some(sk.stroke_put.iter().map(|(_, k)| *k).collect())
}

/// Whether every tile a batch of dabs reaches is among `put` (the last dabs of a stroke are
/// painted on the GPU only then).
pub fn all_put(b: &brush::gpu_dabs::GpuDabs, put: &std::collections::HashSet<(i32, i32)>) -> bool {
    b.words.iter().all(|w| {
        let (x0, y0, x1, y1) = krayumi_gpu::dab_reach(w, &b.smudge);
        (y0..=y1).all(|y| (x0..=x1).all(|x| put.contains(&(x, y))))
    })
}

/// Makes the document open a sketchbook (an empty one: the project was just made new).
pub fn enable(e: &mut Engine, s: &mut State) {
    e.painter.set_unbounded(true);
    // (its strokes are painted on the GPU in a window of the page of their own, read back
    // as they're drawn: `gpu_link`)
    e.frames.gpu = Default::default();
    e.sketch = Some(Box::new(Sketch::new()));
    s.sketch = SketchUi {
        on: true,
        zoom: 1.0,
        uid: new_uid(),
        ..SketchUi::default()
    };
    s.project.name = "Untitled sketchbook".into();
    s.tool = Tool::Brush;
    // (no animation on an endless page: no onion skin over it)
    s.onion = false;
}

/// A new, empty sketchbook in place of the document (after "Save first?").
pub fn start_new(e: &mut Engine, s: &mut State) {
    super::files::new_sized(e, s, PAINTER_SIDE, PAINTER_SIDE);
    enable(e, s);
    super::files::mark_saved(e, s);
    s.home.hide();
}

/// Whether `tool` works in a sketchbook.
pub fn tool_ok(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Brush | Tool::Eraser | Tool::Smudge | Tool::Hand | Tool::Eyedropper | Tool::Measure
    )
}

/// The layers' look (each one's visibility, opacity, blend, place): when it changes, every
/// painted tile is put together again.
fn looks(e: &Engine) -> String {
    let mut out = String::new();
    for l in e.painter.layers() {
        out.push_str(&format!(
            "{}:{}:{:.3}:{}:{};",
            l.id,
            l.props.visible,
            l.props.opacity,
            l.props.blend.as_str(),
            l.group()
        ));
    }
    out
}

/// The canvas's own view (wheel, pinch, keys, the hand) taken into the sketchbook's, and
/// put back to showing the card's picture 1:1. (`w`, `h`: the card's inner size.)
pub fn absorb(sk: &mut Sketch, s: &mut State, w: u32, h: u32) {
    let v = &mut s.view;
    let moved = (v.zoom - 1.0).abs() > 1e-6
        || v.pan != (0.0, 0.0)
        || v.angle != 0.0
        || v.flip
        || (v.doc_w, v.doc_h) != (w, h);
    if (v.doc_w, v.doc_h) == (w, h) && moved {
        // a texture pixel d shows at card centre + pan + (d − size/2)·zoom; the sketchbook
        // put world point p at d = (p − c)·z + size/2: so now z' = z·zoom, c' = c − pan/z'
        let z2 = (sk.view.zoom * v.zoom).clamp(viewport::ZOOM_MIN, viewport::ZOOM_MAX);
        sk.view.cx -= v.pan.0 as f64 / z2 as f64;
        sk.view.cy -= v.pan.1 as f64 / z2 as f64;
        sk.view.zoom = z2;
        // (a smooth zoom still under way: what's left of it, from 1:1)
        if let Some((goal, at)) = v.glide {
            v.glide = Some((goal / v.zoom.max(1e-6), at));
        }
    }
    v.doc_w = w.max(1);
    v.doc_h = h.max(1);
    v.zoom = 1.0;
    v.pan = (0.0, 0.0);
    v.angle = 0.0;
    v.flip = false;
    v.fitted = false;
    sk.view.w = w.max(1);
    sk.view.h = h.max(1);
}

/// The changes of the drawing go into the sketchbook's picture.
fn take_changes(e: &mut Engine) {
    e.painter.flush();
    let mut keys = e.painter.take_changed_keys();
    let now = looks(e);
    let Some(sk) = e.sketch.as_mut() else { return };
    if now != sk.looks {
        sk.looks = now;
        // (every place with paint, and every place that had some)
        keys.extend(e.painter.painted_keys());
        keys.extend(sk.pyramid.keys().collect::<Vec<_>>());
        keys.sort_unstable();
        keys.dedup();
    }
    if keys.is_empty() {
        return;
    }
    for k in keys {
        let t = e.painter.tile_picture(k);
        sk.pyramid.set_tile(k, t.as_deref());
    }
    sk.pyramid.update();
    sk.changes += 1;
}

/// The picture to show in a card of `w` × `h` (None: nothing changed since it was last
/// asked for). Also publishes what the interface shows.
pub fn picture<'a>(e: &'a mut Engine, s: &mut State, w: u32, h: u32) -> Option<&'a [u8]> {
    // (the pen's samples since the last picture, to the GPU together)
    e.pen_flush();
    // (the GPU stroke's tiles read back once a frame, not with each batch of dabs: its own
    // compositor makes no frame, so they're read now)
    e.gpu_reads_land(true);
    take_changes(e);
    let sk = e.sketch.as_mut()?;
    absorb(sk, s, w, h);
    s.sketch.cx = sk.view.cx;
    s.sketch.cy = sk.view.cy;
    s.sketch.zoom = sk.view.zoom;
    s.sketch.tiles = sk.pyramid.drawn();
    s.sketch.bounds = sk.pyramid.bounds();
    if sk.shown == Some((sk.view, sk.changes)) {
        return None;
    }
    let n = (sk.view.w * sk.view.h * 4) as usize;
    sk.buf.resize(n, 0);
    sk.pyramid.render(&sk.view, PAPER, &mut sk.buf);
    sk.shown = Some((sk.view, sk.changes));
    Some(&sk.buf)
}

/// The next [`picture`] is put together even if nothing changed (Help's previews).
pub fn redraw_next(e: &mut Engine) {
    if let Some(sk) = e.sketch.as_mut() {
        sk.shown = None;
    }
}

/// A point on the card's picture (its pixels) as a sketchbook point.
pub fn to_world(e: &Engine, x: f32, y: f32) -> (f32, f32) {
    match &e.sketch {
        Some(sk) => {
            let (wx, wy) = sk.view.to_doc(x, y);
            (wx as f32, wy as f32)
        }
        None => (x, y),
    }
}

/// A press, drag or lift while framing (card picture pixels): the frame drawn out.
pub fn frame_pointer(e: &mut Engine, s: &mut State, phase: super::Phase, x: f32, y: f32) {
    let Some(sk) = e.sketch.as_mut() else { return };
    let (wx, wy) = sk.view.to_doc(x, y);
    match phase {
        super::Phase::Down => {
            sk.framing_from = Some((wx, wy));
            s.sketch.frame = None;
        }
        super::Phase::Move | super::Phase::Up => {
            if let Some((ax, ay)) = sk.framing_from {
                let f = (ax.min(wx), ay.min(wy), ax.max(wx), ay.max(wy));
                s.sketch.frame = ((f.2 - f.0) >= 4.0 && (f.3 - f.1) >= 4.0).then_some(f);
            }
            if phase == super::Phase::Up {
                sk.framing_from = None;
            }
        }
    }
}

/// The sketchbook's actions (`Sketch: …`). Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == NEW {
        super::files::apply(e, s, &Action::File(NEW.into()));
        return true;
    }
    let Some(rest) = name.strip_prefix("Sketch: ") else {
        return false;
    };
    // (what's just been painted counts: Fit all fits it too)
    if e.sketch.is_some() {
        take_changes(e);
    }
    // (a project made from a frame asks to go back: not a sketchbook itself)
    if rest == "put back" {
        s.tabs.put_back = s.sketch.from.is_some();
        return true;
    }
    let Some(sk) = e.sketch.as_mut() else {
        return true;
    };
    match rest {
        "fit" => {
            sk.view = match sk.pyramid.bounds() {
                Some(b) => View::fitting(b, sk.view.w, sk.view.h),
                None => View {
                    cx: 0.0,
                    cy: 0.0,
                    zoom: 1.0,
                    ..sk.view
                },
            };
        }
        "100" => {
            let (w, h) = (sk.view.w as f32, sk.view.h as f32);
            sk.view = sk.view.zoomed_at(1.0 / sk.view.zoom, w / 2.0, h / 2.0);
        }
        "in" | "out" => {
            let (w, h) = (sk.view.w as f32, sk.view.h as f32);
            let k = if rest == "in" { 1.5 } else { 1.0 / 1.5 };
            sk.view = sk.view.zoomed_at(k, w / 2.0, h / 2.0);
        }
        "frame" => {
            s.sketch.framing = !s.sketch.framing;
        }
        "frame clear" => {
            s.sketch.frame = None;
            s.sketch.framing = false;
        }
        "frame show" => {
            if let Some(f) = s.sketch.frame {
                sk.view = View::fitting(f, sk.view.w, sk.view.h);
            }
        }
        "export" => {
            if let Some(f) = s.sketch.frame {
                super::files::ask_frame_png(e, s, f);
            }
        }
        "send" => {
            if s.tabs.names.len() >= crate::shell::tabs_ui::MAX_TABS {
                s.project.note = format!(
                    "{} tabs are open: close one to send the frame to a new project.",
                    crate::shell::tabs_ui::MAX_TABS
                );
                return true;
            }
            if let Some(f) = s.sketch.frame {
                match send_to_project(e, s, f) {
                    Ok(p) => {
                        s.tabs.open_after = Some(p.to_string_lossy().into_owned());
                        s.tabs.ask = Some(crate::shell::tabs_ui::TabAsk::New);
                        s.project.note = "The frame opens as a new project in a tab.".into();
                    }
                    Err(err) => s.project.note = format!("Couldn’t send the frame: {err}"),
                }
            }
        }
        _ => return false,
    }
    true
}

/// What a project made from a frame says about where it came from (its file's `extra`).
pub fn from_extra(extra: &serde_json::Value) -> Option<FromSketch> {
    let v = extra.get("sketchbook")?;
    Some(FromSketch {
        uid: v.get("id")?.as_str()?.parse().ok()?,
        x0: v.get("x")?.as_i64()?,
        y0: v.get("y")?.as_i64()?,
        name: v
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("the sketchbook")
            .to_string(),
        layers: v
            .get("layers")
            .and_then(|l| l.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64().map(|x| x as u32))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// A frame's layers (name, straight RGBA8 `w` × `h`, the sketchbook layer it came from)
/// put back into this sketchbook at (`x0`, `y0`): each over the layer it came from (if it's
/// still there), else one of its name, else a new layer; no sketchbook layer takes two. One
/// undo step. How many layers went back.
#[allow(clippy::too_many_arguments)]
pub fn put_back(
    e: &mut Engine,
    s: &mut State,
    x0: i64,
    y0: i64,
    w: u32,
    h: u32,
    layers: &[(String, Vec<u8>, Option<u32>)],
) -> usize {
    let before = e.painter.history_steps().0.len();
    let mut n = 0;
    let mut used: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for (name, rgba, came_from) in layers {
        let ids: Vec<(u32, String)> = e
            .painter
            .layers()
            .iter()
            .map(|l| (l.id, l.props.name.clone()))
            .collect();
        let id = came_from
            .filter(|c| !used.contains(c) && ids.iter().any(|(id, _)| id == c))
            .or_else(|| {
                ids.iter()
                    .find(|(id, n)| n == name && !used.contains(id))
                    .map(|(id, _)| *id)
            });
        let id = match id {
            Some(id) => id,
            None => {
                e.apply(s, &Action::NewLayer);
                let id = e.painter.active_layer();
                if let Some(pl) = e.painter.layers().iter().find(|l| l.id == id) {
                    let mut props = pl.props.clone();
                    props.name = name.clone();
                    e.painter.set_layer_props(id, props, false);
                }
                // (a new layer has no drawing yet: one is made and shown)
                if e.painter.layer_drawing(id) == 0 {
                    let d = e.painter.new_drawing();
                    e.painter.show_drawings(&[id, d]);
                    super::frames::adopt(e, s, id);
                }
                id
            }
        };
        used.insert(id);
        if e.painter.put_area(id, x0, y0, w, h, rgba) {
            n += 1;
        }
    }
    // (one step for all of it)
    let after = e.painter.history_steps().0.len();
    for _ in before + 1..after {
        e.painter.join_last_edits();
    }
    if n > 0 {
        super::frames::sync(e, s);
        s.project.unsaved = true;
    }
    n
}

/// A frame's size in whole pixels, checked.
fn frame_px(f: (f64, f64, f64, f64)) -> Result<(i64, i64, u32, u32), String> {
    let (x0, y0) = (f.0.floor() as i64, f.1.floor() as i64);
    let (w, h) = (
        (f.2.ceil() as i64 - x0).max(1),
        (f.3.ceil() as i64 - y0).max(1),
    );
    if w > FRAME_MAX as i64 || h > FRAME_MAX as i64 {
        return Err(format!(
            "the frame is {w} × {h} px; {FRAME_MAX} px a side at most"
        ));
    }
    Ok((x0, y0, w as u32, h as u32))
}

/// The area `f` as one picture (straight RGBA8 on white paper, as it shows).
pub fn compose_area(e: &Engine, f: (f64, f64, f64, f64)) -> Result<(u32, u32, Vec<u8>), String> {
    let (x0, y0, w, h) = frame_px(f)?;
    let mut out = vec![255u8; (w * h * 4) as usize];
    let ts = viewport::TILE as i64;
    let (tx0, ty0) = (x0.div_euclid(ts), y0.div_euclid(ts));
    let (tx1, ty1) = (
        (x0 + w as i64 - 1).div_euclid(ts),
        (y0 + h as i64 - 1).div_euclid(ts),
    );
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let Some(t) = e.painter.tile_picture((tx as i32, ty as i32)) else {
                continue;
            };
            blit(&t, tx * ts, ty * ts, &mut out, x0, y0, w, h);
        }
    }
    Ok((w, h, out))
}

/// A tile (RGBA8, at document place `tx`, `ty`) copied into `out` (`w` × `h` from `x0`,
/// `y0`), where they meet.
#[allow(clippy::too_many_arguments)]
fn blit(t: &[u8], tx: i64, ty: i64, out: &mut [u8], x0: i64, y0: i64, w: u32, h: u32) {
    let ts = viewport::TILE as i64;
    for row in 0..ts {
        let y = ty + row - y0;
        if y < 0 || y >= h as i64 {
            continue;
        }
        for col in 0..ts {
            let x = tx + col - x0;
            if x < 0 || x >= w as i64 {
                continue;
            }
            let s = ((row * ts + col) * 4) as usize;
            let d = ((y * w as i64 + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&t[s..s + 4]);
        }
    }
}

/// One layer's pixels in the area (straight RGBA8, see-through where nothing's painted).
fn layer_area(e: &Engine, drawing: u32, x0: i64, y0: i64, w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let ts = viewport::TILE as i64;
    let mut t = vec![0u8; (ts * ts * 4) as usize];
    for (tx, ty) in e.painter.drawing_tile_keys(drawing) {
        let (px, py) = (tx as i64 * ts, ty as i64 * ts);
        if px + ts <= x0 || py + ts <= y0 || px >= x0 + w as i64 || py >= y0 + h as i64 {
            continue;
        }
        if e.painter.drawing_tile_rgba(drawing, (tx, ty), &mut t) {
            blit(&t, px, py, &mut out, x0, y0, w, h);
        }
    }
    out
}

/// The frame as a new project file (its layers kept), in the state folder: its path.
pub fn send_to_project(e: &Engine, s: &State, f: (f64, f64, f64, f64)) -> Result<PathBuf, String> {
    let (x0, y0, w, h) = frame_px(f)?;
    let now = super::files::save::now_rfc3339();
    let mut p = ppstudio::Project::new(
        concat!("Krayumi ", env!("CARGO_PKG_VERSION")),
        &now,
        w,
        h,
        s.fps.max(1),
    );
    let mut cels = BTreeMap::new();
    for (i, l) in e.painter.layers().iter().enumerate() {
        let id = i as u32 + 1;
        let drawing = format!("D{id}");
        let rgba = layer_area(e, e.painter.layer_drawing(l.id), x0, y0, w, h);
        p.put_drawing(&drawing, &rgba, None)
            .map_err(|e| e.to_string())?;
        cels.insert(id, drawing);
        p.manifest.layers.push(ppstudio::Layer {
            id,
            name: l.props.name.clone(),
            visible: l.props.visible,
            opacity: l.props.opacity,
            blend: l.props.blend.as_str().to_string(),
            locked: false,
            alpha_lock: false,
            clip: false,
            imported: false,
            group: 0,
            adjust: None,
            style: None,
            text: None,
            lines: false,
            fill: None,
            smart: None,
            copy_of: None,
            link: None,
            shape: None,
        });
    }
    p.manifest.timeline.frames = vec![ppstudio::Frame { cels, hold: 1 }];
    // (where it came from: its project can put it back)
    p.manifest.extra = serde_json::json!({
        "sketchbook": {
            "id": s.sketch.uid.to_string(),
            "x": x0,
            "y": y0,
            "name": s.project.name,
            "layers": e.painter.layers().iter().map(|l| l.id).collect::<Vec<u32>>(),
        }
    });
    let dir = crate::paths::state_dir().join("sketch-frames");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = s.project.name.replace(['/', '\\'], "-");
    let path = dir.join(format!(
        "{stem} frame {}.ppstudio",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    ));
    p.save(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The frame as a PNG at `path`.
pub fn export_png(e: &Engine, f: (f64, f64, f64, f64), path: &Path) -> Result<(), String> {
    let (w, h, rgba) = compose_area(e, f)?;
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("the picture's size")?;
    img.save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())
}

/// Sketches far apart on a sketchbook just made (for `--render sketchbook`): a card of `w`
/// × `h`, then everything fitted; `frame`: one of them framed.
pub fn demo_page(e: &mut Engine, s: &mut State, w: u32, h: u32, frame: bool) {
    let _ = picture(e, s, w, h);
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(6.0);
    s.settings.quick_shape = false;
    s.settings.editable_strokes = 0;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    // a few small faces, far apart (the view moved between them)
    for (k, (ox, oy)) in [
        (0.0, 0.0),
        (2600.0, -900.0),
        (-1800.0, 1400.0),
        (900.0, 2200.0),
        (4200.0, 1500.0),
    ]
    .iter()
    .enumerate()
    {
        if let Some(sk) = e.sketch.as_mut() {
            sk.view.cx = *ox;
            sk.view.cy = *oy;
            sk.view.zoom = 1.0;
        }
        s.colour = [
            [0.09, 0.09, 0.1, 1.0],
            [0.91, 0.29, 0.18, 1.0],
            [0.2, 0.45, 0.9, 1.0],
        ][k % 3];
        let ring: Vec<(f32, f32)> = (0..=48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                (cx + 120.0 * a.cos(), cy + 120.0 * a.sin())
            })
            .collect();
        for path in [
            ring,
            vec![(cx - 50.0, cy - 30.0), (cx - 40.0, cy - 30.0)],
            vec![(cx + 40.0, cy - 30.0), (cx + 50.0, cy - 30.0)],
            vec![
                (cx - 60.0, cy + 40.0),
                (cx, cy + 70.0),
                (cx + 60.0, cy + 40.0),
            ],
        ] {
            for (i, p) in path.iter().enumerate() {
                let ph = if i == 0 {
                    super::Phase::Down
                } else {
                    super::Phase::Move
                };
                e.pointer(
                    s,
                    ph,
                    super::Sample {
                        x: p.0,
                        y: p.1,
                        pressure: 0.8,
                        tilt: (0.0, 0.0),
                        ms: i as u32 * 10,
                    },
                );
            }
            let last = *path.last().unwrap_or(&(cx, cy));
            e.pointer(
                s,
                super::Phase::Up,
                super::Sample {
                    x: last.0,
                    y: last.1,
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms: 999,
                },
            );
            e.tick(s, std::time::Instant::now());
        }
    }
    let _ = apply(e, s, "Sketch: fit");
    if frame {
        s.sketch.frame = Some((-150.0, -150.0, 150.0, 150.0));
    }
    let _ = picture(e, s, w, h);
}

// ---- the sketchbook file ----

/// A layer as the sketchbook file keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FileLayer {
    name: String,
    visible: bool,
    opacity: f32,
    blend: String,
    /// its tiles: column, row and the tile's name (`tiles/<name>`)
    tiles: Vec<(i32, i32, String)>,
}

/// `manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    app: String,
    modified: String,
    /// bottom → top
    layers: Vec<FileLayer>,
    /// the view: its middle and zoom
    view: (f64, f64, f32),
    /// the layer being painted on (its place in `layers`)
    active: usize,
    /// the sketchbook's own number (frames sent from it find their way back)
    #[serde(default)]
    id: u64,
}

/// A tile's place and the painter's own bytes for it.
type TileBytes = ((i32, i32), Vec<u8>);

/// A sketchbook ready to be written ([`prepare`] on the window's thread: the tiles copied;
/// [`Prepared::write`] anywhere, a thread of its own for autosave).
pub struct Prepared {
    /// each layer's look, and its tiles (place, the painter's own bytes)
    layers: Vec<(FileLayer, Vec<TileBytes>)>,
    view: (f64, f64, f32),
    active: usize,
    id: u64,
    /// a small picture of all of it (PNG)
    thumb: Option<Vec<u8>>,
    /// the other branches, put aside: the index, and each one's file (their manifests go
    /// in this file, their tiles shared with its own)
    branches: Option<super::branches::ForSaving>,
}

/// Copies what saving needs out of the engine (quick: the tiles' bytes, no hashing or
/// compressing).
pub fn prepare(e: &mut Engine, id: u64) -> Prepared {
    take_changes(e);
    let active_id = e.painter.active_layer();
    let mut active = 0;
    let mut layers = Vec::new();
    for (i, l) in e.painter.layers().iter().enumerate() {
        if l.id == active_id {
            active = i;
        }
        let d = e.painter.layer_drawing(l.id);
        let tiles: Vec<((i32, i32), Vec<u8>)> = e
            .painter
            .drawing_copy(d)
            .map(|c| {
                c.into_decoded()
                    .into_iter()
                    .map(|(k, t)| (k, t.to_bytes()))
                    .collect()
            })
            .unwrap_or_default();
        layers.push((
            FileLayer {
                name: l.props.name.clone(),
                visible: l.props.visible,
                opacity: l.props.opacity,
                blend: l.props.blend.as_str().to_string(),
                tiles: Vec::new(),
            },
            tiles,
        ));
    }
    let (view, thumb) = match e.sketch.as_mut() {
        Some(sk) => {
            let view = (sk.view.cx, sk.view.cy, sk.view.zoom);
            // (all of it, on paper: the start page's picture)
            let thumb = sk.pyramid.bounds().and_then(|b| {
                let v = View::fitting(b, 320, 200);
                let mut px = vec![0u8; 320 * 200 * 4];
                sk.pyramid.render(&v, PAPER, &mut px);
                let img = image::RgbaImage::from_raw(320, 200, px)?;
                let mut out = std::io::Cursor::new(Vec::new());
                img.write_to(&mut out, image::ImageFormat::Png).ok()?;
                Some(out.into_inner())
            });
            (view, thumb)
        }
        None => ((0.0, 0.0, 1.0), None),
    };
    Prepared {
        layers,
        view,
        active,
        id,
        thumb,
        branches: super::branches::for_saving(e),
    }
}

impl Prepared {
    /// Writes the sketchbook to `path`: only the drawn tiles, each kept once (as the painter
    /// holds them: nothing's lost to rounding), safely (beside it, then moved into place).
    pub fn write(self, path: &Path) -> Result<(), String> {
        let mut tiles: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        // the other branches: their manifests as they are, their tiles copied over as they're
        // kept (a damaged one left out, not the whole save lost to it)
        let mut branch_files: Vec<(String, Vec<u8>, ParkedZip, Vec<String>)> = Vec::new();
        let index = match &self.branches {
            Some((index, parked)) => {
                let mut dropped = Vec::new();
                for (id, file) in parked {
                    match open_parked(file) {
                        Ok((m, z, names)) => branch_files.push((id.clone(), m, z, names)),
                        Err(err) => {
                            eprintln!("krayumi: branch {id} not kept in the sketchbook ({err})");
                            crate::applog::warn(format!(
                                "branch {id} not kept in the sketchbook ({err})"
                            ));
                            dropped.push(id.clone());
                        }
                    }
                }
                if dropped.is_empty() {
                    Some(index.clone())
                } else {
                    let mut ix: super::branches::Index =
                        serde_json::from_slice(index).map_err(|e| e.to_string())?;
                    ix.others.retain(|i| !dropped.contains(&i.id));
                    Some(serde_json::to_vec(&ix).map_err(|e| e.to_string())?)
                }
            }
            None => None,
        };
        let mut layers = Vec::new();
        for (mut l, list) in self.layers {
            for (k, bytes) in list {
                let name = blake3::hash(&bytes).to_hex()[..32].to_string();
                l.tiles.push((k.0, k.1, name.clone()));
                tiles.entry(name).or_insert(bytes);
            }
            l.tiles.sort();
            layers.push(l);
        }
        let m = Manifest {
            format: FORMAT.into(),
            version: VERSION,
            app: concat!("Krayumi ", env!("CARGO_PKG_VERSION")).into(),
            modified: super::files::save::now_rfc3339(),
            layers,
            view: self.view,
            active: self.active,
            id: self.id,
        };
        // (a name of its own: two writes of the same file never share one)
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("krsketch.saving{}-{n}", std::process::id()));
        let res = (|| -> Result<(), String> {
            let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
            let deflate = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            z.start_file("manifest.json", deflate)
                .map_err(|e| e.to_string())?;
            z.write_all(&serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            if let Some(t) = &self.thumb {
                z.start_file("thumbnail.png", stored)
                    .map_err(|e| e.to_string())?;
                z.write_all(t).map_err(|e| e.to_string())?;
            }
            for (name, bytes) in &tiles {
                z.start_file(format!("tiles/{name}"), deflate)
                    .map_err(|e| e.to_string())?;
                z.write_all(bytes).map_err(|e| e.to_string())?;
            }
            if let Some(index) = &index {
                z.start_file(BRANCH_INDEX, deflate)
                    .map_err(|e| e.to_string())?;
                z.write_all(index).map_err(|e| e.to_string())?;
            }
            let mut written: std::collections::HashSet<String> = tiles.keys().cloned().collect();
            for (id, m, from, names) in &mut branch_files {
                z.start_file(format!("branches/{id}/manifest.json"), deflate)
                    .map_err(|e| e.to_string())?;
                z.write_all(m).map_err(|e| e.to_string())?;
                for name in names.iter() {
                    if written.insert(name.clone()) {
                        let f = from
                            .by_name(&format!("tiles/{name}"))
                            .map_err(|e| e.to_string())?;
                        z.raw_copy_file(f).map_err(|e| e.to_string())?;
                    }
                }
            }
            z.finish().map_err(|e| e.to_string())?;
            Ok(())
        })();
        match res {
            Ok(()) => std::fs::rename(&tmp, path).map_err(|e| e.to_string()),
            Err(err) => {
                let _ = std::fs::remove_file(&tmp);
                Err(err)
            }
        }
    }
}

/// Saves the sketchbook to `path` now (its other branches with it).
pub fn save_to(e: &mut Engine, s: &State, path: &Path) -> Result<(), String> {
    prepare(e, s.sketch.uid).write(path)
}

/// The branch the sketchbook is on, put aside as a file of its own at `path` (only it: the
/// other branches stay in their own files).
pub fn save_branch(e: &mut Engine, s: &State, path: &Path) -> Result<(), String> {
    let mut p = prepare(e, s.sketch.uid);
    p.branches = None;
    p.write(path)
}

/// Where a sketchbook file keeps its branches' index.
const BRANCH_INDEX: &str = "branches/index.json";
/// Tiles a sketchbook may have (each in a sketchbook file), and a manifest's biggest size.
const MANIFEST_MAX: u64 = 64 << 20;

/// A parked branch's file, open to copy its tiles from.
type ParkedZip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

/// The tile names a manifest uses, each once.
fn tile_names(m: &Manifest) -> Vec<String> {
    let mut names: Vec<String> = m
        .layers
        .iter()
        .flat_map(|l| l.tiles.iter().map(|t| t.2.clone()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// A parked branch's file: its manifest (as it is), the file open, and the tiles it uses
/// (each checked to be there).
fn open_parked(path: &Path) -> Result<(Vec<u8>, ParkedZip, Vec<String>), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut mb = Vec::new();
    z.by_name("manifest.json")
        .map_err(|_| "a branch without its manifest".to_string())?
        .take(MANIFEST_MAX)
        .read_to_end(&mut mb)
        .map_err(|e| e.to_string())?;
    let m: Manifest = serde_json::from_slice(&mb).map_err(|e| e.to_string())?;
    let names = tile_names(&m);
    if let Some(n) = names
        .iter()
        .find(|n| z.index_for_name(&format!("tiles/{n}")).is_none())
    {
        return Err(format!("tile {n} missing"));
    }
    Ok((mb, z, names))
}

/// A branch's own file at `path`: its manifest, and its tiles copied as they're kept in `z`
/// (a sketchbook file's zip).
fn copy_branch<R: Read + std::io::Seek>(
    z: &mut zip::ZipArchive<R>,
    manifest: &[u8],
    m: &Manifest,
    path: &Path,
) -> Result<(), String> {
    let res = (|| -> Result<(), String> {
        let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut out = zip::ZipWriter::new(std::io::BufWriter::new(f));
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        out.start_file("manifest.json", deflate)
            .map_err(|e| e.to_string())?;
        out.write_all(manifest).map_err(|e| e.to_string())?;
        for name in tile_names(m) {
            let t = z
                .by_name(&format!("tiles/{name}"))
                .map_err(|_| format!("a damaged sketchbook (tile {name} missing)"))?;
            out.raw_copy_file(t).map_err(|e| e.to_string())?;
        }
        out.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(path);
    }
    res
}

/// Two branches' pictures for Compare: each sketchbook's own, the same view fitted to all
/// that both have drawn (at most `side` across).
pub fn compare_pictures(
    a: &mut Engine,
    b: &mut Engine,
    side: u32,
) -> Option<(super::frames::sheet::Thumb, super::frames::sheet::Thumb)> {
    take_changes(a);
    take_changes(b);
    let ba = a.sketch.as_mut()?.pyramid.bounds();
    let bb = b.sketch.as_mut()?.pyramid.bounds();
    let all = match (ba, bb) {
        (Some(x), Some(y)) => (x.0.min(y.0), x.1.min(y.1), x.2.max(y.2), x.3.max(y.3)),
        (Some(x), None) | (None, Some(x)) => x,
        (None, None) => (-100.0, -100.0, 100.0, 100.0),
    };
    let aspect = ((all.2 - all.0) / (all.3 - all.1).max(1.0)).clamp(0.25, 4.0);
    let (w, h) = if aspect >= 1.0 {
        (side, ((side as f64 / aspect) as u32).max(1))
    } else {
        (((side as f64 * aspect) as u32).max(1), side)
    };
    let v = View::fitting(all, w, h);
    let pic = |e: &mut Engine| {
        let mut px = vec![0u8; (w * h * 4) as usize];
        if let Some(sk) = e.sketch.as_ref() {
            sk.pyramid.render(&v, PAPER, &mut px);
        }
        super::frames::sheet::Thumb { w, h, px }
    };
    Some((pic(a), pic(b)))
}

/// A sketchbook file's layer count and small picture (PNG), for the start page's lists,
/// reading only its manifest and picture.
pub fn peek(path: &Path) -> Option<(usize, Option<Vec<u8>>)> {
    let f = std::fs::File::open(path).ok()?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
    let m: Manifest = {
        let mut b = Vec::new();
        z.by_name("manifest.json")
            .ok()?
            .take(64 << 20)
            .read_to_end(&mut b)
            .ok()?;
        serde_json::from_slice(&b).ok()?
    };
    if m.format != FORMAT {
        return None;
    }
    let thumb = z.by_name("thumbnail.png").ok().and_then(|f| {
        let mut b = Vec::new();
        f.take(8 << 20).read_to_end(&mut b).ok()?;
        Some(b)
    });
    Some((m.layers.len(), thumb))
}

/// Whether `path` is a sketchbook file (by its name).
pub fn is_sketchbook(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case(EXT))
}

/// Opens a sketchbook file in place of the document.
pub fn open(e: &mut Engine, s: &mut State, path: &Path) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))
        .map_err(|e| format!("not a sketchbook ({e})"))?;
    let m: Manifest = {
        let mut b = Vec::new();
        z.by_name("manifest.json")
            .map_err(|_| "not a sketchbook (no manifest.json)".to_string())?
            .take(64 << 20)
            .read_to_end(&mut b)
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&b).map_err(|e| format!("a damaged sketchbook ({e})"))?
    };
    if m.format != FORMAT {
        return Err("not a sketchbook".into());
    }
    if m.version > VERSION {
        return Err("made by a newer Krayumi: update the app to open it".into());
    }
    if m.layers.len() > brush::MAX_LAYERS {
        return Err("too many layers".into());
    }
    // the tiles, read before anything changes (a bad file leaves the document as it was)
    let mut read: Vec<Vec<((i32, i32), brush::DecodedTile)>> = Vec::new();
    let mut cache: std::collections::HashMap<String, Vec<u8>> = Default::default();
    for l in &m.layers {
        let mut v = Vec::new();
        for (x, y, name) in &l.tiles {
            if !cache.contains_key(name) {
                let mut b = Vec::new();
                z.by_name(&format!("tiles/{name}"))
                    .map_err(|_| format!("a damaged sketchbook (tile {name} missing)"))?
                    .take(brush::DecodedTile::BYTES as u64 + 1)
                    .read_to_end(&mut b)
                    .map_err(|e| e.to_string())?;
                cache.insert(name.clone(), b);
            }
            let t = brush::DecodedTile::from_bytes(&cache[name])
                .ok_or_else(|| format!("a damaged sketchbook (tile {name})"))?;
            v.push(((*x, *y), t));
        }
        read.push(v);
    }
    start_new(e, s);
    for (i, (l, tiles)) in m.layers.iter().zip(read).enumerate() {
        if i > 0 {
            e.apply(s, &Action::NewLayer);
        }
        let id = e.painter.active_layer();
        // (a new layer has no drawing yet: one is made, shown and put on its track)
        let mut d = e.painter.layer_drawing(id);
        if d == 0 {
            d = e.painter.new_drawing();
            e.painter.show_drawings(&[id, d]);
        }
        e.painter.put_drawing_decoded(d, tiles);
        super::frames::adopt(e, s, id);
        if let Some(pl) = e.painter.layers().iter().find(|x| x.id == id) {
            let mut props = pl.props.clone();
            props.name = l.name.clone();
            props.visible = l.visible;
            props.opacity = l.opacity.clamp(0.0, 1.0);
            props.blend = brush::Blend::parse(&l.blend).unwrap_or_default();
            e.painter.set_layer_props(id, props, false);
        }
    }
    if let Some(l) = e.painter.layers().get(m.active).map(|l| l.id) {
        e.painter.set_active_layer(l);
    }
    super::frames::sync(e, s);
    // (settled: the interface's layers as the painter has them, before it's noted as saved)
    for _ in 0..2 {
        e.tick(s, std::time::Instant::now());
    }
    e.painter.clear_history();
    if let Some(sk) = e.sketch.as_mut() {
        sk.view.cx = m.view.0;
        sk.view.cy = m.view.1;
        sk.view.zoom = m.view.2.clamp(viewport::ZOOM_MIN, viewport::ZOOM_MAX);
        sk.looks.clear();
    }
    if m.id != 0 {
        s.sketch.uid = m.id;
    }
    s.project.name = path
        .file_stem()
        .map_or_else(|| "Sketchbook".into(), |n| n.to_string_lossy().into_owned());
    s.project.path = Some(path.to_path_buf());
    // its branches, taken out of the file to files of their own
    let index: Option<super::branches::Index> = z.by_name(BRANCH_INDEX).ok().and_then(|f| {
        let mut b = Vec::new();
        f.take(4 << 20).read_to_end(&mut b).ok()?;
        serde_json::from_slice(&b).ok()
    });
    if let Some(mut index) = index {
        let folder = super::branches::sketch_folder(e, s);
        let mut parked = Vec::new();
        let mut lost = super::branches::sanitize(&mut index);
        for info in index.others {
            let one = (|| -> Result<PathBuf, String> {
                if !ppstudio::branch_id_ok(&info.id) {
                    return Err("a bad branch id".into());
                }
                let mut mb = Vec::new();
                z.by_name(&format!("branches/{}/manifest.json", info.id))
                    .map_err(|_| "missing".to_string())?
                    .take(MANIFEST_MAX)
                    .read_to_end(&mut mb)
                    .map_err(|e| e.to_string())?;
                let bm: Manifest = serde_json::from_slice(&mb).map_err(|e| e.to_string())?;
                let p = folder.join(format!("{}.{EXT}", info.id));
                copy_branch(&mut z, &mb, &bm, &p)?;
                Ok(p)
            })();
            match one {
                Ok(p) => parked.push((info, p)),
                Err(_) => lost += 1,
            }
        }
        super::branches::restore(e, index.current, parked);
        if lost > 0 {
            s.project.note = format!("{lost} branch(es) of this sketchbook couldn’t be opened.");
        }
    }
    super::files::mark_saved(e, s);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_checked_and_cut_to_whole_pixels() {
        assert_eq!(frame_px((-10.5, 3.2, 20.1, 9.0)).unwrap(), (-11, 3, 32, 6));
        assert!(frame_px((0.0, 0.0, 10_000.0, 10.0)).is_err());
    }

    #[test]
    fn tiles_land_where_they_meet_the_area() {
        let t = vec![9u8; viewport::TILE * viewport::TILE * 4];
        let mut out = vec![0u8; 10 * 10 * 4];
        // the tile from (-60, -60) covers the area's top-left 4 × 4
        blit(&t, -60, -60, &mut out, 0, 0, 10, 10);
        assert_eq!(out[0], 9);
        assert_eq!(out[(3 * 10 + 3) * 4], 9);
        assert_eq!(out[(4 * 10 + 4) * 4], 0);
    }
}
