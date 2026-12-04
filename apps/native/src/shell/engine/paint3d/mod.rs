//! 3D painting (Procreate's): a model (OBJ, glTF, GLB, USDZ) whose texture is the canvas. The 3D
//! view (canvas menu → 3D model…) shows it with the drawing on it, turned and lit as
//! asked; the pen on the model paints the canvas where the model shows it, with the
//! brush and tools as usual (so layers, undo and exports are the drawing's). The model is
//! kept in the project (`models/`, as OBJ); Export the model… writes it with its texture
//! (OBJ + MTL + PNG).

pub mod mesh;
pub mod raster;
pub mod usd;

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
    /// the stroke being painted, for the view to show before the painter has it: canvas
    /// points and pressure (NaN pressure: the stroke starts again there, over a seam)
    pub live: Vec<(f32, f32, f32)>,
    /// it erases
    pub live_erase: bool,
    /// counts the strokes painted with the view open (each starts its stamps afresh)
    pub live_stroke: u64,
}

/// The engine's side: the model read, and the canvas made small for the texture.
#[derive(Default)]
pub struct Cache {
    mesh: Option<(String, Arc<Mesh>)>,
    texture: Option<(u64, u32, u32, Vec<u8>)>,
    texture_from: Option<(u64, u32, (u32, u32))>,
    texture_at: Option<Instant>,
    /// the texture with the stroke being painted stamped on, and how many of its points are
    live: Option<(u32, u32, Vec<u8>)>,
    live_done: usize,
    live_stroke: u64,
    live_at: Option<Instant>,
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
        // (the painter has the stroke now: its quick stamps go)
        e.paint3d.live = None;
        e.paint3d.live_done = 0;
        s.paint3d.live.clear();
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

/// How often the view shows the stroke being painted.
const LIVE_EVERY: Duration = Duration::from_millis(33);

/// While a stroke is painted: its points so far stamped on a copy of the texture (round
/// dabs of the brush's size and colour, near enough), and the view drawn with it. The
/// painter's own pixels take over when the stroke ends ([`tick`]).
pub fn tick_live(e: &mut Engine, s: &mut State) {
    let p = &s.paint3d;
    if !p.open || p.source.is_none() || p.live.len() <= e.paint3d.live_done || p.size.0 < 8 {
        return;
    }
    if e.paint3d.live_at.is_some_and(|t| t.elapsed() < LIVE_EVERY) {
        return;
    }
    let (Some((_, m)), Some((_, tw, th, base))) = (&e.paint3d.mesh, &e.paint3d.texture) else {
        return;
    };
    let (tw, th) = (*tw, *th);
    // (a new stroke: stamped afresh on the texture)
    if e.paint3d.live_stroke != s.paint3d.live_stroke {
        e.paint3d.live = None;
        e.paint3d.live_done = 0;
        e.paint3d.live_stroke = s.paint3d.live_stroke;
    }
    let live = e.paint3d.live.get_or_insert_with(|| (tw, th, base.clone()));
    if (live.0, live.1) != (tw, th) {
        *live = (tw, th, base.clone());
        e.paint3d.live_done = 0;
    }
    let (kx, ky) = (
        tw as f32 / s.view.doc_w.max(1) as f32,
        th as f32 / s.view.doc_h.max(1) as f32,
    );
    let radius = (s.brush_px() / 2.0 * kx).max(0.75);
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let from = e.paint3d.live_done.saturating_sub(1);
    for w in s.paint3d.live[from..].windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.2.is_nan() {
            continue;
        }
        let a = if a.2.is_nan() { b } else { a };
        let (ax, ay, bx, by) = (a.0 * kx, a.1 * ky, b.0 * kx, b.1 * ky);
        let r = radius * (0.35 + 0.65 * b.2.clamp(0.0, 1.0));
        let n = ((bx - ax).hypot(by - ay) / (r * 0.4).max(0.5))
            .ceil()
            .max(1.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            stamp(
                live,
                (ax + (bx - ax) * t, ay + (by - ay) * t),
                r,
                colour,
                s.paint3d.live_erase,
            );
        }
    }
    if s.paint3d.live.len() == 1 {
        let a = s.paint3d.live[0];
        stamp(
            live,
            (a.0 * kx, a.1 * ky),
            radius,
            colour,
            s.paint3d.live_erase,
        );
    }
    e.paint3d.live_done = s.paint3d.live.len();
    e.paint3d.live_at = Some(Instant::now());
    let tex = raster::Texture {
        w: tw,
        h: th,
        rgba: &live.2,
    };
    let p = &mut s.paint3d;
    let d = raster::draw(m, &tex, &p.cam, p.size.0, p.size.1);
    let stamp_no = p.shown.as_ref().map_or(1, |sh| sh.stamp + 1);
    p.shown = Some(Shown {
        stamp: stamp_no,
        w: d.w,
        h: d.h,
        rgba: Arc::new(d.rgba),
        uv: Arc::new(d.uv),
        // (never what a finished texture is drawn from: drawn again when the stroke ends)
        from: (u64::MAX, cam_key(&p.cam), p.size),
    });
}

