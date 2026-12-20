//! Projects from the current app look the same here and are never damaged by a save here:
//! - the picture of a project with masks, groups (opacity, hidden, blend modes inside),
//!   adjustment layers and layer styles, opened here, against the current app's (its
//!   `restoreLayers` done on the same engine, composited by it: the reference picture);
//! - the GPU's picture of the masks and groups against it too (where there's a GPU);
//! - editable strokes (vector layers, a plain layer's strokes kept over its pixels): after
//!   painting here and saving, the current app never draws strokes over pixels they no
//!   longer make (checked with the engine's own redraw, as the current app redraws);
//! - every other kind of layer, untouched, comes back the same.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use brush::Painter;
use ppstudio::{Cut, Exposure, Group, Layer, Project, Scene};

use super::super::Engine;
use super::spec;
use crate::state::State;

const W: u32 = 300;
const H: u32 = 170;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("pp-fidelity-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn layer(id: u32, name: &str) -> Layer {
    Layer {
        id,
        name: name.into(),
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
        fill: None,
        smart: None,
        copy_of: None,
        link: None,
        shape: None,
    }
}

/// Soft and hard blobs of colour, partly see-through, some tiles left empty.
fn picture(seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    let mut r = seed.wrapping_mul(2_654_435_761).wrapping_add(777);
    let mut next = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    for _ in 0..6 {
        let (cx, cy) = ((next() % W) as f32, (next() % H) as f32);
        let rad = 15.0 + (next() % 50) as f32;
        let c = [next() as u8, next() as u8, next() as u8];
        let peak = 80 + next() % 176;
        let soft = next() % 2 == 0;
        for y in 0..H {
            for x in 0..W {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                if d > rad {
                    continue;
                }
                let a = if soft {
                    (peak as f32 * (1.0 - d / rad)) as u32
                } else {
                    peak
                };
                let i = ((y * W + x) * 4) as usize;
                let keep = px[i + 3] as u32;
                for k in 0..3 {
                    px[i + k] = ((c[k] as u32 * a + px[i + k] as u32 * (255 - a)) / 255) as u8;
                }
                px[i + 3] = (a + keep * (255 - a) / 255).min(255) as u8;
            }
        }
    }
    px
}

fn gradient_mask(kind: u32) -> Vec<u8> {
    (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            match kind {
                0 => (x * 255 / W) as u8,
                1 => {
                    if (40..110).contains(&y) && (90..200).contains(&x) {
                        0
                    } else {
                        255 - (y * 200 / H) as u8
                    }
                }
                _ => ((x + y) % 64 * 4) as u8,
            }
        })
        .collect()
}

fn ex(d: &str, length: u32) -> Exposure {
    Exposure {
        drawing: Some(d.into()),
        length,
    }
}

