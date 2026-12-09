//! The pose mannequin (S14-T17; canvas menu › Pose mannequin…): a 3D figure (a man, a
//! woman, a child, or a hand) posed by dragging its joints, within sensible limits, with
//! body proportions (heads tall, build), a camera (round, up and down, the lens: wide to
//! long, for foreshortening) and a light. Ready-made poses, and your own saved
//! (`poses.json` in the config folder).
//!
//! - **Place as guide:** a faint, locked layer of the figure to draw over. The pose stays
//!   with the layer (`extra.mannequins`): the layer's menu › Pose the mannequin… changes it.
//! - **Use as reference:** the figure, white behind, in the Reference panel.
//! - **Gesture practice:** a random pose from a random angle in the Reference panel every
//!   30 s, 1 or 2 minutes, until stopped.
//!
//! Drawn on the processor ([`render`]); the figure is our own, made from simple shapes
//! ([`rig`]).

pub mod render;
pub mod rig;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use self::render::{Close, GUIDE, View, WOOD};
use self::rig::{Figure, Rig, V3};
use super::Engine;
use crate::state::State;

/// The actions (`Action::Other`).
pub const GUIDE_OP: &str = "Mannequin: guide";
pub const REFERENCE_OP: &str = "Mannequin: reference";
pub const GESTURE_OP: &str = "Mannequin: gesture ";
pub const GESTURE_STOP: &str = "Mannequin: gesture stop";
pub const SAVE_OP: &str = "Mannequin: save ";
pub const FORGET_OP: &str = "Mannequin: forget ";
pub const LOAD_OP: &str = "Mannequin: load ";
/// A joint's angles: `<joint> <bend> <twist> <side>` (the Help's previews).
pub const JOINT_OP: &str = "Mannequin: joint ";
/// Heads tall for the figure on the card (the Anime presets, and the Help's preview).
pub const HEADS_OP: &str = "Mannequin: heads ";

/// How faint a guide layer is.
pub const GUIDE_OPACITY: f32 = 0.4;
/// The gesture practice's times (seconds).
pub const GESTURE_TIMES: [u64; 3] = [30, 60, 120];
/// The reference picture's longest side.
const REF_SIZE: u32 = 900;
/// The most poses kept as yours.
pub const MINE_MAX: usize = 60;

/// A figure posed and seen: everything that makes its picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spec {
    pub figure: Figure,
    pub heads: f32,
    /// in [`rig::BUILDS`]
    pub build: usize,
    /// each joint's bend, twist and side (degrees)
    pub pose: Vec<V3>,
    pub view: View,
}

impl Default for Spec {
    fn default() -> Self {
        Spec::of(Figure::Man)
    }
}

impl Spec {
    /// A figure as it starts: standing, seen from a little to the side.
    pub fn of(figure: Figure) -> Spec {
        Spec {
            figure,
            heads: figure.heads(),
            build: 1,
            pose: rig::ready(figure, 0),
            view: View::default(),
        }
    }

    pub fn rig(&self) -> Rig {
        Rig::of(
            self.figure,
            self.heads,
            rig::BUILDS[self.build.min(rig::BUILDS.len() - 1)].1,
        )
    }

    /// Kept to what its figure can do (a pose from a file or another figure).
    pub fn fixed(mut self) -> Spec {
        self.heads = if self.heads.is_finite() {
            self.heads.clamp(rig::HEADS_MIN, rig::HEADS_MAX)
        } else {
            self.figure.heads()
        };
        // (after the heads: a chibi's neck turns less far)
        let rig = self.rig();
        self.pose.resize(rig.joints.len(), [0.0; 3]);
        self.pose = self
            .pose
            .iter()
            .enumerate()
            .map(|(i, a)| rig.clamp(i, *a))
            .collect();
        let v = &mut self.view;
        let fin = |x: f32, d: f32| if x.is_finite() { x } else { d };
        v.lens = fin(v.lens, 50.0).clamp(10.0, 300.0);
        v.zoom = fin(v.zoom, 1.0).clamp(0.2, 5.0);
        v.pitch = fin(v.pitch, 0.0).clamp(-85.0, 85.0);
        v.yaw = fin(v.yaw, 0.0);
        v.light = fin(v.light, -40.0);
        v.light_up = fin(v.light_up, 40.0).clamp(-89.0, 89.0);
        self
    }

