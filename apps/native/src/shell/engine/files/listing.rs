//! Projects listed with their details (the start page's recent projects and recovery
//! copies, a project's versions): read off the window's thread, each file's manifest and
//! thumbnail only (`ppstudio::Project::peek`), never the whole file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// A small picture: width, height, straight RGBA8.
pub type Thumb = Arc<(u32, u32, Vec<u8>)>;

/// The widest a listed thumbnail is kept (they show at most this big).
pub const THUMB_MAX: u32 = 160;

/// A project file listed.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// the file itself (a project, a recovery copy, a version)
    pub path: PathBuf,
    /// a recovery copy: the project it's a copy of (none: never saved)
    pub of: Option<PathBuf>,
    /// what the list calls it (a project's name)
    pub name: String,
    /// the canvas's size, and how many layers (none: it couldn't be read)
    pub size: Option<(u32, u32)>,
    pub layers: usize,
    pub bytes: u64,
    /// when the file was last written
    pub modified: Option<SystemTime>,
    pub thumb: Option<Thumb>,
    /// the file is still there
    pub found: bool,
    /// a recovery copy older than its project's file (that file was saved after it)
    pub stale: bool,
}

impl Listed {
    /// "1920 × 1080 · 3 layers · 2 min ago" (as much as is known).
    pub fn details(&self, now: SystemTime) -> String {
        let mut parts = Vec::new();
        if let Some((w, h)) = self.size {
            parts.push(format!("{w} × {h}"));
        }
        if self.layers > 0 {
            parts.push(format!(
                "{} layer{}",
                self.layers,
                if self.layers == 1 { "" } else { "s" }
            ));
        }
        if let Some(t) = self.modified {
            parts.push(ago(t, now));
        }
        parts.join(" · ")
    }
}

/// A project's name from its file: the file's name without `.krayumi` (or `.ppstudio`).
pub fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "Untitled".into(), |n| n.to_string_lossy().into_owned())
}

/// How long ago `t` was, as the lists say it: "a moment ago", "5 min ago", "3 h ago",
/// "yesterday", "4 days ago", "3 weeks ago", "5 months ago", "2 years ago".
pub fn ago(t: SystemTime, now: SystemTime) -> String {
    let s = now.duration_since(t).map_or(0, |d| d.as_secs());
    let m = s / 60;
    let h = m / 60;
    let d = h / 24;
    match () {
        _ if m < 1 => "a moment ago".into(),
        _ if h < 1 => format!("{m} min ago"),
        _ if d < 1 => format!("{h} h ago"),
        _ if d < 2 => "yesterday".into(),
        _ if d < 14 => format!("{d} days ago"),
        _ if d < 60 => format!("{} weeks ago", d / 7),
        _ if d < 730 => format!("{} months ago", d / 30),
        _ => format!("{} years ago", d / 365),
    }
}

/// A size in bytes as people read it: "820 KB", "12.4 MB".
pub fn bytes(n: u64) -> String {
    match n {
        n if n < 1_000_000 => format!("{} KB", n.div_ceil(1000).max(1)),
        n if n < 1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        n => format!("{:.2} GB", n as f64 / 1e9),
    }
}

/// `path` with its details (reading only its manifest and thumbnail).
pub fn peek(path: &Path, name: String) -> Listed {
    let meta = std::fs::metadata(path).ok();
    let mut item = Listed {
        path: path.to_path_buf(),
        of: None,
        name,
        size: None,
        layers: 0,
        bytes: meta.as_ref().map_or(0, |m| m.len()),
        modified: meta.as_ref().and_then(|m| m.modified().ok()),
        thumb: None,
        found: meta.is_some(),
        stale: false,
    };
    // (a sketchbook: its own file; its picture, no size)
    if super::super::sketch::is_sketchbook(path) {
        if let Some((layers, thumb)) = super::super::sketch::peek(path) {
            item.layers = layers;
            item.thumb = thumb.as_deref().and_then(decode_thumb);
        }
        return item;
    }
    if let Ok((m, thumb)) = ppstudio::Project::peek(path) {
        item.size = Some((m.canvas.width, m.canvas.height));
        item.layers = m.layers.len();
        item.thumb = thumb.as_deref().and_then(decode_thumb);
    }
    // (a file saved before projects kept a picture: one made from its drawing, kept)
    if item.thumb.is_none() && item.size.is_some() {
        item.thumb = made_thumb(path, item.modified);
    }
    item
}

/// A picture of a project that has none in its file: its first frame's visible layers over
/// white, made once and kept in the cache (by the file and when it was written).
fn made_thumb(path: &Path, modified: Option<SystemTime>) -> Option<Thumb> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    modified.hash(&mut h);
    let dir = crate::paths::cache_dir().join("project-thumbs");
    let file = dir.join(format!("{:016x}.png", h.finish()));
    if let Ok(bytes) = std::fs::read(&file) {
        return decode_thumb(&bytes);
    }
    let png = render_first_frame(path)?;
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&file, &png);
    decode_thumb(&png)
}

