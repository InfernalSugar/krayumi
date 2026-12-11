//! Camera shake (S23-T25): presets (impact, rumble, handheld, earthquake) with a strength,
//! a speed and a fall-off, laid on a cut's camera as keys, one a frame
//! ([`super::frames::cuts::ShakeKey`]). The keys are the shake: playback, the whole scene
//! playing and exports all read them ([`super::frames::cuts::camera_at`]), so it plays and
//! exports the same, and each can be moved by hand afterwards.
//!
//! - **The movement** is smooth noise (the same every time for a take, so a shake can be
//!   made again exactly; Another take gives another), at the preset's own speed, scaled by
//!   the strength (100: 5 % of the camera's width) and faded out by the fall-off.
//! - **Zoomed in to hide the edges:** a camera that's as big as the canvas has nowhere to
//!   move, so the keys zoom it in just enough that the shake never shows past the canvas
//!   (all the cut's keys the same zoom, so the framing doesn't jump). Turned off, the edges
//!   show when it moves past them.
//! - **One undo step** an apply, a nudge, a deleted key.

use super::Engine;
use super::frames::{self, cuts};
use crate::state::State;

/// "Shake: preset <id>|strength <n>|speed <x>|falloff <x>|start <frame>|length <n>|fit
/// on|off|take|apply|key <i>|nudge <dx> <dy>|delete key|clear".
pub const PREFIX: &str = "Shake: ";
pub const OPEN: &str = "Camera shake…";
pub const CLOSE: &str = "Shake: close";
/// (spelt out: practice checks look for them)
pub const APPLY: &str = "Shake: apply";
pub const NUDGE: &str = "Shake: nudge ";
/// The longest shake (frames).
pub const MOST: u32 = 2400;

/// A preset: its id, name, what it's for, length in frames at 24 fps, strength (0–100),
/// fall-off (0: keeps going, 1: dies away) and its movement: a fast shake (cycles a second)
/// and a slow sway under it, as shares of the strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub frames: u32,
    pub strength: u32,
    pub falloff: f32,
    pub fast_hz: f64,
    pub fast: f64,
    pub slow_hz: f64,
    pub slow: f64,
}

pub const PRESETS: [Preset; 4] = [
    Preset {
        id: "impact",
        name: "Impact",
        about: "One hard jolt that dies away: a hit, a landing, a door slammed",
        frames: 8,
        strength: 60,
        falloff: 1.0,
        fast_hz: 9.0,
        fast: 1.0,
        slow_hz: 0.0,
        slow: 0.0,
    },
    Preset {
        id: "rumble",
        name: "Rumble",
        about: "A fast, steady buzz: engines, a train going by, something huge nearby",
        frames: 24,
        strength: 20,
        falloff: 0.2,
        fast_hz: 14.0,
        fast: 1.0,
        slow_hz: 0.0,
        slow: 0.0,
    },
    Preset {
        id: "handheld",
        name: "Handheld",
        about: "A slow, gentle drift, as if someone holds the camera: documentary, found footage",
        frames: 72,
        strength: 15,
        falloff: 0.0,
        fast_hz: 3.0,
        fast: 0.15,
        slow_hz: 0.45,
        slow: 1.0,
    },
    Preset {
        id: "earthquake",
        name: "Earthquake",
        about: "Strong, heavy shaking with a sway: explosions nearby, the ground giving way",
        frames: 48,
        strength: 70,
        falloff: 0.4,
        fast_hz: 6.0,
        fast: 1.0,
        slow_hz: 0.9,
        slow: 0.6,
    },
];

pub fn preset(id: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[0])
}

/// The Camera shake card ([`State::shake`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ShakeUi {
    /// the cut it's on (scene, cut)
    pub cut: (usize, usize),
    pub preset: &'static str,
    /// 0–100
    pub strength: u32,
    /// how fast it shakes (1: the preset's own speed; 0.25–4)
    pub speed: f32,
    /// 0 (keeps going) – 1 (dies away by the end)
    pub falloff: f32,
    /// the first frame it shakes on, and for how many frames
    pub start: u32,
    pub len: u32,
    /// zoom in so the shake never shows past the canvas
    pub fit: bool,
    /// which take of the noise (Another take: the next)
    pub take: u32,
    /// the key picked to move by hand (an index into the cut's keys)
    pub key: Option<usize>,
}