    /// The picture on screen: seen `close`r, rougher while `fast`.
    pub fn draw_close(&self, w: u32, h: u32, close: Close, fast: bool) -> render::Drawn {
        render::draw_close(
            &self.rig(),
            &self.pose,
            &self.view,
            w,
            h,
            &GUIDE,
            close,
            fast,
        )
    }

    /// The picture, `w`×`h`, in the guide's colours or a wooden mannequin's.
    pub fn draw(&self, w: u32, h: u32, wood: bool) -> render::Drawn {
        render::draw(
            &self.rig(),
            &self.pose,
            &self.view,
            w,
            h,
            if wood { &WOOD } else { &GUIDE },
        )
    }
}

/// Camera angles to start from, one click each: (name, round, up, lens).
pub const ANGLES: [(&str, f32, f32, f32); 5] = [
    ("Eye level", 25.0, 5.0, 50.0),
    ("Low", 20.0, -30.0, 28.0),
    ("Worm's eye", 15.0, -60.0, 18.0),
    ("High", 30.0, 35.0, 35.0),
    ("Bird's eye", 10.0, 70.0, 24.0),
];

/// The mannequin card, the poses kept, the guide layers and the gesture practice.
#[derive(Debug, Clone, Default)]
pub struct Mannequin {
    pub open: bool,
    pub spec: Spec,
    /// the joint picked (its angles show)
    pub picked: Option<usize>,
    /// the card's tab: Pose, Figure, Camera
    pub tab: usize,
    /// a drag on the figure under way: the joint pulled (None: turning the view), and where
    /// the pointer was
    pub drag: Option<(Option<usize>, f32, f32)>,
    /// the guide layer being posed again (its painter id), if any
    pub guide: Option<u32>,
    /// guide layers and their poses (painter ids; kept with the project)
    pub guides: Vec<(u32, Spec)>,
    /// your poses (read from the config folder when first wanted)
    pub mine: Option<Vec<(String, Spec)>>,
    /// the name a pose is saved as
    pub save_name: String,
    /// the gesture practice running: every how long, when the next pose comes, how many
    pub gesture: Option<Gesture>,
    /// the card's picture: for which spec, size, close look and whether drawn fast
    pub shown: Option<Shown>,
    /// popped out: the pose room, filling the window
    pub popped: bool,
    /// the closer look on screen (zoom and pan; not the guide's)
    pub close: Close,
    /// a pan of the closer look under way: where the pointer was
    pub panning: Option<(f32, f32)>,
    /// gesture poses shown (for the practice lessons)
    pub gesture_poses: u32,
    /// guides placed (for the practice lessons)
    pub placed: u32,
    /// joints posed in the pose room up close (for the practice lessons)
    pub close_posed: u32,
    /// where the card's picture is on screen (x, y, w, h; set as it's drawn)
    pub area: [f32; 4],
}

/// The picture on screen and what it was drawn for.
#[derive(Debug, Clone)]
pub struct Shown {
    pub spec: Spec,
    pub w: u32,
    pub h: u32,
    pub close: Close,
    pub fast: bool,
    pub drawn: Arc<render::Drawn>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gesture {
    pub every: Duration,
    pub next: Instant,
    pub count: u32,
    /// the random numbers' state
    seed: u64,
}

impl Gesture {
    pub fn left(&self, now: Instant) -> Duration {
        self.next.saturating_duration_since(now)
    }
}

/// A small random number generator (xorshift): the same seed, the same poses.
fn next(seed: &mut u64) -> f32 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// A random pose for `figure`: two ready-made ones mixed, varied a little, seen from a
/// random angle.
pub fn random_spec(figure: Figure, heads: f32, build: usize, seed: &mut u64) -> Spec {
    let names = rig::ready_names(figure);
    let pick = |s: &mut u64| ((next(s) * names.len() as f32) as usize).min(names.len() - 1);
    let (a, b) = (pick(seed), pick(seed));
    let t = next(seed) * 0.6;
    let mut pose = rig::mix(&rig::ready(figure, a), &rig::ready(figure, b), t);
    for p in pose.iter_mut() {
        for v in p.iter_mut() {
            *v += (next(seed) - 0.5) * 24.0;
        }
    }
    let lens = render::LENSES
        [((next(seed) * render::LENSES.len() as f32) as usize).min(render::LENSES.len() - 1)];
    Spec {
        figure,
        heads,
        build,
        pose,
        view: View {
            yaw: next(seed) * 360.0 - 180.0,
            pitch: next(seed) * 70.0 - 30.0,
            lens,
            ..View::default()
        },
    }
    .fixed()
}

/// A picture as PNG bytes (straight RGBA8 over white).
fn png_over_white(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let flat: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|p| {
            let a = p[3] as u32;
            let c = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
            [c(p[0]), c(p[1]), c(p[2]), 255]
        })
        .collect();
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(&flat);
        }
    }
    out
}

