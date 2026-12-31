//! A project file into the engine: a painter the file's size with the open cut's drawings,
//! the layers, the exposure sheet, the frame rate, the palette and what the app keeps in
//! the file's `extra` (as the web app does: the scene, cut and frame open, the colour…).

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek};
use std::path::Path;

use brush::{Blend, Painter};
use ppstudio::TileRef;
use ppstudio::{Cut, Exposure, Manifest, Opened, Scene};
use rayon::prelude::*;

use super::super::Engine;
use super::super::frames::cuts::{Camera, CutData, Cuts, SceneData};
use super::super::frames::{Cel, Mark, Sheet, Track};
use super::Doc;
use crate::shell::engine::sound::SoundClip;
use crate::state::{ColourStatus, Layer, State};

/// How long each part of opening took (ms), for checks.
#[derive(Debug, Clone, Default)]
pub struct OpenTimes {
    pub read_ms: f64,
    pub tiles_ms: f64,
    pub painter_ms: f64,
    pub setup_ms: f64,
    /// the old document let go of, and the file kept open
    pub rest_ms: f64,
    /// all of it
    pub total_ms: f64,
    pub tiles: usize,
}

/// A drawing's name in the file for a painter drawing id.
/// A file whose layers share an id (beta.3 and beta.4 could write one: a layer's id in the
/// file given out twice, see `save`): every layer after the first with an id gets a new one,
/// and a drawing no frame shows any more goes to it, in order (the drawing the shared id
/// lost). Whether anything was put right.
pub(crate) fn repair_layer_ids(m: &mut Manifest) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut next = m.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
    let mut moved = Vec::new();
    for l in &mut m.layers {
        if !seen.insert(l.id) {
            l.id = next;
            next += 1;
            moved.push(l.id);
        }
    }
    if moved.is_empty() {
        return false;
    }
    // (the drawings some frame shows, in the timeline and in every scene's cuts)
    let mut shown = std::collections::HashSet::new();
    for f in &m.timeline.frames {
        shown.extend(f.cels.values().cloned());
    }
    for sc in &m.timeline.scenes {
        for c in &sc.cuts {
            for ex in c.tracks.values().flatten() {
                shown.extend(ex.drawing.clone());
            }
        }
    }
    let mut lost: Vec<String> = m
        .drawings
        .keys()
        .filter(|d| !shown.contains(*d))
        .cloned()
        .collect();
    lost.sort_by_key(|d| id_of(d).unwrap_or(u32::MAX));
    let mut lost = lost.into_iter();
    for id in moved {
        let Some(d) = lost.next() else {
            break;
        };
        for f in &mut m.timeline.frames {
            f.cels.insert(id, d.clone());
        }
        // (in each cut: as long as its other layers' track, the one drawing all through)
        for sc in &mut m.timeline.scenes {
            for c in &mut sc.cuts {
                let Some(like) = c.tracks.values().next().cloned() else {
                    continue;
                };
                let track = like
                    .into_iter()
                    .map(|mut ex| {
                        ex.drawing = Some(d.clone());
                        ex
                    })
                    .collect();
                c.tracks.insert(id, track);
            }
        }
    }
    true
}

pub fn name_of(d: u32) -> String {
    format!("D{d}")
}

/// A painter drawing id from a file's name ("D12" → 12).
fn id_of(name: &str) -> Option<u32> {
    name.strip_prefix('D')
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|&n| n > 0)
}

/// The scene and cut the file had open (its `extra`, as the web app keeps them), within
/// what's there.
fn open_cut(m: &Manifest) -> (usize, usize) {
    let at = |k: &str| m.extra.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let scenes = &m.timeline.scenes;
    if scenes.is_empty() {
        return (0, 0);
    }
    let sc = at("scene").min(scenes.len() - 1);
    let cut = at("cut").min(scenes[sc].cuts.len().saturating_sub(1));
    (sc, cut)
}

/// A file with no scenes (a still, or written by a simple tool): its frames as one cut.
fn cut_from_frames(m: &Manifest) -> Cut {
    let mut tracks: BTreeMap<u32, Vec<Exposure>> = BTreeMap::new();
    for l in &m.layers {
        let mut t: Vec<Exposure> = Vec::new();
        for f in &m.timeline.frames {
            let d = f.cels.get(&l.id).cloned();
            match t.last_mut() {
                Some(e) if e.drawing == d => e.length += f.hold.max(1),
                _ => t.push(Exposure {
                    drawing: d,
                    length: f.hold.max(1),
                }),
            }
        }
        // (a layer that shows nothing at all: no exposures)
        if t.iter().any(|e| e.drawing.is_some()) {
            tracks.insert(l.id, t);
        }
    }
    Cut {
        name: "Cut 1".into(),
        tracks,
        ..Default::default()
    }
}

pub fn colour_hex(c: [f32; 4]) -> String {
    let [r, g, b, _] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn hex_colour(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(krayumi_ui::theme::hex(v))
}

pub fn status_name(c: ColourStatus) -> &'static str {
    match c {
        ColourStatus::ToDo => "todo",
        ColourStatus::Flatted => "flatted",
        ColourStatus::Done => "done",
    }
}

fn status_of(s: &str) -> Option<ColourStatus> {
    match s {
        "todo" => Some(ColourStatus::ToDo),
        "flatted" => Some(ColourStatus::Flatted),
        "done" => Some(ColourStatus::Done),
        _ => None,
    }
}

pub fn mark_name(m: Mark) -> Option<&'static str> {
    match m {
        Mark::None => None,
        Mark::Key => Some("key"),
        Mark::Breakdown => Some("breakdown"),
        Mark::InBetween => Some("inbetween"),
    }
}

fn mark_of(s: &str) -> Mark {
    match s {
        "key" => Mark::Key,
        "breakdown" => Mark::Breakdown,
        "inbetween" => Mark::InBetween,
        _ => Mark::None,
    }
}

