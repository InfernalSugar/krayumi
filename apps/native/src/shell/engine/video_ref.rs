//! The reference video layer (S23-T15): a video (MP4, WebM, MOV…) under the drawing that
//! plays with the timeline, for rotoscoping and timing to live reference (acting, dance).
//!
//! - **In step by construction:** FFmpeg reads the video once, off the window's thread, at
//!   the project's frame rate (`fps=` filter), as small JPEGs kept in memory. Scene frame `f`
//!   shows the video's frame `f − offset`, so playback, scrubbing and stepping all show the
//!   frame the playhead is on, and the sound (placed by scene frame too) stays with it for as
//!   long as the video lasts.
//! - **How it looks:** as on a light table, multiplied into the canvas: its darks in a tint
//!   (grey, blue, red or green) or its own colours, its lights white, at an opacity. White
//!   paper takes it; paint keeps its own darkness (a black line stays black). The window
//!   draws it with the canvas's own map (`quads.wgsl` kind 7), so it turns, flips and zooms
//!   with the view; exports and the live preview multiply the same way ([`composite`]).
//! - **Exports leave it out** unless "Include in exports" is on (then a video or picture
//!   export of the open cut, at the project's rate, has it under the drawing the same way).
//! - **Saved with the project as a link** (the file's path; `extra.videoReference`): the
//!   video isn't copied into the project. A video that can't be found is said so.
//!
//! Actions: `Reference video: open <path>`, `… offset <scene frame>`, `… opacity <0–1>`,
//! `… tint grey|blue|red|green|colour`, `… show on|off`, `… export on|off`, `… here`
//! (its first frame on the playhead), `… sound` (its sound onto the timeline), `… remove`.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::Engine;
use crate::state::State;

pub const OPEN: &str = "Reference video…";
pub const CLOSE: &str = "Reference video close";
pub const PREFIX: &str = "Reference video: ";
/// (the card's changes, spelt out: practice checks look for them)
pub const OPACITY: &str = "Reference video: opacity ";
pub const TINT: &str = "Reference video: tint ";
pub const OFFSET: &str = "Reference video: offset ";
pub const HERE: &str = "Reference video: here";
/// The preview's longest side (pixels): enough to trace over, small enough to keep a few
/// minutes in memory.
pub const SIDE: u32 = 720;
/// The built-in sample (Help's live preview): a figure swaying, two seconds long.
pub const SAMPLE: &str = "sample:dancer";
/// The most frames read (ten minutes at 24 fps).
pub const MAX_FRAMES: usize = 14_400;

/// How the video looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Grey,
    Blue,
    Red,
    Green,
    /// its own colours
    Colour,
}

impl Tint {
    pub const ALL: [Tint; 5] = [Tint::Grey, Tint::Blue, Tint::Red, Tint::Green, Tint::Colour];

    pub fn id(self) -> &'static str {
        match self {
            Tint::Grey => "grey",
            Tint::Blue => "blue",
            Tint::Red => "red",
            Tint::Green => "green",
            Tint::Colour => "colour",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tint::Grey => "Grey",
            Tint::Blue => "Blue",
            Tint::Red => "Red",
            Tint::Green => "Green",
            Tint::Colour => "Colour",
        }
    }

    pub fn from_id(v: &str) -> Option<Tint> {
        Tint::ALL.into_iter().find(|t| t.id() == v)
    }

    /// The colour the video's darks take (light table).
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Tint::Grey => [40, 40, 46],
            Tint::Blue => [36, 82, 214],
            Tint::Red => [214, 52, 40],
            Tint::Green => [26, 150, 80],
            Tint::Colour => [0, 0, 0],
        }
    }
}

/// The reference video as the project keeps it ([`State::video_ref`]).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoRef {
    /// the video file (a link: never copied into the project)
    pub path: String,
    /// the scene frame its first frame is on
    pub offset: i64,
    /// 0–1
    pub opacity: f32,
    pub tint: Tint,
    pub shown: bool,
    /// in exports (off: never in them)
    pub export: bool,
}

