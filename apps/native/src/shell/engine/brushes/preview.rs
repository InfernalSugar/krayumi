//! Each brush's picture: a stroke drawn with it by the engine, as the current app's
//! `BrushPreview.svelte` draws one (an S curve from light to firm pressure and back, at the
//! brush's own size, shrunk to fit; in ink on white), drawn off the window's thread when
//! the picker first shows it, then kept: in memory, and on disk (the state folder's
//! `brush-previews/`, by what the brush is), so the next start shows it at once.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

use super::Texture;

/// The picture's side in pixels (the picker shows it 56 across, sharp up to twice that).
pub const SIDE: u32 = 112;
/// The wide picture (the canvas-first Brushes card's rows: a stroke 150 × 34, sharp up to
/// twice that).
pub const WIDE_W: u32 = 300;
pub const WIDE_H: u32 = 68;
/// Changes when the picture is drawn differently (pictures kept on disk are drawn again).
const VERSION: &str = "2";

struct Job {
    key: String,
    myb: String,
    texture: Texture,
    w: u32,
    h: u32,
}

#[derive(Default)]
struct Previews {
    /// drawn, by key: straight RGBA8, `SIDE` × `SIDE` (a wide one's key starts `wide:`)
    done: HashMap<String, Arc<Vec<u8>>>,
    asked: HashSet<String>,
    jobs: Option<Sender<Job>>,
    back: Option<Receiver<(String, Vec<u8>)>>,
}

fn previews() -> &'static Mutex<Previews> {
    static P: OnceLock<Mutex<Previews>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// What brush `id` is, for the picture (a changed brush gets a new one).
fn key_of(id: &str) -> String {
    if super::is_custom(id) {
        format!("{id}@{}", super::mine::generation())
    } else {
        id.to_string()
    }
}

/// Brush `id`'s picture (straight RGBA8, [`SIDE`] × [`SIDE`]), if it's drawn; otherwise it's
/// asked for (drawn off this thread: [`take_new`] says when pictures came).
pub fn get(id: &str) -> Option<Arc<Vec<u8>>> {
    get_sized(id, SIDE, SIDE, "")
}

/// Brush `id`'s wide picture (straight RGBA8, [`WIDE_W`] × [`WIDE_H`]), as [`get`].
pub fn get_wide(id: &str) -> Option<Arc<Vec<u8>>> {
    get_sized(id, WIDE_W, WIDE_H, "wide:")
}

#[cfg(test)]
thread_local! {
    /// (checks that don't look at the pictures: none is drawn for this thread, they'd keep
    /// every core busy)
    pub(crate) static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn get_sized(id: &str, w: u32, h: u32, prefix: &str) -> Option<Arc<Vec<u8>>> {
    #[cfg(test)]
    if OFF.with(|o| o.get()) {
        return None;
    }
    let key = format!("{prefix}{}", key_of(id));
    let mut p = previews().lock().ok()?;
    if let Some(px) = p.done.get(&key) {
        return Some(px.clone());
    }
    if p.asked.contains(&key) {
        return None;
    }
    let myb = super::source(id)?;
    let texture = super::texture(id);
    if p.jobs.is_none() {
        let (tx, rx) = channel::<Job>();
        let (btx, brx) = channel();
        std::thread::Builder::new()
            .name("brush pictures".into())
            .spawn(move || worker(rx, btx))
            .ok()?;
        p.jobs = Some(tx);
        p.back = Some(brx);
    }
    p.asked.insert(key.clone());
    let _ = p.jobs.as_ref()?.send(Job {
        key,
        myb,
        texture,
        w,
        h,
    });
    None
}

/// Whether pictures came since last asked (the picker draws again then); whether some are
/// still being drawn.
pub fn take_new() -> (bool, bool) {
    let Ok(mut p) = previews().lock() else {
        return (false, false);
    };
    let came: Vec<(String, Vec<u8>)> = p
        .back
        .as_ref()
        .map_or_else(Vec::new, |r| r.try_iter().collect());
    let any = !came.is_empty();
    for (k, px) in came {
        p.asked.remove(&k);
        p.done.insert(k, Arc::new(px));
    }
    (any, !p.asked.is_empty())
}

/// Whether pictures asked for are still being drawn.
pub fn pending() -> bool {
    previews().lock().is_ok_and(|p| !p.asked.is_empty())
}

fn worker(jobs: Receiver<Job>, back: Sender<(String, Vec<u8>)>) {
    // (behind the window and the pen)
    crate::priority::lower_this_thread(10);
    let dir = crate::paths::state_dir().join("brush-previews");
    while let Ok(j) = jobs.recv() {
        let hash = blake3::hash(
            format!(
                "{VERSION}\n{}\n{}{}",
                serde_json::to_string(&j.texture).unwrap_or_default(),
                j.myb,
                // (the square picture's hash as before: those kept on disk stay good)
                if (j.w, j.h) == (SIDE, SIDE) {
                    String::new()
                } else {
                    format!("\n{}x{}", j.w, j.h)
                }
            )
            .as_bytes(),
        );
        let file = dir.join(format!("{}.png", &hash.to_hex()[..32]));
        let px = match read_png(&file, j.w, j.h) {
            Some(px) => px,
            None => {
                let px = draw(&j.myb, &j.texture, j.w, j.h);
                let _ = crate::paths::write_atomic(&file, &png_of(&px, j.w, j.h));
                px
            }
        };
        if back.send((j.key, px)).is_err() {
            break;
        }
    }
}

fn read_png(path: &std::path::Path, w: u32, h: u32) -> Option<Vec<u8>> {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    (info.color_type == png::ColorType::Rgba
        && info.width == w
        && info.height == h
        && info.bit_depth == png::BitDepth::Eight)
        .then(|| buf[..info.buffer_size()].to_vec())
}

fn png_of(px: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = e.write_header() {
            let _ = wr.write_image_data(px);
        }
    }
    out
}

