//! Frames in, for rotoscoping, as the current app's (`rotoscope.ts`, `video_in.rs`, the
//! page's `importFrames`): an image sequence (numbered pictures, in number order) or a
//! video's frames (FFmpeg, at the project's frame rate) become drawings on a new layer under
//! the others, half see-through, one a frame from the frame shown; each fitted inside the
//! canvas. Read off the window's thread, a few frames a tick into the painter (and put away
//! to the frame store as it goes); Stop keeps what came.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

use super::Engine;
use super::frames::sheet::{Mark, Track};
use crate::state::State;

/// The most frames one import takes (a minute and a bit at 24 fps).
pub const MAX_FRAMES: u32 = 2000;
/// The pictures an image sequence takes.
pub const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
/// The videos FFmpeg reads for frames.
pub const VIDEOS: [&str; 7] = ["mp4", "mov", "m4v", "webm", "mkv", "avi", "gif"];

/// Names compared as people number them ("walk2" before "walk10"), case aside.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    collation_key(a).cmp(&collation_key(b))
}

/// A name's place as the current app's `Intl.Collator(undefined, {numeric: true,
/// sensitivity: 'base'})` orders it (ICU's root order at its primary strength): spaces,
/// then punctuation and symbols (in ICU's order), then numbers by their value, then
/// letters; case and accents not counted.
fn collation_key(s: &str) -> Vec<(u8, u64, String)> {
    use unicode_normalization::UnicodeNormalization;
    // (ICU's root order of the ASCII punctuation and symbols)
    const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let mut key = Vec::new();
    let mut chars = s
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = String::from(c);
            while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
                digits.push(d);
                chars.next();
            }
            let t = digits.trim_start_matches('0');
            // (by value: its length, then its digits)
            key.push((3, t.len() as u64, t.to_string()));
        } else if c.is_whitespace() {
            key.push((0, 0, String::new()));
        } else if let Some(i) = PUNCT.find(c) {
            key.push((1, i as u64, String::new()));
        } else if c.is_alphabetic() {
            key.push((4, 0, c.to_lowercase().collect()));
        } else {
            key.push((2, c as u64, String::new()));
        }
    }
    key
}

/// Where a picture of `w`×`h` goes inside `cw`×`ch`: as large as fits, centred.
pub fn fit_inside(w: f32, h: f32, cw: f32, ch: f32) -> (f32, f32, f32, f32) {
    let wide = cw / w <= ch / h;
    let (fw, fh) = if wide {
        (cw, h * cw / w)
    } else {
        (w * ch / h, ch)
    };
    ((cw - fw) / 2.0, (ch - fh) / 2.0, fw, fh)
}

/// Drawings put on a track from `from`, each held `hold` frames (in place).
pub fn place_frames(t: &mut Track, from: u32, drawings: &[u32], hold: u32) {
    place_held(t, from, drawings, &vec![hold; drawings.len()]);
}

/// Drawings put on a track from `from`, each held its own number of frames (in place).
pub fn place_held(t: &mut Track, from: u32, drawings: &[u32], holds: &[u32]) {
    let total: u32 = holds.iter().map(|h| (*h).max(1)).sum();
    let mut f = t.spell(from + total);
    let mut at = from;
    for (d, h) in drawings.iter().zip(holds) {
        for _ in 0..(*h).max(1) {
            f[at as usize] = (*d, Mark::None);
            at += 1;
        }
    }
    t.unspell(&f);
}

/// A layer name from a file name ("walk_0001.png" → "walk").
pub fn sequence_name(file: &str) -> String {
    // (as the current app's: the type taken off (`/\.[^.]+$/`), then a number at the end
    // with what separates it (`/[\s._-]*\d+$/`))
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let base = match base.rfind('.') {
        Some(i) if i + 1 < base.len() => &base[..i],
        _ => base,
    };
    let t = base.trim_end_matches(|c: char| c.is_ascii_digit());
    let t = if t.len() < base.len() {
        t.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-'))
    } else {
        base
    };
    let t = t.trim();
    if t.is_empty() {
        "Reference".into()
    } else {
        t.into()
    }
}

