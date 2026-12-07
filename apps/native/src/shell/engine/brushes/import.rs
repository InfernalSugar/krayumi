//! Brushes from other apps into My brushes, as the current app brings them in
//! (`brush-import.ts`, `my-brush-import.ts`):
//!
//! - `.myb`: the engine runs these as they are;
//! - `.abr` (versions 1, 2 and 6–10): their sampled tips become picture tips on a plain round
//!   brush (the format's other settings have no match here and are left out);
//! - `.brush` / `.brushset` (zip files): each brush's Shape and Grain pictures become a
//!   picture tip and a grain, and its settings (`Brush.archive`: size, spacing, StreamLine,
//!   pressure and speed, taper, glaze, grain, wet mix, colour dynamics) come with it
//!   ([`super::procreate`]);
//! - a PNG, JPEG or WebP: a picture tip (dark, opaque pixels paint).
//!
//! Run off the window's thread: a file can be big.

use super::Texture;
use super::mine::{self, Custom, NEW_BRUSH_BASE};

/// A grey picture (255 = paint).
#[derive(Debug, Clone, PartialEq)]
pub struct Grey {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A brush read from a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Imported {
    pub name: String,
    /// a brush file's own settings
    pub myb: Option<String>,
    pub tip: Option<Grey>,
    pub grain: Option<Grey>,
    /// settings the file had (a `.brush`'s), as the brush creator keeps them, and those
    /// kept beside it: its grain's, its taper and glaze
    pub settings: Option<super::procreate::Settings>,
}

/// What an imported brush keeps beside its file: its taper (screen px) and whether it
/// glazes, Settings' own (`brush_tapers`, `brush_glazes`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extras {
    pub taper: f32,
    pub glaze: bool,
}

/// The files Import brushes… offers.
pub const EXTENSIONS: [&str; 13] = [
    "myb",
    "abr",
    "brush",
    "brushset",
    "gbr",
    "vbr",
    "kpp",
    "bundle",
    super::sets::EXTENSION,
    "png",
    "jpg",
    "jpeg",
    "webp",
];

/// What an import brought: the brushes added to My brushes (with their tapers and glazes),
/// a line for each file that failed, and the brush sets it brought (name, brushes in order).
#[derive(Debug, Default)]
pub struct Imports {
    pub added: Vec<(Custom, Extras)>,
    pub errors: Vec<String>,
    pub sets: Vec<(String, Vec<String>)>,
}

const MAX_TIP: u32 = 256;
/// The most brushes taken from one file (the current app's).
const MAX_PER_FILE: usize = 40;

/// `g` shrunk (a box average) to at most `max` pixels a side.
pub fn shrink(g: Grey, max: u32) -> Grey {
    let k = (max as f64 / g.w.max(g.h) as f64).min(1.0);
    if k >= 1.0 {
        return g;
    }
    let w = ((g.w as f64 * k).round() as u32).max(1);
    let h = ((g.h as f64 * k).round() as u32).max(1);
    let mut px = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let x0 = (x * g.w / w) as usize;
            let x1 = (((x + 1) * g.w / w) as usize).max(1);
            let y0 = (y * g.h / h) as usize;
            let y1 = (((y + 1) * g.h / h) as usize).max(1);
            let (mut s, mut n) = (0u32, 0u32);
            for yy in y0..y1.max(y0 + 1) {
                for xx in x0..x1.max(x0 + 1) {
                    let i = yy.min(g.h as usize - 1) * g.w as usize + xx.min(g.w as usize - 1);
                    s += g.px[i] as u32;
                    n += 1;
                }
            }
            px[(y * w + x) as usize] = (s as f64 / n as f64).round() as u8;
        }
    }
    Grey { w, h, px }
}