/// Opens `path` into the engine and the state. On an error nothing has changed.
pub fn open(e: &mut Engine, s: &mut State, path: &Path) -> Result<(Doc, OpenTimes), String> {
    let t = std::time::Instant::now();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    open_bytes(e, s, &bytes, Some(file), t)
}

/// As [`open`], the project's bytes in hand (`file`: the file they're from, kept open for
/// saving; `t`: when opening began).
pub fn open_bytes(
    e: &mut Engine,
    s: &mut State,
    bytes: &[u8],
    file: Option<std::fs::File>,
    t: std::time::Instant,
) -> Result<(Doc, OpenTimes), String> {
    let mut times = OpenTimes::default();
    let t_all = t;
    let mut o = Opened::read(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    times.read_ms = t.elapsed().as_secs_f64() * 1e3;
    // (a file an older build wrote with two layers sharing an id: put right first)
    repair_layer_ids(&mut o.manifest);
    let m = o.manifest.clone();
    // (bigger than this graphics card's pictures: it can't be shown here)
    let most = super::super::canvas_size::most();
    if m.canvas.width > most || m.canvas.height > most {
        return Err(format!(
            "it's {} × {} px, and this computer's graphics card shows canvases up to {most} px a side",
            m.canvas.width, m.canvas.height
        ));
    }
    // (a project always has a layer: a file with none isn't one this app made)
    if m.layers.is_empty() {
        return Err("the project has no layers".into());
    }
    let (w, h) = (m.canvas.width, m.canvas.height);

    // ---- every scene and cut, and their drawings' painter ids ----
    let (scene_i, cut_i) = open_cut(&m);
    let scenes: Vec<Scene> = if m.timeline.scenes.is_empty() {
        vec![new_scene("Scene 1", cut_from_frames(&m))]
    } else {
        m.timeline.scenes.clone()
    };
    let scene_name = scenes[scene_i].name.clone();
    let cut = scenes[scene_i].cuts.get(cut_i).cloned().unwrap_or_default();
    // (new ids go past every drawing the file has, in any cut)
    let mut next = m
        .drawings
        .keys()
        .filter_map(|n| id_of(n))
        .max()
        .unwrap_or(0)
        + 1;
    // (file layer, the file's drawing name) → painter drawing id, each drawing on one layer
    // only (one shown on two gets a copy); the open cut's first, then the others in order
    let mut used: HashMap<u32, u32> = HashMap::new();
    let mut ids: HashMap<(u32, String), u32> = HashMap::new();
    let mut loads: Vec<(u32, String)> = Vec::new();
    let order = std::iter::once(&cut).chain(scenes.iter().flat_map(|sc| sc.cuts.iter()));
    for c in order {
        for (&layer, track) in &c.tracks {
            if !m.layers.iter().any(|l| l.id == layer) {
                continue;
            }
            for name in track.iter().filter_map(|x| x.drawing.as_ref()) {
                if ids.contains_key(&(layer, name.clone())) {
                    continue;
                }
                let id = match id_of(name) {
                    Some(id) if !used.contains_key(&id) => id,
                    _ => {
                        next += 1;
                        next - 1
                    }
                };
                used.insert(id, layer);
                ids.insert((layer, name.clone()), id);
                loads.push((id, name.clone()));
            }
        }
    }
    // the drawing library's and the mouth charts' drawings, shown on a frame or not
    let kept = m
        .timeline
        .library
        .iter()
        .flat_map(|set| set.items.iter().map(move |it| (set.layer, &it.drawing)))
        .chain(
            m.timeline
                .mouth_charts
                .iter()
                .flat_map(|c| c.shapes.values().map(move |d| (c.layer, d))),
        )
        .chain(m.timeline.rigs.iter().map(|r| (r.layer, &r.rest)));
    for (layer, name) in kept {
        if ids.contains_key(&(layer, name.clone()))
            || !m.layers.iter().any(|l| l.id == layer)
            || !m.drawings.contains_key(name)
        {
            continue;
        }
        // (a drawing also on another layer's frames: that one's)
        if let Some(id) = id_of(name).filter(|id| used.contains_key(id)) {
            ids.insert((layer, name.clone()), id);
            continue;
        }
        let Some(id) = id_of(name) else { continue };
        used.insert(id, layer);
        ids.insert((layer, name.clone()), id);
        loads.push((id, name.clone()));
    }

    // ---- the drawings, kept compressed as the file has them (the painter gets the ones
    // showing, decoded when shown: a 4K cut's drawings all in it are hundreds of MB) ----
    let t = std::time::Instant::now();
    let (cols, rows) = (w.div_ceil(64), h.div_ceil(64));
    let mut store = super::super::frames::store::Store::default();
    let mut hashes: Vec<&str> = Vec::new();
    for (id, name) in &loads {
        let Some(d) = m.drawings.get(name) else {
            continue;
        };
        let refs: Vec<(i32, i32, String)> = d
            .tiles
            .iter()
            .filter(|r| r.x < cols && r.y < rows)
            .map(|r| (r.x as i32, r.y as i32, r.hash.clone()))
            .collect();
        hashes.extend(d.tiles.iter().map(|r| r.hash.as_str()));
        store.origin.insert(*id, refs.clone());
        store.drawings.insert(
            *id,
            std::sync::Arc::new(super::super::frames::store::Kept::File(refs)),
        );
    }
    hashes.sort_unstable();
    hashes.dedup();
    times.tiles = hashes.len();
    use super::super::frames::store::FileTile;
    type Read<'a> = (&'a str, std::sync::Arc<FileTile>);
    let read: Vec<Read> = hashes
        .par_iter()
        .map_init(
            || o.tiles(),
            |o, h| -> Result<Read, String> {
                let (deflated, bytes) = o.tile_stored(h).map_err(|e| e.to_string())?;
                Ok((
                    *h,
                    std::sync::Arc::new(FileTile {
                        deflated,
                        bytes: bytes.into(),
                    }),
                ))
            },
        )
        .collect::<Result<_, _>>()?;
    store.file = read.into_iter().map(|(h, t)| (h.to_string(), t)).collect();
    times.tiles_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = std::time::Instant::now();
    let mut painter = Painter::new(w, h);
    painter.reserve_drawings(next);
    // (its numbers are the file's colour space's)
    painter.set_space(m.canvas.space);
    times.painter_ms = t.elapsed().as_secs_f64() * 1e3;

    // ---- the state: layers top first, their tracks, the rest ----
    let t = std::time::Instant::now();
    let statics = &m.timeline.static_layers;
    let kinds = &m.timeline.drawing_kinds;
    let mut layers = Vec::new();
    let mut tracks = Vec::new();
    let mut file_ids = Vec::new();
    for l in m.layers.iter().rev() {
        let kind = if statics.contains(&l.id) { 'S' } else { 'C' };
        layers.push(Layer {
            name: l.name.clone(),
            visible: l.visible,
            locked: l.locked,
            kind,
            ..Default::default()
        });
        let mut track = Track::new(0, kind);
        track.opacity = l.opacity.clamp(0.0, 1.0);
        track.cels = cels_of(cut.tracks.get(&l.id), l.id, &ids, kinds);
        tracks.push(track);
        file_ids.push(l.id);
    }
    let extra = &m.extra;
    let mut status = BTreeMap::new();
    if let Some(cs) = extra.get("colourStatus").and_then(|v| v.as_object()) {
        for (n, v) in cs {
            let Some(st) = v.as_str().and_then(status_of) else {
                continue;
            };
            for ((_, nm), id) in &ids {
                if nm == n {
                    status.insert(*id, st);
                }
            }
        }
    }
    // the key drawings' timing charts (S8-T01), by drawing name
    let mut charts = BTreeMap::new();
    if let Some(cs) = extra.get("timingCharts").and_then(|v| v.as_object()) {
        for (n, v) in cs {
            let Some(ticks) = v.as_array().and_then(|a| {
                let t: Option<Vec<f32>> = a
                    .iter()
                    .map(|x| {
                        x.as_f64()
                            .map(|f| f as f32)
                            .filter(|f| f.is_finite() && (-1.0..=2.0).contains(f))
                    })
                    .collect();
                t.filter(|t| t.len() <= ppstudio::CHART_TICKS_MAX)
            }) else {
                continue;
            };
            for ((_, nm), id) in &ids {
                if nm == n {
                    charts.insert(*id, ticks.clone());
                }
            }
        }
    }
    let loop_range = extra
        .get("loop")
        .and_then(|v| v.as_array())
        .and_then(|a| Some((a.first()?.as_u64()? as u32, a.get(1)?.as_u64()? as u32)))
        .filter(|(a, b)| a <= b);
    let cut_len = cut.length(statics);

    // the engine: a new painter, frames and tools set up for it
    let t_rest = std::time::Instant::now();
    super::replace(e, s, painter);
    e.frames.store = store;
    times.rest_ms = t_rest.elapsed().as_secs_f64() * 1e3;
    s.layers = layers;
    s.sheet = Sheet {
        tracks,
        status,
        charts,
        thumbs: BTreeMap::new(),
        loop_range,
        demo: false,
    };
    s.frames = cut_len;
    s.frame = extra.get("frame").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    s.fps = m.timeline.fps.max(1);
    s.print_dpi = m
        .canvas
        .dpi
        .filter(|d| (1..=crate::state::MOST_DPI).contains(d));
    s.active_layer = file_ids
        .iter()
        .position(|&id| id == m.active_layer)
        .unwrap_or(0);
    s.cut_name = cut.name.clone();
    // every palette (the first one shown)
    s.palettes = m
        .timeline
        .palettes
        .iter()
        .take(crate::shell::palettes::MAX_PALETTES)
        .enumerate()
        .map(|(i, p)| {
            // (as the current app reads them: an empty name is the colour's hex, a
            // palette's "Palette n"; names at most 40 characters)
            let name = |n: &str, d: String| {
                let n: String = n.trim().chars().take(40).collect();
                if n.is_empty() { d } else { n }
            };
            let cs = p
                .colours
                .iter()
                .take(crate::shell::palettes::MAX_COLOURS)
                .filter_map(|c| {
                    let hex = c.hex.to_ascii_lowercase();
                    Some((name(&c.name, hex.clone()), hex_colour(&hex)?))
                })
                .collect();
            (name(&p.name, format!("Palette {}", i + 1)), cs)
        })
        .collect();
    if s.palettes.is_empty() {
        s.palettes.push(super::default_palette());
    }
    s.palette_at = 0;
    crate::shell::palettes::show(s);
    if let Some(c) = extra
        .get("color")
        .and_then(|v| v.as_str())
        .and_then(hex_colour)
    {
        s.colour = c;
        s.colour_name = s
            .palette
            .iter()
            .find(|(_, p)| colour_hex(*p) == colour_hex(c))
            .map_or_else(|| colour_hex(c), |(n, _)| n.clone());
    }
    // the brush, its size (a multiple of its own) and opacity, as the current app keeps them
    if let Some(id) = extra.get("brushId").and_then(|v| v.as_str())
        && super::super::brushes::exists(id)
    {
        s.brush_id = id.to_string();
    }
    if let Some(v) = extra.get("size").and_then(|v| v.as_f64())
        && v.is_finite()
    {
        use super::super::brushes::{SIZE_MIN, SIZE_TOP};
        s.brush_scale = (v as f32).clamp(SIZE_MIN, SIZE_TOP);
    }
    if let Some(v) = extra.get("opacity").and_then(|v| v.as_f64())
        && v.is_finite()
    {
        s.panel.opacity =
            ((v as f32).clamp(super::super::brushes::OPACITY_MIN, 1.0) * 100.0).round();
    }
    s.notes = super::notes_from(extra);
    s.notes.truncate(crate::shell::notes_ui::MAX_NOTES);
    crate::shell::notes_ui::give_ids(s);
    s.notes_ui = Default::default();
    if std::env::var_os("KRAYUMI_BRUSH").is_some() {
        super::super::brushes::check_override(s);
    }
    super::super::frames::derive(s);
    // frames sets the painter's layers up from the state (its first tick)
    super::super::frames::tick(e, s, std::time::Instant::now());
    // the painter's ids for the file's layers (top first), and what the sheet doesn't hold:
    // as the current app restores them (its `restoreLayers`)
    let layer_ids = restore_layers(e, s, &m, &o, &file_ids);
    // every scene and cut, by the painter's layer ids
    let painter_of: HashMap<u32, u32> = layer_ids.iter().map(|(p, f)| (*f, *p)).collect();
    // the mouth charts (lip-sync's), by the painter's ids
    s.mouths = m
        .timeline
        .mouth_charts
        .iter()
        .filter_map(|c| {
            let layer = *painter_of.get(&c.layer)?;
            let shapes = c
                .shapes
                .iter()
                .filter_map(|(k, d)| Some((k.clone(), id_of(d)?)))
                .collect();
            Some((layer, shapes))
        })
        .collect();
    // the drawing library's sets, by the painter's ids
    s.library = m
        .timeline
        .library
        .iter()
        .filter_map(|set| {
            Some(crate::shell::engine::library::LibSet {
                name: set.name.clone(),
                layer: *painter_of.get(&set.layer)?,
                items: set
                    .items
                    .iter()
                    .filter_map(|it| Some((it.label.clone(), id_of(&it.drawing)?)))
                    .collect(),
            })
        })
        .collect();
    // the bones' rigs, by the painter's ids
    s.cycles = m.timeline.cycles.clone();
    s.rigs = m
        .timeline
        .rigs
        .iter()
        .filter_map(|r| {
            let layer = *painter_of.get(&r.layer)?;
            Some((
                layer,
                crate::shell::engine::bones::Rig {
                    bones: r
                        .bones
                        .iter()
                        .map(|b| crate::shell::engine::bones::Bone {
                            head: (b.head[0], b.head[1]),
                            tail: (b.tail[0], b.tail[1]),
                            parent: b.parent.map(|p| p as usize),
                        })
                        .collect(),
                    rest: id_of(&r.rest)?,
                    keys: r
                        .keys
                        .iter()
                        .map(|k| crate::shell::engine::bones::PoseKey {
                            frame: k.frame,
                            turns: k.turns.clone(),
                            ease: k.ease.clone(),
                        })
                        .collect(),
                    step: r.step,
                    pins: r
                        .pins
                        .iter()
                        .filter_map(|(l, b)| Some((*painter_of.get(l)?, *b as usize)))
                        .collect(),
                    paint: r
                        .paint
                        .iter()
                        .map(|d| (d[0] as usize, d[1], d[2], d[3]))
                        .collect(),
                    springs: r
                        .bones
                        .iter()
                        .enumerate()
                        .filter_map(|(i, b)| {
                            let [stiff, damp, gravity] = b.spring?;
                            Some((
                                i,
                                crate::shell::engine::bones::Spring {
                                    stiff,
                                    damp,
                                    gravity,
                                },
                            ))
                        })
                        .collect(),
                    sliders: r
                        .sliders
                        .iter()
                        .map(|sl| ppstudio::RigSlider {
                            swaps: sl
                                .swaps
                                .iter()
                                .filter_map(|w| {
                                    id_of(&w.drawing)?;
                                    Some(ppstudio::SliderSwap {
                                        layer: *painter_of.get(&w.layer)?,
                                        ..w.clone()
                                    })
                                })
                                .collect(),
                            ..sl.clone()
                        })
                        .collect(),
                    names: r.bones.iter().map(|b| b.name.clone()).collect(),
                    deformers: r.deformers.clone(),
                    stretch: r.stretch.clone(),
                    plants: r.plants.clone(),
                    wind: r.wind,
                    live: r.live.clone(),
                    root: {
                        let mut v: Vec<crate::shell::engine::bones::RootKey> = r
                            .root
                            .iter()
                            .map(|k| crate::shell::engine::bones::RootKey {
                                frame: k[0] as u32,
                                at: (k[1], k[2]),
                            })
                            .collect();
                        v.sort_by_key(|k| k.frame);
                        v
                    },
                },
            ))
        })
        .collect();
    // each layer's production stage, by the painter's ids
    s.stages = m
        .timeline
        .layer_stages
        .iter()
        .filter_map(|(f, st)| Some((*painter_of.get(&f.parse::<u32>().ok()?)?, st.clone())))
        .filter(|(_, st)| ppstudio::STAGES.contains(&st.as_str()))
        .collect();
    // each shading layer's tone (an older file has none)
    s.tones = m
        .timeline
        .layer_tones
        .iter()
        .filter_map(|(f, hex)| {
            let p = *painter_of.get(&f.parse::<u32>().ok()?)?;
            Some((p, crate::shell::engine::tools::colour::tone_of_hex(hex)?))
        })
        .collect();
    // the multiplane's depths and the layers' roles for finishing (S9-T04, S9-T05)
    s.depths = m
        .timeline
        .layer_depths
        .iter()
        .filter_map(|(f, d)| Some((*painter_of.get(&f.parse::<u32>().ok()?)?, *d)))
        .filter(|(_, d)| d.is_finite())
        .map(|(p, d)| (p, d.clamp(ppstudio::DEPTH_MIN, ppstudio::DEPTH_MAX)))
        .collect();
    s.roles = m
        .timeline
        .layer_roles
        .iter()
        .filter_map(|(f, r)| Some((*painter_of.get(&f.parse::<u32>().ok()?)?, r.clone())))
        .filter(|(_, r)| ppstudio::LAYER_ROLES.contains(&r.as_str()))
        .collect();
    s.camera_ui = None;
    s.finish_ui = None;
    // layer comps, by the painter's ids
    s.comps = crate::shell::engine::comps::from_json(m.extra.get("layerComps"), |f| {
        painter_of.get(&f).copied()
    });
    s.comp_on = None;
    // artboards
    s.artboards = crate::shell::engine::artboards::from_json(m.extra.get("artboards"));
    // the moodboard (open as it was, if it was)
    let open = s.board.open;
    s.board = crate::shell::moodboard_ui::from_json(m.extra.get("moodboard"));
    s.board.open = open;
    // the gamut mask on the colour wheel
    s.gamut = crate::shell::gamut::from_json(m.extra.get("gamutMask"));
    // the colour mixer pad (open as it was)
    let open = s.mixer.open;
    s.mixer = crate::shell::mixer_ui::from_json(m.extra.get("mixer"), open);
    // pose guide layers (by the painter's ids)
    s.mannequin.guides =
        crate::shell::engine::mannequin::from_json(m.extra.get("mannequins"), |f| {
            painter_of.get(&f).copied()
        });
    s.mannequin.places =
        crate::shell::engine::mannequin::places_from_json(m.extra.get("mannequins"), |f| {
            painter_of.get(&f).copied()
        });
    s.mannequin.guide = None;
    s.mannequin.adjusting = None;
    // a manga page's panels (by the painter's ids)
    let groups: std::collections::HashMap<u32, u32> = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.id, l.group()))
        .collect();
    s.page = crate::shell::engine::panels::from_json(
        m.extra.get("mangaPage"),
        |f| painter_of.get(&f).copied(),
        |id| groups.get(&id).copied().unwrap_or(0),
    );
    // roughs being inked over (by the painter's ids)
    s.ink_overs = crate::shell::engine::ink_over::from_json(m.extra.get("inkOver"), |f| {
        painter_of.get(&f).copied()
    });
    // thick-paint layers (by the painter's ids); their paint is dry when opened
    (s.thick, s.thick_light) =
        crate::shell::engine::impasto::from_json(m.extra.get("thickPaint"), |f| {
            painter_of.get(&f).copied()
        });
    s.thick_drawings =
        crate::shell::engine::impasto::drawings_from_json(m.extra.get("thickPaint"), |f| {
            painter_of.get(&f).copied()
        });
    e.wet.clear();
    // pixel-art mode (transforms then keep pixels whole)
    s.pixel = crate::shell::engine::pixel_art::from_json(m.extra.get("pixelArt"));
    // (a numbered palette numbers the palette as opened)
    s.pixel_slots.clear();
    e.painter.set_nearest(s.pixel.on);
    // normal-map layers (by the painter's ids)
    s.normals = crate::shell::engine::normal_map::from_json(m.extra.get("normalMaps"), |f| {
        painter_of.get(&f).copied()
    });
    s.normal_ui = None;
    // game sprite data: tags, slices, tilemaps (by the painter's ids; an Aseprite file's
    // slices as it came in)
    s.sprite = crate::shell::engine::sprite::from_json(
        m.extra.get("sprite"),
        m.extra.get("asepriteSlices"),
        |f| painter_of.get(&f).copied(),
    );
    // the reference pictures' credits (found in the app)
    s.ref_credits = crate::shell::engine::ref_find::credits_from_json(m.extra.get("refCredits"));
    // greyscale project
    s.grey = crate::shell::engine::greyscale::from_json(m.extra.get("greyscale"));
    e.greyscale = s.grey.on;
    // guide sets kept with the project
    s.guide_sets = crate::shell::engine::guide_sets::from_json(m.extra.get("guideSets"));
    // selections kept with the project
    s.selections = crate::shell::engine::saved_sel::from_json(m.extra.get("selections"));
    // animated clips and their places (S23-T17), by the painter's ids
    (s.anim_clips, s.clip_uses) =
        crate::shell::engine::clips::from_json(m.extra.get("animClips"), |f| {
            painter_of.get(&(f as u32)).copied()
        });
    // titles that animate (S23-T18), by the painter's ids
    s.title_anims = crate::shell::engine::titles::from_json(m.extra.get("titles"), |f| {
        painter_of.get(&f).copied()
    });
    s.title_card = None;
    e.titles = Default::default();
    // colour labels (S23-T31): layers' by the painter's ids (groups': as they're made)
    s.labels = crate::shell::engine::labels::map_from_json(m.extra.get("layerLabels"), |f| {
        painter_of.get(&f).copied()
    });
    s.label_names = crate::shell::engine::labels::names_from_json(m.extra.get("labelNames"));
    s.label_show = 0;
    // the reference video (S23-T15): a link to its file
    s.video_ref =
        crate::shell::engine::video_ref::VideoRef::from_json(m.extra.get("videoReference"));
    s.video_pic = None;
    // parent layers and pivots (S23-T08), by the painter's ids
    let layer_of = |k: &str| painter_of.get(&k.parse::<u32>().ok()?).copied();
    s.parents = m
        .extra
        .get("layerParents")
        .and_then(|v| v.as_object())
        .map(|o| {
            o.iter()
                .filter_map(|(c, p)| Some((layer_of(c)?, *painter_of.get(&(p.as_u64()? as u32))?)))
                .filter(|(c, p)| c != p)
                .collect()
        })
        .unwrap_or_default();
    s.pivots = m
        .extra
        .get("layerPivots")
        .and_then(|v| v.as_object())
        .map(|o| {
            o.iter()
                .filter_map(|(l, p)| {
                    let a = p.as_array()?;
                    let (x, y) = (a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32);
                    (x.is_finite() && y.is_finite()).then_some((layer_of(l)?, (x, y)))
                })
                .collect()
        })
        .unwrap_or_default();
    // keyframes, by the painter's ids
    s.motion = m
        .timeline
        .motion
        .iter()
        .filter_map(|(l, keys)| Some((*painter_of.get(&l.parse::<u32>().ok()?)?, keys.clone())))
        .collect();
    // colorize masks, by the painter's ids
    s.colorize = m
        .timeline
        .colorize
        .iter()
        .filter_map(|(h, c)| {
            let h = *painter_of.get(&h.parse::<u32>().ok()?)?;
            Some((
                h,
                crate::state::ColorizeMask {
                    lines: *painter_of.get(&c.lines)?,
                    flats: *painter_of.get(&c.flats)?,
                    gap: c.gap,
                },
            ))
        })
        .collect();
    // the project's own guides (the current app's `extra.guides`), and the layers whose
    // strokes keep to them (`extra.assistLayers`, by the file's ids)
    if let Some(g) = m
        .extra
        .get("guides")
        .and_then(super::super::tools::guides::read_guides)
    {
        s.tooling.guides = g;
        s.tooling.guides_for = (e.painter.width(), e.painter.height());
    }
    s.tooling.assist = m
        .extra
        .get("assistLayers")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| painter_of.get(&(v.as_u64()? as u32)).copied())
                .collect()
        })
        .unwrap_or_default();
    let model: Vec<SceneData> = scenes
        .iter()
        .enumerate()
        .map(|(si, sc)| SceneData {
            id: si as u32 + 1,
            name: sc.name.clone(),
            cuts: sc
                .cuts
                .iter()
                .enumerate()
                .map(|(ci, c)| CutData {
                    id: ci as u32 + 1,
                    name: c.name.clone(),
                    tracks: c
                        .tracks
                        .iter()
                        .filter_map(|(fl, ex)| {
                            let p = *painter_of.get(fl)?;
                            Some((p, cels_of(Some(ex), *fl, &ids, kinds)))
                        })
                        // (an adjustment layer has no drawings)
                        .filter(|(p, _)| {
                            !e.painter
                                .layers()
                                .iter()
                                .any(|l| l.id == *p && l.props.adjust.is_some())
                        })
                        .collect(),
                    camera: c
                        .camera
                        .filter(|k| {
                            [k.x, k.y, k.width, k.height].iter().all(|v| v.is_finite())
                                && k.width > 0.0
                                && k.height > 0.0
                        })
                        .map(|k| Camera {
                            x: k.x,
                            y: k.y,
                            w: k.width,
                            h: k.height,
                        }),
                    transition: c
                        .transition_kind()
                        .filter(|t| crate::shell::engine::frames::cuts::known_transition(t))
                        .map(str::to_string),
                    transition_len: c.transition_kind().and(c.transition_frames),
                    // (an unknown move: still)
                    camera_move: c
                        .camera_move
                        .clone()
                        .filter(|m| ppstudio::CAMERA_MOVES.contains(&m.as_str())),
                    action: c.action.clone(),
                    dialogue: c.dialogue.clone(),
                    shake: crate::shell::engine::frames::cuts::shake_keys(
                        c.camera_shake.iter().map(|k| (k.frame, k.x, k.y, k.zoom)),
                    ),
                    camera_keys: crate::shell::engine::frames::cuts::camera_keys(
                        c.camera_keys.iter().map(|k| {
                            crate::shell::engine::frames::cuts::CameraKey {
                                frame: k.frame,
                                cam: Camera {
                                    x: k.x,
                                    y: k.y,
                                    w: k.width,
                                    h: k.height,
                                },
                                ease: k.ease.clone(),
                            }
                        }),
                    ),
                    lens: c.camera_lens,
                    finish: c
                        .finish
                        .clone()
                        .map(ppstudio::Finish::fixed)
                        .filter(|f| !f.is_off()),
                    // (an unknown status: storyboard)
                    status: c
                        .status
                        .clone()
                        .filter(|t| ppstudio::SHOT_STATUSES.contains(&t.as_str())),
                    shot_note: c.shot_note.clone(),
                    assignee: c.assignee.clone(),
                    // (a date that isn't one: none)
                    due: crate::shell::engine::shots::day(&c.due)
                        .map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string()),
                    shot_log: c
                        .shot_log
                        .iter()
                        .filter(|l| ppstudio::SHOT_STATUSES.contains(&l.status.as_str()))
                        .cloned()
                        .collect(),
                })
                .collect(),
            audio: sc
                .audio
                .iter()
                .map(|c| SoundClip {
                    name: c.name.clone(),
                    file: c.file.clone(),
                    start: c.start,
                    gain: c.gain,
                    muted: c.muted,
                    frames: 0,
                    peaks: Default::default(),
                    failed: None,
                    mix: crate::shell::engine::sound::ClipMix::from_file(c),
                })
                .collect(),
            markers: sc.markers.clone(),
        })
        .collect();
    s.cuts = Cuts {
        scenes: std::sync::Arc::new(model),
        scene: scene_i,
        cut: cut_i,
        rev: 0,
        show_camera: true,
        safe_areas: false,
        fx: None,
        fast: None,
    };
    // (the open cut's slot as the sheet has it)
    s.cuts.park(&s.sheet);
    // (a play the first tick began, for checks, starts again with every cut known)
    e.frames.restart_play();
    super::super::frames::cuts::refresh(s);
    // plain layers' editable strokes: the pixels under them back in the painter, so a brush
    // stroke there is one more editable stroke and other paint makes them plain pixels, as
    // in the current app
    let mut o = o;
    for ((fid, name), id) in &ids {
        let plain = m
            .layers
            .iter()
            .any(|l| l.id == *fid && !l.lines && l.adjust.is_none());
        let entry = format!("lines/{name}");
        if !plain || !o.has(&entry) {
            continue;
        }
        let Ok(bytes) = o.entry(&entry, ppstudio::LINES_MAX) else {
            continue;
        };
        if let Some((_, Some(base))) = super::super::lines::split(&bytes)
            && e.painter.put_base_packed(*id, base)
        {
            e.lines.plain.insert(*id);
        }
    }
    // the timelapse's pictures are the file's; the stroke log too (nothing painted here yet)
    e.timelapse.opened(m.timelapse.clone());
    e.strokelog.done.clear();
    // the fonts the project keeps (its texts drawn with them)
    for f in &m.fonts {
        if e.tools.fonts.iter().any(|x| x.1 == f.file) {
            continue;
        }
        let Ok(bytes) = o.entry(&format!("fonts/{}", f.file), 32 << 20) else {
            continue;
        };
        let ts = e
            .tools
            .typesetter
            .get_or_insert_with(super::super::tools::text::Typesetter::new);
        if ts.add_font(&f.family, bytes.clone()) {
            e.tools
                .fonts
                .push((f.family.clone(), f.file.clone(), bytes));
        }
    }
    // the reference pictures the project keeps (to draw from: never part of the drawing)
    s.tooling.refs = Default::default();
    for r in &m.references {
        let Ok(bytes) = o.entry(&format!("references/{}", r.file), ppstudio::REFERENCE_MAX) else {
            continue;
        };
        if let Some(p) = crate::shell::refs::read(&r.name, Some(&r.file), bytes) {
            s.tooling.refs.pics.push(p);
        }
    }
    // the 3D model painted on, and how it's seen
    s.paint3d = Default::default();
    // (the pose guides' 3D figures: kept among your figures, so the guides pose them)
    for r in m.models.iter().filter(|r| r.file.ends_with(".vrm")) {
        let id = r.file.trim_end_matches(".vrm");
        if crate::shell::engine::mannequin::model::bytes_of(id).is_none()
            && let Ok(bytes) = o.entry(&format!("models/{}", r.file), ppstudio::MODEL_MAX)
        {
            let _ = crate::shell::engine::mannequin::model::add_figure(&bytes);
        }
    }
    s.mannequin.figures = None;
    // the 3D scene and its file models (S19-T07)
    let mut prop_files = std::collections::BTreeMap::new();
    for r in m.models.iter().filter(|r| r.file.ends_with(".prop")) {
        if let Ok(bytes) = o.entry(&format!("models/{}", r.file), ppstudio::MODEL_MAX) {
            prop_files.insert(r.file.clone(), std::sync::Arc::new(bytes));
        }
    }
    s.scene3d = crate::shell::engine::scene3d::from_json(m.extra.get("scene3d"), prop_files);
    if let Some(r) = m
        .models
        .iter()
        .find(|r| !r.file.ends_with(".vrm") && !r.file.ends_with(".prop"))
        && let Ok(bytes) = o.entry(&format!("models/{}", r.file), ppstudio::MODEL_MAX)
    {
        let (open, cam) = crate::shell::engine::paint3d::from_json(m.extra.get("paint3d"));
        s.paint3d.source = Some(crate::shell::engine::paint3d::Source {
            name: r.name.clone(),
            file: r.file.clone(),
            bytes: std::sync::Arc::new(bytes),
        });
        s.paint3d.open = open;
        s.paint3d.cam = cam;
    }
    e.painter.clear_history();
    times.setup_ms = t.elapsed().as_secs_f64() * 1e3;

    // the file stays open: a save copies what it doesn't change from it
    use std::io::SeekFrom;
    let source = match file {
        Some(mut file) => {
            file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            Some(
                o.with_reader(std::io::BufReader::new(file))
                    .map_err(|e| e.to_string())?,
            )
        }
        None => None,
    };
    times.total_ms = t_all.elapsed().as_secs_f64() * 1e3;
    Ok((
        Doc {
            source,
            base: Some(m),
            scene: scene_i,
            cut: cut_i,
            scene_name,
            drawing_ids: ids.clone(),
            had_scenes: !o.manifest.timeline.scenes.is_empty(),
            layer_ids,
            tile_hashes: Default::default(),
            tile_px: Default::default(),
            deep: o.manifest.canvas.deep(),
            file_deep: o.manifest.canvas.deep(),
        },
        times,
    ))
}

