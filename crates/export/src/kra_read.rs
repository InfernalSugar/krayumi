//! Reading Krita files (.kra) into layers a canvas can take, as [`super::psd_read`] does for
//! Photoshop's: a .kra is a zip with `maindoc.xml` (the layers: names, opacity, blend,
//! visibility, offset, groups) and each paint layer's pixels in Krita's tiled format (64 ×
//! 64 tiles, each LZF-compressed, its channels one after another). 8-bit RGBA paint layers
//! come in as they are; anything else (other colour depths, vector and filter layers,
//! masks…) is listed in `notes`, and a file whose layers can't be read comes in as its
//! merged picture (`mergedimage.png`). Written from Krita's published file layout, not from
//! Krita's code.

use std::io::{Cursor, Read};

use super::psd_read::{ReadGroup, ReadLayer, ReadPsd, SIDE_MAX, is_linear, to_srgb};

type R<T> = Result<T, String>;

/// Krita's blend names → the canvas's.
fn blend_of(op: &str) -> Option<&'static str> {
    Some(match op {
        "normal" | "pass through" => "normal",
        "multiply" => "multiply",
        "screen" => "screen",
        "overlay" => "overlay",
        "darken" => "darken",
        "lighten" => "lighten",
        "add" | "linear_dodge" => "add",
        "burn" => "color-burn",
        "linear_burn" => "linear-burn",
        "darker color" => "darker-color",
        "dodge" => "color-dodge",
        "lighter color" => "lighter-color",
        "soft_light" | "soft_light_svg" | "soft_light_photoshop" => "soft-light",
        "hard_light" => "hard-light",
        "vivid_light" => "vivid-light",
        "linear light" | "linear_light" => "linear-light",
        "pin_light" => "pin-light",
        "hard mix" | "hard_mix" | "hard_mix_photoshop" => "hard-mix",
        "diff" => "difference",
        "exclusion" => "exclusion",
        "subtract" => "subtract",
        "divide" => "divide",
        "hue" => "hue",
        "saturation" => "saturation",
        "color" => "color",
        "luminize" => "luminosity",
        _ => return None,
    })
}

/// LZF, as Krita writes its tiles (liblzf's format).
fn lzf(input: &[u8], out_len: usize) -> R<Vec<u8>> {
    let mut out = Vec::with_capacity(out_len);
    let mut i = 0;
    while i < input.len() {
        let ctrl = input[i] as usize;
        i += 1;
        if ctrl < 32 {
            // a run of ctrl + 1 bytes as they are
            let n = ctrl + 1;
            let lit = input.get(i..i + n).ok_or("a tile ends early")?;
            out.extend_from_slice(lit);
            i += n;
        } else {
            // a back reference: length (ctrl >> 5) + 2, longer runs in another byte
            let mut len = ctrl >> 5;
            if len == 7 {
                len += *input.get(i).ok_or("a tile ends early")? as usize;
                i += 1;
            }
            len += 2;
            let back =
                ((ctrl & 0x1f) << 8) + *input.get(i).ok_or("a tile ends early")? as usize + 1;
            i += 1;
            let start = out
                .len()
                .checked_sub(back)
                .ok_or("a tile points before its start")?;
            for k in 0..len {
                let b = out[start + k];
                out.push(b);
            }
        }
        if out.len() > out_len {
            return Err("a tile is bigger than it says".into());
        }
    }
    Ok(out)
}

