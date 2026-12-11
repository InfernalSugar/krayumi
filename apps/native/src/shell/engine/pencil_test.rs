//! Pencil test capture (S23-T22): drawings on paper shot one at a time from a webcam or a
//! phone, straight into frames, to test the timing before anything is cleaned up; it pairs
//! with paper animation (S23-T12).
//!
//! - **The camera:** a webcam (FFmpeg reads it: Video4Linux on Linux, DirectShow on
//!   Windows, AVFoundation on a Mac), or a phone on the same network streaming its camera
//!   (an IP-camera app's address, `http://…` or `rtsp://…`). It's read in the background;
//!   the window shows the newest picture.
//! - **Onion skin:** the last drawing shot shows faded over the live picture, so the next
//!   one can be placed and its spacing judged before it's shot.
//! - **One key a frame:** Enter (or Capture) shoots the picture onto the Pencil test layer
//!   as the next drawing, held on ones or twos. The playhead moves on to the frame after it.
//!   Each shot is one undo step.
//! - **Clean paper** (on by default): the paper's tone goes and the pencil stays, as paper
//!   animation's clean-up does; off: the photo as it is, fitted to the canvas.
//!
//! Actions: `Pencil test…`, `Pencil test: close`, `Pencil test: source <device | address>`,
//! `Pencil test: capture`, `Pencil test: hold 1|2`, `Pencil test: onion on|off`,
//! `Pencil test: clean on|off`, `Pencil test: play`.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::Engine;
use super::frames::{self, Mark};
use super::paper;
use super::video_ref;
use crate::state::State;

pub const OPEN: &str = "Pencil test…";
pub const CLOSE: &str = "Pencil test: close";
pub const PREFIX: &str = "Pencil test: ";
/// (spelt out: practice checks look for them)
pub const CAPTURE: &str = "Pencil test: capture";
pub const SOURCE: &str = "Pencil test: source ";
/// The live picture's widest side (px): FFmpeg makes it no bigger.
pub const LIVE: u32 = 640;
/// How strong the onion skin shows (0–1).
pub const ONION: f32 = 0.4;
/// The layer's name.
pub const LAYER: &str = "Pencil test";
/// The sample camera (the help's preview: never a real one): a ball bouncing, drawn in
/// pencil, the next drawing on the paper after each shot.
pub const SAMPLE: &str = "sample:pencil";
/// Opens the window on the sample camera.
pub const OPEN_SAMPLE: &str = "Pencil test: sample";

/// The sample camera's drawing `k` (of a bounce of 8), as a JPEG.
pub fn sample_shot(k: u32) -> Vec<u8> {
    let (w, h) = (320u32, 240u32);
    let t = (k % 8) as f32 / 8.0;
    let (bx, by) = (
        60.0 + 200.0 * t,
        200.0 - 150.0 * (std::f32::consts::PI * t).sin(),
    );
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let d = ((x as f32 - bx).powi(2) + (y as f32 - by).powi(2)).sqrt();
        // the paper's grain, and the peg holes at the top
        let grain = ((x * 37 + y * 91) % 7) as u8;
        let peg = ((x as f32 - 160.0).powi(2) + (y as f32 - 12.0).powi(2)).sqrt() < 6.0;
        if (d - 16.0).abs() < 1.6 || peg || (y == 220 && x > 20 && x < 300) {
            image::Rgb([70, 70, 78])
        } else {
            image::Rgb([236 - grain, 232 - grain, 220 - grain])
        }
    });
    let mut out = Vec::new();
    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img);
    out
}

/// The window ([`State::pencil`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PencilUi {
    /// the camera: a device (`/dev/video0`, a DirectShow name, an AVFoundation index) or a
    /// phone's address
    pub source: String,
    /// the cameras found
    pub devices: Vec<String>,
    /// the address typed for a phone
    pub address: String,
    /// frames each drawing holds (1: on ones, 2: on twos)
    pub hold: u32,
    pub onion: bool,
    pub clean: bool,
    /// the layer shot onto (the painter's id), and how many shot
    pub layer: Option<u32>,
    pub shots: u32,
    /// the live picture as shown (onion skin in): its size, pixels and which camera
    /// picture it's of
    pub live: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub live_seq: u64,
    /// the last picture shot, as the camera saw it (the onion skin)
    pub last: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub note: String,
}

