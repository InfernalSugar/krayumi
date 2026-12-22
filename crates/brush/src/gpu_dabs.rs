//! A stroke's dabs for the GPU to paint (the app's compositor, `krayumi_gpu::Compositor::paint`):
//! each dab as hokusai's `draw_dab_default` sets it up (its mask's shape, the colour and every
//! blend pass's opacity in fix15, worked out here exactly as the CPU does) and its texture (as
//! [`DabStyle::factor`] turns and scales it), as words the shader reads (`dabs.wgsl`, `D_*`).
//!
//! The painter records a stroke's dabs instead of painting them when the GPU paints it
//! ([`crate::Painter::set_gpu_strokes`]), hands them out as they come
//! ([`crate::Painter::take_gpu_dabs`]), and takes the tiles back when it ends
//! ([`crate::Painter::end_stroke_gpu`]).

use std::collections::HashMap;
use std::sync::Arc;

use crate::Recorded;
use crate::texture::Gray;

/// A dab's words (the shader's `DAB_WORDS`).
pub const DAB_WORDS: usize = 46;

/// No picture.
pub const NO_PICTURE: u32 = u32::MAX;

// the words (see `dabs.wgsl`)
const D_X: usize = 0;
const D_Y: usize = 1;
const D_R: usize = 2;
const D_HARD: usize = 3;
const D_ASPECT: usize = 4;
const D_CS: usize = 5;
const D_SN: usize = 6;
const D_AA: usize = 7;
const D_INV_R2: usize = 8;
const D_K1: usize = 9;
const D_K2: usize = 10;
const D_SRC: usize = 11;
const D_FLAGS: usize = 14;
const D_OP_NORMAL: usize = 15;
const D_COLOR_A: usize = 16;
const D_OP_LOCK: usize = 17;
const D_OP_NORMAL_PAINT: usize = 18;
const D_OP_LOCK_PAINT: usize = 19;
const D_OP_COLORIZE: usize = 20;
const D_OP_POSTERIZE: usize = 21;
const D_POSTERIZE_NUM: usize = 22;
const D_TIP: usize = 23;
const D_TIP_CS: usize = 24;
const D_TIP_SN: usize = 25;
const D_TIP_R: usize = 26;
const D_TIP_ASPECT: usize = 27;
const D_DUAL: usize = 28;
const D_STAMP_FIRST: usize = 29;
const D_STAMP_N: usize = 30;
const D_GRAIN: usize = 31;
const D_GRAIN_SCALE: usize = 32;
const D_GRAIN_STRENGTH: usize = 33;
const D_SMUDGE: usize = 34;
const D_GRAIN_OX: usize = 35;
const D_GRAIN_OY: usize = 36;
const D_GRAIN_CS: usize = 37;
const D_GRAIN_SN: usize = 38;
const D_GRAIN_MODE: usize = 39;
// a clone dab's: where it copies from (whole px, as i32) and heal's shift (straight sRGB)
const D_CLONE_DX: usize = 40;
const D_CLONE_DY: usize = 41;
const D_SHIFT: usize = 42;
// a smear dab's (bristle): the pixel it reads, smear, the hair's colour (linear)
const D_PICK_X: usize = 40;
const D_PICK_Y: usize = 41;
const D_PICK_SMEAR: usize = 42;
const D_PICK_COLOUR: usize = 43;

/// A smudging dab's smudging's words (the shader's `SMUDGE_WORDS`, `S_*` there).
pub const SMUDGE_WORDS: usize = 24;

// its flags
const S_WARP: u32 = 512;
const S_RESET: u32 = 1;
const S_UPDATE: u32 = 2;
const S_SAMPLE: u32 = 4;
const S_PIGMENT: u32 = 8;
const S_PAINTS: u32 = 16;
const S_NORMAL: u32 = 32;
const S_LOCK: u32 = 64;
const S_NORMAL_PAINT: u32 = 128;
const S_LOCK_PAINT: u32 = 256;

const F_NORMAL: u32 = 1;
const F_ERASER: u32 = 2;
const F_LOCK: u32 = 4;
const F_NORMAL_PAINT: u32 = 8;
const F_ERASER_PAINT: u32 = 16;
const F_LOCK_PAINT: u32 = 32;
const F_COLORIZE: u32 = 64;
const F_POSTERIZE: u32 = 128;
const F_STYLED: u32 = 256;
const F_SMUDGE: u32 = 512;
const F_CLONE: u32 = 1024;
const F_SHIFT: u32 = 2048;
const F_CLONE_LOCK: u32 = 4096;
const F_PICK: u32 = 8192;
const F_WARP: u32 = 16384;