/// Grey from decoded pixels (straight RGBA8): white-on-black shapes (`white_is_paint`) or
/// dark-on-light pictures; a picture with real transparency: its opacity is the shape.
pub fn grey_of(rgba: &[u8], w: u32, h: u32, white_is_paint: bool) -> Grey {
    let transparent = rgba.chunks(4).any(|p| p[3] < 250);
    let px = rgba
        .chunks(4)
        .map(|p| {
            let lum = (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64) / 255.0;
            let v = if transparent {
                p[3] as f64 / 255.0
            } else if white_is_paint {
                lum
            } else {
                1.0 - lum
            };
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect();
    Grey { w, h, px }
}

fn decode(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let img =
        image::load_from_memory(bytes).map_err(|_| "not a picture this app reads".to_string())?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err("a picture too big or empty".into());
    }
    Ok((rgba.into_raw(), w, h))
}

// ---- .myb ----

pub fn parse_myb(text: &str, name: &str) -> Result<Imported, String> {
    let doc: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "not a brush file (not JSON)".to_string())?;
    if !doc
        .get("settings")
        .is_some_and(serde_json::Value::is_object)
    {
        return Err("not a MyPaint brush (no settings)".into());
    }
    // (one the engine can't read isn't kept)
    let myb = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
    hokusai::myb::from_str(&myb).map_err(|_| "a brush file this app can't read".to_string())?;
    Ok(Imported {
        name: name.into(),
        myb: Some(myb),
        ..Default::default()
    })
}

// ---- .abr ----

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

type R<T> = Result<T, String>;

impl Reader<'_> {
    fn left(&self) -> usize {
        self.b.len().saturating_sub(self.pos)
    }
    fn u8(&mut self) -> R<u8> {
        let v = *self.b.get(self.pos).ok_or("the file ends early")?;
        self.pos += 1;
        Ok(v)
    }
    fn u16(&mut self) -> R<u16> {
        Ok(((self.u8()? as u16) << 8) | self.u8()? as u16)
    }
    fn u32(&mut self) -> R<u32> {
        Ok(((self.u16()? as u32) << 16) | self.u16()? as u32)
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.u32()? as i32)
    }
    fn bytes(&mut self, n: usize) -> R<&[u8]> {
        if self.pos + n > self.b.len() {
            return Err("the file ends early".into());
        }
        let out = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }
}

/// PackBits rows into `w` × `h` bytes.
fn unpack_bits(r: &mut Reader, w: usize, h: usize) -> R<Vec<u8>> {
    let counts: Vec<usize> = (0..h)
        .map(|_| r.u16().map(|c| c as usize))
        .collect::<R<_>>()?;
    let mut out = vec![0u8; w * h];
    let mut o = 0;
    for c in counts {
        let end = r.pos + c;
        let row_end = o + w;
        while r.pos < end && o < row_end {
            let n = r.u8()? as i8 as i32;
            if n < 0 {
                if n == -128 {
                    continue;
                }
                let v = r.u8()?;
                for _ in 0..(1 - n) {
                    if o >= row_end {
                        break;
                    }
                    out[o] = v;
                    o += 1;
                }
            } else {
                for _ in 0..(n + 1) {
                    if o >= row_end {
                        break;
                    }
                    out[o] = r.u8()?;
                    o += 1;
                }
            }
        }
        r.pos = end;
        o = row_end;
    }
    Ok(out)
}

fn read_sample(r: &mut Reader, top: i32, left: i32, bottom: i32, right: i32) -> R<Option<Grey>> {
    let depth = r.u16()?;
    let compression = r.u8()?;
    let (w, h) = (right - left, bottom - top);
    if w <= 0 || h <= 0 || w > 5000 || h > 5000 {
        return Ok(None);
    }
    let (w, h) = (w as usize, h as usize);
    let px = if compression == 0 {
        let bpp = ((depth >> 3) as usize).max(1);
        let raw = r.bytes(w * h * bpp)?;
        raw.iter().step_by(bpp).copied().collect()
    } else {
        unpack_bits(r, w, h)?
    };
    Ok(Some(Grey {
        w: w as u32,
        h: h as u32,
        px,
    }))
}

