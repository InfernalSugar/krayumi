//! GIMP and Krita brushes (S18-T26):
//!
//! - `.gbr` (versions 1 and 2): a header, a name and a grey (how much each pixel paints) or
//!   RGBA (its alpha paints) picture: a picture tip, spaced as the file says;
//! - `.vbr`: a generated brush, text (a shape, radius, hardness, aspect, angle): a round one is
//!   the round tip with those settings, a square or a diamond drawn as a picture tip;
//! - `.kpp`: a Krita preset, a PNG whose `preset` text is its settings as XML (its tip an auto
//!   brush or a picture it names, which a newer preset carries in itself); its size, spacing,
//!   hardness and whether pressure sizes it or makes it darker come with it;
//! - `.bundle`: a zip of presets (`paintoppresets/`) and the pictures they name (`brushes/`).
//!
//! The formats as ProCraft reads them (github.com/bearcraft-studios/procraft,
//! `crates/engine/src/{gbr,krita}.rs`, MIT OR Apache-2.0); this reader is Krayumi's own.

use serde_json::{Map, json};

use super::import::{Grey, Imported};

/// The largest tip side read.
const MOST_SIDE: u32 = 5000;

/// A `.gbr`: its name, picture and spacing (a share of its width between stamps).
pub fn gbr(b: &[u8]) -> Option<(String, Grey, f32)> {
    let u32_at = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    let version = u32_at(4)?;
    let (w, h, depth) = (u32_at(8)?, u32_at(12)?, u32_at(16)?);
    if !(1..=2).contains(&version)
        || w == 0
        || h == 0
        || w > MOST_SIDE
        || h > MOST_SIDE
        || !matches!(depth, 1 | 4)
    {
        return None;
    }
    let (name_at, spacing) = if version == 2 {
        if b.get(20..24)? != b"GIMP" {
            return None;
        }
        (28, u32_at(24)? as f32 / 100.0)
    } else {
        (20, 0.25)
    };
    let name = String::from_utf8_lossy(b.get(name_at..header)?)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    let n = (w * h) as usize;
    let px = b.get(header..header + n * depth as usize)?;
    let px: Vec<u8> = if depth == 1 {
        px.to_vec()
    } else {
        px.chunks(4).map(|p| p[3]).collect()
    };
    Some((name, Grey { w, h, px }, spacing.clamp(0.01, 10.0)))
}

