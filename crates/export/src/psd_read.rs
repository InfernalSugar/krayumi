//! Reading Photoshop files (.psd, and large documents, .psb) into layers a canvas can take
//! (the current app's `psd-read.ts`): 8- or 16-bit RGB or greyscale, raw, PackBits or ZIP
//! channels; layer names, opacity, blend modes, visibility, clipping, layer masks and groups.
//! A file without layers comes in as its flattened picture. What a canvas can't keep
//! (adjustment and fill layers, layer effects, groups inside groups…) is listed in `notes`,
//! so the person knows. ([`super::psd`] writes these files.)

use std::collections::HashSet;

/// A layer as read: canvas-size pixels and its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadLayer {
    pub name: String,
    /// straight-alpha RGBA, canvas size
    pub rgba: Vec<u8>,
    /// 0–1
    pub opacity: f32,
    /// the canvas's blend names (normal, multiply…)
    pub blend: String,
    pub visible: bool,
    /// clipped to the layer below
    pub clip: bool,
    /// greyscale, one byte a canvas pixel (255 = shown)
    pub mask: Option<Vec<u8>>,
    /// the group it's in: 1-based index into `groups` (0: none)
    pub group: usize,
    /// its layer effects as the app's layer style (`LayerStyle`'s JSON), if any are on
    pub style: Option<serde_json::Value>,
    /// an adjustment layer: its settings as the app's AdjustSpec (no pixels of its own:
    /// `rgba` is clear, `mask` its mask). Colour balance (`blnc`) so far
    pub adjust: Option<serde_json::Value>,
    /// a fill layer: its fill as the app describes it (ppstudio FORMAT.md, "Fill
    /// layers"). Photoshop's gradient fills (`GdFl`) so far
    pub fill: Option<serde_json::Value>,
    /// a text layer kept editable (its words, runs and box); `rgba` still its pixels
    pub text: Option<crate::psd_text::ReadText>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadGroup {
    pub name: String,
    pub opacity: f32,
    pub visible: bool,
    /// the group it's in: 1-based index into `groups` (0: none)
    pub parent: usize,
    /// a blend mode of its own (the app's name); none: pass-through
    pub blend: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadPsd {
    pub width: u32,
    pub height: u32,
    /// bottom → top
    pub layers: Vec<ReadLayer>,
    pub groups: Vec<ReadGroup>,
    /// what didn't come in as it was, in plain words
    pub notes: Vec<String>,
    /// the colour space its pixels are in (a file with a Display P3 profile: P3; one in
    /// another profile comes turned into sRGB: see [`crate::profile`])
    pub space: crate::Space,
    /// its print resolution, pixels an inch (resource 1005), if it says one
    pub dpi: Option<f64>,
    /// an animation (a Procreate file with Animation Assist on): its frame rate and frames
    pub animation: Option<ReadAnimation>,
}

/// An animation read: frames a second, and each frame (first first) as the layers it shows
/// (indices into `layers`) and how many frames it's held (1: not held).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadAnimation {
    pub fps: u32,
    pub frames: Vec<(Vec<usize>, u32)>,
}

/// The largest side a file may have here (a canvas's).
pub const SIDE_MAX: u32 = 16384;

pub(crate) fn blend_of(key: &str) -> Option<&'static str> {
    Some(match key {
        "norm" | "pass" => "normal",
        "mul " => "multiply",
        "scrn" => "screen",
        "over" => "overlay",
        "dark" => "darken",
        "lite" => "lighten",
        "lddg" => "add",
        "idiv" => "color-burn",
        "lbrn" => "linear-burn",
        "dkCl" => "darker-color",
        "div " => "color-dodge",
        "lgCl" => "lighter-color",
        "sLit" => "soft-light",
        "hLit" => "hard-light",
        "vLit" => "vivid-light",
        "lLit" => "linear-light",
        "pLit" => "pin-light",
        "hMix" => "hard-mix",
        "diff" => "difference",
        "smud" => "exclusion",
        "fsub" => "subtract",
        "fdiv" => "divide",
        "hue " => "hue",
        "sat " => "saturation",
        "colr" => "color",
        "lum " => "luminosity",
        _ => return None,
    })
}

/// Layers that are settings, not pixels: adjustment and fill layers.
const ADJUSTMENTS: [&str; 20] = [
    "levl", "curv", "brit", "blnc", "hue ", "hue2", "selc", "mixr", "grdm", "phfl", "expA", "vibA",
    "thrs", "post", "nvrt", "blwh", "clrL", "SoCo", "GdFl", "PtFl",
];

/// In a .psb, these blocks' lengths are 8 bytes.
const LONG_KEYS: [&str; 13] = [
    "LMsk", "Lr16", "Lr32", "Layr", "Mt16", "Mt32", "Mtrn", "Alph", "FMsk", "lnk2", "FEid", "FXid",
    "PxSD",
];

fn mode_name(m: u16) -> &'static str {
    match m {
        0 => "black-and-white (bitmap)",
        2 => "indexed colour",
        4 => "CMYK",
        7 => "multichannel",
        8 => "duotone",
        9 => "Lab colour",
        _ => "a colour mode the app doesn't know",
    }
}

type R<T> = Result<T, String>;

/// A file's colours: how its channels make a pixel.
enum Model {
    Grey,
    Rgb,
    /// stored as Photoshop keeps them: 255 is no ink
    Cmyk,
    Lab,
    /// a picture of colour numbers into this table
    Indexed(Vec<[u8; 3]>),
    /// one bit a pixel, 1 black
    Bitmap,
}

impl Model {
    /// how many of a layer's channels (from 0) are colours
    fn colours(&self) -> usize {
        match self {
            Model::Grey | Model::Indexed(_) | Model::Bitmap => 1,
            Model::Rgb | Model::Lab => 3,
            Model::Cmyk => 4,
        }
    }

