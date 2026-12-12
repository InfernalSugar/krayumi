//! Layers: properties, blend modes and compositing.
//!
//! Layers store premultiplied linear fix15 RGBA tiles (what the MyPaint engine
//! paints). Compositing happens in sRGB space, like Photoshop and Krita do for
//! 8-bit sRGB documents, so blend modes look the way artists expect.

use std::sync::OnceLock;

use hokusai::color::{linear_to_srgb, srgb_to_linear};
use hokusai::{TilePixels, fix15};

/// How a layer mixes with what's below it.
///
/// The order is the file and GPU order: new modes go at the end (a mode's place in
/// [`Blend::ALL`] is the number the GPU compositor reads). [`Blend::GROUPS`] is the order
/// a menu shows them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    /// Linear Dodge (Add)
    Add,
    ColorBurn,
    LinearBurn,
    DarkerColor,
    ColorDodge,
    LighterColor,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Blend {
    pub const ALL: [Blend; 26] = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::Add,
        Blend::ColorBurn,
        Blend::LinearBurn,
        Blend::DarkerColor,
        Blend::ColorDodge,
        Blend::LighterColor,
        Blend::SoftLight,
        Blend::HardLight,
        Blend::VividLight,
        Blend::LinearLight,
        Blend::PinLight,
        Blend::HardMix,
        Blend::Difference,
        Blend::Exclusion,
        Blend::Subtract,
        Blend::Divide,
        Blend::Hue,
        Blend::Saturation,
        Blend::Color,
        Blend::Luminosity,
    ];

    /// The modes in menu groups, as Photoshop groups them: normal, darken, lighten,
    /// contrast, compare, colour.
    pub const GROUPS: [&'static [Blend]; 6] = [
        &[Blend::Normal],
        &[
            Blend::Darken,
            Blend::Multiply,
            Blend::ColorBurn,
            Blend::LinearBurn,
            Blend::DarkerColor,
        ],
        &[
            Blend::Lighten,
            Blend::Screen,
            Blend::ColorDodge,
            Blend::Add,
            Blend::LighterColor,
        ],
        &[
            Blend::Overlay,
            Blend::SoftLight,
            Blend::HardLight,
            Blend::VividLight,
            Blend::LinearLight,
            Blend::PinLight,
            Blend::HardMix,
        ],
        &[
            Blend::Difference,
            Blend::Exclusion,
            Blend::Subtract,
            Blend::Divide,
        ],
        &[
            Blend::Hue,
            Blend::Saturation,
            Blend::Color,
            Blend::Luminosity,
        ],
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Blend::Normal => "normal",
            Blend::Multiply => "multiply",
            Blend::Screen => "screen",
            Blend::Overlay => "overlay",
            Blend::Darken => "darken",
            Blend::Lighten => "lighten",
            Blend::Add => "add",
            Blend::ColorBurn => "color-burn",
            Blend::LinearBurn => "linear-burn",
            Blend::DarkerColor => "darker-color",
            Blend::ColorDodge => "color-dodge",
            Blend::LighterColor => "lighter-color",
            Blend::SoftLight => "soft-light",
            Blend::HardLight => "hard-light",
            Blend::VividLight => "vivid-light",
            Blend::LinearLight => "linear-light",
            Blend::PinLight => "pin-light",
            Blend::HardMix => "hard-mix",
            Blend::Difference => "difference",
            Blend::Exclusion => "exclusion",
            Blend::Subtract => "subtract",
            Blend::Divide => "divide",
            Blend::Hue => "hue",
            Blend::Saturation => "saturation",
            Blend::Color => "color",
            Blend::Luminosity => "luminosity",
        }
    }

    /// The name a menu shows (Photoshop's names).
    pub fn label(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiply",
            Blend::Screen => "Screen",
            Blend::Overlay => "Overlay",
            Blend::Darken => "Darken",
            Blend::Lighten => "Lighten",
            Blend::Add => "Linear Dodge (Add)",
            Blend::ColorBurn => "Color Burn",
            Blend::LinearBurn => "Linear Burn",
            Blend::DarkerColor => "Darker Color",
            Blend::ColorDodge => "Color Dodge",
            Blend::LighterColor => "Lighter Color",
            Blend::SoftLight => "Soft Light",
            Blend::HardLight => "Hard Light",
            Blend::VividLight => "Vivid Light",
            Blend::LinearLight => "Linear Light",
            Blend::PinLight => "Pin Light",
            Blend::HardMix => "Hard Mix",
            Blend::Difference => "Difference",
            Blend::Exclusion => "Exclusion",
            Blend::Subtract => "Subtract",
            Blend::Divide => "Divide",
            Blend::Hue => "Hue",
            Blend::Saturation => "Saturation",
            Blend::Color => "Color",
            Blend::Luminosity => "Luminosity",
        }
    }

    pub fn parse(s: &str) -> Option<Blend> {
        Blend::ALL.into_iter().find(|b| b.as_str() == s)
    }

    /// The number the GPU compositor reads for this mode (its place in [`Blend::ALL`]).
    pub fn index(self) -> u32 {
        Blend::ALL.iter().position(|b| *b == self).unwrap_or(0) as u32
    }

    /// Whether the mode works on the whole colour (hue, saturation, luminosity, the
    /// darker / lighter colour) rather than each channel on its own.
    pub fn is_non_separable(self) -> bool {
        matches!(
            self,
            Blend::DarkerColor
                | Blend::LighterColor
                | Blend::Hue
                | Blend::Saturation
                | Blend::Color
                | Blend::Luminosity
        )
    }

    /// Separable blend function B(backdrop, source), both 0–1 sRGB (the W3C Compositing
    /// and Blending formulas). For the non-separable modes this is the source (use
    /// [`Blend::mix3`]).
    #[inline]
    pub fn mix(self, cb: f32, cs: f32) -> f32 {
        match self {
            Blend::Normal => cs,
            Blend::Multiply => cb * cs,
            Blend::Screen => cb + cs - cb * cs,
            Blend::Overlay => hard_light(cs, cb),
            Blend::Darken => cb.min(cs),
            Blend::Lighten => cb.max(cs),
            Blend::Add => (cb + cs).min(1.0),
            Blend::ColorBurn => color_burn(cb, cs),
            Blend::LinearBurn => (cb + cs - 1.0).max(0.0),
            Blend::ColorDodge => color_dodge(cb, cs),
            Blend::SoftLight => {
                if cs <= 0.5 {
                    cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
                } else {
                    let d = if cb <= 0.25 {
                        ((16.0 * cb - 12.0) * cb + 4.0) * cb
                    } else {
                        cb.sqrt()
                    };
                    cb + (2.0 * cs - 1.0) * (d - cb)
                }
            }
            Blend::HardLight => hard_light(cb, cs),
            Blend::VividLight => {
                if cs <= 0.5 {
                    color_burn(cb, 2.0 * cs)
                } else {
                    color_dodge(cb, 2.0 * cs - 1.0)
                }
            }
            Blend::LinearLight => (cb + 2.0 * cs - 1.0).clamp(0.0, 1.0),
            Blend::PinLight => {
                if cs <= 0.5 {
                    cb.min(2.0 * cs)
                } else {
                    cb.max(2.0 * cs - 1.0)
                }
            }
            Blend::HardMix => {
                if cb + cs >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Blend::Difference => (cb - cs).abs(),
            Blend::Exclusion => cb + cs - 2.0 * cb * cs,
            Blend::Subtract => (cb - cs).max(0.0),
            Blend::Divide => {
                if cb <= 0.0 {
                    0.0
                } else if cs <= 0.0 {
                    1.0
                } else {
                    (cb / cs).min(1.0)
                }
            }
            Blend::DarkerColor
            | Blend::LighterColor
            | Blend::Hue
            | Blend::Saturation
            | Blend::Color
            | Blend::Luminosity => cs,
        }
    }

    /// The blend function on whole colours B(backdrop, source), 0–1 sRGB: every mode.
    #[inline]
    pub fn mix3(self, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
        match self {
            Blend::DarkerColor => {
                if lum(cs) < lum(cb) {
                    cs
                } else {
                    cb
                }
            }
            Blend::LighterColor => {
                if lum(cs) > lum(cb) {
                    cs
                } else {
                    cb
                }
            }
            Blend::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
            Blend::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
            Blend::Color => set_lum(cs, lum(cb)),
            Blend::Luminosity => set_lum(cb, lum(cs)),
            b => [
                b.mix(cb[0], cs[0]),
                b.mix(cb[1], cs[1]),
                b.mix(cb[2], cs[2]),
            ],
        }
    }
}

