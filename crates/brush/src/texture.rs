//! Brush textures, painted on top of what libmypaint draws:
//!
//! - **Grain**: a paper texture fixed to the canvas (Procreate's "texturized"
//!   grain, Photoshop's Texture), or moving with each dab (Procreate's "moving"
//!   grain); the paint thins out in its low spots. See [`GrainMore`].
//! - **Tip**: a picture as the dab's shape (Photoshop sampled brushes, Procreate
//!   shapes), turned with the dab's angle and squashed by its aspect ratio.
//! - **Dual brush**: a second tip, stamped a few times at random inside each
//!   dab; paint lands only where the two overlap (Photoshop's Dual Brush).
//!
//! Each dab is drawn by libmypaint as usual; then the change it made to every
//! pixel is scaled by [`DabStyle::factor`] (see `UndoSurface::draw_dab`).

use hokusai::Dab;

/// An 8-bit grey picture (255 = full paint).
#[derive(Debug, Clone, PartialEq)]
pub struct Gray {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn new(w: u32, h: u32, px: Vec<u8>) -> Option<Self> {
        (w > 0 && h > 0 && px.len() == (w * h) as usize).then_some(Self { w, h, px })
    }

    #[inline]
    fn at(&self, x: i64, y: i64) -> f32 {
        self.px[y as usize * self.w as usize + x as usize] as f32 / 255.0
    }

    /// Bilinear sample at texel (x, y), repeating the picture.
    #[inline]
    pub fn wrap(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (w, h) = (self.w as i64, self.h as i64);
        // (grains are 128 or 256 px: wrapping is a mask, not a division)
        let (xa, xb, ya, yb) = if self.w.is_power_of_two() && self.h.is_power_of_two() {
            (
                x0 & (w - 1),
                (x0 + 1) & (w - 1),
                y0 & (h - 1),
                (y0 + 1) & (h - 1),
            )
        } else {
            (
                x0.rem_euclid(w),
                (x0 + 1).rem_euclid(w),
                y0.rem_euclid(h),
                (y0 + 1).rem_euclid(h),
            )
        };
        let (ra, rb) = (ya as usize * self.w as usize, yb as usize * self.w as usize);
        let p = |i: usize| self.px[i] as f32;
        let top = p(ra + xa as usize) * (1.0 - tx) + p(ra + xb as usize) * tx;
        let bot = p(rb + xa as usize) * (1.0 - tx) + p(rb + xb as usize) * tx;
        (top * (1.0 - ty) + bot * ty) * (1.0 / 255.0)
    }

    /// Bilinear sample at (u, v) in 0–1 over the whole picture; 0 outside.
    pub fn clamp(&self, u: f32, v: f32) -> f32 {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return 0.0;
        }
        let (w, h) = (self.w as i64, self.h as i64);
        let (fx, fy) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let s = |x: i64, y: i64| self.at(x.clamp(0, w - 1), y.clamp(0, h - 1));
        let top = s(x0, y0) * (1.0 - tx) + s(x0 + 1, y0) * tx;
        let bottom = s(x0, y0 + 1) * (1.0 - tx) + s(x0 + 1, y0 + 1) * tx;
        top * (1.0 - ty) + bottom * ty
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grain {
    pub tex: std::sync::Arc<Gray>,
    /// canvas pixels per texel
    pub scale: f32,
    /// 0 (no grain) … 1 (the low spots get no paint)
    pub strength: f32,
    pub more: GrainMore,
}

/// How a grain meets the paint beyond its size and strength (S18-T18).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum GrainMode {
    /// the low spots get less paint, softly
    #[default]
    Multiply,
    /// the low spots get none sooner: a harder, more broken grain
    Subtract,
}

/// A grain's movement and variety (the default: fixed to the canvas, the same everywhere).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GrainMore {
    /// the grain goes with each dab (turned with it) instead of staying on the canvas
    pub moving: bool,
    /// the grain turned, degrees
    pub rotation: f32,
    /// how much each dab's grain depth varies at random, 0–1
    pub depth_jitter: f32,
    /// moving grain: how far each dab's grain is shifted at random, 0–1 of the picture
    pub offset_jitter: f32,
    pub mode: GrainMode,
    /// pressing harder fills the grain in (0: pressure doesn't change it, 1: full
    /// pressure leaves no grain)
    pressure_depth: f32,
}