/// The reference picture's size: the canvas's shape, its longest side [`REF_SIZE`].
fn ref_size(e: &Engine) -> (u32, u32) {
    let (w, h) = (e.painter.width().max(1), e.painter.height().max(1));
    let k = REF_SIZE as f32 / w.max(h) as f32;
    (
        ((w as f32 * k).round() as u32).max(64),
        ((h as f32 * k).round() as u32).max(64),
    )
}

/// The spec as a reference picture, named `name`, shown in the Reference panel.
fn to_reference(e: &Engine, s: &mut State, spec: &Spec, name: &str) -> bool {
    let (w, h) = ref_size(e);
    let d = spec.draw(w, h, true);
    let bytes = png_over_white(&d.rgba, w, h);
    match s.tooling.refs.add(name, bytes) {
        Ok(()) => {
            s.tooling.refs.showing = true;
            true
        }
        Err(why) => {
            s.project.note = why;
            false
        }
    }
}

/// The spec as a guide layer: a new faint, locked layer above the active one (or in place
/// of the guide being posed again). Its painter id.
fn place_guide(e: &mut Engine, s: &mut State) -> Option<u32> {
    let spec = s.mannequin.spec.clone();
    let (w, h) = (e.painter.width(), e.painter.height());
    let rgba = guide_pixels(&spec, w, h);
    let old = s
        .mannequin
        .guide
        .filter(|id| e.painter.layers().iter().any(|l| l.id == *id));
    if let Some(id) = old {
        e.painter.set_active_layer(id);
    }
    let name = match spec.figure {
        Figure::Hand => "Hand guide",
        _ => "Pose guide",
    };
    let id = e.painter.add_layer(name);
    if id == 0 {
        s.project.note = "No more layers can be added.".into();
        return None;
    }
    // (the whole canvas, whatever's selected: the selection is put back after)
    let sel = e
        .painter
        .has_selection()
        .then(|| e.painter.selection_mask());
    e.painter.deselect();
    let painted = e.painter.paint_image(0, 0, w, h, &rgba, 1.0);
    if let Some(m) = &sel {
        e.painter.restore_selection(m);
    }
    if !painted {
        // (nothing drawn: the new layer goes, the old guide stays)
        e.painter.delete_layer(id);
        if let Some(old) = old {
            e.painter.set_active_layer(old);
        }
        s.project.note = "The guide couldn't be drawn just now: try again.".into();
        super::frames::sync(e, s);
        return None;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = GUIDE_OPACITY;
        p.locked = true;
        e.painter.set_layer_props(id, p, true);
    }
    // (the old guide's pose stays listed: Undo brings that layer back, posable again)
    if let Some(old) = old {
        e.painter.delete_layer(old);
    }
    s.mannequin.guides.push((id, spec));
    s.mannequin.guide = Some(id);
    s.mannequin.placed += 1;
    super::frames::sync(e, s);
    super::frames::adopt(e, s, id);
    Some(id)
}

