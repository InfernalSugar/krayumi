//! 3D props, rooms and backgrounds to draw over (S19-T07), as Clip Studio's 3D materials:
//! props from the starter set ([`props`]) or OBJ / glTF files placed in a scene, each
//! moved, scaled and turned; a camera with a lens and an angle (or matched to the
//! perspective guides); a light; and the scene laid down as a guide layer, shaded, flat or
//! as lines (outlines and creases: [`render`]). The scene is kept with the project
//! (`extra.scene3d`, its files' models in `models/` as `.prop`) and can be changed and laid
//! down again.

pub mod props;
pub mod render;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Engine;
use super::paint3d::mesh::Mesh;
use crate::state::State;

/// The actions (the window's own: `3D scene: <what> <value>`).
pub const OPEN: &str = "3D scene…";
pub const CLOSE: &str = "3D scene: close";
pub const PREFIX: &str = "3D scene: ";
pub const ADD_FILE: &str = "3D scene: add a model…";
pub const LAY_DOWN: &str = "3D scene: lay down";
pub const MATCH: &str = "3D scene: match the perspective guides";
pub const REMOVE: &str = "3D scene: remove";
/// The looks the guide can have.
pub const STYLES: [(&str, &str); 3] = [("shaded", "Shaded"), ("flat", "Flat"), ("lines", "Lines")];
/// The lenses offered (mm).
pub const LENSES: [f32; 8] = [14.0, 18.0, 24.0, 35.0, 50.0, 85.0, 135.0, 200.0];
/// The most props a scene has, and file models it keeps.
pub const PROPS_MAX: usize = 64;
pub const FILES_MAX: usize = 6;
/// The guide layer's opacity.
pub const GUIDE_OPACITY: f32 = 0.6;

/// A prop: what it is (`builtin:<id>` or `file:<name in models/>`), where it stands (metres:
/// x right, y up, z towards the camera's start), its size and its turn about the vertical.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prop {
    pub name: String,
    pub source: String,
    pub at: [f32; 3],
    pub scale: f32,
    /// degrees
    pub turn: f32,
}

impl Default for Prop {
    fn default() -> Self {
        Prop {
            name: String::new(),
            source: String::new(),
            at: [0.0; 3],
            scale: 1.0,
            turn: 0.0,
        }
    }
}

/// The camera: round the point it looks at (`yaw`, degrees, 0: from +z), above it
/// (`pitch`), how far, and its lens (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cam {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub lens: f32,
    pub look_at: [f32; 3],
}

impl Default for Cam {
    fn default() -> Self {
        Cam {
            yaw: 30.0,
            pitch: 15.0,
            distance: 4.0,
            lens: 35.0,
            look_at: [0.0, 0.6, 0.0],
        }
    }
}

/// A scene: its props, camera, light (degrees round and up) and look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Scene {
    pub props: Vec<Prop>,
    pub cam: Cam,
    pub light: [f32; 2],
    pub style: String,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            props: Vec::new(),
            cam: Cam::default(),
            light: [-40.0, 45.0],
            style: "shaded".into(),
        }
    }
}

/// The scene as the project keeps it, and its window.
#[derive(Debug, Clone, Default)]
pub struct SceneState {
    pub scene: Scene,
    /// the file models' bytes (OBJ / glTF / GLB), by their name in `models/`
    pub files: BTreeMap<String, Arc<Vec<u8>>>,
    /// the window's open; the prop picked in it
    pub open: bool,
    pub picked: usize,
    /// the guide layer it last laid down
    pub guide: Option<u32>,
    pub note: String,
    /// the window's picture of it: what it's of (the scene's hash), its size and pixels
    pub preview: Option<(u64, u32, u32, Arc<Vec<u8>>)>,
}

/// The meshes read so far (file models read once).
#[derive(Default)]
pub struct Meshes {
    files: BTreeMap<String, Arc<Mesh>>,
    builtin: BTreeMap<String, Arc<Mesh>>,
}

impl Meshes {
    fn get(&mut self, s: &SceneState, source: &str) -> Option<Arc<Mesh>> {
        if let Some(id) = source.strip_prefix("builtin:") {
            if let Some(m) = self.builtin.get(id) {
                return Some(m.clone());
            }
            let m = Arc::new(props::mesh(id)?);
            self.builtin.insert(id.into(), m.clone());
            return Some(m);
        }
        let file = source.strip_prefix("file:")?;
        if let Some(m) = self.files.get(file) {
            return Some(m.clone());
        }
        let bytes = s.files.get(file)?;
        let m = Arc::new(read_model(bytes)?);
        self.files.insert(file.into(), m.clone());
        Some(m)
    }
}

