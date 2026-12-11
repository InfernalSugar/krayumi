//! Track a point (S23-T33): pick a spot on the reference video (or on a layer's drawings, an
//! image sequence brought in as frames), Krayumi follows it frame by frame, and its path
//! becomes motion keys on another layer, so a drawing (a hat, a glow, a sticker) stays on
//! the moving thing without keying it by hand. Other layers follow it too when they're
//! parented to that layer (S23-T08).
//!
//! - **Following:** the patch round the point (its size can be changed) is looked for in
//!   the next frame near where it was going, the best match by normalised correlation (so
//!   a change of light doesn't throw it), to a fraction of a pixel. The patch it's looked
//!   for is the one just found, so it follows a thing that slowly turns or changes. Where
//!   nothing matches well enough, it stops and says where it lost it: pick the point again
//!   there and track on.
//! - **Apply** gives the chosen layer a motion key on every tracked frame: moved by as much
//!   as the point has moved since the first, from where the layer is on that first frame
//!   (its keys on those frames replaced). One undo step.
//!
//! Actions: `Track a point…`, `Track: close`, `Track: point <x> <y>` (canvas px, on the frame
//! on show), `Track: size <px>`, `Track: source video|<layer id>`, `Track: target <layer
//! id>`, `Track: run`, `Track: apply`.

use std::sync::Arc;

use super::Engine;
use super::frames;
use super::video_ref;
use crate::state::State;

pub const OPEN: &str = "Track a point…";
pub const CLOSE: &str = "Track: close";
pub const PREFIX: &str = "Track: ";
/// (spelt out: practice checks look for them)
pub const RUN: &str = "Track: run";
pub const APPLY: &str = "Track: apply";
pub const POINT: &str = "Track: point ";
/// How well a patch must match (normalised correlation) to be followed.
pub const GOOD: f32 = 0.6;
/// How far a point is looked for from where it was going (picture px).
pub const REACH: i32 = 24;
/// The patch's half size, as it starts (picture px), and its least and most.
pub const HALF: u32 = 12;

/// What's followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// the reference video
    Video,
    /// a layer's drawings (the painter's id)
    Layer(u32),
}

/// The card's picture: its frame, width, height, pixels (RGBA), and where it sits on the
/// canvas (x, y, w, h).
pub type View = (u32, u32, u32, Arc<Vec<u8>>, [f32; 4]);

/// The card's state ([`State::track`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackUi {
    pub source: Source,
    /// the frames tracked over (cut frames, both in): from the point's frame to `to`
    pub from: u32,
    pub to: u32,
    /// the point picked (canvas px) on frame `from`
    pub point: Option<(f32, f32)>,
    /// the patch's half size (picture px)
    pub half: u32,
    /// the layer that follows (the painter's id)
    pub target: Option<u32>,
    /// the path found: each frame and where the point is (canvas px)
    pub path: Vec<(u32, (f32, f32))>,
    /// where it was lost (None: followed to the end, or not run)
    pub lost: Option<u32>,
    /// the source's picture on the frame on show, for the card: its frame, size, pixels,
    /// and where it sits on the canvas (x, y, w, h)
    pub view: Option<View>,
    pub note: String,
}

impl Default for TrackUi {
    fn default() -> Self {
        TrackUi {
            source: Source::Video,
            from: 0,
            to: 0,
            point: None,
            half: HALF,
            target: None,
            path: Vec::new(),
            lost: None,
            view: None,
            note: String::new(),
        }
    }
}

/// A frame as grey (0–1), and where it sits on the canvas: picture px = (canvas px − `off`)
/// × `k`.
#[derive(Debug, Clone)]
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
    pub off: (f32, f32),
    pub k: f32,
}

impl Grey {
    pub fn to_pic(&self, p: (f32, f32)) -> (f32, f32) {
        ((p.0 - self.off.0) * self.k, (p.1 - self.off.1) * self.k)
    }
    pub fn to_canvas(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 / self.k + self.off.0, p.1 / self.k + self.off.1)
    }
}