impl ShakeUi {
    pub fn new(cut: (usize, usize), start: u32) -> ShakeUi {
        let p = &PRESETS[0];
        ShakeUi {
            cut,
            preset: p.id,
            strength: p.strength,
            speed: 1.0,
            falloff: p.falloff,
            start,
            len: p.frames,
            fit: true,
            take: 0,
            key: None,
        }
    }
}

/// A number from -1 to 1 for whole step `i` of take `seed` (the same every time).
fn hash(seed: u32, i: i64) -> f64 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (seed as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 32;
    (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// Smooth noise (-1–1) at `t` steps along, for take `seed`.
fn noise(seed: u32, t: f64) -> f64 {
    let i = t.floor();
    let u = t - i;
    let s = u * u * (3.0 - 2.0 * u);
    let (a, b) = (hash(seed, i as i64), hash(seed, i as i64 + 1));
    a + (b - a) * s
}

/// The shake's moves (x, y canvas pixels) for each of its `len` frames, from `ui`'s settings
/// on a camera `cam_w` wide, at `fps`. Frame 0 is the jolt's (an impact hits at once).
pub fn moves(ui: &ShakeUi, cam_w: f64, fps: u32) -> Vec<(f64, f64)> {
    let p = preset(ui.preset);
    let amp = ui.strength.min(100) as f64 / 100.0 * 0.05 * cam_w;
    let fps = fps.max(1) as f64;
    let speed = ui.speed.clamp(0.25, 4.0) as f64;
    let n = ui.len.clamp(1, MOST);
    let seed = ui
        .take
        .wrapping_mul(7919)
        .wrapping_add(p.id.len() as u32 * 131);
    (0..n)
        .map(|i| {
            let secs = i as f64 / fps;
            let u = i as f64 / n as f64;
            // (fall-off: 0 keeps going, 1 dies away as (1 − u)²)
            let fade = (1.0 - u)
                .max(0.0)
                .powf(ui.falloff.clamp(0.0, 1.0) as f64 * 2.0);
            let along = |axis: u32| {
                let fast = noise(seed + axis, secs * p.fast_hz * speed);
                let slow = if p.slow > 0.0 {
                    noise(seed + 50 + axis, secs * p.slow_hz * speed)
                } else {
                    0.0
                };
                (fast * p.fast + slow * p.slow) / (p.fast + p.slow).max(1e-6)
            };
            let (mut x, mut y) = (along(0), along(1));
            if p.id == "impact" && i == 0 {
                // (the hit itself: down, hard)
                (x, y) = (x * 0.4, 1.0);
            }
            // (y a little less than x: shakes read mostly sideways, as a camera on a body)
            (x * amp * fade, y * amp * fade * 0.8)
        })
        .collect()
}

/// How far in (1: not at all, at most 1.5) a camera `c` on a `dw` × `dh` canvas must zoom
/// so that moving it by up to `mx`, `my` never shows past the canvas.
pub fn zoom_to_fit(c: cuts::Camera, (dw, dh): (u32, u32), mx: f64, my: f64) -> f64 {
    let (dw, dh) = (dw as f64, dh as f64);
    let room_x = c.x.min(dw - c.x - c.w).max(0.0);
    let room_y = c.y.min(dh - c.y - c.h).max(0.0);
    // (zoomed by z, each side gives w (1 − 1/z) / 2 more)
    let need = |m: f64, room: f64, w: f64| {
        let more = (m - room).max(0.0);
        if more <= 0.0 {
            1.0
        } else {
            1.0 / (1.0 - (2.0 * more / w).min(0.6))
        }
    };
    need(mx, room_x, c.w)
        .max(need(my, room_y, c.h))
        .clamp(1.0, 1.5)
}

/// `ui`'s shake laid on its cut's keys: frames `start..start + len` replaced (one before it
/// at rest, and one after: it starts and ends still), the cut's other keys kept; with fit,
/// every key zoomed in as much as the cut's strongest shake needs.
pub fn laid(s: &State, ui: &ShakeUi) -> Vec<cuts::ShakeKey> {
    let (si, ci) = ui.cut;
    let cam = cuts::camera_of(s, si, ci);
    let mv = moves(ui, cam.w, s.fps);
    let end = ui.start + mv.len() as u32;
    let old = s
        .cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .map(|c| c.shake.clone())
        .unwrap_or_default();
    let from = ui.start.saturating_sub(1);
    let mut keys: Vec<cuts::ShakeKey> = old
        .into_iter()
        .filter(|k| k.frame < from || k.frame > end)
        .collect();
    let key = |frame: u32, (x, y): (f64, f64)| cuts::ShakeKey {
        frame,
        x,
        y,
        zoom: 1.0,
    };
    if ui.start > 0 {
        keys.push(key(ui.start - 1, (0.0, 0.0)));
    }
    for (i, m) in mv.iter().enumerate() {
        keys.push(key(ui.start + i as u32, *m));
    }
    keys.push(key(end, (0.0, 0.0)));
    keys.sort_by_key(|k| k.frame);
    keys.dedup_by_key(|k| k.frame);
    fit(s, ui.cut, &mut keys, ui.fit);
    keys
}

/// Every key zoomed in as far as the strongest move needs (or not at all, without `on`).
fn fit(s: &State, (si, ci): (usize, usize), keys: &mut [cuts::ShakeKey], on: bool) {
    let cam = cuts::camera_of(s, si, ci);
    let mx = keys.iter().map(|k| k.x.abs()).fold(0.0, f64::max);
    let my = keys.iter().map(|k| k.y.abs()).fold(0.0, f64::max);
    let z = if on {
        zoom_to_fit(cam, (s.view.doc_w, s.view.doc_h), mx, my)
    } else {
        1.0
    };
    for k in keys {
        k.zoom = z;
    }
}

/// Opens the card on the open cut, starting on the current frame.
pub fn open(s: &mut State) {
    let mut ui = ShakeUi::new((s.cuts.scene, s.cuts.cut), s.frame);
    // (an existing shake: its zoom says whether it's fitted)
    if let Some(k) = s.cuts.open_cut().shake.first() {
        ui.fit = k.zoom > 1.0
            || s.cuts
                .open_cut()
                .shake
                .iter()
                .all(|k| k.x == 0.0 && k.y == 0.0);
    }
    s.shake = Some(ui);
}

fn put_keys(s: &mut State, (si, ci): (usize, usize), keys: Vec<cuts::ShakeKey>) -> bool {
    let Some(c) = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci)) else {
        return false;
    };
    if c.shake == keys {
        return false;
    }
    s.cuts.edit()[si].cuts[ci].shake = keys;
    true
}