impl VideoRef {
    pub fn new(path: &str) -> VideoRef {
        VideoRef {
            path: path.to_string(),
            offset: 0,
            opacity: 0.5,
            tint: Tint::Blue,
            shown: true,
            export: false,
        }
    }

    pub fn name(&self) -> String {
        if self.path == SAMPLE {
            return "Dancer (sample)".into();
        }
        Path::new(&self.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "path": self.path,
            "offset": self.offset,
            "opacity": self.opacity,
            "tint": self.tint.id(),
            "shown": self.shown,
            "export": self.export,
        })
    }

    pub fn from_json(v: Option<&serde_json::Value>) -> Option<VideoRef> {
        let v = v?.as_object()?;
        let path = v.get("path")?.as_str()?.to_string();
        if path.is_empty() {
            return None;
        }
        Some(VideoRef {
            path,
            offset: v.get("offset").and_then(|x| x.as_i64()).unwrap_or(0),
            opacity: v
                .get("opacity")
                .and_then(|x| x.as_f64())
                .unwrap_or(0.5)
                .clamp(0.0, 1.0) as f32,
            tint: v
                .get("tint")
                .and_then(|x| x.as_str())
                .and_then(Tint::from_id)
                .unwrap_or(Tint::Blue),
            shown: v.get("shown").and_then(|x| x.as_bool()).unwrap_or(true),
            export: v.get("export").and_then(|x| x.as_bool()).unwrap_or(false),
        })
    }
}

/// The frame showing now, ready to draw ([`State::video_pic`]): straight RGBA, `w` × `h`.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoPic {
    /// the video's frame
    pub frame: usize,
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// How the reading goes, for the card ([`State::video_status`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VideoStatus {
    pub frames: usize,
    pub reading: bool,
    pub error: Option<String>,
}

/// The card's state ([`State::video_card`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VideoCard {
    /// the offset as typed
    pub offset: String,
}

/// What the reading thread fills.
#[derive(Default)]
pub struct Shared {
    /// each frame, as a JPEG
    pub frames: Mutex<Vec<Arc<Vec<u8>>>>,
    /// the frames' size
    pub size: Mutex<(u32, u32)>,
    pub done: AtomicBool,
    pub error: Mutex<Option<String>>,
}

/// The engine's side: the video read (or being read), and the last frame made.
#[derive(Default)]
pub struct VideoFrames {
    /// what's read: the path and the frame rate
    pub key: Option<(String, u32)>,
    pub shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    /// the last picture made: its frame and look
    made: Option<(usize, String)>,
}