/// A picture dabs are textured with: an id for its pixels (the same pixels, the same id) and
/// the picture.
#[derive(Debug, Clone)]
pub struct GpuPicture {
    pub id: u64,
    pub tex: Arc<Gray>,
}

/// Dabs for the GPU: their words (a dab's pictures named by their place in `pictures`, its
/// dual-tip stamps by their place in `stamps`), in the order they're painted.
#[derive(Debug, Clone, Default)]
pub struct GpuDabs {
    /// the layer they're painted on
    pub layer: u32,
    pub words: Vec<[u32; DAB_WORDS]>,
    pub stamps: Vec<[f32; 3]>,
    pub pictures: Vec<GpuPicture>,
    /// smudging dabs' smudging (a dab names its own), and the pixels pigment reads take
    /// (tile x, tile y, x | y << 8, mask)
    pub smudge: Vec<[u32; SMUDGE_WORDS]>,
    pub samples: Vec<[u32; 4]>,
    /// a blend stroke's (a brush blend mode, a glaze, a dual brush): the dabs are painted
    /// into a buffer of the stroke's own, laid over the layer as it was before it
    pub blend: Option<Box<GpuBlend>>,
}

/// Tiles as they were (None: nothing there), by their keys.
pub type TilesAsWere = Vec<((i32, i32), Option<Box<hokusai::TilePixels>>)>;

/// What a blend stroke's batch of dabs needs besides its dabs (see
/// [`crate::Painter::take_gpu_dabs`]): how the buffer is laid, the dual brush's own dabs
/// (onto its mask), the layer as it was where the batch first reaches, and the tiles to lay.
#[derive(Debug, Clone, Default)]
pub struct GpuBlend {
    /// the blend mode (`Blend::index`), the opacity it's laid at, alpha lock
    pub mode: u32,
    pub cap: f32,
    pub keep_alpha: bool,
    /// a dual brush: how its mask thins the buffer (1 multiply, 2 subtract, 3 hard) and
    /// its dabs
    pub dual: Option<(u32, GpuDabs)>,
    /// the layer's tiles as they were before the stroke, where this batch first reaches
    pub before: TilesAsWere,
    /// the stroke's first batch: the buffer, mask and copy start empty
    pub first: bool,
    /// the tiles laid again
    pub keys: Vec<(i32, i32)>,
}

impl GpuDabs {
    /// Whether any dab smudges (they're painted one after another, each reading the canvas).
    pub fn smudges(&self) -> bool {
        !self.smudge.is_empty()
    }
}

impl GpuDabs {
    /// The words of dab `i` with its pictures renumbered (`number` of a place in `pictures`).
    pub fn with_pictures(&self, i: usize, number: &[u32]) -> [u32; DAB_WORDS] {
        let mut w = self.words[i];
        for k in [D_TIP, D_DUAL, D_GRAIN] {
            if w[k] != NO_PICTURE {
                w[k] = number[w[k] as usize];
            }
        }
        w
    }
}

/// An id for a picture's pixels.
fn picture_id(g: &Gray) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (g.w, g.h).hash(&mut h);
    g.px.hash(&mut h);
    h.finish()
}

