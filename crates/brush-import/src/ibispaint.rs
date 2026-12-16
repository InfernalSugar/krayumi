//! ibisPaint's brushes, shared as QR-code pictures: every QR code in a screenshot or photo
//! is found and read (rqrr, no network), and each ibisPaint one becomes a brush.
//!
//! A code holds `IPBZ`, four bytes, then the brush's settings packed with raw DEFLATE. Its
//! layout isn't published; what's read here is what independent research has confirmed
//! (WhatTheBrush, github.com/pawfetticious/WhatTheBrush, FORMAT.md), as big-endian floats
//! of the unpacked settings: its thickness (px) at 0x14, its most at 0x18, its opacity
//! (0–1) at 0x24, its thinnest under light pressure (px) at 0x98, and its name (a 16-bit
//! length at 0xC4, then the bytes). Older and newer layouts move later fields: each value is
//! checked before it's used, and one that isn't sensible is left out.
//!
//! A code carries no pictures: pattern and texture brushes come in with a round tip
//! (`approximate`), and the import says so.

use serde_json::{Map, json};

use crate::import::Imported;

type R<T> = Result<T, String>;

/// The most codes read from one picture.
const MAX_CODES: usize = 40;
/// The most bytes a code's settings unpack to (they're a few hundred).
const MAX_UNPACKED: usize = 64 << 10;

/// The ibisPaint brushes in a picture's QR codes (straight RGBA8, `w` × `h`): none when it
/// has no ibisPaint code.
pub fn from_picture(rgba: &[u8], w: u32, h: u32) -> Vec<Imported> {
    let (w, h) = (w as usize, h as usize);
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
        let p = &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
        // (see-through is paper)
        let a = p[3] as u32;
        let lum = (299 * p[0] as u32 + 587 * p[1] as u32 + 114 * p[2] as u32) / 1000;
        ((lum * a + 255 * (255 - a)) / 255) as u8
    });
    let mut out = Vec::new();
    for g in img.detect_grids().into_iter().take(MAX_CODES) {
        let mut payload = Vec::new();
        if g.decode_to(&mut payload).is_err() {
            continue;
        }
        if let Ok(b) = parse(&payload, out.len() + 1) {
            out.push(b);
        }
    }
    out
}