/// An XML tag's attribute (Krita's are simple: name="value", entities for & < > ").
fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = tag.find(&key)? + key.len();
    let end = tag[at..].find('"')? + at;
    Some(
        tag[at..end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

/// A layer as maindoc.xml lists it.
struct Node {
    tag: String,
    /// the groups it's in, outermost first (indices into the groups list)
    groups: Vec<usize>,
    /// its masks' tags
    masks: Vec<String>,
}

/// The `<layer …>` tags in document order with the groups each is in, and the group tags.
fn nodes(xml: &str) -> (Vec<Node>, Vec<String>) {
    let mut out: Vec<Node> = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    // open <layer> tags: (the group's index into `groups` if it's one, its node)
    // (a layer with masks is closed by its own </layer>)
    let mut open: Vec<(Option<usize>, usize)> = Vec::new();
    let mut i = 0;
    while let Some(off) = xml[i..].find('<') {
        let at = i + off;
        let Some(end) = xml[at..].find('>') else {
            break;
        };
        let tag = &xml[at..at + end + 1];
        i = at + end + 1;
        if tag.starts_with("<layer ") || tag.starts_with("<layer\n") {
            let self_closing = tag.ends_with("/>");
            let in_groups: Vec<usize> = open.iter().filter_map(|o| o.0).collect();
            out.push(Node {
                tag: tag.to_string(),
                groups: in_groups,
                masks: Vec::new(),
            });
            if !self_closing {
                let group = (attr(tag, "nodetype").as_deref() == Some("grouplayer")).then(|| {
                    groups.push(tag.to_string());
                    groups.len() - 1
                });
                open.push((group, out.len() - 1));
            }
        } else if tag.starts_with("<mask ") || tag.starts_with("<mask\n") {
            if let Some(&(_, node)) = open.last() {
                out[node].masks.push(tag.to_string());
            }
        } else if tag == "</layer>" {
            open.pop();
        }
    }
    (out, groups)
}

/// How a layer's pixels are kept: Krita's colour spaces this reads.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Space {
    /// B, G, R, A, 8-bit
    Bgra8,
    /// B, G, R, A, 16-bit
    Bgra16,
    /// R, G, B, A, half floats
    RgbaF16,
    /// R, G, B, A, floats
    RgbaF32,
    /// grey, alpha (8-bit, 16-bit, half floats, floats)
    Grey8,
    Grey16,
    GreyF16,
    GreyF32,
}

impl Space {
    fn of(name: &str) -> Option<Space> {
        Some(match name {
            "RGBA" => Space::Bgra8,
            "RGBA16" => Space::Bgra16,
            "RGBAF16" => Space::RgbaF16,
            "RGBAF32" => Space::RgbaF32,
            "GRAYA" => Space::Grey8,
            "GRAYAU16" | "GRAYA16" => Space::Grey16,
            "GRAYAF16" => Space::GreyF16,
            "GRAYAF32" => Space::GreyF32,
            _ => return None,
        })
    }

    /// bytes a pixel
    fn size(self) -> usize {
        match self {
            Space::Bgra8 | Space::Grey16 => 4,
            Space::Bgra16 | Space::RgbaF16 | Space::GreyF32 => 8,
            Space::RgbaF32 => 16,
            Space::Grey8 => 2,
            Space::GreyF16 => 4,
        }
    }

    fn is_float(self) -> bool {
        matches!(
            self,
            Space::RgbaF16 | Space::RgbaF32 | Space::GreyF16 | Space::GreyF32
        )
    }

    /// One pixel's bytes (as stored, channels in order) → straight RGBA, 8-bit. `linear`:
    /// its colours are light (a g10 profile), turned into sRGB's here.
    fn rgba(self, p: &[u8], linear: bool) -> [u8; 4] {
        let u16_at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]) as f32 / 65535.0;
        let h_at = |i: usize| half(u16::from_le_bytes([p[i], p[i + 1]]));
        let f_at = |i: usize| f32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
        let [r, g, b, a] = match self {
            Space::Bgra8 if !linear => return [p[2], p[1], p[0], p[3]],
            Space::Bgra8 => [p[2], p[1], p[0], p[3]].map(|v| v as f32 / 255.0),
            Space::Bgra16 => [u16_at(4), u16_at(2), u16_at(0), u16_at(6)],
            Space::RgbaF16 => [h_at(0), h_at(2), h_at(4), h_at(6)],
            Space::RgbaF32 => [f_at(0), f_at(4), f_at(8), f_at(12)],
            Space::Grey8 => {
                let v = p[0] as f32 / 255.0;
                [v, v, v, p[1] as f32 / 255.0]
            }
            Space::Grey16 => [u16_at(0), u16_at(0), u16_at(0), u16_at(2)],
            Space::GreyF16 => [h_at(0), h_at(0), h_at(0), h_at(2)],
            Space::GreyF32 => [f_at(0), f_at(0), f_at(0), f_at(4)],
        };
        let c = |v: f32| {
            let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
            let v = if linear { to_srgb(v) } else { v };
            (v * 255.0).round() as u8
        };
        let a = if a.is_nan() { 0.0 } else { a.clamp(0.0, 1.0) };
        [c(r), c(g), c(b), (a * 255.0).round() as u8]
    }
}

