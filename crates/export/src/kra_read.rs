//! Reading Krita files (.kra) into layers a canvas can take, as [`super::psd_read`] does for
//! Photoshop's: a .kra is a zip with `maindoc.xml` (the layers: names, opacity, blend,
//! visibility, offset, groups) and each paint layer's pixels in Krita's tiled format (64 ×
//! 64 tiles, each LZF-compressed, its channels one after another). 8-bit RGBA paint layers
//! come in as they are; anything else (other colour depths, vector and filter layers,
//! masks…) is listed in `notes`, and a file whose layers can't be read comes in as its
//! merged picture (`mergedimage.png`). Written from Krita's published file layout, not from
//! Krita's code.

use std::io::{Cursor, Read};

use super::psd_read::{ReadGroup, ReadLayer, ReadPsd, SIDE_MAX};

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
    /// groups it's in, outermost first (their tags)
    depth: usize,
    group: Option<usize>,
}

/// The `<layer …>` tags in document order with the group each is in.
fn nodes(xml: &str) -> (Vec<Node>, Vec<String>) {
    let mut out = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    // open <layer> tags: the group's index into `groups`, or None for a layer that isn't one
    // (a layer with masks is closed by its own </layer>)
    let mut open: Vec<Option<usize>> = Vec::new();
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
            let groups_open: Vec<usize> = open.iter().flatten().copied().collect();
            let group = groups_open.last().copied();
            let depth = groups_open.len();
            let is_group = attr(tag, "nodetype").as_deref() == Some("grouplayer");
            out.push(Node {
                tag: tag.to_string(),
                depth,
                group,
            });
            if !self_closing {
                if is_group {
                    groups.push(tag.to_string());
                    open.push(Some(groups.len() - 1));
                } else {
                    open.push(None);
                }
            }
        } else if tag == "</layer>" {
            open.pop();
        }
    }
    (out, groups)
}

/// A paint layer's pixels (Krita's tiled data) onto a canvas-size RGBA picture, its tiles
/// shifted by the layer's offset.
fn paint_tiles(
    data: &[u8],
    (w, h): (u32, u32),
    (ox, oy): (i64, i64),
    default: [u8; 4],
) -> R<Vec<u8>> {
    // (where no tile is stored the layer is its default pixel, B, G, R, A: most often
    // clear, but a white Background is white everywhere)
    let px0 = [default[2], default[1], default[0], default[3]];
    let mut rgba: Vec<u8> = if px0 == [0; 4] {
        vec![0u8; (w * h * 4) as usize]
    } else {
        px0.repeat((w * h) as usize)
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
    let mut px = 4usize;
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
    if px != 4 || tw == 0 || th == 0 || tw > 1024 || th > 1024 {
        return Err("not 8-bit RGBA".into());
    }
    let size = tw * th * px;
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
        // planar: every pixel's blue, then green, red, alpha
        let plane = tw * th;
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
                let o = ((cy as u32 * w + cx as u32) * 4) as usize;
                rgba[o] = raw[2 * plane + k];
                rgba[o + 1] = raw[plane + k];
                rgba[o + 2] = raw[k];
                rgba[o + 3] = raw[3 * plane + k];
            }
        }
    }
    Ok(rgba)
}

/// A PNG (as `mergedimage.png`) as RGBA.
fn png_rgba(bytes: &[u8]) -> R<(u32, u32, Vec<u8>)> {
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
    let (nodes, group_tags) = nodes(&xml);
    let mut groups: Vec<ReadGroup> = group_tags
        .iter()
        .map(|t| ReadGroup {
            name: attr(t, "name").unwrap_or_else(|| "Group".into()),
            opacity: attr(t, "opacity")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(255.0)
                / 255.0,
            visible: attr(t, "visible").as_deref() != Some("0"),
        })
        .collect();
    let mut layers: Vec<ReadLayer> = Vec::new();
    let mut nested = false;
    for n in &nodes {
        let kind = attr(&n.tag, "nodetype").unwrap_or_default();
        let name = attr(&n.tag, "name").unwrap_or_else(|| "Layer".into());
        if kind == "grouplayer" {
            nested |= n.depth > 0;
            continue;
        }
        if kind != "paintlayer" {
            notes.push(format!("“{name}” ({kind}) isn't a paint layer: left out"));
            continue;
        }
        let space = attr(&n.tag, "colorspacename").unwrap_or_default();
        if space != "RGBA" {
            notes.push(format!("“{name}” is {space}, not 8-bit colour: left out"));
            continue;
        }
        let file = attr(&n.tag, "filename").unwrap_or_default();
        let Some(data) = read(&format!("{doc}/layers/{file}")) else {
            notes.push(format!("“{name}” has no pixels in the file: left out"));
            continue;
        };
        let off = (
            attr(&n.tag, "x").and_then(|v| v.parse().ok()).unwrap_or(0),
            attr(&n.tag, "y").and_then(|v| v.parse().ok()).unwrap_or(0),
        );
        let default = read(&format!("{doc}/layers/{file}.defaultpixel"))
            .and_then(|d| d.get(..4).map(|b| [b[0], b[1], b[2], b[3]]))
            .unwrap_or([0; 4]);
        let rgba = match paint_tiles(&data, (w, h), off, default) {
            Ok(p) => p,
            Err(e) => {
                notes.push(format!("“{name}” couldn't be read ({e}): left out"));
                continue;
            }
        };
        let op = attr(&n.tag, "compositeop").unwrap_or_else(|| "normal".into());
        let blend = blend_of(&op).unwrap_or_else(|| {
            notes.push(format!(
                "“{name}”: Krita's “{op}” blending is shown as Normal"
            ));
            "normal"
        });
        layers.push(ReadLayer {
            name,
            rgba,
            opacity: attr(&n.tag, "opacity")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(255.0)
                / 255.0,
            blend: blend.into(),
            visible: attr(&n.tag, "visible").as_deref() != Some("0"),
            clip: false,
            mask: None,
            // (a canvas's groups don't nest: a layer goes in its innermost group)
            group: n.group.map_or(0, |g| g + 1),
        });
    }
    if nested {
        notes.push("Groups inside groups were flattened to one level".into());
    }
    // (maindoc lists the top layer first; a canvas keeps them bottom up)
    layers.reverse();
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
        });
    }
    Ok(ReadPsd {
        width: w,
        height: h,
        layers,
        groups,
        notes,
    })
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
<layer name="Deep" filename="layer2" nodetype="paintlayer" colorspacename="RGBA16"/></layers></IMAGE></DOC>"#;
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
        assert!(r.notes.iter().any(|n| n.contains("RGBA16")));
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
        assert!(paint_tiles(&bad, (64, 64), (0, 0), [0; 4]).is_err());
    }
}
