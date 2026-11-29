//! The engine into a project file: the layers, the open cut's exposures and drawings, the
//! frame rate, the palette, what the app keeps in `extra`; everything the native app
//! doesn't edit (other scenes and cuts, sounds, fonts, reference pictures, line data, the
//! timelapse, layer styles…) kept as the file had it.
//!
//! Drawings are read from the painter a tile at a time on every core and named by their
//! content: a tile the old file already has isn't compressed again but copied over as
//! stored ([`ppstudio::Project::write_from`]); only changed tiles are encoded.

use std::collections::{BTreeMap, HashMap, HashSet};

use ppstudio::{Cut, Drawing, Exposure, Layer, Manifest, Palette, PaletteColour, Project, TileRef};
use rayon::prelude::*;

use super::super::Engine;
use super::Doc;
use super::load::{colour_hex, mark_name, name_of, new_scene, status_name};
use crate::state::State;

/// How saving went (ms, tiles), for checks.
#[derive(Debug, Clone, Default)]
pub struct SaveTimes {
    /// the window's part (the project made, the changed tiles read), and the rest (written
    /// on another thread)
    pub window_ms: f64,
    pub tiles_ms: f64,
    pub write_ms: f64,
    /// tiles read from the painter, and of those new to the file (compressed)
    pub tiles: usize,
    pub new_tiles: usize,
}

const TILE: usize = 64;

