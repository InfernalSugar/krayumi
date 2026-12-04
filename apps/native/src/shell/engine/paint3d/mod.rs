//! 3D painting (Procreate's): a model (OBJ, glTF, GLB) whose texture is the canvas. The 3D
//! view (canvas menu → 3D model…) shows it with the drawing on it, turned and lit as
//! asked; the pen on the model paints the canvas where the model shows it, with the
//! brush and tools as usual (so layers, undo and exports are the drawing's). The model is
//! kept in the project (`models/`, as OBJ); Export the model… writes it with its texture
//! (OBJ + MTL + PNG).

pub mod mesh;
pub mod raster;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use krayumi_ui::ui::Rect;
use serde_json::{Value, json};

use super::Engine;
use crate::state::State;
use mesh::Mesh;
use raster::Camera;

/// The actions.
pub const OPEN: &str = "3D: open a model…";
pub const EXPORT: &str = "3D: export the model…";
pub const REMOVE: &str = "3D: remove the model";
/// The texture the view draws with is at most this big (the canvas made smaller).
const TEXTURE_MOST: u32 = 1024;
/// The texture is made again at most this often.
const TEXTURE_EVERY: Duration = Duration::from_millis(120);
/// A step through the view farther than this (a share of the canvas) is a seam: the
/// stroke ends there and starts again on the other side.
pub const SEAM: f32 = 0.12;

/// The model kept in the project: its name, its file (`<hash>.obj`) and the OBJ.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub name: String,
    pub file: String,
    pub bytes: Arc<Vec<u8>>,
}

impl Source {
    /// A model kept as OBJ text under its content's name.
    pub fn of_mesh(name: &str, m: &Mesh) -> Source {
        let obj = m.to_obj(None).into_bytes();
        let file = format!("{}.obj", blake3::hash(&obj).to_hex());
        Source {
            name: name.chars().take(200).collect(),
            file,
            bytes: Arc::new(obj),
        }
    }
}

/// The view as last drawn.
#[derive(Debug, Clone)]
pub struct Shown {
    /// changes with every drawing (the atlas's key)
    pub stamp: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
    /// the texture point each pixel shows (NaN: not the model)
    pub uv: Arc<Vec<[f32; 2]>>,
    /// what it was drawn from: the texture's stamp, the camera, the size
    from: (u64, [u32; 4], (u32, u32)),
}

impl Shown {
    /// A view drawn from `mesh` with `rgba` as its texture (for the screen tests).
    #[cfg(test)]
    pub fn drawn(
        mesh: &Mesh,
        tw: u32,
        th: u32,
        rgba: &[u8],
        cam: &Camera,
        size: (u32, u32),
    ) -> Shown {
        let d = raster::draw(
            mesh,
            &raster::Texture { w: tw, h: th, rgba },
            cam,
            size.0,
            size.1,
        );
        Shown {
            stamp: 1,
            w: d.w,
            h: d.h,
            rgba: Arc::new(d.rgba),
            uv: Arc::new(d.uv),
            from: (0, [0; 4], size),
        }
    }
}

/// The 3D view's state (in [`State`]).
#[derive(Debug, Clone, Default)]
pub struct Paint3d {
    /// the view shows
    pub open: bool,
    pub source: Option<Source>,
    pub cam: Camera,
    /// a drag turns the model (else it paints, and turns only off the model)
    pub turn: bool,
    /// the size the view would like (logical px)
    pub size: (u32, u32),
    pub shown: Option<Shown>,
    /// where the view is on the screen this pass (none: not showing)
    pub area: Option<Rect>,
    /// a press on the model paints: where the view was then
    pub pen_on: Option<Rect>,
    /// where on the canvas the last point painted through the view went
    pub last: Option<(f32, f32)>,
    /// a drag turning it: where the pointer was
    pub drag: Option<(f32, f32)>,
}

/// The engine's side: the model read, and the canvas made small for the texture.
#[derive(Default)]
pub struct Cache {
    mesh: Option<(String, Arc<Mesh>)>,
    texture: Option<(u64, u32, u32, Vec<u8>)>,
    texture_from: Option<(u64, u32, (u32, u32))>,
    texture_at: Option<Instant>,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("paint3d::Cache")
    }
}

fn cam_key(c: &Camera) -> [u32; 4] {
    [c.yaw, c.pitch, c.dist, c.light].map(f32::to_bits)
}

