//! Camera moves (S9-T05): a cut's camera moving over the canvas on keys (pan, zoom, truck
//! in and out, across a background wider than the frame), and the multiplane: each layer
//! at its own distance, so far layers move less than near ones as the camera moves.
//!
//! - **Keys** are the camera's frame on a cut frame ([`cuts::CameraKey`]); between two the
//!   camera's middle moves with the first one's ease and its size changes by ratio
//!   ([`cuts::keyed_camera`]). Playback, the whole scene playing and every export read them
//!   ([`cuts::camera_at`]); the shake moves the camera on top.
//! - **Presets** lay two keys, the first frame and the last: a pan (left, right, up, down),
//!   a zoom or a truck (in, out), across the whole canvas, or the move the storyboard panel's
//!   arrow says. A camera as big as the canvas is made smaller first, so it has room to move.
//! - **Zoom or truck:** a lens's zoom grows every layer alike; a truck moves the camera in,
//!   so near layers grow faster than far ones (`CutData::lens`).
//! - **The multiplane:** a layer's distance ([`State::depths`]): 1 as drawn, 4 a far
//!   background that moves a quarter as much, 0.5 a foreground that moves twice as much
//!   ([`crate::shell::engine::motion::parallax`]).
//! - Each change is one undo step (the timeline's).

use super::Engine;
use super::frames::{self, cuts};
use crate::state::State;

/// "Camera: preset <id>|key|pick <i>|nudge <dx> <dy>|zoom <k>|ease <id>|delete key|clear|
/// lens on|off|depth <layer> <d>"
pub const PREFIX: &str = "Camera: ";
pub const OPEN: &str = "Camera moves…";
pub const CLOSE: &str = "Camera: close";
/// (spelt out: practice checks look for them)
pub const PRESET: &str = "Camera: preset ";
pub const DEPTH: &str = "Camera: depth ";

/// The presets: id, name, what it does.
pub const PRESETS: [(&str, &str, &str); 9] = [
    (
        "pan-right",
        "Pan right",
        "The camera slides right over the picture",
    ),
    (
        "pan-left",
        "Pan left",
        "The camera slides left over the picture",
    ),
    ("pan-up", "Pan up", "The camera rises over the picture"),
    ("pan-down", "Pan down", "The camera sinks over the picture"),
    (
        "zoom-in",
        "Zoom in",
        "The lens closes in: everything grows alike",
    ),
    (
        "zoom-out",
        "Zoom out",
        "The lens opens out: everything shrinks alike",
    ),
    (
        "truck-in",
        "Truck in",
        "The camera moves in: near layers grow faster than far ones",
    ),
    (
        "truck-out",
        "Truck out",
        "The camera moves back: near layers shrink faster than far ones",
    ),
    (
        "across",
        "Pan across the canvas",
        "From one end of a wide (or tall) canvas to the other, the frame as tall (or wide) as it",
    ),
];

/// The multiplane's distances offered (and their names).
pub const DEPTHS: [(f32, &str); 7] = [
    (0.5, "Close to the lens"),
    (1.0, "As drawn"),
    (1.5, "Just behind"),
    (2.0, "Behind"),
    (4.0, "Far"),
    (8.0, "Far away"),
    (30.0, "Sky"),
];

/// The Camera moves card ([`State::camera_ui`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CameraUi {
    /// the cut it's on (scene, cut)
    pub cut: (usize, usize),
    /// the key picked (an index into the cut's keys)
    pub key: Option<usize>,
    /// the multiplane's list scrolled to (a layer index)
    pub scroll: usize,
}

/// Opens the card on the open cut.
pub fn open(s: &mut State) {
    s.camera_ui = Some(CameraUi {
        cut: (s.cuts.scene, s.cuts.cut),
        key: None,
        scroll: 0,
    });
}

/// The cut's camera keys.
pub fn keys_of(s: &State, (si, ci): (usize, usize)) -> Vec<cuts::CameraKey> {
    s.cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .map(|c| c.camera_keys.clone())
        .unwrap_or_default()
}