/// Now, as RFC 3339 UTC.
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // (civil from days: Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// A small picture of what the canvas shows (at most 320 px across, straight RGBA8): each
/// pixel the average of a 4 × 4 grid of samples over its area (not every pixel: a 4K canvas
/// has 8 million, and the window waits for this). [`png`] makes the file's PNG of it.
pub fn thumbnail(e: &Engine) -> (u32, u32, Vec<u8>) {
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let k = (w.max(h)).div_ceil(320).max(1);
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let src = e.painter.rgba();
    let mut out = vec![0u8; tw * th * 4];
    const N: usize = 4;
    for ty in 0..th {
        for tx in 0..tw {
            let mut acc = [0u32; 4];
            let mut n = 0;
            for sy in 0..N {
                let y = (ty * k + (sy * k) / N).min(h - 1);
                for sx in 0..N {
                    let x = (tx * k + (sx * k) / N).min(w - 1);
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = (ty * tw + tx) * 4;
            for c in 0..4 {
                out[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    (tw as u32, th as u32, out)
}

/// The thumbnail as PNG (on the writing thread).
pub fn png((w, h, rgba): &(u32, u32, Vec<u8>)) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, *w, *h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

/// A layer as the file keeps it, for a layer the file didn't have.
fn new_layer(id: u32) -> Layer {
    Layer {
        id,
        name: String::new(),
        visible: true,
        opacity: 1.0,
        blend: "normal".into(),
        locked: false,
        alpha_lock: false,
        clip: false,
        imported: false,
        group: 0,
        adjust: None,
        style: None,
        text: None,
        lines: false,
    }
}

/// A layer's mask as the file keeps it (64 × 64 grey tiles, 255 = shown, all-shown tiles
/// left out), as the current app reads it from the engine (`maskThumbnail` at full size);
/// None without a mask. Tiles new to the file go into `p`.
fn mask_refs(
    painter: &brush::Painter,
    id: u32,
    w: u32,
    h: u32,
    p: &mut Project,
    known: &dyn Fn(&str) -> bool,
) -> Option<Vec<TileRef>> {
    if !painter.layers().iter().any(|l| l.id == id && l.has_mask()) {
        return None;
    }
    let (cols, rows) = (
        w.div_ceil(TILE as u32) as i32,
        h.div_ceil(TILE as u32) as i32,
    );
    let mut out = Vec::new();
    for ((x, y), px) in painter.mask_tiles(id) {
        if x < 0 || y < 0 || x >= cols || y >= rows {
            continue;
        }
        let mut tile = vec![255u8; TILE * TILE];
        let (x0, y0) = (x as usize * TILE, y as usize * TILE);
        let wn = (w as usize - x0).min(TILE);
        let hn = (h as usize - y0).min(TILE);
        for row in 0..hn {
            for col in 0..wn {
                let v = brush::layers::mask_value(px[row][col]);
                tile[row * TILE + col] = (v * 255.0).round() as u8;
            }
        }
        if tile.iter().all(|&v| v == 255) {
            continue;
        }
        let hash = ppstudio::tile_hash(&tile);
        if !known(&hash) {
            p.tiles.entry(hash.clone()).or_insert(tile);
        }
        out.push(TileRef {
            x: x as u32,
            y: y as u32,
            hash,
        });
    }
    out.sort_by_key(|r| (r.y, r.x));
    Some(out)
}

/// Editable strokes (the current app's line data, `lines/<drawing>`) that no longer match
/// their drawing's pixels, so the current app mustn't draw from them again: the names of
/// the drawings whose pixels changed here, to be left out of the file. Every other drawing's
/// line data stays as the file had it, byte for byte. A line layer one of whose drawings
/// changed becomes a plain layer (the painter already makes it one when paint lands on it;
/// one whose pixels changed some other way is made plain here): the current app draws a line
/// layer's drawings from their strokes, and this app doesn't record strokes as line data. A
/// plain layer's editable strokes become plain pixels where its drawing changed (the current
/// app bakes strokes other paint lands on).
pub fn stale_lines(
    layers: &mut [Layer],
    on_layer: &HashMap<u32, HashSet<String>>,
    changed: &HashSet<String>,
) -> std::collections::BTreeSet<String> {
    let none = HashSet::new();
    for l in layers {
        let names = on_layer.get(&l.id).unwrap_or(&none);
        if l.lines && names.iter().any(|n| changed.contains(n)) {
            l.lines = false;
        }
    }
    changed.iter().cloned().collect()
}

/// The project as a file's contents (pixels the old file has left out: see
/// [`Project::write_from`]). Updates `doc`'s painter → file layer ids for new layers.
pub fn project(e: &Engine, s: &State, doc: &mut Doc) -> Result<(Project, SaveTimes), String> {
    let mut times = SaveTimes::default();
    let (w, h) = (e.painter.width(), e.painter.height());
    let now = now_rfc3339();
    let app = format!("PencilPilot {}", env!("CARGO_PKG_VERSION"));
    let mut p = Project::new(&app, &now, w, h, s.fps.max(1));
    let base: Manifest = match &doc.base {
        Some(b) => b.clone(),
        None => p.manifest.clone(),
    };
    let mut m = base.clone();
    m.app = app;
    m.modified = now;
    m.canvas = ppstudio::Canvas {
        width: w,
        height: h,
    };
    m.timeline.fps = s.fps.clamp(1, 120);

    // ---- layers: the painter's, bottom first, keeping what the file had for each ----
    let mut next_id = base.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
    for pl in e.painter.layers() {
        doc.layer_ids.entry(pl.id).or_insert_with(|| {
            next_id += 1;
            next_id - 1
        });
    }
    let fid = |pid: u32| doc.layer_ids.get(&pid).copied().unwrap_or(0);
    m.layers = e
        .painter
        .layers()
        .iter()
        // (others' strokes as they draw them, drawing together, aren't the project's)
        .filter(|pl| !e.frames.previews.contains(&pl.id))
        .map(|pl| {
            let id = fid(pl.id);
            let mut l = base
                .layers
                .iter()
                .find(|l| l.id == id)
                .cloned()
                .unwrap_or_else(|| new_layer(id));
            l.name = pl.props.name.clone();
            l.visible = pl.props.visible;
            l.locked = pl.props.locked;
            l.opacity = pl.props.opacity;
            l.blend = pl.props.blend.as_str().into();
            l.alpha_lock = pl.props.alpha_lock;
            l.clip = pl.props.clip;
            l.group = pl.group();
            // what the painter keeps of the current app's own (an adjustment's settings, a
            // style, a text or line layer: painting on those makes them plain layers)
            l.adjust = pl
                .props
                .adjust
                .is_some()
                .then(|| pl.props.adjust_spec.clone());
            if super::spec::layer_style(l.style.as_ref()) != pl.props.style {
                l.style = super::spec::style_json(&pl.props.style);
            }
            l.text = (!pl.props.text.is_empty()).then(|| pl.props.text.clone());
            l.lines = pl.props.lines;
            l
        })
        .collect();
    {
        m.groups = e
            .painter
            .groups()
            .iter()
            .map(|g| ppstudio::Group {
                id: g.id,
                name: g.name.clone(),
                visible: g.visible,
                opacity: g.opacity,
            })
            .collect();
    }
    let here: HashSet<u32> = m.layers.iter().map(|l| l.id).collect();
    m.active_layer = s
        .sheet
        .tracks
        .get(s.active_layer)
        .map_or(0, |t| fid(t.layer));

    // ---- the open cut: each layer's exposures ----
    let mut tracks: BTreeMap<u32, Vec<Exposure>> = BTreeMap::new();
    let mut statics = Vec::new();
    // painter drawing → (its file layer, the painter layer it's on)
    let mut drawings: Vec<(u32, u32)> = Vec::new();
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    for t in &s.sheet.tracks {
        let layer = fid(t.layer);
        if layer == 0 || !here.contains(&layer) {
            continue;
        }
        if t.kind == 'S' {
            statics.push(layer);
        }
        let mut ex: Vec<Exposure> = Vec::new();
        for c in &t.cels {
            let hold = if t.kind == 'S' {
                s.frames.max(1)
            } else {
                c.hold.max(1)
            };
            ex.push(Exposure {
                drawing: (c.drawing != 0).then(|| name_of(c.drawing)),
                length: hold,
            });
            if c.drawing != 0 {
                if !drawings.iter().any(|(d, _)| *d == c.drawing) {
                    drawings.push((c.drawing, t.layer));
                }
                if let Some(k) = mark_name(c.mark) {
                    kinds.entry(name_of(c.drawing)).or_insert_with(|| k.into());
                }
            }
        }
        // (an adjustment layer has no drawings: no track, as the current app writes it)
        let adjust = e
            .painter
            .layers()
            .iter()
            .any(|p| p.id == t.layer && p.props.adjust.is_some());
        if ex.is_empty() && adjust {
            continue;
        }
        tracks.insert(layer, ex);
    }
    let cut_name = s.cut_name.clone();
    let mut scenes = m.timeline.scenes.clone();
    // a still (a file with no scenes, one frame) stays one, as the current app writes them
    let still = !doc.had_scenes && s.frames <= 1 && e.together.view.ids.is_empty();
    if !doc.had_scenes || scenes.is_empty() {
        scenes = vec![new_scene(&doc.scene_name, Cut::default())];
        doc.scene = 0;
        doc.cut = 0;
        doc.had_scenes = !still;
    }
    let cut: &mut Cut = scenes
        .get_mut(doc.scene)
        .and_then(|sc| sc.cuts.get_mut(doc.cut))
        .ok_or("the open cut isn't in the project")?;
    cut.name = cut_name;
    cut.tracks = tracks;
    // the scene's sound as the timeline has it (clips moved, muted)
    if s.sound.from_file
        && let Some(sc) = scenes.get_mut(doc.scene)
    {
        sc.audio = s.sound.file_clips();
    }
    // the other cuts: only layers that are still there
    for c in scenes.iter_mut().flat_map(|sc| sc.cuts.iter_mut()) {
        c.tracks.retain(|l, _| here.contains(l));
    }
    m.timeline.static_layers = base
        .timeline
        .static_layers
        .iter()
        .copied()
        .filter(|l| here.contains(l) && !s.sheet.tracks.iter().any(|t| fid(t.layer) == *l))
        .chain(statics)
        .collect();
    m.timeline
        .layer_stages
        .retain(|l, _| l.parse::<u32>().is_ok_and(|id| here.contains(&id)));
    m.timeline.mouth_charts.retain(|c| here.contains(&c.layer));

    // ---- drawing together: the session's whole timeline (every scene and cut, as everyone
    // has it), its drawings with it (kept as they came) ----
    if let Some(tl) = super::super::together::serve::session_timeline(e, s) {
        let lay = |p: u32| Some(fid(p)).filter(|l| *l != 0 && here.contains(l));
        let add = |d: u32, p: u32, drawings: &mut Vec<(u32, u32)>| {
            if d != 0 && !drawings.iter().any(|(x, _)| *x == d) {
                drawings.push((d, p));
            }
        };
        scenes = tl
            .scenes
            .iter()
            .map(|sc| ppstudio::Scene {
                name: sc.name.clone(),
                cuts: sc
                    .cuts
                    .iter()
                    .map(|c| Cut {
                        name: c.name.clone(),
                        tracks: c
                            .tracks
                            .iter()
                            .filter_map(|(p, ex)| {
                                let l = lay(*p)?;
                                let v = ex
                                    .iter()
                                    .map(|x| {
                                        add(x.drawing, *p, &mut drawings);
                                        Exposure {
                                            drawing: (x.drawing != 0).then(|| name_of(x.drawing)),
                                            length: x.length.max(1),
                                        }
                                    })
                                    .collect();
                                Some((l, v))
                            })
                            .collect(),
                        camera: c.camera.map(|k| ppstudio::Camera {
                            x: k.x,
                            y: k.y,
                            width: k.width,
                            height: k.height,
                        }),
                        action: c.action.clone(),
                        dialogue: c.dialogue.clone(),
                        transition: c.transition.clone(),
                    })
                    .collect(),
                audio: sc
                    .audio
                    .iter()
                    .map(|a| ppstudio::AudioClip {
                        name: a.name.clone(),
                        file: a.file.clone(),
                        start: a.start.round() as i64,
                        gain: a.gain as f32,
                        muted: a.muted,
                    })
                    .collect(),
                markers: sc
                    .markers
                    .iter()
                    .map(|x| ppstudio::Marker {
                        frame: x.frame,
                        label: x.label.clone(),
                    })
                    .collect(),
            })
            .collect();
        (doc.scene, doc.cut) = e.together.win.shown;
        doc.had_scenes = true;
        // sound files the session sent go in the file; a clip whose file this app hasn't
        // (nor the file before) can't be written, and is left out
        for (f, b) in e.together.win.sounds() {
            p.audio.insert(f.clone(), b.to_vec());
        }
        let has = |f: &str| {
            p.audio.contains_key(f)
                || doc
                    .source
                    .as_ref()
                    .is_some_and(|o| o.has(&format!("audio/{f}")))
        };
        for sc in &mut scenes {
            sc.audio.retain(|a| has(&a.file));
        }
        m.timeline.static_layers = tl.statics.iter().filter_map(|p| lay(*p)).collect();
        kinds = tl
            .kinds
            .iter()
            .filter(|(d, _)| drawings.iter().any(|(x, _)| x == *d))
            .map(|(d, k)| (name_of(*d), k.clone()))
            .collect();
        m.timeline.mouth_charts = tl
            .mouths
            .iter()
            .filter_map(|c| {
                Some(ppstudio::MouthChart {
                    layer: lay(c.layer)?,
                    shapes: c
                        .shapes
                        .iter()
                        .filter(|(_, d)| **d != 0)
                        .map(|(k, d)| {
                            add(*d, c.layer, &mut drawings);
                            (k.clone(), name_of(*d))
                        })
                        .collect(),
                })
            })
            .collect();
        m.timeline.layer_stages = tl
            .stages
            .iter()
            .filter_map(|(p, st)| Some((lay(*p)?.to_string(), st.clone())))
            .collect();
        m.timeline.palettes = tl
            .palettes
            .iter()
            .map(|p| ppstudio::Palette {
                name: p.name.clone(),
                colours: p
                    .colours
                    .iter()
                    .map(|c| ppstudio::PaletteColour {
                        name: c.name.clone(),
                        hex: c.hex.clone(),
                    })
                    .collect(),
            })
            .collect();
    }

    // ---- drawings: the open cut's from the painter, the rest as the file had them ----
    let mut keep: HashSet<String> = HashSet::new();
    for (i, c) in scenes.iter().flat_map(|sc| &sc.cuts).enumerate() {
        let open = scenes
            .iter()
            .take(doc.scene)
            .map(|sc| sc.cuts.len())
            .sum::<usize>()
            + doc.cut;
        if i == open {
            continue;
        }
        for t in c.tracks.values() {
            keep.extend(t.iter().filter_map(|x| x.drawing.clone()));
        }
    }
    for c in &m.timeline.mouth_charts {
        keep.extend(c.shapes.values().cloned());
    }
    let ours: HashSet<String> = drawings.iter().map(|(d, _)| name_of(*d)).collect();
    m.drawings = base
        .drawings
        .iter()
        .filter(|(n, _)| keep.contains(*n) && !ours.contains(*n))
        .map(|(n, d)| (n.clone(), d.clone()))
        .collect();
    // each layer's mask, as the painter has it, in every drawing of the layer (as the
    // current app writes it: the mask is the layer's)
    let source_has = |h: &str| doc.source.as_ref().is_some_and(|o| o.has_tile(h));
    let mut masks: HashMap<u32, Option<Vec<TileRef>>> = HashMap::new();
    m.layer_masks.clear();
    for pl in e.painter.layers() {
        let refs = mask_refs(&e.painter, pl.id, w, h, &mut p, &source_has);
        if pl.props.adjust.is_some() {
            // an adjustment layer has no drawings: its mask is kept with it (an empty one, as
            // every adjustment layer starts with, isn't written)
            if let Some(r) = refs.filter(|r| !r.is_empty()) {
                m.layer_masks.insert(fid(pl.id), r);
            }
        } else {
            masks.insert(fid(pl.id), refs);
        }
    }
    // every drawing's tiles, named on every core: a drawing kept as the file has it
    // (unchanged since read) keeps its tiles; one changed here is read from the painter
    // (or from where it was put away: the painter's own pixels, compressed)
    let t0 = std::time::Instant::now();
    let (cols, rows) = (
        w.div_ceil(TILE as u32) as i32,
        h.div_ceil(TILE as u32) as i32,
    );
    use super::super::frames::store::Kept;
    let store = &e.frames.store;
    // tiles past the canvas aren't written (as the current app's writer leaves them out); a
    // shared project's tiles at its edge are written as they are, as that writer writes them
    // (a solo project's are cut at the edge)
    let shared = !e.together.view.ids.is_empty();
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && x < cols && y < rows;
    let mut kept_refs: HashMap<u32, Vec<TileRef>> = HashMap::new();
    // (drawing, tile, where: None the painter, Some(i) the store's i-th tile)
    let mut jobs: Vec<(u32, (i32, i32), Option<usize>)> = Vec::new();
    for (d, _) in &drawings {
        match store.drawings.get(d).map(|k| &**k) {
            Some(Kept::File(refs)) => {
                kept_refs.insert(
                    *d,
                    refs.iter()
                        .filter(|(x, y, _)| on(*x, *y))
                        .map(|(x, y, h)| TileRef {
                            x: *x as u32,
                            y: *y as u32,
                            hash: h.clone(),
                        })
                        .collect(),
                );
            }
            Some(Kept::Raw(tiles)) => jobs.extend(
                tiles
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| on(k.0, k.1))
                    .map(|(i, (k, _))| (*d, *k, Some(i))),
            ),
            // (from others, drawing together: their RGBA tiles, kept as they came, past the
            // canvas's edge too, as the current app keeps them)
            Some(Kept::Wire(tiles)) => jobs.extend(
                tiles
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| on(k.0, k.1))
                    .map(|(i, (k, _))| (*d, *k, Some(i))),
            ),
            None => jobs.extend(
                e.painter
                    .drawing_tile_keys(*d)
                    .into_iter()
                    .filter(|&(x, y)| on(x, y))
                    .map(|k| (*d, k, None)),
            ),
        }
    }
    let source = doc.source.as_ref();
    let painter = &e.painter;
    // where drawings read from the file had each tile: one that didn't change keeps the
    // file's bytes (the painter rounds faint colour a little on the way out)
    let origin: HashMap<(u32, (i32, i32)), &String> = drawings
        .iter()
        .filter_map(|(d, _)| Some((*d, store.origin.get(d)?)))
        .flat_map(|(d, refs)| refs.iter().map(move |(x, y, h)| ((d, (*x, *y)), h)))
        .collect();
    // (drawing, tile, its name, its bytes when the old file hasn't it)
    type Named = (u32, (i32, i32), String, Option<Vec<u8>>);
    let tiles: Vec<Named> = super::super::frames::store::pool().install(|| {
        jobs.par_iter()
            .filter_map(|&(d, (x, y), at)| {
                let mut px = vec![0u8; TILE * TILE * 4];
                // (a tile as it came from someone, drawing together: its bytes exactly)
                let mut as_came = false;
                match at {
                    None => {
                        if let Some(t) = store.exact.get(&d).and_then(|m| m.get(&(x, y)))
                            && let Some(b) = super::super::frames::store::file_rgba(t)
                        {
                            px = b;
                            as_came = true;
                        } else if !painter.drawing_tile_rgba(d, (x, y), &mut px) {
                            return None;
                        }
                    }
                    Some(i) => match store.drawings.get(&d).map(|k| &**k) {
                        Some(Kept::Raw(t)) => {
                            let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(
                                &t.get(i)?.1,
                                brush::DecodedTile::BYTES,
                            )
                            .ok()?;
                            brush::encode_tile(&brush::DecodedTile::from_bytes(&raw)?, &mut px);
                        }
                        Some(Kept::Wire(t)) => {
                            px = super::super::frames::store::file_rgba(&t.get(i)?.1)?;
                            as_came = true;
                        }
                        _ => return None,
                    },
                }
                // (paint past the canvas's edge isn't part of the picture: as the file cuts
                // tiles from a whole canvas)
                let (x0, y0) = (x.max(0) as usize * TILE, y.max(0) as usize * TILE);
                let (wn, hn) = (
                    (w as usize).saturating_sub(x0).min(TILE),
                    (h as usize).saturating_sub(y0).min(TILE),
                );
                if !as_came && !shared && (wn < TILE || hn < TILE) {
                    for row in 0..TILE {
                        let from = if row < hn { wn } else { 0 };
                        px[(row * TILE + from) * 4..(row + 1) * TILE * 4].fill(0);
                    }
                }
                if px.chunks(4).all(|p| p[3] == 0) {
                    return None;
                }
                let mut hash = ppstudio::tile_hash(&px);
                let mut known = source.is_some_and(|o| o.has_tile(&hash));
                // (unchanged since it was read: the file's own bytes for it)
                if !known
                    && let Some(orig) = origin.get(&(d, (x, y)))
                    && source.is_some_and(|o| o.has_tile(orig))
                    && let Some(file) = store.file_rgba(orig)
                    && let Some(t) = brush::decode_tile(&file)
                {
                    let mut back = vec![0u8; TILE * TILE * 4];
                    brush::encode_tile(&t, &mut back);
                    if back == px {
                        hash = (*orig).clone();
                        known = true;
                    }
                }
                Some((d, (x, y), hash, (!known).then_some(px)))
            })
            .collect()
    });
    times.tiles = tiles.len();
    let mut refs: HashMap<u32, Vec<TileRef>> = kept_refs;
    for (d, (x, y), hash, px) in tiles {
        if let Some(px) = px
            && !p.tiles.contains_key(&hash)
        {
            times.new_tiles += 1;
            p.tiles.insert(hash.clone(), px);
        }
        refs.entry(d).or_default().push(TileRef {
            x: x as u32,
            y: y as u32,
            hash,
        });
    }
    for (d, layer) in &drawings {
        let mut tiles = refs.remove(d).unwrap_or_default();
        tiles.sort_by_key(|r| (r.y, r.x));
        let name = name_of(*d);
        let mask = masks.get(&fid(*layer)).cloned().flatten();
        m.drawings.insert(name, Drawing { tiles, mask });
    }
    times.tiles_ms = t0.elapsed().as_secs_f64() * 1e3;
    // each file layer's drawings, in every cut (and its mouth chart)
    let mut on_layer: HashMap<u32, HashSet<String>> = HashMap::new();
    for c in scenes.iter().flat_map(|sc| &sc.cuts) {
        for (l, t) in &c.tracks {
            on_layer
                .entry(*l)
                .or_default()
                .extend(t.iter().filter_map(|x| x.drawing.clone()));
        }
    }
    for c in &m.timeline.mouth_charts {
        on_layer
            .entry(c.layer)
            .or_default()
            .extend(c.shapes.values().cloned());
    }
    // drawings kept as the file had them get their layer's mask as it is now
    for (l, names) in &on_layer {
        let Some(mask) = masks.get(l) else {
            continue;
        };
        for n in names {
            if !ours.contains(n)
                && let Some(d) = m.drawings.get_mut(n)
            {
                d.mask = mask.clone();
            }
        }
    }
    // editable strokes the pixels no longer follow (see [`stale_lines`]): drawings changed
    // since they were read, and new ones with paint
    let mut changed: HashSet<String> = drawings
        .iter()
        .filter_map(|(d, _)| {
            let name = name_of(*d);
            let now = &m.drawings.get(&name)?.tiles;
            let Some(was) = store.origin.get(d) else {
                return (!now.is_empty()).then_some(name);
            };
            let was: HashSet<(u32, u32, &str)> = was
                .iter()
                .filter(|(x, y, _)| on(*x, *y))
                .map(|(x, y, h)| (*x as u32, *y as u32, h.as_str()))
                .collect();
            let now: HashSet<(u32, u32, &str)> =
                now.iter().map(|r| (r.x, r.y, r.hash.as_str())).collect();
            (was != now).then_some(name)
        })
        .collect();
    // ...but a line layer's drawing changed only by line strokes painted here stays a line
    // drawing: its line data is the file's and those strokes after it
    for (d, layer) in &drawings {
        let name = name_of(*d);
        let added = e.lines.done(*d);
        let line_layer = e
            .painter
            .layers()
            .iter()
            .any(|l| l.id == *layer && l.props.lines);
        if !changed.contains(&name) || added.is_empty() || !line_layer {
            continue;
        }
        let from_file = store.origin.contains_key(d);
        let old: Vec<u8> = match doc.source.as_mut() {
            Some(src) if from_file && src.has(&format!("lines/{name}")) => {
                match src.entry(&format!("lines/{name}"), ppstudio::LINES_MAX) {
                    Ok(b) => b,
                    Err(_) => continue,
                }
            }
            _ => Vec::new(),
        };
        let mut strokes = if old.is_empty() {
            Vec::new()
        } else {
            match pencilpilot_together::lines::decode_lines(&old) {
                Ok(v) => v,
                Err(_) => continue,
            }
        };
        if !from_file && !old.is_empty() {
            continue;
        }
        strokes.extend(added.iter().map(|s| (*s).clone()));
        // (drawn again here where it can be: it must make what the drawing shows)
        let refs: Vec<&pencilpilot_together::lines::LineStroke> = strokes.iter().collect();
        let px = if e.painter.has_drawing(*d) {
            e.painter.drawing_rgba(*d)
        } else {
            // (put away: from the store's copy)
            let mut px = vec![0u8; (w * h) as usize * 4];
            let mut t = vec![0u8; TILE * TILE * 4];
            for ((tx, ty), dt) in store.decode(*d).unwrap_or_default() {
                brush::encode_tile(&dt, &mut t);
                for row in 0..TILE {
                    let y = ty as usize * TILE + row;
                    let x0 = tx as usize * TILE;
                    if tx < 0 || ty < 0 || y >= h as usize || x0 >= w as usize {
                        continue;
                    }
                    let n = TILE.min(w as usize - x0);
                    let dst = (y * w as usize + x0) * 4;
                    px[dst..dst + n * 4].copy_from_slice(&t[row * TILE * 4..(row * TILE + n) * 4]);
                }
            }
            px
        };
        match super::super::lines::replays(&refs, &px, w, h) {
            Some(true) => {}
            // (strokes this app can't draw: from the file, trusted; its own always can be)
            None if from_file => {}
            _ => continue,
        }
        changed.remove(&name);
        p.lines
            .insert(name, pencilpilot_together::lines::encode_lines(&strokes));
    }
    p.lines_left_out = stale_lines(&mut m.layers, &on_layer, &changed);
    // the mask tiles kept must be written too: copied from the old file
    m.timeline
        .drawing_kinds
        .retain(|d, _| keep.contains(d) && !ours.contains(d));
    m.timeline.drawing_kinds.extend(kinds);
    m.timeline
        .drawing_kinds
        .retain(|d, _| m.drawings.contains_key(d));
    for c in &mut m.timeline.mouth_charts {
        c.shapes.retain(|_, d| m.drawings.contains_key(d));
    }
    m.timeline.frames = ppstudio::Timeline::flatten(&scenes, &m.timeline.static_layers);
    if m.timeline.frames.is_empty() {
        m.timeline.frames = vec![Default::default()];
    }
    if still {
        // one frame, no scenes; an adjustment layer's mask in a drawing of its own there (as
        // the current app keeps a still's: `L<layer>`)
        m.timeline.frames.truncate(1);
        m.timeline.frames[0].hold = 1;
        for (layer, refs) in std::mem::take(&mut m.layer_masks) {
            let name = format!("L{layer}");
            m.drawings.insert(
                name.clone(),
                Drawing {
                    tiles: Vec::new(),
                    mask: Some(refs),
                },
            );
            m.timeline.frames[0].cels.insert(layer, name);
        }
        m.timeline.static_layers.clear();
        scenes.clear();
    }
    m.timeline.scenes = scenes;

    // ---- the palette: the first of the file's, the native app's one ----
    let pal = Palette {
        name: s.palette_name.chars().take(40).collect(),
        colours: s
            .palette
            .iter()
            .take(64)
            .map(|(n, c)| PaletteColour {
                name: n.chars().take(40).collect(),
                hex: colour_hex(*c),
            })
            .collect(),
    };
    let default = super::default_palette();
    let unchanged_default = (s.palette_name.clone(), s.palette.clone()) == default;
    match m.timeline.palettes.first_mut() {
        Some(first) => *first = pal,
        None if !unchanged_default => m.timeline.palettes.push(pal),
        None => {}
    }

    // ---- what the app keeps for itself (the web app's keys, and the native app's) ----
    let mut extra = match &base.extra {
        serde_json::Value::Object(o) => o.clone(),
        _ => serde_json::Map::new(),
    };
    use serde_json::json;
    extra.insert("scene".into(), json!(doc.scene));
    extra.insert("cut".into(), json!(doc.cut));
    extra.insert("frame".into(), json!(s.frame));
    extra.insert("color".into(), json!(colour_hex(s.colour)));
    extra.insert("size".into(), json!(s.brush_size));
    let status: serde_json::Map<String, serde_json::Value> = s
        .sheet
        .status
        .iter()
        .filter(|(d, _)| ours.contains(&name_of(**d)))
        .map(|(d, st)| (name_of(*d), json!(status_name(*st))))
        .collect();
    extra.insert("colourStatus".into(), serde_json::Value::Object(status));
    match s.sheet.loop_range {
        Some((a, b)) => extra.insert("loop".into(), json!([a, b])),
        None => extra.remove("loop"),
    };
    extra.insert("notes".into(), super::notes_json(&s.notes));
    m.extra = serde_json::Value::Object(extra);

    p.manifest = m;
    // the stroke log, timelapse, sounds… stay in the old file: copied from it
    if doc.source.is_some() {
        p.strokes.clear();
    }
    // (made into a PNG by whoever writes the file)
    p.thumbnail = None;
    Ok((p, times))
}