/// The picture of brush file `myb` with `texture`, `w` × `h` (straight RGBA8): the current
/// app's `BrushPreview` with `fit` (a big brush shrunk to show all of it).
pub fn draw(myb: &str, texture: &Texture, w: u32, h: u32) -> Vec<u8> {
    // an eraser takes paint away: drawn as it is, on white, there'd be nothing to see. Its
    // stroke is drawn as ink instead, then rubbed out of a band of graphite (#1121's
    // Erasers menu: each eraser's own mark, hard, soft or textured)
    if let Some(ink) = as_ink(myb) {
        let stroke = draw_ink(&ink, texture, w, h);
        return rubbed_out(&stroke);
    }
    draw_ink(myb, texture, w, h)
}

fn draw_ink(myb: &str, texture: &Texture, w: u32, h: u32) -> Vec<u8> {
    krayumi_brush_look::preview::draw(myb, texture, w, h, &mut |id| {
        super::picture(id).map(|pic| krayumi_brush_look::Grey {
            w: pic.w,
            h: pic.h,
            px: pic.px.clone(),
        })
    })
}

/// An eraser's brush file as the same brush painting (its `eraser` setting off), or None
/// for a brush that doesn't erase (a pressure or stroke input on `eraser` counts: the
/// smear erasers).
fn as_ink(myb: &str) -> Option<String> {
    let mut v: serde_json::Value = serde_json::from_str(myb).ok()?;
    let e = v.get_mut("settings")?.get_mut("eraser")?;
    let base = e
        .get("base_value")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let inputs = e
        .get("inputs")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|i| !i.is_empty());
    if base < 0.5 && !inputs {
        return None;
    }
    *e = serde_json::json!({ "base_value": 0.0, "inputs": {} });
    serde_json::to_string(&v).ok()
}

/// The band an eraser's picture rubs its mark out of: graphite, so the paper shows through.
const GRAPHITE: [f32; 3] = [110.0, 107.0, 102.0];

/// `stroke` (ink on white, straight RGBA8) as rubbed out of a graphite band: where the ink
/// was, the paper shows; as faintly as the ink was faint.
fn rubbed_out(stroke: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(stroke.len());
    for p in stroke.as_chunks::<4>().0 {
        // how much the eraser took there: the ink's darkness, times its alpha
        let lum = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
        let took = ((1.0 - lum) * p[3] as f32 / 255.0).clamp(0.0, 1.0);
        for c in GRAPHITE {
            out.push((c + (255.0 - c) * took).round() as u8);
        }
        out.push(255);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_stroke_of_the_brush() {
        let b = super::super::bundled("deevad-liner").unwrap();
        let px = draw(b.myb, &Texture::default(), SIDE, SIDE);
        assert_eq!(px.len(), (SIDE * SIDE * 4) as usize);
        let inked = px.chunks(4).filter(|p| p[0] < 128).count();
        assert!(inked > 200, "{inked}");
        // the same each time (the engine is seeded)
        assert_eq!(px, draw(b.myb, &Texture::default(), SIDE, SIDE));
    }

    /// An eraser's picture shows its mark: paper rubbed out of a graphite band (on white
    /// it would show nothing); a hard eraser's edge is sharper than a soft one's.
    #[test]
    fn an_erasers_picture_shows_what_it_rubs_out() {
        let pic = |id: &str| {
            let b = super::super::bundled(id).unwrap();
            draw(b.myb, &Texture::default(), WIDE_W, WIDE_H)
        };
        let hard = pic("deevad-large-hard-eraser");
        let rubbed = hard.chunks(4).filter(|p| p[0] > 200).count();
        let band = hard.chunks(4).filter(|p| p[0] < 120).count();
        assert!(rubbed > 200, "the mark shows: {rubbed} px");
        assert!(band > 2000, "the graphite band: {band} px");
        // a soft eraser has more in between (half rubbed) than a hard one
        let between = |px: &[u8]| px.chunks(4).filter(|p| (130..=200).contains(&p[0])).count();
        let soft = pic("ramon-soft-eraser");
        assert!(
            between(&soft) as f32 / (rubbed.max(1) as f32)
                > between(&hard) as f32 / (rubbed.max(1) as f32),
            "soft {} vs hard {}",
            between(&soft),
            between(&hard)
        );
        // a brush that paints is drawn as it was
        assert!(as_ink(super::super::bundled("deevad-liner").unwrap().myb).is_none());
        assert!(as_ink(super::super::bundled("dirty-smearaser").unwrap().myb).is_some());
    }

    #[test]
    fn pictures_come_off_the_thread_and_are_kept() {
        crate::paths::TEST_HOME
            .with(|h| *h.borrow_mut() = Some(crate::paths::test_root().join("previews")));
        let id = "deevad-2b-pencil";
        // (asked: drawn on the pictures' thread)
        let mut px = get(id);
        let t = std::time::Instant::now();
        while px.is_none() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            take_new();
            px = get(id);
        }
        let px = px.expect("drawn");
        assert_eq!(px.len(), (SIDE * SIDE * 4) as usize);
    }
}