impl Default for PencilUi {
    fn default() -> Self {
        PencilUi {
            source: String::new(),
            devices: Vec::new(),
            address: String::new(),
            hold: 2,
            onion: true,
            clean: true,
            layer: None,
            shots: 0,
            live: None,
            live_seq: 0,
            last: None,
            note: String::new(),
        }
    }
}

/// The camera being read ([`Engine::camera`]): the newest picture (a JPEG) and how many
/// came, the reader's child process and its stop flag.
#[derive(Default)]
pub struct Camera {
    pub source: Option<String>,
    pub newest: Arc<Mutex<Option<Arc<Vec<u8>>>>>,
    pub seq: Arc<AtomicU64>,
    pub error: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
    child: Option<Arc<Mutex<Child>>>,
}

impl Camera {
    /// Stops reading.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(c) = self.child.take()
            && let Ok(mut c) = c.lock()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.source = None;
    }

    /// The newest picture and its number.
    pub fn newest(&self) -> Option<(u64, Arc<Vec<u8>>)> {
        let j = self.newest.lock().ok()?.clone()?;
        Some((self.seq.load(Ordering::Relaxed), j))
    }

    /// A picture come from the camera (the reader's, and tests').
    pub fn put(&self, jpeg: Vec<u8>) {
        if let Ok(mut n) = self.newest.lock() {
            *n = Some(Arc::new(jpeg));
            self.seq.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The cameras on this computer (Linux: `/dev/video*` that capture; elsewhere FFmpeg's
/// default).
pub fn devices() -> Vec<String> {
    if cfg!(target_os = "linux") {
        let mut v: Vec<String> = std::fs::read_dir("/dev")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path().to_string_lossy().to_string())
                    .filter(|p| p.starts_with("/dev/video"))
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by_key(|p| {
            p.trim_start_matches("/dev/video")
                .parse::<u32>()
                .unwrap_or(u32::MAX)
        });
        v
    } else if cfg!(target_os = "macos") {
        vec!["0".into()]
    } else {
        // (DirectShow needs a camera's name: FFmpeg lists them)
        krayumi_export::find_ffmpeg()
            .and_then(|ff| {
                Command::new(ff)
                    .args([
                        "-hide_banner",
                        "-list_devices",
                        "true",
                        "-f",
                        "dshow",
                        "-i",
                        "dummy",
                    ])
                    .stdin(Stdio::null())
                    .output()
                    .ok()
            })
            .map(|o| dshow_names(&String::from_utf8_lossy(&o.stderr)))
            .unwrap_or_default()
    }
}

/// The video cameras FFmpeg's DirectShow list names (`"Name" (video)`).
pub fn dshow_names(list: &str) -> Vec<String> {
    list.lines()
        .filter(|l| l.contains("(video)"))
        .filter_map(|l| {
            let a = l.find('"')?;
            let b = l[a + 1..].find('"')?;
            Some(l[a + 1..a + 1 + b].to_string())
        })
        .collect()
}

/// Whether a source is a phone's address (else a camera on this computer).
pub fn is_address(src: &str) -> bool {
    ["http://", "https://", "rtsp://", "rtmp://", "udp://"]
        .iter()
        .any(|p| src.starts_with(p))
}

/// FFmpeg's arguments: the camera (or the address) as JPEGs one after another, no wider
/// than [`LIVE`].
pub fn ffmpeg_args(src: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    if is_address(src) {
        a.extend(["-i".into(), src.into()]);
    } else if cfg!(target_os = "linux") {
        a.extend(["-f".into(), "v4l2".into(), "-i".into(), src.into()]);
    } else if cfg!(target_os = "macos") {
        a.extend([
            "-f".into(),
            "avfoundation".into(),
            "-framerate".into(),
            "30".into(),
            "-i".into(),
            src.into(),
        ]);
    } else {
        a.extend([
            "-f".into(),
            "dshow".into(),
            "-i".into(),
            format!("video={src}"),
        ]);
    }
    a.extend([
        "-vf".into(),
        format!("scale='min({LIVE},iw)':-2"),
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "mjpeg".into(),
        "-q:v".into(),
        "4".into(),
        "-".into(),
    ]);
    a
}

/// Starts reading `src` (any earlier reading stops).
pub fn start(e: &mut Engine, src: &str) {
    e.camera.stop();
    let mut cam = Camera::default();
    cam.source = Some(src.to_string());
    if src == SAMPLE {
        cam.put(sample_shot(0));
        e.camera = cam;
        return;
    }
    let fail = {
        let err = cam.error.clone();
        move |why: String| {
            if let Ok(mut e) = err.lock() {
                *e = Some(why);
            }
        }
    };
    let Some(ff) = krayumi_export::find_ffmpeg() else {
        fail("Capturing needs FFmpeg.".into());
        e.camera = cam;
        return;
    };
    let child = Command::new(ff)
        .args(ffmpeg_args(src))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(err) => {
            fail(format!("Couldn't start FFmpeg: {err}"));
            e.camera = cam;
            return;
        }
    };
    let Some(mut out) = child.stdout.take() else {
        e.camera = cam;
        return;
    };
    let (newest, seq, stop, err) = (
        cam.newest.clone(),
        cam.seq.clone(),
        cam.stop.clone(),
        cam.error.clone(),
    );
    cam.child = Some(Arc::new(Mutex::new(child)));
    let spawned = std::thread::Builder::new()
        .name("pencil-test camera".into())
        .spawn(move || {
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = vec![0u8; 1 << 16];
            let mut got_any = false;
            while !stop.load(Ordering::Relaxed) {
                match out.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
                let (jpegs, used) = video_ref::split_jpegs(&buf);
                if let Some(last) = jpegs.into_iter().last()
                    && let Ok(mut nn) = newest.lock()
                {
                    *nn = Some(Arc::new(last));
                    seq.fetch_add(1, Ordering::Relaxed);
                    got_any = true;
                }
                buf.drain(..used);
                // (a runaway picture: start again)
                if buf.len() > 32 << 20 {
                    buf.clear();
                }
            }
            if !got_any
                && !stop.load(Ordering::Relaxed)
                && let Ok(mut e) = err.lock()
            {
                *e = Some("No picture from the camera: is it plugged in and free?".into());
            }
        });
    if spawned.is_err() {
        fail("Couldn't start reading the camera.".into());
    }
    e.camera = cam;
}

/// The live picture as the window shows it: the camera's (RGB), with the last shot faded
/// over it when the onion skin is on (RGBA).
pub fn live_view(cam: (u32, u32, &[u8]), last: Option<(u32, u32, &[u8])>, onion: f32) -> Vec<u8> {
    let (w, h, rgb) = cam;
    let mut out: Vec<u8> = rgb
        .chunks(3)
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    let Some((lw, lh, lp)) = last.filter(|_| onion > 0.0) else {
        return out;
    };
    for y in 0..h {
        let sy = (y * lh / h.max(1)).min(lh.saturating_sub(1));
        for x in 0..w {
            let sx = (x * lw / w.max(1)).min(lw.saturating_sub(1));
            let s = ((sy * lw + sx) * 4) as usize;
            let o = ((y * w + x) * 4) as usize;
            // (the last shot's darks over the live picture, like tracing paper)
            for c in 0..3 {
                let a = out[o + c] as f32;
                let b = lp[s + c] as f32;
                out[o + c] = (a * (1.0 - onion) + a.min(b) * onion).round() as u8;
            }
            // a little tint, so the onion skin reads as the earlier drawing
            let dark = 255.0 - lp[s..s + 3].iter().map(|&v| v as f32).sum::<f32>() / 3.0;
            if dark > 40.0 {
                let k = onion * (dark / 255.0) * 0.6;
                out[o] = (out[o] as f32 * (1.0 - k) + 232.0 * k) as u8;
                out[o + 1] = (out[o + 1] as f32 * (1.0 - k) + 73.0 * k) as u8;
                out[o + 2] = (out[o + 2] as f32 * (1.0 - k) + 47.0 * k) as u8;
            }
        }
    }
    out
}

/// A camera picture as a drawing (canvas size, straight RGBA): cleaned (the paper goes) or
/// the photo fitted, centred.
pub fn drawing_of(pic: &paper::Pic, (cw, ch): (u32, u32), clean: bool) -> Vec<u8> {
    let (k, ox, oy) = paper::fit((pic.w, pic.h), (cw, ch));
    // cleaned: the paper's tone (its common brightness) goes; what's darker is pencil, as
    // strong as it's dark (a sketch is mostly paper: its darkest few pixels are the pencil)
    let lum = |p: &[u8]| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
    let (paper_tone, ink_tone) = if clean {
        let mut hist = [0u32; 256];
        for p in pic.rgb.chunks(3) {
            hist[lum(p).round().clamp(0.0, 255.0) as usize] += 1;
        }
        let n = (pic.w * pic.h).max(1) as f32;
        let at = |share: f32| {
            let mut c = 0.0;
            (0..256)
                .find(|&v| {
                    c += hist[v] as f32;
                    c / n >= share
                })
                .unwrap_or(255) as f32
        };
        let paper_tone = at(0.6);
        (paper_tone, at(0.002).min(paper_tone - 60.0))
    } else {
        (0.0, 0.0)
    };
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    for y in 0..ch {
        for x in 0..cw {
            let (sx, sy) = ((x as f32 - ox) / k, (y as f32 - oy) / k);
            if sx < 0.0 || sy < 0.0 || sx >= pic.w as f32 || sy >= pic.h as f32 {
                continue;
            }
            let s = ((sy as u32 * pic.w + sx as u32) * 3) as usize;
            let o = ((y * cw + x) * 4) as usize;
            let px = &pic.rgb[s..s + 3];
            if clean {
                let k = ((paper_tone - lum(px)) / (paper_tone - ink_tone).max(1.0)).clamp(0.0, 1.0);
                // (fainter than this: the paper's grain, smudges)
                if k > 0.22 {
                    let a = ((k - 0.22) / 0.78).sqrt();
                    out[o..o + 4].copy_from_slice(&[38, 38, 46, (a * 255.0).round() as u8]);
                }
            } else {
                out[o..o + 4].copy_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
    }
    out
}

fn track_of(s: &State, layer: u32) -> Option<usize> {
    s.sheet.tracks.iter().position(|t| t.layer == layer)
}

/// Opens the window: the cameras found, the first one read.
pub fn open(e: &mut Engine, s: &mut State) {
    let was = s.pencil.take().unwrap_or_default();
    let devs = devices();
    let source = if !was.source.is_empty() {
        was.source.clone()
    } else {
        devs.first().cloned().unwrap_or_default()
    };
    // (the layer shot onto: kept while it's there)
    let layer = was
        .layer
        .or(s.pencil_layer)
        .filter(|l| track_of(s, *l).is_some());
    s.pencil = Some(PencilUi {
        source: source.clone(),
        devices: devs,
        layer,
        live: None,
        live_seq: 0,
        note: if source.is_empty() {
            "No camera found: plug one in, or type a phone's camera address.".into()
        } else {
            String::new()
        },
        ..was
    });
    if !source.is_empty() && e.camera.source.as_deref() != Some(source.as_str()) {
        start(e, &source);
    }
}

/// The layer shots go on: the one already made, or a new "Pencil test" cel layer.
fn layer_for(e: &mut Engine, s: &mut State) -> Option<u32> {
    if let Some(l) = s
        .pencil
        .as_ref()
        .and_then(|u| u.layer)
        .filter(|l| track_of(s, *l).is_some())
    {
        return Some(l);
    }
    super::tools::new_named_layer(e, s, LAYER);
    frames::sync(e, s);
    let id = e.painter.active_layer();
    let ti = track_of(s, id)?;
    s.sheet.tracks[ti].kind = 'C';
    s.sheet.tracks[ti].cels.clear();
    if let Some(u) = s.pencil.as_mut() {
        u.layer = Some(id);
    }
    Some(id)
}

/// Shoots the camera's newest picture as the next drawing. Whether it did.
pub fn capture(e: &mut Engine, s: &mut State) -> bool {
    let Some((_, jpeg)) = e.camera.newest() else {
        if let Some(u) = s.pencil.as_mut() {
            u.note = "No picture from the camera yet.".into();
        }
        return false;
    };
    let Some((w, h, rgb)) = video_ref::decode(&jpeg) else {
        return false;
    };
    let Some(ui) = s.pencil.clone() else {
        return false;
    };
    frames::catch_up(e, s);
    let Some(layer) = layer_for(e, s) else {
        return false;
    };
    let pic = paper::Pic { w, h, rgb };
    let size = (e.painter.width(), e.painter.height());
    let px = drawing_of(&pic, size, ui.clean);
    let d = e.painter.new_drawing();
    frames::load_drawings(e, &[d]);
    e.painter.show_drawings(&[layer, d]);
    e.painter.replace_layer_rgba(layer, &px, true);
    // the next frame after what's shot: its cels laid end to end
    let Some(ti) = track_of(s, layer) else {
        return false;
    };
    let t = &mut s.sheet.tracks[ti];
    let hold = ui.hold.clamp(1, 4);
    // (right after the last drawing shot; blank exposures after it are taken over)
    let at = t
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing != 0)
        .map(|(f, c)| f + c.hold)
        .max()
        .unwrap_or(0);
    let mut spelt = t.spell((at + hold).max(t.end()));
    for x in &mut spelt[at as usize..(at + hold) as usize] {
        *x = (d, Mark::None);
    }
    t.unspell(&spelt);
    e.frames.undo.join = true;
    // (synced on the frame it went on, then the playhead on to the next)
    s.frame = at;
    frames::sync(e, s);
    s.frame = at + hold;
    frames::show(e, s);
    let last_rgba: Vec<u8> = pic
        .rgb
        .chunks(3)
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    // (the sample camera: the next drawing on the paper)
    if e.camera.source.as_deref() == Some(SAMPLE) {
        let n = s.pencil.as_ref().map_or(0, |u| u.shots) + 1;
        e.camera.put(sample_shot(n));
    }
    if let Some(u) = s.pencil.as_mut() {
        u.shots += 1;
        u.last = Some((w, h, Arc::new(last_rgba)));
        u.live_seq = 0;
        u.note = format!("Shot {} (frame {}).", u.shots, at + 1);
    }
    s.project.unsaved = true;
    true
}

/// Each frame while the window is open: the live picture made again when a new one came.
/// Whether it changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = s.pencil.as_ref() else {
        if e.camera.source.is_some() {
            e.camera.stop();
        }
        return false;
    };
    if let Some(err) = e.camera.error.lock().ok().and_then(|x| x.clone())
        && ui.note != err
    {
        if let Some(u) = s.pencil.as_mut() {
            u.note = err;
        }
        return true;
    }
    let Some((seq, jpeg)) = e.camera.newest() else {
        return false;
    };
    if seq == ui.live_seq {
        return false;
    }
    let Some((w, h, rgb)) = video_ref::decode(&jpeg) else {
        return false;
    };
    let last = ui.last.clone();
    let onion = if ui.onion { ONION } else { 0.0 };
    let px = live_view(
        (w, h, &rgb),
        last.as_ref().map(|(lw, lh, p)| (*lw, *lh, p.as_slice())),
        onion,
    );
    if let Some(u) = s.pencil.as_mut() {
        u.live = Some((w, h, Arc::new(px)));
        u.live_seq = seq;
    }
    true
}