/// The pictures of the sequence `first` is one of: those beside it sharing its name, in
/// number order.
pub fn sequence_of(first: &Path) -> Vec<PathBuf> {
    let Some(dir) = first.parent() else {
        return vec![first.to_path_buf()];
    };
    let name = sequence_name(&first.to_string_lossy());
    let ext = |p: &Path| {
        p.extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| PICTURES.contains(&ext(p).as_str()))
                .filter(|p| sequence_name(&p.to_string_lossy()) == name)
                .collect()
        })
        .unwrap_or_default();
    if v.is_empty() {
        v.push(first.to_path_buf());
    }
    v.sort_by(|a, b| {
        natural_cmp(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    v.truncate(MAX_FRAMES as usize);
    v
}

/// A picture read and fitted inside the canvas (straight RGBA, canvas size).
fn picture_frame(path: &Path, cw: u32, ch: u32) -> Result<Vec<u8>, String> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|_| format!("{name} isn’t a picture the app can read"))?
        .decode()
        .map_err(|_| format!("{name} isn’t a picture the app can read"))?;
    Ok(fitted(img, cw, ch, false))
}

/// A picture fitted inside the canvas, centred (straight RGBA, canvas size); with `hard`
/// (a GIF's frames: pixel art, mostly), made two or more times bigger it keeps its hard
/// pixels.
fn fitted(img: image::DynamicImage, cw: u32, ch: u32, hard: bool) -> Vec<u8> {
    let (x, y, w, h) = fit_inside(
        img.width() as f32,
        img.height() as f32,
        cw as f32,
        ch as f32,
    );
    let filter = if hard && w >= img.width() as f32 * 2.0 {
        image::imageops::FilterType::Nearest
    } else {
        image::imageops::FilterType::CatmullRom
    };
    let scaled = img
        .resize_exact(w.round().max(1.0) as u32, h.round().max(1.0) as u32, filter)
        .to_rgba8();
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    let (ox, oy) = (x.round() as i64, y.round() as i64);
    for (py, row) in scaled.rows().enumerate() {
        let ty = oy + py as i64;
        if ty < 0 || ty >= ch as i64 {
            continue;
        }
        for (px, p) in row.enumerate() {
            let tx = ox + px as i64;
            if tx < 0 || tx >= cw as i64 {
                continue;
            }
            let i = ((ty as u32 * cw + tx as u32) * 4) as usize;
            out[i..i + 4].copy_from_slice(&p.0);
        }
    }
    out
}

/// FFmpeg's arguments: frames at `fps`, fitted inside `w`×`h`, as raw RGBA.
pub fn video_args(video: &Path, w: u32, h: u32, fps: u32) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
        "-an".into(),
        "-frames:v".into(),
        MAX_FRAMES.to_string(),
        "-vf".into(),
        format!(
            "fps={fps},scale={w}:{h}:force_original_aspect_ratio=decrease,\
             format=rgba,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0"
        ),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "-".into(),
    ]
}

/// What comes from the reading thread.
enum Msg {
    /// a frame as the frame store keeps it (made and packed on the reading thread: the
    /// window's only files it), and how many timeline frames it holds
    Frame(Option<Made>, u32),
    Done(Result<(), String>),
}

/// An import going on.
#[derive(Default)]
pub struct Importing {
    rx: Option<mpsc::Receiver<Msg>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// the layer the frames go on (0: not made yet), its name, the frame they start on,
    /// the drawings made, the layer the person was drawing on, how deep undo was before
    layer: u32,
    name: String,
    from: u32,
    ids: Vec<u32>,
    drawing_on: u32,
    depth: usize,
    /// each drawing's hold (a GIF's frames: their delays)
    holds: Vec<u32>,
    /// the frames are the drawing itself (paper animation): the layer on top, as opaque as
    /// any, not a reference under the rest
    pub own: bool,
    /// how many pictures had no pegs found (paper animation: the reading thread counts)
    pub paper_unpegged: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    /// how many pictures couldn't be read and were skipped (paper animation)
    pub paper_skipped: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
}

/// Whether an import is going on (for the status card).
pub fn busy(e: &Engine) -> bool {
    e.importing.rx.is_some()
}

/// How many frames have come.
pub fn count(e: &Engine) -> usize {
    e.importing.ids.len()
}