impl Drop for VideoFrames {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl VideoFrames {
    /// How many frames are read so far.
    pub fn len(&self) -> usize {
        self.shared.frames.lock().map_or(0, |f| f.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn reading(&self) -> bool {
        self.key.is_some() && !self.shared.done.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }

    /// Frame `i`'s JPEG.
    pub fn jpeg(&self, i: usize) -> Option<Arc<Vec<u8>>> {
        self.shared.frames.lock().ok()?.get(i).cloned()
    }

    /// Every frame read so far (for an export).
    pub fn all(&self) -> Vec<Arc<Vec<u8>>> {
        self.shared
            .frames
            .lock()
            .map(|f| f.clone())
            .unwrap_or_default()
    }
}

/// FFmpeg's arguments: the video at `fps`, fitted inside [`SIDE`], as JPEGs one after
/// another.
pub fn ffmpeg_args(path: &str, fps: u32) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        path.into(),
        "-an".into(),
        "-frames:v".into(),
        MAX_FRAMES.to_string(),
        "-vf".into(),
        format!(
            "fps={fps},scale=w={SIDE}:h={SIDE}:force_original_aspect_ratio=decrease:flags=bilinear"
        ),
        "-f".into(),
        "image2pipe".into(),
        "-c:v".into(),
        "mjpeg".into(),
        "-q:v".into(),
        "4".into(),
        "-".into(),
    ]
}

/// JPEGs one after another split into pictures: each from its start (FF D8) to its end
/// (FF D9). Returns the pictures and what's left (a picture not all here yet).
pub fn split_jpegs(buf: &[u8]) -> (Vec<Vec<u8>>, usize) {
    let mut out = Vec::new();
    let mut at = 0;
    let mut start: Option<usize> = None;
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] == 0xFF {
            match (start, buf[i + 1]) {
                (None, 0xD8) => {
                    start = Some(i);
                    i += 2;
                    continue;
                }
                (Some(s), 0xD9) => {
                    out.push(buf[s..i + 2].to_vec());
                    start = None;
                    at = i + 2;
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        i += 1;
    }
    (out, start.unwrap_or(at).min(buf.len()))
}

/// The sample's frames: a figure swaying and stepping on a pale floor, at `fps` for two
/// seconds, as JPEGs.
pub fn sample_frames(fps: u32) -> (Vec<Arc<Vec<u8>>>, (u32, u32)) {
    let (w, h) = (256u32, 144u32);
    let n = (fps.max(1) * 2) as usize;
    let frames = (0..n)
        .map(|k| {
            let t = k as f32 / n as f32 * std::f32::consts::TAU;
            let (cx, bob) = (128.0 + 40.0 * t.sin(), 6.0 * (2.0 * t).sin().abs());
            let mut img = image::RgbImage::from_pixel(w, h, image::Rgb([232, 230, 224]));
            let mut disc = |x0: f32, y0: f32, r: f32, c: u8| {
                for y in 0..h {
                    for x in 0..w {
                        let (dx, dy) = (x as f32 - x0, y as f32 - y0);
                        if dx * dx + dy * dy <= r * r {
                            img.put_pixel(x, y, image::Rgb([c, c, c.saturating_add(8)]));
                        }
                    }
                }
            };
            // head, body, and feet stepping
            disc(cx, 40.0 - bob, 12.0, 40);
            for i in 0..9 {
                disc(
                    cx + 3.0 * t.cos() * i as f32 / 8.0,
                    58.0 + i as f32 * 6.0 - bob,
                    9.0,
                    60,
                );
            }
            disc(cx - 14.0 + 10.0 * t.sin(), 124.0, 7.0, 50);
            disc(cx + 14.0 - 10.0 * t.sin(), 124.0, 7.0, 50);
            let mut jpeg = Vec::new();
            let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
                .encode_image(&img);
            Arc::new(jpeg)
        })
        .collect();
    (frames, (w, h))
}

/// Reads the video in the background (any earlier read stops).
fn start_reading(e: &mut Engine, path: &str, fps: u32) {
    e.video.stop.store(true, Ordering::Relaxed);
    let shared = Arc::new(Shared::default());
    let stop = Arc::new(AtomicBool::new(false));
    e.video = VideoFrames {
        key: Some((path.to_string(), fps)),
        shared: shared.clone(),
        stop: stop.clone(),
        made: None,
    };
    let fail = |why: String| {
        if let Ok(mut e) = shared.error.lock() {
            *e = Some(why);
        }
        shared.done.store(true, Ordering::Relaxed);
    };
    if path == SAMPLE {
        let (frames, size) = sample_frames(fps);
        if let (Ok(mut f), Ok(mut s)) = (shared.frames.lock(), shared.size.lock()) {
            *f = frames;
            *s = size;
        }
        shared.done.store(true, Ordering::Relaxed);
        return;
    }
    if !Path::new(path).is_file() {
        fail(format!("Can't find the video: {path}"));
        return;
    }
    let Some(ffmpeg) = krayumi_export::find_ffmpeg() else {
        fail("Showing a reference video needs FFmpeg.".into());
        return;
    };
    let child = Command::new(&ffmpeg)
        .args(ffmpeg_args(path, fps))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(err) => {
            fail(format!("Couldn't start FFmpeg: {err}"));
            return;
        }
    };
    let sh = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("video-ref".into())
        .spawn(move || {
            crate::priority::lower_this_thread(5);
            let Some(mut out) = child.stdout.take() else {
                return;
            };
            let mut buf: Vec<u8> = Vec::with_capacity(1 << 20);
            let mut chunk = vec![0u8; 1 << 16];
            let mut first = true;
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let n = match out.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };
                buf.extend_from_slice(&chunk[..n]);
                let (pics, rest) = split_jpegs(&buf);
                if !pics.is_empty() {
                    if first
                        && let Ok(img) = image::load_from_memory(&pics[0])
                        && let Ok(mut s) = sh.size.lock()
                    {
                        *s = (img.width(), img.height());
                        first = false;
                    }
                    if let Ok(mut f) = sh.frames.lock() {
                        f.extend(pics.into_iter().map(Arc::new));
                    }
                }
                buf.drain(..rest);
            }
            let _ = child.kill();
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = e.read_to_string(&mut err);
            }
            let _ = child.wait();
            if sh.frames.lock().map_or(true, |f| f.is_empty())
                && !stop.load(Ordering::Relaxed)
                && let Ok(mut e) = sh.error.lock()
            {
                let why = err.lines().last().unwrap_or("no frames came").trim();
                *e = Some(format!("FFmpeg couldn't read the video: {why}"));
            }
            sh.done.store(true, Ordering::Relaxed);
        });
    if spawned.is_err() {
        fail("Couldn't start reading the video.".into());
    }
}