/// While the camera's read: looked at 30 times a second.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    (s.pencil.is_some() && e.camera.source.is_some())
        .then(|| Instant::now() + Duration::from_millis(33))
}

/// Opens, closes, changes, shoots or plays. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == OPEN_SAMPLE {
        s.pencil = Some(PencilUi {
            source: SAMPLE.into(),
            devices: vec![SAMPLE.into()],
            ..Default::default()
        });
        start(e, SAMPLE);
        return true;
    }
    if name == CLOSE {
        // (the layer shot onto is remembered for next time)
        if let Some(u) = s.pencil.take() {
            s.pencil_layer = u.layer;
        }
        e.camera.stop();
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.pencil.is_none() {
        return true;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    match word {
        "capture" => {
            capture(e, s);
        }
        "source" => {
            if !arg.is_empty() {
                if let Some(u) = s.pencil.as_mut() {
                    u.source = arg.to_string();
                    u.live = None;
                    u.live_seq = 0;
                    u.note.clear();
                    if is_address(arg) {
                        u.address = arg.to_string();
                    }
                }
                start(e, arg);
            }
        }
        "hold" => {
            if let (Ok(n), Some(u)) = (arg.parse::<u32>(), s.pencil.as_mut()) {
                u.hold = n.clamp(1, 4);
            }
        }
        "onion" => {
            if let Some(u) = s.pencil.as_mut() {
                u.onion = arg != "off";
                u.live_seq = 0;
            }
        }
        "clean" => {
            if let Some(u) = s.pencil.as_mut() {
                u.clean = arg != "off";
            }
        }
        "play" => {
            // from the first shot, as a pencil test
            let first = s
                .pencil
                .as_ref()
                .and_then(|u| u.layer)
                .and_then(|l| track_of(s, l))
                .map_or(0, |ti| {
                    s.sheet.tracks[ti]
                        .spans()
                        .into_iter()
                        .find(|(_, c)| c.drawing != 0)
                        .map_or(0, |(f, _)| f)
                });
            s.frame = first;
            s.actions.push(crate::state::Action::Play);
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A webcam's picture of drawing `k`: a ball on paper, falling, its shadow growing.
    fn shot(k: u32) -> Vec<u8> {
        let (w, h) = (320u32, 240u32);
        let y0 = 40.0 + 6.0 * k as f32;
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            let d = ((x as f32 - 160.0).powi(2) + (y as f32 - y0).powi(2)).sqrt();
            if (d - 20.0).abs() < 2.0 {
                image::Rgb([60, 60, 70])
            } else {
                image::Rgb([236, 232, 222])
            }
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn twenty_four_drawings_shot_from_a_webcam_play_as_a_pencil_test_at_12_fps() {
        let (cw, ch) = (480, 270);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(cw, ch);
        e.tick(&mut s, Instant::now());
        s.fps = 24;
        // the window open on a camera (pictures put in as the reader would)
        s.pencil = Some(PencilUi {
            source: "/dev/video-test".into(),
            ..Default::default()
        });
        e.camera.source = Some("/dev/video-test".into());
        let tracks_before = s.sheet.tracks.len();
        for k in 0..24 {
            e.camera.put(shot(k));
            assert!(tick(&mut e, &mut s), "a new live picture");
            // the onion skin: from the second shot on, the last drawing shows over the live
            // picture (its ball's darks where the live ball isn't)
            if k > 0 {
                let (w, _, px) = s.pencil.as_ref().unwrap().live.clone().unwrap();
                let y_prev = (40.0 + 6.0 * (k - 1) as f32 - 20.0).round() as u32;
                let o = ((y_prev * w + 160) * 4) as usize;
                assert!(
                    px[o] < 225,
                    "shot {k}: the last drawing shows ({:?})",
                    &px[o..o + 3]
                );
            }
            assert!(apply(&mut e, &mut s, CAPTURE));
            // (the window's pass between shots)
            e.tick(&mut s, Instant::now());
        }
        assert_eq!(
            s.sheet.tracks.len(),
            tracks_before + 1,
            "a Pencil test layer"
        );
        let u = s.pencil.clone().unwrap();
        assert_eq!(u.shots, 24);
        let layer = u.layer.unwrap();
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .unwrap()
            .clone();
        // on twos at 24 fps: 12 drawings a second, 48 frames, each drawing its own
        assert_ne!(t.drawing_at(47), 0);
        assert_eq!(t.drawing_at(48), 0, "48 frames of drawings");
        let mut seen = std::collections::HashSet::new();
        for f in 0..48u32 {
            let d = t.drawing_at(f);
            assert_eq!(
                d,
                t.drawing_at(f - f % 2),
                "frame {f} holds its pair's drawing"
            );
            if f % 2 == 0 {
                assert!(seen.insert(d), "frame {f}: a new drawing");
            }
        }
        // cleaned: the paper's gone, the pencil kept, where the ball was drawn
        let px = e.drawing_rgba(t.drawing_at(0));
        let at = |x: u32, y: u32| px[((y * cw + x) * 4 + 3) as usize];
        assert_eq!(at(5, 5), 0, "no paper");
        let (k, ox, oy) = paper::fit((320, 240), (cw, ch));
        let (bx, by) = ((ox + 160.0 * k) as u32, (oy + 20.0 * k) as u32);
        assert!(
            (by.saturating_sub(2)..by + 3).any(|y| at(bx, y) > 100),
            "pencil kept"
        );
        // played: from the first shot
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}play")));
        assert_eq!(s.frame, 0);
        assert!(s.actions.contains(&crate::state::Action::Play));
        // each shot one undo step
        let n = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .unwrap()
            .cels
            .len();
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        let after = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .map_or(0, |t| t.cels.len());
        assert_eq!(after, n - 1);
    }

    #[test]
    fn cameras_and_addresses() {
        let list = "[dshow @ 0] \"HD Webcam\" (video)\n[dshow @ 0] \"Mic\" (audio)\n";
        assert_eq!(dshow_names(list), ["HD Webcam"]);
        assert!(is_address("http://192.168.1.20:8080/video"));
        assert!(!is_address("/dev/video0"));
        let a = ffmpeg_args("http://192.168.1.20:8080/video");
        assert!(
            a.windows(2)
                .any(|w| w[0] == "-i" && w[1].starts_with("http://"))
        );
        assert!(a.contains(&"mjpeg".to_string()));
    }

    #[test]
    fn the_photo_as_it_is_fills_the_canvas_fitted() {
        let pic = paper::Pic {
            w: 4,
            h: 2,
            rgb: vec![10; 24],
        };
        let px = drawing_of(&pic, (8, 8), false);
        // fitted: 8 × 4 in the middle, clear above and below
        assert_eq!(px[3], 0);
        assert_eq!(px[((3 * 8 + 3) * 4 + 3) as usize], 255);
    }
}