/// A project as the current app writes one, with everything a picture depends on: bottom
/// to top, a paper, a masked layer, a group (at 70 %) of a multiply layer, a clipped
/// layer and a masked screen layer, a hidden group, a curves adjustment layer, a styled
/// layer (stroke and drop shadow), a hue / saturation adjustment, a glowing layer at
/// 80 %, a gradient map at half. Two frames: the second changes the animated layers.
fn fx_project() -> Project {
    let mut p = Project::new("Krayumi 0.1.0", "2026-11-01T10:00:00Z", W, H, 12);
    let mut paper = vec![0u8; (W * H * 4) as usize];
    for px in paper.chunks_mut(4) {
        px.copy_from_slice(&[246, 244, 239, 255]);
    }
    p.put_drawing("D1", &paper, None).unwrap();
    let masked = |k| Some(gradient_mask(k));
    let draw = |p: &mut Project, name: &str, seed: u32, mask: Option<Vec<u8>>| {
        p.put_drawing(name, &picture(seed), mask.as_deref())
            .unwrap();
    };
    draw(&mut p, "D2", 2, masked(0));
    draw(&mut p, "D3", 3, None);
    draw(&mut p, "D4", 4, None);
    draw(&mut p, "D5", 5, masked(1));
    draw(&mut p, "D6", 6, None);
    draw(&mut p, "D7", 7, None);
    draw(&mut p, "D8", 8, None);
    // the second frame's drawings (a mask is the layer's: the same in each)
    draw(&mut p, "D12", 12, masked(0));
    draw(&mut p, "D17", 17, None);
    let mut l = Vec::new();
    l.push(layer(1, "Paper"));
    let mut a = layer(2, "Masked");
    a.opacity = 0.9;
    l.push(a);
    let mut b = layer(3, "Shade");
    b.blend = "multiply".into();
    b.group = 7;
    l.push(b);
    let mut c = layer(4, "Clipped");
    c.clip = true;
    c.group = 7;
    l.push(c);
    let mut d = layer(5, "Light");
    d.blend = "screen".into();
    d.alpha_lock = true;
    d.group = 7;
    l.push(d);
    let mut hid = layer(6, "In a hidden group");
    hid.group = 8;
    l.push(hid);
    let mut curves = layer(9, "Curves");
    curves.adjust = Some(
        r#"{"hue":0,"saturation":0,"brightness":0,"contrast":0,"curves":{"rgb":[[0,0],[0.3,0.18],[0.7,0.86],[1,1]],"r":[[0,0],[0.5,0.6],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0.1],[1,0.9]]},"levels":null,"map":null}"#
            .into(),
    );
    l.push(curves);
    let mut styled = layer(10, "Styled");
    styled.style = Some(
        serde_json::from_str(
            r##"{"stroke":{"on":true,"size":3,"colour":"#1a2bcc","position":"outside","opacity":0.9},"shadow":{"on":true,"colour":"#000000","opacity":0.6,"angle":120,"distance":6,"blur":4},"glow":{"on":false,"colour":"#ffed87","size":12,"opacity":0.75}}"##,
        )
        .unwrap(),
    );
    l.push(styled);
    let mut hue = layer(11, "Hue");
    hue.adjust = Some(r#"{"hue":35,"saturation":0.3,"brightness":-0.05,"contrast":0.15}"#.into());
    l.push(hue);
    let mut glow = layer(12, "Glowing");
    glow.opacity = 0.8;
    glow.style = Some(
        serde_json::from_str(
            r##"{"stroke":{"on":false},"shadow":{"on":false},"glow":{"on":true,"colour":"#ffcc33","size":10,"opacity":0.8}}"##,
        )
        .unwrap(),
    );
    l.push(glow);
    let mut map = layer(13, "Map");
    map.opacity = 0.5;
    map.adjust = Some(
        r##"{"map":[{"at":0,"color":"#1b1340"},{"at":0.5,"color":"#c4436b"},{"at":1,"color":"#ffd59a"}]}"##
            .into(),
    );
    l.push(map);
    p.manifest.layers = l;
    // the hue adjustment through a mask (kept with the layer: it has no drawings)
    let refs = p.put_mask(&gradient_mask(2)).unwrap();
    p.manifest.layer_masks.insert(11, refs);
    p.manifest.groups = vec![
        Group {
            id: 7,
            name: "Colour".into(),
            visible: true,
            opacity: 0.7,
            ..Default::default()
        },
        Group {
            id: 8,
            name: "Off".into(),
            visible: false,
            opacity: 1.0,
            ..Default::default()
        },
    ];
    let tracks = [
        (1, vec![ex("D1", 2)]),
        (2, vec![ex("D2", 1), ex("D12", 1)]),
        (3, vec![ex("D3", 2)]),
        (4, vec![ex("D4", 2)]),
        (5, vec![ex("D5", 2)]),
        (6, vec![ex("D6", 2)]),
        (10, vec![ex("D7", 1), ex("D17", 1)]),
        (12, vec![ex("D8", 2)]),
    ]
    .into();
    p.manifest.timeline.scenes = vec![Scene {
        name: "Scene 1".into(),
        cuts: vec![Cut {
            name: "Cut 1".into(),
            tracks,
            ..Default::default()
        }],
        ..Default::default()
    }];
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[]);
    p.manifest.active_layer = 10;
    p.manifest.extra = serde_json::json!({ "scene": 0, "cut": 0, "frame": 0 });
    p
}

/// The current app's picture of frame `frame` of the project's first cut: the layers put
/// back as its `restoreLayers` does (each layer's pixels the drawing it shows; settings,
/// style, mask from the drawing on the project's first frame; adjustment layers; groups:
/// the first layer of each starts it, the rest join), on the same engine, composited by it.
fn current_app(p: &Project, frame: u32) -> (Painter, Vec<u8>) {
    let m = &p.manifest;
    let (w, h) = (m.canvas.width, m.canvas.height);
    let cut = &m.timeline.scenes[0].cuts[0];
    let at = |layer: u32, f: u32| -> Option<String> {
        let mut t = 0;
        for x in cut.tracks.get(&layer)? {
            if f < t + x.length {
                return x.drawing.clone();
            }
            t += x.length;
        }
        None
    };
    let first = &m.timeline.frames[0];
    let mut q = Painter::new(w, h);
    let before: Vec<u32> = q.layers().iter().map(|l| l.id).collect();
    q.set_active_layer(*before.last().unwrap());
    let mut ids: HashMap<u32, u32> = HashMap::new();
    for l in &m.layers {
        let id = match &l.adjust {
            Some(a) => q.add_adjustment_layer(&l.name, spec::colour_adjust(a), a),
            None => {
                let rgba = match at(l.id, frame) {
                    Some(d) => p.drawing(&d).unwrap().0,
                    None => vec![0; (w * h * 4) as usize],
                };
                q.restore_layer(&l.name, &rgba, l.imported)
            }
        };
        assert!(id != 0);
        ids.insert(l.id, id);
        let mut props = q
            .layers()
            .iter()
            .find(|x| x.id == id)
            .unwrap()
            .props
            .clone();
        props.name = l.name.clone();
        props.visible = l.visible;
        props.opacity = l.opacity;
        props.blend = brush::Blend::parse(&l.blend).unwrap();
        props.locked = l.locked;
        props.alpha_lock = l.alpha_lock;
        props.clip = l.clip;
        props.style = spec::layer_style(l.style.as_ref());
        q.set_layer_props(id, props, false);
        let mask = match first.cels.get(&l.id) {
            Some(d) => p.drawing(d).unwrap().1,
            None => p.layer_mask(l.id).unwrap(),
        };
        if let Some(mask) = mask {
            q.restore_mask(id, &mask);
        }
    }
    let mut gids: HashMap<u32, u32> = HashMap::new();
    for l in &m.layers {
        if l.group == 0 {
            continue;
        }
        let id = ids[&l.id];
        match gids.get(&l.group) {
            None => {
                let gid = q.add_group(id);
                gids.insert(l.group, gid);
                if let Some(g) = m.groups.iter().find(|g| g.id == l.group) {
                    q.set_group(gid, &g.name, g.visible, g.opacity, false);
                }
            }
            Some(&gid) => {
                let at = q.layers().iter().position(|x| x.id == id).unwrap();
                q.move_layer_to(id, at, gid);
            }
        }
    }
    for id in before {
        q.delete_layer(id);
    }
    q.clear_history();
    q.flush();
    let rgba = q.rgba().to_vec();
    (q, rgba)
}