/// The video's frame for scene frame `scene` (None: before it starts or after it ends).
pub fn frame_at(v: &VideoRef, scene: i64, len: usize) -> Option<usize> {
    let i = scene - v.offset;
    (i >= 0 && (i as usize) < len).then_some(i as usize)
}

/// The scene frame the playhead is on.
pub fn scene_frame(s: &State) -> i64 {
    s.sound.cut_start + s.frame as i64
}

/// What a video pixel multiplies the canvas by, as on a light table (as the window's
/// shader: `quads.wgsl` kind 7): its darks in the tint and its lights white (or its own
/// colours), at the opacity. White paper takes it; paint as dark as it is stays so.
pub fn look(rgb: [u8; 3], v: &VideoRef) -> [f32; 3] {
    let op = v.opacity.clamp(0.0, 1.0);
    let c = rgb.map(|x| x as f32 / 255.0);
    let by = match v.tint {
        Tint::Colour => c,
        t => {
            // (Rec. 709 luma: its darks in the tint, its lights white)
            let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            t.rgb()
                .map(|x| x as f32 / 255.0 + (1.0 - x as f32 / 255.0) * lum)
        }
    };
    by.map(|b| 1.0 + (b - 1.0) * op)
}

/// A frame (JPEG) decoded to RGB.
pub fn decode(jpeg: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(jpeg).ok()?.to_rgb8();
    Some((img.width(), img.height(), img.into_raw()))
}

/// Where the video sits on a `dw` × `dh` canvas: fitted inside it, centred (x, y, w, h).
pub fn fitted(vw: u32, vh: u32, dw: u32, dh: u32) -> [f32; 4] {
    let k = (dw as f32 / vw.max(1) as f32).min(dh as f32 / vh.max(1) as f32);
    let (w, h) = (vw as f32 * k, vh as f32 * k);
    [(dw as f32 - w) / 2.0, (dh as f32 - h) / 2.0, w, h]
}

