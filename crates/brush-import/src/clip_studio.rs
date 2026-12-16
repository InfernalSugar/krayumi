//! Clip Studio Paint's brushes: `.sut` (one sub tool) and `.sutg` (a group of them).
//!
//! A `.sut` is an SQLite database (read by `krayumi-sqlite-read`):
//! - `Node`: the brushes, by `NodeName`; `NodeVariantID` names the row of `Variant` holding
//!   its current settings;
//! - `Variant`: one column per setting (the columns differ between Clip Studio versions, so
//!   each is looked for by name and left out when missing): `BrushSize` (px), `Opacity`
//!   (0–100), `BrushInterval` (spacing, % of the tip), `BrushHardness` (0–100),
//!   `BrushRotation` (degrees);
//! - `MaterialFile`: the tip and texture pictures, as PNGs inside each row's `FileData` (a
//!   tar of the material, sometimes in Clip Studio's own container). A picture Clip Studio
//!   keeps encrypted can't be read: that brush comes in round, marked "approx.".
//!
//! Its pressure, tilt and speed settings are binary blobs (the `*Effector` columns) whose
//! layout isn't published: an imported brush gets a usual pen's pressure on size.
//!
//! A `.sutg`'s layout isn't published either: it's read as what it holds (one SQLite
//! database with several brushes, or a zip or tar of `.sut` files).
//!
//! Brush data only ever comes from the person's own files: none is shipped.

use krayumi_sqlite_read::{Db, Table, Value};
use serde_json::{Map, json};

use crate::import::{Grey, Imported, MAX_TIP, decode, grey_of, shrink};

type R<T> = Result<T, String>;

/// The most brushes read from one database (a guard: a group holds tens).
const MAX_BRUSHES: usize = 200;

/// A `.sut`'s brushes (or a `.sutg`'s: any database, zip or tar of them).
pub fn read(bytes: &[u8], file_stem: &str) -> R<Vec<Imported>> {
    if bytes.starts_with(b"SQLite format 3\0") {
        return read_db(bytes, file_stem);
    }
    let inner: Vec<Vec<u8>> = if bytes.starts_with(b"PK\x03\x04") {
        crate::import::zip_entries(bytes)?
            .iter()
            .filter_map(|e| crate::import::unzip(bytes, e).ok())
            .filter(|b| b.starts_with(b"SQLite format 3\0"))
            .collect()
    } else {
        tar_files(bytes)
            .into_iter()
            .filter(|(_, b)| b.starts_with(b"SQLite format 3\0"))
            .map(|(_, b)| b.to_vec())
            .collect()
    };
    if inner.is_empty() {
        return Err("not a Clip Studio brush file this app can read".into());
    }
    let mut out = Vec::new();
    for db in &inner {
        out.extend(read_db(db, file_stem)?);
        if out.len() >= MAX_BRUSHES {
            break;
        }
    }
    Ok(out)
}

fn read_db(bytes: &[u8], file_stem: &str) -> R<Vec<Imported>> {
    let db = Db::open(bytes)?;
    let nodes = db
        .table("Node")?
        .ok_or("not a Clip Studio brush (no Node table)")?;
    let variants = db
        .table("Variant")?
        .ok_or("not a Clip Studio brush (no Variant table)")?;
    let materials = db.table("MaterialFile")?.unwrap_or_default();
    let pictures = material_pictures(&materials);
    let mut out = Vec::new();
    for node in &nodes.rows {
        let Some(vid) = nodes.get(node, "NodeVariantID").int().filter(|v| *v != 0) else {
            // (a group's folder, or a tool that isn't a brush)
            continue;
        };
        let Some(v) = variants
            .rows
            .iter()
            .find(|r| variants.get(r, "VariantID").int() == Some(vid))
        else {
            continue;
        };
        let name = nodes
            .get(node, "NodeName")
            .text()
            .map(|n| n.trim().chars().take(40).collect::<String>())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("{file_stem} {}", out.len() + 1));
        out.push(brush(name, &variants, v, &pictures));
        if out.len() >= MAX_BRUSHES {
            break;
        }
    }
    if out.is_empty() {
        return Err("no brushes inside".into());
    }
    Ok(out)
}