/// One code's bytes (`IPBZ`…) → its brush; `n` numbers it when it has no name.
pub fn parse(payload: &[u8], n: usize) -> R<Imported> {
    if payload.len() <= 8 || &payload[..4] != b"IPBZ" {
        return Err("not an ibisPaint brush code".into());
    }
    let d = miniz_oxide::inflate::decompress_to_vec_with_limit(&payload[8..], MAX_UNPACKED)
        .map_err(|_| "an ibisPaint code this app can't unpack".to_string())?;
    if d.len() < 0x28 {
        return Err("an ibisPaint code too short to be a brush".into());
    }
    let f = |at: usize| -> Option<f64> {
        let b = d.get(at..at + 4)?;
        let v = f32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64;
        v.is_finite().then_some(v)
    };
    let mut t = Map::new();
    let mut put = |k: &str, v: f64| {
        t.insert(k.into(), json!((v * 1e4).round() / 1e4));
    };
    let size = f(0x14).filter(|s| (0.1..=2000.0).contains(s));
    if let Some(s) = size {
        put("size", s.clamp(0.5, 120.0));
    }
    if let Some(o) = f(0x24).filter(|o| (0.0..=1.0).contains(o)) {
        // (a nearly see-through one still shows)
        put("opacity", o.max(0.05));
    }
    // light pressure thins it to its least: pressure on size
    let least = f(0x98).filter(|m| (0.0..=2000.0).contains(m));
    match (size, least) {
        (Some(s), Some(m)) if m < s => put("pressureSize", (1.0 - m / s).clamp(0.0, 1.0)),
        _ => put("pressureSize", 0.0),
    }
    put("hardness", 0.95);
    let name = d
        .get(0xC4..0xC6)
        .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
        .filter(|l| (1..=120).contains(l))
        .and_then(|l| d.get(0xC6..0xC6 + l))
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.trim().chars().take(40).collect::<String>())
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .unwrap_or_else(|| format!("ibisPaint brush {n}"));
    Ok(Imported {
        name,
        settings: Some(crate::procreate::Settings {
            tweaks: t,
            ..Default::default()
        }),
        approximate: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "hb": 10 px, at most 120, thinnest 1 px (tests/fixtures/README.md).
    const HB: &[u8] = include_bytes!("../tests/fixtures/ibispaint-hb.png");

    fn code(name: &str, size: f32, opacity: f32, least: f32) -> Vec<u8> {
        let mut d = vec![0u8; 0x180];
        d[..4].copy_from_slice(&[1, 0, 2, 2]);
        d[0x14..0x18].copy_from_slice(&size.to_be_bytes());
        d[0x18..0x1C].copy_from_slice(&120f32.to_be_bytes());
        d[0x24..0x28].copy_from_slice(&opacity.to_be_bytes());
        d[0x98..0x9C].copy_from_slice(&least.to_be_bytes());
        d[0xC4..0xC6].copy_from_slice(&(name.len() as u16).to_be_bytes());
        d[0xC6..0xC6 + name.len()].copy_from_slice(name.as_bytes());
        let mut p = b"IPBZ\x00\x02\x23\x44".to_vec();
        p.extend(miniz_oxide::deflate::compress_to_vec(&d, 9));
        p
    }

    #[test]
    fn a_real_ibispaint_code_is_read_from_its_picture() {
        let (rgba, w, h) = crate::import::decode(HB).unwrap();
        let list = from_picture(&rgba, w, h);
        assert_eq!(list.len(), 1);
        let b = &list[0];
        assert_eq!(b.name, "hb");
        let t = &b.settings.as_ref().unwrap().tweaks;
        assert_eq!(t["size"], 10.0);
        assert_eq!(t["pressureSize"], 0.9);
        assert!(b.tip.is_none() && b.approximate, "round, and said so");
    }

    #[test]
    fn every_code_in_a_picture_comes_in() {
        // two codes side by side, as a screenshot of a brush list
        let codes = [
            code("Soft pen", 24.0, 0.73, 6.0),
            code("Ink", 4.0, 1.0, 4.0),
        ];
        let mut sheet = vec![255u8; 2 * 200 * 200 * 4];
        for (i, c) in codes.iter().enumerate() {
            let q = qrcode::QrCode::new(c).unwrap();
            let m = q.width();
            for y in 0..m {
                for x in 0..m {
                    if q[(x, y)] == qrcode::Color::Dark {
                        for dy in 0..4 {
                            for dx in 0..4 {
                                let (px, py) = (i * 200 + 20 + x * 4 + dx, 20 + y * 4 + dy);
                                let at = (py * 400 + px) * 4;
                                sheet[at..at + 3].fill(0);
                            }
                        }
                    }
                }
            }
        }
        let mut list = from_picture(&sheet, 400, 200);
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Ink", "Soft pen"]);
        let soft = &list[1].settings.as_ref().unwrap().tweaks;
        assert_eq!(soft["size"], 24.0);
        assert_eq!(soft["opacity"], 0.73);
        assert_eq!(soft["pressureSize"], 0.75);
        // no thinning under light pressure: none
        assert_eq!(
            list[0].settings.as_ref().unwrap().tweaks["pressureSize"],
            0.0
        );
    }

    #[test]
    fn other_codes_and_damaged_ones_are_refused() {
        assert!(parse(b"https://example.com", 1).is_err());
        assert!(parse(b"IPBZ\x00\x00\x00\x00not deflate", 1).is_err());
        // a picture with no code at all
        assert!(from_picture(&[255; 64 * 64 * 4], 64, 64).is_empty());
    }
}
