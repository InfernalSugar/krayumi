//! Animated brushes (S23-T21): an image-hose brush whose pictures are an animation's frames.
//! One stroke lays the animation down over the frames that follow: falling leaves, a crowd,
//! flickering lights, sparkles, without drawing them frame by frame.
//!
//! - **Making one:** pick a few frames of a cel layer (a leaf turning, a flame) and choose
//!   Make an animated brush from these frames (the frames' right-click menu). Their paint is
//!   cut out together (so it stays in register), and saved as one of your image hoses, with
//!   Animated on; it's picked at once.
//! - **Painting:** the stroke puts down a picture at each step as any image hose does (size,
//!   turn and scatter per step). Each step starts on its own frame of the animation (in
//!   order along the stroke, so they don't all move together). On each frame after, every
//!   step shows its next picture, where it was put down.
//! - **Once or looped:** once, it plays through its frames and then holds its last for as
//!   long as the drawing it was painted on was held; looped, it goes round to the end of
//!   the cut.
//! - The frames after are given drawings of their own where they shared one (copied, so
//!   what was on them stays), or new ones where there were none. The stroke and all of it
//!   is one undo step.

use super::Engine;
use super::frames::{self, Mark};
use super::hose::{self, Dab, Hose, Settings, Tip};
use crate::state::State;

/// The frames' right-click menu's item (spelt out: practice checks look for it).
pub const MAKE: &str = "Make an animated brush from these frames";
/// The most frames a stroke is laid over (a looped one on a long cut).
pub const MOST: u32 = 2000;

fn track_of(s: &State, layer: u32) -> Option<usize> {
    s.sheet.tracks.iter().position(|t| t.layer == layer)
}

/// `patch` (straight RGBA, `b`'s size) laid over `base` (canvas size) at `b`, at `opacity`.
fn over(base: &mut [u8], w: u32, patch: &[u8], b: (i32, i32, u32, u32), opacity: f32) {
    let (x0, y0, pw, ph) = b;
    for y in 0..ph {
        for x in 0..pw {
            let (cx, cy) = (x0 + x as i32, y0 + y as i32);
            if cx < 0 || cy < 0 || cx as u32 >= w {
                continue;
            }
            let s = ((y * pw + x) * 4) as usize;
            let o = ((cy as u32 * w + cx as u32) * 4) as usize;
            if o + 3 >= base.len() {
                continue;
            }
            let sa = patch[s + 3] as f32 / 255.0 * opacity;
            if sa <= 0.0 {
                continue;
            }
            let da = base[o + 3] as f32 / 255.0;
            let a = sa + da * (1.0 - sa);
            for c in 0..3 {
                let v = (patch[s + c] as f32 * sa + base[o + c] as f32 * da * (1.0 - sa)) / a;
                base[o + c] = v.round().clamp(0.0, 255.0) as u8;
            }
            base[o + 3] = (a * 255.0).round() as u8;
        }
    }
}

/// The steps as they are `j` frames after the stroke: each on its next picture.
pub fn steps_at(dabs: &[Dab], tips: usize, j: u32) -> Vec<Dab> {
    dabs.iter()
        .map(|d| Dab {
            tip: (d.tip + j as usize) % tips.max(1),
            ..*d
        })
        .collect()
}