/// The settings of one Variant row, onto ours.
pub fn settings(t: &Table, v: &[Value]) -> Map<String, serde_json::Value> {
    let num = |k: &str| t.get(v, k).real().filter(|x| x.is_finite());
    let mut m = Map::new();
    let mut put = |k: &str, x: f64| {
        m.insert(k.into(), json!((x * 1e4).round() / 1e4));
    };
    if let Some(s) = num("BrushSize").filter(|s| *s > 0.0) {
        put("size", s.clamp(0.5, 120.0));
    }
    if let Some(o) = num("Opacity") {
        // (0–100; a few versions keep 0–1)
        let o = if o > 1.0 { o / 100.0 } else { o };
        put("opacity", o.clamp(0.02, 1.0));
    }
    if let Some(i) = num("BrushInterval").filter(|i| *i > 0.0) {
        // the gap between dabs, as a share of the tip → dabs per radius
        let share = if i > 1.0 { i / 100.0 } else { i };
        put("spacing", (0.5 / share.max(0.01)).clamp(0.5, 10.0));
    }
    if let Some(h) = num("BrushHardness") {
        let h = if h > 1.0 { h / 100.0 } else { h };
        put("hardness", h.clamp(0.0, 1.0));
    }
    if let Some(a) = num("BrushRotation") {
        put("angle", a.rem_euclid(180.0));
    }
    // (a usual pen's: the effectors' own curves aren't read)
    put("pressureSize", 0.6);
    m
}

fn brush(name: String, t: &Table, v: &[Value], pics: &[(i64, Grey)]) -> Imported {
    let mut tweaks = settings(t, v);
    // the texture: a material the variant names in a texture column
    let texture_id = t
        .columns
        .iter()
        .filter(|c| c.to_lowercase().contains("texture"))
        .filter_map(|c| t.get(v, c).int())
        .find(|id| *id > 0 && pics.iter().any(|(p, _)| p == id));
    let grain = texture_id.and_then(|id| pics.iter().find(|(p, _)| *p == id).map(|(_, g)| g));
    let tip = pics
        .iter()
        .find(|(p, _)| Some(*p) != texture_id)
        .map(|(_, g)| g.clone());
    // a tip that isn't there to read (kept encrypted): round, and said so
    let approximate = tip.is_none() && has_unreadable_material(t, v);
    if tip.is_some() {
        // (a picture tip stamps its own edges)
        tweaks.remove("hardness");
    }
    Imported {
        name: if approximate {
            format!("{} (approx.)", name.chars().take(30).collect::<String>())
        } else {
            name
        },
        tip,
        grain: grain.cloned(),
        settings: Some(crate::procreate::Settings {
            tweaks,
            grain_strength: grain.map(|_| 0.8),
            ..Default::default()
        }),
        approximate,
        ..Default::default()
    }
}

/// Whether the brush names a picture tip (its pattern columns hold something) that isn't
/// one we could read.
fn has_unreadable_material(t: &Table, v: &[Value]) -> bool {
    t.columns
        .iter()
        .filter(|c| c.to_lowercase().contains("pattern"))
        .any(|c| match t.get(v, c) {
            Value::Blob(b) => b.iter().any(|x| *x != 0),
            Value::Int(i) => *i > 0,
            _ => false,
        })
}

/// Each material's picture (`_PW_ID`, its biggest PNG), for those holding a readable one.
fn material_pictures(t: &Table) -> Vec<(i64, Grey)> {
    t.rows
        .iter()
        .filter_map(|r| {
            let id = t.get(r, "_PW_ID").int()?;
            let data = t.get(r, "FileData").bytes()?;
            let png = pngs_in(data).into_iter().max_by_key(|p| p.len())?;
            let (rgba, w, h) = decode(png).ok()?;
            Some((id, shrink(grey_of(&rgba, w, h, false), MAX_TIP)))
        })
        .collect()
}