fn begin(
    e: &mut Engine,
    s: &mut State,
    name: String,
    rx: mpsc::Receiver<Msg>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    s.playing = false;
    e.importing = Importing {
        rx: Some(rx),
        stop,
        layer: 0,
        name,
        from: s.frame,
        ids: Vec::new(),
        drawing_on: e.painter.active_layer(),
        depth: e.painter.undo_depth(),
        holds: Vec::new(),
        own: false,
        paper_unpegged: None,
        paper_skipped: None,
    };
    s.project.note = "Importing…".into();
    s.frames_in = Some(0);
}

/// An image sequence: `first` and the numbered pictures beside it.
pub fn import_sequence(e: &mut Engine, s: &mut State, first: &Path) {
    if busy(e) {
        return;
    }
    let files = sequence_of(first);
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let (tx, rx) = mpsc::sync_channel(4);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st = stop.clone();
    let name = sequence_name(&first.to_string_lossy());
    let spawned = std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            for (i, f) in files.into_iter().enumerate() {
                if st.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                match picture_frame(&f, cw, ch) {
                    Ok(px) => {
                        if tx.send(Msg::Frame(made(cw, ch, &px, i == 0), 1)).is_err() {
                            return;
                        }
                    }
                    Err(m) => {
                        let _ = tx.send(Msg::Done(Err(m)));
                        return;
                    }
                }
            }
            let _ = tx.send(Msg::Done(Ok(())));
        });
    if spawned.is_ok() {
        begin(e, s, name, rx, stop);
    }
}

/// A folder of scans or photos of a paper animation (S23-T12): each lined up by its pegs and
/// cleaned (`paper`), a drawing each on a new layer on top, held `opts.hold` frames.
pub fn import_paper(
    e: &mut Engine,
    s: &mut State,
    files: Vec<PathBuf>,
    opts: super::paper::PaperOpts,
) {
    if busy(e) || files.is_empty() {
        return;
    }
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let (tx, rx) = mpsc::sync_channel(4);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st = stop.clone();
    let unpegged = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let un = unpegged.clone();
    let skipped = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sk = skipped.clone();
    let hold = opts.hold.clamp(1, 4);
    let spawned = std::thread::Builder::new()
        .name("paper import".into())
        .spawn(move || {
            let r = super::paper::process(&files, (cw, ch), &opts, &mut |i, px| {
                !st.load(std::sync::atomic::Ordering::Relaxed)
                    && tx.send(Msg::Frame(made(cw, ch, &px, i == 0), hold)).is_ok()
            });
            match r {
                Ok((n, skipped)) => {
                    un.store(n, std::sync::atomic::Ordering::Relaxed);
                    sk.store(skipped, std::sync::atomic::Ordering::Relaxed);
                    let _ = tx.send(Msg::Done(Ok(())));
                }
                Err(m) => {
                    let _ = tx.send(Msg::Done(Err(m)));
                }
            }
        });
    if spawned.is_ok() {
        begin(e, s, "Paper animation".into(), rx, stop);
        e.importing.own = true;
        e.importing.paper_unpegged = Some(unpegged);
        e.importing.paper_skipped = Some(skipped);
    }
}