/// A `.vbr`: its name and settings (a round one), or a picture tip (a square or diamond).
pub fn vbr(text: &str, file: &str) -> Option<Imported> {
    let mut lines = text.lines().map(str::trim);
    if lines.next()? != "GIMP-VBR" {
        return None;
    }
    let version = lines.next()?;
    let name = lines.next()?.chars().take(40).collect::<String>();
    let shape = match version {
        "1.0" => "circle",
        "1.5" => lines.next()?,
        _ => return None,
    };
    let num = |l: Option<&str>| l?.parse::<f32>().ok().filter(|v| v.is_finite());
    let spacing = num(lines.next())? / 100.0;
    let radius = num(lines.next())?;
    if version == "1.5" {
        num(lines.next())?; // spikes
    }
    let (hardness, aspect, angle) = (num(lines.next())?, num(lines.next())?, num(lines.next())?);
    let mut t = Map::new();
    let mut put = |k: &str, v: f64| {
        t.insert(k.into(), json!((v * 1e4).round() / 1e4));
    };
    put("size", (radius as f64 * 2.0).clamp(0.5, 120.0));
    put("spacing", (0.5 / spacing.max(0.01) as f64).clamp(0.5, 10.0));
    put("hardness", hardness.clamp(0.0, 1.0) as f64);
    let tip = match shape {
        "circle" => {
            put("roundness", aspect.clamp(1.0, 10.0) as f64);
            put("angle", (angle as f64).rem_euclid(180.0));
            None
        }
        "square" | "diamond" => Some(drawn(shape == "diamond", hardness, aspect, angle)),
        _ => return None,
    };
    Some(Imported {
        name: if name.is_empty() { file.into() } else { name },
        tip,
        settings: Some(super::procreate::Settings {
            tweaks: t,
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// A square or a diamond as GIMP generates them: solid to `hardness` of the way out, fading
/// to its edge, `aspect` times as wide as tall, turned `angle` degrees.
fn drawn(diamond: bool, hardness: f32, aspect: f32, angle: f32) -> Grey {
    let s = 64u32;
    let (cs, sn) = (angle.to_radians().cos(), angle.to_radians().sin());
    let aspect = aspect.clamp(1.0, 20.0);
    let hard = hardness.clamp(0.0, 0.999);
    let mut px = vec![0u8; (s * s) as usize];
    for y in 0..s {
        for x in 0..s {
            let (dx, dy) = (
                (x as f32 + 0.5) / s as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / s as f32 * 2.0 - 1.0,
            );
            let (u, v) = (dx * cs + dy * sn, (-dx * sn + dy * cs) * aspect);
            let d = if diamond {
                u.abs() + v.abs()
            } else {
                u.abs().max(v.abs())
            };
            let k = if d <= hard {
                1.0
            } else {
                (1.0 - (d - hard) / (1.0 - hard)).clamp(0.0, 1.0)
            };
            px[(y * s + x) as usize] = (k * 255.0).round() as u8;
        }
    }
    Grey { w: s, h: s, px }
}

// ---- Krita ----

/// The text chunks of a PNG (tEXt, zTXt, iTXt), by keyword.
fn png_texts(png: &[u8]) -> Vec<(String, String)> {
    let Ok(r) = png::Decoder::new(std::io::Cursor::new(png)).read_info() else {
        return Vec::new();
    };
    let i = r.info();
    let mut out: Vec<(String, String)> = i
        .uncompressed_latin1_text
        .iter()
        .map(|t| (t.keyword.clone(), t.text.clone()))
        .collect();
    for z in &i.compressed_latin1_text {
        if let Ok(t) = z.get_text() {
            out.push((z.keyword.clone(), t));
        }
    }
    for z in &i.utf8_text {
        if let Ok(t) = z.get_text() {
            out.push((z.keyword.clone(), t));
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Attribute `name` of the first tag `<tag …>` in `xml`.
fn attr(xml: &str, tag: &str, name: &str) -> Option<String> {
    let at = xml.find(&format!("<{tag}"))?;
    let end = at + xml[at..].find('>')?;
    let head = &xml[at..end];
    let key = format!(" {name}=\"");
    let i = head.find(&key)? + key.len();
    let j = i + head[i..].find('"')?;
    Some(unescape(&head[i..j]))
}

/// A preset's `<param name="…">` value (its CDATA, or text).
fn param(xml: &str, name: &str) -> Option<String> {
    let key = format!("name=\"{name}\"");
    let mut from = 0;
    while let Some(k) = xml[from..].find(&key) {
        let at = from + k;
        let open = xml[..at].rfind('<')?;
        if xml[open..].starts_with("<param") {
            let start = at + xml[at..].find('>')? + 1;
            let end = start + xml[start..].find("</param>")?;
            let v = xml[start..end].trim();
            let v = v
                .strip_prefix("<![CDATA[")
                .and_then(|v| v.strip_suffix("]]>"))
                .map_or_else(|| unescape(v), str::to_owned);
            return Some(v);
        }
        from = at + key.len();
    }
    None
}

fn num(s: Option<String>) -> Option<f64> {
    s?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Base64 (a preset's own pictures), whitespace left out.
fn base64(text: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        let mut k = 0;
        for &c in chunk {
            if c == b'=' {
                break;
            }
            n = (n << 6) | val(c)? as u32;
            k += 1;
        }
        n <<= 6 * (4 - k);
        let b = n.to_be_bytes();
        out.extend(&b[1..k.max(1)]);
    }
    Some(out)
}

/// A picture a preset names, as a tip: a GIMP brush, or a PNG (dark paints, or its alpha).
fn tip_of(file: &str, bytes: &[u8]) -> Option<Grey> {
    let lower = file.to_lowercase();
    if lower.ends_with(".gbr") {
        return gbr(bytes).map(|(_, g, _)| g);
    }
    if lower.ends_with(".png") {
        // (dark paints, or its opacity where it has any)
        let img = image_rgba(bytes)?;
        return Some(super::import::grey_of(&img.0, img.1, img.2, false));
    }
    None
}

fn image_rgba(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba if info.bit_depth == png::BitDepth::Eight => px.to_vec(),
        png::ColorType::Rgb if info.bit_depth == png::BitDepth::Eight => {
            px.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
        png::ColorType::GrayscaleAlpha if info.bit_depth == png::BitDepth::Eight => px
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale if info.bit_depth == png::BitDepth::Eight => {
            px.iter().flat_map(|&v| [v, v, v, 255]).collect()
        }
        _ => return None,
    };
    Some((rgba, w, h))
}

/// A Krita preset (`.kpp`): its name, tip and settings. `file` finds a picture it names (a
/// bundle's `brushes/`), when the preset doesn't carry it.
pub fn kpp(
    bytes: &[u8],
    fallback: &str,
    file: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<Imported> {
    let xml = png_texts(bytes).into_iter().find(|(k, _)| k == "preset")?.1;
    let name = attr(&xml, "Preset", "name").unwrap_or_else(|| fallback.into());
    let def = param(&xml, "brush_definition")?;
    let kind = attr(&def, "Brush", "type").unwrap_or_default();
    let mut t = Map::new();
    let mut put = |k: &str, v: f64| {
        if v.is_finite() {
            t.insert(k.into(), json!((v * 1e4).round() / 1e4));
        }
    };
    if let Some(s) = num(attr(&def, "Brush", "spacing")).filter(|s| *s > 0.0) {
        put("spacing", (0.5 / s.max(0.01)).clamp(0.5, 10.0));
    }
    let mut tip = None;
    match kind.as_str() {
        "auto_brush" => {
            let d = num(attr(&def, "MaskGenerator", "diameter")).unwrap_or(20.0);
            put("size", d.clamp(0.5, 120.0));
            let fade = num(attr(&def, "MaskGenerator", "hfade")).unwrap_or(0.5);
            put("hardness", (1.0 - fade).clamp(0.0, 1.0));
            let ratio = num(attr(&def, "MaskGenerator", "ratio")).unwrap_or(1.0);
            put("roundness", (1.0 / ratio.max(0.1)).clamp(1.0, 10.0));
        }
        _ => {
            // a picture: the preset's own copy (newer ones carry it), else the bundle's
            let f = attr(&def, "Brush", "filename").unwrap_or_default();
            let short = f.rsplit(['/', '\\']).next().unwrap_or(&f).to_string();
            let own = xml.find(&format!("filename=\"{short}\"")).and_then(|at| {
                let open = xml[..at].rfind("<resource")?;
                let start = open + xml[open..].find('>')? + 1;
                let end = start + xml[start..].find("</resource>")?;
                base64(&xml[start..end])
            });
            let bytes = own.or_else(|| file(&short));
            tip = bytes
                .and_then(|b| tip_of(&short, &b))
                .map(|g| super::import::shrink(g, 256));
            let scale = num(attr(&def, "Brush", "scale")).unwrap_or(1.0);
            if let Some(g) = &tip {
                put("size", (g.w.max(g.h) as f64 * scale).clamp(0.5, 120.0));
            }
        }
    }
    // pressure: size and opacity follow it where the preset says
    let on = |k: &str| param(&xml, k).is_some_and(|v| v.trim() == "true");
    if on("PressureSize") {
        put("pressureSize", 1.0);
    }
    if on("PressureOpacity") {
        put("pressureOpacity", 1.0);
    }
    if let Some(o) = num(param(&xml, "OpacityValue")) {
        put("opacity", o.clamp(0.0, 1.0));
    }
    Some(Imported {
        name: name.chars().take(40).collect(),
        tip,
        settings: Some(super::procreate::Settings {
            tweaks: t,
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// A Krita bundle: its presets, each with the pictures it names from `brushes/`.
pub fn bundle(entries: &[(String, Vec<u8>)]) -> Vec<Imported> {
    let find = |f: &str| {
        entries
            .iter()
            .find(|(n, _)| n.starts_with("brushes/") && n.rsplit('/').next() == Some(f))
            .map(|(_, b)| b.clone())
    };
    entries
        .iter()
        .filter(|(n, _)| n.starts_with("paintoppresets/") && n.to_lowercase().ends_with(".kpp"))
        .filter_map(|(n, b)| {
            let stem = n.rsplit('/').next().unwrap_or(n).trim_end_matches(".kpp");
            kpp(b, stem, &find)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gbr_v2(name: &str, w: u32, h: u32, px: &[u8], spacing: u32) -> Vec<u8> {
        let header = 28 + name.len() as u32 + 1;
        let mut b = Vec::new();
        for v in [header, 2, w, h, 1] {
            b.extend(v.to_be_bytes());
        }
        b.extend(b"GIMP");
        b.extend(spacing.to_be_bytes());
        b.extend(name.as_bytes());
        b.push(0);
        b.extend(px);
        b
    }

    fn png_with_preset(xml: &str) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, 2, 2);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.add_itxt_chunk("preset".into(), xml.into()).unwrap();
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[255; 16]).unwrap();
        }
        out
    }

    /// S18-T26: a GIMP brush comes in with its picture and spacing; a generated one with
    /// its size and hardness (a square drawn as a picture).
    #[test]
    fn gimp_brushes_come_in() {
        let (name, g, spacing) = gbr(&gbr_v2("Chalk", 2, 2, &[0, 255, 128, 64], 40)).unwrap();
        assert_eq!((name.as_str(), g.w, g.h), ("Chalk", 2, 2));
        assert_eq!(g.px, vec![0, 255, 128, 64]);
        assert!((spacing - 0.4).abs() < 1e-6);
        assert!(gbr(b"nope").is_none());
        let round = vbr("GIMP-VBR\n1.0\nSoft\n10.0\n12.0\n0.5\n1.0\n0.0\n", "x").unwrap();
        let t = &round.settings.unwrap().tweaks;
        assert_eq!(t["size"].as_f64(), Some(24.0));
        assert_eq!(t["hardness"].as_f64(), Some(0.5));
        assert!(round.tip.is_none());
        let square = vbr(
            "GIMP-VBR\n1.5\nBlock\nsquare\n10.0\n12.0\n2\n0.9\n1.0\n0.0\n",
            "x",
        )
        .unwrap();
        let tip = square.tip.unwrap();
        assert_eq!(tip.px[32 * 64 + 32], 255);
        assert_eq!(tip.px[4 * 64 + 4], 255, "a square fills toward its corners");
    }

    /// S18-T26: a Krita preset comes in with its size, spacing, hardness and pressure; a
    /// bundle's presets with the pictures they name.
    #[test]
    fn krita_presets_and_bundles_come_in() {
        let auto = png_with_preset(
            r#"<Preset paintopid="paintbrush" name="Soft Round"><param type="string" name="brush_definition"><![CDATA[<Brush type="auto_brush" spacing="0.1"><MaskGenerator diameter="40" ratio="1" hfade="0.3" vfade="0.3" type="circle"/></Brush>]]></param><param type="string" name="PressureSize"><![CDATA[true]]></param></Preset>"#,
        );
        let b = kpp(&auto, "x", &|_| None).unwrap();
        assert_eq!(b.name, "Soft Round");
        let t = b.settings.as_ref().unwrap().tweaks.clone();
        assert_eq!(t["size"].as_f64(), Some(40.0));
        assert_eq!(t["spacing"].as_f64(), Some(5.0));
        assert!((t["hardness"].as_f64().unwrap() - 0.7).abs() < 1e-6);
        assert_eq!(t["pressureSize"].as_f64(), Some(1.0));
        let pic = png_with_preset(
            r#"<Preset name="Charcoal"><param type="string" name="brush_definition"><![CDATA[<Brush type="gbr_brush" filename="charcoal.gbr" spacing="0.25" scale="2"/>]]></param></Preset>"#,
        );
        let entries = vec![
            ("paintoppresets/Charcoal.kpp".to_string(), pic),
            (
                "brushes/charcoal.gbr".to_string(),
                gbr_v2("charcoal", 3, 3, &[255; 9], 25),
            ),
        ];
        let list = bundle(&entries);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].tip.as_ref().map(|g| g.w), Some(3));
        assert_eq!(
            list[0].settings.as_ref().unwrap().tweaks["size"].as_f64(),
            Some(6.0)
        );
    }
}