/// Puts a frame into a rendered picture (straight RGBA over paper, `w` × `h`, the canvas at
/// that size) as the window shows it: multiplied in, as on a light table.
pub fn composite(px: &mut [u8], (w, h): (u32, u32), jpeg: &[u8], v: &VideoRef) {
    let Some((vw, vh, rgb)) = decode(jpeg) else {
        return;
    };
    let [x0, y0, fw, fh] = fitted(vw, vh, w, h);
    let (xa, ya) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
    let (xb, yb) = (
        ((x0 + fw).ceil() as u32).min(w),
        ((y0 + fh).ceil() as u32).min(h),
    );
    for y in ya..yb {
        let sy = (((y as f32 + 0.5 - y0) / fh * vh as f32) as u32).min(vh - 1);
        for x in xa..xb {
            let sx = (((x as f32 + 0.5 - x0) / fw * vw as f32) as u32).min(vw - 1);
            let s = ((sy * vw + sx) * 3) as usize;
            let k = look([rgb[s], rgb[s + 1], rgb[s + 2]], v);
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                px[o + c] = (px[o + c] as f32 * k[c]).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Opens, closes or changes the reference video. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        // (none yet: the video asked for first, from Film › Sound and video as from the
        // ruler; the card used to open and shut at once, doing nothing)
        if s.video_ref.is_none() {
            s.actions.push(crate::state::Action::Other(
                super::files::PICK_VIDEO_REF.into(),
            ));
            return true;
        }
        s.video_card = Some(VideoCard {
            offset: s
                .video_ref
                .as_ref()
                .map(|v| (v.offset + 1).to_string())
                .unwrap_or_default(),
        });
        return true;
    }
    if name == CLOSE {
        s.video_card = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    match word {
        "open" if !arg.is_empty() => {
            let keep = s.video_ref.as_ref().map(|v| (v.opacity, v.tint));
            let mut v = VideoRef::new(arg);
            if let Some((o, t)) = keep {
                (v.opacity, v.tint) = (o, t);
            }
            // (its first frame on the scene's first frame)
            s.video_ref = Some(v);
            s.video_pic = None;
            e.video = VideoFrames::default();
            s.project.unsaved = true;
        }
        "remove" => {
            s.video_ref = None;
            s.video_pic = None;
            e.video = VideoFrames::default();
            s.project.unsaved = true;
        }
        "sound" => {
            if let Some(v) = s.video_ref.clone() {
                add_its_sound(e, s, &v);
            }
        }
        _ => {
            let here = scene_frame(s);
            let Some(v) = s.video_ref.as_mut() else {
                return true;
            };
            let before = v.clone();
            match word {
                "offset" => {
                    if let Ok(n) = arg.parse::<i64>() {
                        v.offset = n.clamp(-1_000_000, 1_000_000);
                    }
                }
                "here" => v.offset = here,
                "opacity" => {
                    if let Ok(o) = arg.parse::<f32>()
                        && o.is_finite()
                    {
                        v.opacity = o.clamp(0.0, 1.0);
                    }
                }
                "tint" => {
                    if let Some(t) = Tint::from_id(arg) {
                        v.tint = t;
                    }
                }
                "show" => v.shown = arg != "off",
                "export" => v.export = arg == "on",
                _ => {}
            }
            if *v != before {
                s.project.unsaved = true;
                if let Some(c) = s.video_card.as_mut()
                    && before.offset != v.offset
                {
                    c.offset = (v.offset + 1).to_string();
                }
            }
        }
    }
    true
}

/// The video's own sound onto the timeline, where its first frame is.
fn add_its_sound(e: &mut Engine, s: &mut State, v: &VideoRef) {
    let Some(ffmpeg) = krayumi_export::find_ffmpeg() else {
        s.project.note = "Taking a video's sound needs FFmpeg.".into();
        return;
    };
    let out = Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-i",
            &v.path,
            "-vn",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-f",
            "wav",
            "-",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() && o.stdout.len() > 44 => {
            let (frame, start) = (s.frame, s.sound.cut_start);
            // (a sound is added where the playhead is: put it on the video's first frame)
            let at = (v.offset - start).max(0) as u32;
            s.frame = at;
            let name = format!("{}.wav", v.name());
            super::sound::add_sound(e, s, &name, o.stdout);
            s.frame = frame;
        }
        _ => s.project.note = "This video has no sound to take.".into(),
    }
}

/// Keeps the video read (for the project's rate) and the frame under the playhead made.
/// Returns whether the picture changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(v) = s.video_ref.clone() else {
        if s.video_pic.is_some() {
            s.video_pic = None;
            return true;
        }
        return false;
    };
    let fps = s.fps.max(1);
    if e.video.key.as_ref() != Some(&(v.path.clone(), fps)) {
        start_reading(e, &v.path, fps);
    }
    let status = VideoStatus {
        frames: e.video.len(),
        reading: e.video.reading(),
        error: e.video.error(),
    };
    let mut changed = false;
    if s.video_status != status {
        s.video_status = status;
        changed = true;
    }
    if !v.shown {
        let had = s.video_pic.take().is_some();
        e.video.made = None;
        return had || changed;
    }
    let len = e.video.len();
    let Some(i) = frame_at(&v, scene_frame(s), len) else {
        e.video.made = None;
        return s.video_pic.take().is_some() || changed;
    };
    // (the frame's own pixels: how it looks is the window's shader's, at draw time)
    let look_key = String::new();
    if e.video.made.as_ref() == Some(&(i, look_key.clone())) {
        return changed;
    }
    let Some(jpeg) = e.video.jpeg(i) else {
        return changed;
    };
    let Some((w, h, rgb)) = decode(&jpeg) else {
        return changed;
    };
    s.video_pic = Some(VideoPic {
        frame: i,
        w,
        h,
        rgba: Arc::new(
            rgb.as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
        ),
    });
    e.video.made = Some((i, look_key));
    true
}

