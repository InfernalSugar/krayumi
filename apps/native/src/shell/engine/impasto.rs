//! Thick paint and wet oils (S14-T12).
//!
//! A layer turned to **thick paint** gets two companion layers, made and kept by the app:
//!
//! - **its height** (hidden, locked): how thick the paint lies, as grey (black: none);
//! - **its light** (Overlay, clipped to it, locked): the paint's ridges lit from the light's
//!   direction, mid-grey where it's flat (Overlay leaves mid-grey alone).
//!
//! Being layers, they go with undo, saving, frames and every export (the light is baked
//! in as it shows). On a thick-paint layer the **Brush paints oil**: each dab lays the
//! colour and some thickness (more at the edges: ridges), pushes the wet paint under it
//! aside and mixes into it as paint does (`colour::pigment`), and the brush picks some of
//! it up, so dragging one colour through another streaks and blends them. **Dry** stops
//! the mixing: paint laid since stays wet until the next Dry. Layers without thick paint
//! cost nothing.

use std::collections::HashMap;

use colour::pigment::{self, Paint};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// A thick-paint layer and its companions (painter layer ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thick {
    pub colour: u32,
    pub height: u32,
    pub light: u32,
}

/// Where the light comes from and how strong it is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    /// degrees round from the right, clockwise (on screen: y down); 225: the top left
    pub azimuth: f32,
    /// degrees up from the canvas
    pub elevation: f32,
    /// 0–1
    pub strength: f32,
}

impl Default for Light {
    fn default() -> Self {
        Light {
            azimuth: 225.0,
            elevation: 40.0,
            strength: 0.8,
        }
    }
}

/// Actions.
pub const ON: &str = "Thick paint: on";
pub const OFF: &str = "Thick paint: off";
pub const DRY: &str = "Thick paint: dry";
/// `Thick paint: light <azimuth> <elevation> <strength>`
pub const LIGHT: &str = "Thick paint: light ";

/// The thick-paint layer the active layer is (or None).
pub fn active(e: &Engine, s: &State) -> Option<Thick> {
    let id = e.painter.active_layer();
    s.thick.iter().copied().find(|t| t.colour == id)
}

/// Whether a press paints oil (the Brush on a thick-paint layer; no hose or pixel art).
pub fn takes(e: &Engine, s: &State) -> bool {
    s.tool == Tool::Brush && s.hose.is_none() && !s.pixel.on && active(e, s).is_some()
}

// ---- the oil stroke ----

/// The working copies a stroke paints on, and what it carries.
pub struct Oil {
    t: Thick,
    w: usize,
    h: usize,
    /// straight RGBA8 of the colour layer, the height (one byte a pixel)
    col: Vec<u8>,
    hgt: Vec<u8>,
    /// the brush's own paint, and how loaded it is (1 full)
    carry: [f32; 3],
    load: f32,
    last: Option<(f32, f32)>,
    /// the box this move changed (x0, y0, x1, y1, inclusive)
    dirty: Option<(i32, i32, i32, i32)>,
    /// steps written so far this stroke (joined into one when the pen lifts)
    steps: usize,
    paints: HashMap<[u8; 3], Paint>,
    /// how far along the stroke (px), for the bristles' streaks
    run: f32,
}

impl std::fmt::Debug for Oil {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Oil({:?})", self.t)
    }
}

fn paint_of(cache: &mut HashMap<[u8; 3], Paint>, c: [u8; 3]) -> Paint {
    // (colours a little rounded: far fewer to work out, too close to see)
    let key = [c[0] & !3, c[1] & !3, c[2] & !3];
    *cache
        .entry(key)
        .or_insert_with(|| Paint::new(key.map(|v| v as f32 / 255.0)))
}

/// A cheap hash for the bristles' streaks.
fn hash(n: i32) -> f32 {
    let mut x = n as u32 ^ 0x9E37_79B9;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x & 0xffff) as f32 / 65535.0
}

