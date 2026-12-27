//! The timelapse player (the current app's `TimelapsePlayer`): the drawing being made, a
//! picture after every change, played over and over (held on the finished drawing a
//! moment), paused or scrubbed, at a speed; "Save video" opens the Film of the drawing.
//! The engine decodes the picture showing ([`tick`]); this draws the window.

use std::sync::Arc;

use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::state::{Action, State};

/// The speeds offered (the current app's).
pub const SPEEDS: [u32; 5] = [4, 8, 12, 20, 30];
/// How long the finished drawing holds before it starts over.
const HOLD: std::time::Duration = std::time::Duration::from_millis(1500);
/// The largest side a picture shows at.
const SHOWN: u32 = 900;

/// The player's state (in [`State::player`] while it's up).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerUi {
    pub open: bool,
    was: bool,
    /// the picture showing, how many there are, playing, the speed (pictures a second)
    pub at: usize,
    pub count: usize,
    pub playing: bool,
    pub fps: u32,
    /// the picture decoded: its index, size, straight RGBA8
    pub frame: Option<(usize, u32, u32, Arc<Vec<u8>>)>,
    pub note: String,
    /// when it last stepped
    pub stepped: Option<std::time::Instant>,
    /// the picture last tried and not read (not tried again on every tick)
    failed: Option<usize>,
}

impl PlayerUi {
    /// Opened on `count` pictures, at the current app's speed for them (15 s, 4–30 a second).
    pub fn new(count: usize) -> PlayerUi {
        PlayerUi {
            open: true,
            was: false,
            at: 0,
            count,
            playing: true,
            fps: ((count as f32 / 15.0).round() as u32).clamp(4, 30),
            frame: None,
            note: String::new(),
            stepped: None,
            failed: None,
        }
    }
}

/// The project's file, opened once for the player's pictures (opening it reads its
/// manifest and every entry's name: too much for each picture). Opened again when the
/// file changes (a save writes a new one).
pub struct FileReader {
    path: std::path::PathBuf,
    modified: Option<std::time::SystemTime>,
    opened: ppstudio::Opened<std::io::BufReader<std::fs::File>>,
}