/// A model file's mesh (OBJ text, or glTF / GLB), sized to metres as it comes.
fn read_model(bytes: &[u8]) -> Option<Mesh> {
    use super::paint3d::mesh::{parse_gltf, parse_obj};
    if bytes.starts_with(b"glTF") || bytes.first() == Some(&b'{') {
        return parse_gltf(bytes, None).ok().map(|l| l.mesh);
    }
    parse_obj(std::str::from_utf8(bytes).ok()?).ok()
}

/// The scene drawn `w` × `h` (the props whose models are there).
pub fn picture(e: &mut Engine, s: &State, w: u32, h: u32) -> Vec<u8> {
    let sc = &s.scene3d;
    let meshes: Vec<Option<Arc<Mesh>>> = sc
        .scene
        .props
        .iter()
        .map(|p| e.scene_meshes.get(sc, &p.source))
        .collect();
    let refs: Vec<Option<&Mesh>> = meshes.iter().map(|m| m.as_deref()).collect();
    render::picture(&sc.scene, &refs, w, h)
}

/// A prop of the starter set added in front of the camera's point (a room or a street
/// stands where it is; a prop goes beside the last one).
fn add_builtin(s: &mut State, id: &str) {
    let Some((_, name)) = props::BUILTIN.iter().find(|(k, _)| *k == id) else {
        return;
    };
    let sc = &mut s.scene3d;
    if sc.scene.props.len() >= PROPS_MAX {
        sc.note = "A scene holds 64 props at most.".into();
        return;
    }
    let big = matches!(id, "room" | "street");
    let at = if big {
        [0.0, 0.0, 0.0]
    } else {
        let n = sc
            .scene
            .props
            .iter()
            .filter(|p| !p.source.ends_with("room") && !p.source.ends_with("street"))
            .count();
        [(n as f32 * 1.4) - 0.7 * (n > 0) as u8 as f32, 0.0, 0.0]
    };
    sc.scene.props.push(Prop {
        name: (*name).into(),
        source: format!("builtin:{id}"),
        at,
        scale: 1.0,
        turn: 0.0,
    });
    sc.picked = sc.scene.props.len() - 1;
    if big {
        // (a room is seen from inside its open side; a street from the pavement)
        sc.scene.cam = if id == "room" {
            Cam {
                yaw: 0.0,
                pitch: 5.0,
                distance: 4.5,
                lens: 24.0,
                look_at: [0.0, 1.4, -0.5],
            }
        } else {
            Cam {
                yaw: 15.0,
                pitch: 3.0,
                distance: 6.0,
                lens: 24.0,
                look_at: [0.0, 1.6, -10.0],
            }
        };
    }
    sc.note.clear();
}

/// A model file added as a prop (its bytes kept with the project).
pub fn add_file(_e: &mut Engine, s: &mut State, path: &std::path::Path) {
    let sc = &mut s.scene3d;
    let Ok(bytes) = std::fs::read(path) else {
        sc.note = "That file couldn't be read.".into();
        return;
    };
    if bytes.len() > ppstudio::MODEL_MAX {
        sc.note = "That model is too big (256 MB at most).".into();
        return;
    }
    // (glTF with its files beside it: read whole as a GLB-like mesh now, kept as OBJ)
    let mesh = match path
        .extension()
        .and_then(|x| x.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("gltf") | Some("glb") => {
            super::paint3d::mesh::parse_gltf(&bytes, path.parent()).map(|l| l.mesh)
        }
        _ => std::str::from_utf8(&bytes)
            .map_err(|e| e.to_string())
            .and_then(super::paint3d::mesh::parse_obj),
    };
    let mesh = match mesh {
        Ok(m) if !m.pos.is_empty() => m,
        Ok(_) => {
            sc.note = "That model has nothing in it to draw.".into();
            return;
        }
        Err(err) => {
            sc.note = format!("That model couldn't be read: {err}");
            return;
        }
    };
    let obj = to_obj(&mesh);
    let file = format!("{:016x}.prop", fnv(obj.as_bytes()));
    if !sc.files.contains_key(&file) && sc.files.len() >= FILES_MAX {
        sc.note = "A scene keeps 6 model files at most.".into();
        return;
    }
    // (sized so its longest side is about a metre and a half, standing on the ground)
    let (lo, hi) = bounds(&mesh);
    let longest = (0..3)
        .map(|k| hi[k] - lo[k])
        .fold(0.0f32, f32::max)
        .max(1e-6);
    let scale = 1.5 / longest;
    sc.files.insert(file.clone(), Arc::new(obj.into_bytes()));
    let name: String = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Model")
        .chars()
        .take(40)
        .collect();
    sc.scene.props.push(Prop {
        name,
        source: format!("file:{file}"),
        at: [0.0, -lo[1] * scale, 0.0],
        scale,
        turn: 0.0,
    });
    sc.picked = sc.scene.props.len() - 1;
    sc.note.clear();
}

