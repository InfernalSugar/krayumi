//! The walk-cycle helper (S23-T19): a walk or run drawn on the spot, looped, with the
//! background sliding under it at the speed the planted foot slides back, so the feet
//! don't skate.
//!
//! - **The cycle:** frames `from`–`to` of a cel layer (the character).
//! - **The stride:** how far the planted foot slides along the ground in one cycle. It's
//!   measured from the drawings (each frame's paint along the ground line is matched to the
//!   next frame's: the planted foot is what moves together), set by dragging the next
//!   frame's foot onto this one's in the card, or typed.
//! - **Apply:** the cycle repeats over as many frames as asked, and the background layer
//!   gets two motion keys that slide it at the foot's speed for all of them (one undo step).
//!   A background longer than the camera (a canvas wider than the camera, or a long
//!   painting) keeps going.
//! - **Foot check:** each pair of frames where a foot stays on the ground: does it move by
//!   the stride's speed? The frames where it slips (by more than a pixel and a half) are
//!   listed.
//!
//! A bone-rigged walk works once its frames are made (Bones › Make the frames): the helper
//! reads the drawings.
//!
//! Actions: `Walk cycle…`, `Walk: close`, `Walk: measure`, `Walk: stride <px a cycle>`,
//! `Walk: background <layer id | none>`, `Walk: length <frames>`, `Walk: apply`.

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

pub const OPEN: &str = "Walk cycle…";
pub const CLOSE: &str = "Walk: close";
pub const PREFIX: &str = "Walk: ";
/// (spelt out: practice checks look for them)
pub const APPLY: &str = "Walk: apply";
pub const MEASURE: &str = "Walk: measure";
pub const STRIDE: &str = "Walk: stride ";
/// How far a foot may slide in a frame (px) before the check says it slips.
pub const SLIP: f32 = 1.5;
/// The most frames a walk is looped over.
pub const MOST: u32 = 5000;

/// The foot check: each frame where the planted foot slips (cycle frame, by how much), and
/// how many frame pairs had a foot on the ground.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FootCheck {
    pub slips: Vec<(u32, f32)>,
    pub planted: usize,
}

impl FootCheck {
    pub fn said(&self) -> String {
        if self.planted == 0 {
            return "No foot found on the ground line.".into();
        }
        if self.slips.is_empty() {
            return format!(
                "The planted foot stays put ({} frames checked).",
                self.planted
            );
        }
        let worst = self.slips.iter().map(|s| s.1).fold(0.0f32, f32::max);
        let list: Vec<String> = self.slips.iter().map(|s| (s.0 + 1).to_string()).collect();
        format!(
            "Slips on frame{} {} (up to {worst:.0} px).",
            if self.slips.len() == 1 { "" } else { "s" },
            list.join(", ")
        )
    }
}

/// The card's state ([`State::walk`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WalkUi {
    /// the character's layer (the painter's id) and its cycle (cut frames, both in)
    pub layer: u32,
    pub from: u32,
    pub to: u32,
    /// how far the planted foot slides in one cycle (px; negative: to the left, a walk to
    /// the right)
    pub stride: f32,
    /// the layer that slides (the painter's id)
    pub bg: Option<u32>,
    /// how many frames the walk is looped over
    pub len: u32,
    /// each cycle frame's paint along the ground line (a count a column), and the line
    pub profiles: Vec<Vec<f32>>,
    pub ground: u32,
    /// the frame the card's foot picture shows (with the next one over it)
    pub peek: u32,
    /// a drag on the foot picture: where it started and the stride then
    pub drag: Option<(f32, f32)>,
    pub check: Option<FootCheck>,
    pub note: String,
}

impl WalkUi {
    pub fn frames(&self) -> u32 {
        self.to - self.from + 1
    }

    /// The planted foot's speed (px a frame).
    pub fn speed(&self) -> f32 {
        self.stride / self.frames().max(1) as f32
    }
}

/// Each frame's paint along the ground line: the lowest paint of all the frames is the
/// ground; a band just above it is where planted feet are. Returns the profiles (a count of
/// painted pixels in each column of the band) and the ground's row.
pub fn ground_profiles(frames: &[Vec<u8>], (w, h): (u32, u32)) -> (Vec<Vec<f32>>, u32) {
    let painted = |px: &[u8], x: u32, y: u32| px[((y * w + x) * 4 + 3) as usize] > 32;
    let mut ground = 0u32;
    for px in frames {
        if px.len() != (w * h * 4) as usize {
            continue;
        }
        if let Some(y) = (0..h).rev().find(|&y| (0..w).any(|x| painted(px, x, y))) {
            ground = ground.max(y);
        }
    }
    let band = (h / 60).max(4);
    let top = ground.saturating_sub(band);
    let profiles = frames
        .iter()
        .map(|px| {
            let mut v = vec![0f32; w as usize];
            if px.len() == (w * h * 4) as usize {
                for y in top..=ground {
                    for x in 0..w {
                        if painted(px, x, y) {
                            v[x as usize] += 1.0;
                        }
                    }
                }
            }
            v
        })
        .collect();
    (profiles, ground)
}