/// The guide's pixels at canvas size. A very large canvas gets the figure drawn smaller and
/// scaled up (a faint guide needn't be sharper; drawing it full size would take gigabytes).
fn guide_pixels(spec: &Spec, w: u32, h: u32) -> Vec<u8> {
    const MAX_SIDE: u32 = 2048;
    if w.max(h) <= MAX_SIDE {
        return spec.draw(w, h, false).rgba;
    }
    let k = MAX_SIDE as f32 / w.max(h) as f32;
    let (sw, sh) = (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    );
    let small = spec.draw(sw, sh, false).rgba;
    match image::RgbaImage::from_raw(sw, sh, small) {
        Some(img) => {
            image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle).into_raw()
        }
        None => vec![0; (w * h * 4) as usize],
    }
}

/// Where your poses are kept.
fn mine_path() -> std::path::PathBuf {
    crate::paths::config_dir().join("poses.json")
}

/// Your poses, read once.
pub fn mine(m: &mut Mannequin) -> &mut Vec<(String, Spec)> {
    m.mine.get_or_insert_with(|| {
        // (each pose on its own: one this version can't read doesn't lose the others)
        std::fs::read(mine_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            .map(|v| {
                v.into_iter()
                    .filter_map(|p| serde_json::from_value::<(String, Spec)>(p).ok())
                    .map(|(n, s)| (n, s.fixed()))
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Your poses written (to a new file first, then put in place). Whether it worked.
fn write_mine(m: &Mannequin) -> bool {
    let Some(list) = &m.mine else {
        return false;
    };
    let Ok(b) = serde_json::to_vec_pretty(list) else {
        return false;
    };
    let p = mine_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = p.with_extension("json.new");
    std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, &p).is_ok()
}

/// The first "My pose N" not taken.
pub fn free_name(list: &[(String, Spec)]) -> String {
    (1..)
        .map(|n| format!("My pose {n}"))
        .find(|n| !list.iter().any(|(m, _)| m == n))
        .unwrap_or_default()
}

/// The mannequin's actions. Whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        GUIDE_OP => {
            place_guide(e, s);
        }
        REFERENCE_OP => {
            let spec = s.mannequin.spec.clone();
            let n = s.tooling.refs.pics.len() + 1;
            to_reference(e, s, &spec, &format!("Mannequin {n}"));
        }
        GESTURE_STOP => s.mannequin.gesture = None,
        n if n.starts_with(GESTURE_OP) => {
            let secs: u64 = n[GESTURE_OP.len()..]
                .trim()
                .parse()
                .unwrap_or(60)
                .clamp(5, 3600);
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
                | 1;
            s.mannequin.gesture = Some(Gesture {
                every: Duration::from_secs(secs),
                next: Instant::now(),
                count: 0,
                seed,
            });
            // (the first pose comes at once)
            tick(e, s, Instant::now());
        }
        n if n.starts_with(SAVE_OP) => {
            let name = n[SAVE_OP.len()..].trim().to_string();
            if name.is_empty() {
                return true;
            }
            let spec = s.mannequin.spec.clone();
            let list = mine(&mut s.mannequin);
            list.retain(|(n, _)| *n != name);
            list.insert(0, (name.clone(), spec));
            list.truncate(MINE_MAX);
            s.project.note = if write_mine(&s.mannequin) {
                format!("Pose saved as {name}.")
            } else {
                format!("{name} is kept for now, but couldn't be saved to the config folder.")
            };
        }
        n if n.starts_with(HEADS_OP) => {
            if let Ok(h) = n[HEADS_OP.len()..].trim().parse::<f32>()
                && !s.mannequin.spec.figure.is_hand()
            {
                s.mannequin.spec.heads = h;
                s.mannequin.spec = s.mannequin.spec.clone().fixed();
            }
        }
        n if n.starts_with(JOINT_OP) => {
            let v: Vec<f32> = n[JOINT_OP.len()..]
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if let [j, b, t, sd] = v[..]
                && (j as usize) < s.mannequin.spec.pose.len()
                && j >= 0.0
            {
                s.mannequin.spec.pose[j as usize] = [b, t, sd];
                s.mannequin.spec = s.mannequin.spec.clone().fixed();
            }
        }
        n if n.starts_with(LOAD_OP) => {
            if let Ok(i) = n[LOAD_OP.len()..].trim().parse::<usize>()
                && let Some((_, spec)) = mine(&mut s.mannequin).get(i).cloned()
            {
                s.mannequin.spec = spec;
                s.mannequin.picked = None;
            }
        }
        n if n.starts_with(FORGET_OP) => {
            if let Ok(i) = n[FORGET_OP.len()..].trim().parse::<usize>() {
                let list = mine(&mut s.mannequin);
                if i < list.len() {
                    list.remove(i);
                    write_mine(&s.mannequin);
                }
            }
        }
        _ => return false,
    }
    true
}

/// The gesture practice: the next random pose in the Reference panel when it's due (the
/// last one taken away). Whether one came.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    let Some(g) = s.mannequin.gesture.as_mut() else {
        return false;
    };
    if now < g.next {
        return false;
    }
    g.next = now + g.every;
    g.count += 1;
    let n = g.count;
    let mut seed = g.seed;
    let base = &s.mannequin.spec;
    let spec = random_spec(base.figure, base.heads, base.build, &mut seed);
    if let Some(g) = s.mannequin.gesture.as_mut() {
        g.seed = seed;
    }
    // (the last gesture pose goes: they'd fill the panel)
    let refs = &mut s.tooling.refs;
    refs.pics.retain(|p| !p.name.starts_with("Gesture pose "));
    refs.at = refs.at.min(refs.pics.len().saturating_sub(1));
    let ok = to_reference(e, s, &spec, &format!("Gesture pose {n}"));
    if ok {
        s.mannequin.gesture_poses += 1;
    } else {
        // (the Reference panel is full: no use trying again each time)
        s.mannequin.gesture = None;
    }
    ok
}