/// A file track's cels in painter drawing ids (marks from the file's kinds), as the file
/// has them (a static layer's too: it shows its first drawing).
fn cels_of(
    ex: Option<&Vec<Exposure>>,
    layer: u32,
    ids: &HashMap<(u32, String), u32>,
    kinds: &BTreeMap<String, String>,
) -> Vec<Cel> {
    let cels: Vec<Cel> = ex
        .into_iter()
        .flatten()
        .map(|x| {
            let d = x
                .drawing
                .as_ref()
                .and_then(|n| ids.get(&(layer, n.clone())).copied())
                .unwrap_or(0);
            let mark = x
                .drawing
                .as_ref()
                .and_then(|n| kinds.get(n))
                .map_or(Mark::None, |k| mark_of(k));
            Cel::new(d, x.length.max(1), mark)
        })
        .collect();
    cels
}

/// A layer mask from the file's tiles (one grey byte a canvas pixel, 255 = shown), as the
/// current app pastes it; None when a tile can't be read.
fn mask_pixels<R: Read + Seek + Clone>(
    o: &ppstudio::Opened<R>,
    refs: &[TileRef],
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    const T: usize = 64;
    let mut px = vec![255u8; w * h];
    let mut tiles = o.tiles();
    for r in refs {
        let (x0, y0) = (r.x as usize * T, r.y as usize * T);
        if x0 >= w || y0 >= h {
            continue;
        }
        let tile = tiles.tile(&r.hash).ok()?;
        if tile.len() != T * T {
            return None;
        }
        let n = T.min(w - x0);
        for row in 0..T.min(h - y0) {
            let dst = (y0 + row) * w + x0;
            px[dst..dst + n].copy_from_slice(&tile[row * T..row * T + n]);
        }
    }
    Some(px)
}