impl GrainMore {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        moving: bool,
        rotation: f32,
        depth_jitter: f32,
        offset_jitter: f32,
        mode: GrainMode,
        pressure_depth: f32,
    ) -> Self {
        GrainMore {
            moving,
            rotation: if rotation.is_finite() { rotation } else { 0.0 },
            depth_jitter: depth_jitter.clamp(0.0, 1.0),
            offset_jitter: offset_jitter.clamp(0.0, 1.0),
            mode,
            pressure_depth: pressure_depth.clamp(0.0, 1.0),
        }
    }

    pub fn pressure_depth(&self) -> f32 {
        self.pressure_depth
    }
}

/// Where a dab's grain lies: the picture's origin and turn on the canvas, and its depth
/// there (see [`DabStyle::grain_at`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrainAt {
    pub ox: f32,
    pub oy: f32,
    pub cs: f32,
    pub sn: f32,
    pub strength: f32,
    pub subtract: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dual {
    pub tip: std::sync::Arc<Gray>,
    /// the second tip's size, as a fraction of the dab's radius
    pub size: f32,
    /// how far the stamps spread, as a fraction of the dab's radius
    pub scatter: f32,
    /// stamps per dab
    pub count: u32,
}

/// What a stroke's dabs are textured with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DabStyle {
    pub grain: Option<Grain>,
    pub tip: Option<std::sync::Arc<Gray>>,
    pub dual: Option<Dual>,
    /// a stamp (see `Painter::set_stamp`): the tip turns with the dab even when it's
    /// round, and fits inside the dab's circle so none of the picture is cut off
    pub stamp: bool,
    /// the tip turns with the pen's heading (0–360°, so a picture that points one way
    /// keeps pointing ahead): its angle from the heading, in degrees
    pub heading: Option<f32>,
}

/// How much paint a grain lets through at (x, y), lying as `at` says.
pub(crate) fn grain_factor(g: &Grain, at: &GrainAt, x: f32, y: f32) -> f32 {
    let s = g.scale.max(0.05);
    let (dx, dy) = (x - at.ox, y - at.oy);
    let t = g.tex.wrap(
        (dx * at.cs + dy * at.sn) / s,
        (-dx * at.sn + dy * at.cs) / s,
    );
    let k = at.strength;
    if at.subtract {
        (1.0 - 2.0 * k * (1.0 - t)).clamp(0.0, 1.0)
    } else {
        1.0 - k * (1.0 - t)
    }
}

/// A small integer hash → 0–1 (the dual brush's stamp positions).
fn hash01(mut h: u32) -> f32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h & 0xff_ffff) as f32 / 0xff_ffff as f32
}

impl DabStyle {
    pub fn is_plain(&self) -> bool {
        self.grain.is_none() && self.tip.is_none() && self.dual.is_none()
    }

    /// Where this dab's dual-brush stamps sit: (x, y, radius).
    pub fn stamps(&self, dab: &Dab) -> Vec<(f32, f32, f32)> {
        let Some(d) = &self.dual else {
            return Vec::new();
        };
        let seed = ((dab.x * 8.0) as i32 as u32).wrapping_mul(73_856_093)
            ^ ((dab.y * 8.0) as i32 as u32).wrapping_mul(19_349_663);
        let r = (dab.radius * d.size).max(0.75);
        (0..d.count.max(1))
            .map(|k| {
                let a = hash01(seed.wrapping_add(k * 2 + 1)) * std::f32::consts::TAU;
                let dist = hash01(seed.wrapping_add(k * 2 + 2)).sqrt() * d.scatter * dab.radius;
                (dab.x + a.cos() * dist, dab.y + a.sin() * dist, r)
            })
            .collect()
    }

    /// Where this dab's grain lies and how deep (`pressure`: the pen's, 0–1): fixed to the
    /// canvas, or moving with the dab (centred on it, turned with it, shifted at random);
    /// its depth varied at random and by pressure. None without a grain.
    pub fn grain_at(&self, dab: &Dab, heading: Option<f32>, pressure: f32) -> Option<GrainAt> {
        let g = self.grain.as_ref()?;
        let m = g.more;
        let seed = ((dab.x * 8.0) as i32 as u32).wrapping_mul(83_492_791)
            ^ ((dab.y * 8.0) as i32 as u32).wrapping_mul(2_654_435_761);
        let rnd = |k: u32| hash01(seed.wrapping_add(k.wrapping_mul(7919)).wrapping_add(101));
        let mut k = g.strength.clamp(0.0, 1.0);
        if m.depth_jitter > 0.0 {
            k *= 1.0 - m.depth_jitter * rnd(1);
        }
        if m.pressure_depth > 0.0 {
            k *= 1.0 - m.pressure_depth * pressure.clamp(0.0, 1.0);
        }
        let mut a = m.rotation.to_radians();
        let (ox, oy) = if m.moving {
            // (turned with the dab: its heading, or an oval dab's angle)
            a += match heading {
                Some(h) => h,
                None if dab.aspect_ratio > 1.01 => dab.angle.to_radians(),
                None => 0.0,
            };
            let span = g.scale.max(0.05) * g.tex.w.max(g.tex.h) as f32 * m.offset_jitter;
            (
                dab.x + (rnd(2) * 2.0 - 1.0) * span,
                dab.y + (rnd(3) * 2.0 - 1.0) * span,
            )
        } else {
            (0.0, 0.0)
        };
        Some(GrainAt {
            ox,
            oy,
            cs: a.cos(),
            sn: a.sin(),
            strength: k,
            subtract: m.mode == GrainMode::Subtract,
        })
    }

