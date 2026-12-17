//! Image-hose brushes (S14-T11): a brush that holds several pictures (its tips) and puts
//! one down at each step along the stroke: leaves, grass, stones, sparkles, a crowd.
//!
//! - Which tip each step: in order, at random, by the pen's pressure, by the stroke's
//!   direction, or by its speed.
//! - Each step can be scattered sideways and vary in size and turn; the tips can turn to
//!   follow the stroke; they're tinted with the colour painted with, or kept as drawn.
//! - The random choices come from the stroke itself (where it starts), so the same stroke
//!   puts down the same pictures every time (a replay, a timelapse, undo and redo agree).
//!
//! Hoses come with the app (Leaves, Grass, Sparkles, drawn here) or are your own, kept in
//! the config folder's `hoses/` (a `hose.json` and its tips as PNGs). Tips come from
//! pictures, from a sheet of them (rows × columns), or from a Krita / GIMP `.gih` file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// How a step's tip is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    #[default]
    Random,
    Order,
    Pressure,
    Angle,
    Speed,
}

impl Pick {
    pub const ALL: [Pick; 5] = [
        Pick::Random,
        Pick::Order,
        Pick::Pressure,
        Pick::Angle,
        Pick::Speed,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Pick::Random => "At random",
            Pick::Order => "In order",
            Pick::Pressure => "By pressure",
            Pick::Angle => "By direction",
            Pick::Speed => "By speed",
        }
    }
}

/// One tip: straight RGBA8.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// A hose's settings (what `hose.json` keeps; the tips are files beside it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub pick: Pick,
    /// the gap between steps, as a share of the size
    pub spacing: f32,
    /// how far a step may land sideways, as a share of the size
    pub scatter: f32,
    /// how much smaller a step may be (0–1)
    pub size_jitter: f32,
    /// how far a step may turn either way, degrees
    pub turn_jitter: f32,
    /// tips turn to follow the stroke
    pub follow: bool,
    /// tips are painted in the colour painted with (their own alpha its shape, their
    /// lightness its shading); off: as drawn
    pub tinted: bool,
    /// an animated brush (S23-T21): the tips are an animation's frames, and a stroke lays
    /// them down over the frames that follow (each step starting on its own tip)
    pub animated: bool,
    /// an animated brush loops to the end of the cut (off: it plays once, then holds its
    /// last frame for as long as the drawing was held)
    pub looped: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pick: Pick::Random,
            spacing: 0.6,
            scatter: 0.3,
            size_jitter: 0.3,
            turn_jitter: 30.0,
            follow: true,
            tinted: false,
            animated: false,
            looped: false,
        }
    }
}

/// A hose: its name, tips and settings; `own`: the person's (in the config folder).
#[derive(Debug, Clone, PartialEq)]
pub struct Hose {
    pub name: String,
    pub tips: Vec<Tip>,
    pub set: Settings,
    pub own: bool,
}

/// The most tips a hose keeps, and the biggest side a tip may have.
pub const MAX_TIPS: usize = 64;
pub const MAX_TIP: u32 = 512;

// ---- the hoses that come with the app ----