    fn rgb(&self, c: [u8; 4]) -> [u8; 3] {
        match self {
            Model::Grey | Model::Bitmap => [c[0]; 3],
            Model::Rgb => [c[0], c[1], c[2]],
            Model::Cmyk => {
                // (no ink profile: the simple sum, which keeps pure colours pure)
                let k = c[3] as u32;
                [c[0], c[1], c[2]].map(|v| ((v as u32 * k + 127) / 255) as u8)
            }
            Model::Lab => lab_to_srgb(c[0], c[1], c[2]),
            Model::Indexed(t) => t.get(c[0] as usize).copied().unwrap_or([0; 3]),
        }
    }
}

/// Photoshop's Lab (L 0–255 for 0–100, a and b 128 for 0), D50 → sRGB.
pub(crate) fn lab_to_srgb(l: u8, a: u8, b: u8) -> [u8; 3] {
    let l = l as f32 * 100.0 / 255.0;
    let (a, b) = (a as f32 - 128.0, b as f32 - 128.0);
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let inv = |t: f32| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            3.0 * (6.0f32 / 29.0).powi(2) * (t - 4.0 / 29.0)
        }
    };
    // D50 white
    let (x, y, z) = (0.964_22 * inv(fx), inv(fy), 0.825_21 * inv(fz));
    // XYZ (D50) → linear sRGB, Bradford-adapted to D65
    let r = 3.133_856 * x - 1.616_867 * y - 0.490_615 * z;
    let g = -0.978_768 * x + 1.916_142 * y + 0.033_454 * z;
    let bl = 0.071_945 * x - 0.228_991 * y + 1.405_243 * z;
    [r, g, bl].map(|v| (to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8)
}

fn short() -> String {
    "the file ends too soon (is it whole?)".into()
}