/// Recorded dabs as words for the GPU.
pub(crate) fn batch(layer: u32, recs: &[Recorded]) -> GpuDabs {
    let mut out = GpuDabs {
        layer,
        ..Default::default()
    };
    let mut known: HashMap<*const Gray, u32> = HashMap::new();
    for r in recs {
        // (a Deform step: no dab, its numbers in a smudging entry; its box what it moves)
        if let Some(wp) = &r.warp {
            let mut w = [0u32; DAB_WORDS];
            w[D_TIP] = NO_PICTURE;
            w[D_DUAL] = NO_PICTURE;
            w[D_GRAIN] = NO_PICTURE;
            w[D_X] = r.dab.x.to_bits();
            w[D_Y] = r.dab.y.to_bits();
            w[D_R] = r.dab.radius.to_bits();
            w[D_FLAGS] = F_SMUDGE | F_WARP;
            w[D_SMUDGE] = out.smudge.len() as u32;
            out.smudge.push(warp_words(wp));
            out.words.push(w);
            continue;
        }
        let mut pic = |g: &Arc<Gray>| -> u32 {
            *known.entry(Arc::as_ptr(g)).or_insert_with(|| {
                out.pictures.push(GpuPicture {
                    id: picture_id(g),
                    tex: g.clone(),
                });
                (out.pictures.len() - 1) as u32
            })
        };
        // (a clone dab: its coverage is a solid white dab's, the copy the GPU's)
        let solid;
        let r = match &r.clone {
            Some(_) => {
                solid = Recorded {
                    dab: crate::clone::solid(&r.dab),
                    style: r.style.clone(),
                    heading: r.heading,
                    pressure: r.pressure,
                    smudge: None,
                    clone: None,
                    pick: None,
                    warp: None,
                };
                (&solid, r.clone.as_deref())
            }
            None => (r, None),
        };
        let (r, cloned) = r;
        if let Some(mut w) = words(r, &mut pic, &mut out.stamps) {
            w[D_SMUDGE] = NO_PICTURE;
            if let Some(p) = &r.pick {
                w[D_FLAGS] |= F_PICK;
                w[D_PICK_X] = p.at.0 as i32 as u32;
                w[D_PICK_Y] = p.at.1 as i32 as u32;
                w[D_PICK_SMEAR] = p.smear.to_bits();
                for (i, v) in p.colour.iter().enumerate() {
                    w[D_PICK_COLOUR + i] = v.to_bits();
                }
            }
            if let Some(c) = cloned {
                w[D_FLAGS] |= F_CLONE;
                w[D_CLONE_DX] = c.dx as u32;
                w[D_CLONE_DY] = c.dy as u32;
                if c.lock {
                    w[D_FLAGS] |= F_CLONE_LOCK;
                }
                if let Some(k) = c.shift {
                    w[D_FLAGS] |= F_SHIFT;
                    for (i, v) in k.iter().enumerate() {
                        w[D_SHIFT + i] = v.to_bits();
                    }
                }
            }
            if let Some(sm) = &r.smudge {
                w[D_SMUDGE] = out.smudge.len() as u32;
                // (the passes whose colour alpha decides them are the GPU's to pick)
                w[D_FLAGS] = (w[D_FLAGS]
                    & !(F_NORMAL
                        | F_ERASER
                        | F_LOCK
                        | F_NORMAL_PAINT
                        | F_ERASER_PAINT
                        | F_LOCK_PAINT))
                    | F_SMUDGE;
                out.smudge.push(smudge_words(r, sm, &mut out.samples));
            }
            out.words.push(w);
        } else if let Some(sm) = r.smudge.as_ref().filter(|s| s.op.update || s.op.reset) {
            // (a dab that paints nothing still smudges)
            let mut w = [0u32; DAB_WORDS];
            w[D_TIP] = NO_PICTURE;
            w[D_DUAL] = NO_PICTURE;
            w[D_GRAIN] = NO_PICTURE;
            w[D_FLAGS] = F_SMUDGE;
            w[D_SMUDGE] = out.smudge.len() as u32;
            let mut sw = smudge_words(r, sm, &mut out.samples);
            sw[0] &= !S_PAINTS;
            out.smudge.push(sw);
            out.words.push(w);
        }
    }
    out
}

/// A Deform step as smudging-entry words (the shader's `warp`): its middle, reach, mode,
/// strength, direction, step and the margin it reads past its reach.
fn warp_words(w: &crate::engines::Warp) -> [u32; SMUDGE_WORDS] {
    use crate::engines::Deform;
    let f = |v: f32| v.to_bits();
    let mut o = [0u32; SMUDGE_WORDS];
    o[0] = S_WARP;
    o[2] = f(w.c[0]);
    o[3] = f(w.c[1]);
    o[4] = f(w.reach.max(1.0));
    o[5] = match w.mode {
        Deform::Push => 0,
        Deform::Grow => 1,
        Deform::Shrink => 2,
        Deform::Swirl => 3,
        Deform::Smear => 4,
    };
    o[6] = f(w.strength);
    o[7] = f(w.dir[0]);
    o[8] = f(w.dir[1]);
    o[9] = f(w.step);
    o[10] = w.margin() as u32;
    o
}