#[inline]
fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        2.0 * cb * cs
    } else {
        1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
    }
}

#[inline]
fn color_burn(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        1.0
    } else if cs <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - cb) / cs).min(1.0)
    }
}

#[inline]
fn color_dodge(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        0.0
    } else if cs >= 1.0 {
        1.0
    } else {
        (cb / (1.0 - cs)).min(1.0)
    }
}

// ---- the non-separable modes' helpers (W3C Compositing and Blending, section 10) ----

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[inline]
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 {
        let d = l - n;
        c = c.map(|v| if d > 0.0 { l + (v - l) * l / d } else { l });
    }
    if x > 1.0 {
        let d = x - l;
        c = c.map(|v| {
            if d > 0.0 {
                l + (v - l) * (1.0 - l) / d
            } else {
                l
            }
        });
    }
    c
}

#[inline]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}

#[inline]
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

#[inline]
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let x = c[0].max(c[1]).max(c[2]);
    let n = c[0].min(c[1]).min(c[2]);
    if x > n {
        c.map(|v| (v - n) * s / (x - n))
    } else {
        [0.0; 3]
    }
}

/// Everything about a layer except its pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerProps {
    pub name: String,
    pub visible: bool,
    /// 0–1
    pub opacity: f32,
    pub blend: Blend,
    /// no painting at all
    pub locked: bool,
    /// paint only where the layer already has paint ("preserve transparency")
    pub alpha_lock: bool,
    /// clipping mask: only show where the layer below (the nearest unclipped one) has paint
    pub clip: bool,
    /// holds an imported picture (or paint merged with one): set by the engine only
    pub imported: bool,
    /// an adjustment layer: no pixels of its own, it changes the colours of
    /// everything below it (through its mask and opacity); set by the engine only
    pub adjust: Option<Box<crate::adjust::ColourAdjust>>,
    /// the app's description of the adjustment (curve points etc.), kept as given
    pub adjust_spec: String,
    /// stroke, drop shadow and outer glow (see [`crate::style`])
    pub style: crate::style::LayerStyle,
    /// a text layer: the app's description of its text (font, size…), kept as given;
    /// empty for other layers. Painting on the layer clears it (rasterizes the text).
    pub text: String,
    /// a line (vector) layer: the app keeps its strokes and redraws its pixels from
    /// them (see [`crate::Painter::lines_begin`]). Painting on it any other way clears
    /// it (rasterizes the lines), as for text.
    pub lines: bool,
    /// a fill layer: the app's description of its fill (see [`crate::fill`]), kept as
    /// given; empty for other layers. Painting on its colour clears it, as for text.
    pub fill: String,
    /// a smart layer: the pixels it was made from and how they're placed (see
    /// [`crate::smart`]); painting on its colour clears it, as for text
    pub smart: Option<crate::smart::SmartRef>,
    /// a live copy: the layer whose pixels it shows (0: none; see
    /// [`crate::live_copy`]); painting on its colour clears it, as for text
    pub copy_of: u32,
    /// a linked picture: the app's description of its link (see [`crate::link`]), kept
    /// as given; painting on its colour clears it, as for text
    pub link: String,
    /// a shape layer: the app's description of its shape (see [`crate::shape`]), kept as
    /// given; painting on its colour clears it, as for text
    pub shape: String,
}