/// RGB(A) to grey (Rec. 709).
fn grey_of(px: &[u8], step: usize) -> Vec<f32> {
    px.chunks(step)
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
        .collect()
}

/// The reference video's frame on cut frame `f`, as grey.
fn video_grey(e: &Engine, s: &State, f: u32) -> Option<(Grey, Vec<u8>)> {
    let v = s.video_ref.as_ref()?;
    let i = video_ref::frame_at(v, s.sound.cut_start + f as i64, e.video.len())?;
    let (vw, vh, rgb) = video_ref::decode(&e.video.jpeg(i)?)?;
    let [x0, y0, fw, _] = video_ref::fitted(vw, vh, e.painter.width(), e.painter.height());
    let g = Grey {
        w: vw as usize,
        h: vh as usize,
        px: grey_of(&rgb, 3),
        off: (x0, y0),
        k: vw as f32 / fw.max(1.0),
    };
    let rgba = rgb
        .chunks(3)
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    Some((g, rgba))
}

/// A layer's drawing on cut frame `f` (over white), as grey, at most 1024 px wide.
fn layer_grey(e: &mut Engine, s: &State, layer: u32, f: u32) -> Option<(Grey, Vec<u8>)> {
    let t = s.sheet.tracks.iter().find(|t| t.layer == layer)?;
    let d = t.drawing_at(f);
    let (cw, ch) = (e.painter.width() as usize, e.painter.height() as usize);
    let rgba = if d == 0 {
        vec![0u8; cw * ch * 4]
    } else {
        e.drawing_rgba(d)
    };
    let step = cw.div_ceil(1024).max(1);
    let (w, h) = (cw / step, ch / step);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * step) * cw + x * step) * 4;
            let a = rgba[o + 3] as u32;
            let t = (y * w + x) * 4;
            for c in 0..3 {
                out[t + c] = ((rgba[o + c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            out[t + 3] = 255;
        }
    }
    Some((
        Grey {
            w,
            h,
            px: grey_of(&out, 4),
            off: (0.0, 0.0),
            k: 1.0 / step as f32,
        },
        out,
    ))
}

fn source_grey(e: &mut Engine, s: &State, src: Source, f: u32) -> Option<(Grey, Vec<u8>)> {
    match src {
        Source::Video => video_grey(e, s, f),
        Source::Layer(l) => layer_grey(e, s, l, f),
    }
}

/// The patch round (`x`, `y`) of half size `half`, or None where it runs off the picture.
fn patch(g: &Grey, (x, y): (i64, i64), half: i64) -> Option<Vec<f32>> {
    if x - half < 0 || y - half < 0 || x + half >= g.w as i64 || y + half >= g.h as i64 {
        return None;
    }
    let mut v = Vec::with_capacity(((2 * half + 1) * (2 * half + 1)) as usize);
    for yy in y - half..=y + half {
        let row = yy as usize * g.w;
        v.extend_from_slice(&g.px[row + (x - half) as usize..=row + (x + half) as usize]);
    }
    Some(v)
}

/// Normalised correlation of two patches (−1–1; 0 for a flat one).
fn ncc(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        let (p, q) = (x - ma, y - mb);
        ab += p * q;
        aa += p * p;
        bb += q * q;
    }
    if aa < 1e-6 || bb < 1e-6 {
        return 0.0;
    }
    ab / (aa * bb).sqrt()
}