/// A smudging dab's smudging as words; its pigment read's pixels go into `samples`.
fn smudge_words(
    r: &Recorded,
    sm: &crate::Smudged,
    samples: &mut Vec<[u32; 4]>,
) -> [u32; SMUDGE_WORDS] {
    let op = &sm.op;
    let d = &r.dab;
    let f = |v: f32| v.to_bits();
    let mut w = [0u32; SMUDGE_WORDS];
    let lock_alpha = d.lock_alpha.clamp(0.0, 1.0);
    let colorize = d.colorize.clamp(0.0, 1.0);
    let posterize = d.posterize.clamp(0.0, 1.0);
    let paint = d.paint.clamp(0.0, 1.0);
    let normal_f = (1.0 - lock_alpha) * (1.0 - colorize) * (1.0 - posterize);
    let mut flags = 0;
    if op.reset {
        flags |= S_RESET;
    }
    if op.update {
        flags |= S_UPDATE;
    }
    if op.sample {
        flags |= S_SAMPLE;
    }
    if op.sample_paint > 0.0 {
        flags |= S_PIGMENT;
    }
    if sm.paints {
        flags |= S_PAINTS;
    }
    if paint < 1.0 && normal_f != 0.0 {
        flags |= S_NORMAL;
    }
    if paint < 1.0 && lock_alpha != 0.0 {
        flags |= S_LOCK;
    }
    if paint > 0.0 && normal_f != 0.0 {
        flags |= S_NORMAL_PAINT;
    }
    if paint > 0.0 && lock_alpha != 0.0 {
        flags |= S_LOCK_PAINT;
    }
    w[0] = flags;
    w[1] = sm.pen;
    w[2] = f(op.at.0);
    w[3] = f(op.at.1);
    // (the legacy read's radius, at least 1, and its mask's numbers, as `get_color_default`)
    let radius = op.radius.max(1.0);
    w[4] = f(radius);
    w[5] = samples.len() as u32;
    w[6] = op.pigment.len() as u32;
    samples.extend(
        op.pigment
            .iter()
            .map(|&(tx, ty, lx, ly, m)| [tx as u32, ty as u32, lx as u32 | (ly as u32) << 8, m]),
    );
    w[7] = f(op.sample_paint);
    w[8] = f(op.fac);
    w[9] = f(op.op_lim);
    w[10] = f(op.paint_mode);
    w[11] = f(op.amount);
    w[12] = f(op.base[0]);
    w[13] = f(op.base[1]);
    w[14] = f(op.base[2]);
    for (k, c) in op.change.iter().enumerate() {
        w[15 + k] = f(*c);
    }
    w[20] = f(op.eraser);
    // (`blend_normal_paint` takes at least 150 of this; `..._and_eraser_paint` doesn't)
    let opaque_f = d.opaque.clamp(0.0, 1.0);
    w[21] = (normal_f * opaque_f * paint * 32768.0) as u32;
    w[22] = f(1.0 / (radius * radius));
    w[23] = f(if radius < 3.0 {
        let s = if radius > 1.0 { radius - 1.0 } else { 0.0 };
        s * s / 1.0
    } else {
        -1.0
    });
    w
}