/// The whole PNG files inside `b` (a tar, a container), found by their signature and
/// walked chunk by chunk to their end.
pub fn pngs_in(b: &[u8]) -> Vec<&[u8]> {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = find(&b[at..], SIG).map(|i| at + i) {
        let mut p = i + 8;
        let end = loop {
            if p + 12 > b.len() {
                break None;
            }
            let len = u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
            let kind = &b[p + 4..p + 8];
            let next = p.checked_add(12 + len);
            match next {
                Some(n) if n <= b.len() => {
                    if kind == b"IEND" {
                        break Some(n);
                    }
                    p = n;
                }
                _ => break None,
            }
        };
        match end {
            Some(e) => {
                out.push(&b[i..e]);
                at = e;
            }
            None => at = i + 8,
        }
    }
    out
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// A tar's files (name, bytes): plain ustar headers, 512-byte blocks.
fn tar_files(b: &[u8]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 512 <= b.len() {
        let h = &b[at..at + 512];
        if h.iter().all(|x| *x == 0) {
            break;
        }
        if &h[257..262] != b"ustar" {
            break;
        }
        let name_end = h[..100].iter().position(|x| *x == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&h[..name_end]).into_owned();
        let size_txt = String::from_utf8_lossy(&h[124..136]);
        let Ok(size) =
            usize::from_str_radix(size_txt.trim_matches(|c: char| c == '\0' || c == ' '), 8)
        else {
            break;
        };
        let start = at + 512;
        let Some(end) = start.checked_add(size).filter(|e| *e <= b.len()) else {
            break;
        };
        if h[156] == b'0' || h[156] == 0 {
            out.push((name, &b[start..end]));
        }
        at = start + size.div_ceil(512) * 512;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small .sut made the way Clip Studio lays one out (tests/fixtures/README.md).
    const PENCIL: &[u8] = include_bytes!("../tests/fixtures/csp-pencil.sut");
    const GROUP: &[u8] = include_bytes!("../tests/fixtures/csp-group.sutg");

    #[test]
    fn a_sut_brush_comes_in_with_its_tip_and_settings() {
        let list = read(PENCIL, "pencil").unwrap();
        assert_eq!(list.len(), 1);
        let b = &list[0];
        assert_eq!(b.name, "Rough pencil");
        let tip = b.tip.as_ref().expect("its tip");
        assert_eq!((tip.w, tip.h), (16, 16));
        // the tip's middle paints, its corners don't
        assert!(tip.px[8 * 16 + 8] > 200 && tip.px[0] < 30);
        let t = &b.settings.as_ref().unwrap().tweaks;
        assert_eq!(t["size"], 12.0);
        assert_eq!(t["opacity"], 0.8);
        // 25% of the tip between dabs → two dabs a radius
        assert_eq!(t["spacing"], 2.0);
        assert_eq!(t["angle"], 30.0);
        assert!(t.get("hardness").is_none(), "a picture tip keeps its edges");
        assert!(!b.approximate);
    }

    #[test]
    fn a_group_brings_every_brush_and_an_unreadable_tip_comes_in_round() {
        let list = read(GROUP, "inks").unwrap();
        let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Rough pencil", "Locked ink (approx.)"]);
        assert!(list[1].tip.is_none() && list[1].approximate);
        assert_eq!(list[1].settings.as_ref().unwrap().tweaks["hardness"], 0.9);
    }

    #[test]
    fn what_isnt_a_clip_studio_brush_is_refused() {
        assert!(read(b"hello there", "x").is_err());
        assert!(read(&[0u8; 1024], "x").is_err());
    }

    #[test]
    fn pngs_are_found_whole_inside_other_bytes() {
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 2, 2);
            e.set_color(png::ColorType::Grayscale);
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[0, 255, 255, 0]).unwrap();
        }
        let mut b = b"junk\x89PNG\r\n\x1a\nbroken".to_vec();
        b.extend(&png);
        b.extend(b"more junk");
        assert_eq!(pngs_in(&b), vec![&png[..]]);
    }
}
