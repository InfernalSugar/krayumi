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
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadGroup {
    pub name: String,
    pub opacity: f32,
    pub visible: bool,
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
}

/// The largest side a file may have here (a canvas's).
pub const SIDE_MAX: u32 = 8192;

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

/// Some channels' pixels: `planes` channels of cols × rows samples, compressed as `comp`,
/// from `src` (its next `len` bytes). 8-bit, back.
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
) -> R<Vec<u8>> {
    let bps = depth as usize / 8;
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
    if bps == 2 {
        return Ok((0..cols * rows * planes).map(|i| raw[i * 2]).collect());
    }
    Ok(raw)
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
    })
}

/// The layer info block: its records, then every layer's channels.
fn read_layers(s: &mut In, end: usize, big: bool, depth: u16) -> R<Vec<Record>> {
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
fn paint(r: &Record, w: usize, h: usize, grey: bool) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let ch = |id: i16| {
        r.channels
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.data.as_deref())
    };
    let (cr, cg, cb) = if grey {
        (ch(0), ch(0), ch(0))
    } else {
        (ch(0), ch(1), ch(2))
    };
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
            out[o] = get(cr, 0);
            out[o + 1] = get(cg, 0);
            out[o + 2] = get(cb, 0);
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
    if mode != 1 && mode != 3 {
        return Err(format!("it's in {}: save it as RGB first", mode_name(mode)));
    }
    if depth != 8 && depth != 16 {
        return Err(if depth == 32 {
            "it's 32 bits per channel: save it as 8 or 16 bits first".into()
        } else {
            format!("it's {depth} bit: save it as 8-bit RGB first")
        });
    }
    if width == 0 || height == 0 {
        return Err("it has no pixels".into());
    }
    if width > SIDE_MAX || height > SIDE_MAX {
        return Err(format!(
            "it's {width} × {height} px, and canvases go up to {SIDE_MAX} px a side (8K)"
        ));
    }
    let grey = mode == 1;
    let n = s.u32()? as usize;
    s.skip(n)?; // colour mode data
    let n = s.u32()? as usize;
    s.skip(n)?; // image resources
    let lm_len = s.len(big)?;
    let lm_end = s.p + lm_len;
    let mut records = Vec::new();
    if lm_len > 0 {
        let li_len = s.len(big)?;
        let li_end = s.p + li_len;
        if li_len > 0 {
            records = read_layers(&mut s, li_end, big, depth)?;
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
            if (key == "Lr16" || key == "Layr") && len > 0 {
                records = read_layers(&mut s, at + len, big, depth)?;
            } else if key == "Lr32" {
                return Err("it's 32 bits per channel: save it as 8 or 16 bits first".into());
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
    let mut layers: Vec<ReadLayer> = Vec::new();
    let mut groups: Vec<ReadGroup> = Vec::new();
    // every folder met (their settings come when they close), and the open ones (indices),
    // outermost first
    let mut folders: Vec<Folder> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    // layers inside folders within a group: those folders' settings go onto them
    let mut inner: Vec<(usize, Vec<usize>)> = Vec::new();
    for r in &records {
        if r.section == 3 {
            // the end of a folder (layers are listed bottom-up: this opens it as we read)
            let group = if open.is_empty() {
                groups.push(ReadGroup {
                    name: "Group".into(),
                    opacity: 1.0,
                    visible: true,
                });
                groups.len()
            } else {
                note("Groups inside groups became part of the group around them.");
                0
            };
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
                groups[g - 1] = ReadGroup {
                    name: if r.name.is_empty() {
                        "Group".into()
                    } else {
                        r.name.clone()
                    },
                    opacity: r.opacity,
                    visible: r.visible,
                };
            }
            continue;
        }
        if r.keys.iter().any(|k| ADJUSTMENTS.contains(&k.as_str())) {
            note("Adjustment and fill layers were left out (their effect isn't in the pixels).");
            continue;
        }
        if r.keys.contains("lfx2") || r.keys.contains("lrFX") || r.keys.contains("lmfx") {
            note("Layer effects (shadows, strokes, glows…) were left out.");
        }
        if r.keys.contains("TySh") || r.keys.contains("SoLd") || r.keys.contains("PlLd") {
            note("Text and smart objects came in as pictures.");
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
            rgba: paint(r, w, h, grey),
            opacity: r.opacity,
            blend: blend.unwrap_or("normal").into(),
            visible: r.visible,
            clip: r.clip,
            mask: mask_of(r, w, h),
            group: open.first().map_or(0, |&f| folders[f].group),
        });
        if open.len() > 1 {
            inner.push((layers.len() - 1, open[1..].to_vec()));
        }
    }
    for (i, fs) in inner {
        for f in fs {
            layers[i].opacity *= folders[f].opacity;
            layers[i].visible &= folders[f].visible;
        }
    }

    if records.is_empty() {
        // no layers: the flattened picture
        let comp = s.u16()?;
        let planes = n_channels.clamp(1, if grey { 1 } else { 3 });
        let left = bytes.len() - s.p;
        let all = decode(&mut s, comp, w, h, n_channels.max(1), depth, big, left)?;
        let n = w * h;
        let mut px = vec![0u8; n * 4];
        for i in 0..n {
            let (r, g, b) = if planes == 1 {
                (all[i], all[i], all[i])
            } else {
                (all[i], all[n + i], all[2 * n + i])
            };
            px[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, 255]);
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
        });
    }
    Ok(ReadPsd {
        width,
        height,
        layers,
        groups,
        notes,
    })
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
                    children: vec![layer("Colour ünïcode", 0.5, "multiply", false, true)],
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
        b.extend(4u16.to_be_bytes());
        assert!(read_psd(&b).unwrap_err().contains("CMYK"));
    }
}