impl LayerProps {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            opacity: 1.0,
            blend: Blend::Normal,
            locked: false,
            alpha_lock: false,
            clip: false,
            imported: false,
            adjust: None,
            adjust_spec: String::new(),
            style: Default::default(),
            text: String::new(),
            lines: false,
            fill: String::new(),
            smart: None,
            copy_of: 0,
            link: String::new(),
            shape: String::new(),
        }
    }
}

/// fix15 linear (0..=32768) → sRGB 0–1, as a table (compositing runs per pixel per layer).
fn lut() -> &'static [f32] {
    static LUT: OnceLock<Vec<f32>> = OnceLock::new();
    LUT.get_or_init(|| {
        (0..=fix15::FIX15_ONE)
            .map(|i| linear_to_srgb(i as f32 / fix15::FIX15_ONE as f32).clamp(0.0, 1.0))
            .collect()
    })
}

/// The table compositing reads colours through: linear fix15 (0..=32768) → sRGB 0–1. For a
/// compositor of the app's own (the GPU's) to do the same arithmetic.
pub fn srgb_table() -> &'static [f32] {
    lut()
}

/// A premultiplied fix15 pixel as (unpremultiplied sRGB colour, alpha), alpha 0–1.
#[inline]
pub fn unpremul_srgb(p: [u16; 4]) -> ([f32; 3], f32) {
    let a = p[3] as u32;
    if a == 0 {
        return ([0.0; 3], 0.0);
    }
    let t = lut();
    // c × ONE / a, floored: one division a pixel, not three (f64 is exact enough that
    // the guard, far under 1/a, never moves the floor)
    let inv = fix15::FIX15_ONE as f64 / a as f64;
    let ch = |c: u16| t[((c as f64 * inv + 1e-9) as u32).min(fix15::FIX15_ONE) as usize];
    (
        [ch(p[0]), ch(p[1]), ch(p[2])],
        a as f32 / fix15::FIX15_ONE as f32,
    )
}