/// How far `b`'s paint along the ground is moved from `a`'s where they match best, within
/// `lo..=hi` px (b[x] ≈ a[x − t]), and how well (the share of the smaller paint that
/// overlaps: 1 is all of it).
pub fn best_shift(a: &[f32], b: &[f32], lo: i32, hi: i32) -> Option<(i32, f32)> {
    let (sa, sb): (f32, f32) = (a.iter().sum(), b.iter().sum());
    let least = sa.min(sb);
    if least <= 0.0 {
        return None;
    }
    let n = a.len().min(b.len()) as i32;
    let mut best: Option<(i32, f32)> = None;
    for t in lo..=hi {
        let mut o = 0f32;
        for x in 0.max(t)..n.min(n + t) {
            o += a[(x - t) as usize].min(b[x as usize]);
        }
        let score = o / least;
        if best.is_none_or(|b| score > b.1 + 1e-6) {
            best = Some((t, score));
        }
    }
    best
}

/// A foot is planted between two frames when at least this share of the paint on the
/// ground matches, moved along.
const PLANTED: f32 = 0.6;

/// The planted foot's speed (px a frame) from the profiles: each frame matched to the next,
/// where a foot stays on the ground; the middle of those moves. None: no foot stays down.
pub fn measure(profiles: &[Vec<f32>], reach: i32) -> Option<f32> {
    let n = profiles.len();
    let mut moves: Vec<i32> = (0..n)
        .filter_map(|k| {
            let (a, b) = (&profiles[k], &profiles[(k + 1) % n]);
            best_shift(a, b, -reach, reach)
                .filter(|m| m.1 >= PLANTED)
                .map(|m| m.0)
        })
        .collect();
    if moves.is_empty() {
        return None;
    }
    moves.sort_unstable();
    Some(moves[moves.len() / 2] as f32)
}

/// The foot check at `speed` px a frame: each pair of frames with a foot on the ground,
/// whether the foot moved by the speed (the frame it slips on: the later of the pair).
pub fn check_feet(profiles: &[Vec<f32>], speed: f32) -> FootCheck {
    let n = profiles.len();
    let mut c = FootCheck::default();
    let v = speed.round() as i32;
    for k in 0..n {
        let (a, b) = (&profiles[k], &profiles[(k + 1) % n]);
        let Some((t, score)) = best_shift(a, b, v - 24, v + 24) else {
            continue;
        };
        if score < PLANTED {
            continue;
        }
        c.planted += 1;
        let slip = (t as f32 - speed).abs();
        if slip > SLIP {
            c.slips.push((((k + 1) % n) as u32, slip));
        }
    }
    c
}

/// The track index of a layer (the painter's id).
fn track_of(s: &State, layer: u32) -> Option<usize> {
    s.sheet.tracks.iter().position(|t| t.layer == layer)
}

/// The cycle's frames' pictures (straight RGBA, canvas size).
fn cycle_pictures(e: &mut Engine, s: &State, ui: &WalkUi) -> Vec<Vec<u8>> {
    let Some(t) = track_of(s, ui.layer).map(|i| s.sheet.tracks[i].clone()) else {
        return Vec::new();
    };
    let ds: Vec<u32> = (ui.from..=ui.to).map(|f| t.drawing_at(f)).collect();
    frames::load_drawings(e, &ds);
    let (w, h) = (e.painter.width(), e.painter.height());
    ds.iter()
        .map(|&d| {
            if d == 0 {
                vec![0u8; (w * h * 4) as usize]
            } else {
                e.drawing_rgba(d)
            }
        })
        .collect()
}

/// Reads the cycle's feet again (its profiles), and checks them.
fn read(e: &mut Engine, s: &mut State) {
    let Some(mut ui) = s.walk.clone() else {
        return;
    };
    frames::catch_up(e, s);
    let pics = cycle_pictures(e, s, &ui);
    let size = (e.painter.width(), e.painter.height());
    (ui.profiles, ui.ground) = ground_profiles(&pics, size);
    ui.check = Some(check_feet(&ui.profiles, ui.speed()));
    s.walk = Some(ui);
}