impl Oil {
    /// One dab of oil at (x, y), `r` px across its radius, moving in direction `dir`.
    fn dab(&mut self, x: f32, y: f32, r: f32, dir: (f32, f32), wet: &mut [u8], thick: f32) {
        let (w, h) = (self.w as i32, self.h as i32);
        let (x0, x1) = (
            ((x - r).floor() as i32).max(0),
            ((x + r).ceil() as i32).min(w - 1),
        );
        let (y0, y1) = (
            ((y - r).floor() as i32).max(0),
            ((y + r).ceil() as i32).min(h - 1),
        );
        if x0 > x1 || y0 > y1 {
            return;
        }
        let carry_paint = Paint::new(self.carry);
        let mut picked = [0.0f32; 3];
        let mut picked_w = 0.0f32;
        // across the stroke: the bristles
        let (px_, py_) = (-dir.1, dir.0);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (dx, dy) = (px as f32 + 0.5 - x, py as f32 + 0.5 - y);
                let d = (dx * dx + dy * dy).sqrt() / r;
                if d >= 1.0 {
                    continue;
                }
                let k = (1.0 - d * d).powf(0.7);
                let across = dx * px_ + dy * py_;
                let bristle = 0.7 + 0.3 * hash((across * 1.7).floor() as i32 + 977);
                let i = py as usize * self.w + px as usize;
                let ci = i * 4;
                let pa = self.col[ci + 3] as f32 / 255.0;
                let wv = wet[i] as f32 / 255.0;
                let pc = [self.col[ci], self.col[ci + 1], self.col[ci + 2]];
                // how much of the brush's paint lands here
                let lay = (k * bristle * (0.25 + 0.75 * self.load)).clamp(0.0, 1.0);
                let (out, oa) = if pa < 0.02 {
                    (self.carry, lay)
                } else {
                    // into wet paint: mixed as paint; onto dry: laid over it (covering)
                    let mixed = if wv > 0.02 {
                        let t = lay * (1.0 - 0.45 * wv);
                        pigment::mix(&[(paint_of(&mut self.paints, pc), 1.0 - t), (carry_paint, t)])
                    } else {
                        self.carry
                    };
                    // (the brush picks up wet paint where it's pressed hardest)
                    if wv > 0.0 && d < 0.6 {
                        let f = wv * k * pa;
                        for c in 0..3 {
                            picked[c] += pc[c] as f32 / 255.0 * f;
                        }
                        picked_w += f;
                    }
                    // (more paint over paint: more cover)
                    (mixed, pa + lay * (1.0 - pa))
                };
                let src_a = if pa < 0.02 { oa } else { 1.0 };
                for c in 0..3 {
                    let v = if pa < 0.02 {
                        out[c]
                    } else {
                        // where it's only a touch: partly the old colour
                        let keep = 1.0 - src_a.min(lay * 1.6).min(1.0);
                        out[c] * (1.0 - keep) + (pc[c] as f32 / 255.0) * keep
                    };
                    self.col[ci + c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                self.col[ci + 3] = (oa.max(pa) * 255.0).round() as u8;
                // the paint's thickness: each dab moves it towards the brush's profile, low
                // in the middle and ridged near the edges (where the paint is pushed to);
                // wet paint can be pushed down, dry paint only built on
                // (across the stroke, not round each dab: ridges run along its edges)
                let side = (across.abs() / r).min(1.0);
                let ridge = (-((side - 0.78) / 0.16).powi(2)).exp();
                let target = thick * self.load * (0.38 + 0.62 * ridge) * bristle;
                let hv = self.hgt[i] as f32;
                let a = 0.35 * k.sqrt();
                let moved = hv + (target - hv) * a;
                let nh = if wv > 0.05 { moved } else { hv.max(moved) };
                self.hgt[i] = nh.clamp(0.0, 255.0) as u8;
                wet[i] = wet[i].max((lay * 255.0) as u8);
            }
        }
        if picked_w > 0.0 {
            let avg = picked.map(|v| v / picked_w);
            let take = (picked_w / (r * r * 3.0)).clamp(0.0, 0.25);
            self.carry = pigment::mix2(self.carry, avg, take);
        }
        self.load = (self.load - 0.006).max(0.2);
        let b = self.dirty.get_or_insert((x0, y0, x1, y1));
        *b = (b.0.min(x0), b.1.min(y0), b.2.max(x1), b.3.max(y1));
    }
}