    /// How much of the dab's paint lands at canvas point (x, y): 0–1.
    /// `heading`: where the pen is going (radians), for a tip that turns with it; `grain`:
    /// where the dab's grain lies ([`DabStyle::grain_at`]).
    pub fn factor(
        &self,
        dab: &Dab,
        stamps: &[(f32, f32, f32)],
        heading: Option<f32>,
        grain: Option<&GrainAt>,
        x: f32,
        y: f32,
    ) -> f32 {
        let mut f = 1.0;
        if let Some(tip) = &self.tip {
            // round brushes still carry an angle (90° by default); it only means
            // something for oval dabs, so only those turn the tip. (MyPaint folds a
            // dab's angle into 180°: the pen's heading is the way round it can't tell.)
            let a = if let (Some(off), Some(h)) = (self.heading, heading) {
                h + off.to_radians()
            } else if dab.aspect_ratio > 1.01 || self.stamp {
                dab.angle.to_radians()
            } else {
                0.0
            };
            let (cs, sn) = (a.cos(), a.sin());
            let (dx, dy) = (x - dab.x, y - dab.y);
            let r = dab.radius.max(0.1)
                / if self.stamp {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
            let u = (dx * cs + dy * sn) / r;
            let v = (-dx * sn + dy * cs) * dab.aspect_ratio.max(1.0) / r;
            f *= tip.clamp((u + 1.0) / 2.0, (v + 1.0) / 2.0);
            if f <= 0.0 {
                return 0.0;
            }
        }
        if let Some(d) = &self.dual {
            let mut best = 0.0f32;
            for &(sx, sy, sr) in stamps {
                let (u, v) = ((x - sx) / sr, (y - sy) / sr);
                best = best.max(d.tip.clamp((u + 1.0) / 2.0, (v + 1.0) / 2.0));
            }
            f *= best;
            if f <= 0.0 {
                return 0.0;
            }
        }
        if let (Some(g), Some(at)) = (&self.grain, grain) {
            f *= grain_factor(g, at, x, y);
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn dab(x: f32, y: f32, r: f32) -> Dab {
        Dab {
            x,
            y,
            radius: r,
            color: hokusai::color::RgbaF32 {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            opaque: 1.0,
            hardness: 1.0,
            alpha_eraser: 1.0,
            aspect_ratio: 1.0,
            angle: 0.0,
            lock_alpha: 0.0,
            colorize: 0.0,
            posterize: 0.0,
            posterize_num: 0.0,
            paint: 0.0,
            anti_aliasing: 1.0,
        }
    }

    #[test]
    fn grain_repeats_and_scales() {
        // a 2×1 texture: black, white
        let g = Gray::new(2, 1, vec![0, 255]).unwrap();
        assert!(g.wrap(0.5, 0.5) < 0.01);
        assert!(g.wrap(1.5, 0.5) > 0.99);
        assert!(g.wrap(2.5, 0.5) < 0.01, "repeats");
        let s = DabStyle {
            grain: Some(Grain {
                tex: Arc::new(g),
                scale: 10.0,
                strength: 1.0,
                more: GrainMore::default(),
            }),
            ..Default::default()
        };
        let d = dab(0.0, 0.0, 5.0);
        let ga = s.grain_at(&d, None, 0.0);
        assert!(s.factor(&d, &[], None, ga.as_ref(), 5.0, 5.0) < 0.01);
        assert!(s.factor(&d, &[], None, ga.as_ref(), 15.0, 5.0) > 0.99);
    }

    /// S18-T18: moving grain goes with each dab (the same spot of the picture under each
    /// dab's centre); canvas grain stays put; depth wobble varies it dab by dab; the
    /// harder mode lets less through; pressing harder fills it in.
    #[test]
    fn moving_grain_goes_with_the_dab_and_varies() {
        // a 16×1 ramp, dark to light
        let g = Gray::new(16, 1, (0..16).map(|i| (i * 17) as u8).collect()).unwrap();
        let style = |more: GrainMore| DabStyle {
            grain: Some(Grain {
                tex: Arc::new(g.clone()),
                scale: 3.0,
                strength: 0.8,
                more,
            }),
            ..Default::default()
        };
        let at = |s: &DabStyle, d: &Dab, p: f32| {
            let ga = s.grain_at(d, None, p);
            s.factor(d, &[], None, ga.as_ref(), d.x + 2.0, d.y)
        };
        let (a, b) = (dab(10.0, 10.0, 6.0), dab(31.0, 10.0, 6.0));
        let canvas = style(GrainMore::default());
        assert!(
            (at(&canvas, &a, 0.5) - at(&canvas, &b, 0.5)).abs() > 0.05,
            "stays put"
        );
        let moving = style(GrainMore::new(
            true,
            0.0,
            0.0,
            0.0,
            GrainMode::Multiply,
            0.0,
        ));
        assert!(
            (at(&moving, &a, 0.5) - at(&moving, &b, 0.5)).abs() < 1e-4,
            "goes with it"
        );
        let wobbly = style(GrainMore::new(
            true,
            0.0,
            1.0,
            0.0,
            GrainMode::Multiply,
            0.0,
        ));
        let depths: Vec<f32> = (0..6)
            .map(|k| {
                wobbly
                    .grain_at(&dab(10.0 + k as f32 * 7.0, 10.0, 6.0), None, 0.5)
                    .unwrap()
                    .strength
            })
            .collect();
        assert!(
            depths.windows(2).any(|w| (w[0] - w[1]).abs() > 0.05),
            "{depths:?}"
        );
        let hard = style(GrainMore::new(
            true,
            0.0,
            0.0,
            0.0,
            GrainMode::Subtract,
            0.0,
        ));
        assert!(
            at(&hard, &a, 0.5) < at(&moving, &a, 0.5),
            "harder lets less through"
        );
        let pressed = style(GrainMore::new(
            true,
            0.0,
            0.0,
            0.0,
            GrainMode::Multiply,
            1.0,
        ));
        assert!(at(&pressed, &a, 1.0) > 0.99, "full pressure fills it in");
        assert!(at(&pressed, &a, 0.2) < at(&pressed, &a, 1.0));
    }

    #[test]
    fn a_tip_shapes_the_dab_and_turns_with_it() {
        // left half painted, right half empty
        let mut px = vec![0u8; 16];
        for y in 0..4 {
            for x in 0..2 {
                px[y * 4 + x] = 255;
            }
        }
        let tip = Arc::new(Gray::new(4, 4, px).unwrap());
        let s = DabStyle {
            tip: Some(tip),
            ..Default::default()
        };
        let mut d = dab(50.0, 50.0, 10.0);
        assert!(s.factor(&d, &[], None, None, 44.0, 50.0) > 0.9, "left");
        assert!(s.factor(&d, &[], None, None, 56.0, 50.0) < 0.1, "right");
        assert_eq!(
            s.factor(&d, &[], None, None, 80.0, 50.0),
            0.0,
            "outside the dab"
        );
        d.angle = 180.0;
        assert!(
            s.factor(&d, &[], None, None, 56.0, 50.0) < 0.1,
            "a round dab's angle is ignored"
        );
        d.aspect_ratio = 2.0;
        assert!(
            s.factor(&d, &[], None, None, 56.0, 50.0) > 0.9,
            "an oval one turns the tip"
        );
    }

    #[test]
    fn dual_stamps_stay_near_the_dab_and_are_repeatable() {
        let s = DabStyle {
            dual: Some(Dual {
                tip: Arc::new(Gray::new(1, 1, vec![255]).unwrap()),
                size: 0.3,
                scatter: 1.0,
                count: 4,
            }),
            ..Default::default()
        };
        let d = dab(100.0, 100.0, 20.0);
        let st = s.stamps(&d);
        assert_eq!(st.len(), 4);
        assert_eq!(st, s.stamps(&d));
        for (x, y, r) in &st {
            assert!(((x - 100.0).powi(2) + (y - 100.0).powi(2)).sqrt() <= 20.01);
            assert!((r - 6.0).abs() < 1e-4);
        }
        // paint only on (or next to) a stamp
        let (sx, sy, _) = st[0];
        assert!(s.factor(&d, &st, None, None, sx, sy) > 0.9);
    }
}