/// Opens the card for the picked frames on the active layer (else the cel under the
/// playhead and the ones after it up to the cut's end).
pub fn open(e: &mut Engine, s: &mut State) {
    let li = s.active_layer;
    let Some(t) = s.sheet.tracks.get(li).filter(|t| t.kind == 'C') else {
        s.project.note = "Pick the walk's frames on a cel layer.".into();
        return;
    };
    let (from, to) = s
        .strips
        .range
        .filter(|(l, _)| *l == li)
        .map(|(_, r)| r.clean())
        .map_or((0, t.end().saturating_sub(1)), |r| (r.from, r.to));
    let layer = t.layer;
    // the background: the layer under it, if any
    let bg = s.sheet.tracks.get(li + 1).map(|t| t.layer);
    let n = to - from + 1;
    s.walk = Some(WalkUi {
        layer,
        from,
        to,
        stride: 0.0,
        bg,
        len: (s.frames.saturating_sub(from)).max(n * 2).min(MOST),
        peek: 0,
        ..Default::default()
    });
    read(e, s);
    // measured at once (it can be changed)
    measure_now(e, s);
}

fn measure_now(_e: &mut Engine, s: &mut State) {
    let Some(ui) = s.walk.as_mut() else {
        return;
    };
    let reach = (ui.profiles.first().map_or(0, |p| p.len()) / 6) as i32;
    match measure(&ui.profiles, reach.max(8)) {
        Some(v) => {
            ui.stride = v * ui.frames() as f32;
            ui.note.clear();
        }
        None => {
            ui.note =
                "No foot stays on the ground from one frame to the next: drag the foot below, or type the stride."
                    .into();
        }
    }
    ui.check = Some(check_feet(&ui.profiles, ui.speed()));
    // (the foot picture starts on a frame with a planted foot)
    let n = ui.profiles.len();
    let v = ui.speed().round() as i32;
    ui.peek = (0..n)
        .find(|&k| {
            best_shift(&ui.profiles[k], &ui.profiles[(k + 1) % n], v - 24, v + 24)
                .is_some_and(|m| m.1 >= PLANTED)
        })
        .unwrap_or(0) as u32;
}

/// Loops the cycle over the walk's length and slides the background at the foot's speed
/// (one undo step). Returns whether anything changed.
fn apply_walk(e: &mut Engine, s: &mut State) -> bool {
    let Some(ui) = s.walk.clone() else {
        return false;
    };
    let Some(ti) = track_of(s, ui.layer) else {
        return false;
    };
    frames::catch_up(e, s);
    let n = ui.frames();
    let t = &mut s.sheet.tracks[ti];
    let cycle: Vec<(u32, Mark)> = t.spell(ui.to + 1)[ui.from as usize..=ui.to as usize].to_vec();
    let end = (ui.from + ui.len).max(t.end());
    let mut spelt = t.spell(end);
    for k in 0..ui.len {
        spelt[(ui.from + k) as usize] = cycle[(k % n) as usize];
    }
    t.unspell(&spelt);
    // the background slides at the foot's speed, from where it is on the walk's first frame
    if let Some(bg) = ui.bg.filter(|b| *b != ui.layer) {
        let keys = s.motion.entry(bg).or_default();
        let last = ui.from + ui.len - 1;
        let at = super::motion::motion_at(keys, ui.from);
        let (x0, y0) = (at.dx, at.dy);
        keys.retain(|k| k.frame < ui.from || k.frame > last);
        let v = ui.speed();
        super::motion::set_key(
            keys,
            ppstudio::MotionKey::plain(ui.from, 1.0, (x0, y0), 1.0, 0.0, "linear"),
        );
        super::motion::set_key(
            keys,
            ppstudio::MotionKey::plain(
                last,
                1.0,
                (x0 + v * (last - ui.from) as f32, y0),
                1.0,
                0.0,
                "linear",
            ),
        );
    }
    frames::sync(e, s);
    super::motion::show(e, s);
    s.project.unsaved = true;
    true
}

