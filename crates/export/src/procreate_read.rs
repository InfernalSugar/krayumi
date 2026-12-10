//! Reading Procreate files (.procreate) into layers a canvas can take, as
//! [`super::psd_read`] does for Photoshop's. A .procreate is a zip: `Document.archive`
//! (an Apple keyed archive, a binary plist, listing the document and its layers) and each
//! layer's pixels in a folder named after its UUID, as tiles `column~row.lz4` (Apple's
//! LZ4 container of premultiplied RGBA). Written from the file layout as open-source
//! readers describe it and from files Procreate saved, not from Procreate's code.

use std::io::{Cursor, Read};

use plist::Value;

use super::psd_read::{ReadGroup, ReadLayer, ReadPsd, SIDE_MAX};

type R<T> = Result<T, String>;

/// LZ4's block format (one block, no frame), into `out` (which may already hold earlier
/// blocks: matches may reach back into them).
fn lz4_block(input: &[u8], out: &mut Vec<u8>, limit: usize) -> R<()> {
    let mut i = 0;
    let more = |i: &mut usize, n: &mut usize| -> R<()> {
        // a length of 15 goes on in further bytes, each added, while they're 255
        loop {
            let b = *input.get(*i).ok_or("a tile ends early")?;
            *i += 1;
            *n += b as usize;
            if b != 255 {
                return Ok(());
            }
        }
    };
    while i < input.len() {
        let token = input[i];
        i += 1;
        let mut lit = (token >> 4) as usize;
        if lit == 15 {
            more(&mut i, &mut lit)?;
        }
        let end = i
            .checked_add(lit)
            .filter(|&e| e <= input.len())
            .ok_or("a tile ends early")?;
        out.extend_from_slice(&input[i..end]);
        i = end;
        if out.len() > limit {
            return Err("a tile is bigger than it should be".into());
        }
        if i == input.len() {
            // (the last sequence has literals only)
            break;
        }
        let off = u16::from_le_bytes([
            *input.get(i).ok_or("a tile ends early")?,
            *input.get(i + 1).ok_or("a tile ends early")?,
        ]) as usize;
        i += 2;
        let mut len = (token & 15) as usize;
        if len == 15 {
            more(&mut i, &mut len)?;
        }
        len += 4;
        if off == 0 || off > out.len() {
            return Err("a tile points before its start".into());
        }
        if out.len() + len > limit {
            return Err("a tile is bigger than it should be".into());
        }
        let start = out.len() - off;
        for k in 0..len {
            let b = out[start + k];
            out.push(b);
        }
    }
    Ok(())
}

/// Apple's LZ4 container: blocks `bv41` (LZ4), `bv4-` (stored), up to `bv4$` (the end).
/// [`apple_lz4`] for the writer's checks.
#[cfg(test)]
pub(crate) fn apple_lz4_for_tests(input: &[u8], limit: usize) -> R<Vec<u8>> {
    apple_lz4(input, limit)
}

fn apple_lz4(input: &[u8], limit: usize) -> R<Vec<u8>> {
    let mut out = Vec::with_capacity(limit);
    let mut i = 0;
    let u32_at = |i: usize| -> R<usize> {
        let b = input.get(i..i + 4).ok_or("a tile ends early")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    loop {
        let magic = input.get(i..i + 4).ok_or("a tile ends early")?;
        match magic {
            b"bv4$" => return Ok(out),
            b"bv41" => {
                let raw = u32_at(i + 4)?;
                let packed = u32_at(i + 8)?;
                let body = input
                    .get(i + 12..(i + 12).saturating_add(packed))
                    .ok_or("a tile ends early")?;
                let before = out.len();
                lz4_block(body, &mut out, limit)?;
                if out.len() - before != raw {
                    return Err("a tile's block isn't the size it says".into());
                }
                i += 12 + packed;
            }
            b"bv4-" => {
                let n = u32_at(i + 4)?;
                let body = input
                    .get(i + 8..(i + 8).saturating_add(n))
                    .ok_or("a tile ends early")?;
                if out.len() + n > limit {
                    return Err("a tile is bigger than it should be".into());
                }
                out.extend_from_slice(body);
                i += 8 + n;
            }
            _ => return Err("a tile in a compression this can't read".into()),
        }
    }
}

/// LZO1X, as older Procreate files keep their tiles (`.chunk`), from the format's
/// published description (the Linux kernel's `lzo.rst`).
fn lzo1x(input: &[u8], limit: usize) -> R<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(limit);
    let mut i = 0usize;
    let byte = |i: &mut usize| -> R<usize> {
        let b = *input.get(*i).ok_or("a tile ends early")? as usize;
        *i += 1;
        Ok(b)
    };
    // a length of 0 in its bits goes on in further bytes: each zero byte adds 255
    let long = |i: &mut usize, base: usize| -> R<usize> {
        let mut n = base;
        loop {
            let b = byte(i)?;
            if b == 0 {
                n += 255;
                if n > limit {
                    return Err("a tile is bigger than it should be".to_string());
                }
            } else {
                return Ok(n + b);
            }
        }
    };
    let lit = |out: &mut Vec<u8>, i: &mut usize, n: usize| -> R<()> {
        let s = input.get(*i..*i + n).ok_or("a tile ends early")?;
        if out.len() + n > limit {
            return Err("a tile is bigger than it should be".into());
        }
        out.extend_from_slice(s);
        *i += n;
        Ok(())
    };
    let copy = |out: &mut Vec<u8>, dist: usize, n: usize| -> R<()> {
        if dist == 0 || dist > out.len() {
            return Err("a tile points before its start".into());
        }
        if out.len() + n > limit {
            return Err("a tile is bigger than it should be".into());
        }
        let start = out.len() - dist;
        for k in 0..n {
            let b = out[start + k];
            out.push(b);
        }
        Ok(())
    };
    // literals the last instruction copied: 0, 1–3, or 4 (four or more)
    let mut state = 0usize;
    let first = *input.first().ok_or("an empty tile")? as usize;
    if first > 17 {
        i = 1;
        let n = first - 17;
        lit(&mut out, &mut i, n)?;
        state = n.min(4);
    } else if first == 17 {
        return Err("a tile in an LZO version this can't read".into());
    }
    loop {
        let t = byte(&mut i)?;
        let (dist, len, s) = if t < 16 {
            if state == 0 {
                // a run of 4 or more literals
                let n = 3 + if t == 0 { long(&mut i, 15)? } else { t };
                lit(&mut out, &mut i, n)?;
                state = 4;
                continue;
            }
            let h = byte(&mut i)?;
            if state < 4 {
                ((h << 2) + (t >> 2 & 3) + 1, 2, t & 3)
            } else {
                ((h << 2) + (t >> 2 & 3) + 2049, 3, t & 3)
            }
        } else if t < 32 {
            let n = 2 + if t & 7 == 0 { long(&mut i, 7)? } else { t & 7 };
            let v = byte(&mut i)? | byte(&mut i)? << 8;
            let dist = 16384 + ((t & 8) << 11) + (v >> 2);
            if dist == 16384 {
                // the end
                return Ok(out);
            }
            (dist, n, v & 3)
        } else if t < 64 {
            let n = 2 + if t & 31 == 0 {
                long(&mut i, 31)?
            } else {
                t & 31
            };
            let v = byte(&mut i)? | byte(&mut i)? << 8;
            ((v >> 2) + 1, n, v & 3)
        } else {
            let h = byte(&mut i)?;
            let len = if t < 128 {
                3 + (t >> 5 & 1)
            } else {
                5 + (t >> 5 & 3)
            };
            ((h << 3) + (t >> 2 & 7) + 1, len, t & 3)
        };
        copy(&mut out, dist, len)?;
        lit(&mut out, &mut i, s)?;
        state = s;
    }
}