/// The key picked, or the one on the current frame.
fn picked_key(s: &State, ui: &ShakeUi, keys: &[cuts::ShakeKey]) -> Option<usize> {
    ui.key
        .filter(|i| *i < keys.len())
        .or_else(|| keys.iter().position(|k| k.frame == s.frame))
}

pub fn apply(_e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    if name == CLOSE {
        s.shake = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let Some(mut ui) = s.shake.clone() else {
        return true;
    };
    // (the card follows the open cut)
    if ui.cut != (s.cuts.scene, s.cuts.cut) {
        ui.cut = (s.cuts.scene, s.cuts.cut);
        ui.key = None;
    }
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    let keys = s.cuts.open_cut().shake.clone();
    match word {
        "preset" => {
            let p = preset(arg);
            ui.preset = p.id;
            ui.strength = p.strength;
            ui.falloff = p.falloff;
            ui.speed = 1.0;
            // (its length at this rate)
            ui.len = ((p.frames as f64 * s.fps.max(1) as f64 / 24.0).round() as u32).clamp(1, MOST);
        }
        "strength" => {
            if let Ok(v) = arg.parse::<u32>() {
                ui.strength = v.min(100);
            }
        }
        "speed" => {
            if let Ok(v) = arg.parse::<f32>()
                && v.is_finite()
            {
                ui.speed = v.clamp(0.25, 4.0);
            }
        }
        "falloff" => {
            if let Ok(v) = arg.parse::<f32>()
                && v.is_finite()
            {
                ui.falloff = v.clamp(0.0, 1.0);
            }
        }
        "start" => {
            if let Ok(v) = arg.parse::<u32>() {
                ui.start = v.min(s.frames.saturating_sub(1));
            }
        }
        "length" => {
            if let Ok(v) = arg.parse::<u32>() {
                ui.len = v.clamp(1, MOST);
            }
        }
        "fit" => {
            ui.fit = arg == "on";
            let mut k = keys.clone();
            fit(s, ui.cut, &mut k, ui.fit);
            put_keys(s, ui.cut, k);
        }
        "take" => {
            ui.take = ui.take.wrapping_add(1);
            // (a shake already laid here: made again with the new take)
            let laid_here = keys.iter().any(|k| k.frame == ui.start);
            if laid_here {
                let k = laid(s, &ui);
                put_keys(s, ui.cut, k);
            }
        }
        "apply" => {
            let k = laid(s, &ui);
            put_keys(s, ui.cut, k);
            ui.key = None;
        }
        "key" => {
            ui.key = arg.parse::<usize>().ok().filter(|i| *i < keys.len());
            if let Some(k) = ui.key.map(|i| keys[i]) {
                s.frame = k.frame.min(s.frames.saturating_sub(1));
                frames::derive(s);
            }
        }
        "nudge" => {
            let mut it = arg.split_whitespace().map(|v| v.parse::<f64>());
            if let (Some(Ok(dx)), Some(Ok(dy))) = (it.next(), it.next())
                && dx.is_finite()
                && dy.is_finite()
            {
                let mut k = keys.clone();
                let i = match picked_key(s, &ui, &k) {
                    Some(i) => i,
                    None => {
                        // (no key here: one is made where the shake is now, then moved)
                        let (x, y, zoom) = cuts::shake_at(&k, s.frame);
                        let at = k.partition_point(|q| q.frame < s.frame);
                        k.insert(
                            at,
                            cuts::ShakeKey {
                                frame: s.frame,
                                x,
                                y,
                                zoom: if k.is_empty() { 1.0 } else { zoom },
                            },
                        );
                        at
                    }
                };
                k[i].x = (k[i].x + dx).clamp(-100_000.0, 100_000.0);
                k[i].y = (k[i].y + dy).clamp(-100_000.0, 100_000.0);
                ui.key = Some(i);
                put_keys(s, ui.cut, k);
            }
        }
        "delete" => {
            let mut k = keys.clone();
            if let Some(i) = picked_key(s, &ui, &k) {
                k.remove(i);
                ui.key = None;
                put_keys(s, ui.cut, k);
            }
        }
        "clear" => {
            put_keys(s, ui.cut, Vec::new());
            ui.key = None;
        }
        _ => {}
    }
    s.shake = Some(ui);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::cuts::{Camera, camera_at};

    fn state() -> State {
        let mut s = State::demo();
        s.fps = 24;
        s.view.doc_w = 1920;
        s.view.doc_h = 1080;
        s
    }

    /// Done when: an impact shake on 8 frames plays and exports the same, and its keys can
    /// be tweaked by hand.
    #[test]
    fn an_impact_on_eight_frames_plays_and_exports_the_same_and_its_keys_move_by_hand() {
        let mut e = Engine::new(64, 36);
        let mut s = state();
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        assert!(apply(&mut e, &mut s, OPEN));
        apply(&mut e, &mut s, "Shake: preset impact");
        apply(&mut e, &mut s, "Shake: start 4");
        apply(&mut e, &mut s, "Shake: length 8");
        let rev = s.cuts.rev;
        apply(&mut e, &mut s, APPLY);
        assert_eq!(s.cuts.rev, rev + 1, "one undo step");
        let keys = s.cuts.open_cut().shake.clone();
        // at rest before, 8 shaking frames, at rest after
        assert_eq!(keys.first().map(|k| k.frame), Some(3));
        assert_eq!(keys.last().map(|k| k.frame), Some(12));
        assert_eq!(keys.len(), 10);
        let whole = Camera::whole(1920, 1080);
        // (the whole canvas: zoomed in so the edges never show)
        let z = keys[0].zoom;
        assert!(z > 1.0 && z < 1.2, "zoom {z}");
        for f in 0..20 {
            let c = camera_at(&s, si, ci, f);
            assert!(c.x >= -1e-6 && c.y >= -1e-6, "frame {f}: {c:?}");
            assert!(
                c.x + c.w <= 1920.0 + 1e-6 && c.y + c.h <= 1080.0 + 1e-6,
                "frame {f}"
            );
        }
        // the hit: frame 4 moves, and hard (down); before and after, still
        let rest = camera_at(&s, si, ci, 0);
        assert_eq!(rest, camera_at(&s, si, ci, 3));
        assert_eq!(rest, camera_at(&s, si, ci, 15));
        let hit = camera_at(&s, si, ci, 4);
        assert!(hit.y - rest.y > 20.0, "{hit:?} vs {rest:?}");
        // dying away: the last shaking frame moves less than the hit
        let last = camera_at(&s, si, ci, 11);
        assert!((last.y - rest.y).abs() + (last.x - rest.x).abs() < (hit.y - rest.y).abs());
        assert!(rest.w < whole.w);
        // exports: the same cameras, frame by frame
        let plan = super::super::export::Plan::new(&s, 0, 15);
        let mut f = 0u32;
        for pf in &plan.frames {
            for _ in 0..pf.repeat {
                let c = camera_at(&s, si, ci, f);
                assert_eq!(plan.cameras[pf.cam], [c.x, c.y, c.w, c.h], "frame {f}");
                f += 1;
            }
        }
        assert_eq!(f, 16);
        // by hand: frame 6's key moved 10 px right, 5 up (one undo step)
        apply(&mut e, &mut s, "Shake: key 3");
        assert_eq!(s.frame, 6);
        let before = camera_at(&s, si, ci, 6);
        let rev = s.cuts.rev;
        apply(&mut e, &mut s, "Shake: nudge 10 -5");
        assert_eq!(s.cuts.rev, rev + 1);
        let after = camera_at(&s, si, ci, 6);
        assert!((after.x - before.x - 10.0).abs() < 1e-9);
        assert!((after.y - before.y + 5.0).abs() < 1e-9);
        // a key deleted: the frame goes between its neighbours
        apply(&mut e, &mut s, "Shake: delete key");
        assert_eq!(s.cuts.open_cut().shake.len(), 9);
        apply(&mut e, &mut s, "Shake: clear");
        assert!(s.cuts.open_cut().shake.is_empty());
        assert_eq!(camera_at(&s, si, ci, 6), Camera::of(None, 1920, 1080));
    }

    #[test]
    fn the_same_take_shakes_the_same_and_another_take_differently() {
        let ui = ShakeUi::new((0, 0), 0);
        assert_eq!(moves(&ui, 1000.0, 24), moves(&ui, 1000.0, 24));
        let mut other = ui.clone();
        other.take = 1;
        assert_ne!(moves(&ui, 1000.0, 24), moves(&other, 1000.0, 24));
        // strength 0: still; strength 100: at most 5 % of the camera's width
        let mut none = ui.clone();
        none.strength = 0;
        assert!(moves(&none, 1000.0, 24).iter().all(|m| *m == (0.0, 0.0)));
        for p in PRESETS {
            let mut u = ui.clone();
            u.preset = p.id;
            u.strength = 100;
            u.len = 96;
            let m = moves(&u, 1000.0, 24);
            assert!(
                m.iter()
                    .all(|(x, y)| x.abs() <= 50.0 + 1e-9 && y.abs() <= 50.0)
            );
            assert!(m.iter().any(|(x, _)| x.abs() > 1.0), "{} moves", p.id);
        }
    }

    #[test]
    fn handheld_drifts_slowly_and_impact_shakes_fast() {
        // (how far it goes from one frame to the next, against how far it goes at all)
        let jitter = |id: &'static str| {
            let mut u = ShakeUi::new((0, 0), 0);
            u.preset = id;
            u.strength = 100;
            u.falloff = 0.0;
            u.len = 96;
            let m = moves(&u, 1000.0, 24);
            let step: f64 = m.windows(2).map(|w| (w[1].0 - w[0].0).abs()).sum::<f64>() / 95.0;
            let reach = m.iter().map(|v| v.0.abs()).fold(0.0, f64::max);
            step / reach
        };
        assert!(jitter("handheld") < jitter("rumble") / 2.0);
    }

    #[test]
    fn a_camera_with_room_on_the_canvas_isnt_zoomed() {
        let c = Camera {
            x: 200.0,
            y: 200.0,
            w: 1000.0,
            h: 600.0,
        };
        assert_eq!(zoom_to_fit(c, (1400, 1000), 50.0, 50.0), 1.0);
        assert!(zoom_to_fit(c, (1400, 1000), 300.0, 0.0) > 1.0);
    }

    #[test]
    fn a_shake_survives_saving_and_opening() {
        let mut e = Engine::new(64, 36);
        let mut s = state();
        apply(&mut e, &mut s, OPEN);
        apply(&mut e, &mut s, "Shake: preset earthquake");
        apply(&mut e, &mut s, APPLY);
        let keys = s.cuts.open_cut().shake.clone();
        assert!(!keys.is_empty());
        let file = ppstudio::ShakeKey {
            frame: keys[2].frame,
            x: keys[2].x,
            y: keys[2].y,
            zoom: keys[2].zoom,
        };
        let json = serde_json::to_string(&file).unwrap();
        let back: ppstudio::ShakeKey = serde_json::from_str(&json).unwrap();
        assert_eq!(back, file);
        // (an old key without a zoom: not zoomed)
        let old: ppstudio::ShakeKey = serde_json::from_str(r#"{"frame":3,"x":1,"y":2}"#).unwrap();
        assert_eq!(old.zoom, 1.0);
    }
}