/// Where the patch `tpl` is in `g`, looked for within `reach` of `guess` (picture px): the
/// place (to a fraction of a pixel) and how well it matched.
pub fn find(
    g: &Grey,
    tpl: &[f32],
    half: i64,
    guess: (f32, f32),
    reach: i32,
) -> Option<((f32, f32), f32)> {
    let (gx, gy) = (guess.0.round() as i64, guess.1.round() as i64);
    let r = reach as i64;
    let side = (2 * r + 1) as usize;
    let mut scores = vec![f32::MIN; side * side];
    let mut best: Option<(usize, f32)> = None;
    for dy in -r..=r {
        for dx in -r..=r {
            let Some(p) = patch(g, (gx + dx, gy + dy), half) else {
                continue;
            };
            let sc = ncc(tpl, &p);
            let i = ((dy + r) as usize) * side + (dx + r) as usize;
            scores[i] = sc;
            if best.is_none_or(|b| sc > b.1) {
                best = Some((i, sc));
            }
        }
    }
    let (i, sc) = best?;
    let (bx, by) = ((i % side) as i64, (i / side) as i64);
    // to a fraction of a pixel: a parabola through the best and its neighbours
    let sub = |m: f32, c: f32, p: f32| {
        let d = m - 2.0 * c + p;
        if m == f32::MIN || p == f32::MIN || d.abs() < 1e-6 {
            0.0
        } else {
            (0.5 * (m - p) / d).clamp(-0.5, 0.5)
        }
    };
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= side as i64 || y >= side as i64 {
            f32::MIN
        } else {
            scores[y as usize * side + x as usize]
        }
    };
    let fx = sub(at(bx - 1, by), sc, at(bx + 1, by));
    let fy = sub(at(bx, by - 1), sc, at(bx, by + 1));
    Some((((gx + bx - r) as f32 + fx, (gy + by - r) as f32 + fy), sc))
}

/// Follows the point from the first picture through the others (picture px): where it is on
/// each, up to where it's lost (the rest None).
pub fn follow(
    frames: &[Grey],
    start: (f32, f32),
    half: u32,
    reach: i32,
) -> Vec<Option<(f32, f32)>> {
    let half = half as i64;
    let mut out = vec![None; frames.len()];
    let Some(first) = frames.first() else {
        return out;
    };
    let Some(mut tpl) = patch(
        first,
        (start.0.round() as i64, start.1.round() as i64),
        half,
    ) else {
        return out;
    };
    // (the first patch, kept: what's found is checked against it, so small errors don't add
    // up frame after frame while the thing still looks as it did)
    let anchor = tpl.clone();
    out[0] = Some(start);
    let (mut at, mut vel) = (start, (0.0f32, 0.0f32));
    for (k, g) in frames.iter().enumerate().skip(1) {
        let guess = (at.0 + vel.0, at.1 + vel.1);
        let Some((mut p, sc)) = find(g, &tpl, half, guess, reach) else {
            break;
        };
        if sc < GOOD {
            break;
        }
        if let Some((q, sa)) = find(g, &anchor, half, p, 2)
            && sa >= 0.8
        {
            p = q;
        }
        vel = (p.0 - at.0, p.1 - at.1);
        at = p;
        out[k] = Some(p);
        if let Some(t) = patch(g, (p.0.round() as i64, p.1.round() as i64), half) {
            tpl = t;
        }
    }
    out
}

/// The source to start with: the reference video if there's one, else the active layer.
fn source_for(s: &State) -> Source {
    if s.video_ref.is_some() {
        Source::Video
    } else {
        Source::Layer(s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer))
    }
}

/// Opens the card on the frame on show, to the end of the picked frames (else the cut).
pub fn open(e: &mut Engine, s: &mut State) {
    let source = source_for(s);
    let to = s
        .strips
        .range
        .map(|(_, r)| r.clean().to)
        .filter(|&t| t > s.frame)
        .unwrap_or(s.frames.saturating_sub(1));
    // (the layer that follows: the active one, unless that's what's followed)
    let active = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    let target = active.filter(|a| source != Source::Layer(*a));
    s.track = Some(TrackUi {
        source,
        from: s.frame,
        to,
        target,
        ..Default::default()
    });
    refresh(e, s);
}