/// An Apple keyed archive (NSKeyedArchiver): its objects, and the way into them.
struct Archive {
    objects: Vec<Value>,
}

impl Archive {
    /// A value with a reference (UID) followed to the object it names.
    fn deref<'a>(&'a self, v: &'a Value) -> &'a Value {
        match v {
            Value::Uid(u) => self
                .objects
                .get(u.get() as usize)
                .unwrap_or(&Value::Boolean(false)),
            v => v,
        }
    }
    /// An object's field, followed.
    fn get<'a>(&'a self, obj: &'a Value, key: &str) -> Option<&'a Value> {
        let v = self.deref(obj).as_dictionary()?.get(key)?;
        let v = self.deref(v);
        // ("$null" is the archive's nothing)
        (v.as_string() != Some("$null")).then_some(v)
    }
    fn string(&self, obj: &Value, key: &str) -> Option<String> {
        let v = self.get(obj, key)?;
        v.as_string()
            .map(str::to_string)
            .or_else(|| self.get(v, "NS.string")?.as_string().map(str::to_string))
    }
    fn num(&self, obj: &Value, key: &str) -> Option<f64> {
        match self.get(obj, key)? {
            Value::Real(f) => Some(*f),
            Value::Integer(i) => i.as_signed().map(|v| v as f64),
            Value::Boolean(b) => Some(*b as u8 as f64),
            _ => None,
        }
    }
    fn flag(&self, obj: &Value, key: &str) -> bool {
        matches!(self.get(obj, key), Some(Value::Boolean(true)))
            || self.num(obj, key).is_some_and(|v| v != 0.0)
    }
    fn data<'a>(&'a self, obj: &'a Value, key: &str) -> Option<&'a [u8]> {
        self.get(obj, key)?.as_data()
    }
    /// An array field's items (each followed).
    fn list<'a>(&'a self, obj: &'a Value, key: &str) -> Vec<&'a Value> {
        self.get(obj, key)
            .and_then(|a| self.deref(a).as_dictionary()?.get("NS.objects"))
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|v| self.deref(v)).collect())
            .unwrap_or_default()
    }
    /// An object's class name (`SilicaLayer`, `SilicaGroup`…).
    fn class(&self, obj: &Value) -> String {
        self.deref(obj)
            .as_dictionary()
            .and_then(|d| d.get("$class"))
            .map(|c| self.deref(c))
            .and_then(|c| c.as_dictionary()?.get("$classname")?.as_string())
            .unwrap_or_default()
            .to_string()
    }
}

