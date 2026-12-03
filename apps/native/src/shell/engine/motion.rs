//! Keyframed layer properties, as the current app's `motion.ts`: a layer's opacity,
//! position, size and turn on keys at frames (within the cut), eased between them. The
//! painter shows each layer moved as its keys say at the frame on show
//! (`Painter::set_layer_motion`); exports render each frame with its motions.

use brush::style::Motion;
use ppstudio::MotionKey;

use super::Engine;
use crate::state::State;

/// The eases (id, name), as the current app's `EASES`.
pub const EASES: [(&str, &str); 5] = [
    ("linear", "Even"),
    ("in", "Ease in"),
    ("out", "Ease out"),
    ("inout", "Ease in and out"),
    ("hold", "Hold"),
];

fn shape(ease: &str, t: f32) -> f32 {
    match ease {
        "in" => t * t,
        "out" => 1.0 - (1.0 - t) * (1.0 - t),
        "inout" => t * t * (3.0 - 2.0 * t),
        "hold" => 0.0,
        _ => t,
    }
}

fn pick(k: &MotionKey) -> Motion {
    Motion {
        opacity: k.opacity,
        dx: k.x,
        dy: k.y,
        scale: k.scale,
        angle: k.angle,
    }
}

/// A layer's look at `frame` from its keys (sorted by frame), as `motionAt`.
pub fn motion_at(keys: &[MotionKey], frame: u32) -> Motion {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return Motion::NONE;
    };
    if frame <= first.frame {
        return pick(first);
    }
    if frame >= last.frame {
        return pick(last);
    }
    let i = keys.iter().rposition(|k| k.frame <= frame).unwrap_or(0);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let t = shape(
        &a.ease,
        (frame - a.frame) as f32 / (b.frame - a.frame) as f32,
    );
    let mix = |p: f32, q: f32| p + (q - p) * t;
    Motion {
        opacity: mix(a.opacity, b.opacity),
        dx: mix(a.x, b.x),
        dy: mix(a.y, b.y),
        scale: mix(a.scale, b.scale),
        angle: mix(a.angle, b.angle),
    }
}

/// Every keyed layer's look at `frame` (painter ids).
pub fn motions_at(s: &State, frame: u32) -> Vec<(u32, Motion)> {
    s.motion
        .iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(l, keys)| (*l, motion_at(keys, frame)))
        .collect()
}

/// The painter shows each layer moved as its keys say at the frame on show (and layers
/// whose keys went, as they are).
pub fn show(e: &mut Engine, s: &State) {
    let ids: Vec<u32> = e.painter.layers().iter().map(|l| l.id).collect();
    for id in ids {
        let m = s.motion.get(&id).filter(|k| !k.is_empty());
        e.painter
            .set_layer_motion(id, m.map(|keys| motion_at(keys, s.frame)));
    }
}

/// The keys with one set at its frame (replacing a key there), sorted.
pub fn set_key(keys: &mut Vec<MotionKey>, key: MotionKey) {
    keys.retain(|k| k.frame != key.frame);
    keys.push(key);
    keys.sort_by_key(|k| k.frame);
    keys.truncate(ppstudio::MOTION_KEYS_MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(frame: u32, x: f32, ease: &str) -> MotionKey {
        MotionKey {
            frame,
            opacity: 1.0,
            x,
            y: 0.0,
            scale: 1.0,
            angle: 0.0,
            ease: ease.into(),
        }
    }

    #[test]
    fn the_same_as_the_current_app() {
        // (motion.test.ts, case for case)
        let keys = [key(4, 0.0, "linear"), key(14, 100.0, "linear")];
        assert_eq!(motion_at(&keys, 0).dx, 0.0);
        assert_eq!(motion_at(&keys, 9).dx, 50.0);
        assert_eq!(motion_at(&keys, 30).dx, 100.0);
        assert!(motion_at(&[], 5).is_none());
        let at =
            |ease: &str, f: u32| motion_at(&[key(0, 0.0, ease), key(10, 100.0, "linear")], f).dx;
        assert_eq!(at("linear", 5), 50.0);
        assert_eq!(at("in", 5), 25.0);
        assert_eq!(at("out", 5), 75.0);
        assert_eq!(at("inout", 5), 50.0);
        assert_eq!(at("hold", 5), 0.0);
        assert!((at("inout", 2) - 10.4).abs() < 1e-3);
        let mut ks = Vec::new();
        set_key(&mut ks, key(10, 1.0, "linear"));
        set_key(&mut ks, key(2, 2.0, "linear"));
        set_key(&mut ks, key(10, 3.0, "linear"));
        assert_eq!(
            ks.iter().map(|k| (k.frame, k.x)).collect::<Vec<_>>(),
            [(2, 2.0), (10, 3.0)]
        );
    }

    #[test]
    fn the_painter_shows_each_frame_as_its_keys_say_and_exports_follow() {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(320, 200);
        s.frame = 0;
        e.tick(&mut s, std::time::Instant::now());
        let id = e.painter.active_layer();
        s.motion
            .insert(id, vec![key(0, 0.0, "linear"), key(10, 100.0, "linear")]);
        s.frame = 5;
        e.tick(&mut s, std::time::Instant::now());
        let shown = |e: &Engine| {
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == id)
                .and_then(|l| l.props.style.motion)
        };
        assert_eq!(shown(&e).map(|m| m.dx), Some(50.0));
        // the keys gone: as drawn
        s.motion.clear();
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(shown(&e), None);
        // an export's plan: each frame with its motion
        s.motion
            .insert(id, vec![key(0, 0.0, "linear"), key(4, 40.0, "linear")]);
        let plan = crate::shell::engine::export::Plan::new(&s, 0, 4);
        let dx: Vec<f32> = plan
            .frames
            .iter()
            .flat_map(|f| f.motion.iter().filter(|(l, _)| *l == id).map(|(_, m)| m.dx))
            .collect();
        assert_eq!(dx.first(), Some(&0.0));
        assert_eq!(dx.last(), Some(&40.0));
        assert!(dx.len() >= 2, "frames with different motions aren't merged");
    }
}