/// After a stroke with an animated brush on frame `s.frame`: its steps laid down on the
/// frames after, each on its next picture (`before`: the layer, the drawing painted on and
/// its pixels before the stroke). Joined to the stroke's undo step. How many frames.
pub fn lay(
    e: &mut Engine,
    s: &mut State,
    h: &Hose,
    dabs: &[Dab],
    before: (u32, u32, Vec<u8>),
) -> u32 {
    let (layer, d0, base0) = before;
    let n = h.tips.len() as u32;
    if n < 2 || dabs.is_empty() {
        return 0;
    }
    let Some(ti) = track_of(s, layer).filter(|&i| s.sheet.tracks[i].kind == 'C') else {
        s.project.note = "An animated brush lays its frames on a cel layer: this one shows one drawing all the time.".into();
        return 0;
    };
    let (w, hh) = (e.painter.width(), e.painter.height());
    let Some(b) = hose::bounds(dabs, w, hh) else {
        return 0;
    };
    let f0 = s.frame;
    let len = if h.set.looped {
        s.frames.saturating_sub(f0).max(n)
    } else {
        n
    }
    .min(MOST);
    let t = &s.sheet.tracks[ti];
    let end = t.end().max(f0 + len);
    let mut spelt = t.spell(end);
    // how long the drawing painted on was held after the stroke's frame
    let mut held_to = f0 + 1;
    while (held_to as usize) < spelt.len() && spelt[held_to as usize].0 == d0 && d0 != 0 {
        held_to += 1;
    }
    let tint = [s.colour[0], s.colour[1], s.colour[2]];
    let opacity = super::tools::stroke_opacity(s);
    let mut last = 0;
    let mut laid = 0;
    for j in 1..len {
        let f = (f0 + j) as usize;
        let cur = spelt[f].0;
        let shared = spelt.iter().filter(|x| x.0 == cur).count() > 1;
        let (d, mut px) = if cur == 0 {
            (e.painter.new_drawing(), vec![0u8; (w * hh * 4) as usize])
        } else if cur == d0 {
            // (held from the stroke's frame: what it was before the stroke)
            (e.painter.new_drawing(), base0.clone())
        } else if shared {
            frames::load_drawings(e, &[cur]);
            let px = e.drawing_rgba(cur);
            (e.painter.copy_drawing(cur), px)
        } else {
            (cur, e.drawing_rgba(cur))
        };
        let steps = steps_at(dabs, n as usize, j);
        let patch = hose::render(h, &steps, tint, b);
        over(&mut px, w, &patch, b, opacity);
        frames::load_drawings(e, &[d]);
        e.painter.show_drawings(&[layer, d]);
        if e.painter.replace_layer_rgba(layer, &px, true) {
            e.painter.join_last_edits();
            laid += 1;
        }
        spelt[f] = (d, if cur == 0 { Mark::None } else { spelt[f].1 });
        last = d;
    }
    // played once: its last frame held for as long as the drawing was
    if !h.set.looped && last != 0 {
        for f in (f0 + len)..held_to {
            if spelt[f as usize].0 == d0 {
                spelt[f as usize] = (last, Mark::None);
            }
        }
    }
    s.sheet.tracks[ti].unspell(&spelt);
    // (the timeline's change joins the stroke's step)
    e.frames.undo.join = true;
    frames::sync(e, s);
    frames::show(e, s);
    laid
}