/// A video's frames at the project's rate (FFmpeg reads it).
pub fn import_video(e: &mut Engine, s: &mut State, video: &Path) {
    if busy(e) {
        return;
    }
    let Some(ffmpeg) = krayumi_export::find_ffmpeg() else {
        s.project.note = "Importing a video's frames needs FFmpeg.".into();
        return;
    };
    let (cw, ch, fps) = (e.painter.width(), e.painter.height(), s.fps.max(1));
    let child: Result<Child, String> = Command::new(&ffmpeg)
        .args(video_args(video, cw, ch, fps))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn’t start FFmpeg: {e}"));
    let mut child = match child {
        Ok(c) => c,
        Err(m) => {
            s.project.note = m;
            return;
        }
    };
    let (tx, rx) = mpsc::sync_channel(4);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st = stop.clone();
    let spawned = std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            let Some(mut out) = child.stdout.take() else {
                let _ = tx.send(Msg::Done(Err("no frames came".into())));
                return;
            };
            let size = (cw * ch * 4) as usize;
            let mut read = 0;
            let result = loop {
                if st.load(std::sync::atomic::Ordering::Relaxed) {
                    break Ok(());
                }
                let mut buf = vec![0u8; size];
                let mut got = 0;
                while got < size {
                    match out.read(&mut buf[got..]) {
                        Ok(0) => break,
                        Ok(n) => got += n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(e) => {
                            got = 0;
                            let _ = tx.send(Msg::Done(Err(e.to_string())));
                            break;
                        }
                    }
                }
                if got == size {
                    read += 1;
                    if tx
                        .send(Msg::Frame(made(cw, ch, &buf, read == 1), 1))
                        .is_err()
                    {
                        break Ok(());
                    }
                    continue;
                }
                // the end: fine if frames came, else FFmpeg says why
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                break if read == 0 {
                    let why = err
                        .lines()
                        .last()
                        .unwrap_or("no frames came")
                        .trim()
                        .to_string();
                    Err(format!("FFmpeg couldn’t read the video: {why}"))
                } else {
                    Ok(())
                };
            };
            let _ = child.kill();
            let _ = child.wait();
            let _ = tx.send(Msg::Done(result));
        });
    if spawned.is_ok() {
        begin(e, s, sequence_name(&video.to_string_lossy()), rx, stop);
    }
}

/// An animated GIF's frames, each held as long as it shows in the GIF (its delay at the
/// project's frame rate; the whole as long as the GIF, to a frame).
pub fn import_gif(e: &mut Engine, s: &mut State, gif: &Path) {
    if busy(e) {
        s.project.note = "Another import is still coming in: stop it or wait.".into();
        return;
    }
    let bytes = match std::fs::read(gif) {
        Ok(b) => b,
        Err(err) => {
            s.project.note = format!("Couldn’t read that GIF: {err}");
            return;
        }
    };
    let (cw, ch, fps) = (e.painter.width(), e.painter.height(), s.fps.max(1));
    let (tx, rx) = mpsc::sync_channel(4);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st = stop.clone();
    let spawned = std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            // (frame by frame: one whole frame kept at a time; a file that breaks the reader
            // is said in words, not a crash)
            let mut holds = krayumi_export::gif_read::Holds::new(fps);
            let mut i = 0;
            let read = crate::crash::caught(|| {
                krayumi_export::gif_read::read_gif(&bytes, |w, h, rgba, delay| {
                    if st.load(std::sync::atomic::Ordering::Relaxed) {
                        return false;
                    }
                    let hold = holds.next(delay);
                    let Some(img) = image::RgbaImage::from_raw(w, h, rgba.to_vec()) else {
                        return false;
                    };
                    let px = fitted(image::DynamicImage::ImageRgba8(img), cw, ch, true);
                    i += 1;
                    tx.send(Msg::Frame(made(cw, ch, &px, i == 1), hold)).is_ok()
                })
            })
            .and_then(|r| r);
            let _ = tx.send(Msg::Done(
                read.map(|_| ())
                    .map_err(|m| format!("the GIF couldn’t be read: {m}")),
            ));
        });
    if spawned.is_ok() {
        begin(e, s, sequence_name(&gif.to_string_lossy()), rx, stop);
        crate::shell::tour::did(s, "import:gif");
    }
}