fn opened(path: &Path) -> (Engine, State) {
    let mut s = State::demo();
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    assert!(super::open_path(&mut e, &mut s, path), "{}", s.project.note);
    // (the picture alone: the onion skin is laid under it apart)
    s.onion = false;
    (e, s)
}

/// The canvas's picture as the native app makes it on the CPU (the painter's).
fn native_cpu(e: &mut Engine, s: &State) -> Vec<u8> {
    super::super::frames::catch_up(e, s);
    let _ = e.picture(s);
    e.painter.flush();
    e.painter.rgba().to_vec()
}

/// The most a colour channel differs, and how many differ.
fn diff(a: &[u8], b: &[u8]) -> (u8, usize) {
    assert_eq!(a.len(), b.len());
    let mut most = 0;
    let mut n = 0;
    for (x, y) in a.chunks(4).zip(b.chunks(4)) {
        for c in 0..3 {
            let d = x[c].abs_diff(y[c]);
            most = most.max(d);
            n += (d > 0) as usize;
        }
    }
    (most, n)
}

#[test]
fn masks_groups_adjustments_and_styles_look_as_in_the_current_app() {
    let d = dir("fx");
    let path = d.join("fx.ppstudio");
    let p = fx_project();
    p.save(&path).unwrap();
    let (mut e, mut s) = opened(&path);
    // what was read: the masks, the groups, the adjustment layers, the styles
    let painter_layers = e.painter.layers();
    assert_eq!(painter_layers.len(), 11);
    // (two layers' own, and every adjustment layer's: the hue one's from the file)
    assert_eq!(
        painter_layers.iter().filter(|l| l.has_mask()).count(),
        2 + 3
    );
    let hue = painter_layers
        .iter()
        .find(|l| l.props.name == "Hue")
        .unwrap()
        .id;
    assert!(
        !e.painter.mask_tiles(hue).is_empty(),
        "the adjustment layer's mask read"
    );
    assert_eq!(
        painter_layers
            .iter()
            .filter(|l| l.props.adjust.is_some())
            .count(),
        3
    );
    assert_eq!(
        painter_layers
            .iter()
            .filter(|l| l.props.style.any())
            .count(),
        2
    );
    assert_eq!(e.painter.groups().len(), 2);
    for frame in [0, 1] {
        s.frame = frame;
        e.tick(&mut s, Instant::now());
        let got = native_cpu(&mut e, &s);
        let (_, want) = current_app(&p, frame);
        let (most, n) = diff(&want, &got);
        eprintln!("frame {frame}: at most {most} a channel ({n} differ)");
        assert!(most <= 1, "frame {frame}: differs by {most} ({n} channels)");
    }
    // without the styles, the GPU makes the picture (masks, groups, adjustment layers): the
    // same
    let mut plain = fx_project();
    for l in &mut plain.manifest.layers {
        l.style = None;
    }
    let path2 = d.join("plain.ppstudio");
    plain.save(&path2).unwrap();
    let (mut e, mut s) = opened(&path2);
    let Ok(g) = krayumi_gpu::Gpu::new() else {
        eprintln!("skipped the GPU's part: no GPU");
        return;
    };
    let mut comp = krayumi_gpu::Compositor::new(&g, W, H, brush::srgb_table(), 64 << 20).unwrap();
    for frame in [0, 1, 0] {
        s.frame = frame;
        e.tick(&mut s, Instant::now());
        let pic = super::super::frames::gpu::picture(&mut e, &s, &g, &mut comp);
        assert!(
            matches!(pic, super::super::frames::gpu::Pic::Gpu(_)),
            "masks, groups and adjustment layers on the GPU"
        );
        let got = comp.read_back(&g).unwrap();
        let (_, want) = current_app(&plain, frame);
        let (most, n) = diff(&want, &got);
        eprintln!("GPU, frame {frame}: at most {most} a channel ({n} differ)");
        assert!(
            most <= 1,
            "GPU frame {frame}: differs by {most} ({n} channels)"
        );
    }
}