/// The view, each pass the engine rests: the model read when it changed, the texture made
/// again when the drawing did, the view drawn again when anything did.
pub fn tick(e: &mut Engine, s: &mut State) {
    let p = &s.paint3d;
    if !p.open || p.size.0 < 8 || p.size.1 < 8 || s.playing {
        return;
    }
    let Some(src) = p.source.clone() else {
        s.paint3d.shown = None;
        return;
    };
    if e.paint3d.mesh.as_ref().is_none_or(|m| m.0 != src.file) {
        match mesh::parse_obj(&String::from_utf8_lossy(&src.bytes)) {
            Ok(m) => e.paint3d.mesh = Some((src.file.clone(), Arc::new(m))),
            Err(err) => {
                s.project.note = format!("Couldn’t read the 3D model: {err}");
                s.paint3d.source = None;
                return;
            }
        }
    }
    let (dw, dh) = (e.painter.width(), e.painter.height());
    let from = (s.tooling.refs.picture_changes, s.frame, (dw, dh));
    if e.paint3d.texture_from != Some(from)
        && e.paint3d
            .texture_at
            .is_none_or(|t| t.elapsed() >= TEXTURE_EVERY)
    {
        crate::shell::engine::frames::catch_up(e, s);
        e.painter.flush();
        let k = dw.max(dh).div_ceil(TEXTURE_MOST).max(1);
        let px = e.painter.render_frame(&[], k, &[]);
        let (tw, th) = e.painter.frame_size(k);
        if px.len() == (tw * th * 4) as usize {
            let stamp = e.paint3d.texture.as_ref().map_or(1, |t| t.0 + 1);
            e.paint3d.texture = Some((stamp, tw, th, px));
        }
        e.paint3d.texture_from = Some(from);
        e.paint3d.texture_at = Some(Instant::now());
    }
    let (Some((_, m)), Some((stamp, tw, th, px))) = (&e.paint3d.mesh, &e.paint3d.texture) else {
        return;
    };
    let p = &mut s.paint3d;
    let want = (*stamp, cam_key(&p.cam), p.size);
    if p.shown.as_ref().is_some_and(|sh| sh.from == want) {
        return;
    }
    let tex = raster::Texture {
        w: *tw,
        h: *th,
        rgba: px,
    };
    let d = raster::draw(m, &tex, &p.cam, p.size.0, p.size.1);
    p.shown = Some(Shown {
        stamp: p.shown.as_ref().map_or(1, |sh| sh.stamp + 1),
        w: d.w,
        h: d.h,
        rgba: Arc::new(d.rgba),
        uv: Arc::new(d.uv),
        from: want,
    });
}

/// The canvas point the view shows at screen point (x, y) (logical), the view being at
/// `area` then; None off the model.
pub fn canvas_point(s: &State, area: Rect, x: f32, y: f32) -> Option<(f32, f32)> {
    let sh = s.paint3d.shown.as_ref()?;
    if !area.contains(x, y) || area.w < 1.0 || area.h < 1.0 {
        return None;
    }
    let px = ((x - area.x) / area.w * sh.w as f32) as u32;
    let py = ((y - area.y) / area.h * sh.h as f32) as u32;
    let uv = *sh
        .uv
        .get((py.min(sh.h - 1) * sh.w + px.min(sh.w - 1)) as usize)?;
    if uv[0].is_nan() {
        return None;
    }
    Some((
        uv[0].rem_euclid(1.0) * s.view.doc_w as f32,
        uv[1].rem_euclid(1.0) * s.view.doc_h as f32,
    ))
}

/// A press at (x, y) paints through the view: the view's place (None: not on the model,
/// turning, or the tool doesn't paint the canvas).
pub fn press_on(s: &State, x: f32, y: f32) -> Option<Rect> {
    let a = s.paint3d.area?;
    (!s.paint3d.turn
        && crate::shell::engine::Engine::takes_canvas_input(s)
        && canvas_point(s, a, x, y).is_some())
    .then_some(a)
}

/// Whether going from `a` to `b` (canvas px) jumps a seam.
pub fn is_seam(s: &State, a: (f32, f32), b: (f32, f32)) -> bool {
    let most = s.view.doc_w.max(s.view.doc_h) as f32 * SEAM;
    (a.0 - b.0).hypot(a.1 - b.1) > most
}

/// A pointer sample to the engine, through the 3D view while a press on its model paints:
/// a move off the model waits; one over a seam (a far jump on the canvas) ends the stroke
/// where it was and starts another across it.
pub fn pointer(
    e: &mut Engine,
    s: &mut State,
    phase: super::Phase,
    p: super::Sample,
    at: (f32, f32),
) {
    let Some(a) = s.paint3d.pen_on else {
        e.pointer(s, phase, p);
        return;
    };
    if phase != super::Phase::Move {
        e.pointer(s, phase, p);
        return;
    }
    match (canvas_point(s, a, at.0, at.1), s.paint3d.last) {
        (None, _) => {}
        (Some(to), Some(from)) if is_seam(s, from, to) => {
            let mut end = p;
            (end.x, end.y) = from;
            e.pointer(s, super::Phase::Up, end);
            e.pointer(s, super::Phase::Down, p);
            s.paint3d.last = Some(to);
        }
        (Some(to), _) => {
            e.pointer(s, super::Phase::Move, p);
            s.paint3d.last = Some(to);
        }
    }
}

