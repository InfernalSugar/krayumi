//! Screentones (S14-T18): a layer's paint shown as a manga tone (dots, lines, a cross or
//! sand-like noise) at a set lines-per-inch and angle, as print does it. The paint itself
//! stays grey: how dark it is says how much of each cell the tone covers, so painting
//! lighter or darker (or erasing: scraping) changes the tone, and the tone can be changed or
//! switched off at any time.
//!
//! The tone is part of the layer's style ([`crate::style::LayerStyle::tone`]): drawn in its
//! place from its paint, before the other effects, everywhere the style is (the canvas,
//! exports, drawing together).
//!
//! Coverage is exact: each pattern's cells are thresholded through the measured spread of
//! its own spot function, so 30 % grey covers 30 % of every cell. Edges are smoothed on
//! screen (from the threshold's slope across a pixel); a 1-bit export for print (the export
//! crate's `one_bit`) thresholds the picture at the printer's resolution, so dots come out
//! crisp.

use std::sync::OnceLock;

use hokusai::tile::empty_tile;
use hokusai::{TILE_SIZE, TilePixels};

use crate::TileMap;
use crate::layers::{premul_fix15, unpremul_srgb};

/// A tone's pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToneKind {
    /// round dots, growing into each other past half (the usual manga tone)
    #[default]
    Dots,
    /// parallel lines, thicker as the paint is darker
    Lines,
    /// lines both ways (a cross-hatch)
    Cross,
    /// sand: fine grains scattered at random
    Noise,
}

impl ToneKind {
    pub const ALL: [ToneKind; 4] = [
        ToneKind::Dots,
        ToneKind::Lines,
        ToneKind::Cross,
        ToneKind::Noise,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ToneKind::Dots => "dots",
            ToneKind::Lines => "lines",
            ToneKind::Cross => "cross",
            ToneKind::Noise => "noise",
        }
    }

    pub fn parse(s: &str) -> Option<ToneKind> {
        ToneKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// The spot function: low where the cell inks first. `u`, `v` across the cell, 0–1.
    fn spot(self, u: f32, v: f32) -> f32 {
        use std::f32::consts::TAU;
        match self {
            ToneKind::Dots => (TAU * u).cos() + (TAU * v).cos(),
            ToneKind::Lines => (TAU * v).cos(),
            ToneKind::Cross => (TAU * u).cos().min((TAU * v).cos()),
            // (noise has no cells: see `threshold`)
            ToneKind::Noise => 0.0,
        }
    }
}

/// A tone's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub kind: ToneKind,
    /// lines (cells) per inch, 5–150: manga tones are mostly 50–85
    pub lpi: f32,
    /// degrees, anticlockwise from the right (45 is usual for dots)
    pub angle: f32,
    /// the page's print resolution: how many canvas pixels make an inch, 72–2400
    pub dpi: f32,
    /// the ink, sRGB 0–1
    pub colour: [f32; 3],
    /// smooth edges on screen (off: every pixel inked or not, as print)
    pub smooth: bool,
}

impl Default for Tone {
    fn default() -> Self {
        Tone {
            kind: ToneKind::Dots,
            lpi: 60.0,
            angle: 45.0,
            dpi: 600.0,
            colour: [0.0; 3],
            smooth: true,
        }
    }
}

/// Resolutions the app offers for a page (dpi).
pub const DPIS: [f32; 4] = [300.0, 350.0, 600.0, 1200.0];

impl Tone {
    /// A cell's size in canvas pixels.
    pub fn cell(&self) -> f32 {
        (self.dpi / self.lpi).max(1.0)
    }

    /// Kept in range (anything from a file or another app).
    pub fn clamped(mut self) -> Tone {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        self.lpi = fin(self.lpi, 60.0).clamp(5.0, 150.0);
        self.dpi = fin(self.dpi, 600.0).clamp(72.0, 2400.0);
        self.angle = fin(self.angle, 45.0).rem_euclid(180.0);
        self.colour = self.colour.map(|c| fin(c, 0.0).clamp(0.0, 1.0));
        self
    }

