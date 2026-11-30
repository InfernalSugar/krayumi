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
pub const DAB_WORDS: usize = 40;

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

const F_NORMAL: u32 = 1;
const F_ERASER: u32 = 2;
const F_LOCK: u32 = 4;
const F_NORMAL_PAINT: u32 = 8;
const F_ERASER_PAINT: u32 = 16;
const F_LOCK_PAINT: u32 = 32;
const F_COLORIZE: u32 = 64;
const F_POSTERIZE: u32 = 128;
const F_STYLED: u32 = 256;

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
        let mut pic = |g: &Arc<Gray>| -> u32 {
            *known.entry(Arc::as_ptr(g)).or_insert_with(|| {
                out.pictures.push(GpuPicture {
                    id: picture_id(g),
                    tex: g.clone(),
                });
                (out.pictures.len() - 1) as u32
            })
        };
        if let Some(w) = words(r, &mut pic, &mut out.stamps) {
            out.words.push(w);
        }
    }
    out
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
        if lock_alpha != 0.0 && color_a != 0.0 {
            w[D_OP_LOCK] =
                fix(lock_alpha * opaque_f * (1.0 - colorize) * (1.0 - posterize) * (1.0 - paint));
            flags |= F_LOCK;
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
        if lock_alpha != 0.0 && color_a != 0.0 {
            w[D_OP_LOCK_PAINT] =
                fix(lock_alpha * opaque_f * (1.0 - colorize) * (1.0 - posterize) * paint).max(150);
            flags |= F_LOCK_PAINT;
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
        if let Some(g) = &st.grain {
            w[D_GRAIN] = pic(&g.tex);
            w[D_GRAIN_SCALE] = f(g.scale.max(0.05));
            w[D_GRAIN_STRENGTH] = f(g.strength.clamp(0.0, 1.0));
        }
    }
    w[D_FLAGS] = flags;
    Some(w)
}