/// Inverse of [`unpremul_srgb`].
pub fn premul_fix15(c: [f32; 3], a: f32) -> [u16; 4] {
    let a = a.clamp(0.0, 1.0);
    if a <= 0.0 {
        return [0; 4];
    }
    let f =
        |v: f32| (srgb_to_linear(v.clamp(0.0, 1.0)) * a * fix15::FIX15_ONE as f32).round() as u16;
    [
        f(c[0]),
        f(c[1]),
        f(c[2]),
        (a * fix15::FIX15_ONE as f32).round() as u16,
    ]
}

/// One visible layer's contribution to one tile.
pub struct TileSource<'a> {
    /// `None`: this layer has nothing in this tile
    pub tile: Option<&'a TilePixels>,
    pub opacity: f32,
    pub blend: Blend,
    pub visible: bool,
    pub clip: bool,
    /// the layer mask here: `None` = no mask; `Some(None)` = a mask with nothing
    /// painted in this tile (fully shown)
    pub mask: Option<Option<&'a TilePixels>>,
    /// an adjustment layer's change (it has no pixels of its own)
    pub adjust: Option<&'a crate::adjust::ColourAdjust>,
}

/// Composite the sources (bottom → top) for one pixel over white paper → sRGB8.
#[inline]
pub fn composite_pixel(sources: &[TileSource<'_>], row: usize, col: usize) -> [u8; 3] {
    composite_pixel_on(sources, row, col, [1.0; 3])
}

/// Composite the sources for one pixel over a paper of colour `paper` (sRGB, 0–1).
#[inline]
pub fn composite_pixel_on(
    sources: &[TileSource<'_>],
    row: usize,
    col: usize,
    paper: [f32; 3],
) -> [u8; 3] {
    composite_pixel_f(sources, row, col, paper).map(|v| (v * 255.0).round() as u8)
}

/// [`composite_pixel_on`] before it's rounded to bytes: sRGB 0–1 (for 16-bit pictures).
#[inline]
pub fn composite_pixel_f(
    sources: &[TileSource<'_>],
    row: usize,
    col: usize,
    paper: [f32; 3],
) -> [f32; 3] {
    composite_pixel_raw(sources, row, col, paper).map(|v| v.clamp(0.0, 1.0))
}

/// [`composite_pixel_f`] before it's clamped: what the next layers go on from (a backdrop
/// of bottom layers kept between frames, [`crate::FrameKeep`], continues exactly as if
/// those layers were composited again).
#[inline]
pub fn composite_pixel_raw(
    sources: &[TileSource<'_>],
    row: usize,
    col: usize,
    paper: [f32; 3],
) -> [f32; 3] {
    let mut dst = paper;
    // alpha of the nearest unclipped layer: what clipped layers above it show through
    let mut base = 0.0f32;
    for s in sources {
        if let Some(adj) = s.adjust {
            let m = match s.mask {
                Some(Some(t)) => mask_value(t[row][col]),
                _ => 1.0,
            };
            let a = s.opacity * m * if s.clip { base } else { 1.0 };
            if s.visible && a > 0.0 {
                let c = crate::adjust::colour_op(adj, dst);
                for i in 0..3 {
                    dst[i] += (c[i] - dst[i]) * a;
                }
            }
            continue;
        }
        let (cs, a) = s
            .tile
            .map_or(([0.0; 3], 0.0), |t| unpremul_srgb(t[row][col]));
        let m = match s.mask {
            Some(Some(t)) => mask_value(t[row][col]),
            _ => 1.0,
        };
        let mut a = a * s.opacity * m;
        if s.clip {
            a *= base;
        } else {
            base = if s.visible { a } else { 0.0 };
        }
        if !s.visible || a <= 0.0 {
            continue;
        }
        let b = s.blend.mix3(dst, cs);
        for i in 0..3 {
            dst[i] += (b[i] - dst[i]) * a;
        }
    }
    dst
}

/// The sources for one pixel put together onto transparency (premultiplied fix15): a
/// group with a blend mode of its own, before it blends with what's under it.
pub fn composite_pixel_alpha(sources: &[TileSource<'_>], row: usize, col: usize) -> [u16; 4] {
    let mut dst = [0u16; 4];
    let mut base = 0.0f32;
    for s in sources {
        let m = match s.mask {
            Some(Some(t)) => mask_value(t[row][col]),
            _ => 1.0,
        };
        if let Some(adj) = s.adjust {
            let a = s.opacity * m * if s.clip { base } else { 1.0 };
            if s.visible && a > 0.0 && dst[3] > 0 {
                let (cb, ab) = unpremul_srgb(dst);
                let c = crate::adjust::colour_op(adj, cb);
                let mut mixed = cb;
                for i in 0..3 {
                    mixed[i] += (c[i] - cb[i]) * a;
                }
                dst = premul_fix15(mixed, ab);
            }
            continue;
        }
        let p = s.tile.map_or([0; 4], |t| t[row][col]);
        let (_, a0) = unpremul_srgb(p);
        let mut a = s.opacity * m;
        if s.clip {
            a *= base;
        } else {
            base = if s.visible { a0 * a } else { 0.0 };
        }
        if !s.visible || a <= 0.0 || p[3] == 0 {
            continue;
        }
        dst = merge_pixel(dst, p, a, s.blend);
    }
    dst
}

/// How much a layer mask pixel lets through (0–1): white paint shows, black
/// hides, greys in between; unpainted mask (transparent) shows everything.
pub fn mask_value(px: [u16; 4]) -> f32 {
    let (c, a) = unpremul_srgb(px);
    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    (1.0 - a + a * lum).clamp(0.0, 1.0)
}

/// W3C compositing of `src` (with extra `opacity` and `blend`) onto a possibly
/// transparent `dst`, both premultiplied fix15. Used by "merge down".
pub fn merge_pixel(dst: [u16; 4], src: [u16; 4], opacity: f32, blend: Blend) -> [u16; 4] {
    let (cs, a_s) = unpremul_srgb(src);
    let a_s = a_s * opacity;
    if a_s <= 0.0 {
        return dst;
    }
    let (cb, a_b) = unpremul_srgb(dst);
    let a_o = a_s + a_b * (1.0 - a_s);
    let mut co = [0.0f32; 3];
    let mixed = blend.mix3(cb, cs);
    for i in 0..3 {
        // premultiplied result, then back to straight colour
        let p = a_s * (1.0 - a_b) * cs[i] + a_s * a_b * mixed[i] + (1.0 - a_s) * a_b * cb[i];
        co[i] = p / a_o;
    }
    premul_fix15(co, a_o)
}

/// Minimal JSON string escaping (layer names come from people).
pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_is_in_one_menu_group_once() {
        let mut seen: Vec<Blend> = Blend::GROUPS
            .iter()
            .flat_map(|g| g.iter().copied())
            .collect();
        assert_eq!(seen.len(), Blend::ALL.len());
        seen.sort_by_key(|b| b.index());
        assert_eq!(seen, Blend::ALL.to_vec());
        // the first seven keep their numbers (files and the GPU read them)
        assert_eq!(Blend::Add.index(), 6);
        assert_eq!(Blend::Luminosity.index(), 25);
    }

    #[test]
    fn every_mode_stays_in_range_and_matches_its_channels() {
        let steps: Vec<f32> = (0..=20).map(|i| i as f32 / 20.0).collect();
        for b in Blend::ALL {
            for &x in &steps {
                for &y in &steps {
                    for &z in &steps {
                        let cb = [x, y, z];
                        let cs = [z, x, y];
                        let o = b.mix3(cb, cs);
                        for v in o {
                            assert!(
                                (-1e-5..=1.0 + 1e-5).contains(&v),
                                "{b:?} {cb:?} {cs:?} → {o:?}"
                            );
                        }
                        if !b.is_non_separable() {
                            for i in 0..3 {
                                assert_eq!(o[i], b.mix(cb[i], cs[i]));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_new_modes_give_the_known_values() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(near(Blend::ColorBurn.mix(0.5, 0.5), 0.0));
        assert!(near(Blend::ColorBurn.mix(1.0, 0.0), 1.0));
        assert!(near(Blend::ColorDodge.mix(0.25, 0.5), 0.5));
        assert!(near(Blend::ColorDodge.mix(0.0, 1.0), 0.0));
        assert!(near(Blend::LinearBurn.mix(0.7, 0.6), 0.3));
        assert!(near(Blend::LinearLight.mix(0.5, 0.75), 1.0));
        assert!(near(Blend::PinLight.mix(0.8, 0.25), 0.5));
        assert!(near(Blend::PinLight.mix(0.2, 0.75), 0.5));
        assert!(near(Blend::VividLight.mix(0.5, 0.5), 0.5));
        assert!(near(Blend::HardMix.mix(0.4, 0.6), 1.0));
        assert!(near(Blend::HardMix.mix(0.4, 0.5), 0.0));
        assert!(near(Blend::Difference.mix(0.8, 0.3), 0.5));
        assert!(near(Blend::Exclusion.mix(0.5, 0.5), 0.5));
        assert!(near(Blend::Subtract.mix(0.3, 0.8), 0.0));
        assert!(near(Blend::Divide.mix(0.25, 0.5), 0.5));
        assert!(near(Blend::SoftLight.mix(0.5, 0.5), 0.5));
        assert!(near(Blend::HardLight.mix(0.2, 1.0), 1.0));
        // soft light is gentler than hard light
        assert!(Blend::SoftLight.mix(0.5, 0.9) < Blend::HardLight.mix(0.5, 0.9));
        // overlay is hard light with the layers swapped
        assert!(near(
            Blend::Overlay.mix(0.3, 0.8),
            Blend::HardLight.mix(0.8, 0.3)
        ));
    }

    #[test]
    fn the_colour_modes_keep_what_they_should() {
        let red = [1.0, 0.0, 0.0];
        let grey = [0.5, 0.5, 0.5];
        let near3 = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        // Color onto grey: the red's hue and saturation at the grey's lightness
        let c = Blend::Color.mix3(grey, red);
        assert!(near3([lum(c); 3], [0.5; 3]));
        assert!(c[0] > c[1] && near3([c[1]; 3], [c[2]; 3]));
        // Luminosity of grey onto red: the red at the grey's lightness
        assert!((lum(Blend::Luminosity.mix3(red, grey)) - 0.5).abs() < 1e-4);
        // Hue or Saturation onto a grey: still grey (it has no saturation to keep)
        assert!(near3(Blend::Hue.mix3(grey, red), grey));
        assert!(near3(Blend::Saturation.mix3(red, grey), [lum(red); 3]));
        // Darker / Lighter Color pick a whole colour, never a mix
        assert_eq!(Blend::DarkerColor.mix3(grey, red), red);
        assert_eq!(Blend::LighterColor.mix3(grey, red), grey);
    }

    #[test]
    fn a_layer_in_color_mode_recolours_what_is_below() {
        // white paper is unchanged by Color (white has no hue to take)
        assert!((Blend::Color.mix3([1.0; 3], [0.0, 0.0, 1.0])[2] - 1.0).abs() < 1e-4);
        // a mid grey takes a blue's hue
        let o = Blend::Color.mix3([0.5; 3], [0.0, 0.0, 1.0]);
        assert!(o[2] > o[0] && o[2] > o[1]);
    }

    #[test]
    fn blend_names_round_trip() {
        for b in Blend::ALL {
            assert_eq!(Blend::parse(b.as_str()), Some(b));
        }
        assert_eq!(Blend::parse("nope"), None);
    }

    #[test]
    fn premul_round_trip() {
        for (c, a) in [([0.2, 0.5, 0.9], 1.0), ([0.7, 0.1, 0.3], 0.5)] {
            let (back, ab) = unpremul_srgb(premul_fix15(c, a));
            assert!((ab - a).abs() < 1e-3);
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 0.01, "{back:?} vs {c:?}");
            }
        }
    }

    #[test]
    fn merging_onto_empty_keeps_the_source() {
        let src = premul_fix15([0.2, 0.4, 0.6], 0.8);
        for b in Blend::ALL {
            // a transparent backdrop shows the source unchanged, whatever the mode
            let m = merge_pixel([0; 4], src, 1.0, b);
            let (c, a) = unpremul_srgb(m);
            assert!((a - 0.8).abs() < 1e-3, "{b:?}");
            assert!((c[0] - 0.2).abs() < 0.01, "{b:?}");
        }
    }

    #[test]
    fn multiply_darkens_screen_lightens() {
        assert!(Blend::Multiply.mix(0.5, 0.5) < 0.5);
        assert!(Blend::Screen.mix(0.5, 0.5) > 0.5);
        assert_eq!(Blend::Add.mix(0.8, 0.8), 1.0);
    }

    #[test]
    fn json_escaping() {
        assert_eq!(json_str("a\"b\\c\n"), r#""a\"b\\c\u000a""#);
    }
}