/// A round dab (soft at its edge) of `colour` at `c` (texture px), repeating over the
/// edges as the texture does; erasing takes the paint away.
fn stamp(t: &mut (u32, u32, Vec<u8>), c: (f32, f32), r: f32, colour: [f32; 3], erase: bool) {
    let (w, h) = (t.0 as i64, t.1 as i64);
    let (x0, x1) = (
        (c.0 - r - 1.0).floor() as i64,
        (c.0 + r + 1.0).ceil() as i64,
    );
    let (y0, y1) = (
        (c.1 - r - 1.0).floor() as i64,
        (c.1 + r + 1.0).ceil() as i64,
    );
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (x as f32 + 0.5 - c.0).hypot(y as f32 + 0.5 - c.1);
            let k = (r + 0.5 - d).clamp(0.0, 1.0);
            if k <= 0.0 {
                continue;
            }
            let i = ((y.rem_euclid(h) * w + x.rem_euclid(w)) * 4) as usize;
            let px = &mut t.2[i..i + 4];
            let a = px[3] as f32 / 255.0;
            if erase {
                px[3] = (a * (1.0 - k) * 255.0).round() as u8;
                continue;
            }
            let na = k + a * (1.0 - k);
            for q in 0..3 {
                let v = (colour[q] * k + px[q] as f32 / 255.0 * a * (1.0 - k)) / na.max(1e-6);
                px[q] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            px[3] = (na * 255.0).round() as u8;
        }
    }
}

/// The stroke being painted, for the view: a sample the engine was given.
fn note_live(s: &mut State, phase: super::Phase, p: &super::Sample, restart: bool) {
    let paints = matches!(
        s.tool,
        crate::state::Tool::Brush | crate::state::Tool::Eraser
    );
    if !s.paint3d.open || s.paint3d.source.is_none() || !paints {
        return;
    }
    if phase == super::Phase::Down && !restart {
        s.paint3d.live.clear();
        s.paint3d.live_erase = s.tool == crate::state::Tool::Eraser;
        s.paint3d.live_stroke += 1;
    }
    if restart {
        s.paint3d.live.push((p.x, p.y, f32::NAN));
    }
    s.paint3d.live.push((p.x, p.y, p.pressure));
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
        note_live(s, phase, &p, false);
        return;
    };
    if phase != super::Phase::Move {
        e.pointer(s, phase, p);
        note_live(s, phase, &p, false);
        return;
    }
    match (canvas_point(s, a, at.0, at.1), s.paint3d.last) {
        (None, _) => {}
        (Some(to), Some(from)) if is_seam(s, from, to) => {
            let mut end = p;
            (end.x, end.y) = from;
            e.pointer(s, super::Phase::Up, end);
            e.pointer(s, super::Phase::Down, p);
            note_live(s, super::Phase::Down, &p, true);
            s.paint3d.last = Some(to);
        }
        (Some(to), _) => {
            e.pointer(s, super::Phase::Move, p);
            note_live(s, super::Phase::Move, &p, false);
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