struct In<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> In<'a> {
    fn need(&self, n: usize) -> R<()> {
        if self.p.checked_add(n).is_none_or(|e| e > self.b.len()) {
            return Err(short());
        }
        Ok(())
    }
    fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        self.need(n)?;
        let s = &self.b[self.p..self.p + n];
        self.p += n;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> R<i16> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> R<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> R<u64> {
        let hi = self.u32()? as u64;
        Ok((hi << 32) | self.u32()? as u64)
    }
    /// A length: 8 bytes in a .psb's long blocks, else 4.
    fn len(&mut self, long: bool) -> R<usize> {
        let v = if long {
            self.u64()?
        } else {
            self.u32()? as u64
        };
        usize::try_from(v).map_err(|_| short())
    }
    fn str(&mut self, n: usize) -> R<String> {
        Ok(self.bytes(n)?.iter().map(|&c| c as char).collect())
    }
    fn skip(&mut self, n: usize) -> R<()> {
        self.need(n)?;
        self.p += n;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Rect {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
}

impl Rect {
    fn w(&self) -> usize {
        (self.right - self.left).max(0) as usize
    }
    fn h(&self) -> usize {
        (self.bottom - self.top).max(0) as usize
    }
}

struct Channel {
    id: i16,
    len: usize,
    data: Option<Vec<u8>>,
}

struct Mask {
    rect: Rect,
    fill: u8,
    off: bool,
}

struct Record {
    name: String,
    rect: Rect,
    channels: Vec<Channel>,
    blend: String,
    opacity: f32,
    clip: bool,
    visible: bool,
    mask: Option<Mask>,
    /// lsct / lsdk: 1 or 2 open / closed folder, 3 the end of a folder
    section: u32,
    keys: HashSet<String>,
    /// its effects block (`lmfx` if there is one, else `lfx2`)
    effects: Option<Vec<u8>>,
    /// a colour balance adjustment's block (`blnc`)
    balance: Option<Vec<u8>>,
    /// a gradient fill layer's block (`GdFl`)
    gradient: Option<Vec<u8>>,
    /// a text layer's type tool block (`TySh`)
    tysh: Option<Vec<u8>>,
}

/// PackBits rows (Photoshop's RLE) into `out`, each row `row_bytes` long.
fn unpack_rows(src: &mut In, counts: &[usize], row_bytes: usize, out: &mut [u8]) -> R<()> {
    let mut at = 0;
    for &n in counts {
        let row = src.bytes(n)?;
        let (mut p, mut o) = (0usize, at);
        let end = (at + row_bytes).min(out.len());
        while p < row.len() && o < end {
            let h = row[p];
            p += 1;
            if h < 128 {
                let k = (h as usize + 1).min(end - o).min(row.len() - p);
                out[o..o + k].copy_from_slice(&row[p..p + k]);
                o += k;
                p += h as usize + 1;
            } else if h > 128 {
                let k = (257 - h as usize).min(end - o);
                let v = row.get(p).copied().unwrap_or(0);
                p += 1;
                out[o..o + k].fill(v);
                o += k;
            }
        }
        at += row_bytes;
    }
    Ok(())
}

/// Light (linear) → sRGB's curve, 0–1.
pub(crate) fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Whether a colour profile (an ICC file's bytes, or its name) is light-linear: "linear"
/// in its name, Krita's g10 profiles, scRGB.
pub(crate) fn is_linear(p: &[u8]) -> bool {
    let low: Vec<u8> = p.iter().map(|b| b.to_ascii_lowercase()).collect();
    [&b"-g10"[..], b"linear", b"scrgb"]
        .iter()
        .any(|k| low.windows(k.len()).any(|w| w == *k))
}

/// 16-bit samples → 8-bit, through sRGB's curve if `linear`.
fn table16(linear: bool) -> Vec<u8> {
    (0..=65535u32)
        .map(|v| {
            let f = v as f32 / 65535.0;
            ((if linear { to_srgb(f) } else { f }) * 255.0).round() as u8
        })
        .collect()
}

/// Some channels' pixels: `planes` channels of cols × rows samples, compressed as `comp`,
/// from `src` (its next `len` bytes). 8-bit, back. The first `light` planes are colours
/// kept as light (linear), turned into sRGB's; 32-bit samples are floats, always light.
#[allow(clippy::too_many_arguments)]
fn decode(
    src: &mut In,
    comp: u16,
    cols: usize,
    rows: usize,
    planes: usize,
    depth: u16,
    big: bool,
    len: usize,
    light: usize,
) -> R<Vec<u8>> {
    let bps = depth as usize / 8;
    if !matches!(bps, 1 | 2 | 4) {
        return Err(format!("{depth}-bit samples where they can't be"));
    }
    let row_bytes = cols * bps;
    let total = row_bytes
        .checked_mul(rows)
        .and_then(|n| n.checked_mul(planes))
        .filter(|&n| n <= 4 << 30)
        .ok_or("a layer is too big to be real")?;
    let mut raw = vec![0u8; total];
    match comp {
        0 => {
            let n = total.min(len).min(src.b.len() - src.p);
            raw[..n].copy_from_slice(src.bytes(n)?);
        }
        1 => {
            let mut counts = Vec::with_capacity(rows * planes);
            for _ in 0..rows * planes {
                counts.push(if big {
                    src.u32()? as usize
                } else {
                    src.u16()? as usize
                });
            }
            unpack_rows(src, &counts, row_bytes, &mut raw)?;
        }
        2 | 3 => {
            let z = src.bytes(len.min(src.b.len() - src.p))?;
            let out = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(z, total)
                .or_else(|_| miniz_oxide::inflate::decompress_to_vec_with_limit(z, total))
                .map_err(|_| "a layer's compressed pixels are damaged".to_string())?;
            let n = out.len().min(total);
            raw[..n].copy_from_slice(&out[..n]);
            if comp == 3 {
                // "with prediction": each sample is the difference from the one before it
                for r in 0..rows * planes {
                    let o = r * row_bytes;
                    if bps == 1 {
                        for x in 1..cols {
                            raw[o + x] = raw[o + x].wrapping_add(raw[o + x - 1]);
                        }
                    } else if bps == 4 {
                        // floats: the row's bytes, differences one after another, then
                        // split into every sample's first bytes, second bytes…
                        for x in 1..row_bytes {
                            raw[o + x] = raw[o + x].wrapping_add(raw[o + x - 1]);
                        }
                        let row: Vec<u8> = raw[o..o + row_bytes].to_vec();
                        for x in 0..cols {
                            for k in 0..4 {
                                raw[o + x * 4 + k] = row[k * cols + x];
                            }
                        }
                    } else {
                        for x in 1..cols {
                            let i = o + x * 2;
                            let v = u16::from_be_bytes([raw[i], raw[i + 1]])
                                .wrapping_add(u16::from_be_bytes([raw[i - 2], raw[i - 1]]));
                            raw[i..i + 2].copy_from_slice(&v.to_be_bytes());
                        }
                    }
                }
            }
        }
        c => {
            return Err(format!(
                "a layer uses a compression the app doesn't know ({c})"
            ));
        }
    }
    let plane = cols * rows;
    match bps {
        1 if light > 0 => {
            let t: Vec<u8> = (0..=255u32)
                .map(|v| (to_srgb(v as f32 / 255.0) * 255.0).round() as u8)
                .collect();
            for v in &mut raw[..plane * light.min(planes)] {
                *v = t[*v as usize];
            }
            Ok(raw)
        }
        1 => Ok(raw),
        2 => {
            let (lin, flat) = (table16(true), table16(false));
            Ok((0..plane * planes)
                .map(|i| {
                    let v = u16::from_be_bytes([raw[i * 2], raw[i * 2 + 1]]) as usize;
                    if i / plane < light { lin[v] } else { flat[v] }
                })
                .collect())
        }
        4 => {
            let lin = table16(true);
            Ok((0..plane * planes)
                .map(|i| {
                    let f = f32::from_be_bytes([
                        raw[i * 4],
                        raw[i * 4 + 1],
                        raw[i * 4 + 2],
                        raw[i * 4 + 3],
                    ]);
                    let f = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
                    if i / plane < light {
                        lin[(f * 65535.0).round() as usize]
                    } else {
                        (f * 255.0).round() as u8
                    }
                })
                .collect())
        }
        _ => unreachable!("checked above"),
    }
}

fn read_rect(s: &mut In) -> R<Rect> {
    Ok(Rect {
        top: s.i32()?,
        left: s.i32()?,
        bottom: s.i32()?,
        right: s.i32()?,
    })
}

fn read_record(s: &mut In, big: bool) -> R<Record> {
    let rect = read_rect(s)?;
    let n = s.u16()?;
    if n > 56 {
        return Err("a layer has too many channels to be real".into());
    }
    let mut channels = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let id = s.i16()?;
        let len = s.len(big)?;
        channels.push(Channel {
            id,
            len,
            data: None,
        });
    }
    let sig = s.str(4)?;
    if sig != "8BIM" && sig != "8B64" {
        return Err("a layer's description is damaged".into());
    }
    let blend = s.str(4)?;
    let opacity = s.u8()? as f32 / 255.0;
    let clip = s.u8()? == 1;
    let flags = s.u8()?;
    s.u8()?;
    let extra = s.u32()? as usize;
    let end = s.p + extra;
    let mut mask = None;
    let mask_len = s.u32()? as usize;
    if mask_len >= 20 {
        let at = s.p;
        let r = read_rect(s)?;
        let fill = s.u8()?;
        let mflags = s.u8()?;
        mask = Some(Mask {
            rect: r,
            fill,
            off: mflags & 2 != 0,
        });
        s.p = at + mask_len;
    } else {
        s.skip(mask_len)?;
    }
    let ranges = s.u32()? as usize;
    s.skip(ranges)?;
    let name_len = s.u8()? as usize;
    let mut name = s.str(name_len)?;
    s.skip((4 - ((name_len + 1) % 4)) % 4)?;
    let mut section = 0;
    let mut keys = HashSet::new();
    let mut effects: Option<Vec<u8>> = None;
    let mut balance: Option<Vec<u8>> = None;
    let mut gradient: Option<Vec<u8>> = None;
    let mut tysh: Option<Vec<u8>> = None;
    while s.p + 12 <= end {
        let bsig = s.str(4)?;
        if bsig != "8BIM" && bsig != "8B64" {
            break;
        }
        let key = s.str(4)?;
        let len = s.len(big && LONG_KEYS.contains(&key.as_str()))?;
        let at = s.p;
        if key == "luni" && len >= 4 {
            let k = (s.u32()? as usize).min((len - 4) >> 1);
            let mut u = Vec::with_capacity(k);
            for _ in 0..k {
                u.push(s.u16()?);
            }
            let u = String::from_utf16_lossy(&u)
                .trim_end_matches('\0')
                .to_string();
            if !u.is_empty() {
                name = u;
            }
        } else if (key == "lsct" || key == "lsdk") && len >= 4 {
            section = s.u32()?;
        } else if key == "TySh" {
            tysh = Some(s.bytes(len.min(end.saturating_sub(s.p)))?.to_vec());
        } else if key == "blnc" {
            balance = Some(s.bytes(len.min(end.saturating_sub(s.p)))?.to_vec());
        } else if key == "GdFl" {
            gradient = Some(s.bytes(len.min(end.saturating_sub(s.p)))?.to_vec());
        } else if key == "lmfx" || (key == "lfx2" && effects.is_none()) {
            effects = Some(s.bytes(len.min(end.saturating_sub(s.p)))?.to_vec());
        }
        keys.insert(key);
        s.p = end.min(at + len + (len % 2));
    }
    s.p = end;
    Ok(Record {
        name,
        rect,
        channels,
        blend,
        opacity,
        clip,
        visible: flags & 2 == 0,
        mask,
        section,
        keys,
        effects,
        balance,
        gradient,
        tysh,
    })
}

/// The layer info block: its records, then every layer's channels.
fn read_layers(s: &mut In, end: usize, big: bool, depth: u16, linear: bool) -> R<Vec<Record>> {
    let count = s.i16()?.unsigned_abs() as usize;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        records.push(read_record(s, big)?);
    }
    for r in &mut records {
        for c in &mut r.channels {
            let at = s.p;
            if c.len < 2 {
                s.p = at + c.len;
                continue;
            }
            let comp = s.u16()?;
            let rect = match (&r.mask, c.id) {
                (Some(m), -2) => m.rect,
                _ => r.rect,
            };
            if c.id >= -2 && rect.w() > 0 && rect.h() > 0 {
                c.data = Some(decode(
                    s,
                    comp,
                    rect.w(),
                    rect.h(),
                    1,
                    depth,
                    big,
                    c.len - 2,
                    usize::from(linear && c.id >= 0),
                )?);
            }
            s.p = at + c.len;
            if s.p > end {
                return Err("the layers run past their section (is the file whole?)".into());
            }
        }
    }
    Ok(records)
}