/// The light on `hgt` for the box (x0, y0, x1, y1) of a `w`-wide canvas, where the colour
/// layer `col` has paint: mid-grey where flat, lighter facing the light, darker away, a
/// glint on the steepest ridges. Straight RGBA8 of the box.
pub fn light_box(
    hgt: &[u8],
    col: &[u8],
    w: usize,
    h: usize,
    b: (i32, i32, i32, i32),
    l: Light,
) -> Vec<u8> {
    let (x0, y0, x1, y1) = b;
    let (bw, bh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let mut out = vec![0u8; bw * bh * 4];
    let (az, el) = (l.azimuth.to_radians(), l.elevation.to_radians());
    let dir = [az.cos() * el.cos(), az.sin() * el.cos(), el.sin()];
    let hv = |x: i32, y: i32| -> f32 {
        let (x, y) = (x.clamp(0, w as i32 - 1), y.clamp(0, h as i32 - 1));
        hgt[y as usize * w + x as usize] as f32 / 255.0
    };
    // how steep a height step shows
    let bump = 6.0;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = y as usize * w + x as usize;
            let a = col[i * 4 + 3];
            let o = ((y - y0) as usize * bw + (x - x0) as usize) * 4;
            if a == 0 {
                continue;
            }
            let gx = (hv(x + 1, y) - hv(x - 1, y)) * bump;
            let gy = (hv(x, y + 1) - hv(x, y - 1)) * bump;
            let n = [-gx, -gy, 1.0];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let n = n.map(|v| v / len);
            let diff = n[0] * dir[0] + n[1] * dir[1] + n[2] * dir[2];
            // the glint: the light bounced towards the viewer
            let r = 2.0 * diff * n[2] - dir[2];
            let spec = r.max(0.0).powf(18.0) * (1.0 - n[2]).min(1.0) * 4.0;
            let v = 0.5 + (diff - dir[2]) * 0.9 * l.strength + spec * 0.35 * l.strength;
            let g = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[o..o + 4].copy_from_slice(&[g, g, g, a]);
        }
    }
    out
}

/// The pen on a thick-paint layer.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    if phase == Phase::Down {
        let Some(t) = active(e, s) else {
            return;
        };
        let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
        let col = e.painter.layer_rgba(t.colour);
        let hl = e.painter.layer_rgba(t.height);
        if col.len() != w * h * 4 || hl.len() != w * h * 4 {
            return;
        }
        let c = s.colour;
        e.oil = Some(Oil {
            t,
            w,
            h,
            col,
            hgt: hl
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| if p[3] > 0 { p[0] } else { 0 })
                .collect(),
            carry: [c[0], c[1], c[2]],
            load: 1.0,
            last: None,
            dirty: None,
            steps: 0,
            paints: HashMap::new(),
            run: 0.0,
        });
    }
    let Some(mut oil) = e.oil.take() else {
        return;
    };
    let wet = e
        .wet
        .entry(oil.t.colour)
        .or_insert_with(|| vec![0; oil.w * oil.h]);
    if wet.len() != oil.w * oil.h {
        *wet = vec![0; oil.w * oil.h];
    }
    let r = (s.brush_px() / 2.0).max(1.5);
    // thicker for a firmer press
    let thick = 70.0 + 120.0 * p.pressure.clamp(0.0, 1.0);
    let to = (p.x, p.y);
    // (`last`: where the last dab went; dabs a quarter of the size apart from it, however
    // short each move is)
    match oil.last {
        None => {
            oil.dab(to.0, to.1, r, (1.0, 0.0), wet, thick);
            oil.last = Some(to);
        }
        Some(from) => {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let len = (dx * dx + dy * dy).sqrt();
            let step = (r * 0.25).max(1.0);
            if len >= step {
                let dir = (dx / len, dy / len);
                let mut along = step;
                let mut at = from;
                while along <= len {
                    at = (from.0 + dir.0 * along, from.1 + dir.1 * along);
                    oil.dab(at.0, at.1, r, dir, wet, thick);
                    along += step;
                }
                oil.run += along - step;
                oil.last = Some(at);
            }
        }
    }
    show(e, s, &mut oil);
    if phase == Phase::Up {
        // (the stroke's steps: one)
        for _ in 1..oil.steps {
            e.painter.join_last_edits();
        }
        if oil.steps > 0 {
            s.tooling.history_done += 1;
            s.project.unsaved = true;
        }
    } else {
        e.oil = Some(oil);
    }
}