    /// As the app writes it in a file: `dots 60 45 600 #000000 smooth` (`crisp` for
    /// smooth edges off).
    pub fn spec(&self) -> String {
        let b = self
            .colour
            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let num = |v: f32| {
            let r = (v * 100.0).round() / 100.0;
            if r.fract() == 0.0 {
                format!("{}", r as i64)
            } else {
                format!("{r}")
            }
        };
        format!(
            "{} {} {} {} #{:02x}{:02x}{:02x} {}",
            self.kind.as_str(),
            num(self.lpi),
            num(self.angle),
            num(self.dpi),
            b[0],
            b[1],
            b[2],
            if self.smooth { "smooth" } else { "crisp" }
        )
    }

    /// Read from [`Self::spec`]'s text; missing parts take their defaults.
    pub fn parse(s: &str) -> Option<Tone> {
        let mut p = s.split_whitespace();
        let mut t = Tone {
            kind: ToneKind::parse(p.next()?)?,
            ..Tone::default()
        };
        let mut num = |d: f32| p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        t.lpi = num(t.lpi);
        t.angle = num(t.angle);
        t.dpi = num(t.dpi);
        let rest: Vec<&str> = s.split_whitespace().skip(4).collect();
        if let Some(h) = rest.first().and_then(|h| h.strip_prefix('#'))
            && h.len() == 6
            && let Ok(v) = u32::from_str_radix(h, 16)
        {
            t.colour = [(v >> 16) & 255, (v >> 8) & 255, v & 255].map(|c| c as f32 / 255.0);
        }
        t.smooth = rest.get(1) != Some(&"crisp");
        Some(t.clamped())
    }

    /// How much of canvas point (x, y) the tone covers at `dark` (0–1): 0 or 1 unless
    /// smoothing, which spreads the edge over a pixel.
    pub fn cover(&self, x: f32, y: f32, dark: f32) -> f32 {
        if dark <= 0.002 {
            return 0.0;
        }
        if dark >= 0.998 {
            return 1.0;
        }
        let g = Grid::new(self);
        g.cover(x, y, dark, self.smooth)
    }
}

/// A tone's cell grid, ready for many pixels.
struct Grid {
    kind: ToneKind,
    /// 1 / cell size
    inv: f32,
    cos: f32,
    sin: f32,
    /// noise: the grain's size, px
    grain: f32,
}

impl Grid {
    fn new(t: &Tone) -> Grid {
        let (sin, cos) = t.angle.to_radians().sin_cos();
        Grid {
            kind: t.kind,
            inv: 1.0 / t.cell(),
            cos,
            sin,
            grain: (t.cell() / 8.0).max(1.0),
        }
    }

    /// The point's place in the pattern, 0–1: the cell inks there once the paint is at
    /// least this dark.
    fn threshold(&self, x: f32, y: f32) -> f32 {
        if self.kind == ToneKind::Noise {
            let (gx, gy) = (
                (x / self.grain).floor() as i32,
                (y / self.grain).floor() as i32,
            );
            return hash01(gx, gy);
        }
        // (screen y is down: the angle turns anticlockwise as seen)
        let u = (x * self.cos - y * self.sin) * self.inv;
        let v = (x * self.sin + y * self.cos) * self.inv;
        let s = self.kind.spot(u.rem_euclid(1.0), v.rem_euclid(1.0));
        spread(self.kind)[bin(s)]
    }

    fn cover(&self, x: f32, y: f32, dark: f32, smooth: bool) -> f32 {
        let t = self.threshold(x, y);
        if !smooth || self.kind == ToneKind::Noise {
            return if t < dark { 1.0 } else { 0.0 };
        }
        // the threshold's slope across a pixel spreads the edge over it
        let gx = self.threshold(x + 0.5, y) - self.threshold(x - 0.5, y);
        let gy = self.threshold(x, y + 0.5) - self.threshold(x, y - 0.5);
        let g = (gx * gx + gy * gy).sqrt();
        if g < 1e-4 {
            return if t < dark { 1.0 } else { 0.0 };
        }
        ((dark - t) / g + 0.5).clamp(0.0, 1.0)
    }
}