/// Opened and saved without a change: every layer's settings, masks, groups, adjustment
/// settings, styles, text and line flags come back as the file had them (only the group
/// ids are the engine's own, as the current app's are).
#[test]
fn every_kind_of_layer_round_trips_untouched() {
    let d = dir("untouched");
    let path = d.join("fx.ppstudio");
    let mut p = fx_project();
    p.manifest.layers[2].text = Some(r#"{"words":"hello","font":"Inter","size":40}"#.into());
    p.manifest.layers[1].lines = true;
    p.lines.insert(
        "D2".into(),
        b"PPL1 strokes as the current app wrote them".to_vec(),
    );
    p.lines
        .insert("D3".into(), b"PPL1 plain-layer strokes".to_vec());
    p.save(&path).unwrap();
    let before = Project::open(&path).unwrap();
    let (mut e, mut s) = opened(&path);
    let out = d.join("saved.ppstudio");
    assert!(super::save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let after = Project::open(&out).unwrap();
    let key = |p: &Project| {
        let mut ls: Vec<Layer> = p.manifest.layers.clone();
        // (group ids are each app's own: compared by the group they name)
        let gname = |g: u32| {
            p.manifest
                .groups
                .iter()
                .find(|x| x.id == g)
                .map(|x| (x.name.clone(), x.visible, x.opacity))
        };
        let groups: Vec<_> = ls.iter().map(|l| gname(l.group)).collect();
        for l in &mut ls {
            l.group = 0;
        }
        (ls, groups)
    };
    assert_eq!(key(&after), key(&before));
    for name in ["D1", "D2", "D3", "D5", "D7", "D12", "D17"] {
        assert_eq!(
            after.drawing(name).unwrap(),
            before.drawing(name).unwrap(),
            "{name}: pixels and mask"
        );
    }
    assert_eq!(after.lines, before.lines, "line data kept");
    assert!(after.layer_mask(11).unwrap().is_some());
    assert_eq!(
        after.layer_mask(11).unwrap(),
        before.layer_mask(11).unwrap(),
        "an adjustment layer's mask kept"
    );
    assert_eq!(
        after.manifest.timeline.scenes,
        before.manifest.timeline.scenes
    );
}

// ---- editable strokes: never left where the pixels don't follow them ----

use krayumi_together::lines::{LineStroke, STRIDE, decode_lines, encode_lines};

fn liner() -> hokusai::Brush {
    // (as the current app sets a brush up to draw a line stroke: its size, opacity, colour)
    let src = super::super::brush_by_id("deevad-liner").unwrap();
    super::super::lines::replay_brush(&src, 1.0, 1.0, [0x1e, 0x1e, 0x28])
}

/// A wavy line's points as line data keeps them (x, y, pressure, tilt x, tilt y, time).
fn wave(y: f32, k: f32) -> Vec<f32> {
    (0..50)
        .flat_map(|i| {
            let x = 20.0 + i as f32 * 5.0;
            [x, y + (x / 17.0 + k).sin() * 12.0, 0.8, 0.0, 0.0, 0.008]
        })
        .collect()
}

fn line(id: &str, seed: u32, pts: Vec<f32>) -> LineStroke {
    LineStroke {
        id: id.into(),
        pts,
        brush: "deevad-liner".into(),
        color: "#1e1e28".into(),
        size: 1.0,
        opacity: 1.0,
        radius: 3.0,
        seed,
        texture: None,
        link: None,
        shape: None,
        reach: None,
        smudge: false,
        erase: false,
        span: None,
        dabs: None,
        clip: Vec::new(),
        feel: None,
    }
}

fn all_tiles(w: u32, h: u32) -> Vec<i32> {
    let mut t = Vec::new();
    for y in 0..h.div_ceil(64) as i32 {
        for x in 0..w.div_ceil(64) as i32 {
            t.extend([x, y]);
        }
    }
    t
}

/// The strokes replayed into the layer as the current app replays them for any line edit
/// (`lines_begin`, `lines_stroke` for each, `lines_commit`): how many pixels come out
/// visibly other than they were (by more than the 8-bit file's rounding).
fn replay(q: &mut Painter, layer: u32, strokes: &[LineStroke], _b: &hokusai::Brush) -> usize {
    let before = q.layer_rgba(layer);
    assert!(q.lines_begin(layer, &all_tiles(q.width(), q.height())));
    for s in strokes {
        let src = super::super::brush_by_id(&s.brush).expect("a brush this app has");
        let n = u32::from_str_radix(&s.color[1..], 16).unwrap();
        let rgb = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        let b = super::super::lines::replay_brush(&src, s.size as f32, s.opacity as f32, rgb);
        q.lines_stroke(&b, s.seed, &s.pts, 0);
    }
    assert!(q.lines_commit());
    let after = q.layer_rgba(layer);
    before
        .chunks(4)
        .zip(after.chunks(4))
        .filter(|(a, b)| {
            a[3].abs_diff(b[3]) > 2
                || ((a[3] >= 16 || b[3] >= 16) && (0..3).any(|k| a[k].abs_diff(b[k]) > 2))
        })
        .count()
}

/// A drawing's line data split as the current app splits it: the strokes, and a plain
/// layer's base after them ("PPB1", u32 length, the engine's packing).
fn split(bytes: &[u8]) -> (Vec<LineStroke>, Option<Vec<u8>>) {
    let strokes = decode_lines(bytes).expect("line data");
    let head = 8 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let end = head
        + (4 - head % 4) % 4
        + strokes
            .iter()
            .map(|s| s.pts.len() / STRIDE * STRIDE * 4)
            .sum::<usize>();
    let base = (bytes.len() >= end + 8 && &bytes[end..end + 4] == b"PPB1").then(|| {
        let n = u32::from_le_bytes(bytes[end + 4..end + 8].try_into().unwrap()) as usize;
        bytes[end + 8..end + 8 + n].to_vec()
    });
    (strokes, base)
}

/// Whether the current app, opening `p`, would find every drawing's editable strokes
/// making exactly its pixels (so redrawing them, as any line edit there does, changes
/// nothing but what's edited). Drawings whose strokes it doesn't use (a plain layer's
/// without a base) are fine. Returns the drawings whose strokes don't follow.
fn strokes_not_followed(p: &Project, b: &hokusai::Brush) -> Vec<String> {
    let m = &p.manifest;
    let (w, h) = (m.canvas.width, m.canvas.height);
    let mut bad = Vec::new();
    for (name, data) in &p.lines {
        let Some(l) = m.layers.iter().find(|l| {
            m.timeline.scenes.iter().flat_map(|s| &s.cuts).any(|c| {
                c.tracks
                    .get(&l.id)
                    .is_some_and(|t| t.iter().any(|x| x.drawing.as_ref() == Some(name)))
            })
        }) else {
            continue;
        };
        let (strokes, base) = split(data);
        if !l.lines && base.is_none() {
            continue;
        }
        let mut q = Painter::new(w, h);
        let id = q.restore_layer("check", &p.drawing(name).unwrap().0, false);
        q.show_drawings(&[]);
        let d = q.layer_drawing(id);
        if l.lines {
            q.set_lines_silent(id, true);
        }
        if let Some(base) = base {
            assert!(q.put_base_packed(d, &base));
        }
        if replay(&mut q, id, &strokes, b) != 0 {
            bad.push(name.clone());
        }
    }
    bad.sort();
    bad
}

/// The project: a paper; "Ink", a vector layer (its pixels its strokes); "Ink 2", another,
/// left alone; "Colour", a plain layer with two editable strokes over its paint (the
/// pixels under them kept, as the current app keeps them).
fn lines_project(b: &hokusai::Brush) -> Project {
    let mut q = Painter::new(W, H);
    let first = q.layers()[0].id;
    let mut p = Project::new("Krayumi 0.1.0", "2026-11-01T10:00:00Z", W, H, 12);
    let mut paper = vec![0u8; (W * H * 4) as usize];
    for px in paper.chunks_mut(4) {
        px.copy_from_slice(&[250, 250, 245, 255]);
    }
    p.put_drawing("D1", &paper, None).unwrap();
    // the vector layers: drawn from their strokes
    let ink = [
        line("a1", 11, wave(50.0, 0.0)),
        line("a2", 12, wave(90.0, 1.0)),
    ];
    let ink2 = [line("b1", 21, wave(130.0, 2.0))];
    // (Ink's second drawing, on frame 2: never painted on here)
    let ink_b = [line("e1", 51, wave(60.0, 2.5))];
    for (name, strokes) in [("D2", &ink[..]), ("D4", &ink2[..]), ("D5", &ink_b[..])] {
        let id = q.add_line_layer("lines");
        assert!(q.lines_begin(id, &all_tiles(W, H)));
        for s in strokes {
            q.lines_stroke(b, s.seed, &s.pts, 0);
        }
        assert!(q.lines_commit());
        q.lines_forget();
        p.put_drawing(name, &q.layer_rgba(id), None).unwrap();
        p.lines.insert(name.into(), encode_lines(strokes));
    }
    // the plain layer: its paint, then the strokes over it, the paint under them kept
    let colour = q.restore_layer("colour", &picture(31), false);
    q.show_drawings(&[]);
    let d = q.layer_drawing(colour);
    assert!(q.base_cover(d, &all_tiles(W, H)));
    let strokes = [
        line("c1", 41, wave(70.0, 0.5)),
        line("c2", 42, wave(110.0, 1.5)),
    ];
    assert!(q.lines_begin(colour, &all_tiles(W, H)));
    for s in &strokes {
        q.lines_stroke(b, s.seed, &s.pts, 0);
    }
    assert!(q.lines_commit());
    q.lines_forget();
    p.put_drawing("D3", &q.layer_rgba(colour), None).unwrap();
    let base = q.base_packed(d);
    assert!(!base.is_empty());
    let mut data = encode_lines(&strokes);
    data.extend_from_slice(b"PPB1");
    data.extend_from_slice(&(base.len() as u32).to_le_bytes());
    data.extend_from_slice(&base);
    p.lines.insert("D3".into(), data);
    let _ = first;
    let mut ink_l = layer(2, "Ink");
    ink_l.lines = true;
    let mut ink2_l = layer(4, "Ink 2");
    ink2_l.lines = true;
    p.manifest.layers = vec![layer(1, "Paper"), layer(3, "Colour"), ink_l, ink2_l];
    p.manifest.timeline.scenes = vec![Scene {
        name: "Scene 1".into(),
        cuts: vec![Cut {
            name: "Cut 1".into(),
            tracks: [
                (1, vec![ex("D1", 2)]),
                (2, vec![ex("D2", 1), ex("D5", 1)]),
                (3, vec![ex("D3", 2)]),
                (4, vec![ex("D4", 2)]),
            ]
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[]);
    p.manifest.active_layer = 2;
    p
}

fn paint_on(e: &mut Engine, s: &mut State, layer: &str, y: f32) {
    let i = s.layers.iter().position(|l| l.name == layer).unwrap();
    s.active_layer = i;
    s.tool = crate::state::Tool::Brush;
    e.tick(s, Instant::now());
    e.down(s, 30.0, y, 0.9, (0.0, 0.0), 0);
    for k in 1..40 {
        e.moved(
            30.0 + k as f32 * 6.0,
            y + (k % 7) as f32,
            0.9,
            (0.0, 0.0),
            k * 4,
        );
    }
    e.up();
    e.tick(s, Instant::now());
}

#[test]
fn painting_over_editable_strokes_never_leaves_strokes_the_pixels_dont_follow() {
    let b = liner();
    let d = dir("lines");
    let path = d.join("lines.ppstudio");
    let p = lines_project(&b);
    p.save(&path).unwrap();
    // as made: every drawing's strokes make its pixels
    let made = Project::open(&path).unwrap();
    assert_eq!(strokes_not_followed(&made, &b), Vec::<String>::new());

    // opened here, painted on the vector layer and the plain layer's strokes, saved
    let (mut e, mut s) = opened(&path);
    paint_on(&mut e, &mut s, "Ink", 60.0);
    paint_on(&mut e, &mut s, "Colour", 100.0);
    let shown: Vec<(String, Vec<u8>)> = ["D1", "D2", "D3", "D4"]
        .iter()
        .map(|n| {
            let id: u32 = n[1..].parse().unwrap();
            (n.to_string(), e.drawing_rgba(id))
        })
        .collect();
    let out = d.join("painted.ppstudio");
    assert!(super::save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    // read as the current app reads it: strokes it would draw from all make the pixels
    assert_eq!(strokes_not_followed(&back, &b), Vec::<String>::new());
    // the vector layer painted on is still one, the brush stroke its third editable stroke
    // (as the current app's own painting there leaves it); on the plain layer the brush
    // stroke is its third editable stroke too, the pixels under it kept with the others'; the
    // vector layer left alone is as it was
    let lay = |n: &str| back.manifest.layers.iter().find(|l| l.name == n).unwrap();
    assert!(lay("Ink").lines);
    assert!(lay("Ink 2").lines);
    let ink = decode_lines(&back.lines["D2"]).unwrap();
    assert_eq!(ink.len(), 3);
    assert_eq!(ink[..2], decode_lines(&made.lines["D2"]).unwrap()[..]);
    assert_eq!(ink[2].brush, "deevad-2b-pencil");
    let (colour, base) = super::super::lines::split(&back.lines["D3"]).unwrap();
    assert_eq!(colour.len(), 3);
    assert!(base.is_some_and(|b| !b.is_empty()));
    assert_eq!(back.lines["D4"], made.lines["D4"]);
    // a drawing of the painted layer that wasn't painted keeps its line data as it was
    assert_eq!(back.lines["D5"], made.lines["D5"]);
    // the pixels the native app showed are the file's
    for (n, px) in &shown {
        let got = back.drawing(n).unwrap().0;
        let most = px
            .chunks(4)
            .zip(got.chunks(4))
            .filter(|(a, _)| a[3] >= 16)
            .map(|(a, g)| (0..4).map(|k| a[k].abs_diff(g[k])).max().unwrap())
            .max()
            .unwrap_or(0);
        assert!(most <= 1, "{n}: the file's pixels differ by {most}");
    }
    // what the old saving did (the strokes kept as they were) damages the file: the
    // current app would draw them over the new paint
    let mut old = back.clone();
    old.lines.insert("D2".into(), made.lines["D2"].clone());
    old.lines.insert("D3".into(), made.lines["D3"].clone());
    assert_eq!(strokes_not_followed(&old, &b), vec!["D2", "D3"]);

    // the Eraser on the vector layer leaves an erase mark over the strokes it reached (the
    // current app's line eraser): still a vector layer, the strokes still editable and
    // drawing the pixels; on the plain layer, other paint makes its editable strokes plain
    // pixels
    let (mut e, mut s) = opened(&path);
    for (name, y) in [("Ink", 50.0), ("Colour", 70.0)] {
        let i = s.layers.iter().position(|l| l.name == name).unwrap();
        s.active_layer = i;
        s.tool = crate::state::Tool::Eraser;
        e.tick(&mut s, Instant::now());
        e.down(&s, 40.0, y, 0.9, (0.0, 0.0), 0);
        for k in 1..30 {
            e.moved(40.0 + k as f32 * 6.0, y + 2.0, 0.9, (0.0, 0.0), k * 4);
        }
        e.up();
        e.tick(&mut s, Instant::now());
    }
    let out = d.join("erased.ppstudio");
    assert!(super::save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert!(
        back.manifest
            .layers
            .iter()
            .find(|l| l.name == "Ink")
            .unwrap()
            .lines
    );
    let ink = decode_lines(&back.lines["D2"]).unwrap();
    assert!(
        ink.last().is_some_and(|x| x.erase),
        "the eraser kept as a mark"
    );
    assert_eq!(ink.iter().filter(|x| !x.erase).count(), 2);
    // (the strokes the eraser reached became plain pixels, and the older ones under them;
    // any it didn't reach stay editable, as in the current app)
    let had = super::super::lines::split(&made.lines["D3"])
        .unwrap()
        .0
        .len();
    let left = back
        .lines
        .get("D3")
        .map_or(0, |l| super::super::lines::split(l).unwrap().0.len());
    assert!(
        left < had,
        "the strokes the eraser reached aren't editable ({left} of {had})"
    );
    assert_eq!(back.lines["D5"], made.lines["D5"]);
    assert_eq!(strokes_not_followed(&back, &b), Vec::<String>::new());

    // painted and undone: nothing changed, the strokes stay editable
    let (mut e, mut s) = opened(&path);
    paint_on(&mut e, &mut s, "Ink", 60.0);
    paint_on(&mut e, &mut s, "Colour", 100.0);
    e.apply(&mut s, &crate::state::Action::Undo);
    e.apply(&mut s, &crate::state::Action::Undo);
    e.tick(&mut s, Instant::now());
    let out = d.join("undone.ppstudio");
    assert!(super::save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert!(
        back.manifest
            .layers
            .iter()
            .find(|l| l.name == "Ink")
            .unwrap()
            .lines
    );
    assert_eq!(back.lines, made.lines);
    assert_eq!(strokes_not_followed(&back, &b), Vec::<String>::new());
}

/// A vector layer whose pixels changed without the painter knowing it's one (from someone
/// else, drawing together) is made a plain layer when saved; only drawings that changed lose
/// their line data, every other drawing keeps it.
#[test]
fn line_data_the_pixels_left_behind_is_left_out() {
    use std::collections::HashSet;
    let mut layers = vec![layer(1, "A"), layer(2, "B"), layer(3, "C")];
    layers[0].lines = true;
    layers[1].lines = true;
    let on: HashMap<u32, HashSet<String>> = [
        (1, ["D1".to_string(), "D2".to_string()].into()),
        (2, ["D3".to_string()].into()),
        (3, ["D4".to_string(), "D5".to_string()].into()),
    ]
    .into();
    let changed: HashSet<String> = ["D2".to_string(), "D5".to_string()].into();
    let out = super::save::stale_lines(&mut layers, &on, &changed);
    assert!(!layers[0].lines, "changed: no longer a vector layer");
    assert!(layers[1].lines, "unchanged: still one");
    assert_eq!(
        out.into_iter().collect::<Vec<_>>(),
        ["D2", "D5"],
        "only the changed drawings' line data"
    );
}

/// The measuring project for this batch, from the 4K × 20 layers one (`tools/baseline`):
/// groups (five stills at 80 %; the animated layers, one in multiply), masks on three
/// layers, two adjustment layers (curves under the animation, hue at 70 % on top) and,
/// unless `PP_FX_NO_STYLES` is set, styles on two layers (an outline on an animated layer,
/// a drop shadow on a still); strokes go on the outlined layer. `PP_FX_FROM=<layers20-4k
/// .ppstudio> PP_FX_TO=<out>`.
#[test]
#[ignore]
fn make_fx_4k() {
    let (Ok(from), Ok(to)) = (std::env::var("PP_FX_FROM"), std::env::var("PP_FX_TO")) else {
        eprintln!("PP_FX_FROM and PP_FX_TO name the projects");
        return;
    };
    let styles = std::env::var_os("PP_FX_NO_STYLES").is_none();
    let mut p = Project::open(Path::new(&from)).unwrap();
    let (w, h) = (p.manifest.canvas.width, p.manifest.canvas.height);
    let id_of = |p: &Project, n: &str| p.manifest.layers.iter().find(|l| l.name == n).unwrap().id;
    let next = p.manifest.layers.iter().map(|l| l.id).max().unwrap() + 1;
    p.manifest.groups = vec![
        Group {
            id: 1,
            name: "Stills".into(),
            visible: true,
            opacity: 0.8,
            ..Default::default()
        },
        Group {
            id: 2,
            name: "Animation".into(),
            visible: true,
            opacity: 1.0,
            ..Default::default()
        },
    ];
    for l in &mut p.manifest.layers {
        if ["Still 1", "Still 2", "Still 3", "Still 4", "Still 5"].contains(&l.name.as_str()) {
            l.group = 1;
        }
        if l.name.starts_with("Anim") {
            l.group = 2;
        }
        if l.name == "Anim 2" {
            l.blend = "multiply".into();
        }
        if styles && l.name == "Anim 3" {
            l.style = Some(serde_json::json!({
                "stroke": {"on": true, "size": 4, "colour": "#1a2bcc", "position": "outside", "opacity": 1},
            }));
        }
        if styles && l.name == "Still 8" {
            l.style = Some(serde_json::json!({
                "shadow": {"on": true, "colour": "#000000", "opacity": 0.5, "angle": 120, "distance": 12, "blur": 8},
            }));
        }
    }
    // masks: a gradient, a hole, a gradient the other way (each the layer's: in every one
    // of its drawings)
    let n = (w * h) as usize;
    let masks: [(&str, Vec<u8>); 3] = [
        (
            "Still 3",
            (0..n).map(|i| ((i as u32 % w) * 255 / w) as u8).collect(),
        ),
        (
            "Anim 1",
            (0..n)
                .map(|i| {
                    let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
                    let d = ((x - w as f32 / 2.0).powi(2) + (y - h as f32 / 2.0).powi(2)).sqrt();
                    (d / 900.0 * 255.0).clamp(0.0, 255.0) as u8
                })
                .collect(),
        ),
        (
            "Still 10",
            (0..n)
                .map(|i| 255 - ((i as u32 / w) * 255 / h) as u8)
                .collect(),
        ),
    ];
    for (name, gray) in masks {
        let layer = id_of(&p, name);
        let refs = p.put_mask(&gray).unwrap();
        let names: Vec<String> = p.manifest.timeline.scenes[0].cuts[0].tracks[&layer]
            .iter()
            .filter_map(|x| x.drawing.clone())
            .collect();
        for d in names {
            p.manifest.drawings.get_mut(&d).unwrap().mask = Some(refs.clone());
        }
    }
    // the adjustment layers
    let mut curves = layer(next, "Curves");
    curves.adjust = Some(
        r#"{"curves":{"rgb":[[0,0],[0.3,0.2],[0.7,0.85],[1,1]],"r":[[0,0],[1,1]],"g":[[0,0],[1,1]],"b":[[0,0.05],[1,0.95]]}}"#
            .into(),
    );
    let mut hue = layer(next + 1, "Hue");
    hue.opacity = 0.7;
    hue.adjust = Some(r#"{"hue":25,"saturation":0.2,"brightness":0,"contrast":0.1}"#.into());
    let at = p
        .manifest
        .layers
        .iter()
        .position(|l| l.name == "Still 15")
        .unwrap()
        + 1;
    p.manifest.layers.insert(at, curves);
    p.manifest.layers.push(hue);
    // (strokes go on the outlined animated layer: the most a stroke costs)
    // (`PP_FX_ACTIVE` names another)
    let active = std::env::var("PP_FX_ACTIVE").unwrap_or_else(|_| "Anim 3".into());
    p.manifest.active_layer = id_of(&p, &active);
    p.save(Path::new(&to)).unwrap();
    eprintln!("wrote {to}");
}

/// A new vector layer drawn with any bundled brush, textured or not, is still a vector layer
/// with its strokes editable after saving and opening again (#666: a textured stroke
/// couldn't be checked against its pixels, nor a wide smudging one whose paint went past
/// the canvas's edge, so the layer was saved as plain pixels).
#[test]
fn a_line_layer_drawn_with_any_bundled_brush_stays_one_through_save_and_reopen() {
    use super::super::brushes;
    use super::super::brushes::LineTexture as _;
    use super::super::tools::lines_tool;
    // (a wash or a stamp paints plain pixels on purpose, as the current app does: those
    // aside)
    let ids: Vec<&str> = brushes::search("")
        .iter()
        .map(|b| b.id)
        .filter(|id| !brushes::texture(id).pixels_only())
        .collect();
    assert!(ids.len() > 40, "the bundled brushes: {}", ids.len());
    assert!(
        ids.iter()
            .any(|id| brushes::texture(id).for_line().is_some()),
        "some are textured"
    );
    let d = dir("lines-every-brush");
    // (a few brushes to a project: a project with a layer for each is slow to save)
    let mut bad = Vec::new();
    for chunk in ids.chunks(12) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        s.workspace = crate::state::Workspace::Draw;
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.tick(&mut s, Instant::now());
        let mut drawn = Vec::new();
        for id in chunk {
            e.apply(
                &mut s,
                &crate::state::Action::Other("Layer: new vector layer".into()),
            );
            let layer = e.painter.active_layer();
            assert!(lines_tool::is_line_layer(&e, layer), "{id}: a vector layer");
            e.tick(&mut s, Instant::now());
            s.tool = crate::state::Tool::Brush;
            // (a plain line first: what an eraser, a blender or water works on)
            for (brush, y) in [(brushes::DEFAULT_BRUSH, 84.0), (*id, 80.0)] {
                s.brush_id = brush.into();
                s.set_brush_px(12.0);
                s.colour = [0.1, 0.2, 0.6, 1.0];
                e.tick(&mut s, Instant::now());
                e.down(&s, 60.0, y, 0.8, (0.0, 0.0), 0);
                for k in 1..40 {
                    let x = 60.0 + k as f32 * 5.0;
                    e.moved(x, y + (x / 20.0).sin() * 15.0, 0.8, (0.0, 0.0), k * 8);
                }
                e.up();
                e.tick(&mut s, Instant::now());
            }
            let n = lines_tool::strokes_of(&mut e, layer).len();
            if n != 2 {
                bad.push(format!("{id}: {n} strokes drawn"));
                continue;
            }
            let name = e
                .painter
                .layers()
                .iter()
                .find(|l| l.id == layer)
                .unwrap()
                .props
                .name
                .clone();
            drawn.push((id.to_string(), name));
        }
        let out = d.join(format!("{}.ppstudio", chunk[0]));
        assert!(super::save_to(&mut e, &mut s, &out), "{}", s.project.note);
        let back = Project::open(&out).unwrap();
        let (mut e, _s) = opened(&out);
        for (id, name) in drawn {
            let lines = back
                .manifest
                .layers
                .iter()
                .find(|l| l.name == name)
                .is_some_and(|l| l.lines);
            let layer = e
                .painter
                .layers()
                .iter()
                .find(|l| l.props.name == name)
                .map(|l| l.id);
            let editable = layer.map_or(0, |l| {
                if lines_tool::is_line_layer(&e, l) {
                    lines_tool::strokes_of(&mut e, l).len()
                } else {
                    0
                }
            });
            if !lines || editable != 2 {
                let textured = brushes::texture(&id).for_line().is_some();
                bad.push(format!(
                    "{id} (textured: {textured}): vector layer {lines}, {editable} editable strokes"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{} brushes:\n{}", bad.len(), bad.join("\n"));
}