/// While it's being read, it's looked at ten times a second.
pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    (s.video_ref.is_some() && e.video.reading())
        .then(|| Instant::now() + Duration::from_millis(100))
}

/// What an export needs to put the video under its frames: every frame, the look, and the
/// video's frame the export's first frame shows (None: not in this export).
#[derive(Clone)]
pub struct ExportVideo {
    pub frames: Arc<Vec<Arc<Vec<u8>>>>,
    pub look: VideoRef,
    pub first: i64,
}

impl ExportVideo {
    /// The JPEG for output frame `n`.
    pub fn jpeg(&self, n: u32) -> Option<&[u8]> {
        let i = self.first + n as i64;
        (i >= 0)
            .then(|| self.frames.get(i as usize))
            .flatten()
            .map(|j| j.as_slice())
    }
}

/// The video for an export of cut frames `first..` at `fps` (only with "Include in exports"
/// on, at the project's own rate: frame for frame).
pub fn for_export(e: &Engine, s: &State, first: u32, fps: u32) -> Option<ExportVideo> {
    let v = s.video_ref.as_ref().filter(|v| v.export && v.shown)?;
    if fps != s.fps.max(1) || e.video.is_empty() {
        return None;
    }
    Some(ExportVideo {
        frames: Arc::new(e.video.all()),
        look: v.clone(),
        first: s.sound.cut_start + first as i64 - v.offset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpegs_one_after_another_are_split() {
        let a = [0xFF, 0xD8, 1, 2, 0xFF, 0x00, 3, 0xFF, 0xD9];
        let b = [0xFF, 0xD8, 9, 9, 0xFF, 0xD9];
        let mut buf = a.to_vec();
        buf.extend_from_slice(&b);
        buf.extend_from_slice(&[0xFF, 0xD8, 7]);
        let (pics, rest) = split_jpegs(&buf);
        assert_eq!(pics, vec![a.to_vec(), b.to_vec()]);
        assert_eq!(&buf[rest..], &[0xFF, 0xD8, 7]);
    }

    #[test]
    fn the_playhead_picks_the_videos_frame() {
        let mut v = VideoRef::new("/v/dance.mp4");
        v.offset = 10;
        assert_eq!(frame_at(&v, 9, 100), None);
        assert_eq!(frame_at(&v, 10, 100), Some(0));
        assert_eq!(frame_at(&v, 109, 100), Some(99));
        assert_eq!(frame_at(&v, 110, 100), None);
    }

    #[test]
    fn a_light_table_keeps_the_lines_and_tints_the_paper() {
        let mut v = VideoRef::new("x");
        v.opacity = 1.0;
        v.tint = Tint::Grey;
        // black video: the paper becomes the tint; white video: nothing changes
        let k = look([0, 0, 0], &v);
        assert!((k[0] - 40.0 / 255.0).abs() < 1e-4 && (k[2] - 46.0 / 255.0).abs() < 1e-4);
        assert_eq!(look([255, 255, 255], &v), [1.0; 3]);
        // a black line stays black over any of it
        let mut px = vec![0u8, 0, 0, 255, 255, 255, 255, 255];
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
            .encode_image(&image::RgbImage::from_pixel(2, 1, image::Rgb([0, 0, 0])))
            .unwrap();
        composite(&mut px, (2, 1), &jpeg, &v);
        assert_eq!(&px[..3], &[0, 0, 0], "the line");
        assert!(px[4] < 60, "the paper took the tint: {}", px[4]);
        // its own colours at half: halfway to them
        v.tint = Tint::Colour;
        v.opacity = 0.5;
        let k = look([0, 255, 255], &v);
        assert!((k[0] - 0.5).abs() < 1e-4 && (k[1] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn its_settings_are_kept_with_the_project() {
        let mut v = VideoRef::new("/home/me/ref.mov");
        v.offset = -4;
        v.opacity = 0.3;
        v.tint = Tint::Red;
        v.export = true;
        assert_eq!(VideoRef::from_json(Some(&v.to_json())), Some(v));
        assert_eq!(VideoRef::from_json(None), None);
    }

    /// A frame's pixels as FFmpeg gives them on their own (RGB).
    fn ffmpeg_frame(ffmpeg: &Path, video: &Path, k: usize, (w, h): (u32, u32)) -> Vec<u8> {
        let out = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(video)
            .args([
                "-vf",
                &format!("fps=24,select=eq(n\\,{k})"),
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                &format!("{w}x{h}"),
                "-",
            ])
            .output()
            .unwrap();
        out.stdout
    }

    fn diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as f64 - *y as f64).abs())
            .sum::<f64>()
            / a.len().max(1) as f64
    }

    #[test]
    fn a_minute_of_video_keeps_in_step_and_exports_leave_it_out() {
        use crate::shell::engine::Engine;
        let Some(ffmpeg) = krayumi_export::find_ffmpeg() else {
            eprintln!("no FFmpeg: skipped");
            return;
        };
        let d = std::env::temp_dir().join(format!("krayumi-videoref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let video = d.join("dance.mp4");
        // a minute at 24 fps whose every frame differs (testsrc2 moves)
        assert!(
            Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("testsrc2=size=160x90:rate=24:duration=60")
                .args(["-pix_fmt", "yuv420p", "-preset", "ultrafast"])
                .arg(&video)
                .status()
                .unwrap()
                .success()
        );
        let mut s = State::demo();
        s.sheet.demo = false;
        s.fps = 24;
        s.frame = 0;
        let mut e = Engine::new(400, 300);
        e.tick(&mut s, Instant::now());
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}open {}", video.display())
        ));
        let t = Instant::now();
        loop {
            tick(&mut e, &mut s);
            if !e.video.reading() || t.elapsed() > Duration::from_secs(180) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(s.video_status.error, None);
        assert_eq!(e.video.len(), 24 * 60, "every frame of the minute");
        // the frame the playhead is on is the video's frame there, all the minute long:
        // closer to FFmpeg's own frame k than to its neighbours
        let cut0 = s.sound.cut_start;
        for k in [1usize, 720, 1438] {
            s.frame = (k as i64 - cut0) as u32;
            tick(&mut e, &mut s);
            let pic = s.video_pic.clone().expect("a frame shows");
            assert_eq!(pic.frame, k);
            let (w, h, ours) = decode(&e.video.jpeg(k).unwrap()).unwrap();
            let at = |n: usize| ffmpeg_frame(&ffmpeg, &video, n, (w, h));
            let (here, before, after) = (
                diff(&ours, &at(k)),
                diff(&ours, &at(k - 1)),
                diff(&ours, &at(k + 1)),
            );
            assert!(
                here < before && here < after,
                "frame {k}: {here} vs {before}, {after}"
            );
        }
        // moved along: scene frame 10 + k shows its frame k
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}offset 10")));
        s.frame = (20 - cut0) as u32;
        tick(&mut e, &mut s);
        assert_eq!(s.video_pic.as_ref().map(|p| p.frame), Some(10));
        // exports leave it out, unless asked
        assert!(for_export(&e, &s, 0, 24).is_none());
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}export on")));
        let x = for_export(&e, &s, 5, 24).expect("asked for");
        assert_eq!(x.first, cut0 + 5 - 10);
        assert!(
            for_export(&e, &s, 5, 12).is_none(),
            "another rate: frames wouldn't match"
        );
        // a light table darkens the paper only where the video is dark
        let mut px = vec![255u8; 160 * 90 * 4];
        composite(&mut px, (160, 90), x.jpeg(20).unwrap(), &x.look);
        assert!(px.chunks(4).any(|p| p[0] < 250), "some of the video shows");
        let _ = std::fs::remove_dir_all(&d);
    }
}
