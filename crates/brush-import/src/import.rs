//! Reading brushes from other apps' files (shared by the app's Import brushes… and the
//! website's community uploads, S21-T04). Keeping them is the caller's: the app saves them as
//! My brushes, the server packs them (`krayumi-brush-convert`).
//!
//! - `.myb`: the engine runs these as they are;
//! - `.abr` (versions 1, 2 and 6–10): their sampled tips become picture tips on a plain round
//!   brush (the format's other settings have no match here and are left out);
//! - `.brush` / `.brushset` (zip files): each brush's Shape and Grain pictures become a
//!   picture tip and a grain, and its settings (`Brush.archive`: size, spacing, StreamLine,
//!   pressure and speed, taper, glaze, grain, wet mix, colour dynamics) come with it
//!   ([`crate::procreate`]);
//! - `.sut` / `.sutg`: Clip Studio's brushes ([`crate::clip_studio`]);
//! - a PNG, JPEG or WebP: the ibisPaint brushes in its QR codes ([`crate::ibispaint`]), or
//!   else a picture tip (dark, opaque pixels paint).
//!
//! Run off the window's thread: a file can be big.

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
    pub settings: Option<crate::procreate::Settings>,
    /// brought in close but not whole: its pictures couldn't come (an ibisPaint code carries
    /// none; a Clip Studio tip kept encrypted), so it paints with a round tip
    pub approximate: bool,
}

/// Largest tip or grain side kept (pixels).
pub const MAX_TIP: u32 = 256;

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

/// Largest picture side read (pixels), and the most memory one decode may take.
pub const MAX_PICTURE_SIDE: u32 = 8192;
const MAX_DECODE_BYTES: u64 = 300 << 20;

/// A picture's straight RGBA8 pixels. Its size is checked from its header before any
/// pixels are decoded, so a small file claiming a huge picture costs nothing.
pub fn decode(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "not a picture this app reads".to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PICTURE_SIDE);
    limits.max_image_height = Some(MAX_PICTURE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => "a picture too big or empty".to_string(),
        _ => "not a picture this app reads".to_string(),
    })?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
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
    // (a damaged file's bounds can be anything: no overflow)
    let w = i64::from(right) - i64::from(left);
    let h = i64::from(bottom) - i64::from(top);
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
    let mut presets: Vec<crate::abr_desc::Preset> = Vec::new();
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
            presets = crate::abr_desc::presets(r.b.get(r.pos..end).unwrap_or_default());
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
            settings: Some(crate::procreate::Settings {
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

/// A file inside a zip, as its directory lists it.
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub size: usize,
    pub offset: usize,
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

/// The files a zip lists.
pub fn zip_entries(b: &[u8]) -> R<Vec<ZipEntry>> {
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

/// One file of a zip, unpacked (at most 64 MB).
pub fn unzip(b: &[u8], e: &ZipEntry) -> R<Vec<u8>> {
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

/// The most a Krita bundle may unpack to, and the most entries read from one.
const BUNDLE_UNPACKED_MOST: usize = 1 << 30;
const BUNDLE_ENTRIES_MOST: usize = 20_000;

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
            .and_then(|a| crate::procreate::read(&a));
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

/// Any supported brush file (its name and bytes) → at most `max` of the brushes in it.
pub fn read_file(file_name: &str, bytes: &[u8], max: usize) -> R<Vec<Imported>> {
    let max_per_file = max;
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
            list.truncate(max_per_file);
            Ok(list)
        }
        "brush" | "brushset" => {
            let mut list = parse_zip_brushes(bytes, &base)?;
            list.truncate(max_per_file);
            Ok(list)
        }
        // GIMP's brushes and Krita's presets (S18-T26)
        "gbr" => {
            let (n, g, spacing) = crate::gimp_krita::gbr(bytes).ok_or("not a GIMP brush (.gbr)")?;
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
                settings: Some(crate::procreate::Settings {
                    tweaks: t,
                    ..Default::default()
                }),
                ..Default::default()
            }])
        }
        "vbr" => Ok(vec![
            crate::gimp_krita::vbr(&String::from_utf8_lossy(bytes), &base)
                .ok_or("not a GIMP generated brush (.vbr)")?,
        ]),
        "kpp" => Ok(vec![
            crate::gimp_krita::kpp(bytes, &base, &|_| None).ok_or("not a Krita preset (.kpp)")?,
        ]),
        "bundle" => {
            // (unpacked up to a total: a small bundle of tightly packed entries can't make
            // this hold more than a real bundle would)
            let mut room = BUNDLE_UNPACKED_MOST;
            let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
            for e in zip_entries(bytes)?.iter().take(BUNDLE_ENTRIES_MOST) {
                let Ok(data) = unzip(bytes, e) else {
                    continue;
                };
                if data.len() > room {
                    return Err("a bundle too big to open".into());
                }
                room -= data.len();
                entries.push((e.name.clone(), data));
            }
            let mut list = crate::gimp_krita::bundle(&entries);
            if list.is_empty() {
                return Err("no brush presets inside".into());
            }
            list.truncate(max_per_file);
            Ok(list)
        }
        // Clip Studio's brushes (#968)
        "sut" | "sutg" => {
            let mut list = crate::clip_studio::read(bytes, &base)?;
            list.truncate(max_per_file);
            Ok(list)
        }
        "png" | "jpg" | "jpeg" | "webp" => {
            let (rgba, w, h) = decode(bytes)?;
            // a picture of ibisPaint brush QR codes: their brushes (#969)
            let mut codes = crate::ibispaint::from_picture(&rgba, w, h);
            if !codes.is_empty() {
                codes.truncate(max_per_file);
                return Ok(codes);
            }
            Ok(vec![Imported {
                name: base,
                tip: Some(shrink(grey_of(&rgba, w, h, false), MAX_TIP)),
                ..Default::default()
            }])
        }
        _ => Err(
            "use a .myb, .abr, .brush, .brushset, .gbr, .vbr, .kpp, .bundle, .sut, .sutg or a picture"
                .into(),
        ),
    }
}