/// The 3D view's actions. Whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        REMOVE => {
            s.paint3d.source = None;
            s.paint3d.shown = None;
            e.paint3d = Cache::default();
            s.project.unsaved = true;
        }
        _ => return false,
    }
    true
}

/// A model read from `path` put in the project: its picture (if it brings one) as a new
/// layer the canvas's size. A note says how it went.
pub fn place(e: &mut Engine, s: &mut State, path: &Path) {
    let loaded = match mesh::read_file(path) {
        Ok(l) => l,
        Err(err) => {
            s.project.note = format!("Couldn’t open that model: {err}");
            return;
        }
    };
    let name = path
        .file_stem()
        .map_or_else(|| "Model".into(), |n| n.to_string_lossy().into_owned());
    put(e, s, &name, loaded);
}

/// A model read put in the project (see [`place`]).
pub fn put(e: &mut Engine, s: &mut State, name: &str, loaded: mesh::Loaded) {
    let src = Source::of_mesh(name, &loaded.mesh);
    let uv = loaded.mesh.has_uv();
    e.paint3d = Cache::default();
    e.paint3d.mesh = Some((src.file.clone(), Arc::new(loaded.mesh)));
    s.paint3d.source = Some(src);
    s.paint3d.shown = None;
    s.paint3d.cam = Camera::default();
    s.paint3d.open = true;
    s.project.unsaved = true;
    let mut note = format!("{name}: paint on the model in the 3D view.");
    if let Some((w, h, rgba)) = loaded.texture {
        let (cw, ch) = (e.painter.width(), e.painter.height());
        let img = image::RgbaImage::from_raw(w, h, rgba)
            .map(|i| image::imageops::resize(&i, cw, ch, image::imageops::FilterType::Triangle));
        if let Some(img) = img {
            let id = e
                .painter
                .add_image_layer(&format!("{name} texture"), img.as_raw());
            if id != 0 {
                crate::shell::engine::tools::colour::activate(e, s, id);
                crate::shell::engine::frames::adopt(e, s, id);
                note = format!(
                    "{name}: its texture is a new layer; paint on the model in the 3D view."
                );
            }
        }
    }
    if !uv {
        note = format!("{name} has no texture coordinates, so there's nowhere to paint on it.");
    }
    s.project.note = note;
}

/// Writes the model with its texture: `path` (OBJ), a material file and the canvas as
/// it shows as a PNG beside it.
pub fn export(e: &Engine, s: &State, path: &Path) -> Result<(), String> {
    let src = s.paint3d.source.as_ref().ok_or("no model")?;
    let m = mesh::parse_obj(&String::from_utf8_lossy(&src.bytes))?;
    let stem = path
        .file_stem()
        .map_or_else(|| "model".into(), |n| n.to_string_lossy().into_owned());
    let (mtl, png) = (format!("{stem}.mtl"), format!("{stem} texture.png"));
    let (w, h) = (e.painter.width(), e.painter.height());
    let px = e.painter.render_frame(&[], 1, &[]);
    if px.len() != (w * h * 4) as usize {
        return Err("the picture couldn’t be made".into());
    }
    image::save_buffer(
        path.with_file_name(&png),
        &px,
        w,
        h,
        image::ColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        path.with_file_name(&mtl),
        format!("newmtl painted\nKd 1 1 1\nmap_Kd {png}\n"),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(path, m.to_obj(Some(&mtl))).map_err(|e| e.to_string())
}

/// The view's settings as the file keeps them (`extra.paint3d`).
pub fn to_json(p: &Paint3d) -> Value {
    json!({
        "open": p.open,
        "yaw": p.cam.yaw, "pitch": p.cam.pitch, "dist": p.cam.dist, "light": p.cam.light,
    })
}

/// The view's settings read from the file.
pub fn from_json(v: Option<&Value>) -> (bool, Camera) {
    let d = Camera::default();
    let Some(v) = v else {
        return (false, d);
    };
    let num = |k: &str, or: f32| {
        v[k].as_f64()
            .map(|x| x as f32)
            .filter(|x| x.is_finite())
            .unwrap_or(or)
    };
    (
        v["open"].as_bool().unwrap_or(false),
        Camera {
            yaw: num("yaw", d.yaw),
            pitch: num("pitch", d.pitch).clamp(-1.5, 1.5),
            dist: num("dist", d.dist).clamp(raster::DIST.0, raster::DIST.1),
            light: num("light", d.light),
        },
    )
}