/// One dab's words (None: it paints nothing, as `draw_dab_default` rejects it).
fn words(
    r: &Recorded,
    pic: &mut impl FnMut(&Arc<Gray>) -> u32,
    stamps: &mut Vec<[f32; 3]>,
) -> Option<[u32; DAB_WORDS]> {
    let dab = &r.dab;
    if dab.radius < 0.1 || dab.hardness <= 0.0 || dab.opaque <= 0.0 {
        return None;
    }
    let mut w = [0u32; DAB_WORDS];
    let f = |v: f32| v.to_bits();
    // ---- as `draw_dab_default` sets the dab up ----
    let radius = dab.radius;
    let aspect = dab.aspect_ratio.max(1.0);
    let angle = ((dab.angle / 360.0 * 2.0) as f64 * std::f64::consts::PI) as f32;
    let (cs, sn) = (angle.cos(), angle.sin());
    let r_aa_start = if radius < 3.0 {
        let start = if radius > 1.0 { radius - 1.0 } else { 0.0 };
        start * start / aspect
    } else {
        -1.0
    };
    let c = |v: f32| v.clamp(0.0, 1.0);
    let src = [c(dab.color.r), c(dab.color.g), c(dab.color.b)].map(|v| (v * 32768.0) as u32);
    let color_a = dab.alpha_eraser.clamp(0.0, 1.0);
    let opaque_f = dab.opaque.clamp(0.0, 1.0);
    let hardness = dab.hardness.clamp(0.0, 1.0);
    let lock_alpha = dab.lock_alpha.clamp(0.0, 1.0);
    let colorize = dab.colorize.clamp(0.0, 1.0);
    let posterize = dab.posterize.clamp(0.0, 1.0);
    let posterize_num = dab.posterize_num.clamp(1.0, 128.0) as u32;
    let paint = dab.paint.clamp(0.0, 1.0);
    let normal_f = (1.0 - lock_alpha) * (1.0 - colorize) * (1.0 - posterize);
    let fix = |v: f32| -> u32 { (v * 32768.0) as u32 };
    let mut flags = 0u32;
    if paint < 1.0 {
        if normal_f != 0.0 {
            w[D_OP_NORMAL] = fix(normal_f * opaque_f * (1.0 - paint));
            flags |= if color_a == 1.0 { F_NORMAL } else { F_ERASER };
        }
        // (worked out even when the colour's alpha leaves it out: a smudging dab's alpha is
        // the GPU's)
        if lock_alpha != 0.0 {
            w[D_OP_LOCK] =
                fix(lock_alpha * opaque_f * (1.0 - colorize) * (1.0 - posterize) * (1.0 - paint));
            if color_a != 0.0 {
                flags |= F_LOCK;
            }
        }
    }
    if paint > 0.0 {
        if normal_f != 0.0 {
            let op = fix(normal_f * opaque_f * paint);
            if color_a == 1.0 {
                // (`blend_normal_paint` takes at least 150)
                w[D_OP_NORMAL_PAINT] = op.max(150);
                flags |= F_NORMAL_PAINT;
            } else {
                w[D_OP_NORMAL_PAINT] = op;
                flags |= F_ERASER_PAINT;
            }
        }
        if lock_alpha != 0.0 {
            w[D_OP_LOCK_PAINT] =
                fix(lock_alpha * opaque_f * (1.0 - colorize) * (1.0 - posterize) * paint).max(150);
            if color_a != 0.0 {
                flags |= F_LOCK_PAINT;
            }
        }
    }
    if colorize != 0.0 {
        w[D_OP_COLORIZE] = fix(colorize * opaque_f);
        flags |= F_COLORIZE;
    }
    if posterize != 0.0 {
        w[D_OP_POSTERIZE] = fix(posterize * opaque_f);
        w[D_POSTERIZE_NUM] = posterize_num;
        flags |= F_POSTERIZE;
    }
    w[D_X] = f(dab.x);
    w[D_Y] = f(dab.y);
    w[D_R] = f(radius);
    w[D_HARD] = f(hardness);
    w[D_ASPECT] = f(aspect);
    w[D_CS] = f(cs);
    w[D_SN] = f(sn);
    w[D_AA] = f(r_aa_start);
    w[D_INV_R2] = f(1.0 / (radius * radius));
    w[D_K1] = f(1.0 - 1.0 / hardness);
    w[D_K2] = f(hardness / (1.0 - hardness));
    w[D_SRC..D_SRC + 3].copy_from_slice(&src);
    w[D_COLOR_A] = fix(color_a);
    // ---- the texture, as `DabStyle::factor` turns and scales it ----
    w[D_TIP] = NO_PICTURE;
    w[D_DUAL] = NO_PICTURE;
    w[D_GRAIN] = NO_PICTURE;
    if let Some(st) = r.style.as_deref().filter(|s| !s.is_plain()) {
        flags |= F_STYLED;
        if let Some(tip) = &st.tip {
            let a = if let (Some(off), Some(h)) = (st.heading, r.heading) {
                h + off.to_radians()
            } else if dab.aspect_ratio > 1.01 || st.stamp {
                dab.angle.to_radians()
            } else {
                0.0
            };
            let r = dab.radius.max(0.1)
                / if st.stamp {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
            w[D_TIP] = pic(tip);
            w[D_TIP_CS] = f(a.cos());
            w[D_TIP_SN] = f(a.sin());
            w[D_TIP_R] = f(r);
            w[D_TIP_ASPECT] = f(dab.aspect_ratio.max(1.0));
        }
        if let Some(d) = &st.dual {
            let s = st.stamps(dab);
            w[D_DUAL] = pic(&d.tip);
            w[D_STAMP_FIRST] = stamps.len() as u32;
            w[D_STAMP_N] = s.len() as u32;
            stamps.extend(s.iter().map(|&(x, y, r)| [x, y, r]));
        }
        if let (Some(g), Some(at)) = (&st.grain, st.grain_at(dab, r.heading, r.pressure)) {
            w[D_GRAIN] = pic(&g.tex);
            w[D_GRAIN_SCALE] = f(g.scale.max(0.05));
            w[D_GRAIN_STRENGTH] = f(at.strength);
            w[D_GRAIN_OX] = f(at.ox);
            w[D_GRAIN_OY] = f(at.oy);
            w[D_GRAIN_CS] = f(at.cs);
            w[D_GRAIN_SN] = f(at.sn);
            w[D_GRAIN_MODE] = at.subtract as u32;
        }
    }
    w[D_FLAGS] = flags;
    Some(w)
}

// ---- smudging, as the GPU does it ----

/// A pen's smudge bucket and its last canvas read (premultiplied colour and alpha each).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Bucket {
    pub(crate) smudge: [f32; 4],
    pub(crate) prev: [f32; 4],
}