/// A half float's value.
fn half(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let frac = (h & 0x3ff) as f32;
    sign * match exp {
        0 => frac * 2f32.powi(-24),
        31 => {
            if frac == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Krita's tiled data (a layer's or a mask's) onto a canvas-size picture of `out_n` bytes
/// a pixel, its tiles shifted by the offset. Every stored pixel (`px` bytes, as the file's
/// header says) goes through `conv`; where no tile is stored the picture is `fill`.
fn read_tiles(
    data: &[u8],
    (w, h): (u32, u32),
    (ox, oy): (i64, i64),
    want_px: usize,
    fill: &[u8],
    conv: &dyn Fn(&[u8]) -> [u8; 4],
) -> R<Vec<u8>> {
    let out_n = fill.len();
    let mut out: Vec<u8> = if fill.iter().all(|&b| b == 0) {
        vec![0u8; (w * h) as usize * out_n]
    } else {
        fill.repeat((w * h) as usize)
    };
    let mut pos = 0;
    let line = |pos: &mut usize| -> R<String> {
        let end = data[*pos..]
            .iter()
            .position(|&b| b == b'\n')
            .ok_or("the layer's header ends early")?;
        let s = String::from_utf8_lossy(&data[*pos..*pos + end]).into_owned();
        *pos += end + 1;
        Ok(s)
    };
    let mut tw = 64usize;
    let mut th = 64usize;
    let mut px = want_px;
    let tiles: usize;
    loop {
        let l = line(&mut pos)?;
        let mut parts = l.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("VERSION"), _) => {}
            (Some("TILEWIDTH"), Some(v)) => tw = v.parse().map_err(|_| "a tile width")?,
            (Some("TILEHEIGHT"), Some(v)) => th = v.parse().map_err(|_| "a tile height")?,
            (Some("PIXELSIZE"), Some(v)) => px = v.parse().map_err(|_| "a pixel size")?,
            (Some("DATA"), Some(v)) => {
                tiles = v.parse().map_err(|_| "a tile count")?;
                break;
            }
            _ => return Err(format!("a layer header line: {l}")),
        }
    }
    if px != want_px {
        return Err(format!(
            "{px} bytes a pixel, not the {want_px} its colours take"
        ));
    }
    if tw == 0 || th == 0 || tw > 1024 || th > 1024 {
        return Err("tiles of a size this can't read".into());
    }
    let size = tw * th * px;
    let plane = tw * th;
    let mut pixel = vec![0u8; px];
    for _ in 0..tiles {
        let head = line(&mut pos)?;
        let f: Vec<&str> = head.split(',').collect();
        if f.len() < 4 {
            return Err(format!("a tile header: {head}"));
        }
        let tx: i64 = f[0].trim().parse().map_err(|_| "a tile's x")?;
        let ty: i64 = f[1].trim().parse().map_err(|_| "a tile's y")?;
        let n: usize = f[3].trim().parse().map_err(|_| "a tile's size")?;
        let end = pos.checked_add(n).ok_or("a tile's size is past the file")?;
        let body = data.get(pos..end).ok_or("a tile ends early")?;
        pos = end;
        let (&flag, rest) = body.split_first().ok_or("an empty tile")?;
        let raw = if flag == 1 {
            lzf(rest, size)?
        } else {
            rest.to_vec()
        };
        if raw.len() != size {
            return Err("a tile of the wrong size".into());
        }
        // planar by byte: every pixel's first byte, then every pixel's second…
        for y in 0..th {
            for x in 0..tw {
                let (Some(cx), Some(cy)) = (
                    tx.checked_add(ox).and_then(|v| v.checked_add(x as i64)),
                    ty.checked_add(oy).and_then(|v| v.checked_add(y as i64)),
                ) else {
                    continue;
                };
                if cx < 0 || cy < 0 || cx >= w as i64 || cy >= h as i64 {
                    continue;
                }
                let k = y * tw + x;
                for (b, v) in pixel.iter_mut().enumerate() {
                    *v = raw[b * plane + k];
                }
                let o = (cy as usize * w as usize + cx as usize) * out_n;
                out[o..o + out_n].copy_from_slice(&conv(&pixel)[..out_n]);
            }
        }
    }
    Ok(out)
}

/// A PNG (as `mergedimage.png`) as RGBA.
pub(crate) fn png_rgba(bytes: &[u8]) -> R<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("a picture too big")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width, info.height);
    let n = (w * h) as usize;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..n * 4].to_vec(),
        png::ColorType::Rgb => buf[..n * 3]
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf[..n * 2]
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf[..n].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return Err("a picture in colours this can't read".into()),
    };
    Ok((w, h, rgba))
}