/// Stop: what came is kept.
pub fn stop(e: &mut Engine) {
    e.importing
        .stop
        .store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Each frame: a few frames that came made drawings (the layer made with the first); at
/// the end (or a stop) they're placed on the timeline from the frame they started on, one
/// undo step with the layer. Whether anything changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(rx) = e.importing.rx.take() else {
        return false;
    };
    let mut done = None;
    // (a few a tick: the window stays drawn)
    for _ in 0..3 {
        match rx.try_recv() {
            Ok(Msg::Frame(px, hold)) => {
                if e.importing.layer == 0 && !make_layer(e, s) {
                    done = Some(Err("no room for another layer".to_string()));
                    break;
                }
                // (straight into the frame store: a long clip doesn't fill the memory, and
                // the frames shown are read from it as any kept drawing is)
                if let Some(m) = px {
                    let d = e.painter.new_drawing();
                    match m {
                        Made::Packed(kept) => {
                            e.frames.store.drawings.insert(d, kept);
                        }
                        Made::Plain(copy) => e.painter.put_drawing_copy(d, copy),
                    }
                    e.importing.ids.push(d);
                    e.importing.holds.push(hold);
                }
                s.project.note = format!("Importing frame {}…", e.importing.ids.len());
                s.frames_in = Some(e.importing.ids.len());
            }
            Ok(Msg::Done(r)) => {
                done = Some(r);
                break;
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                done = Some(Ok(()));
                break;
            }
        }
    }
    let Some(r) = done else {
        e.importing.rx = Some(rx);
        return true;
    };
    s.frames_in = None;
    let stopped = e.importing.stop.load(std::sync::atomic::Ordering::Relaxed);
    let im = std::mem::take(&mut e.importing);
    let n = im.ids.len();
    if im.layer != 0 && n > 0 {
        if let Some(t) = s.sheet.tracks.iter_mut().find(|t| t.layer == im.layer) {
            place_held(t, im.from, &im.ids, &im.holds);
        }
        // the layer, its place and see-through, and the frames: one step
        while e.painter.undo_depth() > im.depth + 1 && e.painter.join_last_edits() {}
        e.frames.undo.join = true;
        super::tools::colour::activate(e, s, im.drawing_on);
    }
    let plural = if n == 1 { "" } else { "s" };
    let unpegged = im
        .paper_unpegged
        .as_ref()
        .map_or(0, |a| a.load(std::sync::atomic::Ordering::Relaxed));
    let skipped = im
        .paper_skipped
        .as_ref()
        .map_or(0, |a| a.load(std::sync::atomic::Ordering::Relaxed));
    s.project.note = match r {
        Err(m) => format!("Couldn’t import: {m}"),
        Ok(()) if stopped => format!("Import stopped after {n} frame{plural}."),
        Ok(()) if n == 0 => "Couldn’t import: no frames came.".into(),
        Ok(()) if unpegged > 0 => format!(
            "Imported {n} frame{plural} onto “{}”; {unpegged} had no pegs found and weren't lined up.",
            im.name
        ),
        Ok(()) => format!("Imported {n} frame{plural} onto “{}”.", im.name),
    };
    if skipped > 0 {
        s.project.note.push_str(&format!(
            " {skipped} picture{} couldn't be read and {} skipped.",
            if skipped == 1 { "" } else { "s" },
            if skipped == 1 { "was" } else { "were" }
        ));
    }
    true
}

/// A frame read, made ready on the reading thread.
enum Made {
    /// as the frame store keeps a drawing
    Packed(std::sync::Arc<super::frames::store::Kept>),
    /// as the painter has it: the first frame, the one shown when the import ends (not
    /// unpacked then on the window's thread)
    Plain(brush::DrawingCopy),
}

/// A frame's pixels (the canvas's size) made a drawing: the first one plain, the rest
/// packed.
fn made(w: u32, h: u32, rgba: &[u8], first: bool) -> Option<Made> {
    let d = brush::DrawingCopy::from_rgba(w, h, rgba)?;
    Some(if first {
        Made::Plain(d)
    } else {
        Made::Packed(std::sync::Arc::new(super::frames::store::Store::pack(
            d.into_decoded(),
        )))
    })
}

/// The layer the frames go on: at the bottom, half see-through.
fn make_layer(e: &mut Engine, s: &mut State) -> bool {
    let id = e.painter.add_layer(&e.importing.name.clone());
    if id == 0 {
        return false;
    }
    if e.importing.own {
        e.importing.layer = id;
        super::frames::sync(e, s);
        return true;
    }
    e.painter.move_layer(id, 0);
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = 0.5;
        e.painter.set_layer_props(id, p, true);
    }
    e.importing.layer = id;
    super::frames::sync(e, s);
    true
}

