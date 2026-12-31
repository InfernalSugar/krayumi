//! Drawings going from app to app in a game: in pieces behind everything else
//! ([`super::super::together::net::Cmd::PlayPicture`]), as PNGs.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};

/// The bytes a piece carries, and the most a drawing may have.
const PART: usize = 6 << 10;
const MOST: usize = 8 << 20;
/// How big one shows (the interface's pictures share one sheet: they can't be large).
pub const SHOWN: (u32, u32) = (640, 400);

/// A drawing, as it's shown and as it came.
#[derive(Debug, Clone, PartialEq)]
pub struct Pic {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
    pub png: Arc<Vec<u8>>,
}

/// Decoded, 4096 a side at the most (a drawing's PNG, or a photo's JPEG).
fn open(png: &[u8]) -> Option<image::RgbaImage> {
    let kind = image::guess_format(png).ok()?;
    if !matches!(kind, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return None;
    }
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(png), kind);
    let mut most = image::Limits::default();
    most.max_image_width = Some(4096);
    most.max_image_height = Some(4096);
    r.limits(most);
    Some(r.decode().ok()?.to_rgba8())
}

/// One that came (none: not a picture).
pub fn read(png: Vec<u8>) -> Option<Pic> {
    let img = open(&png)?;
    let small = image::imageops::resize(
        &img,
        SHOWN.0,
        SHOWN.1,
        image::imageops::FilterType::Triangle,
    );
    Some(Pic {
        w: SHOWN.0,
        h: SHOWN.1,
        rgba: Arc::new(small.into_raw()),
        png: Arc::new(png),
    })
}

/// A drawing as the frame before shows on the next one's page: its ink alone, in colour (it
/// shows faintly, and isn't mistaken for what's being drawn).
pub fn ghost(p: &Pic) -> Pic {
    let mut px = p.rgba.to_vec();
    for c in px.as_chunks_mut::<4>().0 {
        let light = (c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32) / 10;
        // (thin lines are pale once they're this small: darker than they came. The paper, even
        // one that isn't quite white, stays clear)
        let dark = 240u32.saturating_sub(light) * 2;
        *c = [0xe4, 0x57, 0x2e, dark.min(255) as u8];
    }
    Pic {
        rgba: Arc::new(px),
        ..p.clone()
    }
}

/// Its own size and pixels.
pub fn whole(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = open(png)?;
    Some((img.width(), img.height(), img.into_raw()))
}

/// Its pixels at a canvas's size, to draw on.
pub fn pixels(png: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let img = open(png)?;
    Some(if img.dimensions() == (w, h) {
        img.into_raw()
    } else {
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle).into_raw()
    })
}

/// The messages that carry a drawing.
pub fn parts(key: &str, png: &[u8]) -> Vec<Value> {
    let n = png.len().div_ceil(PART);
    png.chunks(PART)
        .enumerate()
        .map(|(i, c)| {
            json!({"k": "play", "m": "pic", "key": key, "i": i, "of": n, "d": B64.encode(c)})
        })
        .collect()
}

/// Drawings on their way here: (who from, which) to its bytes and the next piece.
#[derive(Default)]
pub struct Coming(HashMap<(String, String), (Vec<u8>, u64)>);

impl Coming {
    /// A piece. The whole drawing's PNG once the last is in: (which, its bytes).
    pub fn take(&mut self, from: &str, v: &Value) -> Option<(String, Vec<u8>)> {
        let key: String = v["key"].as_str()?.chars().take(64).collect();
        let (i, of) = (v["i"].as_u64()?, v["of"].as_u64()?);
        let id = (from.to_string(), key.clone());
        if of == 0 || of > (MOST / PART) as u64 || i >= of {
            return None;
        }
        if i == 0 {
            // (a few at a time from anyone: one that never ends isn't kept for good)
            if self.0.len() > 64 {
                self.0.clear();
            }
            self.0.insert(id.clone(), (Vec::new(), 0));
        }
        let (px, next) = self.0.get_mut(&id)?;
        let piece = B64
            .decode(v["d"].as_str()?)
            .ok()
            .filter(|p| *next == i && p.len() <= PART);
        let Some(piece) = piece else {
            self.0.remove(&id);
            return None;
        };
        px.extend(piece);
        *next += 1;
        if *next < of {
            return None;
        }
        self.0.remove(&id).map(|(px, _)| (key, px))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_goes_in_pieces_and_comes_out_whole() {
        // (noise: it doesn't get small)
        let mut n = 1u32;
        let px: Vec<u8> = (0..320 * 200 * 4)
            .map(|i| {
                n ^= n << 13;
                n ^= n >> 17;
                n ^= n << 5;
                if i % 4 == 3 { 255 } else { (n >> 24) as u8 }
            })
            .collect();
        let png = crate::share_links::png_of(&px, 320, 200, 320, 200).unwrap();
        let all = parts("a", &png);
        assert!(all.len() > 5);
        let mut c = Coming::default();
        let mut got = None;
        for p in &all {
            assert!(got.is_none());
            assert!(c.take("other", &all[1]).is_none(), "one without its start");
            got = c.take("x", p);
        }
        let (key, bytes) = got.unwrap();
        assert_eq!((key.as_str(), &bytes), ("a", &png));
        assert_eq!(pixels(&bytes, 320, 200).unwrap(), px);
        assert_eq!(read(bytes).unwrap().rgba.len(), 640 * 400 * 4);
        assert!(read(b"not one".to_vec()).is_none());
        // a piece missing: nothing
        let mut c = Coming::default();
        for p in all.iter().filter(|p| p["i"] != 2) {
            assert!(c.take("x", p).is_none());
        }
    }
}