/// Draws a tip `n` × `n` from a coverage-and-colour function over (u, v) in −1…1.
fn draw(n: u32, f: impl Fn(f32, f32) -> Option<([f32; 3], f32)>) -> Tip {
    let mut px = vec![0u8; (n * n * 4) as usize];
    // 3 × 3 samples a pixel: smooth edges
    for y in 0..n {
        for x in 0..n {
            let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
            for sy in 0..3 {
                for sx in 0..3 {
                    let u = ((x as f32 + (sx as f32 + 0.5) / 3.0) / n as f32) * 2.0 - 1.0;
                    let v = ((y as f32 + (sy as f32 + 0.5) / 3.0) / n as f32) * 2.0 - 1.0;
                    if let Some((col, al)) = f(u, v) {
                        for k in 0..3 {
                            c[k] += col[k] * al;
                        }
                        a += al;
                    }
                }
            }
            if a > 0.0 {
                let i = ((y * n + x) * 4) as usize;
                for k in 0..3 {
                    px[i + k] = (c[k] / a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                px[i + 3] = (a / 9.0 * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Tip {
        w: n,
        h: n,
        rgba: Arc::new(px),
    }
}

/// A leaf pointing up: a pointed oval, a midrib, `bend` its curve, `hue` its green.
fn leaf(bend: f32, width: f32, col: [f32; 3]) -> Tip {
    draw(96, |u, v| {
        // the leaf from v = −0.9 (tip) to 0.75 (stalk), bent sideways
        let t = (v + 0.9) / 1.65;
        if !(0.0..=1.0).contains(&t) {
            // the stalk
            if v > 0.75 && v < 0.98 && (u - bend * 0.3).abs() < 0.035 {
                return Some((col.map(|c| c * 0.6), 1.0));
            }
            return None;
        }
        let mid = bend * (t * (1.0 - t)) * 1.4;
        let half = width * (std::f32::consts::PI * t).sin().powf(0.8);
        let d = (u - mid).abs();
        if d > half {
            return None;
        }
        // lighter towards the edge, the midrib dark
        let shade = if d < 0.03 {
            0.65
        } else {
            0.85 + 0.25 * (d / half)
        };
        Some((col.map(|c| (c * shade).min(1.0)), 1.0))
    })
}

/// A blade of grass: thin, tapering, curved.
fn blade(bend: f32, col: [f32; 3]) -> Tip {
    draw(96, |u, v| {
        let t = (v + 0.95) / 1.9; // 0 tip, 1 root
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        let mid = bend * (1.0 - t) * (1.0 - t);
        let half = 0.02 + 0.1 * t;
        let d = (u - mid).abs();
        (d <= half).then(|| (col.map(|c| c * (0.7 + 0.4 * (1.0 - t))), 1.0))
    })
}

/// A four-pointed sparkle (white: it takes the colour when tinted).
fn sparkle(thin: f32) -> Tip {
    draw(64, |u, v| {
        let (au, av) = (u.abs(), v.abs());
        let star = au.powf(thin) + av.powf(thin);
        if star <= 0.6 || (au < 0.04 || av < 0.04) && au.max(av) < 0.95 {
            let glow = (1.0 - (au * au + av * av).sqrt()).clamp(0.0, 1.0);
            Some(([1.0, 1.0, 1.0], (0.4 + glow).min(1.0)))
        } else {
            None
        }
    })
}

/// The hoses that come with the app.
pub fn built_in() -> &'static [Hose] {
    static H: std::sync::OnceLock<Vec<Hose>> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        let greens = [
            [0.30, 0.62, 0.22],
            [0.40, 0.70, 0.25],
            [0.22, 0.50, 0.20],
            [0.55, 0.70, 0.20],
            [0.35, 0.55, 0.15],
        ];
        vec![
            Hose {
                name: "Leaves".into(),
                tips: vec![
                    leaf(0.0, 0.45, greens[0]),
                    leaf(0.35, 0.4, greens[1]),
                    leaf(-0.3, 0.5, greens[2]),
                    leaf(0.15, 0.32, greens[3]),
                    leaf(-0.45, 0.42, greens[4]),
                ],
                set: Settings {
                    spacing: 0.55,
                    scatter: 0.45,
                    size_jitter: 0.35,
                    turn_jitter: 50.0,
                    follow: true,
                    ..Settings::default()
                },
                own: false,
            },
            Hose {
                name: "Grass".into(),
                tips: vec![
                    blade(0.15, greens[1]),
                    blade(-0.2, greens[0]),
                    blade(0.3, greens[3]),
                    blade(-0.05, greens[2]),
                ],
                set: Settings {
                    spacing: 0.15,
                    scatter: 0.25,
                    size_jitter: 0.4,
                    turn_jitter: 12.0,
                    follow: false,
                    ..Settings::default()
                },
                own: false,
            },
            // an animated brush (S23-T21): a leaf fluttering over four frames
            Hose {
                name: "Fluttering leaves".into(),
                tips: vec![
                    leaf(0.0, 0.42, [0.85, 0.55, 0.18]),
                    leaf(0.4, 0.3, [0.88, 0.60, 0.20]),
                    leaf(0.0, 0.12, [0.80, 0.50, 0.15]),
                    leaf(-0.4, 0.3, [0.88, 0.60, 0.20]),
                ],
                set: Settings {
                    pick: Pick::Order,
                    spacing: 1.3,
                    scatter: 0.6,
                    size_jitter: 0.3,
                    turn_jitter: 40.0,
                    follow: false,
                    animated: true,
                    looped: true,
                    ..Settings::default()
                },
                own: false,
            },
            Hose {
                name: "Sparkles".into(),
                tips: vec![sparkle(0.5), sparkle(0.7), sparkle(0.4)],
                set: Settings {
                    spacing: 1.2,
                    scatter: 1.0,
                    size_jitter: 0.7,
                    turn_jitter: 45.0,
                    follow: false,
                    tinted: true,
                    ..Settings::default()
                },
                own: false,
            },
        ]
    })
}

// ---- your own: kept in the config folder ----

pub fn dir() -> PathBuf {
    crate::paths::config_dir().join("hoses")
}

/// A name safe as a folder's.
fn folder(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Hose".into() } else { s }
}

/// Your hoses (sorted by name); damaged ones are left out.
pub fn own_hoses() -> Vec<Hose> {
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return Vec::new();
    };
    let mut out: Vec<Hose> = rd.flatten().filter_map(|e| load(&e.path())).collect();
    out.sort_by_key(|h| h.name.to_lowercase());
    out
}

fn load(d: &Path) -> Option<Hose> {
    let text = std::fs::read_to_string(d.join("hose.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let name = v
        .get("name")?
        .as_str()?
        .chars()
        .take(60)
        .collect::<String>();
    let set: Settings = serde_json::from_value(v.get("settings")?.clone()).unwrap_or_default();
    let mut tips = Vec::new();
    for i in 0..MAX_TIPS {
        let p = d.join(format!("tip-{i}.png"));
        let Ok(img) = image::open(&p) else { break };
        let img = img.to_rgba8();
        if img.width() == 0 || img.width() > MAX_TIP || img.height() > MAX_TIP {
            continue;
        }
        tips.push(Tip {
            w: img.width(),
            h: img.height(),
            rgba: Arc::new(img.into_raw()),
        });
    }
    (!tips.is_empty()).then_some(Hose {
        name,
        tips,
        set: sane(set),
        own: true,
    })
}

/// Settings kept in range.
pub fn sane(mut s: Settings) -> Settings {
    let fix = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
    s.spacing = fix(s.spacing, 0.05, 4.0, 0.6);
    s.scatter = fix(s.scatter, 0.0, 3.0, 0.3);
    s.size_jitter = fix(s.size_jitter, 0.0, 0.95, 0.3);
    s.turn_jitter = fix(s.turn_jitter, 0.0, 180.0, 30.0);
    s
}

/// Saves `h` as one of yours (replacing one of that name).
pub fn save(h: &Hose) -> Result<(), String> {
    if h.tips.is_empty() {
        return Err("a hose needs at least one picture".into());
    }
    let d = dir().join(folder(&h.name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    for (i, t) in h.tips.iter().take(MAX_TIPS).enumerate() {
        image::save_buffer(
            d.join(format!("tip-{i}.png")),
            &t.rgba,
            t.w,
            t.h,
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    }
    let json = serde_json::json!({ "name": h.name, "settings": h.set });
    std::fs::write(
        d.join("hose.json"),
        serde_json::to_string_pretty(&json).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

/// Deletes one of your hoses.
pub fn delete(name: &str) {
    let _ = std::fs::remove_dir_all(dir().join(folder(name)));
}

/// Every hose: the app's, then yours.
pub fn all() -> Vec<Hose> {
    let mut v = built_in().to_vec();
    v.extend(pack_hoses());
    v.extend(own_hoses());
    v
}

/// A hose by its name (yours win over the app's and the packs' of the same name).
pub fn find(name: &str) -> Option<Hose> {
    own_hoses()
        .into_iter()
        .find(|h| h.name == name)
        .or_else(|| built_in().iter().find(|h| h.name == name).cloned())
        .or_else(|| pack_hoses().into_iter().find(|h| h.name == name))
}

/// The hoses in the content packs this person can use (S17-T04), named `<hose> · <pack>`;
/// their pictures read once per pack version. A hose none of whose pictures read is left out.
pub fn pack_hoses() -> Vec<Hose> {
    type Kept = std::sync::Mutex<HashMap<(String, String), Vec<Hose>>>;
    static KEPT: std::sync::OnceLock<Kept> = std::sync::OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let mut out = Vec::new();
    for p in crate::packs::usable(packs::Kind::Hoses) {
        let key = (p.id.clone(), p.version.clone());
        if let Some(v) = kept.lock().ok().and_then(|k| k.get(&key).cloned()) {
            out.extend(v);
            continue;
        }
        let packs::Items::Hoses(list) = &p.items else {
            continue;
        };
        let made: Vec<Hose> = list
            .iter()
            .filter_map(|it| {
                let tips: Vec<Tip> = it
                    .tips
                    .iter()
                    .filter_map(|t| tip_from_picture(t).ok())
                    .collect();
                (!tips.is_empty()).then(|| Hose {
                    name: format!("{} · {}", it.name, p.name),
                    tips,
                    set: sane(serde_json::from_value(it.settings.clone()).unwrap_or_default()),
                    own: false,
                })
            })
            .collect();
        if let Ok(mut k) = kept.lock() {
            k.insert(key, made.clone());
        }
        out.extend(made);
    }
    out
}

// ---- tips from files ----

/// A tip from a picture file, made no bigger than [`MAX_TIP`].
pub fn tip_from_picture(p: &Path) -> Result<Tip, String> {
    let img = image::open(p).map_err(|e| e.to_string())?.to_rgba8();
    Ok(fit(img))
}

fn fit(img: image::RgbaImage) -> Tip {
    let (w, h) = img.dimensions();
    let img = if w.max(h) > MAX_TIP {
        let k = MAX_TIP as f32 / w.max(h) as f32;
        image::imageops::resize(
            &img,
            ((w as f32 * k) as u32).max(1),
            ((h as f32 * k) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    Tip {
        w: img.width(),
        h: img.height(),
        rgba: Arc::new(img.into_raw()),
    }
}

/// Tips from a sheet: the picture cut into `rows` × `cols` cells (empty cells left out).
pub fn tips_from_sheet(p: &Path, rows: u32, cols: u32) -> Result<Vec<Tip>, String> {
    let img = image::open(p).map_err(|e| e.to_string())?.to_rgba8();
    let (rows, cols) = (rows.clamp(1, 16), cols.clamp(1, 16));
    let (cw, ch) = (img.width() / cols, img.height() / rows);
    if cw == 0 || ch == 0 {
        return Err("the sheet is smaller than its cells".into());
    }
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let cell = image::imageops::crop_imm(&img, c * cw, r * ch, cw, ch).to_image();
            if cell.pixels().any(|p| p[3] > 0) {
                out.push(fit(cell));
            }
        }
    }
    if out.is_empty() {
        return Err("every cell of the sheet is empty".into());
    }
    out.truncate(MAX_TIPS);
    Ok(out)
}

/// Tips from a Krita / GIMP image pipe (`.gih`): its name line, its parameters line, then
/// each cell as a GIMP brush (`.gbr`: a header, then grey or RGBA pixels). Grey cells are
/// masks: painted black (a tinted hose colours them). Returns the pipe's name too.
pub fn tips_from_gih(bytes: &[u8]) -> Result<(String, Vec<Tip>), String> {
    let line = |at: usize| -> Option<(String, usize)> {
        let end = bytes[at..].iter().position(|&b| b == b'\n')? + at;
        Some((
            String::from_utf8_lossy(&bytes[at..end]).trim().to_string(),
            end + 1,
        ))
    };
    let (name, at) = line(0).ok_or("not an image pipe")?;
    let (params, mut at) = line(at).ok_or("not an image pipe")?;
    let n: usize = params
        .split_whitespace()
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or("not an image pipe: no cell count")?;
    let u32_at = |i: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?))
    };
    let mut tips = Vec::new();
    for _ in 0..n.min(MAX_TIPS) {
        let header = u32_at(at).ok_or("a cell is cut short")? as usize;
        let w = u32_at(at + 8).ok_or("a cell is cut short")?;
        let h = u32_at(at + 12).ok_or("a cell is cut short")?;
        let bpp = u32_at(at + 16).ok_or("a cell is cut short")? as usize;
        if bytes.get(at + 20..at + 24) != Some(b"GIMP") || header < 28 {
            return Err("a cell isn't a GIMP brush".into());
        }
        if w == 0 || h == 0 || w > 4096 || h > 4096 || !(bpp == 1 || bpp == 4) {
            return Err("a cell has a size the app can't take".into());
        }
        let start = at + header;
        let len = (w * h) as usize * bpp;
        let px = bytes.get(start..start + len).ok_or("a cell is cut short")?;
        let rgba: Vec<u8> = if bpp == 4 {
            px.to_vec()
        } else {
            // (grey: how much paint, as a black mask)
            px.iter().flat_map(|&g| [0, 0, 0, g]).collect()
        };
        let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("a cell's pixels")?;
        tips.push(fit(img));
        at = start + len;
    }
    if tips.is_empty() {
        return Err("the pipe has no cells".into());
    }
    Ok((
        if name.is_empty() {
            "Imported".into()
        } else {
            name
        },
        tips,
    ))
}

// ---- the steps along a stroke ----

/// A point of the stroke: where, the pen's pressure, when (ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub ms: u32,
}

/// One step: which tip, where (its middle), how big (its longest side, px), its turn
/// (radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dab {
    pub tip: usize,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub turn: f32,
}

/// A small, fast random number generator (xorshift), seeded from the stroke.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
    /// −1 to 1
    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// The steps along `pts` for a hose of `tips` tips at `size` px: a step every
/// `spacing × size` along the path. The same points give the same steps.
pub fn dabs(set: &Settings, tips: usize, size: f32, pts: &[Pt]) -> Vec<Dab> {
    if tips == 0 || pts.is_empty() || size <= 0.0 {
        return Vec::new();
    }
    let seed = {
        let p = pts[0];
        ((p.x * 16.0) as i64 as u64).wrapping_mul(73_856_093)
            ^ ((p.y * 16.0) as i64 as u64).wrapping_mul(19_349_663)
    };
    let mut rng = Rng::new(seed);
    let gap = (set.spacing * size).max(1.0);
    let mut out = Vec::new();
    let mut order = 0usize;
    let mut step =
        |rng: &mut Rng, x: f32, y: f32, dir: f32, pressure: f32, speed: f32, out: &mut Vec<Dab>| {
            let tip = match set.pick {
                Pick::Random => ((rng.next() * tips as f32) as usize).min(tips - 1),
                Pick::Order => {
                    order += 1;
                    (order - 1) % tips
                }
                Pick::Pressure => ((pressure.clamp(0.0, 0.999)) * tips as f32) as usize,
                Pick::Angle => {
                    let a = (dir.to_degrees() + 360.0) % 360.0;
                    ((a / 360.0 * tips as f32) as usize).min(tips - 1)
                }
                // (px a ms: 0 slow, 2 and over fast)
                Pick::Speed => (((speed / 2.0).clamp(0.0, 0.999)) * tips as f32) as usize,
            };
            // (the random numbers drawn every step, whatever's used: steps stay in step)
            let (r1, r2, r3) = (rng.signed(), rng.next(), rng.signed());
            let side = dir + std::f32::consts::FRAC_PI_2;
            let off = r1 * set.scatter * size * 0.5;
            let s = size * (1.0 - set.size_jitter * r2);
            let mut turn = r3 * set.turn_jitter.to_radians();
            if set.follow {
                turn += dir + std::f32::consts::FRAC_PI_2;
            }
            out.push(Dab {
                tip,
                x: x + side.cos() * off,
                y: y + side.sin() * off,
                size: s,
                turn,
            });
        };
    // the first step where it starts
    let dir0 = if pts.len() > 1 {
        (pts[1].y - pts[0].y).atan2(pts[1].x - pts[0].x)
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    step(
        &mut rng,
        pts[0].x,
        pts[0].y,
        dir0,
        pts[0].pressure,
        0.0,
        &mut out,
    );
    let mut left = gap;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 0.0 {
            continue;
        }
        let dir = dy.atan2(dx);
        let speed = len / (b.ms.saturating_sub(a.ms)).max(1) as f32;
        let mut along = 0.0;
        while along + left <= len {
            along += left;
            left = gap;
            let t = along / len;
            let pressure = a.pressure + (b.pressure - a.pressure) * t;
            step(
                &mut rng,
                a.x + dx * t,
                a.y + dy * t,
                dir,
                pressure,
                speed,
                &mut out,
            );
            if out.len() > 20_000 {
                return out;
            }
        }
        left -= len - along;
    }
    out
}

/// The dabs drawn into a picture of the box (x0, y0, w, h) of the canvas: each tip turned,
/// sized and (tinted) coloured, laid over the ones before. Straight RGBA8.
pub fn render(hose: &Hose, dabs: &[Dab], tint: [f32; 3], bx: (i32, i32, u32, u32)) -> Vec<u8> {
    let (x0, y0, w, h) = bx;
    let mut out = vec![0f32; (w * h * 4) as usize];
    for d in dabs {
        let Some(t) = hose.tips.get(d.tip) else {
            continue;
        };
        let k = d.size / t.w.max(t.h) as f32;
        if k <= 0.0 {
            continue;
        }
        let (hw, hh) = (t.w as f32 * k / 2.0, t.h as f32 * k / 2.0);
        let r = (hw * hw + hh * hh).sqrt();
        let (sn, cs) = d.turn.sin_cos();
        let (lx, ly) = (
            ((d.x - r).floor() as i32).max(x0),
            ((d.y - r).floor() as i32).max(y0),
        );
        let (hx, hy) = (
            ((d.x + r).ceil() as i32).min(x0 + w as i32 - 1),
            ((d.y + r).ceil() as i32).min(y0 + h as i32 - 1),
        );
        for py in ly..=hy {
            for px in lx..=hx {
                // the canvas pixel's centre in the tip's own pixels
                let (dx, dy) = (px as f32 + 0.5 - d.x, py as f32 + 0.5 - d.y);
                let (u, v) = (
                    (dx * cs + dy * sn) / k + t.w as f32 / 2.0,
                    (-dx * sn + dy * cs) / k + t.h as f32 / 2.0,
                );
                let s = sample(t, u - 0.5, v - 0.5);
                if s[3] <= 0.0 {
                    continue;
                }
                let c = if hose.set.tinted {
                    // the colour, shaded by the tip's lightness (white tips: the colour itself)
                    let l = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
                    let shade = 0.35 + 0.65 * l;
                    [tint[0] * shade, tint[1] * shade, tint[2] * shade]
                } else {
                    [s[0], s[1], s[2]]
                };
                let i = (((py - y0) as u32 * w + (px - x0) as u32) * 4) as usize;
                let a = s[3];
                let da = out[i + 3];
                let oa = a + da * (1.0 - a);
                for ch in 0..3 {
                    out[i + ch] = if oa > 0.0 {
                        (c[ch] * a + out[i + ch] * da * (1.0 - a)) / oa
                    } else {
                        0.0
                    };
                }
                out[i + 3] = oa;
            }
        }
    }
    out.iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// A tip's colour (0–1, straight) at (u, v) of its pixels, bilinear; outside: clear.
fn sample(t: &Tip, u: f32, v: f32) -> [f32; 4] {
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let get = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= t.w as i32 || y >= t.h as i32 {
            return [0.0; 4];
        }
        let i = ((y as u32 * t.w + x as u32) * 4) as usize;
        let a = t.rgba[i + 3] as f32 / 255.0;
        [
            t.rgba[i] as f32 / 255.0 * a,
            t.rgba[i + 1] as f32 / 255.0 * a,
            t.rgba[i + 2] as f32 / 255.0 * a,
            a,
        ]
    };
    let (x, y) = (x0 as i32, y0 as i32);
    let (p00, p10, p01, p11) = (get(x, y), get(x + 1, y), get(x, y + 1), get(x + 1, y + 1));
    let mut o = [0.0; 4];
    for k in 0..4 {
        o[k] = p00[k] * (1.0 - fx) * (1.0 - fy)
            + p10[k] * fx * (1.0 - fy)
            + p01[k] * (1.0 - fx) * fy
            + p11[k] * fx * fy;
    }
    if o[3] > 0.0 {
        for k in 0..3 {
            o[k] /= o[3];
        }
    }
    o
}

/// The box the dabs cover (canvas pixels, clipped to `w` × `h`); None: off the canvas.
pub fn bounds(dabs: &[Dab], w: u32, h: u32) -> Option<(i32, i32, u32, u32)> {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for d in dabs {
        let r = d.size * 0.75 + 2.0;
        b.0 = b.0.min((d.x - r).floor() as i32);
        b.1 = b.1.min((d.y - r).floor() as i32);
        b.2 = b.2.max((d.x + r).ceil() as i32);
        b.3 = b.3.max((d.y + r).ceil() as i32);
    }
    let (x0, y0) = (b.0.max(0), b.1.max(0));
    let (x1, y1) = (b.2.min(w as i32), b.3.min(h as i32));
    (x1 > x0 && y1 > y0).then(|| (x0, y0, (x1 - x0) as u32, (y1 - y0) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> Vec<Pt> {
        (0..n)
            .map(|i| Pt {
                x: 20.0 + i as f32 * 10.0,
                y: 50.0,
                pressure: i as f32 / n as f32,
                ms: i as u32 * 16,
            })
            .collect()
    }

    #[test]
    fn the_app_s_hoses_have_their_tips() {
        let b = built_in();
        assert_eq!(
            b.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["Leaves", "Grass", "Fluttering leaves", "Sparkles"]
        );
        for h in b {
            assert!(h.tips.len() >= 3);
            for t in &h.tips {
                assert!(t.rgba.chunks(4).any(|p| p[3] > 200), "{} has paint", h.name);
                assert!(
                    t.rgba.chunks(4).any(|p| p[3] == 0),
                    "{} has clear pixels",
                    h.name
                );
            }
        }
    }

    #[test]
    fn steps_follow_the_spacing_and_the_same_stroke_gives_the_same_steps() {
        let set = Settings::default();
        let pts = line(30);
        let a = dabs(&set, 5, 40.0, &pts);
        let b = dabs(&set, 5, 40.0, &pts);
        assert_eq!(a, b, "replayed: the same");
        // 290 px at a step every 24 px: 13 steps (and the first)
        assert!((12..=14).contains(&a.len()), "{}", a.len());
        // varied: more than one tip, sizes and places differ
        let tips: std::collections::HashSet<usize> = a.iter().map(|d| d.tip).collect();
        assert!(tips.len() >= 3, "{tips:?}");
        assert!(a.iter().any(|d| (d.y - 50.0).abs() > 1.0), "scattered");
        // another start: other choices
        let mut moved = pts.clone();
        for p in &mut moved {
            p.y += 33.0;
        }
        let c = dabs(&set, 5, 40.0, &moved);
        assert_ne!(
            a.iter().map(|d| d.tip).collect::<Vec<_>>(),
            c.iter().map(|d| d.tip).collect::<Vec<_>>()
        );
    }

    #[test]
    fn tips_chosen_in_order_and_by_pressure() {
        let set = Settings {
            pick: Pick::Order,
            ..Settings::default()
        };
        let d = dabs(&set, 3, 40.0, &line(30));
        assert_eq!(
            d.iter().take(6).map(|d| d.tip).collect::<Vec<_>>(),
            [0, 1, 2, 0, 1, 2]
        );
        let set = Settings {
            pick: Pick::Pressure,
            ..Settings::default()
        };
        let d = dabs(&set, 4, 40.0, &line(30));
        assert_eq!(d.first().unwrap().tip, 0, "light at the start");
        assert_eq!(d.last().unwrap().tip, 3, "heavy at the end");
    }

    #[test]
    fn rendered_leaves_lie_along_the_stroke() {
        let h = &built_in()[0];
        let pts = line(30);
        let d = dabs(&h.set, h.tips.len(), 40.0, &pts);
        let b = bounds(&d, 400, 200).unwrap();
        let px = render(h, &d, [0.0; 3], b);
        let (x0, y0, w, _) = b;
        let at = |x: i32, y: i32| {
            let i = (((y - y0) as u32 * w + (x - x0) as u32) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        // green paint near the line, nothing far off it
        let green = (20..300)
            .step_by(4)
            .filter(|&x| {
                let p = at(x, 50);
                p[3] > 100 && p[1] > p[0] && p[1] > p[2]
            })
            .count();
        assert!(green > 30, "{green}");
        assert_eq!(at(x0 + 1, y0 + 1)[3], 0);
    }

    #[test]
    fn a_gih_file_reads() {
        // a hand-made pipe: two 2×2 cells, one grey and one RGBA
        let mut f =
            b"Test pipe\n2 ncells:2 cellwidth:2 cellheight:2 dim:1 rank0:2 sel0:random\n".to_vec();
        let cell = |bpp: u32, px: &[u8]| {
            let name = b"c\0";
            let header = 28 + name.len() as u32;
            let mut c = Vec::new();
            for v in [header, 2, 2, 2, bpp] {
                c.extend_from_slice(&v.to_be_bytes());
            }
            c.extend_from_slice(b"GIMP");
            c.extend_from_slice(&25u32.to_be_bytes());
            c.extend_from_slice(name);
            c.extend_from_slice(px);
            c
        };
        f.extend(cell(1, &[255, 0, 128, 255]));
        f.extend(cell(
            4,
            &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 9, 9, 9, 0],
        ));
        let (name, tips) = tips_from_gih(&f).unwrap();
        assert_eq!(name, "Test pipe");
        assert_eq!(tips.len(), 2);
        assert_eq!(&tips[0].rgba[..4], &[0, 0, 0, 255], "grey: a black mask");
        assert_eq!(&tips[1].rgba[4..8], &[0, 255, 0, 255]);
        assert!(tips_from_gih(b"nope").is_err());
    }
}

// ---- in the app: strokes and actions ----

use super::{Engine, Phase, Sample};
use crate::state::{State, Tool};

/// `Hose: <name>` picks a hose (the Brush paints with it); `Hose: off` goes back to the
/// brush.
pub const PICK: &str = "Hose: ";
pub const OFF: &str = "Hose: off";

/// A hose stroke in progress: its points, how many of its steps are painted, how many
/// painter steps it took (joined into one when the pen lifts), the hose.
#[derive(Debug, Clone)]
pub struct Stroke {
    pts: Vec<Pt>,
    painted: usize,
    steps: usize,
    hose: Hose,
    /// an animated brush's: the layer and the drawing painted on, and its pixels before
    /// the stroke (the frames after are laid from them)
    before: Option<(u32, u32, Vec<u8>)>,
}

/// Whether the press goes to the image hose (one picked, the Brush in hand).
pub fn takes(s: &State) -> bool {
    s.hose.is_some() && s.tool == Tool::Brush
}

/// The pen with an image hose: the whole stroke's steps drawn again each move (the last
/// showing taken back), so it's one step and always the same for the same stroke.
pub fn pointer(e: &mut Engine, s: &mut State, phase: Phase, p: Sample) {
    let pt = Pt {
        x: p.x,
        y: p.y,
        pressure: p.pressure,
        ms: p.ms,
    };
    if phase == Phase::Down {
        let Some(h) = s.hose.as_deref().and_then(find) else {
            s.hose = None;
            return;
        };
        let before = h.set.animated.then(|| {
            let layer = e.painter.active_layer();
            // (the drawing on the frame on show, as the timeline has it)
            let d = s
                .sheet
                .tracks
                .iter()
                .find(|t| t.layer == layer)
                .map_or(0, |t| t.drawing_at(s.frame));
            let px = if d == 0 {
                vec![0u8; (e.painter.width() * e.painter.height() * 4) as usize]
            } else {
                e.drawing_rgba(d)
            };
            (layer, d, px)
        });
        e.hose_stroke = Some(Stroke {
            pts: vec![pt],
            painted: 0,
            steps: 0,
            hose: h,
            before,
        });
    } else if let Some(st) = e.hose_stroke.as_mut() {
        let last = st.pts.last().copied();
        if last.is_none_or(|l| (l.x, l.y) != (pt.x, pt.y)) {
            st.pts.push(pt);
        }
    }
    let Some(mut st) = e.hose_stroke.take() else {
        return;
    };
    // (a stroke's steps never change as it goes on: only the new ones are painted, so a
    // long stroke costs no more a move than a short one)
    let size = s.brush_px().max(2.0);
    let d = dabs(&st.hose.set, st.hose.tips.len(), size, &st.pts);
    let new = &d[st.painted.min(d.len())..];
    let (w, h) = (e.painter.width(), e.painter.height());
    if let Some(b) = bounds(new, w, h) {
        let c = s.colour;
        let px = render(&st.hose, new, [c[0], c[1], c[2]], b);
        if e.painter
            .paint_image(b.0, b.1, b.2, b.3, &px, super::tools::stroke_opacity(s))
        {
            st.steps += 1;
        }
    }
    st.painted = d.len();
    if phase == Phase::Up {
        for _ in 1..st.steps {
            e.painter.join_last_edits();
        }
        if st.steps > 0 {
            // an animated brush: the frames after it too (the same step)
            if let Some(before) = st.before.take() {
                let all = dabs(&st.hose.set, st.hose.tips.len(), size, &st.pts);
                super::anim_brush::lay(e, s, &st.hose, &all, before);
            }
            s.tooling.history_done += 1;
            s.project.unsaved = true;
        }
    } else {
        e.hose_stroke = Some(st);
    }
}

/// The hose actions. Returns whether `a` was one.
pub fn apply(s: &mut State, a: &str) -> bool {
    if a == OFF {
        s.hose = None;
        return true;
    }
    let Some(name) = a.strip_prefix(PICK) else {
        return false;
    };
    if find(name).is_some() {
        s.hose = Some(name.to_string());
        s.tool = Tool::Brush;
    }
    true
}