/// When [`tick`] next has something to do: soon while frames come.
pub fn next_tick_at(e: &Engine) -> Option<std::time::Instant> {
    busy(e).then(|| std::time::Instant::now() + std::time::Duration::from_millis(4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::sheet::Cel;

    #[test]
    fn as_the_current_app() {
        // (rotoscope.test.ts)
        let mut v = vec!["walk10.png", "walk2.png", "Walk1.png", "walk_02b.png"];
        v.sort_by(|a, b| natural_cmp(a, b));
        // (punctuation before numbers, as `Intl.Collator` has it)
        assert_eq!(v, ["walk_02b.png", "Walk1.png", "walk2.png", "walk10.png"]);
        assert_eq!(
            fit_inside(200.0, 100.0, 100.0, 100.0),
            (0.0, 25.0, 100.0, 50.0)
        );
        assert_eq!(
            fit_inside(100.0, 200.0, 100.0, 100.0),
            (25.0, 0.0, 50.0, 100.0)
        );
        assert_eq!(sequence_name("walk_0001.png"), "walk");
        assert_eq!(sequence_name("/a/b/run-12.jpg"), "run");
        assert_eq!(sequence_name("0001.png"), "Reference");
        let mut t = Track::new(1, 'C');
        t.cels = vec![Cel::new(1, 2, Mark::None), Cel::new(2, 4, Mark::None)];
        place_frames(&mut t, 2, &[7, 8], 2);
        let d: Vec<u32> = t.spell(8).iter().map(|x| x.0).collect();
        assert_eq!(d, [1, 1, 7, 7, 8, 8, 0, 0]);
        let a = video_args(Path::new("/v/walk.mp4"), 1280, 720, 24);
        let vf = &a[a.iter().position(|x| x == "-vf").unwrap() + 1];
        assert!(vf.starts_with("fps=24,scale=1280:720:force_original_aspect_ratio=decrease"));
        assert!(a.ends_with(&["rgba".to_string(), "-".to_string()]));
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        let mut e = Engine::new(400, 300);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn settle(e: &mut Engine, s: &mut State) {
        let t = Instant::now();
        while busy(e) && t.elapsed() < Duration::from_secs(60) {
            e.tick(s, Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        e.tick(s, Instant::now());
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("krayumi-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_image_sequence_comes_in_order_onto_a_new_layer() {
        let d = dir("seq");
        // walk1, walk2, walk10 (a wide picture each: red, green, blue) and an odd one out
        for (n, c) in [(1, [255, 0, 0]), (2, [0, 255, 0]), (10, [0, 0, 255])] {
            let img = image::RgbaImage::from_pixel(200, 100, image::Rgba([c[0], c[1], c[2], 255]));
            img.save(d.join(format!("walk{n}.png"))).unwrap();
        }
        image::RgbaImage::new(4, 4)
            .save(d.join("other.png"))
            .unwrap();
        let (mut e, mut s) = engine();
        let n = e.painter.layers().len();
        let depth = e.painter.undo_depth();
        assert!(e.apply(&mut s, &crate::state::Action::GoToFrame(3)));
        import_sequence(&mut e, &mut s, &d.join("walk2.png"));
        settle(&mut e, &mut s);
        assert!(
            s.project.note.starts_with("Imported 3 frames"),
            "{}",
            s.project.note
        );
        let ls = e.painter.layers();
        assert_eq!(ls.len(), n + 1);
        let l = &ls[0];
        assert_eq!((l.props.name.as_str(), l.props.opacity), ("walk", 0.5));
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == l.id)
            .unwrap()
            .clone();
        let ds: Vec<u32> = (3..6).map(|f| t.drawing_at(f)).collect();
        assert!(t.drawing_at(2) == 0 && ds.iter().all(|d| *d != 0));
        // in number order, fitted: a 200×100 picture is 400×200, centred (50 px bars)
        let px = |e: &mut Engine, d: u32, x: usize, y: usize| {
            let p = e.drawing_rgba(d);
            let i = (y * 400 + x) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        assert_eq!(px(&mut e, ds[0], 200, 150), [255, 0, 0, 255]);
        assert_eq!(px(&mut e, ds[1], 200, 150), [0, 255, 0, 255]);
        assert_eq!(px(&mut e, ds[2], 200, 150), [0, 0, 255, 255]);
        assert_eq!(px(&mut e, ds[0], 200, 20)[3], 0, "bars see-through");
        // one undo step takes it all
        assert_eq!(e.painter.undo_depth(), depth + 1);
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        assert_eq!(e.painter.layers().len(), n);
    }

    #[test]
    fn a_videos_frames_come_through_ffmpeg() {
        let Some(ffmpeg) = krayumi_export::find_ffmpeg() else {
            eprintln!("no FFmpeg: skipped");
            return;
        };
        let d = dir("video");
        let video = d.join("bars.mp4");
        let ok = std::process::Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=24:duration=1",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "made a test video");
        let (mut e, mut s) = engine();
        import_video(&mut e, &mut s, &video);
        settle(&mut e, &mut s);
        assert!(
            s.project.note.starts_with("Imported 24 frames"),
            "{}",
            s.project.note
        );
        let l = e.painter.layers()[0].id;
        let t = s.sheet.tracks.iter().find(|t| t.layer == l).unwrap();
        assert!((0..24).all(|f| t.drawing_at(f) != 0));
        // a 4:3 picture in 400×300: fills it
        let p = e.drawing_rgba(t.drawing_at(0));
        assert_eq!(p[(150 * 400 + 200) * 4 + 3], 255);
        // a file that isn't a video: why
        let (mut e, mut s) = engine();
        std::fs::write(d.join("no.mp4"), b"nothing").unwrap();
        import_video(&mut e, &mut s, &d.join("no.mp4"));
        settle(&mut e, &mut s);
        assert!(
            s.project.note.starts_with("Couldn’t import"),
            "{}",
            s.project.note
        );
    }
}

#[cfg(test)]
mod gif_pdf_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.fps = 24;
        let mut e = Engine::new(400, 300);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn settle(e: &mut Engine, s: &mut State) {
        let t = Instant::now();
        while (busy(e) || super::super::pdf_in::next_tick_at(e).is_some())
            && t.elapsed() < Duration::from_secs(60)
        {
            e.tick(s, Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        e.tick(s, Instant::now());
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("krayumi-in-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// An 8×4 GIF: red (0.1 s), green (0.25 s), blue (0.05 s).
    fn gif_file(p: &Path) {
        let mut out = Vec::new();
        {
            let pal = [255, 0, 0, 0, 255, 0, 0, 0, 255];
            let mut e = gif::Encoder::new(&mut out, 8, 4, &pal).unwrap();
            for (i, delay) in [10u16, 25, 5].iter().enumerate() {
                let f = gif::Frame {
                    width: 8,
                    height: 4,
                    buffer: std::borrow::Cow::Owned(vec![i as u8; 32]),
                    delay: *delay,
                    ..Default::default()
                };
                e.write_frame(&f).unwrap();
            }
        }
        std::fs::write(p, out).unwrap();
    }

    /// S18-T49: a GIF's frames on the timeline, each held as long as it shows, one undo.
    #[test]
    fn a_gifs_frames_come_in_with_their_timing() {
        let (mut e, mut s) = engine();
        let d = dir("gif");
        gif_file(&d.join("blink.gif"));
        let (n, depth) = (e.painter.layers().len(), e.painter.undo_depth());
        assert!(crate::shell::engine::files::dropped(
            &mut e,
            &mut s,
            vec![d.join("blink.gif")]
        ));
        settle(&mut e, &mut s);
        assert_eq!(e.painter.layers().len(), n + 1, "{}", s.project.note);
        let layer = e
            .painter
            .layers()
            .iter()
            .find(|l| l.props.name == "blink")
            .expect("the GIF's layer")
            .id;
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .unwrap()
            .clone();
        // 0.1, 0.35, 0.4 s at 24 fps: frames 0–1, 2–7, 8–9
        let ds: Vec<u32> = (0..11).map(|f| t.drawing_at(f)).collect();
        assert!(ds[..10].iter().all(|x| *x != 0) && ds[10] == 0, "{ds:?}");
        assert!(ds[0] == ds[1] && ds[1] != ds[2], "{ds:?}");
        assert!(ds[2..8].iter().all(|x| *x == ds[2]) && ds[8] != ds[2] && ds[8] == ds[9]);
        // the pixels: red, then green; nearest (hard pixels) when made bigger
        let p = e.drawing_rgba(ds[0]);
        let i = (150 * 400 + 200) * 4;
        assert_eq!(&p[i..i + 4], &[255, 0, 0, 255]);
        let p = e.drawing_rgba(ds[2]);
        assert_eq!(&p[i..i + 4], &[0, 255, 0, 255]);
        assert_eq!(e.painter.undo_depth(), depth + 1);
        let _ = std::fs::remove_dir_all(d);
    }

    /// A two-page PDF, A6, a black square at the top left.
    fn pdf_file(p: &Path) {
        let mut objs: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".into(),
        ];
        for i in 0..2 {
            let c = "0 0 0 rg 0 320 100 100 re f";
            objs.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 298 420] /Contents {} 0 R >>",
                4 + i * 2
            ));
            objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for a in at {
            out.extend(format!("{a:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        std::fs::write(p, out).unwrap();
    }

    /// S18-T49: dropping a PDF asks which page; it comes in as a layer, or as a project of
    /// the page's size at the resolution picked.
    #[test]
    fn a_pdf_page_comes_in_as_a_layer_or_a_project() {
        use crate::shell::engine::pdf_in::{AS_LAYER, AS_PROJECT};
        use crate::state::Action;
        let (mut e, mut s) = engine();
        let d = dir("pdf");
        pdf_file(&d.join("zine.pdf"));
        assert!(crate::shell::engine::files::dropped(
            &mut e,
            &mut s,
            vec![d.join("zine.pdf")]
        ));
        let ui = s.pdf.clone().expect("the page picker");
        assert_eq!(ui.sizes.len(), 2);
        assert!(e.apply(&mut s, &Action::Other("PDF: page 2".into())));
        assert!(e.apply(&mut s, &Action::Other("PDF: 150 ppi".into())));
        assert_eq!(s.pdf.as_ref().unwrap().pixels(), (621, 875));
        let n = e.painter.layers().len();
        assert!(e.apply(&mut s, &Action::Other(AS_LAYER.into())));
        settle(&mut e, &mut s);
        assert!(s.pdf.is_none());
        assert_eq!(e.painter.layers().len(), n + 1, "{}", s.project.note);
        assert!(
            e.painter.layers().iter().any(|l| l.props.name == "zine p2"),
            "named after its page"
        );
        // as a project: the page's own size, its print resolution the one picked
        crate::shell::engine::files::dropped(&mut e, &mut s, vec![d.join("zine.pdf")]);
        e.apply(&mut s, &Action::Other("PDF: 72 ppi".into()));
        assert!(e.apply(&mut s, &Action::Other(AS_PROJECT.into())));
        settle(&mut e, &mut s);
        // ("Save first?", as for any open: not saved)
        assert!(s.project.asking.is_some(), "asked first");
        e.apply(
            &mut s,
            &Action::File(crate::shell::engine::files::CONFIRM_DISCARD.into()),
        );
        e.tick(&mut s, Instant::now());
        assert_eq!(
            (e.painter.width(), e.painter.height()),
            (298, 420),
            "{}",
            s.project.note
        );
        assert_eq!(s.print_dpi, Some(72));
        assert!(s.project.path.is_none(), "unsaved, a new project");
        // Cancel while a page is being drawn: nothing comes in
        crate::shell::engine::files::dropped(&mut e, &mut s, vec![d.join("zine.pdf")]);
        let n = e.painter.layers().len();
        e.apply(&mut s, &Action::Other(AS_LAYER.into()));
        e.apply(
            &mut s,
            &Action::Other(crate::shell::engine::pdf_in::CANCEL.into()),
        );
        settle(&mut e, &mut s);
        std::thread::sleep(Duration::from_millis(200));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), n, "cancelled");
        // as a project, Save first? cancelled: the drawn page isn't kept
        s.project.unsaved = true;
        crate::shell::engine::files::dropped(&mut e, &mut s, vec![d.join("zine.pdf")]);
        e.apply(&mut s, &Action::Other(AS_PROJECT.into()));
        settle(&mut e, &mut s);
        assert!(s.project.asking.is_some());
        e.apply(
            &mut s,
            &Action::File(crate::shell::engine::files::CONFIRM_CANCEL.into()),
        );
        assert!(e.files.pdf_page.is_none(), "let go");
        // a file that isn't a PDF says so
        std::fs::write(d.join("bad.pdf"), b"nope").unwrap();
        crate::shell::engine::files::dropped(&mut e, &mut s, vec![d.join("bad.pdf")]);
        assert!(s.pdf.is_none() && s.project.note.contains("Couldn"));
        let _ = std::fs::remove_dir_all(d);
    }
}