/// What this move changed written to the three layers (only its box: a long stroke costs
/// no more a move than a short one).
fn show(e: &mut Engine, s: &State, oil: &mut Oil) {
    let Some(b) = oil.dirty.take() else {
        return;
    };
    let (x0, y0, x1, y1) = b;
    let (bw, bh) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let mut col = vec![0u8; bw * bh * 4];
    let mut hgt = vec![0u8; bw * bh * 4];
    for y in 0..bh {
        let src = ((y0 as usize + y) * oil.w + x0 as usize) * 4;
        col[y * bw * 4..(y + 1) * bw * 4].copy_from_slice(&oil.col[src..src + bw * 4]);
        for x in 0..bw {
            let v = oil.hgt[(y0 as usize + y) * oil.w + x0 as usize + x];
            let o = (y * bw + x) * 4;
            hgt[o..o + 4].copy_from_slice(&[v, v, v, if v > 0 { 255 } else { 0 }]);
        }
    }
    // (the light a pixel wider: heights at the box's edge changed its neighbours' slopes)
    let lb = (
        (x0 - 1).max(0),
        (y0 - 1).max(0),
        (x1 + 1).min(oil.w as i32 - 1),
        (y1 + 1).min(oil.h as i32 - 1),
    );
    let light = light_box(&oil.hgt, &oil.col, oil.w, oil.h, lb, s.thick_light);
    let mut n = 0;
    n += e
        .painter
        .replace_region(oil.t.colour, x0, y0, bw as u32, bh as u32, &col) as usize;
    n += e
        .painter
        .replace_region(oil.t.height, x0, y0, bw as u32, bh as u32, &hgt) as usize;
    n += e.painter.replace_region(
        oil.t.light,
        lb.0,
        lb.1,
        (lb.2 - lb.0 + 1) as u32,
        (lb.3 - lb.1 + 1) as u32,
        &light,
    ) as usize;
    oil.steps += n;
}

/// The light of a whole thick-paint layer worked out again (a new light direction): one
/// step.
fn relight(e: &mut Engine, s: &State, t: Thick) -> bool {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let col = e.painter.layer_rgba(t.colour);
    let hl = e.painter.layer_rgba(t.height);
    if col.len() != w * h * 4 || hl.len() != w * h * 4 {
        return false;
    }
    let hgt: Vec<u8> = hl
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| if p[3] > 0 { p[0] } else { 0 })
        .collect();
    let b = (0, 0, w as i32 - 1, h as i32 - 1);
    let light = light_box(&hgt, &col, w, h, b, s.thick_light);
    e.painter
        .replace_region(t.light, 0, 0, w as u32, h as u32, &light)
}

/// The thick-paint actions. Returns whether `a` was one.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        ON => {
            let id = e.painter.active_layer();
            if s.thick
                .iter()
                .any(|t| t.colour == id || t.height == id || t.light == id)
            {
                return true;
            }
            let name = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.props.name.clone())
                .unwrap_or_default();
            // its height (hidden), then its light just above it (under the height)
            use super::tools::colour::{activate, layer_above};
            let height = layer_above(e, s, id, &format!("{name} · paint height"));
            let light = layer_above(e, s, id, &format!("{name} · paint light"));
            if height == 0 || light == 0 {
                activate(e, s, id);
                return true;
            }
            if height == id || light == id || height == light {
                return true;
            }
            let set = |e: &mut Engine, lid: u32, f: &dyn Fn(&mut brush::LayerProps)| {
                if let Some(l) = e.painter.layers().iter().find(|l| l.id == lid) {
                    let mut p = l.props.clone();
                    f(&mut p);
                    e.painter.set_layer_props(lid, p, true);
                }
            };
            set(e, height, &|p| {
                p.visible = false;
                p.locked = true;
            });
            set(e, light, &|p| {
                p.blend = brush::Blend::Overlay;
                p.clip = true;
                p.locked = true;
            });
            s.thick.push(Thick {
                colour: id,
                height,
                light,
            });
            activate(e, s, id);
            // (what's on it already: lit as flat paint)
            let Some(&t) = s.thick.last() else {
                return true;
            };
            relight(e, s, t);
            s.project.unsaved = true;
        }
        OFF => {
            let id = e.painter.active_layer();
            s.thick.retain(|t| t.colour != id);
            e.wet.remove(&id);
            s.project.unsaved = true;
        }
        DRY => {
            for w in e.wet.values_mut() {
                w.fill(0);
            }
            s.project.note = "The paint is dry: new strokes lie over it.".into();
        }
        x if x.starts_with(LIGHT) => {
            let v: Vec<f32> = x[LIGHT.len()..]
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            let [az, el, st] = v[..] else {
                return true;
            };
            s.thick_light = Light {
                azimuth: az.rem_euclid(360.0),
                elevation: el.clamp(5.0, 90.0),
                strength: st.clamp(0.0, 1.0),
            };
            let all = s.thick.clone();
            let mut n = 0;
            for t in all {
                n += relight(e, s, t) as usize;
            }
            for _ in 1..n {
                e.painter.join_last_edits();
            }
            s.project.unsaved = true;
        }
        _ => return false,
    }
    true
}