/// The card's picture: the source on the frame on show.
pub fn refresh(e: &mut Engine, s: &mut State) {
    let Some(ui) = s.track.as_ref() else {
        return;
    };
    let f = s.frame;
    if ui.view.as_ref().is_some_and(|v| v.0 == f) {
        return;
    }
    let src = ui.source;
    let view = source_grey(e, s, src, f).map(|(g, rgba)| {
        let (x, y) = g.off;
        (
            f,
            g.w as u32,
            g.h as u32,
            Arc::new(rgba),
            [x, y, g.w as f32 / g.k, g.h as f32 / g.k],
        )
    });
    if let Some(ui) = s.track.as_mut() {
        ui.view = view;
    }
}

/// Tracks the point from its frame to the end. Whether it got anywhere.
fn run(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = s.track.clone() else {
        return false;
    };
    let Some(p) = ui.point else {
        if let Some(u) = s.track.as_mut() {
            u.note = "Click the spot to follow on the picture first.".into();
        }
        return false;
    };
    frames::catch_up(e, s);
    let mut greys = Vec::new();
    for f in ui.from..=ui.to.max(ui.from) {
        match source_grey(e, s, ui.source, f) {
            Some((g, _)) => greys.push(g),
            None => break,
        }
    }
    let Some(first) = greys.first() else {
        if let Some(u) = s.track.as_mut() {
            u.note = match ui.source {
                Source::Video => "No video on this frame.".into(),
                Source::Layer(_) => "Nothing to follow on this frame.".into(),
            };
        }
        return false;
    };
    let start = first.to_pic(p);
    let found = follow(&greys, start, ui.half, REACH);
    let path: Vec<(u32, (f32, f32))> = found
        .iter()
        .zip(&greys)
        .enumerate()
        .map_while(|(k, (q, g))| q.map(|q| (ui.from + k as u32, g.to_canvas(q))))
        .collect();
    let end = ui.from + path.len() as u32;
    let lost = (end <= ui.to).then_some(end);
    if let Some(u) = s.track.as_mut() {
        u.note = match lost {
            Some(f) if path.len() <= 1 => format!(
                "Couldn't follow it to frame {}: pick a spot with more detail, or a bigger patch.",
                f + 1
            ),
            Some(f) => format!(
                "Followed to frame {}, lost on frame {}: go there, click the spot and track on.",
                f,
                f + 1
            ),
            None => format!("Followed over {} frames.", path.len()),
        };
        u.path = path;
        u.lost = lost;
    }
    true
}

/// The keys that move a layer along `path` (canvas px) from `base` (where it is on the
/// path's first frame), at most [`ppstudio::MOTION_KEYS_MAX`] (spread over it).
pub fn keys_along(
    path: &[(u32, (f32, f32))],
    base: &ppstudio::MotionKey,
) -> Vec<ppstudio::MotionKey> {
    let Some(&(_, p0)) = path.first() else {
        return Vec::new();
    };
    let n = path.len();
    let most = ppstudio::MOTION_KEYS_MAX.min(n).max(1);
    let pick: Vec<usize> = if n <= most {
        (0..n).collect()
    } else {
        (0..most).map(|i| i * (n - 1) / (most - 1)).collect()
    };
    pick.into_iter()
        .map(|i| {
            let (f, p) = path[i];
            let mut k = base.clone();
            k.frame = f;
            k.x = base.x + (p.0 - p0.0);
            k.y = base.y + (p.1 - p0.1);
            k.ease = "linear".into();
            k
        })
        .collect()
}

/// The path onto the target layer as motion keys (one undo step: the timeline records it).
fn apply_path(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = s.track.clone() else {
        return false;
    };
    let (Some(target), Some(&(a, _)), Some(&(b, _))) = (ui.target, ui.path.first(), ui.path.last())
    else {
        if let Some(u) = s.track.as_mut() {
            u.note = "Track the point first, and pick the layer that follows.".into();
        }
        return false;
    };
    let old = s.motion.get(&target).cloned().unwrap_or_default();
    let at = super::motion::motion_at(&old, a);
    let base =
        ppstudio::MotionKey::plain(a, at.opacity, (at.dx, at.dy), at.scale, at.angle, "linear");
    let mut keys = old;
    keys.retain(|k| k.frame < a || k.frame > b);
    for k in keys_along(&ui.path, &base) {
        super::motion::set_key(&mut keys, k);
    }
    keys.truncate(ppstudio::MOTION_KEYS_MAX);
    s.motion.insert(target, keys);
    frames::sync(e, s);
    super::motion::show(e, s);
    s.project.unsaved = true;
    if let Some(u) = s.track.as_mut() {
        u.note = format!(
            "The layer follows it over frames {}–{} (one undo step).",
            a + 1,
            b + 1
        );
    }
    true
}