/// The file's layer settings put on the painter's layers (made from the state, top first,
/// in `file_ids`' order), as the current app restores them (`restoreLayers`): blend,
/// alpha lock, clipping, style, text and lines, masks (each layer's from the drawing it
/// shows on the project's first frame, as the current app reads it, else kept with the
/// layer: an adjustment layer's in an animation), adjustment layers,
/// then groups (the first layer of each starts it, the rest join). Returns the painter
/// → file layer ids.
fn restore_layers<R: Read + Seek + Clone>(
    e: &mut Engine,
    s: &mut State,
    m: &Manifest,
    o: &ppstudio::Opened<R>,
    file_ids: &[u32],
) -> HashMap<u32, u32> {
    let (w, h) = (m.canvas.width, m.canvas.height);
    let first = m.timeline.frames.first();
    // adjustment layers: the painter's plain layer in its place becomes one (it has no
    // drawings: its track is empty)
    for (i, fid) in file_ids.iter().enumerate() {
        let Some(l) = m.layers.iter().find(|l| l.id == *fid) else {
            continue;
        };
        let Some(spec) = &l.adjust else {
            continue;
        };
        let was = s.sheet.tracks[i].layer;
        let Some(at) = e.painter.layers().iter().position(|p| p.id == was) else {
            continue;
        };
        let active = e.painter.active_layer() == was;
        if !e.painter.remove_layer_silent(was) {
            continue;
        }
        let id =
            e.painter
                .add_adjustment_layer_silent(&l.name, super::spec::colour_adjust(spec), spec);
        if id == 0 {
            continue;
        }
        e.painter.move_layer_silent(id, at);
        if active {
            e.painter.set_active_layer(id);
        }
        s.sheet.tracks[i].layer = id;
        s.sheet.tracks[i].cels.clear();
    }
    let mut layer_ids = HashMap::new();
    for (i, t) in s.sheet.tracks.iter().enumerate() {
        let fid = file_ids[i];
        layer_ids.insert(t.layer, fid);
        let Some(l) = m.layers.iter().find(|l| l.id == fid) else {
            continue;
        };
        let Some(pl) = e.painter.layers().iter().find(|p| p.id == t.layer) else {
            continue;
        };
        let mut p = pl.props.clone();
        p.name = l.name.clone();
        p.visible = l.visible;
        p.locked = l.locked;
        p.opacity = l.opacity.clamp(0.0, 1.0);
        p.blend = Blend::parse(&l.blend).unwrap_or(p.blend);
        p.alpha_lock = l.alpha_lock;
        p.clip = l.clip;
        p.style = super::spec::layer_style(l.style.as_ref());
        e.painter.set_layer_props(t.layer, p, false);
        // (an adjustment layer's too: from its cel on the first frame, as a still keeps it, or
        // kept with the layer, as an animation does)
        let mask = first
            .and_then(|f| f.cels.get(&fid))
            .and_then(|d| m.drawings.get(d))
            .and_then(|d| d.mask.as_ref())
            .or_else(|| m.layer_masks.get(&fid));
        if let Some(refs) = mask
            && let Some(gray) = mask_pixels(o, refs, w, h)
        {
            e.painter.restore_mask(t.layer, &gray);
        }
        if l.adjust.is_some() {
            continue;
        }
        if let Some(text) = &l.text {
            e.painter.set_text_silent(t.layer, text);
        }
        if l.lines {
            e.painter.set_lines_silent(t.layer, true);
        }
        if let Some(fill) = &l.fill {
            e.painter.set_fill_silent(t.layer, fill);
        }
        if let Some(link) = &l.link {
            e.painter.set_link_silent(t.layer, link);
        }
        if let Some(shape) = &l.shape {
            e.painter.set_shape_silent(t.layer, shape);
        }
        if let Some(sm) = &l.smart {
            // (a tile that can't be read: the layer stays plain, showing its pixels)
            let mut tiles = o.tiles();
            let src: Option<Vec<_>> = sm
                .tiles
                .iter()
                .map(|r| {
                    let b = tiles.tile(&r.hash).ok()?;
                    Some((
                        (r.x as i32, r.y as i32),
                        brush::DecodedTile::from_bytes(&b)?,
                    ))
                })
                .collect();
            if let Some(src) = src {
                e.painter.set_smart_silent(t.layer, src, sm.matrix);
            }
        }
    }
    // live copies (their sources are all here now): made again from them
    let painter_of: HashMap<u32, u32> = layer_ids.iter().map(|(p, f)| (*f, *p)).collect();
    for (pid, fid) in &layer_ids {
        if let Some(src) = m
            .layers
            .iter()
            .find(|l| l.id == *fid)
            .and_then(|l| l.copy_of)
            .and_then(|f| painter_of.get(&f))
        {
            e.painter.set_live_copy_silent(*pid, *src);
        }
    }
    // groups, bottom first; a nested one inside the group it's in (outermost made first)
    let mut made: HashMap<u32, u32> = HashMap::new();
    for (i, fid) in file_ids.iter().enumerate().rev() {
        let Some(l) = m.layers.iter().find(|l| l.id == *fid) else {
            continue;
        };
        if l.group == 0 {
            continue;
        }
        let id = s.sheet.tracks[i].layer;
        // the file's groups round the layer, outermost first
        let mut chain: Vec<u32> = Vec::new();
        let mut at = l.group;
        while at != 0 && chain.len() < 64 && !chain.contains(&at) {
            chain.push(at);
            at = m.groups.iter().find(|g| g.id == at).map_or(0, |g| g.parent);
        }
        chain.reverse();
        for fg in chain {
            match made.get(&fg) {
                None => {
                    let gid = e.painter.add_group(id);
                    if gid == 0 {
                        break;
                    }
                    made.insert(fg, gid);
                    if let Some(g) = m.groups.iter().find(|g| g.id == fg) {
                        e.painter
                            .set_group(gid, &g.name, g.visible, g.opacity, false);
                        if let Some(b) = g.blend.as_deref().and_then(Blend::parse) {
                            e.painter.set_group_blend(gid, Some(b));
                        }
                    }
                }
                Some(&gid) => {
                    if let Some(at) = e.painter.layers().iter().position(|p| p.id == id) {
                        e.painter.move_layer_to(id, at, gid);
                    }
                }
            }
        }
    }
    // the groups' colour labels (S23-T31), by the groups just made
    s.group_labels = crate::shell::engine::labels::map_from_json(m.extra.get("groupLabels"), |f| {
        made.get(&f).copied()
    });
    layer_ids
}

/// A scene as the file keeps it, for one with none yet.
pub fn new_scene(name: &str, cut: Cut) -> Scene {
    Scene {
        name: name.into(),
        cuts: vec![cut],
        ..Default::default()
    }
}