/// A text layer's text (its `text` object), kept editable: the words with their attributed
/// string's first run's look (font, size, colour, alignment), its box where it shows on a
/// canvas `h` high. None when its box is turned or scaled (it stays its pixels).
///
/// After ProCraft's `layer_text` (github.com/bearcraft-studios/procraft,
/// `crates/engine/src/native.rs`; MIT OR Apache-2.0, © the ProCraft authors).
fn layer_text(a: &Archive, layer: &Value, h: u32) -> Option<crate::psd_text::ReadText> {
    let t = a.get(layer, "text")?;
    let s = a.get(t, "attributedString")?;
    let words = a.string(s, "NSString")?;
    if words.trim().is_empty() {
        return None;
    }
    // its attributes: a dictionary of keys and values (or a list of them: the first)
    let mut attrs = a.get(s, "NSAttributes")?;
    if a.get(attrs, "NS.keys").is_none() {
        attrs = *a.list(s, "NSAttributes").first()?;
    }
    let keys: Vec<String> = a
        .get(attrs, "NS.keys")
        .and_then(Value::as_array)
        .map(|k| {
            k.iter()
                .filter_map(|v| a.deref(v).as_string().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let vals: Vec<&Value> = a
        .get(attrs, "NS.objects")
        .and_then(Value::as_array)
        .map(|v| v.iter().map(|x| a.deref(x)).collect())
        .unwrap_or_default();
    let attr = |k: &str| {
        keys.iter()
            .position(|x| x == k)
            .and_then(|i| vals.get(i).copied())
    };
    let num = |v: &Value| match v {
        Value::Real(f) => Some(*f),
        Value::Integer(i) => i.as_signed().map(|v| v as f64),
        _ => None,
    };
    // the box: [a, b, c, d, tx, ty] from its top left, y up, on the canvas as kept
    let m: Vec<f64> = a
        .string(t, "transform")?
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|v| v.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .ok()?;
    let [ma, mb, mc, md, tx, ty] = <[f64; 6]>::try_from(m).ok()?;
    if (ma - 1.0).abs() > 1e-3 || (md - 1.0).abs() > 1e-3 || mb.abs() > 1e-3 || mc.abs() > 1e-3 {
        return None;
    }
    let postscript = attr("_CFN").and_then(|v| v.as_string()).unwrap_or("");
    let (fam, style) = postscript.rsplit_once('-').unwrap_or((postscript, ""));
    let fam = fam
        .strip_suffix("MT")
        .filter(|n| !n.is_empty())
        .unwrap_or(fam);
    let fam = fam
        .strip_suffix("PS")
        .filter(|n| !n.is_empty())
        .unwrap_or(fam);
    let mut font = String::new();
    let mut before: Option<char> = None;
    for ch in fam.chars() {
        if ch.is_uppercase() && before.is_some_and(char::is_lowercase) {
            font.push(' ');
        }
        font.push(ch);
        before = Some(ch);
    }
    let style = style.to_ascii_lowercase();
    let colour = attr("NSColor");
    let channel = |k: &str| colour.and_then(|c| a.num(c, k)).unwrap_or(0.0) as f32;
    let align = match attr("NSParagraphStyle").and_then(|p| a.num(p, "NSAlignment")) {
        Some(v) if v as i64 == 1 => "right",
        Some(v) if v as i64 == 2 => "center",
        Some(v) if v as i64 == 3 => "justify",
        _ => "left",
    };
    let size = attr("_CFZ").and_then(num).unwrap_or(64.0) as f32;
    Some(crate::psd_text::ReadText {
        text: words.replace('\r', "\n"),
        runs: vec![crate::psd_text::ReadRun {
            from: 0,
            size,
            color: [channel("UIRed"), channel("UIGreen"), channel("UIBlue")],
            font,
            bold: style.contains("bold") || style.contains("black") || style.contains("heavy"),
            italic: style.contains("italic") || style.contains("oblique"),
            underline: false,
        }],
        align: align.into(),
        line_height: 1.2,
        letter_spacing: 0.0,
        x: tx as f32,
        y: (h as f64 - ty) as f32,
        width: a.num(t, "width").unwrap_or(0.0) as f32,
    })
}

/// "{512, 768}" → (512, 768)
fn size_of(s: &str) -> Option<(u32, u32)> {
    let s = s.trim().trim_start_matches('{').trim_end_matches('}');
    let (a, b) = s.split_once(',')?;
    Some((
        a.trim().parse::<f64>().ok()? as u32,
        b.trim().parse::<f64>().ok()? as u32,
    ))
}

/// Procreate's blend numbers → the canvas's names.
fn blend_of(n: i64) -> Option<&'static str> {
    Some(match n {
        0 => "normal",
        1 => "multiply",
        2 => "screen",
        3 => "add",
        4 => "lighten",
        5 => "exclusion",
        6 => "difference",
        7 => "subtract",
        8 => "linear-burn",
        9 => "color-dodge",
        10 => "color-burn",
        11 => "overlay",
        12 => "hard-light",
        13 => "color",
        14 => "luminosity",
        15 => "hue",
        16 => "saturation",
        17 => "soft-light",
        19 => "darken",
        20 => "hard-mix",
        21 => "vivid-light",
        22 => "linear-light",
        23 => "pin-light",
        24 => "lighter-color",
        25 => "darker-color",
        26 => "divide",
        // (Darken's number since Procreate 5; 19 was it before)
        34 => "darken",
        _ => return None,
    })
}

/// A layer's pixels as stored (the document's stored size, before its orientation), straight
/// RGBA; `blank` where it has no tile. None: it has no tiles at all.
fn layer_pixels<F: FnMut(&str) -> Option<Vec<u8>>>(
    read: &mut F,
    names: &[String],
    uuid: &str,
    (w, h): (u32, u32),
    tile: u32,
    blank: [u8; 4],
) -> R<Option<Vec<u8>>> {
    let prefix = format!("{uuid}/");
    let tiles: Vec<&String> = names.iter().filter(|n| n.starts_with(&prefix)).collect();
    if tiles.is_empty() {
        return Ok(None);
    }
    let (w, h, ts) = (w as usize, h as usize, tile as usize);
    let rows = h.div_ceil(ts);
    // (where no tile is kept: clear for a layer, white, so shown, for a mask)
    let mut out = if blank == [0; 4] {
        vec![0u8; w * h * 4]
    } else {
        blank.repeat(w * h)
    };
    for name in tiles {
        let file = &name[prefix.len()..];
        let (stem, lz4) = match (file.strip_suffix(".lz4"), file.strip_suffix(".chunk")) {
            (Some(s), _) => (s, true),
            (_, Some(s)) => (s, false),
            _ => continue,
        };
        let Some((c, r)) = stem.split_once('~') else {
            continue;
        };
        let (Ok(col), Ok(row)) = (c.parse::<usize>(), r.parse::<usize>()) else {
            continue;
        };
        if col * ts >= w || row >= rows {
            continue;
        }
        let raw = read(name).ok_or("a tile couldn't be read")?;
        let px = if lz4 {
            apple_lz4(&raw, ts * ts * 4)?
        } else {
            lzo1x(&raw, ts * ts * 4)?
        };
        // edge tiles hold only the part inside the canvas
        let tw = ts.min(w - col * ts);
        let th = ts.min(h - row * ts);
        // colour tiles: premultiplied RGBA; a mask's: one grey byte a pixel
        let (stride, bpp) = [(tw, 4), (ts, 4), (tw, 1), (ts, 1)]
            .into_iter()
            .find(|&(st, b)| px.len() == st * (if st == tw { th } else { ts }) * b)
            .ok_or("a tile of the wrong size")?;
        for y in 0..th {
            for x in 0..tw {
                let s = (y * stride + x) * bpp;
                let (cx, cy) = (col * ts + x, row * ts + y);
                let o = (cy * w + cx) * 4;
                if bpp == 1 {
                    let g = px[s];
                    out[o..o + 4].copy_from_slice(&[g, g, g, 255]);
                    continue;
                }
                // premultiplied → straight
                let a = px[s + 3];
                let un = |v: u8| {
                    if a == 0 {
                        0
                    } else {
                        ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8
                    }
                };
                out[o..o + 4].copy_from_slice(&[un(px[s]), un(px[s + 1]), un(px[s + 2]), a]);
            }
        }
    }
    Ok(Some(out))
}

/// Pixels (`n` bytes each) of a stored w × h picture as shown: Procreate keeps the canvas
/// bottom row first, as the iPad held it (`orientation`: 1 upright, 2 upside down, 3 and 4
/// turned a quarter), and flipped as the person flipped it.
fn orient(
    px: &[u8],
    (w, h): (usize, usize),
    n: usize,
    orientation: i64,
    flip: (bool, bool),
) -> (Vec<u8>, usize, usize) {
    let (ow, oh) = if matches!(orientation, 3 | 4) {
        (h, w)
    } else {
        (w, h)
    };
    let mut out = vec![0u8; px.len()];
    for y in 0..oh {
        for x in 0..ow {
            // where (x, y) of the shown picture is in the stored one
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, h - 1 - y),
                3 => (w - 1 - y, x),
                4 => (y, h - 1 - x),
                _ => (x, y),
            };
            // (rows are kept bottom first, as Apple's graphics count them)
            let sy = h - 1 - sy;
            let sx = if flip.0 { w - 1 - sx } else { sx };
            let sy = if flip.1 { h - 1 - sy } else { sy };
            let s = (sy * w + sx) * n;
            let o = (y * ow + x) * n;
            out[o..o + n].copy_from_slice(&px[s..s + n]);
        }
    }
    (out, ow, oh)
}