/// `.abr` brushes: their sampled tips.
pub fn parse_abr(bytes: &[u8], name: &str) -> R<Vec<Imported>> {
    let mut r = Reader { b: bytes, pos: 0 };
    let version = r.u16()?;
    let mut out: Vec<Imported> = Vec::new();
    let add = |g: Option<Grey>, out: &mut Vec<Imported>| {
        if let Some(g) = g {
            let n = out.len() + 1;
            out.push(Imported {
                name: format!("{name} {n}"),
                tip: Some(shrink(g, MAX_TIP)),
                ..Default::default()
            });
        }
    };
    if version == 1 || version == 2 {
        let count = r.u16()?;
        for _ in 0..count {
            if r.left() <= 6 {
                break;
            }
            let kind = r.u16()?;
            let size = r.u32()? as usize;
            let end = r.pos + size;
            if kind == 2 {
                r.u32()?; // misc
                r.u16()?; // spacing
                if version == 2 {
                    let n = r.u32()? as usize;
                    r.bytes(n * 2)?; // its name
                }
                r.u8()?; // antialias
                r.bytes(8)?; // short bounds
                let (t, l, b, rt) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
                let g = read_sample(&mut r, t, l, b, rt)?;
                add(g, &mut out);
            }
            r.pos = end;
        }
        return Ok(out);
    }
    if !(6..=10).contains(&version) {
        return Err(format!("brush file version {version} isn't supported"));
    }
    let sub = r.u16()?;
    // each sample by its id, and the presets naming them (their settings)
    let mut samples: Vec<(String, Grey)> = Vec::new();
    let mut presets: Vec<super::abr_desc::Preset> = Vec::new();
    while r.left() >= 12 {
        let sig = r.bytes(4)?.to_vec();
        let key = r.bytes(4)?.to_vec();
        if sig != b"8BIM" {
            break;
        }
        let size = r.u32()? as usize;
        let end = r.pos + size;
        if key == b"samp" {
            while r.pos + 4 < end {
                let mut len = r.u32()? as usize;
                while !len.is_multiple_of(4) {
                    len += 1;
                }
                let item_end = r.pos + len;
                // (its id: a short string first)
                let id = r.b.get(r.pos).and_then(|&n| {
                    r.b.get(r.pos + 1..r.pos + 1 + n as usize)
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                });
                let one = (|| -> R<Option<Grey>> {
                    r.bytes(if sub == 1 { 47 } else { 301 })?;
                    let (t, l, b, rt) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
                    read_sample(&mut r, t, l, b, rt)
                })();
                // (a damaged tip: skipped)
                if let Ok(Some(g)) = one {
                    samples.push((id.unwrap_or_default(), g));
                }
                r.pos = item_end;
            }
        } else if key == b"desc" {
            presets = super::abr_desc::presets(r.b.get(r.pos..end).unwrap_or_default());
        }
        r.pos = end + size % 2;
    }
    // each preset as a brush: its tip and its settings; then samples no preset names
    let mut used = vec![false; samples.len()];
    for p in presets {
        let tip = match &p.sample {
            Some(id) => match samples.iter().position(|(sid, _)| sid == id) {
                Some(i) => {
                    used[i] = true;
                    Some(shrink(samples[i].1.clone(), MAX_TIP))
                }
                // (a tip the file hasn't: left out)
                None => continue,
            },
            None => None,
        };
        let n = out.len() + 1;
        out.push(Imported {
            name: if p.name.is_empty() {
                format!("{name} {n}")
            } else {
                p.name.clone()
            },
            tip,
            settings: Some(super::procreate::Settings {
                tweaks: p.tweaks,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    for ((_, g), u) in samples.into_iter().zip(used) {
        if !u {
            add(Some(g), &mut out);
        }
    }
    Ok(out)
}

// ---- zip (.brush and .brushset are zip files) ----

struct ZipEntry {
    name: String,
    method: u16,
    size: usize,
    offset: usize,
}

fn le16(b: &[u8], i: usize) -> R<u16> {
    Ok(u16::from_le_bytes([
        *b.get(i).ok_or("damaged zip")?,
        *b.get(i + 1).ok_or("damaged zip")?,
    ]))
}
fn le32(b: &[u8], i: usize) -> R<u32> {
    Ok(le16(b, i)? as u32 | ((le16(b, i + 2)? as u32) << 16))
}

fn zip_entries(b: &[u8]) -> R<Vec<ZipEntry>> {
    if b.len() < 22 {
        return Err("not a zip file".into());
    }
    let lo = b.len().saturating_sub(65_557);
    let e = (lo..=b.len() - 22)
        .rev()
        .find(|&i| le32(b, i).ok() == Some(0x0605_4b50))
        .ok_or("not a zip file")?;
    let count = le16(b, e + 10)?;
    let mut p = le32(b, e + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if le32(b, p)? != 0x0201_4b50 {
            break;
        }
        let method = le16(b, p + 10)?;
        let size = le32(b, p + 20)? as usize;
        let name_len = le16(b, p + 28)? as usize;
        let extra = le16(b, p + 30)? as usize;
        let comment = le16(b, p + 32)? as usize;
        let offset = le32(b, p + 42)? as usize;
        let name = String::from_utf8_lossy(b.get(p + 46..p + 46 + name_len).ok_or("damaged zip")?)
            .into_owned();
        out.push(ZipEntry {
            name,
            method,
            size,
            offset,
        });
        p += 46 + name_len + extra + comment;
    }
    Ok(out)
}

fn unzip(b: &[u8], e: &ZipEntry) -> R<Vec<u8>> {
    if le32(b, e.offset)? != 0x0403_4b50 {
        return Err("damaged zip".into());
    }
    let start = e.offset + 30 + le16(b, e.offset + 26)? as usize + le16(b, e.offset + 28)? as usize;
    let data = b.get(start..start + e.size).ok_or("damaged zip")?;
    match e.method {
        0 => Ok(data.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, 64 << 20)
            .map_err(|_| "damaged zip".to_string()),
        _ => Err("unsupported zip compression".into()),
    }
}

/// `.brush` / `.brushset` files: each brush's shape and grain pictures.
pub fn parse_zip_brushes(bytes: &[u8], name: &str) -> R<Vec<Imported>> {
    let entries: Vec<ZipEntry> = zip_entries(bytes)?
        .into_iter()
        .filter(|e| !e.name.starts_with("__MACOSX"))
        .collect();
    // each brush is a folder (a set) or the zip's root (one brush)
    let mut folders: Vec<(String, Option<usize>, Option<usize>)> = Vec::new();
    // (and its settings: each folder's Brush.archive)
    let mut archives: Vec<(String, usize)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some(folder) = e.name.strip_suffix("Brush.archive") {
            archives.push((folder.to_string(), i));
            if !folders.iter().any(|f| f.0 == folder) {
                folders.push((folder.to_string(), None, None));
            }
        }
    }
    for (i, e) in entries.iter().enumerate() {
        let lower = e.name.to_lowercase();
        let Some(dot) = lower.rfind('.') else {
            continue;
        };
        if !matches!(&lower[dot + 1..], "png" | "jpg" | "jpeg") {
            continue;
        }
        let stem = &e.name[..dot];
        let (folder, kind) = if stem.to_lowercase().ends_with("shape") {
            (&stem[..stem.len() - 5], 0)
        } else if stem.to_lowercase().ends_with("grain") {
            (&stem[..stem.len() - 5], 1)
        } else {
            continue;
        };
        // (a dual brush's second, in Sub01: brought in with its first)
        if folder.contains("QuickLook") || folder.ends_with("Sub01/") {
            continue;
        }
        let at = match folders.iter().position(|f| f.0 == folder) {
            Some(at) => at,
            None => {
                folders.push((folder.to_string(), None, None));
                folders.len() - 1
            }
        };
        if kind == 0 {
            folders[at].1 = Some(i);
        } else {
            folders[at].2 = Some(i);
        }
    }
    folders.retain(|f| !f.0.ends_with("Sub01/") && !f.0.contains("QuickLook"));
    let many = folders.len() > 1;
    let mut out = Vec::new();
    for (folder, shape, grain) in &folders {
        let n = out.len() + 1;
        let settings = archives
            .iter()
            .find(|(f, _)| f == folder)
            .and_then(|(_, i)| unzip(bytes, &entries[*i]).ok())
            .and_then(|a| super::procreate::read(&a));
        let own = settings.as_ref().and_then(|s| s.name.clone());
        let mut b = Imported {
            name: match own {
                Some(n) => n,
                None if many => format!("{name} {n}"),
                None => name.into(),
            },
            ..Default::default()
        };
        // (dark paints, as Procreate's own pictures; an inverted one's white)
        let (shape_white, grain_white) = settings
            .as_ref()
            .map_or((true, true), |s| (!s.shape_inverted, !s.grain_inverted));
        let pic = |i: usize, white: bool| -> R<Grey> {
            let (rgba, w, h) = decode(&unzip(bytes, &entries[i])?)?;
            Ok(shrink(grey_of(&rgba, w, h, white), MAX_TIP))
        };
        if let Some(i) = shape {
            b.tip = Some(pic(*i, shape_white)?);
        }
        if let Some(i) = grain {
            b.grain = Some(pic(*i, grain_white)?);
        }
        b.settings = settings;
        if b.tip.is_some() || b.grain.is_some() || b.settings.is_some() {
            out.push(b);
        }
    }
    if out.is_empty() {
        return Err("no brushes inside".into());
    }
    Ok(out)
}

/// Any supported brush file (its name and bytes) → the brushes in it.
pub fn read_file(file_name: &str, bytes: &[u8]) -> R<Vec<Imported>> {
    let stem = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let (base, ext) = match stem.rfind('.') {
        Some(i) => (&stem[..i], stem[i + 1..].to_lowercase()),
        None => (stem, String::new()),
    };
    let base: String = base.chars().take(30).collect();
    let base = if base.is_empty() {
        "Brush".to_string()
    } else {
        base
    };
    match ext.as_str() {
        "myb" => Ok(vec![parse_myb(&String::from_utf8_lossy(bytes), &base)?]),
        "abr" => {
            let mut list = parse_abr(bytes, &base)?;
            if list.is_empty() {
                return Err("no picture tips inside".into());
            }
            list.truncate(MAX_PER_FILE);
            Ok(list)
        }
        "brush" | "brushset" => {
            let mut list = parse_zip_brushes(bytes, &base)?;
            list.truncate(MAX_PER_FILE);
            Ok(list)
        }
        // GIMP's brushes and Krita's presets (S18-T26)
        "gbr" => {
            let (n, g, spacing) = super::gimp_krita::gbr(bytes).ok_or("not a GIMP brush (.gbr)")?;
            let mut t = serde_json::Map::new();
            t.insert(
                "spacing".into(),
                serde_json::json!((0.5 / spacing.max(0.01) as f64).clamp(0.5, 10.0)),
            );
            t.insert("size".into(), serde_json::json!(g.w.max(g.h).clamp(1, 120)));
            Ok(vec![Imported {
                name: if n.is_empty() {
                    base
                } else {
                    n.chars().take(40).collect()
                },
                tip: Some(shrink(g, MAX_TIP)),
                settings: Some(super::procreate::Settings {
                    tweaks: t,
                    ..Default::default()
                }),
                ..Default::default()
            }])
        }
        "vbr" => Ok(vec![
            super::gimp_krita::vbr(&String::from_utf8_lossy(bytes), &base)
                .ok_or("not a GIMP generated brush (.vbr)")?,
        ]),
        "kpp" => Ok(vec![
            super::gimp_krita::kpp(bytes, &base, &|_| None).ok_or("not a Krita preset (.kpp)")?,
        ]),
        "bundle" => {
            let entries: Vec<(String, Vec<u8>)> = zip_entries(bytes)?
                .iter()
                .filter_map(|e| Some((e.name.clone(), unzip(bytes, e).ok()?)))
                .collect();
            let mut list = super::gimp_krita::bundle(&entries);
            if list.is_empty() {
                return Err("no brush presets inside".into());
            }
            list.truncate(MAX_PER_FILE);
            Ok(list)
        }
        "png" | "jpg" | "jpeg" | "webp" => {
            let (rgba, w, h) = decode(bytes)?;
            Ok(vec![Imported {
                name: base,
                tip: Some(shrink(grey_of(&rgba, w, h, false), MAX_TIP)),
                ..Default::default()
            }])
        }
        _ => Err(
            "use a .myb, .abr, .brush, .brushset, .gbr, .vbr, .kpp, .bundle or a picture".into(),
        ),
    }
}

/// Keeps imported brushes as My brushes, with their pictures (the current app's
/// `keepImported`). Returns them.
pub fn keep(list: Vec<Imported>) -> Vec<(Custom, Extras)> {
    list.into_iter()
        .map(|b| {
            let file = b.settings.clone().unwrap_or_default();
            let tip = b
                .tip
                .and_then(|g| mine::save_picture(&b.name, "tip", g.w, g.h, g.px));
            let grain = b
                .grain
                .and_then(|g| mine::save_picture(&b.name, "grain", g.w, g.h, g.px));
            let mut tweaks = serde_json::Map::new();
            // a picture tip stamps its own edges: a hard dab keeps them crisp
            if b.myb.is_none() {
                tweaks.insert("hardness".into(), 1.into());
            }
            // the file's own settings (a .brush's)
            tweaks.extend(file.tweaks.clone());
            let kept = mine::save(Custom {
                id: String::new(),
                name: b.name,
                base: NEW_BRUSH_BASE.into(),
                tweaks,
                source: b.myb,
            });
            if tip.is_some() || grain.is_some() {
                let d = Texture::default();
                mine::set_texture_of(
                    &kept.id,
                    Some(Texture {
                        grain_strength: match (&grain, file.grain_strength) {
                            (Some(_), Some(k)) => k,
                            (Some(_), None) => 0.8,
                            _ => d.grain_strength,
                        },
                        grain_scale: file.grain_scale.unwrap_or(d.grain_scale),
                        grain_motion: if grain.is_some() {
                            file.grain_motion
                        } else {
                            d.grain_motion
                        },
                        tip,
                        grain,
                        ..d
                    }),
                );
            }
            (
                kept,
                Extras {
                    taper: file.taper,
                    glaze: file.glaze,
                },
            )
        })
        .collect()
}

/// An import's brushes kept beside their files in Settings: their tapers and glazes.
pub fn keep_extras(s: &mut crate::settings::Settings, added: &[(Custom, Extras)]) {
    for (c, x) in added {
        if x.taper > 0.0 {
            s.brush_tapers.insert(c.id.clone(), x.taper);
        }
        if x.glaze {
            s.brush_glazes.insert(c.id.clone());
        }
    }
}

/// Reads brush files into My brushes: the brushes added, and a line for each file that
/// failed (the current app's `importBrushFiles`).
pub fn import_files(paths: &[std::path::PathBuf]) -> Imports {
    let mut out = Imports::default();
    for p in paths {
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // (a file this big is no brush)
        let read = std::fs::metadata(p)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > 200 << 20 {
                    Err("too big (over 200 MB)".to_string())
                } else {
                    std::fs::read(p).map_err(|e| e.to_string())
                }
            });
        // a brush set of Krayumi's own: its brushes, and the set
        let set = name
            .to_lowercase()
            .ends_with(&format!(".{}", super::sets::EXTENSION));
        if set {
            match read.and_then(|b| super::sets::import(&b)) {
                Ok((set_name, added, ids)) => {
                    out.added.extend(added);
                    out.sets.push((set_name, ids));
                }
                Err(e) => out.errors.push(format!("{name}: {e}")),
            }
            continue;
        }
        match read.and_then(|b| read_file(&name, &b)) {
            Ok(list) => out.added.extend(keep(list)),
            Err(e) => out.errors.push(format!("{name}: {e}")),
        }
    }
    out
}

/// One line saying how an import went (the current app's `importNote`).
pub fn note(added: usize, errors: &[String]) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!(
            "Added {added} brush{} to My brushes.",
            if added == 1 { "" } else { "es" }
        ));
    }
    parts.extend(errors.iter().cloned());
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 2 file with one 4 × 3 tip, packed.
    fn abr_v2() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(2u16.to_be_bytes());
        b.extend(1u16.to_be_bytes());
        let mut body = Vec::new();
        body.extend(0u32.to_be_bytes()); // misc
        body.extend(25u16.to_be_bytes()); // spacing
        body.extend(2u32.to_be_bytes()); // a name 2 long
        body.extend([0, b'A', 0, b'B']);
        body.push(1); // antialias
        body.extend([0u8; 8]);
        for v in [0i32, 0, 3, 4] {
            body.extend(v.to_be_bytes());
        }
        body.extend(8u16.to_be_bytes()); // depth
        body.push(1); // packed
        // rows: [255 ×4], [1, 2, 3, 4], [0 ×4]
        let rows: [Vec<u8>; 3] = [vec![0xFD, 255], vec![3, 1, 2, 3, 4], vec![0xFD, 0]];
        for r in &rows {
            body.extend((r.len() as u16).to_be_bytes());
        }
        for r in &rows {
            body.extend(r);
        }
        b.extend(2u16.to_be_bytes());
        b.extend((body.len() as u32).to_be_bytes());
        b.extend(body);
        b
    }

    #[test]
    fn an_abr_tip_comes_in() {
        let list = parse_abr(&abr_v2(), "Set").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Set 1");
        let t = list[0].tip.as_ref().unwrap();
        assert_eq!((t.w, t.h), (4, 3));
        assert_eq!(t.px, [255, 255, 255, 255, 1, 2, 3, 4, 0, 0, 0, 0]);
        assert!(parse_abr(&[0, 5, 0, 0], "x").is_err(), "version 5");
        assert!(read_file("a.abr", &[0, 2]).is_err(), "ends early");
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        // stored (no compression), as a minimal zip writer would
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let off = out.len() as u32;
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(0u32.to_le_bytes()); // crc (not checked)
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(0u32.to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((name.len() as u16).to_le_bytes());
            central.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(off.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0, 0, 0, 0]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn png_grey(w: u32, h: u32, v: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().unwrap();
        wr.write_image_data(&[v, v, v, 255].repeat((w * h) as usize))
            .unwrap();
        drop(wr);
        out
    }

    #[test]
    fn a_brushset_gives_each_brush_its_pictures() {
        let shape = png_grey(8, 8, 255);
        let grain = png_grey(300, 4, 64);
        let z = zip_of(&[
            ("one/Shape.png", &shape),
            ("one/Grain.png", &grain),
            ("two/Shape.png", &shape),
            ("two/QuickLook/Thumbnail.png", &shape),
            ("__MACOSX/one/Shape.png", &shape),
        ]);
        let list = read_file("Inks.brushset", &z).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Inks 1");
        // white is paint in these
        assert!(list[0].tip.as_ref().unwrap().px.iter().all(|&v| v == 255));
        // a big grain shrunk to 256 across
        let g = list[0].grain.as_ref().unwrap();
        assert_eq!((g.w, g.h), (256, 3));
        assert!(list[1].grain.is_none());
        let one = read_file("Pen.brush", &zip_of(&[("Shape.png", &shape)])).unwrap();
        assert_eq!(one[0].name, "Pen");
        assert!(read_file("x.brush", &zip_of(&[("a.txt", b"hi")])).is_err());
        assert!(read_file("x.brush", b"no zip").is_err());
    }

    #[test]
    fn a_picture_and_a_myb_come_in() {
        // dark on light: dark paints
        let list = read_file("Dot.png", &png_grey(4, 4, 0)).unwrap();
        assert!(list[0].tip.as_ref().unwrap().px.iter().all(|&v| v == 255));
        let myb = super::super::bundled("deevad-liner").unwrap().myb;
        let b = read_file("/some/where/Liner copy.myb", myb.as_bytes()).unwrap();
        assert_eq!(b[0].name, "Liner copy");
        assert!(b[0].myb.is_some());
        assert!(read_file("bad.myb", b"{\"no\": 1}").is_err());
        assert!(read_file("x.txt", b"").is_err());
    }

    /// S18-T12: a version 6 ABR's preset keeps its tip, name, size, spacing, scattering
    /// and size jitter.
    #[test]
    fn an_abr_preset_comes_in_with_its_dynamics() {
        let id = "a".repeat(36);
        let mut item = vec![36u8];
        item.extend(id.as_bytes());
        item.extend([0u8; 10]);
        for v in [0i32, 0, 2, 3] {
            item.extend(v.to_be_bytes());
        }
        item.extend(8u16.to_be_bytes());
        item.push(0);
        item.extend([255u8, 0, 255, 0, 255, 0]);
        while item.len() % 4 != 0 {
            item.push(0);
        }
        let mut samp = (item.len() as u32).to_be_bytes().to_vec();
        samp.extend(&item);
        let desc = super::super::abr_desc::tests::one_preset(&id);
        let mut f = 6u16.to_be_bytes().to_vec();
        f.extend(1u16.to_be_bytes());
        for (k, data) in [(b"samp", &samp), (b"desc", &desc)] {
            f.extend(b"8BIM");
            f.extend(k);
            f.extend((data.len() as u32).to_be_bytes());
            f.extend(data.iter());
            if data.len() % 2 == 1 {
                f.push(0);
            }
        }
        let list = read_file("Chalk.abr", &f).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Chalky");
        assert_eq!(list[0].tip.as_ref().map(|t| (t.w, t.h)), Some((3, 2)));
        let t = &list[0].settings.as_ref().unwrap().tweaks;
        assert_eq!(t["size"].as_f64(), Some(30.0));
        assert!((t["jitter"].as_f64().unwrap() - 1.2).abs() < 1e-4);
        assert!((t["sizeRandom"].as_f64().unwrap() - 0.3).abs() < 1e-4);
    }

    /// S18-T12: a Procreate brush keeps its settings (its name, size, spacing, pressure
    /// size, taper, glaze, grain) as it's kept in My brushes; a brush without pictures (a
    /// round tip) comes in too.
    #[test]
    fn a_procreate_brush_keeps_its_settings() {
        use serde_json::json;
        let home =
            crate::paths::test_root().join(format!("pimport-{:?}", std::thread::current().id()));
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home));
        let archive = super::super::procreate::tests::archive(&[
            ("name", json!("Dry Ink")),
            ("maxSize", json!(0.2)),
            ("plotSpacing", json!(0.1)),
            ("dynamicsPressureSize", json!(0.6)),
            ("taperEndLength", json!(0.25)),
            ("textureApplication", json!(0.0)),
            ("grainDepth", json!(0.5)),
        ]);
        let shape = png_grey(8, 8, 255);
        let grain = png_grey(16, 16, 128);
        let z = zip_of(&[
            ("Brush.archive", &archive),
            ("Shape.png", &shape),
            ("Grain.png", &grain),
        ]);
        let list = read_file("x.brush", &z).unwrap();
        assert_eq!(list[0].name, "Dry Ink");
        let kept = keep(list);
        let (c, x) = &kept[0];
        assert!((c.tweaks["size"].as_f64().unwrap() - 51.2).abs() < 0.01);
        assert!((c.tweaks["pressureSize"].as_f64().unwrap() - 0.6).abs() < 1e-6);
        assert_eq!(x.taper, 30.0);
        assert!(x.glaze);
        let t = super::super::texture(&c.id);
        assert!(t.grain.is_some() && t.grain_motion.moving);
        assert!((t.grain_strength - 0.5).abs() < 1e-6);
        let mut st = crate::settings::Settings::default();
        keep_extras(&mut st, &kept);
        assert_eq!(st.brush_tapers.get(&c.id), Some(&30.0));
        assert!(st.brush_glazes.contains(&c.id));
        // a round brush: its settings alone
        let round = zip_of(&[("Brush.archive", &archive)]);
        assert_eq!(read_file("y.brush", &round).unwrap().len(), 1);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    }

    #[test]
    fn imported_brushes_are_kept_as_mine_and_paint() {
        crate::paths::TEST_HOME
            .with(|h| *h.borrow_mut() = Some(crate::paths::test_root().join("import")));
        let kept = keep(read_file("Dot.png", &png_grey(16, 16, 0)).unwrap());
        assert_eq!(kept.len(), 1);
        let t = super::super::texture(&kept[0].0.id);
        let tip = t.tip.clone().expect("a picture tip");
        assert_eq!(super::super::mine::picture(&tip).unwrap().w, 16);
        // it paints with its picture tip
        let px =
            super::super::preview::draw(&super::super::source(&kept[0].0.id).unwrap(), &t, 64, 64);
        assert!(px.chunks(4).any(|p| p[0] < 128));
        assert_eq!(note(1, &[]), "Added 1 brush to My brushes.");
        assert_eq!(
            note(2, &["x: no".into()]),
            "Added 2 brushes to My brushes. x: no"
        );
    }
}
