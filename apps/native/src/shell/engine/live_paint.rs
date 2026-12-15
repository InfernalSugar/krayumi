//! Live watercolour on the canvas (S19-T08): a brush with Keeps flowing on lays its paint
//! as water and pigment ([`brush::live`]) that goes on flowing, bleeding and settling after
//! the stroke, runs downhill when the canvas is tilted, and dries on its time, or at once
//! (Dry now), or where a hair dryer goes; a blot lifts wet paint.
//!
//! The layer shows what was there before the wet paint (`base`) with the wet paint over
//! it, written into the wet area as it changes. Undo sees a stroke, then the flowing since
//! that stroke, as steps of their own: the flow since the last stroke is one step when the
//! next stroke starts, when Undo is pressed, and when it dries. That step's tiles are what
//! goes to the others drawing together, so everyone ends with the same picture.

use std::time::{Duration, Instant};

use brush::live::{LiveCfg, STEPS_PER_SECOND, Wet};

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// The actions.
pub const DRY_NOW: &str = "Live paint: dry now";
pub const TILT: &str = "Live paint: tilt ";
pub const DRYER: &str = "Live paint: hair dryer";
pub const BLOT: &str = "Live paint: blot";
/// Help's live preview and practice: the brush flows as if Keeps flowing were on.
pub const TRY: &str = "Live paint: try";

/// The most cells the wet grid has (bigger canvases get bigger cells).
const CELLS_MAX: usize = 300_000;
/// Steps run at most per tick (a slow tick catches up only so far).
const STEPS_A_TICK: u32 = 4;

/// The window's side of it (in [`State::live`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveUi {
    /// some paint is wet
    pub wet: bool,
    /// the pointer dries (1) or blots (2) wet paint instead of painting
    pub mode: u8,
    /// the canvas's tilt (downhill: right, down)
    pub tilt: [f32; 2],
    /// the brush flows whatever its settings (Help's preview, practice)
    pub trying: bool,
    /// washes dried (for practice)
    pub dried: u32,
}

/// A live stroke about to be painted: its layer, the layer as it was, how it flows.
pub struct Pending {
    layer: u32,
    before: Vec<u8>,
    cfg: LiveCfg,
}

/// The wet paint on a layer.
pub struct Session {
    layer: u32,
    /// the layer's drawing it's on (another frame's showing: it dries as it is)
    drawing: u32,
    wet: Wet,
    cfg: LiveCfg,
    w: usize,
    h: usize,
    /// the layer without the wet paint (straight RGBA, canvas size)
    base: Vec<u8>,
    /// the layer when the flow since the last stroke began (for its undo step)
    seg_pre: Vec<u8>,
    last: Instant,
}

/// How a stroke with the current brush flows (None: it doesn't).
pub fn cfg_of(s: &State) -> Option<LiveCfg> {
    if s.tool != Tool::Brush {
        return None;
    }
    let t = super::brushes::texture(s.paint_brush());
    match t.live {
        Some(l) => Some(l.engine(t.wash)),
        None => s
            .live
            .trying
            .then(|| krayumi_brush_look::Live::default().engine(t.wash)),
    }
}

/// A stroke starts: wet paint on another layer, or under a stroke that doesn't flow, dries
/// as it is; on the same layer, the flow so far becomes its own undo step. A flowing
/// stroke remembers the layer as it was.
pub fn stroke_starts(e: &mut Engine, s: &State) {
    let layer = e.painter.active_layer();
    let cfg = cfg_of(s);
    let same = e.live.as_ref().is_some_and(|l| l.layer == layer);
    if e.live.is_some() {
        if same && cfg.is_some() {
            finish_segment(e);
        } else {
            end(e);
        }
    }
    e.live_stroke = cfg.map(|cfg| {
        Box::new(Pending {
            layer,
            before: e.painter.layer_rgba(layer),
            cfg,
        })
    });
}

/// Premultiplied 0–1 from straight RGBA8.
fn premul(p: &[u8]) -> [f32; 4] {
    let a = p[3] as f32 / 255.0;
    [
        p[0] as f32 / 255.0 * a,
        p[1] as f32 / 255.0 * a,
        p[2] as f32 / 255.0 * a,
        a,
    ]
}