/// A Procreate document's layers.
pub fn read_procreate(bytes: &[u8]) -> R<ReadPsd> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "not a Procreate file")?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect();
    let limit = (SIDE_MAX as u64 * SIDE_MAX as u64 * 4) + (1 << 20);
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let f = zip.by_name(name).ok()?;
        let mut v = Vec::new();
        f.take(limit).read_to_end(&mut v).ok()?;
        Some(v)
    };
    let archive = read("Document.archive").ok_or("not a Procreate file (no Document.archive)")?;
    let plist =
        Value::from_reader(Cursor::new(archive)).map_err(|_| "its layer list is damaged")?;
    let objects = plist
        .as_dictionary()
        .and_then(|d| d.get("$objects"))
        .and_then(Value::as_array)
        .ok_or("its layer list isn't one this can read")?
        .clone();
    let top = plist
        .as_dictionary()
        .and_then(|d| d.get("$top"))
        .and_then(|t| t.as_dictionary()?.get("root"))
        .cloned()
        .ok_or("its layer list has no document")?;
    let a = Archive { objects };
    let doc = a.deref(&top).clone();
    let (sw, sh) = a
        .string(&doc, "size")
        .and_then(|s| size_of(&s))
        .ok_or("its canvas size is missing")?;
    if sw == 0 || sh == 0 || sw > SIDE_MAX || sh > SIDE_MAX {
        return Err(format!(
            "a {sw} × {sh} canvas is past what a canvas holds here"
        ));
    }
    let tile = a.num(&doc, "tileSize").unwrap_or(256.0) as u32;
    if !(16..=4096).contains(&tile) {
        return Err("its tiles are a size this can't read".into());
    }
    let orientation = a.num(&doc, "orientation").unwrap_or(1.0) as i64;
    let flip = (
        a.flag(&doc, "flippedHorizontally"),
        a.flag(&doc, "flippedVertically"),
    );
    let mut notes: Vec<String> = Vec::new();
    let mut note = |t: String| {
        if !notes.contains(&t) {
            notes.push(t);
        }
    };

    let mut layers: Vec<ReadLayer> = Vec::new();
    let mut groups: Vec<ReadGroup> = Vec::new();
    // (shown turned a quarter: its sides swap)
    let (w, h) = if matches!(orientation, 3 | 4) {
        (sh, sw)
    } else {
        (sw, sh)
    };
    // one layer (its pixels shown as the iPad showed them)
    let mut one = |l: &Value,
                   group: usize,
                   group_vis: (f32, bool),
                   layers: &mut Vec<ReadLayer>,
                   note: &mut dyn FnMut(String)|
     -> R<()> {
        let name = a.string(l, "name").unwrap_or_else(|| "Layer".into());
        let Some(uuid) = a.string(l, "UUID") else {
            return Ok(());
        };
        let stored = match layer_pixels(&mut read, &names, &uuid, (sw, sh), tile, [0; 4]) {
            Ok(Some(p)) => p,
            Ok(None) => vec![0u8; (sw * sh * 4) as usize],
            Err(e) => {
                note(format!("“{name}” couldn't be read ({e}): left out"));
                return Ok(());
            }
        };
        let (rgba, _, _) = orient(&stored, (sw as usize, sh as usize), 4, orientation, flip);
        // a mask: a layer of its own, grey (white shows)
        let mask = match a.get(l, "mask") {
            Some(m) => match a
                .string(m, "UUID")
                .map(|u| layer_pixels(&mut read, &names, &u, (sw, sh), tile, [255; 4]))
            {
                Some(Ok(Some(p))) => {
                    let grey: Vec<u8> = p
                        .chunks(4)
                        .map(|c| ((c[0] as u32 * c[3] as u32 + 127) / 255) as u8)
                        .collect();
                    Some(orient(&grey, (sw as usize, sh as usize), 1, orientation, flip).0)
                }
                // (an untouched mask shows everything)
                Some(Ok(None)) => None,
                Some(Err(e)) => {
                    note(format!(
                        "“{name}”: its mask couldn't be read ({e}): left out"
                    ));
                    None
                }
                None => None,
            },
            None => None,
        };
        // (newer keys came with newer modes, the older ones still written: the newest set)
        let n = ["extendedBlend2", "extendedBlend", "blend"]
            .iter()
            .filter_map(|k| a.num(l, k))
            .find(|&v| v != 0.0)
            .unwrap_or(0.0) as i64;
        let blend = blend_of(n).unwrap_or_else(|| {
            note(format!(
                "“{name}”: a blend mode the app doesn't have is shown as Normal"
            ));
            "normal"
        });
        // a text layer: kept editable when upright (else its pixels)
        let text = if orientation == 1 && !flip.0 && !flip.1 {
            a.get(l, "text").and_then(|_| layer_text(&a, l, sh))
        } else {
            None
        };
        if a.get(l, "text").is_some() && text.is_none() {
            note("Some text layers came in as pictures".into());
        }
        layers.push(ReadLayer {
            name,
            rgba,
            opacity: a.num(l, "opacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32 * group_vis.0,
            blend: blend.into(),
            visible: !a.flag(l, "hidden") && group_vis.1,
            clip: a.flag(l, "clipped"),
            mask,
            group,
            style: None,
            adjust: None,
            fill: None,
            text,
        });
        Ok(())
    };

    // Procreate lists layers top first; groups hold theirs in `children`
    let mut top_items = a.list(&doc, "unwrappedLayers");
    if top_items.is_empty() {
        top_items = a.list(&doc, "layers");
    }
    let hidden = |g: &Value| a.flag(g, "isHidden") || a.flag(g, "hidden");
    // (Animation Assist: each top item a frame; the layers each made, and its hold)
    let mut item_layers: Vec<(std::ops::Range<usize>, u32)> = Vec::new();
    for item in top_items.iter().rev() {
        let from = layers.len();
        let held = a
            .num(item, "animationHeldLength")
            .unwrap_or(0.0)
            .clamp(0.0, 10_000.0) as u32;
        if a.class(item) == "SilicaGroup" {
            let name = a.string(item, "name").unwrap_or_else(|| "Group".into());
            groups.push(ReadGroup {
                name,
                opacity: a.num(item, "opacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
                visible: !hidden(item),
                parent: 0,
                blend: None,
            });
            let g = groups.len();
            for child in a.list(item, "children").iter().rev() {
                if a.class(child) == "SilicaGroup" {
                    // a group inside it: its own, in this one
                    groups.push(ReadGroup {
                        name: a.string(child, "name").unwrap_or_else(|| "Group".into()),
                        opacity: a.num(child, "opacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
                        visible: !hidden(child),
                        parent: g,
                        blend: None,
                    });
                    let gi = groups.len();
                    for inner in a.list(child, "children").iter().rev() {
                        one(inner, gi, (1.0, true), &mut layers, &mut note)?;
                    }
                } else {
                    one(child, g, (1.0, true), &mut layers, &mut note)?;
                }
            }
        } else {
            one(item, 0, (1.0, true), &mut layers, &mut note)?;
        }
        item_layers.push((from..layers.len(), held + 1));
    }
    // the background colour, as the bottom layer (the frames' layers then one up)
    let mut background_in = false;
    if let Some(c) = a.data(&doc, "backgroundColor").filter(|d| d.len() >= 16) {
        background_in = true;
        let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
        let px = [f(0), f(4), f(8), 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        layers.insert(
            0,
            ReadLayer {
                name: "Background".into(),
                rgba: px.repeat((w * h) as usize),
                opacity: 1.0,
                blend: "normal".into(),
                visible: !a.flag(&doc, "backgroundHidden"),
                clip: false,
                mask: None,
                group: 0,
                style: None,
                adjust: None,
                fill: None,
                text: None,
            },
        );
    }
    // an animation (Animation Assist): its frames, each the layers its item made (shifted
    // past the background layer when there is one)
    let anim = a.get(&doc, "animation").map(|an| a.deref(an).clone());
    let animated = anim.as_ref().is_some_and(|an| {
        a.num(an, "animationMode").unwrap_or(0.0) as i64 == 1 || a.flag(an, "enabled")
    });
    let shift = usize::from(background_in);
    let animation = animated.then(|| crate::psd_read::ReadAnimation {
        fps: anim
            .as_ref()
            .and_then(|an| a.num(an, "frameRate"))
            .map_or(15, |f| (f as u32).clamp(1, 120)),
        frames: item_layers
            .iter()
            .filter(|(r, _)| !r.is_empty())
            .map(|(r, held)| ((r.start + shift..r.end + shift).collect(), *held))
            .collect(),
    });
    if layers.is_empty() {
        return Err("it has no layers this can read".into());
    }
    let mut r = ReadPsd {
        width: w,
        height: h,
        layers,
        groups,
        notes,
        space: crate::Space::Srgb,
        // (its print resolution: pixels an inch)
        dpi: a
            .num(&doc, "SilicaDocumentArchiveDPIKey")
            .filter(|d| d.is_finite() && *d >= 1.0),
        animation,
    };
    // its colour profile (Procreate's canvases are sRGB or Display P3)
    let icc = a
        .get(&doc, "colorProfile")
        .and_then(|p| a.data(a.deref(p), "SiColorProfileArchiveICCDataKey"));
    crate::profile::apply(&mut r, icc);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> (ReadPsd, Vec<u8>) {
        let path = format!("{}/tests/procreate/{name}", env!("CARGO_MANIFEST_DIR"));
        let bytes = std::fs::read(path).unwrap();
        (read_procreate(&bytes).expect(name), bytes)
    }

    /// The visible layers laid over each other (normal blending: these files' are), then
    /// over white, shrunk to the thumbnail's size by averaging.
    fn flat(r: &ReadPsd, (tw, th): (usize, usize)) -> Vec<[f32; 3]> {
        let (w, h) = (r.width as usize, r.height as usize);
        let mut c = vec![[255f32; 3]; w * h];
        for l in r.layers.iter().filter(|l| l.visible) {
            for (p, px) in c.iter_mut().enumerate() {
                let m = l.mask.as_ref().map_or(1.0, |m| m[p] as f32 / 255.0);
                let a = l.rgba[p * 4 + 3] as f32 / 255.0 * l.opacity * m;
                for k in 0..3 {
                    px[k] = px[k] * (1.0 - a) + l.rgba[p * 4 + k] as f32 * a;
                }
            }
        }
        let mut out = vec![[0f32; 3]; tw * th];
        let mut n = vec![0f32; tw * th];
        for y in 0..h {
            for x in 0..w {
                let o = (y * th / h) * tw + x * tw / w;
                for k in 0..3 {
                    out[o][k] += c[y * w + x][k];
                }
                n[o] += 1.0;
            }
        }
        out.iter()
            .zip(&n)
            .map(|(v, &n)| v.map(|v| v / n.max(1.0)))
            .collect()
    }

    /// How far the layers, laid over each other, are from Procreate's own thumbnail (0–255,
    /// the root mean square over every channel).
    fn off_thumbnail(r: &ReadPsd, bytes: &[u8]) -> f32 {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut png = Vec::new();
        z.by_name("QuickLook/Thumbnail.png")
            .unwrap()
            .read_to_end(&mut png)
            .unwrap();
        let (tw, th, thumb) = crate::kra_read::png_rgba(&png).unwrap();
        let ours = flat(r, (tw as usize, th as usize));
        let sum: f32 = ours
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (0..3)
                    .map(|k| (p[k] - thumb[i * 4 + k] as f32).powi(2))
                    .sum::<f32>()
            })
            .sum();
        (sum / (ours.len() * 3) as f32).sqrt()
    }

    #[test]
    fn a_file_turned_a_quarter_comes_in_as_procreate_shows_it() {
        // (stored 512 × 768, held turned: shown 768 × 512)
        let (r, bytes) = fixture("parse-reference.procreate");
        assert_eq!((r.width, r.height), (768, 512));
        let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Background",
                "Red top left, with black notch in top left corner",
                "Blue top right",
                "Green bottom left"
            ]
        );
        let at = |l: usize, x: u32, y: u32| {
            let o = ((y * r.width + x) * 4) as usize;
            r.layers[l].rgba[o..o + 4].to_vec()
        };
        // as the names say: red top left (its corner black), blue top right, green bottom left
        // (painted by hand: near enough the pure colours)
        let near = |p: Vec<u8>, c: [u8; 3]| (0..3).all(|k| p[k].abs_diff(c[k]) < 8) && p[3] == 255;
        assert!(near(at(1, 60, 60), [255, 0, 0]));
        assert!(near(at(1, 2, 2), [0, 0, 0]));
        assert!(near(at(2, 700, 60), [0, 0, 255]));
        assert!(near(at(3, 60, 450), [0, 255, 0]));
        let off = off_thumbnail(&r, &bytes);
        assert!(off < 6.0, "{off} from Procreate's thumbnail");
    }

    #[test]
    fn a_mask_hides_as_procreate_shows_it() {
        // (turned the other way, orientation 3; the mask's untouched tiles show)
        let (r, bytes) = fixture("mask-test.procreate");
        assert!(r.layers[1].mask.is_some());
        let off = off_thumbnail(&r, &bytes);
        assert!(off < 6.0, "{off} from Procreate's thumbnail");
    }

    #[test]
    fn an_older_files_groups_blend_modes_and_lzo_tiles() {
        // each group is named after the blend mode of the picture in it
        let (r, _) = fixture("blend-reference.procreate");
        // (1836 × 2118: its edge tiles are part tiles; turned a quarter)
        assert_eq!((r.width, r.height), (2118, 1836));
        assert_eq!(r.groups.len(), 26);
        for (g, group) in r.groups.iter().enumerate() {
            let want = match group.name.as_str() {
                "Add" => "add".to_string(),
                n => n.to_lowercase().replace(' ', "-"),
            };
            let blends: Vec<&str> = r
                .layers
                .iter()
                .filter(|l| l.group == g + 1)
                .map(|l| l.blend.as_str())
                .collect();
            assert!(
                blends.contains(&want.as_str()),
                "{}: {blends:?}",
                group.name
            );
        }
        // the two bottom groups kept their (LZO) tiles: they have paint
        let painted = r
            .layers
            .iter()
            .filter(|l| l.group <= 2 && l.group > 0)
            .filter(|l| l.rgba.chunks(4).any(|p| p[3] > 0))
            .count();
        assert!(painted >= 2, "{painted}");
        assert!(r.notes.is_empty(), "{:?}", r.notes);
    }

    #[test]
    fn a_display_p3_canvas_opens_as_p3() {
        // (Procreate's own files: these two are Display P3 canvases, their profile in them)
        assert_eq!(
            fixture("mask-test.procreate").0.space,
            crate::Space::DisplayP3
        );
        assert_eq!(
            fixture("parse-reference.procreate").0.space,
            crate::Space::DisplayP3
        );
        assert_eq!(
            fixture("blend-reference.procreate").0.space,
            crate::Space::DisplayP3
        );
    }

    #[test]
    fn lz4_and_lzo_blocks() {
        // LZ4: "abc", then 5 copied from 3 back → "abcabcab"
        let mut out = Vec::new();
        lz4_block(&[0x31, b'a', b'b', b'c', 3, 0, 0x10, b'!'], &mut out, 64).unwrap();
        assert_eq!(out, b"abcabcab!");
        // Apple's container: one LZ4 block, one stored, the end
        let mut c = b"bv41".to_vec();
        c.extend(9u32.to_le_bytes());
        c.extend(8u32.to_le_bytes());
        c.extend([0x31, b'a', b'b', b'c', 3, 0, 0x10, b'!']);
        c.extend(b"bv4-");
        c.extend(2u32.to_le_bytes());
        c.extend(b"zz");
        c.extend(b"bv4$");
        assert_eq!(apple_lz4(&c, 64).unwrap(), b"abcabcab!zz");
        assert!(apple_lz4(b"nope", 64).is_err());
        // a match pointing before the start: refused
        assert!(lz4_block(&[0x11, b'a', 9, 0, 0], &mut Vec::new(), 64).is_err());
        // LZO1X: 4 literals "abcd" (first byte 17 + 4), a match of 6 from 4 back
        // (0 0 1 L…: length 2 + 4, distance (D >> 2) + 1), then the end (0x11 0 0)
        let lzo = [21, b'a', b'b', b'c', b'd', 32 | 4, 3 << 2, 0, 0x11, 0, 0];
        assert_eq!(lzo1x(&lzo, 64).unwrap(), b"abcdabcdab");
        assert!(lzo1x(&lzo[..6], 64).is_err());
        assert!(lzo1x(&[21, b'a', b'b', b'c', b'd', 32 | 4, 40 << 2, 0], 64).is_err());
    }

    #[test]
    fn orientations_and_flips() {
        // stored 2 × 3, rows bottom first: shown upright its top row is the stored last
        let px: Vec<u8> = (0..6).collect();
        assert_eq!(
            orient(&px, (2, 3), 1, 1, (false, false)).0,
            [4, 5, 2, 3, 0, 1]
        );
        assert_eq!(
            orient(&px, (2, 3), 1, 2, (false, false)).0,
            [1, 0, 3, 2, 5, 4]
        );
        let (q, w, h) = orient(&px, (2, 3), 1, 4, (false, false));
        assert_eq!((w, h), (3, 2));
        assert_eq!(q, [0, 2, 4, 1, 3, 5]);
        let (q, _, _) = orient(&px, (2, 3), 1, 3, (false, false));
        assert_eq!(q, [5, 3, 1, 4, 2, 0]);
        // flipped left to right as well
        assert_eq!(
            orient(&px, (2, 3), 1, 1, (true, false)).0,
            [5, 4, 3, 2, 1, 0]
        );
        assert_eq!(size_of("{1836, 2118}"), Some((1836, 2118)));
        assert_eq!(blend_of(26), Some("divide"));
        assert_eq!(blend_of(18), None);
        assert!(read_procreate(b"not a zip").is_err());
    }

    /// A .procreate with one text layer (an archive made here: "Hi there" 48 pt red
    /// Helvetica Bold, centred, its box at (30, 40) on a 200 × 100 canvas).
    fn text_file() -> Vec<u8> {
        use plist::{Dictionary, Uid};
        let mut objs: Vec<Value> = vec![Value::String("$null".into())];
        let add = |objs: &mut Vec<Value>, v: Value| {
            objs.push(v);
            Value::Uid(Uid::new(objs.len() as u64 - 1))
        };
        let dict = |pairs: Vec<(&str, Value)>| {
            let mut d = Dictionary::new();
            for (k, v) in pairs {
                d.insert(k.into(), v);
            }
            Value::Dictionary(d)
        };
        let class = |objs: &mut Vec<Value>, name: &str| {
            let d = dict(vec![
                ("$classname", Value::String(name.into())),
                ("$classes", Value::Array(vec![Value::String(name.into())])),
            ]);
            objs.push(d);
            Value::Uid(Uid::new(objs.len() as u64 - 1))
        };
        let words = add(&mut objs, Value::String("Hi there".into()));
        let keys: Vec<Value> = ["_CFN", "_CFZ", "NSColor", "NSParagraphStyle"]
            .iter()
            .map(|k| add(&mut objs, Value::String((*k).into())))
            .collect();
        let font = add(&mut objs, Value::String("Helvetica-Bold".into()));
        let size = add(&mut objs, Value::Real(48.0));
        let cc = class(&mut objs, "UIColor");
        let colour = add(
            &mut objs,
            dict(vec![
                ("UIRed", Value::Real(1.0)),
                ("UIGreen", Value::Real(0.0)),
                ("UIBlue", Value::Real(0.0)),
                ("$class", cc),
            ]),
        );
        let pc = class(&mut objs, "NSParagraphStyle");
        let para = add(
            &mut objs,
            dict(vec![
                ("NSAlignment", Value::Integer(2.into())),
                ("$class", pc),
            ]),
        );
        let dc = class(&mut objs, "NSDictionary");
        let attrs = add(
            &mut objs,
            dict(vec![
                ("NS.keys", Value::Array(keys)),
                ("NS.objects", Value::Array(vec![font, size, colour, para])),
                ("$class", dc),
            ]),
        );
        let ac = class(&mut objs, "NSAttributedString");
        let astr = add(
            &mut objs,
            dict(vec![
                ("NSString", words),
                ("NSAttributes", attrs),
                ("$class", ac),
            ]),
        );
        let tf = add(&mut objs, Value::String("[1, 0, 0, 1, 30, 60]".into()));
        let tc = class(&mut objs, "ValkyrieText");
        let text = add(
            &mut objs,
            dict(vec![
                ("attributedString", astr),
                ("transform", tf),
                ("width", Value::Real(0.0)),
                ("$class", tc),
            ]),
        );
        let uuid = add(&mut objs, Value::String("T1".into()));
        let name = add(&mut objs, Value::String("Hi".into()));
        let lc = class(&mut objs, "SilicaLayer");
        let layer = add(
            &mut objs,
            dict(vec![
                ("UUID", uuid),
                ("name", name),
                ("text", text),
                ("opacity", Value::Real(1.0)),
                ("$class", lc),
            ]),
        );
        let arc = class(&mut objs, "NSArray");
        let list = add(
            &mut objs,
            dict(vec![
                ("NS.objects", Value::Array(vec![layer])),
                ("$class", arc),
            ]),
        );
        let sz = add(&mut objs, Value::String("{200, 100}".into()));
        let docc = class(&mut objs, "SilicaDocument");
        let doc = add(
            &mut objs,
            dict(vec![
                ("size", sz),
                ("tileSize", Value::Integer(256.into())),
                ("layers", list),
                ("$class", docc),
            ]),
        );
        let root = dict(vec![
            ("$version", Value::Integer(100_000.into())),
            ("$archiver", Value::String("NSKeyedArchiver".into())),
            ("$top", dict(vec![("root", doc)])),
            ("$objects", Value::Array(objs)),
        ]);
        let mut archive = Vec::new();
        root.to_writer_binary(&mut archive).unwrap();
        let mut out = Vec::new();
        {
            use std::io::Write;
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
            z.start_file("Document.archive", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(&archive).unwrap();
            z.finish().unwrap();
        }
        out
    }

    /// S18-T40: a Procreate text layer opens as editable text: its words, font, size,
    /// colour, alignment and box.
    #[test]
    fn a_text_layer_reads_as_text() {
        let r = read_procreate(&text_file()).unwrap();
        let t = r
            .layers
            .iter()
            .find_map(|l| l.text.as_ref())
            .expect("its text");
        assert_eq!(t.text, "Hi there");
        assert_eq!(t.align, "center");
        assert_eq!((t.x, t.y), (30.0, 40.0));
        let run = &t.runs[0];
        assert_eq!((run.size, run.color), (48.0, [1.0, 0.0, 0.0]));
        assert_eq!(run.font, "Helvetica");
        assert!(run.bold && !run.italic);
    }
}