/// When the gesture practice's next pose is due (for the window loop's wake-up).
pub fn due(s: &State) -> Option<Instant> {
    s.mannequin.gesture.as_ref().map(|g| g.next)
}

/// The guide layers' poses as the file keeps them (`extra.mannequins`, by the file's layer
/// ids).
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    let list: Vec<Value> = s
        .mannequin
        .guides
        .iter()
        .filter_map(|(id, spec)| Some(json!({"layer": fid(*id)?, "spec": spec})))
        .collect();
    (!list.is_empty()).then_some(Value::Array(list))
}

/// The guide layers' poses read from the file (by the painter's ids).
pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> Vec<(u32, Spec)> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|g| {
                    let id = pid(u32::try_from(g.get("layer")?.as_u64()?).ok()?)?;
                    let spec: Spec = serde_json::from_value(g.get("spec")?.clone()).ok()?;
                    Some((id, spec.fixed()))
                })
                .take(64)
                .collect()
        })
        .unwrap_or_default()
}

/// Opens the card on a guide layer's pose (its menu's Pose the mannequin…).
pub fn open_on(s: &mut State, layer: u32) {
    let m = &mut s.mannequin;
    if let Some((_, spec)) = m.guides.iter().find(|(id, _)| *id == layer) {
        m.spec = spec.clone();
        m.guide = Some(layer);
    }
    m.open = true;
    m.picked = None;
}