/// A record's pixels on a canvas-size RGBA (straight alpha).
fn paint(r: &Record, w: usize, h: usize, model: &Model) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let ch = |id: i16| {
        r.channels
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.data.as_deref())
    };
    let cs = [ch(0), ch(1), ch(2), ch(3)];
    let ca = ch(-1);
    let cw = r.rect.w();
    let y0 = r.rect.top.max(0) as usize;
    let y1 = (r.rect.bottom.max(0) as usize).min(h);
    let x0 = r.rect.left.max(0) as usize;
    let x1 = (r.rect.right.max(0) as usize).min(w);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y as i64 - r.rect.top as i64) as usize * cw
                + (x as i64 - r.rect.left as i64) as usize;
            let o = (y * w + x) * 4;
            let get = |c: Option<&[u8]>, d: u8| c.and_then(|c| c.get(i).copied()).unwrap_or(d);
            let rgb = model.rgb(cs.map(|c| get(c, 0)));
            out[o..o + 3].copy_from_slice(&rgb);
            out[o + 3] = get(ca, 255);
        }
    }
    out
}

fn mask_of(r: &Record, w: usize, h: usize) -> Option<Vec<u8>> {
    let data = r.channels.iter().find(|c| c.id == -2)?.data.as_ref()?;
    let m = r.mask.as_ref().filter(|m| !m.off)?;
    let mut out = vec![m.fill; w * h];
    let mw = m.rect.w();
    let y0 = m.rect.top.max(0) as usize;
    let y1 = (m.rect.bottom.max(0) as usize).min(h);
    let x0 = m.rect.left.max(0) as usize;
    let x1 = (m.rect.right.max(0) as usize).min(w);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y as i64 - m.rect.top as i64) as usize * mw
                + (x as i64 - m.rect.left as i64) as usize;
            out[y * w + x] = data.get(i).copied().unwrap_or(m.fill);
        }
    }
    Some(out)
}

/// A folder while reading (only the outermost is a group here: `group` > 0).
#[derive(Clone, Copy)]
struct Folder {
    group: usize,
    opacity: f32,
    visible: bool,
}