/// The picked frames' drawings on the active layer as an animated brush's pictures: their
/// paint cut out together (in register), each no bigger than [`hose::MAX_TIP`].
pub fn tips_from_frames(pics: &[Vec<u8>], (w, h): (u32, u32)) -> Vec<Tip> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for px in pics {
        for y in 0..h {
            for x in 0..w {
                if px[((y * w + x) * 4 + 3) as usize] > 8 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
    }
    if x0 > x1 || y0 > y1 {
        return Vec::new();
    }
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let k = (hose::MAX_TIP as f32 / cw.max(ch) as f32).min(1.0);
    let (tw, th) = (
        ((cw as f32 * k).round() as u32).max(1),
        ((ch as f32 * k).round() as u32).max(1),
    );
    pics.iter()
        .take(hose::MAX_TIPS)
        .map(|px| {
            let mut cut = image::RgbaImage::new(cw, ch);
            for y in 0..ch {
                for x in 0..cw {
                    let o = (((y0 + y) * w + x0 + x) * 4) as usize;
                    cut.put_pixel(x, y, image::Rgba([px[o], px[o + 1], px[o + 2], px[o + 3]]));
                }
            }
            let img = if (tw, th) == (cw, ch) {
                cut
            } else {
                image::imageops::resize(&cut, tw, th, image::imageops::FilterType::Triangle)
            };
            Tip {
                w: tw,
                h: th,
                rgba: std::sync::Arc::new(img.into_raw()),
            }
        })
        .collect()
}

/// Makes an animated brush from the picked frames of the active layer (each frame a
/// picture, as timed), saves it as one of your hoses and picks it.
pub fn make(e: &mut Engine, s: &mut State) {
    let li = s.active_layer;
    let Some(t) = s.sheet.tracks.get(li).filter(|t| t.kind == 'C').cloned() else {
        s.project.note = "Pick a few frames of a cel layer to make an animated brush from.".into();
        return;
    };
    // the frames picked on this layer; none: all of its frames
    let Some((from, to)) = s
        .strips
        .range
        .filter(|(l, _)| *l == li)
        .map(|(_, r)| r.clean())
        .map(|r| (r.from, r.to))
        .or_else(|| Some((0, t.end().saturating_sub(1))))
        .filter(|(a, b)| b > a)
    else {
        s.project.note = "Pick its frames first: click the first, Shift+click the last.".into();
        return;
    };
    frames::catch_up(e, s);
    let ds: Vec<u32> = (from..=to).map(|f| t.drawing_at(f)).collect();
    frames::load_drawings(e, &ds);
    let size = (e.painter.width(), e.painter.height());
    let pics: Vec<Vec<u8>> = ds
        .iter()
        .map(|&d| {
            if d == 0 {
                vec![0u8; (size.0 * size.1 * 4) as usize]
            } else {
                e.drawing_rgba(d)
            }
        })
        .collect();
    let tips = tips_from_frames(&pics, size);
    if tips.is_empty() {
        s.project.note = "Those frames have no paint to make a brush from.".into();
        return;
    }
    let layer = s
        .layers
        .get(li)
        .map_or("Layer".to_string(), |l| l.name.clone());
    let stem = format!("Animated {layer}");
    let taken: Vec<String> = hose::all().into_iter().map(|h| h.name).collect();
    let name = (1..)
        .map(|k| {
            if k == 1 {
                stem.clone()
            } else {
                format!("{stem} {k}")
            }
        })
        .find(|n| !taken.contains(n))
        .unwrap_or(stem);
    let h = Hose {
        name: name.clone(),
        tips,
        set: Settings {
            pick: hose::Pick::Order,
            spacing: 1.2,
            scatter: 0.4,
            size_jitter: 0.25,
            turn_jitter: 25.0,
            follow: false,
            tinted: false,
            animated: true,
            looped: true,
        },
        own: true,
    };
    let frames_n = h.tips.len();
    match hose::save(&h) {
        Ok(()) => {
            s.hose = Some(name.clone());
            s.tool = crate::state::Tool::Brush;
            s.project.note = format!(
                "Made the animated brush \"{name}\" ({frames_n} frames): paint with it, and play."
            );
        }
        Err(err) => s.project.note = format!("Couldn't keep the brush: {err}"),
    }
}

/// The animated brush's actions. Returns whether it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == MAKE {
        make(e, s);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::Cel;
    use crate::shell::engine::{Phase, Sample};
    use std::time::Instant;

    /// A four-frame leaf: a leaf shape turning, each frame its own colour (to tell them
    /// apart on the canvas).
    const COLOURS: [[u8; 3]; 4] = [[200, 40, 40], [40, 160, 40], [40, 40, 200], [200, 160, 0]];

    fn leaf_frames(w: u32, h: u32) -> Vec<Vec<u8>> {
        (0..4)
            .map(|k| {
                let mut px = vec![0u8; (w * h * 4) as usize];
                let a = k as f32 * 0.6;
                for y in 0..h {
                    for x in 0..w {
                        let (dx, dy) = (x as f32 - 40.0, y as f32 - 40.0);
                        let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
                        if (u / 14.0).powi(2) + (v / 6.0).powi(2) <= 1.0 {
                            let c = COLOURS[k];
                            let o = ((y * w + x) * 4) as usize;
                            px[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                        }
                    }
                }
                px
            })
            .collect()
    }

    #[test]
    fn one_stroke_with_a_four_frame_leaf_brush_leaves_leaves_that_flutter() {
        let (w, h) = (240u32, 140u32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        // the leaf drawn over four frames on layer 0
        let ds: Vec<u32> = leaf_frames(w, h)
            .iter()
            .map(|px| {
                let d = e.painter.new_drawing();
                assert!(e.painter.put_drawing(d, px));
                d
            })
            .collect();
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels = ds.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        // a layer to paint the leaves on: one blank drawing held for 12 frames
        s.sheet.tracks[1].kind = 'C';
        let blank = e.painter.new_drawing();
        assert!(
            e.painter
                .put_drawing(blank, &vec![0u8; (w * h * 4) as usize])
        );
        s.sheet.tracks[1].cels = vec![Cel::new(blank, 12, Mark::None)];
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        s.active_layer = 0;
        s.strips.range = Some((0, frames::FrameRange { from: 0, to: 3 }));
        assert!(apply(&mut e, &mut s, MAKE));
        let name = s.hose.clone().expect("made and picked");
        let made = hose::find(&name).unwrap();
        assert_eq!(made.tips.len(), 4);
        assert!(made.set.animated);
        // one stroke across the other layer on frame 1, played once
        let mut once = made.clone();
        once.set.looped = false;
        hose::save(&once).unwrap();
        s.active_layer = 1;
        s.frame = 0;
        frames::sync(&mut e, &mut s);
        frames::show(&mut e, &s);
        e.tick(&mut s, Instant::now());
        s.set_brush_px(30.0);
        let layer = s.sheet.tracks[1].layer;
        let depth = e.painter.undo_depth();
        for (k, x) in (20..220).step_by(10).enumerate() {
            let phase = match k {
                0 => Phase::Down,
                _ => Phase::Move,
            };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: x as f32,
                    y: 70.0,
                    pressure: 0.6,
                    tilt: (0.0, 0.0),
                    ms: k as u32 * 16,
                },
            );
        }
        e.pointer(
            &mut s,
            Phase::Up,
            Sample {
                x: 220.0,
                y: 70.0,
                pressure: 0.6,
                tilt: (0.0, 0.0),
                ms: 400,
            },
        );
        e.tick(&mut s, Instant::now());
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .unwrap()
            .clone();
        // frames 1–4 each their own drawing; frames 5–12 hold the last
        let fr: Vec<u32> = (0..12).map(|f| t.drawing_at(f)).collect();
        assert_eq!(
            fr.iter()
                .take(4)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            4,
            "{fr:?}"
        );
        assert!(fr[4..].iter().all(|d| *d == fr[3]), "{fr:?}");
        // where the first step is, its leaf's colour goes round the four frames
        let colour_at = |e: &mut Engine, d: u32| {
            let px = e.drawing_rgba(d);
            let mut count = [0usize; 4];
            for p in px.chunks(4).filter(|p| p[3] > 200) {
                for (i, c) in COLOURS.iter().enumerate() {
                    if (0..3).all(|k| p[k].abs_diff(c[k]) < 30) {
                        count[i] += 1;
                    }
                }
            }
            count
        };
        let counts: Vec<[usize; 4]> = fr.iter().take(4).map(|&d| colour_at(&mut e, d)).collect();
        // each frame shows every colour (the steps are out of step), and from one frame to
        // the next the leaves change (they flutter)
        for c in &counts {
            assert!(c.iter().all(|&n| n > 0), "{counts:?}");
        }
        for k in 1..4 {
            assert_ne!(counts[k], counts[k - 1], "{counts:?}");
        }
        // the same step one frame on shows its next picture: the steps' tips go round
        let st = steps_at(
            &[Dab {
                tip: 3,
                x: 0.0,
                y: 0.0,
                size: 1.0,
                turn: 0.0,
            }],
            4,
            2,
        );
        assert_eq!(st[0].tip, 1);
        // one undo: the stroke and the frames after it
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        e.tick(&mut s, Instant::now());
        let t = s.sheet.tracks.iter().find(|t| t.layer == layer).unwrap();
        assert!((0..12).all(|f| t.drawing_at(f) == blank));
        assert_eq!(e.painter.undo_depth(), depth);
    }

    #[test]
    fn a_stroke_on_an_empty_frame_keeps_its_own_paint() {
        let (w, h) = (160u32, 100u32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        let tips: Vec<Tip> = (0..3)
            .map(|k| Tip {
                w: 8,
                h: 8,
                rgba: std::sync::Arc::new(
                    (0..64)
                        .flat_map(|_| [COLOURS[k][0], COLOURS[k][1], COLOURS[k][2], 255])
                        .collect(),
                ),
            })
            .collect();
        let hz = Hose {
            name: "Blink".into(),
            tips,
            set: Settings {
                pick: hose::Pick::Order,
                animated: true,
                looped: false,
                scatter: 0.0,
                size_jitter: 0.0,
                turn_jitter: 0.0,
                ..Settings::default()
            },
            own: true,
        };
        hose::save(&hz).unwrap();
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels.clear();
        s.active_layer = 0;
        s.frame = 0;
        frames::sync(&mut e, &mut s);
        frames::show(&mut e, &s);
        e.tick(&mut s, Instant::now());
        s.hose = Some("Blink".into());
        s.tool = crate::state::Tool::Brush;
        s.set_brush_px(16.0);
        let layer = s.sheet.tracks[0].layer;
        for (k, x) in [30.0f32, 60.0, 90.0, 120.0].iter().enumerate() {
            let phase = if k == 0 { Phase::Down } else { Phase::Move };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: *x,
                    y: 50.0,
                    pressure: 0.6,
                    tilt: (0.0, 0.0),
                    ms: k as u32 * 16,
                },
            );
        }
        e.pointer(
            &mut s,
            Phase::Up,
            Sample {
                x: 120.0,
                y: 50.0,
                pressure: 0.6,
                tilt: (0.0, 0.0),
                ms: 80,
            },
        );
        e.tick(&mut s, Instant::now());
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == layer)
            .unwrap()
            .clone();
        for f in 0..3u32 {
            let d = t.drawing_at(f);
            assert_ne!(d, 0, "frame {f} has a drawing");
            let px = e.drawing_rgba(d);
            assert!(px.chunks(4).any(|p| p[3] > 200), "frame {f} has paint");
        }
    }

    #[test]
    fn a_looped_brush_goes_round_to_the_end_of_the_cut() {
        let (w, h) = (120u32, 80u32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels.clear();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        s.active_layer = 0;
        s.frame = 0;
        let layer = s.sheet.tracks[0].layer;
        let tips: Vec<Tip> = (0..3)
            .map(|k| Tip {
                w: 8,
                h: 8,
                rgba: std::sync::Arc::new(
                    (0..64)
                        .flat_map(|_| [COLOURS[k][0], COLOURS[k][1], COLOURS[k][2], 255])
                        .collect(),
                ),
            })
            .collect();
        let hz = Hose {
            name: "t".into(),
            tips,
            set: Settings {
                animated: true,
                looped: true,
                ..Settings::default()
            },
            own: true,
        };
        let dabs = vec![Dab {
            tip: 0,
            x: 60.0,
            y: 40.0,
            size: 16.0,
            turn: 0.0,
        }];
        let n = lay(
            &mut e,
            &mut s,
            &hz,
            &dabs,
            (layer, 0, vec![0u8; (w * h * 4) as usize]),
        );
        assert_eq!(n, s.frames - 1, "every frame after to the cut's end");
        let t = s.sheet.tracks[0].clone();
        for f in 1..s.frames.min(9) {
            let px = e.drawing_rgba(t.drawing_at(f));
            let o = ((40 * w + 60) * 4) as usize;
            let want = COLOURS[(f % 3) as usize];
            assert_eq!(&px[o..o + 3], &want, "frame {f}");
        }
    }
}