fn put_keys(s: &mut State, (si, ci): (usize, usize), keys: Vec<cuts::CameraKey>) -> bool {
    let Some(c) = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci)) else {
        return false;
    };
    let keys = cuts::camera_keys(keys.into_iter());
    if c.camera_keys == keys {
        return false;
    }
    s.cuts.edit()[si].cuts[ci].camera_keys = keys;
    true
}

fn set_lens(s: &mut State, (si, ci): (usize, usize), lens: bool) {
    if s.cuts
        .scenes
        .get(si)
        .and_then(|sc| sc.cuts.get(ci))
        .is_some_and(|c| c.lens != lens)
    {
        s.cuts.edit()[si].cuts[ci].lens = lens;
    }
}

/// The two keys preset `id` lays on a cut `len` frames long whose camera is `base`, on a
/// `dw` × `dh` canvas (None: not a preset). A camera as big as the canvas is first made
/// smaller (three quarters), so a pan has room.
pub fn preset_keys(
    id: &str,
    base: cuts::Camera,
    (dw, dh): (u32, u32),
    len: u32,
) -> Option<Vec<cuts::CameraKey>> {
    let last = len.max(2) - 1;
    let (cw, ch) = (dw as f64, dh as f64);
    let whole = base.w >= cw - 0.5 && base.h >= ch - 0.5;
    let start = if whole && id.starts_with("pan") {
        base.zoom(0.75, dw, dh)
    } else {
        base
    };
    let key = |frame: u32, cam: cuts::Camera| cuts::CameraKey {
        frame,
        cam: cuts::Camera::of(Some(cam), dw, dh),
        ease: "inout".into(),
    };
    let at = |x: f64, y: f64, c: cuts::Camera| cuts::Camera { x, y, ..c };
    let (a, b) = match id {
        "pan-right" => (at(0.0, start.y, start), at(cw - start.w, start.y, start)),
        "pan-left" => (at(cw - start.w, start.y, start), at(0.0, start.y, start)),
        "pan-down" => (at(start.x, 0.0, start), at(start.x, ch - start.h, start)),
        "pan-up" => (at(start.x, ch - start.h, start), at(start.x, 0.0, start)),
        "zoom-in" | "truck-in" => (base, base.zoom(0.6, dw, dh)),
        "zoom-out" | "truck-out" => (base.zoom(0.6, dw, dh), base),
        "across" => {
            // (the frame as tall as the canvas, the base's shape; along the longer way)
            let aspect = base.w / base.h.max(1.0);
            if cw / ch >= aspect {
                let h = ch;
                let w = (h * aspect).min(cw);
                (
                    cuts::Camera {
                        x: 0.0,
                        y: 0.0,
                        w,
                        h,
                    },
                    cuts::Camera {
                        x: cw - w,
                        y: 0.0,
                        w,
                        h,
                    },
                )
            } else {
                let w = cw;
                let h = (w / aspect.max(1e-6)).min(ch);
                (
                    cuts::Camera {
                        x: 0.0,
                        y: 0.0,
                        w,
                        h,
                    },
                    cuts::Camera {
                        x: 0.0,
                        y: ch - h,
                        w,
                        h,
                    },
                )
            }
        }
        _ => return None,
    };
    Some(vec![key(0, a), key(last, b)])
}

/// The preset the storyboard panel's arrow (`CutData::camera_move`) asks for.
pub fn board_preset(s: &State, (si, ci): (usize, usize)) -> Option<&'static str> {
    let mv = s
        .cuts
        .scenes
        .get(si)?
        .cuts
        .get(ci)?
        .camera_move
        .as_deref()?;
    PRESETS.iter().map(|p| p.0).find(|id| *id == mv)
}

