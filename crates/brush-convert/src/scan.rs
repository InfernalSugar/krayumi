//! What the server's safety checks look at (S21-T06), never published:
//!
//! - **inner files:** the size and MD5 / SHA-1 / SHA-256 of every file inside an archive, for
//!   matching against known-abuse hash lists (those lists hold whole-file hashes);
//! - **pictures:** every picture the upload carries (the upload itself when it's a picture,
//!   each picture inside an archive, thumbnails and all, used or not), decoded here inside the
//!   sandbox and re-encoded as a plain JPEG at most 1024 px, for the NSFW guard and picture
//!   matching services. A picture that can't be decoded refuses the upload: nothing goes
//!   unchecked.
use krayumi_brush_import::import;
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// Largest side of a picture sent to the checks.
pub const SCAN_SIDE: u32 = 1024;
/// Most pictures one upload may carry.
pub const MAX_PICTURES: usize = 250;

#[derive(Debug, Clone, PartialEq)]
pub struct Inner {
    pub name: String,
    pub size: usize,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scan {
    pub inner: Vec<Inner>,
    /// JPEGs
    pub pictures: Vec<Vec<u8>>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn digests(name: &str, b: &[u8]) -> Inner {
    Inner {
        name: name.chars().take(200).collect(),
        size: b.len(),
        md5: hex(&Md5::digest(b)),
        sha1: hex(&Sha1::digest(b)),
        sha256: hex(&Sha256::digest(b)),
    }
}

const PICTURE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "kpp"];
const ZIP_EXTS: [&str; 3] = ["brush", "brushset", "bundle"];

fn ext_of(name: &str) -> String {
    name.rsplit('/')
        .next()
        .and_then(|leaf| leaf.rsplit_once('.'))
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

/// Most files listed from one archive by [`inner_hashes`].
pub const MAX_INNER: usize = 2000;

/// Every file inside an archive, hashed, for the known-abuse list (S21-T06): run on any
/// upload that is a zip, whatever its name and whether or not it's a brush, before any other
/// check, so a refused upload is matched too. Files it can't unpack are skipped.
pub fn inner_hashes(bytes: &[u8]) -> Vec<Inner> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Vec::new();
    }
    let Ok(entries) = import::zip_entries(bytes) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| !e.name.ends_with('/'))
        .take(MAX_INNER)
        .filter_map(|e| import::unzip(bytes, e).ok().map(|d| digests(&e.name, &d)))
        .collect()
}

/// The upload's material for the safety checks.
pub fn scan(name: &str, bytes: &[u8]) -> Result<Scan, String> {
    let mut out = Scan::default();
    let ext = ext_of(name);
    if PICTURE_EXTS.contains(&ext.as_str()) {
        out.pictures.push(picture(bytes)?);
    } else if ZIP_EXTS.contains(&ext.as_str()) {
        for e in import::zip_entries(bytes)? {
            if e.name.ends_with('/') {
                continue;
            }
            let data = import::unzip(bytes, &e)?;
            out.inner.push(digests(&e.name, &data));
            // (macOS's own metadata files aren't pictures)
            let leaf = e.name.rsplit('/').next().unwrap_or("");
            if e.name.starts_with("__MACOSX/") || leaf.starts_with("._") {
                continue;
            }
            if PICTURE_EXTS.contains(&ext_of(&e.name).as_str()) {
                if out.pictures.len() >= MAX_PICTURES {
                    return Err("too many pictures inside".into());
                }
                out.pictures.push(
                    picture(&data)
                        .map_err(|_| format!("a picture inside ({}) can't be read", e.name))?,
                );
            }
        }
    }
    Ok(out)
}

/// A picture decoded and re-encoded: flattened on white, at most [`SCAN_SIDE`], JPEG.
pub fn picture(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (rgba, w, h) = import::decode(bytes)?;
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("a damaged picture")?;
    let img = image::DynamicImage::ImageRgba8(img);
    let img = if w.max(h) > SCAN_SIDE {
        img.resize(SCAN_SIDE, SCAN_SIDE, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (d, s) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = s[3] as u32;
        for c in 0..3 {
            d[c] = ((s[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Side of a review preview, and how far it's blurred: shrunk to [`BLUR_SIDE`] and grown back,
/// so shapes show and detail doesn't (S21-T09: reviewers only ever see blurred previews).
pub const REVIEW_SIDE: u32 = 240;
const BLUR_SIDE: u32 = 16;

/// A picture (anything [`import::decode`] reads) as a blurred JPEG preview for review.
pub fn blurred(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (rgba, w, h) = import::decode(bytes)?;
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("a damaged picture")?;
    let img = image::DynamicImage::ImageRgba8(img);
    let small = img.resize(BLUR_SIDE, BLUR_SIDE, image::imageops::FilterType::Triangle);
    let (sw, sh) = (small.width().max(1), small.height().max(1));
    let k = REVIEW_SIDE as f32 / sw.max(sh) as f32;
    let big = small.resize_exact(
        ((sw as f32 * k) as u32).max(1),
        ((sh as f32 * k) as u32).max(1),
        image::imageops::FilterType::Triangle,
    );
    let rgba = big.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (d, s) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = s[3] as u32;
        for c in 0..3 {
            d[c] = ((s[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}