/// A flowing stroke has ended: what it added becomes wet paint.
pub fn stroke_ended(e: &mut Engine) {
    let Some(p) = e.live_stroke.take() else {
        return;
    };
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let after = e.painter.layer_rgba(p.layer);
    if after.len() != p.before.len() || after.len() != w * h * 4 {
        return;
    }
    if e.live.as_ref().is_some_and(|l| l.layer != p.layer) {
        end(e);
    }
    if e.live.is_none() {
        let cell = ((w * h) as f64 / CELLS_MAX as f64).sqrt().ceil().max(2.0) as usize;
        let drawing = e.painter.layer_drawing(p.layer);
        e.live = Some(Box::new(Session {
            layer: p.layer,
            drawing,
            wet: Wet::new(0, 0, w.div_ceil(cell), h.div_ceil(cell), cell),
            cfg: p.cfg,
            w,
            h,
            base: p.before.clone(),
            seg_pre: after.clone(),
            last: Instant::now(),
        }));
    }
    let Some(l) = e.live.as_mut() else {
        return;
    };
    l.cfg = p.cfg;
    l.seg_pre = after.clone();
    let cell = l.wet.cell;
    let area = (cell * cell) as f32;
    // (each pixel's new paint into its cell: what was added over what was there)
    let mut added = false;
    for (i, (a, b)) in after
        .as_chunks::<4>()
        .0
        .iter()
        .zip(p.before.as_chunks::<4>().0)
        .enumerate()
    {
        if a == b {
            continue;
        }
        let (pa, pb) = (premul(a), premul(b));
        let da = (pa[3] - pb[3]).max(0.0);
        if da <= 0.0 && pa.iter().zip(&pb).all(|(x, y)| (x - y).abs() < 1.0 / 255.0) {
            continue;
        }
        let k = 1.0 - da;
        let paint = [
            (pa[0] - pb[0] * k).max(0.0),
            (pa[1] - pb[1] * k).max(0.0),
            (pa[2] - pb[2] * k).max(0.0),
            da,
        ];
        let (x, y) = (i % w, i / w);
        l.wet.add(
            x / cell,
            y / cell,
            paint.map(|v| v / area),
            (0.35 + 0.65 * da) / area,
        );
        added = true;
    }
    if !added && !l.wet.wet() {
        e.live = None;
    }
}