/// A layer: its painter id, "active", or "#n" (the n-th on the timeline, as Help's
/// previews name them).
fn layer_arg(e: &Engine, s: &State, a: &str) -> Option<u32> {
    let id = match a {
        "active" => Some(e.painter.active_layer()),
        _ if a.starts_with('#') => a[1..]
            .parse::<usize>()
            .ok()
            .and_then(|n| s.sheet.tracks.get(n.checked_sub(1)?))
            .map(|t| t.layer),
        _ => a.parse::<u32>().ok(),
    }?;
    e.painter.layers().iter().any(|l| l.id == id).then_some(id)
}

/// Sets a layer's distance on the multiplane (1: as drawn, taken off).
pub fn set_depth(s: &mut State, layer: u32, d: f32) {
    if !d.is_finite() {
        return;
    }
    let d = d.clamp(ppstudio::DEPTH_MIN, ppstudio::DEPTH_MAX);
    if (d - 1.0).abs() < 1e-3 {
        s.depths.remove(&layer);
    } else {
        s.depths.insert(layer, d);
    }
}

/// The key picked, or the one on the current frame.
fn picked(s: &State, ui: &CameraUi, keys: &[cuts::CameraKey]) -> Option<usize> {
    ui.key
        .filter(|i| *i < keys.len())
        .or_else(|| keys.iter().position(|k| k.frame == s.frame))
}

/// The key picked, or one made on the current frame where the camera is now; its index.
fn picked_or_made(s: &State, ui: &CameraUi, keys: &mut Vec<cuts::CameraKey>) -> usize {
    if let Some(i) = picked(s, ui, keys) {
        return i;
    }
    let (si, ci) = ui.cut;
    let cam = cuts::moved_camera(s, si, ci, s.frame as f64);
    let at = keys.partition_point(|k| k.frame < s.frame);
    keys.insert(
        at,
        cuts::CameraKey {
            frame: s.frame,
            cam,
            ease: "inout".into(),
        },
    );
    at
}

pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(s);
        return true;
    }
    if name == CLOSE {
        s.camera_ui = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let arg = arg.trim();
    // (the depth works with the card closed: a layer's own)
    if word == "depth" {
        let mut it = arg.split_whitespace();
        if let (Some(l), Some(Ok(d))) = (it.next(), it.next().map(str::parse::<f32>))
            && let Some(id) = layer_arg(e, s, l)
        {
            set_depth(s, id, d);
            super::motion::show(e, s);
        }
        return true;
    }
    if s.camera_ui.is_none() {
        open(s);
    }
    let Some(mut ui) = s.camera_ui.clone() else {
        return true;
    };
    // (the card follows the open cut)
    if ui.cut != (s.cuts.scene, s.cuts.cut) {
        ui.cut = (s.cuts.scene, s.cuts.cut);
        ui.key = None;
    }
    let cut = ui.cut;
    let (dw, dh) = (s.view.doc_w, s.view.doc_h);
    let keys = keys_of(s, cut);
    match word {
        "preset" => {
            let id = if arg == "board" {
                board_preset(s, cut).unwrap_or("")
            } else {
                arg
            };
            let base = match keys.first() {
                // (keys there: the move starts where the first one is)
                Some(k) => cuts::Camera::of(Some(k.cam), dw, dh),
                None => cuts::camera_of(s, cut.0, cut.1),
            };
            let len = cuts::len_of(s, cut.0, cut.1).max(s.frames);
            if let Some(k) = preset_keys(id, base, (dw, dh), len) {
                put_keys(s, cut, k);
                set_lens(s, cut, id.starts_with("zoom"));
                ui.key = None;
                let name = PRESETS.iter().find(|p| p.0 == id).map_or(id, |p| p.1);
                s.project.note = format!("{name} on the cut's camera: press Play to see it.");
            } else if arg == "board" {
                s.project.note =
                    "This cut's storyboard panel has no camera move arrow to follow.".into();
            }
        }
        "key" => {
            let mut k = keys.clone();
            ui.key = Some(picked_or_made(s, &ui, &mut k));
            put_keys(s, cut, k);
        }
        "pick" => {
            ui.key = arg.parse::<usize>().ok().filter(|i| *i < keys.len());
            if let Some(k) = ui.key.map(|i| keys[i].frame) {
                s.frame = k.min(s.frames.saturating_sub(1));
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
                let i = picked_or_made(s, &ui, &mut k);
                // (in shares of the camera's width: the buttons move it 5 %)
                let c = k[i].cam;
                k[i].cam = cuts::Camera::of(
                    Some(cuts::Camera {
                        x: c.x + dx * c.w,
                        y: c.y + dy * c.w,
                        ..c
                    }),
                    dw,
                    dh,
                );
                ui.key = Some(i);
                put_keys(s, cut, k);
            }
        }
        "zoom" => {
            if let Ok(z) = arg.parse::<f64>()
                && z.is_finite()
                && z > 0.0
            {
                let mut k = keys.clone();
                let i = picked_or_made(s, &ui, &mut k);
                k[i].cam = k[i].cam.zoom(z.clamp(0.2, 5.0), dw, dh);
                ui.key = Some(i);
                put_keys(s, cut, k);
            }
        }
        "ease" => {
            if cuts::CAMERA_EASES.contains(&arg) {
                let mut k = keys.clone();
                if let Some(i) = picked(s, &ui, &k) {
                    k[i].ease = arg.to_string();
                    put_keys(s, cut, k);
                }
            }
        }
        "delete" => {
            let mut k = keys.clone();
            if let Some(i) = picked(s, &ui, &k) {
                k.remove(i);
                ui.key = None;
                put_keys(s, cut, k);
            }
        }
        "clear" => {
            put_keys(s, cut, Vec::new());
            ui.key = None;
        }
        "lens" => set_lens(s, cut, arg == "on"),
        "scroll" => {
            if let Ok(n) = arg.parse::<usize>() {
                ui.scroll = n.min(s.layers.len().saturating_sub(1));
            }
        }
        _ => {}
    }
    s.camera_ui = Some(ui);
    super::motion::show(e, s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::frames::cuts::{Camera, camera_at};

    fn state() -> State {
        let mut s = State::demo();
        s.fps = 24;
        s.view.doc_w = 3840;
        s.view.doc_h = 1080;
        s.frames = 48;
        s
    }

    /// Done when: a pan across a background twice as wide as the frame plays from one end
    /// to the other, easing in and out, and every key can be moved by hand.
    #[test]
    fn a_pan_across_a_wide_background_eases_from_end_to_end() {
        let mut e = Engine::new(64, 36);
        let mut s = state();
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        s.cuts.edit()[si].cuts[ci].camera = Some(Camera {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        });
        assert!(apply(&mut e, &mut s, OPEN));
        assert!(apply(&mut e, &mut s, &format!("{PRESET}across")));
        let keys = keys_of(&s, (si, ci));
        assert_eq!(keys.len(), 2);
        let last = keys[1].frame;
        let a = camera_at(&s, si, ci, 0);
        let b = camera_at(&s, si, ci, last);
        assert_eq!((a.x, a.w, a.h), (0.0, 1920.0, 1080.0));
        assert_eq!(b.x, 1920.0);
        // eased: slow at the ends, fastest in the middle
        let x = |f: u32| camera_at(&s, si, ci, f).x;
        let mid = last / 2;
        assert!(x(1) - x(0) < x(mid + 1) - x(mid));
        // held after the last key
        assert_eq!(camera_at(&s, si, ci, last + 5), b);
        // a key nudged by hand, one undo step
        assert!(apply(&mut e, &mut s, "Camera: pick 1"));
        assert!(apply(&mut e, &mut s, "Camera: nudge -0.05 0"));
        assert!(camera_at(&s, si, ci, last).x < 1920.0);
        // zoom on a key keeps its shape
        assert!(apply(&mut e, &mut s, "Camera: zoom 0.5"));
        let z = keys_of(&s, (si, ci))[1].cam;
        assert!((z.w / z.h - 16.0 / 9.0).abs() < 0.01 && z.w < 1000.0);
        // cleared: the cut's own camera again
        assert!(apply(&mut e, &mut s, "Camera: clear"));
        assert_eq!(camera_at(&s, si, ci, 10).w, 1920.0);
    }

    #[test]
    fn a_zoom_changes_size_evenly_and_a_held_key_jumps() {
        let keys = vec![
            cuts::CameraKey {
                frame: 0,
                cam: Camera {
                    x: 0.0,
                    y: 0.0,
                    w: 1600.0,
                    h: 900.0,
                },
                ease: "linear".into(),
            },
            cuts::CameraKey {
                frame: 10,
                cam: Camera {
                    x: 400.0,
                    y: 225.0,
                    w: 400.0,
                    h: 225.0,
                },
                ease: "hold".into(),
            },
        ];
        // by ratio: half way is the geometric middle (800 wide), not the even one (1000)
        let mid = cuts::keyed_camera(&keys, 5.0).unwrap();
        assert!((mid.w - 800.0).abs() < 1.0, "{mid:?}");
        let mut held = keys.clone();
        held[0].ease = "hold".into();
        assert_eq!(cuts::keyed_camera(&held, 9.0).unwrap(), keys[0].cam);
        assert_eq!(cuts::keyed_camera(&held, 10.0).unwrap(), keys[1].cam);
    }

    /// Done when: on a multiplane, a far background moves less than the drawing as the
    /// camera pans, a near layer more; a truck grows near layers faster; a lens doesn't.
    #[test]
    fn the_multiplane_moves_far_layers_less_and_trucks_grow_near_ones() {
        use crate::shell::engine::motion::{apply_motion, world_motion};
        let mut e = Engine::new(64, 36);
        let mut s = state();
        let (si, ci) = (s.cuts.scene, s.cuts.cut);
        let (w, h) = (3840.0f32, 1080.0f32);
        s.cuts.edit()[si].cuts[ci].camera = Some(Camera {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        });
        assert!(apply(&mut e, &mut s, &format!("{PRESET}pan-right")));
        let last = keys_of(&s, (si, ci))[1].frame;
        let far = 1001;
        let near = 1002;
        set_depth(&mut s, far, 4.0);
        set_depth(&mut s, near, 0.5);
        let cam = camera_at(&s, si, ci, last);
        let moved = cam.x as f32; // the camera went this far right
        // where a point of each layer shows in the camera's frame at the end
        let shown = |layer: u32| {
            let m = world_motion(&s, layer, last as f32);
            apply_motion(&m, (w, h), (1000.0, 500.0)).0 - cam.x as f32
        };
        let drawn = 1000.0 - moved;
        // as drawn: the camera's whole move; far: a quarter of it; near: twice
        assert!((shown(1) - drawn).abs() < 0.5);
        assert!(
            (shown(far) - (1000.0 - moved / 4.0)).abs() < 1.0,
            "{}",
            shown(far)
        );
        assert!(
            (shown(near) - (1000.0 - moved * 2.0)).abs() < 1.0,
            "{}",
            shown(near)
        );
        // a truck in: the near layer grows faster than the far one; a lens: alike
        assert!(apply(&mut e, &mut s, &format!("{PRESET}truck-in")));
        let k_far = world_motion(&s, far, last as f32).scale;
        let k_near = world_motion(&s, near, last as f32).scale;
        assert!(k_near > 1.0 && k_far < 1.0, "{k_near} {k_far}");
        assert!(apply(&mut e, &mut s, "Camera: lens on"));
        assert!((world_motion(&s, near, last as f32).scale - 1.0).abs() < 1e-4);
        // taken off: as drawn (and a layer that isn't there isn't given one)
        set_depth(&mut s, near, 1.0);
        assert!(!s.depths.contains_key(&near));
        assert!(apply(&mut e, &mut s, &format!("{DEPTH}{near} 4")));
        assert!(!s.depths.contains_key(&near));
        let real = e.painter.active_layer();
        assert!(apply(&mut e, &mut s, &format!("{DEPTH}active 4")));
        assert_eq!(s.depths.get(&real), Some(&4.0));
    }
}