/// A Krita document's layers.
pub fn read_kra(bytes: &[u8]) -> R<ReadPsd> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "not a Krita file")?;
    // (each entry read up to a limit: a file can't make it hold more than a canvas would)
    let limit = (SIDE_MAX as u64 * SIDE_MAX as u64 * 4) + (1 << 20);
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let f = zip.by_name(name).ok()?;
        let mut v = Vec::new();
        f.take(limit).read_to_end(&mut v).ok()?;
        Some(v)
    };
    let xml = String::from_utf8(read("maindoc.xml").ok_or("not a Krita file (no maindoc.xml)")?)
        .map_err(|_| "maindoc.xml isn't text")?;
    let image = xml
        .find("<IMAGE")
        .and_then(|a| xml[a..].find('>').map(|b| &xml[a..a + b + 1]))
        .ok_or("no image in maindoc.xml")?;
    let doc = attr(image, "name").unwrap_or_default();
    // (its print resolution: pixels an inch)
    let dpi = attr(image, "x-res")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d >= 1.0);
    let w: u32 = attr(image, "width")
        .and_then(|v| v.parse().ok())
        .ok_or("no width")?;
    let h: u32 = attr(image, "height")
        .and_then(|v| v.parse().ok())
        .ok_or("no height")?;
    if w == 0 || h == 0 || w > SIDE_MAX || h > SIDE_MAX {
        return Err(format!("a {w} × {h} picture is past what a canvas holds"));
    }
    let mut notes: Vec<String> = Vec::new();
    let mut note = |t: String| {
        if !notes.contains(&t) {
            notes.push(t);
        }
    };
    let (nodes, group_tags) = nodes(&xml);
    let opacity_of = |t: &str| {
        attr(t, "opacity")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(255.0)
            / 255.0
    };
    let visible_of = |t: &str| attr(t, "visible").as_deref() != Some("0");
    // every group, nested as Krita nests them: `top[g]` is its 1-based index in `groups`
    // (a group's tag comes before the ones inside it, so its parent's is known)
    let mut top = vec![0usize; group_tags.len()];
    let mut groups: Vec<ReadGroup> = Vec::new();
    let mut g = 0;
    for n in &nodes {
        if attr(&n.tag, "nodetype").as_deref() != Some("grouplayer") {
            continue;
        }
        let name = attr(&n.tag, "name").unwrap_or_else(|| "Group".into());
        // pass-through, or its own blending (Krita's groups are their own unless asked)
        let op = attr(&n.tag, "compositeop").unwrap_or_default();
        let blend = if attr(&n.tag, "passthrough").as_deref() == Some("1") {
            None
        } else {
            Some(match blend_of(&op) {
                Some(b) => b.to_string(),
                None => {
                    if !matches!(op.as_str(), "" | "normal") {
                        note(format!("Group “{name}”: its blending is shown as Normal"));
                    }
                    "normal".to_string()
                }
            })
        };
        groups.push(ReadGroup {
            name: name.clone(),
            opacity: opacity_of(&n.tag),
            visible: visible_of(&n.tag),
            parent: n.groups.last().map_or(0, |&p| top[p]),
            blend,
        });
        top[g] = groups.len();
        if !n.masks.is_empty() {
            note(format!("Group “{name}”: its masks were left out"));
        }
        g += 1;
    }
    let styles = read(&format!("{doc}/annotations/layerstyles.asl"))
        .and_then(|b| crate::effects::asl_styles(&b).ok())
        .unwrap_or_default();
    let image_linear = attr(image, "profile").is_some_and(|p| is_linear(p.as_bytes()));
    let mut layers: Vec<ReadLayer> = Vec::new();
    // (each layer: it had a profile of its own)
    let mut own_profile: Vec<bool> = Vec::new();
    for n in &nodes {
        let kind = attr(&n.tag, "nodetype").unwrap_or_default();
        let name = attr(&n.tag, "name").unwrap_or_else(|| "Layer".into());
        if kind == "grouplayer" {
            continue;
        }
        if kind != "paintlayer" {
            let what = match kind.as_str() {
                "shapelayer" => "a vector layer",
                "adjustmentlayer" => "a filter layer",
                "generatorlayer" => "a fill layer",
                "clonelayer" => "a clone layer",
                "filelayer" => "a file layer",
                _ => "not a paint layer",
            };
            note(format!("“{name}” is {what}: left out"));
            continue;
        }
        let space_name = attr(&n.tag, "colorspacename").unwrap_or_default();
        let Some(space) = Space::of(&space_name) else {
            note(format!(
                "“{name}” is in {space_name} colours, which this can't read: left out"
            ));
            continue;
        };
        let file = attr(&n.tag, "filename").unwrap_or_default();
        let Some(data) = read(&format!("{doc}/layers/{file}")) else {
            note(format!("“{name}” has no pixels in the file: left out"));
            continue;
        };
        // (a layer's own profile if the file keeps one, else the document's)
        let own_icc = read(&format!("{doc}/layers/{file}.icc"));
        let linear = match &own_icc {
            Some(icc) => is_linear(icc),
            None => image_linear || space.is_float(),
        };
        let off = (
            attr(&n.tag, "x").and_then(|v| v.parse().ok()).unwrap_or(0),
            attr(&n.tag, "y").and_then(|v| v.parse().ok()).unwrap_or(0),
        );
        let conv = |p: &[u8]| space.rgba(p, linear);
        let fill = read(&format!("{doc}/layers/{file}.defaultpixel"))
            .filter(|d| d.len() == space.size())
            .map_or([0; 4], |d| conv(&d));
        let rgba = match read_tiles(&data, (w, h), off, space.size(), &fill, &conv) {
            Ok(p) => p,
            Err(e) => {
                note(format!("“{name}” couldn't be read ({e}): left out"));
                continue;
            }
        };
        // transparency masks multiply into one layer mask
        let mut mask: Option<Vec<u8>> = None;
        for m in &n.masks {
            let mname = attr(m, "name").unwrap_or_else(|| "Mask".into());
            match attr(m, "nodetype").as_deref() {
                Some("transparencymask") => {}
                Some("selectionmask") => continue,
                Some(k) => {
                    let what = match k {
                        "filtermask" => "filter mask",
                        "transformmask" => "transform mask",
                        "colorizemask" => "colorize mask",
                        _ => "mask",
                    };
                    note(format!("“{name}”: its {what} “{mname}” was left out"));
                    continue;
                }
                None => continue,
            }
            if !visible_of(m) {
                continue;
            }
            let mfile = attr(m, "filename").unwrap_or_default();
            let Some(mdata) = read(&format!("{doc}/layers/{mfile}.pixelselection")) else {
                note(format!(
                    "“{name}”: its mask “{mname}” has no pixels: left out"
                ));
                continue;
            };
            let mfill = read(&format!("{doc}/layers/{mfile}.pixelselection.defaultpixel"))
                .and_then(|d| d.first().copied())
                .unwrap_or(0);
            let moff = (
                attr(m, "x").and_then(|v| v.parse().ok()).unwrap_or(0),
                attr(m, "y").and_then(|v| v.parse().ok()).unwrap_or(0),
            );
            match read_tiles(&mdata, (w, h), moff, 1, &[mfill], &|p| [p[0], 0, 0, 0]) {
                Ok(px) => {
                    mask = Some(match mask {
                        None => px,
                        Some(prev) => prev
                            .iter()
                            .zip(&px)
                            .map(|(&a, &b)| ((a as u32 * b as u32 + 127) / 255) as u8)
                            .collect(),
                    })
                }
                Err(e) => note(format!(
                    "“{name}”: its mask “{mname}” couldn't be read ({e}): left out"
                )),
            }
        }
        if read(&format!("{doc}/layers/{file}.keyframes.xml")).is_some() {
            note(format!(
                "“{name}” is animated: the frame Krita was showing came in"
            ));
        }
        // channel flags, one a channel, alpha last: alpha off is Krita's "inherit alpha"
        // (shown only where the layers under it are), which is clipping here
        let flags = attr(&n.tag, "channelflags").unwrap_or_default();
        let clip = flags.ends_with('0');
        if flags.chars().rev().skip(1).any(|c| c == '0') {
            note(format!("“{name}”: its hidden colour channels are shown"));
        }
        let op = attr(&n.tag, "compositeop").unwrap_or_else(|| "normal".into());
        let blend = blend_of(&op).unwrap_or_else(|| {
            note(format!(
                "“{name}”: Krita's “{op}” blending is shown as Normal"
            ));
            "normal"
        });
        // layer styles: the document's .asl, the layer's by its id
        let style = match attr(&n.tag, "layerstyle") {
            Some(id) if !id.is_empty() => {
                // (maindoc writes the id in braces, the .asl without)
                let bare = |t: &str| t.trim_matches(|c| c == '{' || c == '}').to_string();
                let found = styles.iter().find(|(sid, _)| bare(sid) == bare(&id));
                match found {
                    Some((_, d)) => {
                        let (s, fx_notes) = crate::effects::from_descriptor(d, 120.0);
                        for t in fx_notes {
                            note(t);
                        }
                        s
                    }
                    None => {
                        note(format!(
                            "“{name}”: its layer style couldn't be read: left out"
                        ));
                        None
                    }
                }
            }
            _ => None,
        };
        let opacity = opacity_of(&n.tag);
        let visible = visible_of(&n.tag);
        // (its own profile, other than light-linear: its colours turned into sRGB's here,
        // not by the document's below)
        let mut rgba = rgba;
        let own = match &own_icc {
            Some(icc) if !linear => {
                if let crate::profile::Incoming::Convert(_) = crate::profile::identify(icc) {
                    crate::profile::to_srgb(&mut rgba, icc);
                }
                true
            }
            Some(_) => true,
            None => false,
        };
        own_profile.push(own);
        layers.push(ReadLayer {
            name,
            rgba,
            opacity,
            blend: blend.into(),
            visible,
            clip,
            mask,
            // (the innermost group it's in)
            group: n.groups.last().map_or(0, |&gi| top[gi]),
            style,
            adjust: None,
            fill: None,
            text: None,
        });
    }
    // (maindoc lists the top layer first; a canvas keeps them bottom up)
    layers.reverse();
    own_profile.reverse();
    if layers.is_empty() {
        // the merged picture, as one layer
        let png =
            read("mergedimage.png").ok_or("no layers that can be read, and no merged picture")?;
        let (pw, ph, rgba) = png_rgba(&png)?;
        if (pw, ph) != (w, h) {
            return Err("the merged picture isn't the document's size".into());
        }
        notes.push("The layers couldn't be read: the picture came in as one layer".into());
        groups.clear();
        layers.push(ReadLayer {
            name: "Picture".into(),
            rgba,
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
        width: w,
        height: h,
        layers,
        groups,
        notes,
        space: crate::Space::Srgb,
        dpi,
        animation: None,
    };
    // the document's profile (a light-linear one's colours were turned into sRGB's already)
    if !image_linear {
        let own: Vec<usize> = (0..r.layers.len())
            .filter(|&i| own_profile.get(i).copied().unwrap_or(false))
            .collect();
        crate::profile::apply_but(
            &mut r,
            read(&format!("{doc}/annotations/icc")).as_deref(),
            &own,
        );
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// LZF as liblzf writes it, the simplest way: all literal runs (a valid stream every
    /// reader takes), and one back reference to check those.
    fn lzf_literal(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for chunk in data.chunks(32) {
            out.push((chunk.len() - 1) as u8);
            out.extend_from_slice(chunk);
        }
        out
    }

    /// A layer's tiled data: one tile at (tx, ty) of one colour (b, g, r, a planes).
    fn layer_data(tiles: &[((i64, i64), [u8; 4])], compressed: bool) -> Vec<u8> {
        let mut out = format!(
            "VERSION 2\nTILEWIDTH 64\nTILEHEIGHT 64\nPIXELSIZE 4\nDATA {}\n",
            tiles.len()
        )
        .into_bytes();
        for &((x, y), bgra) in tiles {
            let raw: Vec<u8> = bgra
                .iter()
                .flat_map(|&v| std::iter::repeat_n(v, 64 * 64))
                .collect();
            let body = if compressed {
                let mut b = vec![1];
                b.extend(lzf_literal(&raw));
                b
            } else {
                let mut b = vec![0];
                b.extend(raw);
                b
            };
            out.extend(format!("{x},{y},LZF,{}\n", body.len()).into_bytes());
            out.extend(body);
        }
        out
    }

    fn kra(xml: &str, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default();
            z.start_file("mimetype", opt).unwrap();
            z.write_all(b"application/x-krita").unwrap();
            z.start_file("maindoc.xml", opt).unwrap();
            z.write_all(xml.as_bytes()).unwrap();
            for (name, data) in files {
                z.start_file(*name, opt).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn lzf_back_references() {
        // "abcabcabc": three literals, then a back reference of 6 bytes 3 back
        let stream = [2, b'a', b'b', b'c', (4 << 5), 2];
        assert_eq!(lzf(&stream, 9).unwrap(), b"abcabcabc");
        assert!(
            lzf(&[(1 << 5), 5], 10).is_err(),
            "pointing before the start"
        );
    }

    #[test]
    fn layers_groups_and_settings_come_in() {
        let xml = r#"<?xml version="1.0"?><DOC><IMAGE name="Doc" width="128" height="96" colorspacename="RGBA"><layers>
<layer name="Ink &amp; line" filename="layer3" nodetype="paintlayer" opacity="128" compositeop="multiply" visible="1" x="0" y="0" colorspacename="RGBA"/>
<layer name="Colours" filename="layer4" nodetype="grouplayer" opacity="255" visible="0"><layers>
<layer name="Flat" filename="layer2" nodetype="paintlayer" opacity="255" compositeop="normal" visible="1" x="10" y="5" colorspacename="RGBA"/>
<layer name="Vector" filename="layer5" nodetype="shapelayer" visible="1"/>
</layers></layer>
</layers></IMAGE></DOC>"#;
        let file = kra(
            xml,
            &[
                (
                    "Doc/layers/layer3",
                    layer_data(&[((0, 0), [0, 0, 255, 255])], true),
                ),
                (
                    "Doc/layers/layer2",
                    layer_data(&[((64, 64), [255, 0, 0, 255])], false),
                ),
            ],
        );
        let r = read_kra(&file).unwrap();
        assert_eq!((r.width, r.height), (128, 96));
        // bottom up: Flat, then Ink
        assert_eq!(
            r.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Flat", "Ink & line"]
        );
        let ink = &r.layers[1];
        assert_eq!(ink.blend, "multiply");
        assert!((ink.opacity - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(
            &ink.rgba[..4],
            &[255, 0, 0, 255],
            "red, from the B, G, R, A planes"
        );
        assert_eq!(
            ink.rgba[(64 * 128) as usize * 4 + 3],
            0,
            "past its tile: clear"
        );
        let flat = &r.layers[0];
        assert_eq!(flat.group, 1);
        assert_eq!(r.groups[0].name, "Colours");
        assert!(!r.groups[0].visible);
        // its tile at (64, 64) shifted by (10, 5): blue from (74, 69)
        let at = |x: usize, y: usize| &flat.rgba[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
        assert_eq!(at(74, 69), &[0, 0, 255, 255]);
        assert_eq!(at(73, 69)[3], 0);
        assert!(r.notes.iter().any(|n| n.contains("Vector")));
    }

    #[test]
    fn unreadable_layers_fall_back_to_the_merged_picture() {
        let xml = r#"<DOC><IMAGE name="D" width="4" height="2"><layers>
<layer name="Deep" filename="layer2" nodetype="paintlayer" colorspacename="CMYKA"/></layers></IMAGE></DOC>"#;
        let mut png_bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png_bytes, 4, 2);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&[9u8; 32])
                .unwrap();
        }
        let r = read_kra(&kra(xml, &[("mergedimage.png", png_bytes)])).unwrap();
        assert_eq!(r.layers.len(), 1);
        assert_eq!(r.layers[0].rgba, vec![9u8; 32]);
        assert!(r.notes.iter().any(|n| n.contains("CMYKA")));
        assert!(read_kra(b"not a zip").is_err());
    }

    #[test]
    fn a_layer_with_masks_stays_in_its_group_and_default_pixels_fill() {
        let xml = r#"<DOC><IMAGE name="D" width="64" height="64"><layers>
<layer name="Top" filename="layer5" nodetype="paintlayer" colorspacename="RGBA"/>
<layer name="G" filename="layer4" nodetype="grouplayer"><layers>
<layer name="A" filename="layer3" nodetype="paintlayer" colorspacename="RGBA"><masks><mask name="m" nodetype="transparencymask"/></masks></layer>
<layer name="B" filename="layer2" nodetype="paintlayer" colorspacename="RGBA"/>
</layers></layer>
<layer name="Background" filename="layer1" nodetype="paintlayer" colorspacename="RGBA"/>
</layers></IMAGE></DOC>"#;
        let none = b"VERSION 2\nTILEWIDTH 64\nTILEHEIGHT 64\nPIXELSIZE 4\nDATA 0\n".to_vec();
        let file = kra(
            xml,
            &[
                ("D/layers/layer5", none.clone()),
                ("D/layers/layer3", none.clone()),
                ("D/layers/layer2", none.clone()),
                ("D/layers/layer1", none),
                // white, B G R A
                ("D/layers/layer1.defaultpixel", vec![255, 255, 255, 255]),
            ],
        );
        let r = read_kra(&file).unwrap();
        let g: Vec<(&str, usize)> = r
            .layers
            .iter()
            .map(|l| (l.name.as_str(), l.group))
            .collect();
        assert_eq!(g, [("Background", 0), ("B", 1), ("A", 1), ("Top", 0)]);
        assert_eq!(
            &r.layers[0].rgba[..4],
            &[255, 255, 255, 255],
            "a white background"
        );
        assert_eq!(r.layers[1].rgba[3], 0);
        // a tile whose size is past the file's end: refused, no panic
        let bad = b"VERSION 2\nTILEWIDTH 64\nTILEHEIGHT 64\nPIXELSIZE 4\nDATA 1\n0,0,LZF,18446744073709551615\n".to_vec();
        assert!(
            read_tiles(&bad, (64, 64), (0, 0), 4, &[0; 4], &|p| Space::Bgra8
                .rgba(p, false))
            .is_err()
        );
    }

    fn fixture(name: &str) -> ReadPsd {
        let path = format!("{}/tests/kra/{name}", env!("CARGO_MANIFEST_DIR"));
        read_kra(&std::fs::read(path).unwrap()).expect(name)
    }

    fn px(r: &ReadPsd, layer: usize, x: usize, y: usize) -> [u8; 4] {
        let o = (y * r.width as usize + x) * 4;
        r.layers[layer].rgba[o..o + 4].try_into().unwrap()
    }

    #[test]
    fn a_krita_file_reads_as_the_psd_krita_saved_of_it() {
        // (tests/kra/krita-*.kra: saved by Krita 6.0.5, their colour profiles taken out;
        // tests/psd/krita-fixture.psd is the same document as Krita exports it)
        let k = fixture("krita-fixture.kra");
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/psd/krita-fixture.psd");
        let p = crate::psd_read::read_psd(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((k.width, k.height), (p.width, p.height));
        assert_eq!(k.groups, p.groups);
        assert_eq!(k.layers.len(), p.layers.len());
        for (a, b) in k.layers.iter().zip(&p.layers) {
            assert_eq!(
                (&a.name, &a.blend, a.visible, a.clip, a.group),
                (&b.name, &b.blend, b.visible, b.clip, b.group)
            );
            assert!((a.opacity - b.opacity).abs() < 0.01, "{}", a.name);
            assert!(a.rgba == b.rgba, "{}'s pixels", a.name);
            assert_eq!(a.mask, b.mask, "{}'s mask", a.name);
        }
        assert!(k.layers[3].mask.is_some(), "Green's transparency mask");
    }

    #[test]
    fn inherit_alpha_clips_offsets_shift_and_vectors_are_noted() {
        let r = fixture("krita-two.kra");
        let names: Vec<&str> = r.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Base", "Shape", "Ink", "Moved"]);
        assert!(r.layers[2].clip && !r.layers[1].clip);
        // a 4 × 4 green square moved to (30, 20)
        assert_eq!(px(&r, 3, 30, 20), [0, 255, 0, 255]);
        assert_eq!(px(&r, 3, 29, 20)[3], 0);
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("“Vector” is a vector layer"))
        );
    }

    #[test]
    fn float_and_16_bit_layers_come_in_as_krita_shows_them() {
        // 0.5 light (linear) is sRGB's 188, as Krita's merged picture shows
        assert_eq!(px(&fixture("krita-f32.kra"), 0, 8, 8), [255, 188, 0, 255]);
        assert_eq!(px(&fixture("krita-f16.kra"), 0, 8, 8), [255, 188, 0, 255]);
        assert_eq!(
            px(&fixture("krita-grey16.kra"), 0, 8, 8),
            [188, 188, 188, 255]
        );
        assert_eq!(px(&fixture("krita-f32.kra"), 0, 0, 0), [255, 255, 255, 255]);
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0x3800), 0.5);
        assert_eq!(half(0xc000), -2.0);
    }

    #[test]
    fn a_cmyk_document_comes_in_as_its_merged_picture() {
        let r = fixture("krita-cmyk.kra");
        assert_eq!(r.layers.len(), 1);
        assert!(r.notes.iter().any(|n| n.contains("CMYK")));
    }

    #[test]
    fn layer_styles_come_in_as_the_psd_krita_saved_has_them() {
        // the same layer style (shadow, stroke, glow, colour overlay), from the .kra's
        // layerstyles.asl and from the PSD's lfx2
        let k = fixture("krita-fx.kra");
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/psd/krita-fx.psd");
        let p = crate::psd_read::read_psd(&std::fs::read(path).unwrap()).unwrap();
        let ks = k.layers[1].style.as_ref().expect("the .kra's style");
        assert_eq!(Some(ks), p.layers[1].style.as_ref());
        assert_eq!(ks["shadow"]["colour"], "#ff0000");
        assert_eq!(ks["shadow"]["angle"], 135.0);
        assert_eq!(ks["stroke"]["size"], 3.0);
        assert_eq!(ks["colourOverlay"]["colour"], "#008000");
        assert!(k.layers[0].style.is_none());
    }
}