/// The wet area's pixels written into the layer (not an undo step: the flow's step comes
/// when it ends).
fn write(e: &mut Engine) {
    let Some(l) = e.live.as_ref() else {
        return;
    };
    let (w, h, cell) = (l.w, l.h, l.wet.cell);
    let cells = (l.wet.w, l.wet.h);
    // (the cells with paint: their box, in pixels)
    let (mut x0, mut y0, mut x1, mut y1) = (cells.0, cells.1, 0, 0);
    for cy in 0..cells.1 {
        for cx in 0..cells.0 {
            if l.wet.paint(cy * cells.0 + cx)[3] > 0.0 {
                x0 = x0.min(cx);
                x1 = x1.max(cx + 1);
                y0 = y0.min(cy);
                y1 = y1.max(cy + 1);
            }
        }
    }
    if x1 <= x0 {
        return;
    }
    let (px0, py0) = (x0.saturating_sub(1) * cell, y0.saturating_sub(1) * cell);
    let (px1, py1) = (((x1 + 1) * cell).min(w), ((y1 + 1) * cell).min(h));
    let (bw, bh) = (px1 - px0, py1 - py0);
    let mut out = vec![0u8; bw * bh * 4];
    let at = |cx: i64, cy: i64| -> [f32; 4] {
        if cx < 0 || cy < 0 || cx >= cells.0 as i64 || cy >= cells.1 as i64 {
            [0.0; 4]
        } else {
            l.wet.paint(cy as usize * cells.0 + cx as usize)
        }
    };
    for y in 0..bh {
        for x in 0..bw {
            let (gx, gy) = (
                (px0 + x) as f32 / cell as f32 + 0.5 / cell as f32 - 0.5,
                (py0 + y) as f32 / cell as f32 + 0.5 / cell as f32 - 0.5,
            );
            let (ix, iy) = (gx.floor() as i64, gy.floor() as i64);
            let (fx, fy) = (gx - ix as f32, gy - iy as f32);
            let (p00, p10, p01, p11) = (
                at(ix, iy),
                at(ix + 1, iy),
                at(ix, iy + 1),
                at(ix + 1, iy + 1),
            );
            let mut paint = [0f32; 4];
            for k in 0..4 {
                let top = p00[k] + (p10[k] - p00[k]) * fx;
                let bot = p01[k] + (p11[k] - p01[k]) * fx;
                paint[k] = (top + (bot - top) * fy).max(0.0);
            }
            let bi = ((py0 + y) * w + px0 + x) * 4;
            let b = premul(&l.base[bi..bi + 4]);
            let a = paint[3].min(1.0);
            let o = [
                paint[0] + b[0] * (1.0 - a),
                paint[1] + b[1] * (1.0 - a),
                paint[2] + b[2] * (1.0 - a),
                a + b[3] * (1.0 - a),
            ];
            let oi = (y * bw + x) * 4;
            if o[3] > 1e-4 {
                for k in 0..3 {
                    out[oi + k] = ((o[k] / o[3]).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                out[oi + 3] = (o[3].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    let layer = l.layer;
    e.painter
        .replace_layer_box(layer, px0 as i32, py0 as i32, bw, bh, &out, false);
}

/// The flow since the last stroke as one undo step (and the next starts from here).
fn finish_segment(e: &mut Engine) {
    let Some(l) = e.live.as_mut() else {
        return;
    };
    let layer = l.layer;
    let pre = std::mem::take(&mut l.seg_pre);
    let now = e.painter.layer_rgba(layer);
    if now != pre && now.len() == pre.len() {
        // (put back as it was, then as it is: the step holds the tiles as they were)
        e.painter.replace_layer_rgba(layer, &pre, false);
        e.painter.replace_layer_rgba(layer, &now, true);
    }
    if let Some(l) = e.live.as_mut() {
        l.seg_pre = now;
    }
}

/// The wet paint dried as it is now: its last picture written, its flow an undo step.
pub fn end(e: &mut Engine) {
    if e.live.is_none() {
        return;
    }
    write(e);
    finish_segment(e);
    e.live = None;
    e.live_dried += 1;
}

/// Runs the steps due. Whether anything changed for the window.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let was = s.live.wet;
    s.live.dried = s.live.dried.max(e.live_dried);
    let Some(l) = e.live.as_mut() else {
        s.live.wet = false;
        s.live.mode = 0;
        return was;
    };
    // (its layer gone, or showing another frame's drawing: it stops as it is, written
    // nowhere else)
    if !e.painter.layers().iter().any(|x| x.id == l.layer)
        || e.painter.layer_drawing(l.layer) != l.drawing
    {
        e.live = None;
        s.live.wet = false;
        s.live.mode = 0;
        return true;
    }
    s.live.wet = true;
    l.wet.tilt = s.live.tilt;
    let due = (l.last.elapsed().as_secs_f32() * STEPS_PER_SECOND as f32) as u32;
    if due == 0 {
        return !was;
    }
    l.last = Instant::now();
    let mut wet = true;
    for _ in 0..due.min(STEPS_A_TICK) {
        wet = l.wet.step(&l.cfg);
        if !wet {
            break;
        }
    }
    write(e);
    if !wet {
        end(e);
        s.live.wet = false;
        s.live.mode = 0;
        s.live.dried = e.live_dried;
        s.project.unsaved = true;
    }
    true
}

/// When the next steps are due (while paint is wet).
pub fn next_tick_at(e: &Engine) -> Option<Instant> {
    e.live
        .as_ref()
        .map(|_| Instant::now() + Duration::from_millis(1000 / STEPS_PER_SECOND as u64))
}

/// Whether the pointer dries or blots wet paint now.
pub fn takes(e: &Engine, s: &State) -> bool {
    s.live.mode != 0 && e.live.is_some()
}

/// The pointer as a hair dryer or a blot.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    if phase == Phase::Up {
        return;
    }
    let r = s.brush_px().max(8.0) * 1.5;
    let Some(l) = e.live.as_mut() else {
        return;
    };
    if s.live.mode == 1 {
        l.wet.dry_at(p.x, p.y, r, 0.35);
    } else {
        l.wet.lift_at(p.x, p.y, r, 0.3);
    }
    write(e);
}

/// What the interface asked for. Whether it was this part's.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        DRY_NOW => {
            if let Some(l) = e.live.as_mut() {
                l.wet.dry_now();
                end(e);
                s.live.wet = false;
                s.live.mode = 0;
                s.live.dried = e.live_dried;
                s.project.unsaved = true;
            }
        }
        DRYER => s.live.mode = if s.live.mode == 1 { 0 } else { 1 },
        BLOT => s.live.mode = if s.live.mode == 2 { 0 } else { 2 },
        TRY => s.live.trying = true,
        _ => {
            let Some(rest) = a.strip_prefix(TILT) else {
                return false;
            };
            let v: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .filter(|v: &f32| v.is_finite())
                .collect();
            if v.len() != 2 {
                return false;
            }
            s.live.tilt = [v[0].clamp(-1.0, 1.0), v[1].clamp(-1.0, 1.0)];
        }
    }
    true
}

