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
const VERSION: &str = "1";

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

fn get_sized(id: &str, w: u32, h: u32, prefix: &str) -> Option<Arc<Vec<u8>>> {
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
    krayumi_brush_look::preview::draw(myb, texture, w, h, &mut |id| {
        super::picture(id).map(|pic| krayumi_brush_look::Grey {
            w: pic.w,
            h: pic.h,
            px: pic.px.clone(),
        })
    })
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