/// Opens, closes or changes the walk. Returns whether it was its action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    if name == CLOSE {
        s.walk = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.walk.is_none() {
        return true;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match word {
        "measure" => measure_now(e, s),
        "stride" => {
            if let (Ok(v), Some(ui)) = (arg.trim().parse::<f32>(), s.walk.as_mut())
                && v.is_finite()
            {
                ui.stride = v.clamp(-100_000.0, 100_000.0);
                ui.check = Some(check_feet(&ui.profiles, ui.speed()));
            }
        }
        "background" => {
            if let Some(ui) = s.walk.as_mut() {
                ui.bg = arg.trim().parse::<u32>().ok();
            }
        }
        "length" => {
            if let (Ok(v), Some(ui)) = (arg.trim().parse::<u32>(), s.walk.as_mut()) {
                ui.len = v.clamp(1, MOST);
            }
        }
        "apply" => {
            apply_walk(e, s);
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::Cel;
    use std::time::Instant;

    /// A 12-frame walk to the right on the spot, `w` × `h`: a foot on the ground sliding
    /// left `v` px a frame for six frames while the other is lifted and comes forward, then
    /// the other way round; a body above.
    fn walk(w: u32, h: u32, v: i32) -> Vec<Vec<u8>> {
        (0..12)
            .map(|k| {
                let mut px = vec![0u8; (w * h * 4) as usize];
                let mut blob = |cx: i32, cy: i32, rx: i32, ry: i32| {
                    for y in (cy - ry).max(0)..(cy + ry).min(h as i32) {
                        for x in (cx - rx).max(0)..(cx + rx).min(w as i32) {
                            let o = ((y as u32 * w + x as u32) * 4) as usize;
                            px[o..o + 4].copy_from_slice(&[20, 20, 20, 255]);
                        }
                    }
                };
                let phase = k % 6;
                let planted = 150 - v * phase;
                let lifted = 150 - 5 * v + 2 * v * phase;
                blob(120, 60, 12, 40);
                blob(planted, h as i32 - 4, 10, 4);
                blob(lifted, h as i32 - 22, 10, 4);
                px
            })
            .collect()
    }

    #[test]
    fn the_planted_foots_speed_is_measured_and_checked() {
        let (w, h) = (240, 140);
        let (p, ground) = ground_profiles(&walk(w, h, 6), (w, h));
        assert_eq!(ground, h - 1);
        assert_eq!(measure(&p, 40), Some(-6.0), "6 px a frame to the left");
        let c = check_feet(&p, -6.0);
        assert!(c.slips.is_empty(), "{c:?}");
        assert!(c.planted >= 8);
        // a wrong speed: it slips
        let c = check_feet(&p, -3.0);
        assert!(!c.slips.is_empty());
        assert!(c.said().starts_with("Slips on frames"));
    }

    #[test]
    fn a_12_frame_walk_loops_over_a_long_background_with_the_foot_put() {
        let (w, h) = (240, 140);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        let pics = walk(w, h, 6);
        let ds: Vec<u32> = pics
            .iter()
            .map(|px| {
                let d = e.painter.new_drawing();
                assert!(e.painter.put_drawing(d, px));
                d
            })
            .collect();
        s.active_layer = 0;
        s.sheet.tracks[0].kind = 'C';
        s.sheet.tracks[0].cels = ds.iter().map(|d| Cel::new(*d, 1, Mark::None)).collect();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        let character = s.sheet.tracks[0].layer;
        let bg = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer != character)
            .unwrap()
            .layer;
        s.strips.range = Some((0, frames::FrameRange { from: 0, to: 11 }));
        assert!(apply(&mut e, &mut s, OPEN));
        let ui = s.walk.clone().unwrap();
        assert_eq!(ui.stride, -72.0, "measured: 6 px a frame, 12 frames");
        assert!(ui.check.as_ref().unwrap().slips.is_empty());
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}background {bg}")));
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}length 96")));
        assert!(apply(&mut e, &mut s, APPLY));
        // the cycle repeats over 96 frames
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == character)
            .unwrap();
        for f in 0..96 {
            assert_eq!(t.drawing_at(f), ds[(f % 12) as usize], "frame {f}");
        }
        // the background slides 6 px a frame: where the planted foot is against it stays
        // put, all 96 frames (eight cycles)
        let keys = s.motion[&bg].clone();
        for f in 0..96u32 {
            let phase = (f % 12) % 6;
            let foot = 150.0 - 6.0 * phase as f32;
            let bgx = crate::shell::engine::motion::motion_at(&keys, f).dx;
            // the foot's place on the ground: the same while it's planted
            let on_ground = foot - bgx;
            let first = 150.0 - crate::shell::engine::motion::motion_at(&keys, f - phase).dx;
            assert!(
                (on_ground - first).abs() < 0.01,
                "frame {f}: {on_ground} vs {first}"
            );
        }
        assert!((crate::shell::engine::motion::motion_at(&keys, 95).dx + 6.0 * 95.0).abs() < 0.01);
        // one undo step puts it back
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == character)
            .unwrap();
        assert_eq!(t.end(), 12);
    }
}