/// The layer menu's item for a guide layer.
pub const LAYER_ITEM: &str = "Pose the mannequin…";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_go_through_json_and_odd_ones_are_mended() {
        let mut s = Spec::of(Figure::Woman);
        s.pose[rig::body::L_KNEE] = [-60.0, 0.0, 0.0];
        s.view.lens = 24.0;
        let v = serde_json::to_value(&s).unwrap();
        let back: Spec = serde_json::from_value(v).unwrap();
        assert_eq!(back.fixed(), s);
        // a knee bent the wrong way, a short pose, a lens out of range
        let odd: Spec = serde_json::from_value(json!({
            "figure": "child", "heads": 40, "pose": [[0,0,0]], "view": {"lens": 9999}
        }))
        .unwrap();
        let f = odd.fixed();
        assert_eq!(f.heads, 9.0);
        // a chibi keeps its 2.5 heads through a save, and too few comes back as 2
        let mut chibi = Spec::of(Figure::Child);
        chibi.heads = 2.5;
        let v = serde_json::to_value(&chibi).unwrap();
        let back: Spec = serde_json::from_value(v).unwrap();
        assert_eq!(back.fixed().heads, 2.5);
        let tiny: Spec = serde_json::from_value(json!({"figure": "man", "heads": 1})).unwrap();
        assert_eq!(tiny.fixed().heads, 2.0);
        assert_eq!(f.pose.len(), rig::body::COUNT);
        assert_eq!(f.view.lens, 300.0);
    }

    #[test]
    fn random_poses_differ_and_stay_in_limits() {
        let mut seed = 12345;
        let a = random_spec(Figure::Man, 7.5, 1, &mut seed);
        let b = random_spec(Figure::Man, 7.5, 1, &mut seed);
        assert_ne!(a.pose, b.pose);
        let rig = a.rig();
        for (i, p) in a.pose.iter().enumerate() {
            assert_eq!(rig.clamp(i, *p), *p);
        }
        let h = random_spec(Figure::Hand, 7.5, 1, &mut seed);
        assert_eq!(h.pose.len(), rig::hand::COUNT);
    }

    #[test]
    fn guides_go_through_the_file_by_its_ids() {
        let mut s = State::demo();
        s.mannequin.guides = vec![(7, Spec::of(Figure::Hand)), (9, Spec::of(Figure::Child))];
        let v = to_json(&s, |id| (id == 7).then_some(3)).unwrap();
        let back = from_json(Some(&v), |f| (f == 3).then_some(11));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, 11);
        assert_eq!(back[0].1.figure, Figure::Hand);
    }

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.workspace = crate::state::Workspace::Draw;
        (Engine::new(300, 400), s)
    }

    #[test]
    fn a_guide_is_a_faint_locked_layer_of_the_figure_and_can_be_posed_again() {
        let (mut e, mut s) = engine();
        let n = e.painter.layers().len();
        s.mannequin.spec.view.pitch = -40.0;
        s.mannequin.spec.view.lens = 18.0;
        assert!(act(&mut e, &mut s, GUIDE_OP));
        assert_eq!(e.painter.layers().len(), n + 1);
        let id = s.mannequin.guide.unwrap();
        let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
        assert!(l.props.locked);
        assert!((l.props.opacity - GUIDE_OPACITY).abs() < 1e-6);
        let px = e.painter.layer_rgba(id);
        let drawn = px.chunks(4).filter(|p| p[3] > 0).count();
        assert!(drawn > 300 * 400 / 20, "the figure is on it: {drawn} px");
        assert_eq!(s.mannequin.guides.len(), 1);
        // its menu opens the card on its pose; Update puts a new layer in its place
        s.mannequin.spec = Spec::of(Figure::Hand);
        s.mannequin.guide = None;
        open_on(&mut s, id);
        assert_eq!(s.mannequin.spec.view.lens, 18.0);
        assert_eq!(s.mannequin.guide, Some(id));
        s.mannequin.spec.pose = rig::ready(Figure::Man, 3);
        act(&mut e, &mut s, GUIDE_OP);
        assert_eq!(e.painter.layers().len(), n + 1, "in place of the old one");
        assert_ne!(s.mannequin.guide, Some(id));
        // (the old pose stays listed: Undo brings that layer back, posable again)
        assert_eq!(s.mannequin.guides.len(), 2);
        // a selection doesn't clip the guide, and stays as it was
        e.painter.select_all();
        let mut mask = e.painter.selection_mask();
        for v in mask.iter_mut().skip(300 * 200) {
            *v = 0;
        }
        e.painter.restore_selection(&mask);
        act(&mut e, &mut s, GUIDE_OP);
        let id = s.mannequin.guide.unwrap();
        let px = e.painter.layer_rgba(id);
        let low = px[300 * 200 * 4..].chunks(4).filter(|p| p[3] > 0).count();
        assert!(low > 1000, "the figure's lower half is there: {low}");
        assert_eq!(e.painter.selection_mask(), mask);
    }

    #[test]
    fn the_closer_look_keeps_the_pointer_still_and_never_changes_the_pose() {
        let spec = Spec::of(Figure::Woman);
        let (w, h) = (400u32, 300u32);
        let far = spec.draw_close(w, h, Close::default(), false);
        // the left wrist on screen, off the middle
        let at = |d: &render::Drawn| {
            let &(_, x, y) = d
                .joints
                .iter()
                .find(|(j, ..)| *j == rig::body::L_WRIST)
                .unwrap();
            [x - w as f32 / 2.0, y - h as f32 / 2.0]
        };
        let p = at(&far);
        // zoomed 3× towards it: it stays where it was
        let c = Close::default().zoomed(3.0, p);
        let near = spec.draw_close(w, h, c, false);
        let q = at(&near);
        assert!(
            (p[0] - q[0]).abs() < 1.0 && (p[1] - q[1]).abs() < 1.0,
            "{p:?} {q:?}"
        );
        // onto it: in the middle
        let c = Close::default().onto(4.0, p);
        let q = at(&spec.draw_close(w, h, c, false));
        assert!(q[0].abs() < 1.0 && q[1].abs() < 1.0, "{q:?}");
        // never past the limits
        assert_eq!(
            Close::default().zoomed(1000.0, [0.0, 0.0]).zoom,
            render::CLOSE_MAX
        );
        // fast is rougher, the same size
        let fast = spec.draw_close(w, h, c, true);
        assert_eq!(fast.rgba.len(), (w * h * 4) as usize);
    }

    #[test]
    fn a_joint_can_be_set_by_its_action() {
        let (mut e, mut s) = engine();
        assert!(act(&mut e, &mut s, &format!("{JOINT_OP}7 60 0 0")));
        assert_eq!(s.mannequin.spec.pose[rig::body::L_ELBOW][0], 60.0);
        // out of range: kept within the joint's limits; nonsense: nothing changes
        act(&mut e, &mut s, &format!("{JOINT_OP}7 999 0 0"));
        assert!(s.mannequin.spec.pose[rig::body::L_ELBOW][0] < 999.0);
        let before = s.mannequin.spec.clone();
        act(&mut e, &mut s, &format!("{JOINT_OP}99 1 2 3"));
        act(&mut e, &mut s, &format!("{JOINT_OP}x"));
        assert_eq!(s.mannequin.spec, before);
    }

    #[test]
    fn saved_poses_take_a_free_name() {
        let list = vec![
            ("My pose 2".to_string(), Spec::default()),
            ("My pose 3".to_string(), Spec::default()),
        ];
        assert_eq!(free_name(&list), "My pose 1");
        assert_eq!(free_name(&list[..0]), "My pose 1");
        let list = vec![("My pose 1".to_string(), Spec::default())];
        assert_eq!(free_name(&list), "My pose 2");
    }

    #[test]
    fn references_and_gesture_practice_fill_the_reference_panel() {
        let (mut e, mut s) = engine();
        let before = s.tooling.refs.pics.len();
        act(&mut e, &mut s, REFERENCE_OP);
        assert_eq!(s.tooling.refs.pics.len(), before + 1);
        let p = s.tooling.refs.current().unwrap();
        assert!(p.name.starts_with("Mannequin"));
        assert!(s.tooling.refs.showing);
        // gesture practice: a pose at once, the next when it's due, the last one replaced
        act(&mut e, &mut s, &format!("{GESTURE_OP}30"));
        assert_eq!(s.mannequin.gesture_poses, 1);
        let first = s.tooling.refs.current().unwrap().bytes.clone();
        let g = s.mannequin.gesture.as_ref().unwrap();
        assert_eq!(g.every, Duration::from_secs(30));
        assert!(!tick(&mut e, &mut s, Instant::now()), "not due yet");
        let later = Instant::now() + Duration::from_secs(31);
        assert!(tick(&mut e, &mut s, later));
        let gestures = s
            .tooling
            .refs
            .pics
            .iter()
            .filter(|p| p.name.starts_with("Gesture pose "))
            .count();
        assert_eq!(gestures, 1, "the last one goes");
        assert_ne!(s.tooling.refs.current().unwrap().bytes, first);
        assert_eq!(s.tooling.refs.pics.len(), before + 2);
        act(&mut e, &mut s, GESTURE_STOP);
        assert!(s.mannequin.gesture.is_none() && due(&s).is_none());
    }
}
