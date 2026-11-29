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
/// Changes when the picture is drawn differently (pictures kept on disk are drawn again).
const VERSION: &str = "1";

struct Job {
    key: String,
    myb: String,
    texture: Texture,
}

#[derive(Default)]
struct Previews {
    /// drawn, by key: straight RGBA8, `SIDE` × `SIDE`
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
    let key = key_of(id);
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
    let _ = p.jobs.as_ref()?.send(Job { key, myb, texture });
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
    #[cfg(unix)]
    // SAFETY: setpriority on this thread only (0: the calling thread), no pointers
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    let dir = crate::paths::state_dir().join("brush-previews");
    while let Ok(j) = jobs.recv() {
        let hash = blake3::hash(
            format!(
                "{VERSION}\n{}\n{}",
                serde_json::to_string(&j.texture).unwrap_or_default(),
                j.myb
            )
            .as_bytes(),
        );
        let file = dir.join(format!("{}.png", &hash.to_hex()[..32]));
        let px = match read_png(&file) {
            Some(px) => px,
            None => {
                let px = draw(&j.myb, &j.texture, SIDE, SIDE);
                let _ = crate::paths::write_atomic(&file, &png_of(&px, SIDE, SIDE));
                px
            }
        };
        if back.send((j.key, px)).is_err() {
            break;
        }
    }
}

fn read_png(path: &std::path::Path) -> Option<Vec<u8>> {
    let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    (info.color_type == png::ColorType::Rgba
        && info.width == SIDE
        && info.height == SIDE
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
    let Ok(src) = hokusai::myb::from_str(myb) else {
        return vec![255; (w * h * 4) as usize];
    };
    let ink = [0x16, 0x16, 0x1a];
    let (wf, hf) = (w as f64, h as f64);
    let b1 = super::setup(&src, 1.0, 1.0, ink, false);
    // (strands paint a bundle: half its width each side, as a multiple of the radius)
    let s = texture.strands.filter(|s| s.count >= 2);
    let wide = s.map_or(1.0, |s| {
        1.0 + s.spread as f64 * (0.5 + 0.3 * s.wobble as f64)
    });
    let r1 = super::radius(&b1) as f64;
    let scale = ((hf * 0.12) / (r1 * wide)).min(1.0) as f32;
    let mut b = super::setup(&src, scale, 1.0, ink, false);
    // (the eraser setting as the file has it: the current app doesn't change it here)
    let er = src.get(hokusai::BrushSetting::Eraser).base_value;
    b.get_mut(hokusai::BrushSetting::Eraser).base_value = er;
    let radius = super::radius(&b) as f64;
    let mut p = brush::Painter::new(w, h);
    super::style(&mut p, texture, &mut HashMap::new());
    p.begin_stroke();
    let steps = (wf / 3.5).round() as usize;
    // keep big brushes inside the picture
    let r = (hf * 0.3).min(radius * 1.5 * wide);
    let amp = (hf / 2.0 - r - 6.0).max(4.0);
    let m = (20f64).min(wf * 0.1) + r;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = m + t * (wf - 2.0 * m);
        let y = hf / 2.0 + (t * std::f64::consts::PI * 2.0).sin() * amp * 0.75;
        // light → firm → light
        let pressure = 0.08 + 0.92 * (t * std::f64::consts::PI).sin();
        p.stroke_to(&b, x as f32, y as f32, pressure as f32, 0.0, 0.0, 0.012);
    }
    p.end_stroke(&b);
    p.flush();
    p.rgba().to_vec()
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