/// A smudging dab's smudging, here (the GPU's `smudge` pass does the same, step by step):
/// hokusai's `update_smudge_color` (the canvas read by `read`) then `apply_smudge` and the
/// colour dynamics. The dab's colour and `alpha_eraser`, or None when the read says it
/// paints nothing (`smudge_transparency`).
pub(crate) fn smudge_colour(
    b: &mut Bucket,
    op: &hokusai::surface::SmudgeOp,
    read: impl FnOnce() -> hokusai::color::RgbaF32,
) -> Option<([f32; 3], f32)> {
    use hokusai::color::{Hsv, hsl_to_rgb, hsv_to_rgb, rgb_to_hsl, rgb_to_hsv};
    if op.reset {
        *b = Bucket::default();
    }
    if op.update {
        let s = if op.sample {
            let c = read();
            let lim = op.op_lim;
            if (lim > 0.0 && c.a < lim) || (lim < 0.0 && c.a > -lim) {
                return None;
            }
            b.prev = [c.r, c.g, c.b, c.a];
            b.prev
        } else {
            b.prev
        };
        let fac = op.fac;
        if op.paint_mode > 0.0 {
            if s[3] > 0.01 {
                b.smudge = hokusai::spectral::mix_colors(b.smudge, s, fac, op.paint_mode);
            } else {
                b.smudge[3] = (b.smudge[3] + s[3]) * 0.5;
            }
        } else {
            let fac_new = (1.0 - fac) * s[3];
            b.smudge[0] = b.smudge[0] * fac + s[0] * fac_new;
            b.smudge[1] = b.smudge[1] * fac + s[1] * fac_new;
            b.smudge[2] = b.smudge[2] * fac + s[2] * fac_new;
            b.smudge[3] = (b.smudge[3] * fac + (1.0 - fac) * s[3]).clamp(0.0, 1.0);
        }
    }
    // apply_smudge
    let amt = op.amount.clamp(0.0, 1.0);
    let base = op.base;
    let target = ((1.0 - amt) + amt * b.smudge[3]).clamp(0.0, 1.0);
    let mixed = if amt <= 0.0 || target <= 0.0 {
        base
    } else if op.paint_mode > 0.0 {
        let m = hokusai::spectral::mix_colors(
            b.smudge,
            [base[0], base[1], base[2], 1.0],
            amt,
            op.paint_mode,
        );
        [m[0], m[1], m[2]].map(|v| v.clamp(0.0, 1.0))
    } else {
        let k = 1.0 - amt;
        [0, 1, 2].map(|i| ((amt * b.smudge[i] + k * base[i]) / target).clamp(0.0, 1.0))
    };
    // the colour dynamics, after
    let [dh, dhsv_s, dv, dl, dhsl_s] = op.change;
    let [mut r, mut g, mut bl] = mixed;
    if dh != 0.0 || dhsv_s != 0.0 || dv != 0.0 {
        let mut hsv = rgb_to_hsv(r, g, bl);
        hsv.h = (hsv.h + dh).rem_euclid(1.0);
        hsv.s = (hsv.s + hsv.s * hsv.v * dhsv_s).clamp(0.0, 1.0);
        hsv.v = (hsv.v + dv).clamp(0.0, 1.0);
        let c = hsv_to_rgb(Hsv { ..hsv });
        (r, g, bl) = (c.r, c.g, c.b);
    }
    if dl != 0.0 || dhsl_s != 0.0 {
        let mut hsl = rgb_to_hsl(r, g, bl);
        hsl.l = (hsl.l + dl).clamp(0.0, 1.0);
        let edge = (1.0 - hsl.l).abs().min(hsl.l.abs());
        hsl.s = (hsl.s + hsl.s * edge * 2.0 * dhsl_s).clamp(0.0, 1.0);
        let c = hsl_to_rgb(hsl);
        (r, g, bl) = (c.r, c.g, c.b);
    }
    Some(([r, g, bl], (target * (1.0 - op.eraser)).clamp(0.0, 1.0)))
}