/// The first frame of `path`, small, as a PNG (none: it couldn't be read).
fn render_first_frame(path: &Path) -> Option<Vec<u8>> {
    let p = ppstudio::Project::open(path).ok()?;
    let m = &p.manifest;
    let (w, h) = (m.canvas.width, m.canvas.height);
    if w == 0 || h == 0 {
        return None;
    }
    // (drawn straight at a small size: every k-th pixel of each layer)
    let k = w.max(h).div_ceil(THUMB_MAX * 2).max(1);
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let mut px = vec![255f32; (tw * th * 3) as usize];
    let frame = m.timeline.frames.first();
    for l in m.layers.iter().filter(|l| l.visible && l.adjust.is_none()) {
        let Some(d) = frame.and_then(|f| f.cels.get(&l.id)) else {
            continue;
        };
        let Ok((rgba, _)) = p.drawing(d) else {
            continue;
        };
        if rgba.len() < (w * h * 4) as usize {
            continue;
        }
        for ty in 0..th {
            for tx in 0..tw {
                let i = (((ty * k).min(h - 1) * w + (tx * k).min(w - 1)) * 4) as usize;
                let a = rgba[i + 3] as f32 / 255.0 * l.opacity;
                if a <= 0.0 {
                    continue;
                }
                let o = ((ty * tw + tx) * 3) as usize;
                for c in 0..3 {
                    px[o + c] = rgba[i + c] as f32 * a + px[o + c] * (1.0 - a);
                }
            }
        }
    }
    let bytes: Vec<u8> = px
        .iter()
        .map(|v| v.round().clamp(0.0, 255.0) as u8)
        .collect();
    let img = image::RgbImage::from_raw(tw, th, bytes)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A PNG thumbnail as straight RGBA8, made at most [`THUMB_MAX`] wide or tall.
pub fn decode_thumb(png_bytes: &[u8]) -> Option<Thumb> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..(w * h * 4) as usize].to_vec(),
        png::ColorType::Rgb => buf[..(w * h * 3) as usize]
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf[..(w * h * 2) as usize]
            .chunks(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf[..(w * h) as usize]
            .iter()
            .flat_map(|&g| [g, g, g, 255])
            .collect(),
        _ => return None,
    };
    if w == 0 || h == 0 {
        return None;
    }
    // (box-averaged down: nearest pixels would shimmer)
    let k = w.max(h).div_ceil(THUMB_MAX).max(1);
    if k == 1 {
        return Some(Arc::new((w, h, rgba)));
    }
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = vec![0u8; (tw * th * 4) as usize];
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0u32; 4];
            let mut n = 0;
            for y in ty * k..((ty + 1) * k).min(h) {
                for x in tx * k..((tx + 1) * k).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += rgba[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((ty * tw + tx) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    Some(Arc::new((tw, th, out)))
}

/// Something worked out on another thread, picked up when it's ready (the shell asks each
/// pass; it's cheap).
#[derive(Debug, Clone)]
pub struct Pending<T>(Arc<Mutex<Option<T>>>);

impl<T: Send + 'static> Pending<T> {
    pub fn start(work: impl FnOnce() -> T + Send + 'static) -> Pending<T> {
        let slot = Arc::new(Mutex::new(None));
        let to = slot.clone();
        std::thread::spawn(move || {
            let v = work();
            if let Ok(mut s) = to.lock() {
                *s = Some(v);
            }
        });
        Pending(slot)
    }

    /// The answer, once (none yet).
    pub fn take(&self) -> Option<T> {
        self.0.lock().ok()?.take()
    }

    /// Waits for it (checks, screenshots).
    pub fn wait(&self) -> T {
        loop {
            if let Some(v) = self.take() {
                return v;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

impl<T> PartialEq for Pending<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn times_and_sizes_read_as_people_say_them() {
        let now = SystemTime::now();
        let at = |s: u64| ago(now - Duration::from_secs(s), now);
        assert_eq!(at(10), "a moment ago");
        assert_eq!(at(5 * 60), "5 min ago");
        assert_eq!(at(3 * 3600), "3 h ago");
        assert_eq!(at(30 * 3600), "yesterday");
        assert_eq!(at(4 * 86400), "4 days ago");
        assert_eq!(at(21 * 86400), "3 weeks ago");
        assert_eq!(at(400 * 86400), "13 months ago");
        assert_eq!(bytes(1), "1 KB");
        assert_eq!(bytes(820_000), "820 KB");
        assert_eq!(bytes(12_400_000), "12.4 MB");
    }

    #[test]
    fn thumbnails_are_made_small() {
        let (w, h) = (320u32, 180u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|_| [10, 20, 30, 255]).collect();
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        let t = decode_thumb(&png_bytes).unwrap();
        assert_eq!((t.0, t.1), (160, 90));
        assert_eq!(&t.2[..4], &[10, 20, 30, 255]);
        assert!(decode_thumb(b"not a png").is_none());
    }

    #[test]
    fn work_done_elsewhere_is_picked_up_once() {
        let p = Pending::start(|| 7);
        assert_eq!(p.wait(), 7);
        assert_eq!(p.take(), None);
    }
}