/// Spot values are −2…2: this many bins.
const BINS: usize = 4096;

fn bin(s: f32) -> usize {
    (((s + 2.0) / 4.0) * (BINS - 1) as f32)
        .round()
        .clamp(0.0, (BINS - 1) as f32) as usize
}

/// For each spot value, how much of a cell is below it (0–1): thresholding a cell through
/// this covers exactly as much of it as the paint is dark.
fn spread(kind: ToneKind) -> &'static [f32] {
    static TABLES: OnceLock<[Vec<f32>; 3]> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        [ToneKind::Dots, ToneKind::Lines, ToneKind::Cross].map(|k| {
            const N: usize = 512;
            let mut hist = vec![0u32; BINS];
            for j in 0..N {
                for i in 0..N {
                    let (u, v) = ((i as f32 + 0.5) / N as f32, (j as f32 + 0.5) / N as f32);
                    hist[bin(k.spot(u, v))] += 1;
                }
            }
            // a bin's threshold: the share below it plus half its own (ties spread evenly)
            let total = (N * N) as f32;
            let mut below = 0u32;
            hist.iter()
                .map(|&c| {
                    let t = (below as f32 + c as f32 / 2.0) / total;
                    below += c;
                    t
                })
                .collect()
        })
    });
    match kind {
        ToneKind::Lines => &tables[1],
        ToneKind::Cross => &tables[2],
        _ => &tables[0],
    }
}