/// Opens, closes, sets up, tracks or applies. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == CLOSE {
        s.track = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.track.is_none() {
        return true;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let frame = s.frame;
    match word {
        "run" => {
            run(e, s);
        }
        "apply" => {
            apply_path(e, s);
        }
        "point" => {
            let v: Vec<f32> = arg
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .filter(|x: &f32| x.is_finite())
                .collect();
            if let (&[x, y], Some(u)) = (v.as_slice(), s.track.as_mut()) {
                u.point = Some((x, y));
                u.from = frame;
                u.to = u.to.max(frame);
                u.path.clear();
                u.lost = None;
                u.note.clear();
            }
        }
        "size" => {
            if let (Ok(h), Some(u)) = (arg.trim().parse::<u32>(), s.track.as_mut()) {
                u.half = h.clamp(4, 40);
            }
        }
        "source" => {
            let src = match arg.trim() {
                "video" => Some(Source::Video),
                l => l.parse().ok().map(Source::Layer),
            };
            if let (Some(src), Some(u)) = (src, s.track.as_mut()) {
                u.source = src;
                u.view = None;
                u.path.clear();
            }
            refresh(e, s);
        }
        "target" => {
            if let (Ok(l), Some(u)) = (arg.trim().parse::<u32>(), s.track.as_mut()) {
                u.target = Some(l);
            }
        }
        _ => {}
    }
    true
}