fn modified(p: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Picture `i` of the project's file, through the reader kept in the engine.
fn from_file(keep: &mut Option<FileReader>, path: &std::path::Path, i: usize) -> Option<Vec<u8>> {
    let now = modified(path);
    if keep
        .as_ref()
        .is_none_or(|k| k.path != path || k.modified != now)
    {
        *keep = None;
        let f = std::fs::File::open(path).ok()?;
        let opened = ppstudio::Opened::read(std::io::BufReader::new(f)).ok()?;
        *keep = Some(FileReader {
            path: path.to_path_buf(),
            modified: now,
            opened,
        });
    }
    keep.as_mut()?.opened.timelapse_picture(i).ok()
}

/// Picture `i` of the timelapse as it's kept (a JPEG): the project file's, then those taken
/// here (also what a share link sends, S17-T07).
pub(crate) fn jpeg_of(
    e: &mut crate::shell::engine::Engine,
    s: &State,
    i: usize,
) -> Option<Vec<u8>> {
    let in_file = e.timelapse.in_file.len();
    if i < in_file {
        from_file(&mut e.timelapse_file, s.project.path.as_ref()?, i)
    } else {
        Some(e.timelapse.taken.get(i - in_file)?.jpeg.clone())
    }
}

/// The engine's side: picture `i` of the timelapse (the project file's, then those taken
/// here), decoded and made smaller.
fn picture(
    e: &mut crate::shell::engine::Engine,
    s: &State,
    i: usize,
) -> Option<(u32, u32, Vec<u8>)> {
    let jpeg = jpeg_of(e, s, i)?;
    let img = image::load_from_memory(&jpeg).ok()?;
    let k = (SHOWN as f32 / img.width().max(img.height()) as f32).min(1.0);
    let img = if k < 1.0 {
        img.resize(
            ((img.width() as f32 * k) as u32).max(1),
            ((img.height() as f32 * k) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Each tick: the count kept up, playing steps on (and starts over after a hold), the
/// picture showing decoded.
pub fn tick(e: &mut crate::shell::engine::Engine, s: &mut State) -> bool {
    let Some(p) = s.player.as_mut() else {
        // (closed: the file goes)
        e.timelapse_file = None;
        return false;
    };
    let before = (p.at, p.count, p.frame.as_ref().map(|f| f.0));
    p.count = e.timelapse.len();
    let now = std::time::Instant::now();
    if p.playing && p.count > 0 {
        let step = std::time::Duration::from_secs_f32(1.0 / p.fps.max(1) as f32);
        let last = *p.stepped.get_or_insert(now);
        if p.at + 1 < p.count && now - last >= step {
            p.at += 1;
            p.stepped = Some(now);
        } else if p.at + 1 >= p.count && now - last >= HOLD {
            p.at = 0;
            p.stepped = Some(now);
        }
    }
    p.at = p.at.min(p.count.saturating_sub(1));
    let want = p.at;
    if p.count > 0 && p.frame.as_ref().map(|f| f.0) != Some(want) && p.failed != Some(want) {
        let got = picture(e, s, want);
        let Some(p) = s.player.as_mut() else {
            return true;
        };
        match got {
            Some((w, h, px)) => {
                p.frame = Some((want, w, h, Arc::new(px)));
                p.failed = None;
                p.note.clear();
            }
            None => {
                p.failed = Some(want);
                p.note = "That picture couldn't be read.".into();
            }
        }
    }
    let Some(p) = s.player.as_ref() else {
        return true;
    };
    before != (p.at, p.count, p.frame.as_ref().map(|f| f.0))
}

/// When it next steps (playing).
pub fn next_tick_at(s: &State) -> Option<std::time::Instant> {
    let p = s.player.as_ref().filter(|p| p.playing && p.count > 0)?;
    let last = p.stepped?;
    Some(if p.at + 1 >= p.count {
        last + HOLD
    } else {
        last + std::time::Duration::from_secs_f32(1.0 / p.fps.max(1) as f32)
    })
}

/// The window, while it's up.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut p) = s.player.take() else {
        return;
    };
    let mut save = false;
    let mut close = false;
    kit::modal(
        f,
        "dialog/timelapse",
        &mut p.open,
        &mut p.was,
        win,
        // (the design's width, as tall as it needs, #1161)
        (640.0, 0.0),
        "Timelapse",
        |f| {
            let t = f.theme();
            let area = f.alloc(0.0, 340.0);
            f.put(Quad::rect(area.x, area.y, area.w, area.h, alpha(t.ink, 0.05)).radius(16.0));
            if p.count == 0 {
                let l = f.lay_out(
                    "Draw something first: every change you make is a frame (Record timelapse in the canvas's menu).",
                    &Style::body(15.0, kit::subtle()).weight(500),
                    Some(area.w - 48.0),
                );
                f.put_text(&l, area.x + 24.0, area.y + 24.0);
            } else if let Some((i, w, h, px)) = &p.frame {
                let k = ((area.w - 16.0) / *w as f32).min((area.h - 16.0) / *h as f32);
                let (dw, dh) = (*w as f32 * k, *h as f32 * k);
                let at = Rect::new(
                    area.x + (area.w - dw) / 2.0,
                    area.y + (area.h - dh) / 2.0,
                    dw,
                    dh,
                );
                f.put(Quad::rect(at.x, at.y, at.w, at.h, [1.0; 4]));
                f.picture_kept(&format!("timelapse/{i}"), *w, *h, px, at);
            }
            // where it's at, as time at its speed
            let secs = |n: usize| n as f32 / p.fps.max(1) as f32;
            let clock = |v: f32| format!("{:02}:{:02}", (v / 60.0) as u32, (v % 60.0) as u32);
            let now = clock(secs(p.at));
            let all = clock(secs(p.count));
            let mut v = p.at as f32;
            let top = p.count.saturating_sub(1).max(1) as f32;
            if kit::labelled_slider(
                f,
                "timelapse/scrub",
                "Where",
                &format!("{now} of {all}"),
                &mut v,
                0.0,
                top,
            ) {
                p.at = (v.round() as usize).min(p.count.saturating_sub(1));
                p.playing = false;
            }
            let names: Vec<String> = SPEEDS.iter().map(|s| format!("{s} fps")).collect();
            let refs: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
            let mut si = SPEEDS
                .iter()
                .position(|v| *v >= p.fps)
                .unwrap_or(SPEEDS.len() - 1);
            if kit::labelled_choices(f, "timelapse/speed", "Speed", &refs, &mut si) {
                p.fps = SPEEDS[si];
            }
            if !p.note.is_empty() {
                kit::text(f, &p.note, 13.0, kit::subtle(), 500);
            }
            let label = if p.playing { "Pause" } else { "Play" };
            match kit::footer(
                f,
                &[
                    ("timelapse/play", label, Kind::Secondary),
                    ("timelapse/save", "Save video…", Kind::Secondary),
                    ("timelapse/close", "Close", Kind::Primary),
                ],
            ) {
                Some(0) => {
                    p.playing = !p.playing;
                    p.stepped = None;
                }
                Some(1) if p.count > 0 => save = true,
                Some(2) => close = true,
                _ => {}
            }
        },
    );
    if close {
        p.open = false;
        p.was = false;
        f.close();
    }
    if save {
        // (the Film of the drawing, its timelapse: the app's own encoder)
        p.open = false;
        // (as long as it played: its pictures at its speed, as the current app's)
        s.film_seconds = Some((p.count as f32 / p.fps.max(1) as f32).clamp(1.0, 600.0));
        s.actions
            .push(Action::File(crate::shell::engine::files::FILM.into()));
    }
    if p.open || p.was {
        s.player = Some(p);
    }
}

use krayumi_gpu::Quad;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::Engine;
    use crate::shell::engine::timelapse::Picture;

    fn jpeg(shade: u8) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(40, 20, image::Rgb([shade, shade, shade]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn it_plays_the_pictures_holds_the_last_and_starts_over() {
        let mut s = State::demo();
        let mut e = Engine::new(64, 64);
        for (i, shade) in [10u8, 120, 240].into_iter().enumerate() {
            e.timelapse.taken.push(Picture {
                t: i as u64,
                jpeg: jpeg(shade),
                w: 40,
                h: 20,
            });
        }
        s.player = Some(PlayerUi::new(e.timelapse.len()));
        assert_eq!(s.player.as_ref().unwrap().fps, 4, "3 pictures: the slowest");
        assert!(tick(&mut e, &mut s));
        let p = s.player.as_ref().unwrap();
        let (i, w, h, px) = p.frame.clone().unwrap();
        assert_eq!((i, w, h, p.count), (0, 40, 20, 3));
        assert!(px[0] < 40, "the first picture: dark");
        // a step a quarter second
        s.player.as_mut().unwrap().stepped =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(300));
        tick(&mut e, &mut s);
        assert_eq!(s.player.as_ref().unwrap().at, 1);
        // the last holds, then it starts over
        let p = s.player.as_mut().unwrap();
        p.at = 2;
        p.stepped = Some(std::time::Instant::now());
        tick(&mut e, &mut s);
        assert_eq!(s.player.as_ref().unwrap().at, 2, "held");
        s.player.as_mut().unwrap().stepped =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(1600));
        tick(&mut e, &mut s);
        assert_eq!(s.player.as_ref().unwrap().at, 0, "again from the start");
        // paused: no more ticks asked for
        s.player.as_mut().unwrap().playing = false;
        assert!(next_tick_at(&s).is_none());
    }
}