/// The helpers' timeline follows the layer's: each helper track's cels are the layer's
/// cels (the same holds, marks and order), each with the helper's own drawing for the
/// layer's drawing there (made the first time it's needed, kept in `s.thick_drawings`).
/// Done every tick, before the history records: a hold changed, a drawing added, moved or
/// deleted on the layer, and its helpers change with it in the same step. Returns whether
/// anything changed.
pub fn follow(e: &mut Engine, s: &mut State) -> bool {
    let mut changed = false;
    let list = s.thick.clone();
    for t in list {
        let Some(ci) = s.sheet.tracks.iter().position(|x| x.layer == t.colour) else {
            continue;
        };
        let colour = s.sheet.tracks[ci].clone();
        for helper in [t.height, t.light] {
            let Some(hi) = s.sheet.tracks.iter().position(|x| x.layer == helper) else {
                continue;
            };
            // (a project from before: its helper's drawings matched by place, once)
            if !s.thick_drawings.keys().any(|(l, _)| *l == helper) {
                let had: Vec<u32> = s.sheet.tracks[hi].cels.iter().map(|c| c.drawing).collect();
                for (c, h) in colour.cels.iter().zip(had) {
                    if c.drawing != 0 && h != 0 {
                        s.thick_drawings.insert((helper, c.drawing), h);
                    }
                }
            }
            let mut cels = colour.cels.clone();
            for c in &mut cels {
                if c.drawing == 0 {
                    continue;
                }
                c.drawing = match s.thick_drawings.get(&(helper, c.drawing)) {
                    Some(&d) => d,
                    None => {
                        let d = e.painter.new_drawing();
                        s.thick_drawings.insert((helper, c.drawing), d);
                        d
                    }
                };
            }
            let h = &mut s.sheet.tracks[hi];
            if h.cels != cels || h.kind != colour.kind {
                h.cels = cels;
                h.kind = colour.kind;
                changed = true;
            }
        }
    }
    changed
}

/// As the project keeps them (`extra.thickPaint`, by the file's layer ids via `fid`).
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    if s.thick.is_empty() {
        return None;
    }
    let list: Vec<Value> = s
        .thick
        .iter()
        .filter_map(|t| {
            Some(
                json!({"colour": fid(t.colour)?, "height": fid(t.height)?, "light": fid(t.light)?}),
            )
        })
        .collect();
    // (which helper drawing goes with which of the layer's: by the file's layer ids)
    let drawings: Vec<Value> = s
        .thick_drawings
        .iter()
        .filter_map(|((l, c), h)| Some(json!([fid(*l)?, c, h])))
        .collect();
    Some(json!({ "layers": list, "light": s.thick_light, "drawings": drawings }))
}

/// The helper drawings that go with the layer's drawings ((helper layer, layer's drawing)
/// → helper's drawing; painter layer ids via `pid`).
pub type Drawings = std::collections::BTreeMap<(u32, u32), u32>;

pub fn drawings_from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> Drawings {
    let mut out = Drawings::new();
    let Some(list) = v.and_then(|v| v.get("drawings")).and_then(Value::as_array) else {
        return out;
    };
    for x in list {
        let n = |i: usize| {
            x.get(i)
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
        };
        if let (Some(l), Some(c), Some(h)) = (n(0).and_then(&pid), n(1), n(2)) {
            out.insert((l, c), h);
        }
    }
    out
}

/// Read back (the painter's ids via `pid`); layers no longer there are left out.
pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> (Vec<Thick>, Light) {
    let Some(v) = v else {
        return (Vec::new(), Light::default());
    };
    let light: Light = v
        .get("light")
        .and_then(|l| serde_json::from_value(l.clone()).ok())
        .unwrap_or_default();
    let id = |t: &Value, k: &str| -> Option<u32> { pid(u32::try_from(t.get(k)?.as_u64()?).ok()?) };
    let list = v
        .get("layers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    Some(Thick {
                        colour: id(t, "colour")?,
                        height: id(t, "height")?,
                        light: id(t, "light")?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (list, light)
}