/// Each frame while the card is open: its picture follows the frame on show.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    let Some(v) = s.track.as_ref().map(|u| u.view.as_ref().map(|v| v.0)) else {
        return false;
    };
    if v == Some(s.frame) {
        return false;
    }
    refresh(e, s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::{Cel, Mark};
    use std::time::Instant;

    /// Where the ball is on video frame `k` (video px): a loop across the picture.
    fn ball_at(k: usize) -> (f32, f32) {
        let t = k as f32 / 72.0 * std::f32::consts::TAU;
        (128.0 + 70.0 * t.sin(), 72.0 + 30.0 * (2.0 * t).sin())
    }

    /// 72 frames (3 s at 24): a textured wall, a ball with a white spot moving over it.
    fn clip() -> Vec<Arc<Vec<u8>>> {
        let (w, h) = (256u32, 144u32);
        (0..72)
            .map(|k| {
                let (bx, by) = ball_at(k);
                let img = image::RgbImage::from_fn(w, h, |x, y| {
                    let (dx, dy) = (x as f32 - bx, y as f32 - by);
                    let d = (dx * dx + dy * dy).sqrt();
                    if (dx + 4.0).powi(2) + (dy + 4.0).powi(2) < 16.0 {
                        image::Rgb([250, 250, 240])
                    } else if d < 14.0 {
                        image::Rgb([200, 60, 40])
                    } else {
                        // a wall of bricks
                        let v = if (x / 16 + (y / 8) % 2) % 2 == 0 {
                            150
                        } else {
                            120
                        };
                        let v = v + ((x * 7 + y * 13) % 11) as u8;
                        image::Rgb([v, v - 10, v - 20])
                    }
                });
                let mut out = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                    .encode_image(&img)
                    .unwrap();
                Arc::new(out)
            })
            .collect()
    }

    #[test]
    fn a_sticker_stays_on_a_moving_ball_for_three_seconds() {
        // a canvas twice the video's size: the video fitted in it
        let (cw, ch) = (512, 288);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(cw, ch);
        e.tick(&mut s, Instant::now());
        s.fps = 24;
        let path = "test-clip";
        s.video_ref = Some(video_ref::VideoRef::new(path));
        e.video.key = Some((path.into(), 24));
        {
            let mut f = e.video.shared.frames.lock().unwrap();
            *f = clip();
            *e.video.shared.size.lock().unwrap() = (256, 144);
            e.video
                .shared
                .done
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        s.sound.cut_start = 0;
        // the sticker: a drawing on a layer, its own keys none yet
        s.sheet.tracks[0].kind = 'C';
        let d = e.painter.new_drawing();
        s.sheet.tracks[0].cels = vec![Cel::new(d, 72, Mark::None)];
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        let sticker = s.sheet.tracks[0].layer;
        s.active_layer = 0;
        s.frame = 0;
        s.strips.range = Some((0, frames::FrameRange { from: 0, to: 71 }));
        assert!(apply(&mut e, &mut s, OPEN));
        {
            let u = s.track.as_ref().unwrap();
            assert_eq!(u.source, Source::Video);
            assert_eq!(u.target, Some(sticker));
            assert_eq!((u.from, u.to), (0, 71));
            assert!(u.view.is_some(), "the card shows the video");
        }
        // the ball's middle on the canvas (×2)
        let (bx, by) = ball_at(0);
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{POINT}{} {}", bx * 2.0, by * 2.0)
        ));
        assert!(apply(&mut e, &mut s, RUN));
        let u = s.track.clone().unwrap();
        assert_eq!(u.lost, None, "{}", u.note);
        assert_eq!(u.path.len(), 72);
        assert!(apply(&mut e, &mut s, APPLY));
        // the sticker moves with the ball on every frame, within a pixel and a half
        let keys = s.motion[&sticker].clone();
        for k in 0..72u32 {
            let m = crate::shell::engine::motion::motion_at(&keys, k);
            let (x, y) = ball_at(k as usize);
            let (x0, y0) = ball_at(0);
            let want = ((x - x0) * 2.0, (y - y0) * 2.0);
            assert!(
                (m.dx - want.0).abs() < 1.5 && (m.dy - want.1).abs() < 1.5,
                "frame {k}: {:?} vs {want:?}",
                (m.dx, m.dy)
            );
        }
        // one undo takes the keys away
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        assert!(s.motion.get(&sticker).is_none_or(|k| k.is_empty()));
    }

    #[test]
    fn it_stops_where_the_point_is_lost() {
        // a ball that vanishes after frame 10
        let mk = |k: usize| {
            let mut g = Grey {
                w: 120,
                h: 80,
                px: vec![0.5; 120 * 80],
                off: (0.0, 0.0),
                k: 1.0,
            };
            if k <= 10 {
                for y in 0..80 {
                    for x in 0..120 {
                        let (dx, dy) = (x as f32 - 30.0 - 3.0 * k as f32, y as f32 - 40.0);
                        if dx * dx + dy * dy < 64.0 {
                            g.px[y * 120 + x] = 0.1 + 0.02 * (dx + dy).abs();
                        }
                    }
                }
            }
            g
        };
        let frames: Vec<Grey> = (0..20).map(mk).collect();
        let got = follow(&frames, (30.0, 40.0), 10, 12);
        assert!(got[10].is_some_and(|p| (p.0 - 60.0).abs() < 1.0));
        assert!(got[11].is_none() && got[19].is_none());
    }

    #[test]
    fn keys_are_spread_when_the_path_is_long() {
        let path: Vec<(u32, (f32, f32))> = (0..2000).map(|f| (f, (f as f32, 0.0))).collect();
        let base = ppstudio::MotionKey::plain(0, 1.0, (5.0, 0.0), 1.0, 0.0, "linear");
        let k = keys_along(&path, &base);
        assert_eq!(k.len(), ppstudio::MOTION_KEYS_MAX);
        assert_eq!(k.last().unwrap().frame, 1999);
        assert_eq!(k.last().unwrap().x, 5.0 + 1999.0);
    }
}