/// Before Undo: the flow so far is its own step (undone first), and the paint stops
/// flowing (so it doesn't flow back over what's undone).
pub fn before_undo(e: &mut Engine) {
    if e.live.is_some() {
        end(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.view.doc_w = 240;
        s.view.doc_h = 160;
        let mut e = Engine::new(240, 160);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    /// A flowing brush stroke across the middle.
    fn stroke(e: &mut Engine, s: &mut State, y: f32) {
        s.tool = Tool::Brush;
        s.live.trying = true;
        s.set_brush_px(16.0);
        s.colour = [0.1, 0.3, 0.8, 1.0];
        e.down(s, 60.0, y, 0.8, (0.0, 0.0), 0);
        for i in 1..30 {
            e.moved(60.0 + i as f32 * 4.0, y, 0.8, (0.0, 0.0), i * 8);
        }
        e.up();
    }

    fn run(e: &mut Engine, s: &mut State, steps: u32) {
        for _ in 0..steps {
            if let Some(l) = e.live.as_mut() {
                l.last -= Duration::from_millis(40);
            }
            tick(e, s);
        }
    }

    fn painted(e: &Engine) -> usize {
        e.painter
            .layer_rgba(e.painter.active_layer())
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 8)
            .count()
    }

    #[test]
    fn a_flowing_stroke_keeps_spreading_then_dries_in_undo_steps() {
        let (mut e, mut s) = engine();
        let depth = e.painter.undo_depth();
        stroke(&mut e, &mut s, 80.0);
        assert!(e.live.is_some(), "the stroke is wet");
        let at_first = painted(&e);
        run(&mut e, &mut s, 20);
        assert!(s.live.wet);
        let later = painted(&e);
        assert!(later > at_first, "{at_first} → {later}");
        // Dry now: dry, and the stroke and its flow are two steps
        assert!(apply(&mut e, &mut s, DRY_NOW));
        assert!(e.live.is_none() && !s.live.wet);
        assert_eq!(e.painter.undo_depth(), depth + 2);
        let dried = e.painter.layer_rgba(e.painter.active_layer());
        // undo takes the flow away, then the stroke
        assert!(e.painter.undo());
        assert_ne!(e.painter.layer_rgba(e.painter.active_layer()), dried);
        assert!(e.painter.undo());
        assert_eq!(painted(&e), 0);
    }

    #[test]
    fn tilting_runs_it_downhill_and_it_dries_by_its_time() {
        let (mut e, mut s) = engine();
        stroke(&mut e, &mut s, 50.0);
        assert!(apply(&mut e, &mut s, "Live paint: tilt 0 1"));
        run(&mut e, &mut s, 40);
        let px = e.painter.layer_rgba(e.painter.active_layer());
        let lowest = (0..160)
            .rev()
            .find(|y| (0..240).any(|x| px[(y * 240 + x) * 4 + 3] > 8))
            .unwrap();
        assert!(lowest > 70, "ran down to {lowest}");
        // (its drying time passes: dry)
        run(&mut e, &mut s, 1000);
        assert!(e.live.is_none());
        assert!(s.live.dried >= 1);
    }

    #[test]
    fn a_plain_stroke_or_another_layer_dries_it_first() {
        let (mut e, mut s) = engine();
        stroke(&mut e, &mut s, 80.0);
        assert!(e.live.is_some());
        s.live.trying = false;
        s.tool = Tool::Brush;
        // (a brush that doesn't flow)
        e.down(&s, 20.0, 20.0, 0.8, (0.0, 0.0), 0);
        assert!(e.live.is_none(), "dried before a plain stroke");
        e.up();
    }

    #[test]
    fn the_hair_dryer_and_a_blot_work_on_wet_paint() {
        let (mut e, mut s) = engine();
        stroke(&mut e, &mut s, 80.0);
        let before = painted(&e);
        assert!(apply(&mut e, &mut s, BLOT));
        assert!(takes(&e, &s));
        let at = |x: f32| Sample {
            x,
            y: 80.0,
            pressure: 0.5,
            tilt: (0.0, 0.0),
            ms: 0,
        };
        for x in (60..180).step_by(6) {
            pointer(&mut e, &mut s, Phase::Move, at(x as f32));
        }
        let px = e.painter.layer_rgba(e.painter.active_layer());
        let strong = px.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).count();
        assert!(strong < before, "blotted lighter");
        assert!(apply(&mut e, &mut s, DRYER));
        assert_eq!(s.live.mode, 1);
        for x in (60..180).step_by(6) {
            pointer(&mut e, &mut s, Phase::Move, at(x as f32));
        }
        let l = e.live.as_ref().unwrap();
        assert_eq!(l.wet.water_at(120, 80), 0.0, "dried where the dryer went");
    }
}