fn bounds(m: &Mesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A mesh as OBJ text (positions and normals; it's how the project keeps file props).
fn to_obj(m: &Mesh) -> String {
    let mut s = String::with_capacity(m.pos.len() * 60);
    for p in &m.pos {
        s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for n in &m.nrm {
        s.push_str(&format!("vn {} {} {}\n", n[0], n[1], n[2]));
    }
    for k in 0..m.pos.len() / 3 {
        let (a, b, c) = (3 * k + 1, 3 * k + 2, 3 * k + 3);
        s.push_str(&format!("f {a}//{a} {b}//{b} {c}//{c}\n"));
    }
    s
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &c| {
        (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The camera matched to the perspective guides: two vanishing points on the horizon give
/// the lens (their spread), the tilt (where the horizon is) and the turn; one gives the tilt
/// and turn at the lens it has. False when the guides have no vanishing points.
pub fn match_perspective(cam: &mut Cam, vps: &[[f32; 2]], w: f32, h: f32) -> bool {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let Some(v1) = vps.first() else {
        return false;
    };
    let mut f = cam.lens / 36.0 * w;
    let mut horizon = v1[1];
    if let Some(v2) = vps.get(1) {
        let d = -((v1[0] - cx) * (v2[0] - cx) + (v1[1] - cy) * (v2[1] - cy));
        if d > 1.0 {
            f = d.sqrt();
            cam.lens = (f / w * 36.0).clamp(8.0, 300.0);
            f = cam.lens / 36.0 * w;
        }
        horizon = (v1[1] + v2[1]) / 2.0;
    }
    cam.pitch = ((cy - horizon) / f).atan().to_degrees().clamp(-80.0, 80.0);
    cam.yaw = ((v1[0] - cx) / f).atan().to_degrees();
    true
}

/// The scene laid down as a guide layer (in place of the one it laid down before), faint
/// and locked. Its layer id.
fn lay_down(e: &mut Engine, s: &mut State) -> Option<u32> {
    if s.scene3d.scene.props.is_empty() {
        s.scene3d.note = "Add a prop first.".into();
        return None;
    }
    let (w, h) = (e.painter.width(), e.painter.height());
    // (a very large canvas: drawn at most 2048 a side and scaled up; a guide needn't be
    // sharper)
    const MOST: u32 = 2048;
    let rgba = if w.max(h) <= MOST {
        picture(e, s, w, h)
    } else {
        let k = MOST as f32 / w.max(h) as f32;
        let (sw, sh) = (
            ((w as f32 * k) as u32).max(1),
            ((h as f32 * k) as u32).max(1),
        );
        let small = picture(e, s, sw, sh);
        {
            let img = image::RgbaImage::from_raw(sw, sh, small)?;
            image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle).into_raw()
        }
    };
    let old = s
        .scene3d
        .guide
        .filter(|id| e.painter.layers().iter().any(|l| l.id == *id));
    if let Some(id) = old {
        e.painter.set_active_layer(id);
    }
    let id = e.painter.add_layer("3D scene guide");
    if id == 0 {
        s.scene3d.note = "No more layers can be added.".into();
        return None;
    }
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
        e.painter.delete_layer(id);
        s.scene3d.note = "The guide couldn't be drawn just now: try again.".into();
        super::frames::sync(e, s);
        return None;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.opacity = GUIDE_OPACITY;
        p.locked = true;
        e.painter.set_layer_props(id, p, true);
    }
    if let Some(old) = old {
        e.painter.delete_layer(old);
    }
    s.scene3d.guide = Some(id);
    s.scene3d.note =
        "Laid down as a guide layer (faint and locked). Lay it down again after a change.".into();
    s.project.unsaved = true;
    super::frames::sync(e, s);
    super::frames::adopt(e, s, id);
    Some(id)
}

/// The window's picture made again when the scene's changed (while it's open). Whether it
/// was.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if !s.scene3d.open {
        return false;
    }
    let key = preview_key(&s.scene3d);
    if s.scene3d.preview.as_ref().is_some_and(|p| p.0 == key) {
        return false;
    }
    let (w, h) = crate::shell::scene3d_ui::PREVIEW;
    let px = picture(e, s, w, h);
    s.scene3d.preview = Some((key, w, h, Arc::new(px)));
    true
}

fn preview_key(sc: &SceneState) -> u64 {
    fnv(serde_json::to_string(&sc.scene)
        .unwrap_or_default()
        .as_bytes())
        ^ sc.files.len() as u64
}

/// When the window's picture needs making again (now, while it's open and out of date).
pub fn due(s: &State) -> Option<std::time::Instant> {
    let sc = &s.scene3d;
    (sc.open && sc.preview.as_ref().is_none_or(|p| p.0 != preview_key(sc)))
        .then(std::time::Instant::now)
}

/// What the interface asked for. Whether it was this part's.
pub fn apply(e: &mut Engine, s: &mut State, a: &str) -> bool {
    match a {
        OPEN => {
            s.scene3d.open = true;
            return true;
        }
        CLOSE => {
            s.scene3d.open = false;
            return true;
        }
        LAY_DOWN => {
            lay_down(e, s);
            return true;
        }
        MATCH => {
            let g = &s.tooling.guides.perspective;
            let vps: Vec<[f32; 2]> = g.vps.iter().take(g.points as usize).copied().collect();
            let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
            s.scene3d.note = if match_perspective(&mut s.scene3d.scene.cam, &vps, w, h) {
                "The camera now matches the perspective guides.".into()
            } else {
                "Turn on the perspective guides first (canvas menu › Guides).".into()
            };
            return true;
        }
        REMOVE => {
            let sc = &mut s.scene3d;
            if sc.picked < sc.scene.props.len() {
                sc.scene.props.remove(sc.picked);
                sc.picked = sc.picked.min(sc.scene.props.len().saturating_sub(1));
                // (a file no prop uses any more isn't kept)
                let used: Vec<String> = sc
                    .scene
                    .props
                    .iter()
                    .filter_map(|p| p.source.strip_prefix("file:").map(String::from))
                    .collect();
                sc.files.retain(|k, _| used.contains(k));
            }
            return true;
        }
        _ => {}
    }
    let Some(rest) = a.strip_prefix(PREFIX) else {
        return false;
    };
    let (what, value) = rest.split_once(' ').unwrap_or((rest, ""));
    if what == "add" {
        add_builtin(s, value.trim());
        return true;
    }
    let num = value.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let sc = &mut s.scene3d;
    let picked = sc.picked;
    let prop = sc.scene.props.get_mut(picked);
    match (what, num, prop) {
        ("pick", Some(v), _) => {
            sc.picked = (v as usize).min(sc.scene.props.len().saturating_sub(1))
        }
        ("x", Some(v), Some(p)) => p.at[0] = v.clamp(-500.0, 500.0),
        ("y", Some(v), Some(p)) => p.at[1] = v.clamp(-500.0, 500.0),
        ("z", Some(v), Some(p)) => p.at[2] = v.clamp(-500.0, 500.0),
        ("scale", Some(v), Some(p)) => p.scale = v.clamp(0.01, 100.0),
        ("turn", Some(v), Some(p)) => p.turn = v.rem_euclid(360.0),
        ("yaw", Some(v), _) => sc.scene.cam.yaw = v.rem_euclid(360.0),
        ("pitch", Some(v), _) => sc.scene.cam.pitch = v.clamp(-80.0, 80.0),
        ("distance", Some(v), _) => sc.scene.cam.distance = v.clamp(0.2, 500.0),
        ("lens", Some(v), _) => sc.scene.cam.lens = v.clamp(8.0, 300.0),
        ("height", Some(v), _) => sc.scene.cam.look_at[1] = v.clamp(-50.0, 200.0),
        ("light", Some(v), _) => sc.scene.light[0] = v.rem_euclid(360.0),
        ("light-up", Some(v), _) => sc.scene.light[1] = v.clamp(-10.0, 90.0),
        ("style", _, _) if STYLES.iter().any(|(k, _)| *k == value.trim()) => {
            sc.scene.style = value.trim().into()
        }
        _ => return false,
    }
    true
}

/// The scene as the project keeps it (None: there's none).
pub fn to_json(s: &SceneState) -> Option<Value> {
    (!s.scene.props.is_empty())
        .then(|| serde_json::to_value(&s.scene).ok())
        .flatten()
}

/// The scene from the project: its description and its file models (by name).
pub fn from_json(v: Option<&Value>, files: BTreeMap<String, Arc<Vec<u8>>>) -> SceneState {
    let mut scene: Scene = v
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    scene.props.truncate(PROPS_MAX);
    if !STYLES.iter().any(|(k, _)| *k == scene.style) {
        scene.style = "shaded".into();
    }
    SceneState {
        scene,
        files,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(320, 200);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    #[test]
    fn a_room_and_a_chair_laid_down_as_a_guide_and_kept() {
        let (mut e, mut s) = engine();
        assert!(apply(&mut e, &mut s, LAY_DOWN));
        assert_eq!(s.scene3d.note, "Add a prop first.");
        assert!(apply(&mut e, &mut s, "3D scene: add room"));
        assert!(apply(&mut e, &mut s, "3D scene: add chair"));
        assert!(apply(&mut e, &mut s, "3D scene: turn 30"));
        assert!(apply(&mut e, &mut s, "3D scene: style lines"));
        let layers = e.painter.layers().len();
        assert!(apply(&mut e, &mut s, LAY_DOWN));
        let id = s.scene3d.guide.expect("a guide");
        assert_eq!(e.painter.layers().len(), layers + 1);
        let l = e
            .painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .clone();
        assert!(l.props.locked && (l.props.opacity - GUIDE_OPACITY).abs() < 1e-6);
        let px = e.painter.layer_rgba(id);
        assert!(px.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 2000);
        // laid down again: in place of the first, not beside it
        assert!(apply(&mut e, &mut s, "3D scene: style shaded"));
        assert!(apply(&mut e, &mut s, LAY_DOWN));
        assert_eq!(e.painter.layers().len(), layers + 1);
        // kept with the project and read back
        let v = to_json(&s.scene3d).unwrap();
        let back = from_json(Some(&v), s.scene3d.files.clone());
        assert_eq!(back.scene, s.scene3d.scene);
        assert_eq!(back.scene.props[1].turn, 30.0);
    }

    #[test]
    fn the_camera_matches_two_point_perspective() {
        let mut cam = Cam::default();
        let (w, h) = (1000.0, 600.0);
        // vanishing points either side on a horizon a little above the middle
        assert!(match_perspective(
            &mut cam,
            &[[-300.0, 250.0], [1500.0, 250.0]],
            w,
            h
        ));
        // f² = 800 × 1000: f ≈ 894 px on a 1000 px picture: about a 32 mm lens
        assert!((cam.lens - 32.2).abs() < 0.5, "{}", cam.lens);
        assert!(cam.pitch > 0.0 && cam.pitch < 5.0, "{}", cam.pitch);
        // and the scene drawn through it puts the ground's two directions' vanishing
        // points where the guides have them: a right angle seen from that camera
        let v = render::View::of(&cam, w as u32, h as u32);
        let vp = |dir: [f32; 3]| {
            let c = [
                dir[0] * v.right[0] + dir[1] * v.right[1] + dir[2] * v.right[2],
                dir[0] * v.up[0] + dir[1] * v.up[1] + dir[2] * v.up[2],
                dir[0] * v.fwd[0] + dir[1] * v.fwd[1] + dir[2] * v.fwd[2],
            ];
            (v.cx + v.f * c[0] / c[2], v.cy - v.f * c[1] / c[2])
        };
        let (zx, zy) = vp([0.0, 0.0, -1.0]);
        let (xx, _) = vp([1.0, 0.0, 0.0]);
        assert!((zy - 250.0).abs() < 3.0, "{zy}");
        // (one ground axis goes to each vanishing point)
        let near = |x: f32| (x + 300.0).abs() < 8.0 || (x - 1500.0).abs() < 8.0;
        assert!(near(zx) && near(xx), "{zx} {xx}");
        assert!(!match_perspective(&mut cam, &[], w, h));
    }

    #[test]
    fn a_model_file_becomes_a_prop_kept_as_obj() {
        let (mut e, mut s) = engine();
        let dir = std::env::temp_dir().join(format!("krayumi-scene3d-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Lamp.obj");
        std::fs::write(
            &path,
            "v 0 0 0\nv 10 0 0\nv 0 20 0\nv 0 0 10\nf 1 2 3\nf 1 3 4\nf 1 4 2\nf 2 4 3\n",
        )
        .unwrap();
        add_file(&mut e, &mut s, &path);
        assert_eq!(s.scene3d.scene.props.len(), 1, "{}", s.scene3d.note);
        let p = &s.scene3d.scene.props[0];
        assert_eq!(p.name, "Lamp");
        // (its 20-unit side made 1.5 m)
        assert!((p.scale - 0.075).abs() < 1e-4);
        assert_eq!(s.scene3d.files.len(), 1);
        let px = picture(&mut e, &s, 160, 100);
        assert!(px.as_chunks::<4>().0.iter().any(|q| q[3] > 0));
        // removing the prop lets its file go
        assert!(apply(&mut e, &mut s, REMOVE));
        assert!(s.scene3d.files.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