/// Reads a .psd or .psb. The error says why it can't be, in plain words.
pub fn read_psd(bytes: &[u8]) -> R<ReadPsd> {
    let mut s = In { b: bytes, p: 0 };
    if bytes.len() < 26 || s.str(4)? != "8BPS" {
        return Err("it isn't a Photoshop file".into());
    }
    let version = s.u16()?;
    if version != 1 && version != 2 {
        return Err(format!(
            "it's a Photoshop file version the app doesn't know ({version})"
        ));
    }
    let big = version == 2;
    s.skip(6)?;
    let n_channels = s.u16()? as usize;
    let height = s.u32()?;
    let width = s.u32()?;
    let depth = s.u16()?;
    let mode = s.u16()?;
    if !matches!(mode, 0..=4 | 9) {
        return Err(format!("it's in {}: save it as RGB first", mode_name(mode)));
    }
    let depth_ok = if mode == 0 {
        depth == 1
    } else {
        matches!(depth, 8 | 16 | 32)
    };
    if !depth_ok {
        return Err(format!(
            "it's {} at {depth} bit: save it as 8-bit RGB first",
            mode_name(mode)
        ));
    }
    if width == 0 || height == 0 {
        return Err("it has no pixels".into());
    }
    if width > SIDE_MAX || height > SIDE_MAX {
        return Err(format!(
            "it's {width} × {height} px, and canvases go up to {SIDE_MAX} px a side (16K)"
        ));
    }
    let n = s.u32()? as usize;
    let table = s.bytes(n)?; // colour mode data: an indexed file's colour table
    let model = match mode {
        0 => Model::Bitmap,
        1 => Model::Grey,
        2 => {
            if table.len() < 768 {
                return Err("its colour table is missing".into());
            }
            Model::Indexed(
                (0..256)
                    .map(|i| [table[i], table[256 + i], table[512 + i]])
                    .collect(),
            )
        }
        4 => Model::Cmyk,
        9 => Model::Lab,
        _ => Model::Rgb,
    };
    // image resources: the colour profile (1039) says if its colours are light (linear)
    let n = s.u32()? as usize;
    let res_end = s.p + n;
    s.need(n)?;
    let mut profile_linear = false;
    let mut profile: Option<Vec<u8>> = None;
    // the global light's angle (1037), for effects that follow it
    let mut global_angle = 120.0;
    // the print resolution (1005): pixels an inch (16.16), whatever unit it shows
    let mut dpi: Option<f64> = None;
    while s.p + 12 <= res_end {
        if s.str(4)? != "8BIM" {
            break;
        }
        let id = s.u16()?;
        let nl = s.u8()? as usize;
        s.skip(nl + (nl + 1) % 2)?;
        let len = s.u32()? as usize;
        let data = s.bytes(len.min(res_end.saturating_sub(s.p)))?;
        if id == 1039 {
            profile_linear = is_linear(data);
            profile = Some(data.to_vec());
        } else if id == 1005 && data.len() >= 4 {
            let d = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as f64 / 65536.0;
            dpi = (d.is_finite() && d >= 1.0).then_some(d);
        } else if id == 1037 && data.len() >= 4 {
            global_angle = i32::from_be_bytes([data[0], data[1], data[2], data[3]]) as f64;
        }
        s.p = (s.p + len % 2).min(res_end);
    }
    s.p = res_end;
    // 32-bit files keep light; others only with a linear profile (Krita's 16-bit g10)
    let linear = matches!(model, Model::Grey | Model::Rgb) && (depth == 32 || profile_linear);
    let lm_len = s.len(big)?;
    let lm_end = s.p + lm_len;
    let mut records = Vec::new();
    if lm_len > 0 {
        let li_len = s.len(big)?;
        let li_end = s.p + li_len;
        if li_len > 0 {
            records = read_layers(&mut s, li_end, big, depth, linear)?;
        }
        s.p = li_end;
        // 16-bit files keep their layers further on, in their own block
        if s.p + 4 <= lm_end {
            let n = s.u32()? as usize;
            s.skip(n)?; // global layer mask
        }
        while records.is_empty() && s.p + 12 <= lm_end {
            let sig = s.str(4)?;
            if sig != "8BIM" && sig != "8B64" {
                break;
            }
            let key = s.str(4)?;
            let len = s.len(big && LONG_KEYS.contains(&key.as_str()))?;
            let at = s.p;
            if (key == "Lr16" || key == "Lr32" || key == "Layr") && len > 0 {
                records = read_layers(&mut s, at + len, big, depth, linear)?;
            }
            s.p = at + len;
            while !s.p.is_multiple_of(4) && s.p < lm_end && s.b.get(s.p) == Some(&0) {
                s.p += 1;
            }
        }
    }
    s.p = lm_end;

    let (w, h) = (width as usize, height as usize);
    let mut notes: Vec<String> = Vec::new();
    let mut note = |t: &str| {
        if !notes.iter().any(|n| n == t) {
            notes.push(t.into());
        }
    };
    match model {
        Model::Cmyk => note(
            "Its CMYK colours were turned into RGB simply (no ink profile): they may look a little brighter.",
        ),
        Model::Lab => note("Its Lab colours were turned into RGB."),
        _ => {}
    }
    let mut layers: Vec<ReadLayer> = Vec::new();
    let mut groups: Vec<ReadGroup> = Vec::new();
    // every folder met (their settings come when they close), and the open ones (indices),
    // outermost first
    let mut folders: Vec<Folder> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for r in &records {
        if r.section == 3 {
            // the end of a folder (layers are listed bottom-up: this opens it as we read);
            // inside another, it's that one's
            let parent = open.last().map_or(0, |&f| folders[f].group);
            groups.push(ReadGroup {
                name: "Group".into(),
                opacity: 1.0,
                visible: true,
                parent,
                blend: None,
            });
            let group = groups.len();
            folders.push(Folder {
                group,
                opacity: 1.0,
                visible: true,
            });
            open.push(folders.len() - 1);
            continue;
        }
        if r.section == 1 || r.section == 2 {
            let Some(f) = open.pop() else { continue };
            folders[f].opacity = r.opacity;
            folders[f].visible = r.visible;
            let g = folders[f].group;
            if g > 0 {
                // its blend: "pass" (through) is none; a mode of its own puts it together first
                let rev: String = r.blend.chars().rev().collect();
                let blend = if r.blend == "pass" || rev == "pass" {
                    None
                } else {
                    blend_of(&r.blend)
                        .or_else(|| blend_of(&rev))
                        .map(str::to_string)
                };
                let parent = groups[g - 1].parent;
                groups[g - 1] = ReadGroup {
                    name: if r.name.is_empty() {
                        "Group".into()
                    } else {
                        r.name.clone()
                    },
                    opacity: r.opacity,
                    visible: r.visible,
                    parent,
                    blend,
                };
            }
            continue;
        }
        // colour balance: an adjustment layer of the app's own (its mask, no pixels)
        if let Some((b, keep)) = r
            .balance
            .as_deref()
            .and_then(crate::psd::balance_from_block)
        {
            let rev: String = r.blend.chars().rev().collect();
            layers.push(ReadLayer {
                name: if r.name.is_empty() {
                    "Colour Balance".into()
                } else {
                    r.name.clone()
                },
                rgba: vec![0; w * h * 4],
                opacity: r.opacity,
                blend: blend_of(&r.blend)
                    .or_else(|| blend_of(&rev))
                    .unwrap_or("normal")
                    .into(),
                visible: r.visible,
                clip: r.clip,
                mask: mask_of(r, w, h),
                group: open.last().map_or(0, |&f| folders[f].group),
                style: None,
                adjust: Some(serde_json::json!({
                    "hue": 0.0, "saturation": 0.0, "brightness": 0.0, "contrast": 0.0,
                    "balance": {
                        "shadows": b[0], "midtones": b[1], "highlights": b[2],
                        "keepLight": keep,
                    },
                })),
                fill: None,
                text: None,
            });
            continue;
        }
        // a gradient fill layer: a fill layer of the app's own (drawn from its description)
        if let Some(fill) = r
            .gradient
            .as_deref()
            .and_then(crate::psd_gradient::read_gdfl)
        {
            let rev: String = r.blend.chars().rev().collect();
            layers.push(ReadLayer {
                name: if r.name.is_empty() {
                    "Gradient Fill".into()
                } else {
                    r.name.clone()
                },
                rgba: vec![0; w * h * 4],
                opacity: r.opacity,
                blend: blend_of(&r.blend)
                    .or_else(|| blend_of(&rev))
                    .unwrap_or("normal")
                    .into(),
                visible: r.visible,
                clip: r.clip,
                mask: mask_of(r, w, h),
                group: open.last().map_or(0, |&f| folders[f].group),
                style: None,
                adjust: None,
                fill: Some(fill),
                text: None,
            });
            continue;
        }
        if r.keys.iter().any(|k| ADJUSTMENTS.contains(&k.as_str())) {
            note(
                "Adjustment and fill layers other than Colour Balance and gradient fills were left out (their effect isn't in the pixels).",
            );
            continue;
        }
        let mut style = None;
        match &r.effects {
            Some(fx) => match crate::effects::from_lfx2(fx, global_angle) {
                Ok((s, fx_notes)) => {
                    style = s;
                    for n in fx_notes {
                        note(&n);
                    }
                }
                Err(_) => note("Some layer effects couldn't be read and were left out."),
            },
            None if r.keys.contains("lrFX") => {
                note("Layer effects from very old Photoshop versions were left out.")
            }
            None => {}
        }
        // a text layer: its words kept editable when they read
        let text = r.tysh.as_deref().and_then(crate::psd_text::read_tysh);
        if (r.keys.contains("TySh") && text.is_none())
            || r.keys.contains("SoLd")
            || r.keys.contains("PlLd")
        {
            note("Some text and smart objects came in as pictures.");
        }
        if r.keys.contains("vmsk") || r.keys.contains("vsms") {
            note("Vector masks were left out.");
        }
        // (some writers put the key backwards: "mron")
        let rev: String = r.blend.chars().rev().collect();
        let blend = blend_of(&r.blend).or_else(|| blend_of(&rev));
        if blend.is_none() {
            note("Blend modes the app doesn't have became Normal.");
        }
        layers.push(ReadLayer {
            name: if r.name.is_empty() {
                "Layer".into()
            } else {
                r.name.clone()
            },
            rgba: paint(r, w, h, &model),
            opacity: r.opacity,
            blend: blend.unwrap_or("normal").into(),
            visible: r.visible,
            clip: r.clip,
            mask: mask_of(r, w, h),
            // (the innermost folder it's in: the others are that one's parents)
            group: open.last().map_or(0, |&f| folders[f].group),
            style,
            adjust: None,
            fill: None,
            text,
        });
    }

    if records.is_empty() {
        // no layers: the flattened picture
        let comp = s.u16()?;
        let colours = model.colours().min(n_channels.max(1));
        let left = bytes.len() - s.p;
        let n = w * h;
        let all = if mode == 0 {
            // one bit a pixel: rows of bytes, read as 8-bit and opened up
            let bw = w.div_ceil(8);
            let packed = decode(&mut s, comp, bw, h, 1, 8, big, left, 0)?;
            (0..n)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    if packed[y * bw + x / 8] & (0x80 >> (x % 8)) != 0 {
                        0
                    } else {
                        255
                    }
                })
                .collect()
        } else {
            let light = if linear { colours } else { 0 };
            decode(
                &mut s,
                comp,
                w,
                h,
                n_channels.max(1),
                depth,
                big,
                left,
                light,
            )?
        };
        let mut px = vec![0u8; n * 4];
        for i in 0..n {
            let mut c = [0u8; 4];
            for (k, v) in c.iter_mut().enumerate().take(colours) {
                *v = all[k * n + i];
            }
            if colours == 1 {
                c = [c[0]; 4];
            }
            let rgb = model.rgb(c);
            px[i * 4..i * 4 + 3].copy_from_slice(&rgb);
            px[i * 4 + 3] = 255;
        }
        layers.push(ReadLayer {
            name: "Background".into(),
            rgba: px,
            opacity: 1.0,
            blend: "normal".into(),
            visible: true,
            clip: false,
            mask: None,
            group: 0,
            style: None,
            adjust: None,
            fill: None,
            text: None,
        });
    }
    let mut r = ReadPsd {
        width,
        height,
        layers,
        groups,
        notes,
        space: crate::Space::Srgb,
        dpi,
        animation: None,
    };
    // (a light-linear profile's colours were turned into sRGB's as they were read)
    if matches!(model, Model::Rgb) && !linear {
        crate::profile::apply(&mut r, profile.as_deref());
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_blend_mode_round_trips_through_its_photoshop_key() {
        // the brush engine's `Blend::ALL` names
        let names = [
            "normal",
            "multiply",
            "screen",
            "overlay",
            "darken",
            "lighten",
            "add",
            "color-burn",
            "linear-burn",
            "darker-color",
            "color-dodge",
            "lighter-color",
            "soft-light",
            "hard-light",
            "vivid-light",
            "linear-light",
            "pin-light",
            "hard-mix",
            "difference",
            "exclusion",
            "subtract",
            "divide",
            "hue",
            "saturation",
            "color",
            "luminosity",
        ];
        let mut keys = std::collections::HashSet::new();
        for n in names {
            let k = crate::psd::blend_key(n);
            assert!(n == "normal" || k != b"norm", "{n} has no key of its own");
            assert!(keys.insert(*k), "{n}'s key is used twice");
            assert_eq!(super::blend_of(std::str::from_utf8(k).unwrap()), Some(n));
        }
    }

    use super::*;

    #[test]
    fn a_written_file_reads_back_as_it_was() {
        use crate::psd::{PsdDoc, PsdItem, PsdLayer};
        let (w, h) = (70u32, 40u32);
        let n = (w * h) as usize;
        let mut a = vec![0u8; n * 4];
        let mut b = vec![0u8; n * 4];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                if x < 30 {
                    a[i..i + 4].copy_from_slice(&[200, 10, 20, 255]);
                }
                if y > 20 {
                    b[i..i + 4].copy_from_slice(&[5, 90, 250, 255]);
                }
            }
        }
        let mut mask = vec![255u8; n];
        mask[..n / 2].fill(0);
        let layer = |name: &str, opacity: f64, blend: &str, visible: bool, clip: bool| PsdLayer {
            name: name.into(),
            opacity,
            blend: blend.into(),
            visible,
            clip,
            info: Vec::new(),
        };
        let doc = PsdDoc {
            width: w,
            height: h,
            composite: vec![255; n * 4],
            items: vec![
                PsdItem::Layer(layer("Ink", 1.0, "normal", true, false)),
                PsdItem::Group {
                    name: "Colours".into(),
                    opacity: 0.8,
                    visible: true,
                    blend: None,
                    children: vec![PsdItem::Layer(layer(
                        "Colour ünïcode",
                        0.5,
                        "multiply",
                        false,
                        true,
                    ))],
                },
            ],
            pixels: vec![(a.clone(), None), (b.clone(), Some(mask.clone()))],
        };
        let r = read_psd(&doc.to_bytes()).expect("read");
        assert_eq!((r.width, r.height), (w, h));
        assert_eq!(r.layers.len(), 2);
        assert_eq!(r.layers[0].name, "Ink");
        assert_eq!(r.layers[0].rgba, a);
        assert_eq!(r.layers[0].group, 0);
        let c = &r.layers[1];
        assert_eq!(c.name, "Colour ünïcode");
        assert_eq!(c.blend, "multiply");
        assert!(!c.visible && c.clip);
        assert!((c.opacity - 0.5).abs() < 0.01);
        assert_eq!(c.rgba, b);
        assert_eq!(c.mask.as_deref(), Some(&mask[..]));
        assert_eq!(c.group, 1);
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].name, "Colours");
        assert!((r.groups[0].opacity - 0.8).abs() < 0.01);
        assert!(r.notes.is_empty(), "{:?}", r.notes);
    }

    #[test]
    fn the_current_apps_file_reads() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/psd/ts.psd");
        let r = read_psd(&std::fs::read(path).unwrap()).expect("read");
        assert!(r.width > 0 && r.height > 0);
        assert!(!r.layers.is_empty());
        for l in &r.layers {
            assert_eq!(l.rgba.len(), (r.width * r.height * 4) as usize);
        }
    }

    #[test]
    fn what_isnt_photoshop_says_why() {
        assert!(
            read_psd(b"hello")
                .unwrap_err()
                .contains("isn't a Photoshop file")
        );
        let mut b = b"8BPS".to_vec();
        b.extend([0, 1, 0, 0, 0, 0, 0, 0, 0, 3]);
        b.extend(10u32.to_be_bytes());
        b.extend(10u32.to_be_bytes());
        b.extend(8u16.to_be_bytes());
        b.extend(7u16.to_be_bytes());
        assert!(read_psd(&b).unwrap_err().contains("multichannel"));
    }

    fn fixture(name: &str) -> ReadPsd {
        let path = format!("{}/tests/psd/{name}", env!("CARGO_MANIFEST_DIR"));
        read_psd(&std::fs::read(path).unwrap()).expect(name)
    }

    fn px(r: &ReadPsd, layer: usize, x: usize, y: usize) -> [u8; 4] {
        let o = (y * r.width as usize + x) * 4;
        r.layers[layer].rgba[o..o + 4].try_into().unwrap()
    }

    /// S18-T39: a group inside a group, and a Multiply group, round-trip unchanged.
    #[test]
    fn nested_groups_and_a_groups_blend_round_trip() {
        use crate::psd::{PsdDoc, PsdItem, PsdLayer};
        let layer = |name: &str, opacity: f64, blend: &str, visible: bool, clip: bool| PsdLayer {
            name: name.into(),
            opacity,
            blend: blend.into(),
            visible,
            clip,
            info: Vec::new(),
        };
        let (w, h) = (8u32, 8u32);
        let n = (w * h) as usize;
        let red: Vec<u8> = [255, 0, 0, 255].repeat(n);
        let doc = PsdDoc {
            width: w,
            height: h,
            composite: vec![255; n * 4],
            items: vec![
                PsdItem::Layer(layer("Paper", 1.0, "normal", true, false)),
                PsdItem::Group {
                    name: "Shading".into(),
                    opacity: 0.8,
                    visible: true,
                    blend: Some("multiply".into()),
                    children: vec![
                        PsdItem::Layer(layer("Shadow", 1.0, "normal", true, false)),
                        PsdItem::Group {
                            name: "Inner".into(),
                            opacity: 1.0,
                            visible: false,
                            blend: None,
                            children: vec![PsdItem::Layer(layer(
                                "Glint", 0.5, "screen", true, false,
                            ))],
                        },
                    ],
                },
            ],
            pixels: vec![(red.clone(), None), (red.clone(), None), (red, None)],
        };
        let r = read_psd(&doc.to_bytes()).expect("read");
        assert_eq!(r.groups.len(), 2);
        let (outer, inner) = (&r.groups[0], &r.groups[1]);
        assert_eq!(
            (outer.name.as_str(), outer.parent, outer.blend.as_deref()),
            ("Shading", 0, Some("multiply"))
        );
        assert!((outer.opacity - 0.8).abs() < 0.01);
        assert_eq!(
            (
                inner.name.as_str(),
                inner.parent,
                inner.blend.as_deref(),
                inner.visible
            ),
            ("Inner", 1, None, false)
        );
        let groups: Vec<(&str, usize)> = r
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l.group))
            .collect();
        assert_eq!(groups, [("Paper", 0), ("Shadow", 1), ("Glint", 2)]);
        assert_eq!(r.layers[2].blend, "screen");
    }

    #[test]
    fn a_file_krita_wrote_reads_as_krita_shows_it() {
        // (tests/psd/krita-*.psd: saved by Krita 6.0.5, their colour profiles taken out)
        let r = fixture("krita-fixture.psd");
        let names: Vec<(&str, usize)> = r
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l.group))
            .collect();
        assert_eq!(
            names,
            [
                ("Background", 0),
                ("Red", 0),
                ("Blue", 2),
                ("Green", 1),
                ("Hidden", 0)
            ]
        );
        assert_eq!(r.groups[0].name, "Outer");
        // (S18-T39: the group inside Outer stays a group of its own, in Outer)
        assert_eq!(r.groups[1].parent, 1, "nested in Outer");
        assert_eq!(r.groups[0].parent, 0);
        let red = &r.layers[1];
        assert_eq!(
            (red.blend.as_str(), (red.opacity * 100.0).round()),
            ("multiply", 50.0)
        );
        assert_eq!(px(&r, 1, 8, 8), [255, 0, 0, 255]);
        assert!(!r.layers[4].visible);
        // Green's mask shows its top half only
        let mask = r.layers[3].mask.as_ref().unwrap();
        assert_eq!((mask[10 * 64 + 30], mask[29 * 64 + 30]), (255, 0));
        assert_eq!(px(&r, 0, 0, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn a_linear_profile_turns_light_into_srgb() {
        // Krita's float and 16-bit linear (g10) documents come out as 16-bit light: the
        // value 0.5 is shown as sRGB's 188, as Krita shows it
        assert_eq!(px(&fixture("krita-f32.psd"), 0, 8, 8), [255, 188, 0, 255]);
        assert_eq!(
            px(&fixture("krita-grey16.psd"), 0, 8, 8),
            [188, 188, 188, 255]
        );
        // an sRGB 16-bit file stays as it is
        assert_eq!(
            px(&fixture("krita-fixture16.psd"), 1, 8, 8),
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn cmyk_lab_and_indexed_files_turn_into_rgb() {
        // ImageMagick's CMYK: red on top, green below
        let r = fixture("im-cmyk.psd");
        assert_eq!(px(&r, 0, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&r, 0, 0, 7), [0, 255, 0, 255]);
        assert!(r.notes.iter().any(|n| n.contains("CMYK")));
        assert_eq!(
            px(&fixture("krita-cmyk.psd"), 0, 8, 8),
            [255, 255, 255, 255]
        );
        // indexed: the colours ImageMagick reads back
        let r = fixture("im-indexed.psd");
        assert_eq!(px(&r, 0, 0, 0), [237, 0, 18, 255]);
        assert_eq!(px(&r, 0, 7, 7), [164, 0, 91, 255]);
        for f in ["krita-lab.psd", "krita-lab16.psd"] {
            assert_eq!(px(&fixture(f), 0, 8, 8), [255, 255, 255, 255], "{f}");
        }
        // Photoshop's Lab for sRGB red (54, 81, 70), mid grey, black
        let red = lab_to_srgb((54.29f32 * 2.55).round() as u8, 128 + 81, 128 + 70);
        assert!(red[0] > 245 && red[1] < 25 && red[2] < 25, "{red:?}");
        let grey = lab_to_srgb(128, 128, 128);
        assert!(grey[0].abs_diff(119) <= 2 && grey[0] == grey[1], "{grey:?}");
        assert_eq!(lab_to_srgb(0, 128, 128), [0, 0, 0]);
    }

    /// A flat .psd (no layers): mode, depth, channels and their samples as stored.
    fn flat(
        mode: u16,
        depth: u16,
        (w, h): (u32, u32),
        channels: u16,
        comp: u16,
        data: &[u8],
    ) -> Vec<u8> {
        let mut b = b"8BPS".to_vec();
        b.extend([0, 1, 0, 0, 0, 0, 0, 0]);
        b.extend(channels.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend(w.to_be_bytes());
        b.extend(depth.to_be_bytes());
        b.extend(mode.to_be_bytes());
        b.extend([0u8; 12]); // colour data, resources, layers: none
        b.extend(comp.to_be_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn a_32_bit_file_is_light_as_floats() {
        // two pixels: (1, 0.214, 0) and (0, 0, 1), light
        let vals = [[1.0f32, 0.0], [0.214, 0.0], [0.0, 1.0]];
        let mut raw = Vec::new();
        for c in vals {
            for v in c {
                raw.extend(v.to_be_bytes());
            }
        }
        let r = read_psd(&flat(3, 32, (2, 1), 3, 0, &raw)).unwrap();
        let a = px(&r, 0, 0, 0);
        assert_eq!((a[0], a[2]), (255, 0));
        assert!(a[1].abs_diff(128) <= 1, "{a:?}");
        assert_eq!(px(&r, 0, 1, 0), [0, 0, 255, 255]);
        // the same, ZIP with prediction: each row's bytes split into first bytes, second
        // bytes…, then each byte the difference from the one before
        let mut z = Vec::new();
        for c in vals {
            let row: Vec<u8> = (0..4)
                .flat_map(|k| c.iter().map(move |v| v.to_be_bytes()[k]))
                .collect();
            let mut prev = 0u8;
            for b in row {
                z.push(b.wrapping_sub(prev));
                prev = b;
            }
        }
        let zipped = miniz_oxide::deflate::compress_to_vec_zlib(&z, 6);
        let r2 = read_psd(&flat(3, 32, (2, 1), 3, 3, &zipped)).unwrap();
        assert_eq!(r2.layers[0].rgba, r.layers[0].rgba);
    }

    #[test]
    fn a_black_and_white_file_opens() {
        // 10 × 2, one bit a pixel (1 is black): rows of 2 bytes
        let r = read_psd(&flat(
            0,
            1,
            (10, 2),
            1,
            0,
            &[0b1010_0000, 0b0100_0000, 0, 0],
        ))
        .unwrap();
        assert_eq!(px(&r, 0, 0, 0), [0, 0, 0, 255]);
        assert_eq!(px(&r, 0, 1, 0), [255, 255, 255, 255]);
        assert_eq!(px(&r, 0, 9, 0), [0, 0, 0, 255]);
        assert_eq!(px(&r, 0, 9, 1), [255, 255, 255, 255]);
    }
}