/// A grain's value, 0–1, the same every time.
fn hash01(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// How dark a straight sRGB colour with alpha is for a tone: its lightness, times how
/// much paint there is.
pub fn darkness(c: [f32; 3], a: f32) -> f32 {
    let luma = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    ((1.0 - luma) * a).clamp(0.0, 1.0)
}

/// One tile of paint as the tone shows it: the ink where the tone covers, see-through
/// elsewhere. `key` is the tile's place.
pub fn tone_tile(t: &Tone, key: (i32, i32), tile: &TilePixels) -> Option<Box<TilePixels>> {
    let g = Grid::new(t);
    let ts = TILE_SIZE as i64;
    let mut out = empty_tile();
    let mut any = false;
    for py in 0..TILE_SIZE {
        for px in 0..TILE_SIZE {
            let p = tile[py][px];
            if p[3] == 0 {
                continue;
            }
            let (c, a) = unpremul_srgb(p);
            let d = darkness(c, a);
            let cov = if d <= 0.002 {
                0.0
            } else if d >= 0.998 {
                1.0
            } else {
                let (x, y) = (
                    (key.0 as i64 * ts + px as i64) as f32 + 0.5,
                    (key.1 as i64 * ts + py as i64) as f32 + 0.5,
                );
                g.cover(x, y, d, t.smooth)
            };
            if cov > 0.0 {
                out[py][px] = premul_fix15(t.colour, cov);
                any = true;
            }
        }
    }
    any.then_some(out)
}

/// The tiles of `colour` in the box (inclusive, tile numbers) as the tone shows them.
pub fn tone_tiles(
    t: &Tone,
    colour: &TileMap,
    (tx0, ty0, tx1, ty1): (i32, i32, i32, i32),
) -> TileMap {
    let keys: Vec<(i32, i32)> = colour
        .keys()
        .copied()
        .filter(|&(x, y)| x >= tx0 && x <= tx1 && y >= ty0 && y <= ty1)
        .collect();
    let one = |k: &(i32, i32)| tone_tile(t, *k, &colour[k]).map(|v| (*k, v));
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        keys.par_iter().filter_map(one).collect()
    }
    #[cfg(target_arch = "wasm32")]
    keys.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey_tile(level: f32) -> Box<TilePixels> {
        let mut t = empty_tile();
        let p = premul_fix15([level; 3], 1.0);
        for row in t.iter_mut() {
            row.fill(p);
        }
        t
    }

    fn inked(t: &TilePixels) -> f32 {
        let s: f32 = t.iter().flatten().map(|p| p[3] as f32 / 32768.0).sum();
        s / (TILE_SIZE * TILE_SIZE) as f32
    }

    #[test]
    fn coverage_follows_the_grey_for_every_kind() {
        for kind in ToneKind::ALL {
            for smooth in [true, false] {
                let tone = Tone {
                    kind,
                    smooth,
                    ..Tone::default()
                };
                for level in [0.2, 0.5, 0.7, 0.9] {
                    let out = tone_tile(&tone, (3, 5), &grey_tile(level));
                    let got = out.as_deref().map_or(0.0, inked);
                    let want = darkness([level; 3], 1.0);
                    // (a 64 px tile holds whole and part cells: near, not exact)
                    assert!(
                        (got - want).abs() < 0.06,
                        "{kind:?} smooth={smooth} grey {level}: covers {got}, wants {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn white_and_empty_paint_show_nothing_and_black_is_solid() {
        let tone = Tone::default();
        assert!(tone_tile(&tone, (0, 0), &grey_tile(1.0)).is_none());
        assert!(tone_tile(&tone, (0, 0), &empty_tile()).is_none());
        let black = tone_tile(&tone, (0, 0), &grey_tile(0.0)).unwrap();
        assert!(black.iter().flatten().all(|p| p[3] == 32768));
    }

    #[test]
    fn sixty_lines_at_45_degrees_repeat_every_ten_pixels_along_the_diagonal() {
        // 600 dpi / 60 lpi = 10 px cells, turned 45°: a step of (10/√2, −10/√2) along
        // the cell's u axis lands on the same place in the next cell
        let tone = Tone {
            smooth: false,
            ..Tone::default()
        };
        let g = Grid::new(&tone);
        let step = 10.0 / 2f32.sqrt();
        let mut same = 0;
        for i in 0..200 {
            let (x, y) = (i as f32 * 1.37 + 0.5, i as f32 * 0.71 + 0.5);
            let a = g.threshold(x, y);
            let b = g.threshold(x + step, y - step);
            if (a - b).abs() < 0.01 {
                same += 1;
            }
        }
        assert!(same > 190, "only {same} of 200 points repeat");
        assert!((tone.cell() - 10.0).abs() < 1e-6);
    }

    #[test]
    fn the_spec_reads_back() {
        let t = Tone {
            kind: ToneKind::Cross,
            lpi: 85.0,
            angle: 30.0,
            dpi: 350.0,
            colour: [0.2, 0.4, 1.0],
            smooth: false,
        };
        let s = t.spec();
        assert_eq!(s, "cross 85 30 350 #3366ff crisp");
        let back = Tone::parse(&s).unwrap();
        assert_eq!(back.spec(), s);
        assert_eq!(Tone::parse("dots").unwrap(), Tone::default());
        assert_eq!(Tone::parse("dots 9999 -10 1").unwrap().lpi, 150.0);
        assert!(Tone::parse("stars 60").is_none());
        assert!(Tone::parse("").is_none());
    }

    /// Each pattern over a light-to-dark ramp, in one picture (PP_SAVE=<folder>), to look at.
    #[test]
    #[ignore = "a picture to look at: PP_SAVE=<folder>"]
    fn save_the_patterns() {
        let Ok(dir) = std::env::var("PP_SAVE") else {
            return;
        };
        let (w, band) = (640u32, 80u32);
        let h = band * 4;
        let mut img = vec![255u8; (w * h) as usize];
        for (k, kind) in ToneKind::ALL.into_iter().enumerate() {
            let t = Tone {
                kind,
                ..Tone::default()
            };
            for y in 0..band {
                for x in 0..w {
                    let d = x as f32 / (w - 1) as f32;
                    let c = t.cover(x as f32 + 0.5, (y + k as u32 * band) as f32 + 0.5, d);
                    img[((y + k as u32 * band) * w + x) as usize] = (255.0 * (1.0 - c)) as u8;
                }
            }
        }
        let f =
            std::fs::File::create(std::path::Path::new(&dir).join("tone-patterns.pgm")).unwrap();
        use std::io::Write;
        let mut f = std::io::BufWriter::new(f);
        write!(f, "P5\n{w} {h}\n255\n").unwrap();
        f.write_all(&img).unwrap();
    }
}
