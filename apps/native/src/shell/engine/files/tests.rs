//! Opening and saving projects: round trips (pixels, sheet, settings), what's kept of what
//! the native app doesn't edit, unsaved changes, New, recent files, the recovery copy.
//! (The file dialog's part is in `tests/files_flow.rs`: it sets the environment.)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ppstudio::{AudioClip, Cut, Exposure, Layer, Palette, PaletteColour, Project, Scene};

use super::*;
use crate::state::State;

fn dir(name: &str) -> PathBuf {
    let d = crate::paths::test_root().join("files").join(name);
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

/// A drawing: soft dots in a colour, see-through at their edges (as brushes leave them).
fn picture(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut r = seed.wrapping_mul(2_654_435_761).max(1);
    let mut next = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r
    };
    for _ in 0..40 {
        let (cx, cy) = ((next() % w) as i32, (next() % h) as i32);
        let rad = 3 + (next() % 14) as i32;
        let col = [next() as u8, next() as u8, next() as u8];
        for y in (cy - rad).max(0)..(cy + rad).min(h as i32) {
            for x in (cx - rad).max(0)..(cx + rad).min(w as i32) {
                let d = (((x - cx).pow(2) + (y - cy).pow(2)) as f32).sqrt() / rad as f32;
                if d < 1.0 {
                    let a = ((1.0 - d) * 255.0) as u8;
                    let i = ((y as u32 * w + x as u32) * 4) as usize;
                    if px[i + 3] < a {
                        px[i..i + 4].copy_from_slice(&[col[0], col[1], col[2], a]);
                    }
                }
            }
        }
    }
    px
}

fn ex(d: Option<&str>, length: u32) -> Exposure {
    Exposure {
        drawing: d.map(Into::into),
        length,
    }
}

/// A project as the web app writes them: 300 × 170 (not a multiple of 64), three layers
/// (a static background), two scenes (the second's second cut open, as `extra` says),
/// marks, palettes, a sound, line data, a text layer's settings, and a drawing in a cut not
/// opened.
fn web_project(path: &Path) -> Project {
    let (w, h) = (300, 170);
    let mut p = Project::new("Krayumi 0.1.0", "2026-11-01T10:00:00Z", w, h, 12);
    let mut bg = layer(1, "Paper");
    bg.locked = true;
    let mut ink = layer(2, "Ink");
    ink.opacity = 0.75;
    ink.blend = "multiply".into();
    ink.text = Some("{\"words\":\"hi\"}".into());
    let mut col = layer(3, "Colour");
    col.visible = false;
    p.manifest.layers = vec![bg, col, ink];
    for (i, d) in [1, 2, 3, 4, 5, 6, 9].iter().enumerate() {
        p.put_drawing(&format!("D{d}"), &picture(w, h, i as u32 + 1), None)
            .unwrap();
    }
    let audio = p.put_audio(b"RIFF fake sound", "wav").unwrap();
    p.lines.insert("D9".into(), b"line data".to_vec());
    let other = Scene {
        name: "Opening".into(),
        cuts: vec![Cut {
            name: "Cut 1".into(),
            tracks: [(2, vec![ex(Some("D9"), 3)])].into(),
            ..Default::default()
        }],
        audio: vec![AudioClip {
            name: "beat".into(),
            file: audio,
            start: 0,
            gain: 1.0,
            muted: false,
            ..Default::default()
        }],
        ..Default::default()
    };
    let open = Scene {
        name: "Chase".into(),
        cuts: vec![
            Cut {
                name: "Cut 1".into(),
                ..Default::default()
            },
            Cut {
                name: "Cut 2".into(),
                tracks: [
                    (1, vec![ex(Some("D1"), 8)]),
                    (
                        2,
                        vec![
                            ex(Some("D2"), 2),
                            ex(None, 1),
                            ex(Some("D3"), 3),
                            ex(Some("D2"), 2),
                        ],
                    ),
                    (
                        3,
                        vec![ex(Some("D4"), 4), ex(Some("D5"), 4), ex(Some("D6"), 1)],
                    ),
                ]
                .into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    p.manifest.timeline.scenes = vec![other, open];
    p.manifest.timeline.static_layers = vec![1];
    p.manifest.timeline.drawing_kinds = [
        ("D2".into(), "key".into()),
        ("D3".into(), "breakdown".into()),
    ]
    .into();
    p.manifest.timeline.layer_stages = [("2".into(), "clean".into())].into();
    p.manifest.timeline.palettes = vec![
        Palette {
            name: "Fox".into(),
            colours: vec![
                PaletteColour {
                    name: "Fur".into(),
                    hex: "#d2691e".into(),
                },
                PaletteColour {
                    name: "Eye".into(),
                    hex: "#102030".into(),
                },
            ],
        },
        Palette {
            name: "Crow".into(),
            colours: vec![],
        },
    ];
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[1]);
    p.manifest.active_layer = 3;
    p.manifest.extra = serde_json::json!({
        "brushId": "pen", "color": "#d2691e", "size": 9, "scene": 1, "cut": 1, "frame": 5,
        "guides": [1, 2],
    });
    p.strokes = b"[{\"stroke\":1}]".to_vec();
    p.thumbnail = Some(b"old thumbnail".to_vec());
    p.save(path).unwrap();
    p
}

fn engine() -> (Engine, State) {
    let mut s = State::demo();
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    (e, s)
}

/// A layer's name, kind, opacity and cels (drawing, hold, mark).
type SheetRow = (String, char, f32, Vec<(u32, u32, Mark)>);

/// Every drawing on the sheet, its pixels; the composite; the sheet without ids.
#[derive(Debug, PartialEq)]
struct Seen {
    composite: Vec<u8>,
    drawings: BTreeMap<u32, Vec<u8>>,
    sheet: Vec<SheetRow>,
    layers: Vec<crate::state::Layer>,
    frames: u32,
    fps: u32,
}

fn seen(e: &mut Engine, s: &State) -> Seen {
    let _ = e.picture(s);
    e.painter.flush();
    let mut drawings = BTreeMap::new();
    for t in &s.sheet.tracks {
        for d in t.drawings() {
            drawings.insert(d, e.drawing_rgba(d));
        }
    }
    Seen {
        composite: e.painter.rgba().to_vec(),
        drawings,
        sheet: s
            .sheet
            .tracks
            .iter()
            .zip(&s.layers)
            .map(|(t, l)| {
                (
                    l.name.clone(),
                    t.kind,
                    t.opacity,
                    t.cels.iter().map(|c| (c.drawing, c.hold, c.mark)).collect(),
                )
            })
            .collect(),
        layers: s.layers.clone(),
        frames: s.frames,
        fps: s.fps,
    }
}

fn max_diff(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

/// How far two drawings differ where they show (colour under alpha below 16 can't
/// survive premultiplying), and in alpha anywhere.
fn drawing_diff(want: &[u8], got: &[u8]) -> (u8, u8) {
    let colour = want
        .chunks(4)
        .zip(got.chunks(4))
        .filter(|(a, _)| a[3] >= 16)
        .map(|(a, b)| (0..4).map(|k| a[k].abs_diff(b[k])).max().unwrap())
        .max()
        .unwrap_or(0);
    let alpha = want
        .chunks(4)
        .zip(got.chunks(4))
        .map(|(a, b)| a[3].abs_diff(b[3]))
        .max()
        .unwrap_or(0);
    (colour, alpha)
}

#[test]
fn a_web_project_opens_as_it_was_saved() {
    let d = dir("web");
    let path = d.join("chase.ppstudio");
    let p = web_project(&path);
    let (mut e, mut s) = engine();
    let doc = s.doc_id;
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert_eq!(s.doc_id, doc + 1);
    // the size, the cut the file had open, its layers (top first), the frame
    assert_eq!((e.painter.width(), e.painter.height()), (300, 170));
    assert_eq!((s.view.doc_w, s.view.doc_h), (300, 170));
    assert_eq!(s.project.name, "chase");
    assert_eq!(s.project.scene, "Chase");
    assert_eq!(s.cut_name, "Cut 2");
    assert_eq!(s.fps, 12);
    assert_eq!(s.frames, 9, "the cut's longest cel layer");
    assert_eq!(s.frame, 5);
    let names: Vec<&str> = s.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Ink", "Colour", "Paper"]);
    assert_eq!(s.layers[2].kind, 'S');
    assert!(s.layers[2].locked && !s.layers[1].visible);
    assert_eq!(s.active_layer, 1, "the file's active layer (Colour)");
    assert!((s.sheet.tracks[0].opacity - 0.75).abs() < 1e-6);
    let ink: Vec<(u32, u32, Mark)> = s.sheet.tracks[0]
        .cels
        .iter()
        .map(|c| (c.drawing, c.hold, c.mark))
        .collect();
    assert_eq!(
        ink,
        [
            (2, 2, Mark::Key),
            (0, 1, Mark::None),
            (3, 3, Mark::Breakdown),
            (2, 2, Mark::Key)
        ]
    );
    let pl = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == s.sheet.tracks[0].layer)
        .unwrap();
    assert_eq!(pl.props.blend.as_str(), "multiply");
    assert!((pl.props.opacity - 0.75).abs() < 1e-6);
    // every drawing's pixels, within a level (the painter keeps them premultiplied)
    for dr in [1u32, 2, 3, 4, 5, 6] {
        let want = p.drawing(&format!("D{dr}")).unwrap().0;
        let (colour, alpha) = drawing_diff(&want, &e.drawing_rgba(dr));
        assert!(
            colour <= 1 && alpha <= 1,
            "drawing {dr}: {colour} / {alpha}"
        );
    }
    // the palette, colour and size from the file; no demo left
    assert_eq!(s.palette_name, "Fox");
    assert_eq!(s.palette.len(), 2);
    assert_eq!(s.colour_name, "Fur");
    assert_eq!(s.brush_scale, 9.0);
    assert!(s.notes.is_empty(), "the demo's notes are gone");
    assert!(!s.sheet.demo);
    assert!(!s.project.unsaved);
    assert!(
        e.painter.layers().len() == 3,
        "the demo's four layers are gone"
    );
    // drawings elsewhere (the other scene's) don't get their ids taken by new ones
    assert!(e.painter.new_drawing() > 9);
}

/// open → save → open: the same pixels, sheet and settings; and what the native app
/// doesn't edit is kept.
#[test]
fn round_trip_keeps_everything() {
    let d = dir("round");
    let path = d.join("chase.ppstudio");
    let original = web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let before = seen(&mut e, &s);
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    assert_eq!(s.project.path.as_deref(), Some(out.as_path()));
    assert_eq!(s.project.name, "again");
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let after = seen(&mut e2, &s2);
    assert_eq!(before.layers, after.layers);
    assert_eq!(before.sheet, after.sheet);
    assert_eq!((before.frames, before.fps), (after.frames, after.fps));
    assert_eq!(
        before.drawings.keys().collect::<Vec<_>>(),
        after.drawings.keys().collect::<Vec<_>>()
    );
    for (k, v) in &before.drawings {
        assert!(*v == after.drawings[k], "drawing {k} changed");
    }
    assert!(before.composite == after.composite, "the composite changed");
    assert_eq!(s2.palette_name, "Fox");
    assert_eq!(s2.frame, s.frame);

    // the file, read as the web app reads it (all of it, checked)
    let back = Project::open(&out).unwrap();
    let m = &back.manifest;
    let om = &original.manifest;
    assert_eq!(m.created, om.created, "created kept");
    assert_eq!(m.timeline.scenes.len(), 2);
    assert_eq!(
        m.timeline.scenes[0], om.timeline.scenes[0],
        "the other scene, as it was"
    );
    assert_eq!(m.timeline.scenes[1].cuts[0], om.timeline.scenes[1].cuts[0]);
    let (got, want) = (
        &m.timeline.scenes[1].cuts[1].tracks,
        &om.timeline.scenes[1].cuts[1].tracks,
    );
    assert_eq!(
        (&got[&2], &got[&3]),
        (&want[&2], &want[&3]),
        "the open cut's exposures (the file's layer ids, D names, as the web app's)"
    );
    // (a static layer's track as the file had it: it shows its drawing all cut long)
    assert_eq!(got[&1], want[&1]);
    assert_eq!(m.timeline.static_layers, vec![1]);
    assert_eq!(m.timeline.drawing_kinds, om.timeline.drawing_kinds);
    assert_eq!(m.timeline.layer_stages, om.timeline.layer_stages);
    assert_eq!(m.timeline.palettes, om.timeline.palettes);
    assert_eq!(
        m.timeline.frames,
        ppstudio::Timeline::flatten(&m.timeline.scenes, &m.timeline.static_layers)
    );
    let ink = m.layers.iter().find(|l| l.id == 2).unwrap();
    assert_eq!(ink.text.as_deref(), Some("{\"words\":\"hi\"}"), "kept");
    assert_eq!(ink.blend, "multiply");
    assert!((ink.opacity - 0.75).abs() < 1e-6);
    let ids: Vec<u32> = m.layers.iter().map(|l| l.id).collect();
    assert_eq!(ids, [1, 3, 2], "bottom first, the file's ids");
    assert_eq!(m.active_layer, 3);
    assert_eq!(back.audio, original.audio, "the sound, copied over");
    assert_eq!(back.lines, original.lines, "line data, copied over");
    assert_eq!(
        back.strokes, original.strokes,
        "the stroke log, copied over"
    );
    assert!(
        back.thumbnail
            .as_ref()
            .is_some_and(|t| t.starts_with(b"\x89PNG")),
        "a new thumbnail"
    );
    assert_eq!(back.drawing("D9").unwrap(), original.drawing("D9").unwrap());
    assert_eq!(m.extra["scene"], 1);
    assert_eq!(m.extra["cut"], 1);
    assert_eq!(m.extra["color"], "#d2691e");
    // (the guides are the app's own now: written as the current app keeps them)
    assert!(
        m.extra["guides"]["grid"].is_object(),
        "{}",
        m.extra["guides"]
    );
    // every drawing the scenes show is an app drawing ("D<n>") with pixels
    for c in m.timeline.scenes.iter().flat_map(|s| &s.cuts) {
        for t in c.tracks.values() {
            for n in t.iter().filter_map(|x| x.drawing.as_ref()) {
                assert!(
                    n.strip_prefix('D')
                        .is_some_and(|k| k.parse::<u32>().is_ok())
                );
                back.drawing(n).unwrap();
            }
        }
    }
    // saved again unchanged: the same drawings, no tile encoded again
    let third = d.join("third.ppstudio");
    assert!(save_to(&mut e2, &mut s2, &third));
    let t = e2.files.last_save.clone().unwrap();
    assert_eq!(t.new_tiles, 0, "{t:?}");
    assert_eq!(
        Project::open(&third).unwrap().manifest.drawings,
        back.manifest.drawings
    );
}

/// A file with no scenes (one frame of layers, "L<n>" drawings: the web app's stills,
/// simple tools) opens as one cut, and saves as an animation the web app opens.
#[test]
fn a_still_opens_as_one_cut() {
    let d = dir("still");
    let path = d.join("still.ppstudio");
    let mut p = Project::new("x", "2026-01-01T00:00:00Z", 128, 64, 24);
    p.manifest.layers = vec![layer(5, "Base"), layer(7, "Top")];
    p.put_drawing("L5", &picture(128, 64, 3), None).unwrap();
    p.put_drawing("L7", &picture(128, 64, 4), None).unwrap();
    p.manifest.timeline.frames[0].cels = [(5, "L5".into()), (7, "L7".into())].into();
    p.save(&path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert_eq!(s.layers.len(), 2);
    assert_eq!(s.frames, 1);
    let top = s.sheet.tracks[0].drawing_at(0);
    assert!(top != 0);
    let (c, a) = drawing_diff(&p.drawing("L7").unwrap().0, &e.drawing_rgba(top));
    assert!(c <= 1 && a <= 1);
    let out = d.join("out.ppstudio");
    assert!(save_to(&mut e, &mut s, &out));
    let back = Project::open(&out).unwrap();
    // (saved with one scene, as the current app saves a project that had none)
    assert_eq!(back.manifest.timeline.scenes.len(), 1);
    assert_eq!(back.manifest.drawings.len(), 2);
    assert!(back.manifest.drawings.keys().all(|k| k.starts_with('D')));
    // and opens as it was
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let top2 = s2.sheet.tracks[0].drawing_at(0);
    let (c, a) = drawing_diff(&p.drawing("L7").unwrap().0, &e2.drawing_rgba(top2));
    assert!(c <= 1 && a <= 1);
}

#[test]
fn a_damaged_file_changes_nothing() {
    let d = dir("bad");
    let path = d.join("bad.ppstudio");
    std::fs::write(&path, b"not a project").unwrap();
    let (mut e, mut s) = engine();
    let layers = s.layers.clone();
    assert!(!open_path(&mut e, &mut s, &path));
    assert!(
        s.project.note.starts_with("Couldn’t open bad"),
        "{}",
        s.project.note
    );
    assert_eq!(s.layers, layers);
    assert_eq!(s.project.name, "Ember");
    assert!(s.project.subtitle(&s.cut_name).starts_with("Couldn’t open"));
}

/// The tiles changed since the last save made out while the window rests (see
/// `save::settle_tiles`): ticks until there's nothing left to.
fn settled(e: &mut Engine, s: &mut State) {
    for _ in 0..1000 {
        if !super::settle_due(e, s) {
            return;
        }
        e.tick(s, Instant::now());
    }
    panic!("still settling tiles");
}

fn stroke(e: &mut Engine, s: &State, x: f32, y: f32) {
    e.down(s, x, y, 0.9, (0.0, 0.0), 0);
    for i in 1..30 {
        e.moved(x + i as f32 * 2.0, y + 2.0, 0.9, (0.0, 0.0), i * 4);
    }
    e.up();
}

/// Painting or editing the sheet leaves changes unsaved; saving saves them (only the
/// changed tiles encoded).
#[test]
fn edits_are_unsaved_until_saved() {
    let d = dir("unsaved");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    assert!(!s.project.unsaved);
    assert_eq!(s.project.subtitle(&s.cut_name), "Chase · Cut 2 · saved");
    // a stroke on Ink at frame 0 (drawing 2)
    s.active_layer = 0;
    s.frame = 0;
    s.tool = crate::state::Tool::Brush;
    s.set_brush_px(6.0);
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    stroke(&mut e, &s, 10.0, 10.0);
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved, "a stroke is an unsaved change");
    assert!(s.project.subtitle(&s.cut_name).ends_with("unsaved"));
    let painted = e.drawing_rgba(2);
    assert!(save_to(&mut e, &mut s, &path));
    assert!(!s.project.unsaved);
    let t = e.files.last_save.clone().unwrap();
    assert!((1..=2).contains(&t.new_tiles), "the stroke's tiles: {t:?}");
    let back = Project::open(&path).unwrap();
    let (c, a) = drawing_diff(&back.drawing("D2").unwrap().0, &painted);
    assert!(c <= 1 && a <= 1, "the stroke saved");
    // an undo back past the save: unsaved again
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    assert!(save_to(&mut e, &mut s, &path));
    // a sheet edit (a hold) is one too, and a layer's eye
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved, "a hold changed");
    assert!(save_to(&mut e, &mut s, &path));
    s.layers[2].visible = false;
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved, "a layer hidden");
    assert!(save_to(&mut e, &mut s, &path));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &path));
    assert!(!s2.layers[2].visible);
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 3);
    // a new layer and a new drawing on it survive too
    e.apply(&mut s, &Action::NewLayer);
    e.tick(&mut s, Instant::now());
    s.frame = 0;
    e.apply(&mut s, &Action::NewDrawing);
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    stroke(&mut e, &s, 100.0, 100.0);
    e.tick(&mut s, Instant::now());
    let nd = s.sheet.tracks[s.active_layer].drawing_at(s.frame);
    assert!(nd > 9, "a new drawing: {nd}");
    let px = e.drawing_rgba(nd);
    assert!(px.chunks(4).any(|p| p[3] > 0));
    assert!(save_to(&mut e, &mut s, &path));
    let (mut e3, mut s3) = engine();
    assert!(open_path(&mut e3, &mut s3, &path));
    assert_eq!(s3.layers.len(), 4);
    // (painted here: a level off at most where the paint is faint, as the file quantises)
    let (c, a) = drawing_diff(&px, &e3.drawing_rgba(nd));
    assert!(c <= 1 && a <= 1, "{c} {a}");
    let back = Project::open(&path).unwrap();
    assert_eq!(back.manifest.layers.len(), 4);
    assert!(back.manifest.layers.iter().any(|l| l.id == 4), "a new id");
}

/// New: one empty layer at 1920 × 1080, 24 fps; with unsaved changes it asks first.
#[test]
fn new_asks_first_when_unsaved() {
    let (mut e, mut s) = engine();
    let first_doc = s.doc_id;
    // the demo has nothing unsaved: New at once
    assert!(e.apply(&mut s, &Action::File(NEW.into())));
    assert!(s.project.asking.is_none());
    assert_eq!(s.project.name, "Untitled");
    assert_eq!((e.painter.width(), e.painter.height()), (1920, 1080));
    assert_eq!(s.layers.len(), 1);
    assert_eq!(e.painter.layers().len(), 1);
    assert_eq!(s.sheet.tracks[0].cels, vec![Cel::new(0, 1, Mark::None)]);
    assert_eq!((s.frames, s.fps), (1, 24));
    assert!(s.notes.is_empty() && !s.sheet.demo);
    assert_eq!(s.doc_id, first_doc + 1);
    // paint: unsaved; New asks
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    s.tool = crate::state::Tool::Brush;
    stroke(&mut e, &s, 50.0, 50.0);
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    e.apply(&mut s, &Action::File(NEW.into()));
    assert_eq!(
        s.project.asking.as_ref().map(|q| q.title.as_str()),
        Some("Save the changes to Untitled first?")
    );
    // Cancel: nothing happens
    e.apply(&mut s, &Action::File(CONFIRM_CANCEL.into()));
    assert!(s.project.asking.is_none() && s.project.unsaved);
    let d = s.sheet.tracks[0].drawing_at(0);
    assert!(e.drawing_rgba(d).chunks(4).any(|p| p[3] > 0));
    // Don't save: a new one
    e.apply(&mut s, &Action::File(NEW.into()));
    e.apply(&mut s, &Action::File(CONFIRM_DISCARD.into()));
    assert!(s.project.asking.is_none() && !s.project.unsaved);
    assert_eq!(s.sheet.tracks[0].drawing_at(0), 0, "empty again");
    assert_eq!(s.doc_id, first_doc + 2);
}

/// "Save first?" → Save, on a project with a file: saved, then the other one opened.
#[test]
fn save_first_saves_then_opens() {
    let d = dir("savefirst");
    let a = d.join("a.ppstudio");
    let b = d.join("b.ppstudio");
    web_project(&a);
    web_project(&b);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &a));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 1s".into()));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    let recent = format!("{OPEN_RECENT}{}", b.display());
    e.apply(&mut s, &Action::File(recent));
    assert!(s.project.asking.is_some());
    e.apply(&mut s, &Action::File(CONFIRM_SAVE.into()));
    assert!(s.project.saving, "saving…");
    assert!(s.project.subtitle(&s.cut_name).ends_with("saving…"));
    wait_for_save(&mut e, &mut s);
    assert_eq!(s.project.name, "b");
    assert!(!s.project.unsaved);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &a));
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 1, "a was saved first");
}

#[test]
fn recent_files_newest_first_fifty_at_most() {
    let d = dir("recent");
    let mut last = Vec::new();
    for i in 0..recent::MAX + 2 {
        let p = d.join(format!("p{i}.ppstudio"));
        std::fs::write(&p, b"x").unwrap();
        last = recent::add(&p);
    }
    // (fifty at most: files other checks made and removed meanwhile aren't listed, so
    // there may be fewer)
    assert!(last.len() <= recent::MAX, "{}", last.len());
    assert!(
        last.iter().filter(|x| x.starts_with(&d)).count() <= recent::MAX,
        "ours capped too"
    );
    let newest = format!("p{}.ppstudio", recent::MAX + 1);
    let next = format!("p{}.ppstudio", recent::MAX);
    // (other checks add files too, in parallel: just that ours are there, in order)
    assert!(last.iter().any(|x| x.ends_with(&newest)));
    let at = |v: &[PathBuf], n: &str| v.iter().position(|x| x.ends_with(n));
    assert!(at(&last, &newest) < at(&last, &next));
    let p = d.join("p5.ppstudio");
    let v = recent::add(&p);
    assert!(v[0].ends_with("p5.ppstudio"));
    assert_eq!(v.iter().filter(|x| x.ends_with("p5.ppstudio")).count(), 1);
    assert!(recent::load().iter().any(|x| x.ends_with("p5.ppstudio")));
    // a file gone isn't listed
    std::fs::remove_file(&p).unwrap();
    assert!(!recent::load().iter().any(|x| x.ends_with("p5.ppstudio")));
    assert!(recent::config_dir().join("recent").is_file());
}

/// 20 s after an unsaved change (Settings' default), a recovery copy (not over the
/// project's file) that opens as the project with the change; saving lets it go. Nothing
/// new since the last copy: none written; Settings' "never": none at all.
#[test]
fn a_recovery_copy_every_twenty_seconds() {
    let d = dir("recovery");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let before = std::fs::read(&path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    settled(&mut e, &mut s);
    let at = next_tick_at(&e, &s).unwrap();
    assert!(at > Instant::now() + Duration::from_secs(18), "not yet");
    assert!(at < Instant::now() + Duration::from_secs(21));
    e.tick(&mut s, at + Duration::from_millis(1));
    wait_for_save(&mut e, &mut s);
    let rec = s.project.recovery.clone().expect("a recovery copy");
    let written = std::fs::metadata(&rec).unwrap().modified().unwrap();
    // nothing changed since: the next time comes, and no copy is written
    std::thread::sleep(Duration::from_millis(20));
    let at = next_tick_at(&e, &s).unwrap();
    e.tick(&mut s, at + Duration::from_millis(1));
    wait_for_save(&mut e, &mut s);
    assert_eq!(
        std::fs::metadata(&rec).unwrap().modified().unwrap(),
        written
    );
    assert!(s.project.unsaved, "a recovery copy isn't a save");
    assert!(rec.starts_with(recent::state_dir().join("recovery")));
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the project's file untouched"
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &rec));
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 3, "the change is in it");
    // (the next recovery copy, not anything else due: a slow machine may have other work
    // waiting)
    // (10 s of slack: opening the copy above may take seconds on a busy machine)
    assert!(super::autosave_at(&e, &s).unwrap() > Instant::now() + Duration::from_secs(10));
    assert!(save_to(&mut e, &mut s, &path));
    assert!(!rec.exists(), "saved: the recovery copy goes");
    // never (Settings): no copy, nothing to wake for
    s.settings.autosave_seconds = 0;
    e.apply(&mut s, &Action::Other("Hold on 2s".into()));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    assert!(next_tick_at(&e, &s).is_none_or(|t| t > Instant::now() + Duration::from_secs(3600)));
    e.tick(&mut s, Instant::now() + Duration::from_secs(600));
    wait_for_save(&mut e, &mut s);
    assert!(s.project.recovery.is_none());
}

/// Each save keeps the file it replaces (Settings: how many); a version opens as the
/// project, its changes unsaved, and saving it keeps the one it replaces in turn.
#[test]
fn versions_kept_listed_and_opened() {
    let d = dir("versions");
    recent::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.join("home")));
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    for hold in [2, 3, 1] {
        e.apply(&mut s, &Action::Other(format!("Hold on {hold}s")));
        e.tick(&mut s, Instant::now());
        e.apply(&mut s, &Action::File(SAVE.into()));
        wait_for_save(&mut e, &mut s);
        assert!(!s.project.unsaved);
    }
    let v = versions::list(&path);
    assert_eq!(v.len(), 3, "the web's file, then holds 2 and 3");
    assert_eq!(s.sheet.tracks[0].cels[0].hold, 1);
    assert!(v.iter().all(|x| x.size.is_some()));
    // the newest version is the save before the last: hold 3
    e.apply(&mut s, &Action::File(VERSIONS.into()));
    assert!(s.project.versions_open);
    let listed = s.project.versions_loading.as_ref().unwrap().wait();
    assert_eq!(listed.len(), 3);
    let oldest = listed[2].path.clone();
    e.apply(
        &mut s,
        &Action::File(format!(
            "{OPEN_VERSION}{}",
            listed[0].path.to_string_lossy()
        )),
    );
    assert_eq!(s.project.path.as_deref(), Some(path.as_path()));
    assert_eq!(s.project.name, "chase");
    assert!(
        s.project.unsaved,
        "a version opens with its changes unsaved"
    );
    assert_eq!(s.sheet.tracks[0].cels[0].hold, 3);
    // only so many kept
    s.settings.versions_kept = 2;
    e.apply(&mut s, &Action::File(SAVE.into()));
    wait_for_save(&mut e, &mut s);
    let v = versions::list(&path);
    assert_eq!(v.len(), 2);
    assert!(!oldest.exists());
    assert!(!Project::open(&path).unwrap().manifest.layers.is_empty());
    recent::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

/// Settings' "Ask Save first?" off: New with unsaved changes asks nothing, and the changes
/// are kept in a recovery copy, offered at the next start.
#[test]
fn not_asking_keeps_a_recovery_copy() {
    let d = dir("no-ask");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.settings.ask_to_save = false;
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    let copy = recovery_path(&s);
    e.apply(&mut s, &Action::File(NEW.into()));
    assert!(s.project.asking.is_none(), "nothing asked");
    assert_eq!(s.project.name, "Untitled");
    assert!(copy.is_file(), "the changes kept");
    assert_eq!(recovery::of(&copy).as_deref(), Some(path.as_path()));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &copy));
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 3);
}

#[test]
fn a_file_given_at_startup_opens() {
    let d = dir("startup");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let mut s = State::demo();
    s.project.startup = Some(path.clone());
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.project.name, "chase");
    assert_eq!((e.painter.width(), e.painter.height()), (300, 170));
    assert!(
        s.project
            .recent
            .first()
            .is_some_and(|p| p.ends_with("chase.ppstudio"))
    );
}

/// Only the drawings wanted now are in the painter (showing, onion skin, undo); the rest
/// are kept compressed, come back when shown, and save as they were; an undo on another
/// frame still works, and a drawing put away after a change keeps it exactly.
#[test]
fn drawings_not_showing_stay_out_of_the_painter() {
    let d = dir("store");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    s.onion = false;
    s.frame = 0;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    let resident = |e: &Engine| {
        let mut v: Vec<u32> = (1..=9).filter(|d| e.painter.has_drawing(*d)).collect();
        v.sort();
        v
    };
    // what frames f - 3 to f + 5 show (frames around are brought in ahead, as far as they
    // fit: all of these, here)
    let near = |s: &State, f: u32| -> Vec<u32> {
        let n = s.frames as i64;
        let mut v: Vec<u32> = [0i64, 1, -1, 2, -2, 3, -3, 4, 5]
            .iter()
            .map(|k| (f as i64 + k).rem_euclid(n) as u32)
            .collect::<Vec<u32>>()
            .iter()
            .flat_map(|&g| s.sheet.tracks.iter().map(move |t| t.drawing_at(g)))
            .filter(|d| *d != 0)
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let first = seen(&mut e, &s);
    for f in 0..s.frames {
        s.frame = f;
        e.tick(&mut s, Instant::now());
        let _ = e.picture(&s);
        // (what isn't wanted is put away after a pause)
        e.tick(&mut s, Instant::now() + Duration::from_millis(100));
        let showing: Vec<u32> = s
            .sheet
            .tracks
            .iter()
            .map(|t| t.drawing_at(f))
            .filter(|d| *d != 0)
            .collect();
        let held = resident(&e);
        for dd in &showing {
            assert!(held.contains(dd), "frame {f}: {dd} showing");
        }
        // (what the frame before had near stays until the drawings showing change)
        let mut ok = near(&s, f);
        ok.extend(near(&s, f.saturating_sub(1)));
        assert!(
            held.iter().all(|d| ok.contains(d)),
            "frame {f}: {held:?}, only {ok:?}"
        );
    }
    // (and ahead: the next frame's, decoded on another thread, arrive)
    s.frame = 0;
    e.tick(&mut s, Instant::now());
    let t = Instant::now();
    while !near(&s, 0).iter().all(|d| e.painter.has_drawing(*d)) {
        assert!(t.elapsed() < Duration::from_secs(5), "brought in ahead");
        std::thread::sleep(Duration::from_millis(2));
        e.tick(&mut s, Instant::now());
    }
    assert_eq!(resident(&e), near(&s, 0));
    // the onion skin's neighbours come in too
    s.onion = true;
    s.active_layer = 0;
    s.frame = 3;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    for x in super::super::frames::onion_entries(&s).chunks(3) {
        assert!(e.painter.has_drawing(x[0]), "onion {}", x[0]);
    }
    s.onion = false;
    // a stroke on frame 0 (Ink's drawing 2), then away: an undo there still works
    s.frame = 0;
    s.tool = crate::state::Tool::Brush;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    let before = e.drawing_rgba(2);
    stroke(&mut e, &s, 30.0, 30.0);
    e.tick(&mut s, Instant::now());
    let painted = e.drawing_rgba(2);
    assert_ne!(before, painted);
    s.frame = 4;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    e.tick(&mut s, Instant::now() + Duration::from_millis(100));
    assert!(e.painter.has_drawing(2), "undo still changes it: kept");
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(e.drawing_rgba(2), before, "undone on another frame");
    e.apply(&mut s, &Action::Redo);
    e.tick(&mut s, Instant::now());
    assert_eq!(e.drawing_rgba(2), painted);
    // the history let go: the changed drawing is put away, as it is (no rounding), once
    // far enough (Ink's drawing 3 held 18 frames longer: frame 12 is far from drawing 2)
    s.frame = 3;
    for _ in 0..18 {
        e.apply(&mut s, &Action::Other("Insert frame".into()));
    }
    e.painter.clear_history();
    s.frame = 12;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    e.tick(&mut s, Instant::now() + Duration::from_millis(100));
    assert!(!e.painter.has_drawing(2), "put away");
    assert!(matches!(
        e.frames.store.drawings.get(&2).map(|k| &**k),
        Some(super::super::frames::store::Kept::Raw(_))
    ));
    for _ in 0..3 {
        for f in [0, 12] {
            s.frame = f;
            e.tick(&mut s, Instant::now());
            let _ = e.picture(&s);
            e.tick(&mut s, Instant::now() + Duration::from_millis(100));
        }
    }
    assert_eq!(
        e.drawing_rgba(2),
        painted,
        "back and forth: exactly the same"
    );
    // saved: every drawing, the changed one as it is, the others as the file had them
    let out = d.join("out.ppstudio");
    assert!(save_to(&mut e, &mut s, &out));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out));
    let after = seen(&mut e2, &s2);
    for (k, v) in &first.drawings {
        if *k == 2 {
            let (c, a) = drawing_diff(&painted, &after.drawings[k]);
            assert!(c <= 1 && a <= 1);
        } else {
            assert!(*v == after.drawings[k], "drawing {k}");
        }
    }
    // thumbnails: every drawing has one (those kept out of the painter made on other threads)
    let all = |s: &State| {
        s.sheet
            .tracks
            .iter()
            .all(|t| t.drawings().iter().all(|d| s.sheet.thumbs.contains_key(d)))
    };
    let t0 = Instant::now();
    while !all(&s2) && t0.elapsed() < Duration::from_secs(10) {
        e2.tick(&mut s2, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    for t in &s2.sheet.tracks {
        for dd in t.drawings() {
            assert!(s2.sheet.thumbs.contains_key(&dd), "thumbnail {dd}");
        }
    }
}

/// Past Settings' memory for frames a drawing put away goes to disk (`Kept::Disk`): saved,
/// the project opens with its pixels as painted; a cut copied shares it; its file gone, a
/// save stops rather than write the project without it; let go, its file goes.
#[test]
fn drawings_put_on_disk_save_and_open_as_they_were() {
    use super::super::frames::store::Kept;
    let d = dir("spill");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    s.onion = false;
    s.active_layer = 0;
    s.frame = 0;
    s.tool = crate::state::Tool::Brush;
    e.tick(&mut s, Instant::now());
    let first = seen(&mut e, &s);
    s.frame = 0;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    stroke(&mut e, &s, 30.0, 30.0);
    e.tick(&mut s, Instant::now());
    let painted = e.drawing_rgba(2);
    assert_ne!(painted, first.drawings[&2], "painted");
    // far from frame 0, the history let go: drawing 2 is put away, the painter's pixels
    s.frame = 3;
    for _ in 0..18 {
        e.apply(&mut s, &Action::Other("Insert frame".into()));
    }
    e.painter.clear_history();
    s.frame = 12;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    e.tick(&mut s, Instant::now() + Duration::from_millis(100));
    assert!(!e.painter.has_drawing(2), "put away");
    assert!(matches!(
        e.frames.store.drawings.get(&2).map(|k| &**k),
        Some(Kept::Raw(_))
    ));
    // past the memory (none here): to disk, in a folder that isn't there yet
    let frames_dir = d.join("frames").join("not-yet");
    assert!(e.frames.store.spill(0, &frames_dir, &[]) >= 1);
    assert!(matches!(
        e.frames.store.drawings.get(&2).map(|k| &**k),
        Some(Kept::Disk(_))
    ));
    let files = || std::fs::read_dir(&frames_dir).map_or(0, |l| l.count());
    assert!(files() >= 1, "a file each");
    // saved and opened again: as painted, the others as the file had them
    let out = d.join("out.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "saved");
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out));
    let after = seen(&mut e2, &s2);
    for (k, v) in &first.drawings {
        if *k == 2 {
            let (c, a) = drawing_diff(&painted, &after.drawings[k]);
            assert!(c <= 1 && a <= 1, "drawing 2 off by {c}, {a}");
        } else {
            assert!(*v == after.drawings[k], "drawing {k}");
        }
    }
    // a second save (what the first made of each tile reused) writes the same pixels
    let out2 = d.join("out2.ppstudio");
    assert!(save_to(&mut e, &mut s, &out2));
    let (mut e3, mut s3) = engine();
    assert!(open_path(&mut e3, &mut s3, &out2));
    assert_eq!(seen(&mut e3, &s3).drawings, after.drawings, "saved again");
    // its file gone (cleaned away under it): the save stops, the file kept as it was
    let was = std::fs::read(&out).unwrap();
    for f in std::fs::read_dir(&frames_dir).unwrap() {
        std::fs::remove_file(f.unwrap().path()).unwrap();
    }
    assert!(
        !save_to(&mut e, &mut s, &out),
        "not saved without drawing 2"
    );
    assert_eq!(
        std::fs::read(&out).unwrap(),
        was,
        "the saved file untouched"
    );
    drop((e, e2, e3));
    // let go (the project closed): its files go
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &out));
    let _ = seen(&mut e, &s);
    s.frame = 12;
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    e.tick(&mut s, Instant::now() + Duration::from_millis(100));
    let painted_back = e.drawing_rgba(2);
    s.frame = 12;
    e.tick(&mut s, Instant::now());
    e.tick(&mut s, Instant::now() + Duration::from_millis(100));
    e.frames.store.spill(0, &frames_dir, &[]);
    assert_eq!(e.drawing_rgba(2), painted_back, "back from disk as it went");
    drop(e);
    assert_eq!(files(), 0, "files gone with the drawings");
    let _ = std::fs::remove_dir_all(&d);
}

/// Quit: at once with nothing unsaved; else "Save first?": Cancel stays, Don't save quits,
/// Save quits once the file is written.
#[test]
fn quitting_asks_to_save_first() {
    let d = dir("quit");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    assert!(e.apply(&mut s, &Action::File(QUIT.into())));
    assert!(s.quit_now, "nothing unsaved: quits");
    s.quit_now = false;
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    quit_requested(&mut e, &mut s);
    let q = s.project.asking.clone().expect("asks");
    assert_eq!(q.title, "Save the changes to chase before quitting?");
    assert!(!s.quit_now);
    e.apply(&mut s, &Action::File(CONFIRM_CANCEL.into()));
    assert!(!s.quit_now && s.project.asking.is_none(), "Cancel stays");
    quit_requested(&mut e, &mut s);
    e.apply(&mut s, &Action::File(CONFIRM_SAVE.into()));
    assert!(!s.quit_now, "not until it's written");
    wait_for_save(&mut e, &mut s);
    assert!(s.quit_now, "written: quits");
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &path));
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 3, "saved before quitting");
    s.quit_now = false;
    e.apply(&mut s, &Action::Other("Hold on 1s".into()));
    e.tick(&mut s, Instant::now());
    quit_requested(&mut e, &mut s);
    e.apply(&mut s, &Action::File(CONFIRM_DISCARD.into()));
    assert!(s.quit_now, "Don't save: quits");
}

/// A save asked for while one is written waits for it; the window's part is short.
#[test]
fn saves_are_written_on_another_thread() {
    let d = dir("background");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.apply(&mut s, &Action::File(SAVE.into()));
    assert!(s.project.saving);
    e.apply(&mut s, &Action::Other("Hold on 1s".into()));
    e.apply(&mut s, &Action::File(SAVE.into()));
    let t = Instant::now();
    while s.project.saving || e.files.saving.is_some() {
        e.tick(&mut s, Instant::now());
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
    e.tick(&mut s, Instant::now());
    assert!(!s.project.unsaved, "the second save took the second change");
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &path));
    assert_eq!(s2.sheet.tracks[0].cels[0].hold, 1);
    // a change made while a save is written stays unsaved
    e.apply(&mut s, &Action::Other("Hold on 2s".into()));
    e.apply(&mut s, &Action::File(SAVE.into()));
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    wait_for_save(&mut e, &mut s);
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved, "changed after the save started");
}

/// At start, a recovery copy newer than its file is offered: opened, it's the project with
/// its changes unsaved (a save goes to the project's file); discarded, it goes.
#[test]
fn a_recovery_copy_is_offered_at_start() {
    OFFER_RECOVERY.with(|o| o.set(true));
    let d = dir("offer");
    recent::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.join("home")));
    let path = d.join("offered.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    settled(&mut e, &mut s);
    let at = next_tick_at(&e, &s).unwrap();
    e.tick(&mut s, at + Duration::from_millis(1));
    wait_for_save(&mut e, &mut s);
    let rec = s.project.recovery.clone().unwrap();
    // the app starts again (the old one closed without saving)
    drop(e);
    let (mut e, mut s) = engine();
    let q = s.project.asking.clone().expect("offered");
    assert_eq!(q.title, "Recover your unsaved changes to offered?");
    e.apply(&mut s, &Action::File(RECOVER_OPEN.into()));
    assert_eq!(s.project.path.as_deref(), Some(path.as_path()));
    assert_eq!(s.project.name, "offered");
    assert!(s.project.unsaved);
    assert_eq!(s.sheet.tracks[0].cels[0].hold, 3, "the changes are back");
    assert!(save_to(&mut e, &mut s, &path));
    assert!(!rec.exists(), "saved: the copy goes");
    let (_e, s) = engine();
    assert!(s.project.asking.is_none(), "nothing more to offer");
    OFFER_RECOVERY.with(|o| o.set(false));
    recent::TEST_HOME.with(|h| *h.borrow_mut() = None);
}

/// Open and save times for the baseline's projects (`tools/baseline/fixtures.py` into
/// `PP_FIXTURES`), their round trips, and PNGs of what opened into `PP_SAVE`.
#[test]
#[ignore = "PP_FIXTURES=dir cargo test --release -p krayumi-native -- --ignored fixtures --nocapture"]
fn fixtures_open_save_and_round_trip() {
    let Ok(dir_s) = std::env::var("PP_FIXTURES") else {
        return;
    };
    let fixtures = PathBuf::from(dir_s);
    let out = std::env::var("PP_SAVE").ok().map(PathBuf::from);
    for name in ["empty", "layers20-4k", "drawings500"] {
        let path = fixtures.join(format!("{name}.ppstudio"));
        let (mut e, mut s) = engine();
        let mut opens = Vec::new();
        for _ in 0..3 {
            let t = Instant::now();
            assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
            opens.push((t.elapsed().as_secs_f64() * 1e3).round());
        }
        let ot = e.files.last_open.clone().unwrap();
        let t = Instant::now();
        let _ = e.picture(&s);
        let first_picture = t.elapsed().as_secs_f64() * 1e3;
        // scrubbing at 165 Hz (a frame change each refresh, 6 ms apart): each frame in
        // turn, both ways; then jumps anywhere. A change: the tick and the picture; and of
        // that, bringing drawings back from the store
        for _ in 0..600 {
            e.tick(&mut s, Instant::now());
        }
        let p95 = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            let at = |q: usize| v[(v.len() * q / 100).min(v.len() - 1)];
            (at(50), at(95), at(99))
        };
        let scrub = |e: &mut Engine, s: &mut State, order: Vec<u32>| {
            let (mut all, mut back) = (Vec::new(), Vec::new());
            for f in order {
                // (what arrived meanwhile: the loop ticks between frames)
                e.tick(s, Instant::now());
                let start = Instant::now();
                s.frame = f;
                let ds: Vec<u32> = s.sheet.tracks.iter().map(|t| t.drawing_at(f)).collect();
                let t = Instant::now();
                super::super::frames::load_drawings(e, &ds);
                back.push(t.elapsed().as_secs_f64() * 1e3);
                e.tick(s, Instant::now());
                let _ = e.picture(s);
                all.push(start.elapsed().as_secs_f64() * 1e3);
                if let Some(rest) = Duration::from_micros(6060).checked_sub(start.elapsed()) {
                    std::thread::sleep(rest);
                }
                e.tick(s, Instant::now());
            }
            (p95(&mut all), p95(&mut back))
        };
        let n = s.frames;
        let seq = scrub(&mut e, &mut s, (0..n).chain((0..n).rev()).collect());
        let jumps = scrub(&mut e, &mut s, (0..n).map(|k| (k * 7919 + 3) % n).collect());
        eprintln!(
            "{name}: scrubbing at 165 Hz, frame change p50/p95/p99 (of which bringing drawings \
             back): frame by frame {:.1?} ms ({:.1?}), jumps {:.1?} ms ({:.1?})",
            seq.0, seq.1, jumps.0, jumps.1
        );
        let resident = e
            .painter
            .layers()
            .iter()
            .filter(|l| e.painter.layer_drawing(l.id) != 0)
            .count()
            + e.painter.kept_drawings().len();
        eprintln!(
            "{name}: the painter holds {resident} drawings, the store {} KB compressed",
            e.frames.store.bytes() / 1024
        );
        let saved = fixtures.join(format!("{name}.native.ppstudio"));
        let t = Instant::now();
        assert!(save_to(&mut e, &mut s, &saved), "{}", s.project.note);
        let first_save = t.elapsed().as_secs_f64() * 1e3;
        let st1 = e.files.last_save.clone().unwrap();
        // a stroke, saved again as the interface saves: the window's longest wait (Save
        // asked, then each tick until it's written)
        s.tool = crate::state::Tool::Brush;
        let _ = e.picture(&s);
        stroke(&mut e, &s, 200.0, 200.0);
        e.tick(&mut s, Instant::now());
        let t = Instant::now();
        e.apply(&mut s, &Action::File(SAVE.into()));
        let mut longest = t.elapsed().as_secs_f64() * 1e3;
        while e.files.saving.is_some() {
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            let _ = e.picture(&s);
            longest = longest.max(t.elapsed().as_secs_f64() * 1e3);
            std::thread::sleep(Duration::from_millis(1));
        }
        let st2 = e.files.last_save.clone().unwrap();
        let resave = st2.window_ms + st2.write_ms;
        eprintln!("{name}: saving, the window's longest wait {longest:.1} ms");
        // (what's open now, the stroke in it, against what the file opens as)
        let before = seen(&mut e, &s);
        let (mut e2, mut s2) = engine();
        let t = Instant::now();
        assert!(open_path(&mut e2, &mut s2, &saved));
        let reopen = t.elapsed().as_secs_f64() * 1e3;
        eprintln!("{name} reopened: {:?}", e2.files.last_open);
        let after = seen(&mut e2, &s2);
        let same_drawings = before.drawings == after.drawings;
        let worst = before
            .drawings
            .iter()
            .map(|(d, px)| drawing_diff(px, &after.drawings[d]))
            .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        let composite = max_diff(&before.composite, &after.composite);
        let same = before.sheet == after.sheet && before.layers == after.layers;
        Project::open(&saved).unwrap();
        if let Some(o) = &out {
            let (w, h) = (e2.painter.width(), e2.painter.height());
            let f = std::fs::File::create(o.join(format!("{name}-reopened.png"))).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&after.composite)
                .unwrap();
        }
        eprintln!(
            "{name}: open {opens:?} ms (read {:.1}, tiles {:.1} [{} tiles], painter {:.1}, \
             setup {:.1}, old one dropped {:.1}); first picture {first_picture:.1} ms; save {first_save:.0} ms \
             {st1:?}; after a stroke {resave:.0} ms {st2:?}; reopen {reopen:.0} ms; round \
             trip: drawings identical {same_drawings} (worst colour/alpha {worst:?}), composite \
             within {composite}, sheet and layers identical {same}; {} drawings, {} layers, \
             file {} KB",
            ot.read_ms,
            ot.tiles_ms,
            ot.tiles,
            ot.painter_ms,
            ot.setup_ms,
            ot.rest_ms,
            before.drawings.len(),
            before.layers.len(),
            std::fs::metadata(&saved).unwrap().len() / 1024
        );
        assert!(
            same && worst.0 <= 1 && worst.1 <= 1,
            "{name}: the round trip changed something"
        );
    }
}

/// A file with more layers than the painter holds opens with as many as it holds, and says
/// how many weren't opened.
#[test]
fn too_many_layers_are_said() {
    let d = dir("many-layers");
    let path = d.join("many.ppstudio");
    let mut p = Project::new("Krayumi 0.1.0", "2026-11-28T10:00:00Z", 64, 64, 24);
    let n = brush::MAX_LAYERS as u32 + 2;
    p.manifest.layers = (1..=n).map(|i| layer(i, &format!("L{i}"))).collect();
    p.save(&path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert!(
        s.project
            .note
            .starts_with(&format!("2 of its {n} layers weren't opened")),
        "{}",
        s.project.note
    );
    assert_eq!(s.project.subtitle("Cut 1"), s.project.note);
}

/// S18-T36: a 200-layer project opens with every layer (no more 32), each with its
/// drawing, a stroke on the top one paints, and new layers stop at the memory budget.
#[test]
fn two_hundred_layers_open_whole_and_paint() {
    let d = dir("200-layers");
    let path = d.join("many.ppstudio");
    let (w, h) = (256, 192);
    let mut p = Project::new("Krayumi 0.1.0", "2026-12-08T10:00:00Z", w, h, 24);
    let n = 200u32;
    p.manifest.layers = (1..=n).map(|i| layer(i, &format!("L{i}"))).collect();
    // a dot of paint on every layer, each in its own place
    let mut frame = ppstudio::Frame {
        cels: Default::default(),
        hold: 1,
    };
    for i in 1..=n {
        let mut px = vec![0u8; (w * h * 4) as usize];
        let (x, y) = ((i * 7) % (w - 2), (i * 13) % (h - 2));
        let k = ((y * w + x) * 4) as usize;
        px[k..k + 4].copy_from_slice(&[200, 30, 30, 255]);
        p.put_drawing(&format!("D{i}"), &px, None).unwrap();
        frame.cels.insert(i, format!("D{i}"));
    }
    p.manifest.timeline.frames = vec![frame];
    p.save(&path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert_eq!(e.painter.layers().len(), n as usize, "every layer");
    assert_eq!(s.layers.len(), n as usize);
    assert!(
        s.project.note.is_empty(),
        "nothing left out: {}",
        s.project.note
    );
    // every layer's dot is there
    let painted = e
        .painter
        .layers()
        .iter()
        .filter(|l| e.painter.layer_rgba(l.id).chunks(4).any(|c| c[3] > 0))
        .count();
    assert_eq!(painted, n as usize);
    // a stroke on the top layer, in reasonable time
    let t0 = std::time::Instant::now();
    stroke(&mut e, &s, 100.0, 100.0);
    settled(&mut e, &mut s);
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        t0.elapsed()
    );
    // more can be added (a small canvas: far from the budget)
    assert!(e.painter.layer_cap() > n as usize);
    assert_ne!(e.painter.add_layer("one more"), 0);
    // (on a 4K canvas, a small budget would stop them sooner, never below 32)
    assert_eq!(
        brush::layer_cap_for(3840, 2160, 1 << 28),
        brush::MIN_LAYER_CAP
    );
}

/// The window's part of a recovery copy (the project made, the changed tiles read) on a big
/// project: `PP_FX_4K=<layers20-4k.ppstudio> cargo test --release -p krayumi-native
/// recovery_copy_window_part -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: PP_FX_4K names the project"]
fn recovery_copy_window_part() {
    let Ok(src) = std::env::var("PP_FX_4K") else {
        return;
    };
    let d = dir("measure");
    let path = d.join("big.ppstudio");
    std::fs::copy(&src, &path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    s.frame = 0;
    let mut ms = Vec::new();
    for hold in [2, 3, 1, 2, 3] {
        // (a layer whose first drawing can be held longer)
        for i in 0..s.layers.len() {
            s.active_layer = i;
            e.apply(&mut s, &Action::Other(format!("Hold on {hold}s")));
            e.tick(&mut s, Instant::now());
            if s.project.unsaved {
                break;
            }
        }
        assert!(s.project.unsaved);
        let at = next_tick_at(&e, &s).unwrap();
        e.tick(&mut s, at + Duration::from_millis(1));
        wait_for_save(&mut e, &mut s);
        let t = e.files.last_save.as_ref().expect("a copy written");
        ms.push((t.window_ms, t.write_ms));
        // (the copy isn't a save: changes stay unsaved; the next round changes again)
    }
    eprintln!("recovery copy, window part / written after (ms): {ms:?}");
}

/// A layer's production stage goes into the file (the current app's `layerStages`) and
/// comes back with it.
#[test]
fn stages_are_saved_and_opened_again() {
    use crate::shell::engine::frames::ops;
    let d = dir("stages");
    let (mut e, mut s) = engine();
    s.active_layer = 1;
    e.apply(&mut s, &Action::Other(format!("{}tiedown", ops::SET_STAGE)));
    let name = s.layers[1].name.clone();
    let out = d.join("staged.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    assert_eq!(
        p.manifest
            .timeline
            .layer_stages
            .values()
            .cloned()
            .collect::<Vec<_>>(),
        ["tiedown"]
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let i = s2.layers.iter().position(|l| l.name == name).unwrap();
    let id = s2.sheet.tracks[i].layer;
    assert_eq!(s2.stages.get(&id).map(String::as_str), Some("tiedown"));
    assert_eq!(s2.stages.len(), 1);
}

/// A shading layer's tone (S20-T01) goes into the file (`timeline.layerTones`) and comes
/// back with it; a file without any opens with none.
#[test]
fn layer_tones_are_saved_and_opened_again() {
    let d = dir("tones");
    let (mut e, mut s) = engine();
    let id = s.sheet.tracks[1].layer;
    let name = s.layers[1].name.clone();
    s.tones.insert(id, [0xa8, 0x9b, 0xd9]);
    let out = d.join("toned.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    assert_eq!(
        p.manifest
            .timeline
            .layer_tones
            .values()
            .cloned()
            .collect::<Vec<_>>(),
        ["#a89bd9"]
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let i = s2.layers.iter().position(|l| l.name == name).unwrap();
    let id = s2.sheet.tracks[i].layer;
    assert_eq!(s2.tones.get(&id), Some(&[0xa8, 0x9b, 0xd9]));
    assert_eq!(s2.tones.len(), 1);
    // none: none written, none read
    let (mut e3, mut s3) = engine();
    let plain = d.join("plain.ppstudio");
    assert!(save_to(&mut e3, &mut s3, &plain), "{}", s3.project.note);
    assert!(
        ppstudio::Project::open(&plain)
            .unwrap()
            .manifest
            .timeline
            .layer_tones
            .is_empty()
    );
    let (mut e4, mut s4) = engine();
    s4.tones.insert(1, [1, 2, 3]);
    assert!(open_path(&mut e4, &mut s4, &plain), "{}", s4.project.note);
    assert!(s4.tones.is_empty());
}

/// The guides and drawing assist go into the file as the current app keeps them
/// (`extra.guides`, `extra.assistLayers`) and come back with it.
#[test]
fn guides_are_saved_and_opened_again() {
    let d = dir("guides");
    let (mut e, mut s) = engine();
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    let mut g = crate::shell::engine::tools::guides::with_perspective(&s.tooling.guides, 2, w, h);
    g.grid.on = true;
    g.grid.kind = "isometric".into();
    g.symmetry.mode = "radial".into();
    g.symmetry.n = 8.0;
    g.composition.preset = "spiral".into();
    g.perspective.vps[0] = [12.0, 34.0];
    s.tooling.guides = g.clone();
    s.tooling.guides_for = (e.painter.width(), e.painter.height());
    let layer = s.sheet.tracks[1].layer;
    let name = s.layers[1].name.clone();
    s.tooling.assist = vec![layer];
    let out = d.join("guided.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    assert_eq!(p.manifest.extra["guides"]["grid"]["kind"], "isometric");
    assert_eq!(
        p.manifest.extra["assistLayers"].as_array().map(|a| a.len()),
        Some(1)
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.tooling.guides, g);
    let i = s2.layers.iter().position(|l| l.name == name).unwrap();
    assert_eq!(s2.tooling.assist, vec![s2.sheet.tracks[i].layer]);
}

/// A font imported for a text is kept in the project (`fonts/<file>`, the manifest's list,
/// named after its file as the current app names it) and is there again when it opens.
#[test]
fn imported_fonts_go_with_the_project() {
    let d = dir("fonts");
    let (mut e, mut s) = engine();
    let bytes = include_bytes!("../../../../../../crates/ui/fonts/Inter.ttf").to_vec();
    crate::shell::engine::tools::import_font(&mut e, &mut s, "My_Hand.ttf", bytes.clone());
    assert_eq!(s.tooling.text_style.font, "My Hand");
    s.tool = crate::state::Tool::Text;
    let at = crate::shell::engine::Sample {
        x: 40.0,
        y: 60.0,
        pressure: 0.5,
        tilt: (0.0, 0.0),
        ms: 0,
    };
    e.pointer(&mut s, crate::shell::engine::Phase::Down, at);
    e.pointer(&mut s, crate::shell::engine::Phase::Up, at);
    s.tooling.text.as_mut().unwrap().text = "Kept".into();
    e.apply(&mut s, &crate::state::Action::Other("Text: changed".into()));
    e.apply(&mut s, &crate::state::Action::Other("Text: commit".into()));
    let out = d.join("font.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = Project::open(&out).unwrap();
    assert_eq!(p.manifest.fonts.len(), 1);
    assert_eq!(p.manifest.fonts[0].family, "My Hand");
    assert_eq!(p.fonts[&p.manifest.fonts[0].file], bytes);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert!(e2.tools.fonts.iter().any(|f| f.0 == "My Hand"));
    let spec = e2
        .painter
        .layers()
        .iter()
        .find_map(|l| crate::shell::engine::tools::text::parse_text(&l.props.text))
        .unwrap();
    assert_eq!(
        (spec.text.as_str(), spec.font.as_str()),
        ("Kept", "My Hand")
    );
}

/// The timelapse (a picture after each change) and the stroke log (each stroke painted) go
/// into the file after what it had, as the current app keeps them; saved again, not twice.
#[test]
fn the_timelapse_and_the_stroke_log_are_kept() {
    let d = dir("timelapse");
    let (mut e, mut s) = engine();
    assert!(
        s.tooling.timelapse,
        "recorded, as the current app always records it"
    );
    let stroke = |e: &mut Engine, s: &mut State, y: f32| {
        s.tool = crate::state::Tool::Brush;
        e.down(s, 30.0, y, 0.8, (0.0, 0.0), 0);
        for i in 1..20 {
            e.moved(30.0 + i as f32 * 8.0, y, 0.8, (0.0, 0.0), i * 8);
        }
        e.up();
        // (a picture once the drawing has rested; made a JPEG off the thread: waited for, as
        // a loaded machine can take a while)
        let had = e.timelapse.taken.len();
        let t = Instant::now();
        while t.elapsed() < crate::shell::engine::timelapse::REST + Duration::from_millis(300)
            || (e.timelapse.taken.len() == had && t.elapsed() < Duration::from_secs(10))
        {
            e.tick(s, Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let e0 = e.painter.edits();
    for _ in 0..5 {
        e.tick(&mut s, Instant::now());
    }
    assert_eq!(
        (e.painter.edits(), e.timelapse.taken.len()),
        (e0, 0),
        "nothing while idle"
    );
    stroke(&mut e, &mut s, 40.0);
    stroke(&mut e, &mut s, 80.0);
    assert_eq!(e.timelapse.taken.len(), 2, "a picture after each change");
    assert_eq!(e.strokelog.strokes().count(), 2);
    // one undone: out of the log
    e.apply(&mut s, &crate::state::Action::Undo);
    assert_eq!(e.strokelog.strokes().count(), 1);
    e.apply(&mut s, &crate::state::Action::Redo);
    let out = d.join("a.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = Project::open(&out).unwrap();
    let log: serde_json::Value = serde_json::from_slice(&p.strokes).unwrap();
    assert_eq!(log.as_array().map(|a| a.len()), Some(2));
    assert_eq!(log[0]["brushId"], s.brush_id.as_str());
    assert!(log[0]["points"].as_array().unwrap().len() > 10);
    let n = p.timelapse.len();
    assert_eq!(n, 2, "a picture a change");
    assert_eq!(p.manifest.timelapse.len(), n);
    assert!(image::load_from_memory(&p.timelapse[0]).unwrap().width() <= 540);
    // another stroke, saved again: after what the file had, nothing twice
    stroke(&mut e, &mut s, 120.0);
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p2 = Project::open(&out).unwrap();
    let log2: serde_json::Value = serde_json::from_slice(&p2.strokes).unwrap();
    assert_eq!(log2.as_array().map(|a| a.len()), Some(3));
    assert_eq!(p2.timelapse.len(), n + 1);
    assert_eq!(p2.timelapse[..n], p.timelapse[..]);
}

/// A drawing's tiles as a file names them: x, y, name.
type Refs = Vec<(u32, u32, String)>;

/// A step changing the drawing.
type Step = Box<dyn Fn(&mut Engine, &mut State)>;

/// Each drawing's tiles (and mask's) as a saved file names them.
fn file_tiles(path: &Path) -> BTreeMap<String, (Refs, Option<Refs>)> {
    let p = Project::open(path).unwrap();
    let list = |t: &[ppstudio::TileRef]| {
        let mut v: Vec<(u32, u32, String)> = t.iter().map(|r| (r.x, r.y, r.hash.clone())).collect();
        v.sort();
        v
    };
    p.manifest
        .drawings
        .iter()
        .map(|(n, d)| (n.clone(), (list(&d.tiles), d.mask.as_deref().map(list))))
        .collect()
}

/// A save reuses what the last made of a tile unchanged since (its fingerprint the same):
/// after strokes, undo, redo, a flip, a layer added and drawings moved to the frame store,
/// it writes what a save reading every tile writes. (Another canvas size: every tile read.)
#[test]
fn a_save_reuses_unchanged_tiles_and_writes_the_same() {
    let d = dir("reuse");
    let (cached, full) = (d.join("cached.ppstudio"), d.join("full.ppstudio"));
    let (mut e, mut s) = engine();
    assert!(save_to(&mut e, &mut s, &cached), "{}", s.project.note);
    let mut reused = Vec::new();
    let steps: Vec<(&str, Step)> = vec![
        ("a stroke", Box::new(|e, s| stroke(e, s, 120.0, 140.0))),
        ("another", Box::new(|e, s| stroke(e, s, 400.0, 300.0))),
        ("undo", Box::new(|e, s| assert!(e.apply(s, &Action::Undo)))),
        ("redo", Box::new(|e, s| assert!(e.apply(s, &Action::Redo)))),
        (
            "a flip",
            Box::new(|e, s| {
                e.apply(s, &Action::Other("Flip horizontally".into()));
            }),
        ),
        (
            "a new layer, painted",
            Box::new(|e, s| {
                e.apply(s, &Action::NewLayer);
                e.tick(s, Instant::now());
                stroke(e, s, 200.0, 200.0);
            }),
        ),
        (
            "another frame's drawing, then the store",
            Box::new(|e, s| {
                e.apply(s, &Action::GoToFrame(3));
                e.tick(s, Instant::now());
                stroke(e, s, 300.0, 120.0);
                e.apply(s, &Action::GoToFrame(0));
                e.tick(s, Instant::now());
                crate::shell::engine::frames::trim(e, s);
            }),
        ),
        (
            "a stroke on the first frame again",
            Box::new(|e, s| stroke(e, s, 60.0, 260.0)),
        ),
    ];
    for (what, step) in &steps {
        step(&mut e, &mut s);
        e.tick(&mut s, Instant::now());
        assert!(
            save_to(&mut e, &mut s, &cached),
            "{what}: {}",
            s.project.note
        );
        reused.push((*what, e.files.last_save.as_ref().map_or(0, |t| t.reused)));
        // the same, every tile read
        e.files.doc.tile_hashes = Default::default();
        assert!(save_to(&mut e, &mut s, &full), "{what}: {}", s.project.note);
        assert_eq!(file_tiles(&cached), file_tiles(&full), "after {what}");
        // (the next round's save copies from the cached file again)
        assert!(save_to(&mut e, &mut s, &cached));
    }
    assert!(
        reused.iter().all(|(_, n)| *n > 0),
        "unchanged tiles reused each time: {reused:?}"
    );
}

/// A project never saved: each recovery copy copies what hasn't changed from the last copy
/// (not reading those tiles again), and has what a save reading every tile writes.
#[test]
fn recovery_copies_of_a_project_never_saved_reuse_the_last_copy() {
    let d = dir("unsaved-recovery");
    let (mut e, mut s) = engine();
    let copy = |e: &mut Engine, s: &mut State| {
        assert!(s.project.unsaved);
        let at = next_tick_at(e, s).unwrap();
        e.tick(s, at + Duration::from_millis(1));
        wait_for_save(e, s);
        s.project.recovery.clone().expect("a recovery copy")
    };
    // a new project (the demo's changes aren't a project's), painted
    assert!(e.apply(&mut s, &Action::File(NEW.into())));
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    s.tool = crate::state::Tool::Brush;
    stroke(&mut e, &s, 100.0, 100.0);
    e.tick(&mut s, Instant::now());
    copy(&mut e, &mut s);
    stroke(&mut e, &s, 300.0, 200.0);
    e.tick(&mut s, Instant::now());
    let rec = copy(&mut e, &mut s);
    let t = e.files.last_save.clone().unwrap();
    assert!(t.reused > 0 && t.new_tiles < t.tiles, "{t:?}");
    assert!(e.files.doc.source.is_none(), "still a project never saved");
    // the same as every tile read
    let kept = d.join("kept.ppstudio");
    std::fs::copy(&rec, &kept).unwrap();
    e.files.doc.tile_hashes = Default::default();
    let full = d.join("full.ppstudio");
    assert!(save_to(&mut e, &mut s, &full));
    assert_eq!(file_tiles(&kept), file_tiles(&full));
}

/// A content pack's starter project opens as a new, untitled copy, named after it; the
/// pack's own file is never written to. A path that isn't a usable pack's starter: nothing.
#[test]
fn a_starter_opens_as_an_untitled_copy() {
    let d = dir("starter");
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d.join("home")));
    let pack = crate::paths::packs_dir().join("test-starters");
    std::fs::create_dir_all(&pack).unwrap();
    let file = pack.join("chase.ppstudio");
    web_project(&file);
    std::fs::write(
        pack.join("pack.json"),
        r#"{"format":1,"id":"test-starters","name":"Test starters","kind":"projects","tier":"free",
            "items":[{"name":"The chase","file":"chase.ppstudio","note":"On twos"}]}"#,
    )
    .unwrap();
    crate::packs::reload();
    let before = std::fs::read(&file).unwrap();
    let (mut e, mut s) = engine();
    // (not a starter: nothing opens)
    let other = d.join("other.ppstudio");
    web_project(&other);
    e.apply(
        &mut s,
        &Action::File(format!("{OPEN_STARTER}{}", other.display())),
    );
    assert_ne!(s.project.name, "other");
    e.apply(
        &mut s,
        &Action::File(format!("{OPEN_STARTER}{}", file.display())),
    );
    assert_eq!(s.project.name, "The chase");
    assert_eq!(s.project.path, None, "untitled: Save asks where");
    assert!(!s.layers.is_empty());
    e.tick(&mut s, Instant::now());
    s.active_layer = 0;
    e.apply(&mut s, &Action::Other("Hold on 3s".into()));
    e.tick(&mut s, Instant::now());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the pack's file as it was"
    );
    crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
    crate::packs::reload();
}

/// Reference pictures are kept in the project (`references/<file>`, the manifest's list, as
/// imported), in order; a picture added twice is kept once; removing one leaves it out.
#[test]
fn reference_pictures_are_kept_in_the_project() {
    let d = dir("refs");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let png = |seed: u32| {
        let (w, h) = (40u32, 30u32);
        let mut out = Vec::new();
        let img = image::RgbaImage::from_raw(w, h, picture(w, h, seed)).unwrap();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    };
    let (a, b) = (png(1), png(2));
    s.tooling.refs.add("model sheet.png", a.clone()).unwrap();
    s.tooling.refs.add("pose.png", b.clone()).unwrap();
    s.tooling.refs.add("again.png", a.clone()).unwrap();
    assert_eq!(
        s.tooling.refs.pics.len(),
        2,
        "the same picture is kept once"
    );
    assert!(
        s.tooling
            .refs
            .add("notes.txt", b"not a picture".to_vec())
            .is_err()
    );
    let out = d.join("with refs.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    let names: Vec<&str> = back
        .manifest
        .references
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(names, ["model sheet.png", "pose.png"]);
    assert_eq!(back.references[&back.manifest.references[0].file], a);
    // opened again: both there, in order
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out));
    let got: Vec<&str> = s2
        .tooling
        .refs
        .pics
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(got, ["model sheet.png", "pose.png"]);
    assert_eq!(
        (s2.tooling.refs.pics[1].w, s2.tooling.refs.pics[1].h),
        (40, 30)
    );
    // one removed, saved: left out
    s2.tooling.refs.pics.remove(0);
    let out2 = d.join("one ref.ppstudio");
    assert!(save_to(&mut e2, &mut s2, &out2));
    let back = Project::open(&out2).unwrap();
    assert_eq!(back.manifest.references.len(), 1);
    assert_eq!(back.manifest.references[0].name, "pose.png");
}

#[test]
fn a_photoshop_file_opens_as_a_new_project_with_its_layers() {
    use krayumi_export::psd::{PsdDoc, PsdItem, PsdLayer};
    let d = dir("psd");
    let (w, h) = (96u32, 64u32);
    let n = (w * h) as usize;
    let (a, b, c) = (picture(w, h, 3), picture(w, h, 4), picture(w, h, 5));
    let mut mask = vec![255u8; n];
    mask[..n / 2].fill(0);
    let layer = |name: &str, opacity: f64, blend: &str, visible: bool, clip: bool| PsdLayer {
        name: name.into(),
        opacity,
        blend: blend.into(),
        visible,
        clip,
        info: Vec::new(),
    };
    let doc = PsdDoc {
        width: w,
        height: h,
        composite: vec![255; n * 4],
        items: vec![
            PsdItem::Layer(layer("Paper", 1.0, "normal", true, false)),
            PsdItem::Group {
                name: "Hero".into(),
                opacity: 0.75,
                visible: true,
                blend: None,
                children: vec![
                    PsdItem::Layer(layer("Lines", 1.0, "normal", true, false)),
                    PsdItem::Layer(layer("Shadow", 0.5, "multiply", false, true)),
                ],
            },
        ],
        pixels: vec![
            (a.clone(), None),
            (b.clone(), Some(mask.clone())),
            (c.clone(), None),
        ],
    };
    let path = d.join("Hero sheet.psd");
    std::fs::write(&path, doc.to_bytes()).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    assert_eq!((e.painter.width(), e.painter.height()), (w, h));
    assert_eq!(s.project.name, "Hero sheet");
    assert_eq!(s.project.path, None, "not saved anywhere yet");
    assert!(s.project.unsaved);
    let names: Vec<&str> = s.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Shadow", "Lines", "Paper"], "top first");
    let ls = e.painter.layers().to_vec();
    let by = |name: &str| ls.iter().find(|l| l.props.name == name).unwrap();
    let shadow = by("Shadow");
    assert!(!shadow.props.visible && shadow.props.clip);
    assert!((shadow.props.opacity - 0.5).abs() < 0.01);
    assert_eq!(shadow.props.blend, brush::Blend::Multiply);
    assert_ne!(by("Lines").group(), 0, "in the group");
    assert_eq!(by("Paper").group(), 0);
    assert_eq!(e.painter.groups()[0].name, "Hero");
    assert!(e.painter.mask_copy(by("Lines").id).is_some(), "its mask");
    let paper = e.painter.layer_drawing(by("Paper").id);
    let (colour, alpha) = drawing_diff(&a, &e.drawing_rgba(paper));
    assert!(
        colour <= 8 && alpha <= 1,
        "the pixels as they were: {colour} {alpha}"
    );
    // saved: a .ppstudio that opens the same
    let saved = d.join("Hero sheet.ppstudio");
    assert!(save_to(&mut e, &mut s, &saved), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &saved));
    settled(&mut e2, &mut s2);
    assert_eq!(s2.layers.len(), 3);
    // what isn't one: said, nothing changed
    let bad = d.join("not.psd");
    std::fs::write(&bad, b"hello").unwrap();
    assert!(!open_path(&mut e2, &mut s2, &bad));
    assert!(
        s2.project.note.contains("isn't a Photoshop file"),
        "{}",
        s2.project.note
    );
    assert_eq!(s2.layers.len(), 3);
}

/// A Krita document opens as a new project with its layers (as a Photoshop one does).
#[test]
fn a_krita_file_opens_with_its_layers() {
    use std::io::Write;
    let d = dir("kra");
    let xml = r#"<DOC><IMAGE name="Doc" width="64" height="64"><layers>
<layer name="Ink" filename="layer2" nodetype="paintlayer" opacity="255" compositeop="multiply" visible="1" x="0" y="0" colorspacename="RGBA"/>
</layers></IMAGE></DOC>"#;
    // one tile, uncompressed: blue, green, red, alpha planes (red, opaque)
    let mut data = b"VERSION 2\nTILEWIDTH 64\nTILEHEIGHT 64\nPIXELSIZE 4\nDATA 1\n".to_vec();
    let raw: Vec<u8> = [0u8, 0, 200, 255]
        .iter()
        .flat_map(|&v| std::iter::repeat_n(v, 64 * 64))
        .collect();
    data.extend(format!("0,0,LZF,{}\n", raw.len() + 1).into_bytes());
    data.push(0);
    data.extend(raw);
    let path = d.join("Sketch.kra");
    {
        let f = std::fs::File::create(&path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("maindoc.xml", o).unwrap();
        z.write_all(xml.as_bytes()).unwrap();
        z.start_file("Doc/layers/layer2", o).unwrap();
        z.write_all(&data).unwrap();
        z.finish().unwrap();
    }
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    assert_eq!(s.project.name, "Sketch");
    assert_eq!((e.painter.width(), e.painter.height()), (64, 64));
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "Ink")
        .unwrap()
        .clone();
    assert_eq!(l.props.blend, brush::Blend::Multiply);
    let px = e.drawing_rgba(e.painter.layer_drawing(l.id));
    assert_eq!(&px[..4], &[200, 0, 0, 255]);
}

/// A Photoshop file's layer effects (Krita's export of a shadow, stroke, glow and colour
/// overlay) open as the layer's style.
#[test]
fn a_photoshop_files_effects_open_as_the_layers_style() {
    let d = dir("psd-fx");
    let path = d.join("Effects.psd");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/export/tests/psd/krita-fx.psd"
        ),
        &path,
    )
    .unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "Fx")
        .unwrap()
        .clone();
    let st = &l.props.style;
    assert!(st.shadow.on && st.stroke.on && st.glow.on && st.inner.colour.on);
    assert_eq!(st.shadow.colour, [1.0, 0.0, 0.0]);
    assert_eq!((st.shadow.angle, st.shadow.distance), (135.0, 10.0));
    assert_eq!(st.stroke.size, 3.0);
    assert!((st.inner.colour.opacity - 0.4).abs() < 1e-6);
}

/// A Procreate document opens as a new project with its layers, shown as Procreate shows
/// it (this one was turned a quarter on the iPad).
#[test]
fn a_procreate_file_opens_with_its_layers() {
    let d = dir("procreate");
    let path = d.join("Shapes.procreate");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/export/tests/procreate/parse-reference.procreate"
        ),
        &path,
    )
    .unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    assert_eq!(s.project.name, "Shapes");
    assert_eq!((e.painter.width(), e.painter.height()), (768, 512));
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "Blue top right")
        .unwrap()
        .clone();
    let px = e.drawing_rgba(e.painter.layer_drawing(l.id));
    let at = |x: usize, y: usize| &px[(y * 768 + x) * 4..(y * 768 + x) * 4 + 4];
    assert!(at(700, 60)[2] > 240 && at(700, 60)[3] == 255);
    assert_eq!(at(60, 450)[3], 0);
    // a Display P3 canvas in Procreate: a P3 project here (shown converted, saved as P3)
    assert_eq!(e.space(), krayumi_export::Space::DisplayP3);
    let out = d.join("Shapes.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    assert_eq!(
        Project::open(&out).unwrap().manifest.canvas.space,
        krayumi_export::Space::DisplayP3
    );
}

#[test]
fn a_16_bit_project_opens_and_saves_at_16_bits() {
    let d = dir("deep");
    let path = d.join("ramp.ppstudio");
    let (w, h) = (200u32, 120u32);
    let mut p = Project::new("Krayumi test", "2026-12-03T00:00:00Z", w, h, 24);
    p.manifest.canvas.depth = 16;
    // a smooth ramp, steps 8 bits can't hold (mid tones: the engine keeps them exactly)
    let mut px = vec![0u8; (w * h * 8) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = 30000 + (y * w + x) as u16 / 4;
            let i = ((y * w + x) * 8) as usize;
            for (c, s) in [v, v, v, 65535].into_iter().enumerate() {
                px[i + c * 2..i + c * 2 + 2].copy_from_slice(&s.to_le_bytes());
            }
        }
    }
    p.manifest.layers.push(layer(1, "Ramp"));
    p.put_drawing16("D1", &px, None).unwrap();
    p.manifest.timeline.frames[0].cels.insert(1, "D1".into());
    p.save(&path).unwrap();

    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert!(e.files.doc.deep);
    // a change, so the drawing is the painter's (not the file's tiles kept as they were)
    stroke(&mut e, &s, 10.0, 10.0);
    settled(&mut e, &mut s);
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert_eq!(back.manifest.version, 2);
    assert!(back.manifest.canvas.deep());
    let name = back.manifest.timeline.frames[0]
        .cels
        .values()
        .next()
        .unwrap()
        .clone();
    let got = back.drawing16(&name).unwrap().0;
    // away from the stroke (the top-left corner), within the engine's own precision
    let mut worst = 0u16;
    let mut levels = std::collections::BTreeSet::new();
    for y in 40..h {
        for x in 0..w {
            let i = ((y * w + x) * 8) as usize;
            let a = u16::from_le_bytes([px[i], px[i + 1]]);
            let b = u16::from_le_bytes([got[i], got[i + 1]]);
            worst = worst.max(a.abs_diff(b));
            levels.insert(b);
        }
    }
    assert!(worst <= 8, "{worst}");
    assert!(levels.len() > 3000, "{}", levels.len());
}

#[test]
fn project_settings_turn_16_bit_on_and_the_save_says_so() {
    let d = dir("depth-on");
    let (mut e, mut s) = engine();
    stroke(&mut e, &s, 30.0, 30.0);
    settled(&mut e, &mut s);
    assert!(!s.project.deep);
    e.apply(&mut s, &Action::Other(format!("{}16", super::DEPTH)));
    assert!(e.files.doc.deep && s.project.deep && s.project.unsaved);
    let out = d.join("deep.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert_eq!(back.manifest.version, 2);
    // (the drawing with paint)
    let name = back
        .manifest
        .drawings
        .iter()
        .max_by_key(|(_, d)| d.tiles.len())
        .map(|(n, _)| n.clone())
        .unwrap();
    assert!(
        back.drawing16(&name)
            .unwrap()
            .0
            .chunks(8)
            .any(|p| p[6] != 0 || p[7] != 0)
    );
    // and back to 8 bits: the next save is version 1 again
    e.apply(&mut s, &Action::Other(format!("{}8", super::DEPTH)));
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert_eq!(back.manifest.version, 1);
    assert!(!back.manifest.canvas.deep());
    assert!(back.drawing(&name).unwrap().0.chunks(4).any(|p| p[3] != 0));
}

#[test]
fn a_project_made_16_bit_saves_twice_with_every_frame() {
    // an 8-bit project of several frames (most never shown, so kept as the file has them)
    let d = dir("deep-twice");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    let before = Project::open(&path).unwrap();
    e.apply(&mut s, &Action::Other(format!("{}16", super::DEPTH)));
    let out = d.join("deep.ppstudio");
    for round in 0..2 {
        assert!(
            save_to(&mut e, &mut s, &out),
            "save {round}: {}",
            s.project.note
        );
        let back = Project::open(&out).unwrap();
        assert_eq!(back.manifest.version, 2);
        for (name, dr) in &back.manifest.drawings {
            // every drawing reads, each tile 16-bit, as the 8-bit one was (widened)
            for r in &dr.tiles {
                assert_eq!(
                    back.tiles[&r.hash].len(),
                    64 * 64 * 8,
                    "save {round}: {name}"
                );
            }
            if let Some(old) = before.manifest.drawings.get(name)
                && !old.tiles.is_empty()
            {
                let (a, b) = (
                    before.drawing(name).unwrap().0,
                    back.drawing(name).unwrap().0,
                );
                // (colour under faint alpha can't survive premultiplying, as for 8 bits)
                let (colour, alpha) = drawing_diff(&a, &b);
                assert!(
                    colour <= 2 && alpha <= 1,
                    "save {round}: {name} {colour} {alpha}"
                );
            }
        }
    }
}

#[test]
fn a_new_project_can_start_in_p3_at_16_bits() {
    let (mut e, mut s) = engine();
    e.apply(
        &mut s,
        &crate::shell::home::new_action_in(640, 360, 12, true, true, false),
    );
    // (nothing drawn: no question first)
    assert_eq!((e.painter.width(), e.painter.height()), (640, 360));
    assert_eq!(e.space(), krayumi_export::Space::DisplayP3);
    assert!(e.files.doc.deep && s.project.deep);
    // the usual: sRGB, 8 bits
    e.apply(&mut s, &crate::shell::home::new_action(320, 200, 24));
    assert_eq!(e.space(), krayumi_export::Space::Srgb);
    assert!(!e.files.doc.deep);
}

#[test]
fn a_notes_place_on_the_drawing_is_saved_and_opened() {
    use crate::state::Note;
    let notes = vec![
        Note {
            author: "You".into(),
            text: "here".into(),
            frame: 3,
            colour: [1.0, 0.0, 0.0, 1.0],
            resolved: false,
            at: Some((120.5, 64.0)),
            ..Default::default()
        },
        Note {
            author: "Sam".into(),
            text: "no place".into(),
            frame: 1,
            colour: [1.0, 0.0, 0.0, 1.0],
            resolved: true,
            at: None,
            ..Default::default()
        },
    ];
    let extra = serde_json::json!({ "notes": super::notes_json(&notes) });
    let back = super::notes_from(&extra);
    assert_eq!(back[0].at, Some((120.5, 64.0)));
    assert_eq!(back[1].at, None);
    assert_eq!(back[1].text, "no place");
}

/// A fill layer made with its window, changed, kept, saved and opened again: its fill comes
/// back editable, as one drawing all cut long.
#[test]
fn a_fill_layer_is_made_changed_saved_and_opened() {
    use crate::shell::engine::fill::{FillSet, tick};
    let d = dir("fill-layer");
    let (mut e, mut s) = engine();
    let layers = e.painter.layers().len();
    s.dialogs.fill.show_new([1.0, 0.0, 0.0]);
    tick(&mut e, &mut s);
    let id = s.dialogs.fill.layer;
    assert_ne!(id, 0);
    assert_eq!(e.painter.layers().len(), layers + 1);
    let i = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
    assert!(s.layers[i].fill);
    assert_eq!(s.sheet.tracks[i].kind, 'S');
    // a gradient, shown live, kept on Done as one step after the new layer's
    s.dialogs.fill.set.kind = 1;
    s.dialogs.fill.set.to = [0.0, 0.0, 1.0];
    tick(&mut e, &mut s);
    let spec = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.props.fill.clone())
    };
    assert!(spec(&e).unwrap().contains("gradient"));
    s.dialogs.fill.open = false;
    tick(&mut e, &mut s);
    assert_eq!(s.dialogs.fill.layer, 0);
    let out = d.join("filled.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    let fl = p.manifest.layers.iter().find(|l| l.fill.is_some()).unwrap();
    let set = FillSet::parse(fl.fill.as_deref().unwrap()).unwrap();
    assert_eq!(
        (set.kind, set.colour, set.to),
        (1, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0])
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let i = s2.layers.iter().position(|l| l.fill).expect("a fill layer");
    let id2 = s2.sheet.tracks[i].layer;
    assert_eq!(s2.sheet.tracks[i].kind, 'S');
    let l = e2.painter.layers().iter().find(|l| l.id == id2).unwrap();
    assert_eq!(FillSet::parse(&l.props.fill), Some(set));
    assert!(!l.is_empty(), "its pixels came back");
    // undo the gradient, then the layer
    assert!(e.painter.undo());
    assert!(spec(&e).unwrap().contains("colour"));
    assert!(e.painter.undo());
    assert!(spec(&e).is_none());
}

/// Focus lines made in the fill window, saved and opened again: the same description and
/// the same pixels come back (the lines are the seed's), still editable; a reader that
/// knows nothing of them has the pixels in the drawing.
#[test]
fn speed_lines_are_saved_and_opened_the_same() {
    use crate::shell::engine::fill::{FOCUS, FillSet, tick};
    /// A layer's tiles, in order.
    type Pixels = Vec<((i32, i32), Vec<[u16; 4]>)>;
    let d = dir("speed-lines");
    let (mut e, mut s) = engine();
    let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
    s.dialogs.fill.show_new_lines(FOCUS, [0.1, 0.1, 0.2], w, h);
    s.dialogs.fill.set.lines.seed = 77;
    s.dialogs.fill.set.lines.filled = false;
    tick(&mut e, &mut s);
    let id = s.dialogs.fill.layer;
    assert_ne!(id, 0);
    s.dialogs.fill.open = false;
    tick(&mut e, &mut s);
    let tiles = |e: &Engine, id: u32| {
        let mut v: Pixels = e
            .painter
            .layer_tiles(id)
            .into_iter()
            .map(|(k, t)| (k, t.iter().flatten().copied().collect()))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v
    };
    let made = tiles(&e, id);
    assert!(!made.is_empty());
    let spec = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.props.fill.clone())
        .unwrap();
    assert!(
        spec.contains(r#""kind":"focus""#) && spec.contains(r#""seed":77"#),
        "{spec}"
    );
    let out = d.join("lines.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    // in the file: the description as kept, and the pixels in its drawing as usual
    let p = ppstudio::Project::open(&out).unwrap();
    let fl = p.manifest.layers.iter().find(|l| l.fill.is_some()).unwrap();
    assert_eq!(fl.fill.as_deref(), Some(spec.as_str()));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let i = s2.layers.iter().position(|l| l.speed_lines).expect("lines");
    let id2 = s2.sheet.tracks[i].layer;
    let l = e2.painter.layers().iter().find(|l| l.id == id2).unwrap();
    assert_eq!(l.props.fill, spec);
    // the same pixels (as near as the file's 8 bits keep them)
    let near = |a: &Pixels, b: &Pixels| {
        a.len() == b.len()
            && a.iter().zip(b).all(|((ka, pa), (kb, pb))| {
                ka == kb
                    && pa
                        .iter()
                        .zip(pb)
                        .all(|(x, y)| x.iter().zip(y).all(|(u, v)| u.abs_diff(*v) <= 160))
            })
    };
    assert!(near(&tiles(&e2, id2), &made), "the same pixels");
    // and the description draws exactly those pixels again (nothing hangs on the file's)
    let set = FillSet::parse(&spec).unwrap();
    let again = brush::fill::fill_tiles(&set.fill(), e2.painter.width(), e2.painter.height());
    let mut again: Pixels = again
        .into_iter()
        .map(|(k, t)| (k, t.iter().flatten().copied().collect()))
        .collect();
    again.sort_by_key(|(k, _)| *k);
    assert_eq!(again, made);
}

/// Cancel on a new fill layer takes the layer away again; on a kept one it puts the fill back.
#[test]
fn cancelling_a_fill_puts_it_back() {
    use crate::shell::engine::fill::tick;
    let (mut e, mut s) = engine();
    let layers = e.painter.layers().len();
    s.dialogs.fill.show_new([0.0, 1.0, 0.0]);
    tick(&mut e, &mut s);
    s.dialogs.fill.set.kind = 2;
    tick(&mut e, &mut s);
    s.dialogs.fill.open = false;
    s.dialogs.fill.cancelled = true;
    tick(&mut e, &mut s);
    assert_eq!(e.painter.layers().len(), layers);
    assert!(s.layers.iter().all(|l| !l.fill));
    // a kept one, changed then cancelled
    s.dialogs.fill.show_new([0.0, 1.0, 0.0]);
    tick(&mut e, &mut s);
    let id = s.dialogs.fill.layer;
    s.dialogs.fill.open = false;
    tick(&mut e, &mut s);
    s.dialogs.fill.show(id, "Fill");
    tick(&mut e, &mut s);
    assert!(s.dialogs.fill.loaded);
    assert_eq!(s.dialogs.fill.set.colour, [0.0, 1.0, 0.0]);
    s.dialogs.fill.set.colour = [1.0, 1.0, 0.0];
    tick(&mut e, &mut s);
    s.dialogs.fill.open = false;
    s.dialogs.fill.cancelled = true;
    tick(&mut e, &mut s);
    let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
    assert!(l.props.fill.contains("#00ff00"), "{}", l.props.fill);
    // Convert to pixels makes it plain
    e.apply(&mut s, &Action::Other("Layer: to pixels".into()));
    let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
    assert!(l.props.fill.is_empty());
}

/// Layer comps: kept, shown as one undo step, saved and opened again by the file's ids.
#[test]
fn layer_comps_show_as_one_step_and_are_saved() {
    use crate::shell::engine::comps;
    let d = dir("layer-comps");
    let (mut e, mut s) = engine();
    assert!(s.layers.len() >= 2);
    let ids: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
    e.apply(&mut s, &Action::Other(crate::shell::comps_ui::ADD.into()));
    assert_eq!(s.comps.len(), 1);
    assert_eq!(s.comps[0].name, "Comp 1");
    // another look: the top layer hidden, the next at half and multiply
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == ids[0])
        .unwrap()
        .props
        .clone();
    p.visible = false;
    e.painter.set_layer_props(ids[0], p, true);
    let mut p = e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == ids[1])
        .unwrap()
        .props
        .clone();
    p.opacity = 0.5;
    p.blend = brush::Blend::Multiply;
    e.painter.set_layer_props(ids[1], p, true);
    crate::shell::engine::frames::sync(&mut e, &mut s);
    e.apply(&mut s, &Action::Other(crate::shell::comps_ui::ADD.into()));
    s.comps[1].name = "Night".into();
    // back to the first: both layers at once, one undo step
    e.apply(
        &mut s,
        &Action::Other(format!("{}0", crate::shell::comps_ui::APPLY)),
    );
    let props = |e: &Engine, id: u32| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    };
    assert!(props(&e, ids[0]).visible);
    assert_eq!(props(&e, ids[1]).blend, brush::Blend::Normal);
    assert!(s.layers[0].visible, "the panel follows");
    assert!(e.painter.undo());
    assert!(!props(&e, ids[0]).visible);
    assert_eq!(props(&e, ids[1]).opacity, 0.5);
    // saved and opened
    let out = d.join("comps.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.comps.len(), 2);
    assert_eq!(s2.comps[1].name, "Night");
    comps::apply(&mut e2, &mut s2, 0);
    assert!(e2.painter.layers().iter().all(|l| l.props.visible));
    comps::apply(&mut e2, &mut s2, 1);
    assert!(e2.painter.layers().iter().any(|l| !l.props.visible));
    assert!(
        e2.painter
            .layers()
            .iter()
            .any(|l| l.props.blend == brush::Blend::Multiply && l.props.opacity == 0.5)
    );
}

/// A selection kept with the project, soft edges and all: saved, opened and loaded again.
#[test]
fn a_saved_selection_comes_back_with_the_project() {
    use crate::shell::engine::saved_sel::{LOAD, SAVE};
    let d = dir("saved-selection");
    let (mut e, mut s) = engine();
    e.apply(&mut s, &Action::Other(SAVE.into()));
    assert!(s.selections.is_empty(), "nothing selected: nothing kept");
    e.painter.select_all();
    e.painter.feather_selection(4.0);
    let mask = e.painter.selection_mask();
    e.apply(&mut s, &Action::Other(SAVE.into()));
    assert_eq!(s.selections.len(), 1);
    assert_eq!(s.selections[0].name, "Selection 1");
    e.apply(&mut s, &Action::Other("Deselect".into()));
    assert!(!e.painter.has_selection());
    let out = d.join("sel.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.selections.len(), 1);
    e2.apply(&mut s2, &Action::Other(format!("{LOAD}Selection 1")));
    assert_eq!(e2.painter.selection_mask(), mask);
    assert!(s2.tooling.selection.is_some(), "its outline shows");
    e2.apply(
        &mut s2,
        &Action::Other(crate::shell::engine::saved_sel::FORGET.into()),
    );
    assert!(s2.selections.is_empty());
}

/// A smart layer: made, scaled down and up again (sharp: drawn from its source), saved
/// and opened again with its source and matrix.
#[test]
fn a_smart_layer_stays_sharp_and_is_saved() {
    let d = dir("smart-layer");
    let (mut e, mut s) = engine();
    // an animated layer can't be one
    let anim = s.sheet.tracks.iter().position(|t| t.drawings().len() > 1);
    if let Some(a) = anim {
        s.active_layer = a;
        e.painter.set_active_layer(s.sheet.tracks[a].layer);
        e.apply(&mut s, &Action::Other("Layer: make smart".into()));
        assert!(!s.layers[a].smart);
    }
    let i = (0..s.layers.len())
        .find(|&i| s.sheet.tracks[i].drawings().len() <= 1 && !s.layers[i].adjust)
        .expect("a still layer");
    s.active_layer = i;
    e.painter.set_active_layer(s.sheet.tracks[i].layer);
    e.apply(&mut s, &Action::Other("Layer: make smart".into()));
    let id = s.sheet.tracks[i].layer;
    assert!(s.layers[i].smart, "{}", s.project.note);
    assert_eq!(s.sheet.tracks[i].kind, 'S');
    let src = e.painter.smart_of(id).unwrap().tiles().count();
    // scaled by half about the middle and kept (the engine's transform, as the tool keeps it)
    if !e.painter.transform_begin().is_empty() {
        assert!(
            e.painter
                .transform_preview([0.5, 0.0, 0.0, 0.5, 10.0, 10.0])
        );
        assert!(e.painter.transform_commit());
    }
    let m = e.painter.smart_of(id).unwrap().m;
    let out = d.join("smart.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    let sm = p
        .manifest
        .layers
        .iter()
        .find_map(|l| l.smart.clone())
        .unwrap();
    assert_eq!(sm.matrix, m);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let j = s2
        .layers
        .iter()
        .position(|l| l.smart)
        .expect("a smart layer");
    let id2 = s2.sheet.tracks[j].layer;
    let back = e2.painter.smart_of(id2).unwrap();
    assert_eq!(back.m, m);
    assert_eq!(back.tiles().count(), src);
    // Convert to pixels makes it plain
    s2.active_layer = j;
    e2.painter.set_active_layer(id2);
    e2.apply(&mut s2, &Action::Other("Layer: to pixels".into()));
    assert!(e2.painter.smart_of(id2).is_none());
}

/// A live copy: made from a still layer, following a stroke on it, saved and opened
/// again still following; Convert to pixels makes it plain.
#[test]
fn a_live_copy_follows_its_layer_and_is_saved() {
    let d = dir("live-copy");
    let (mut e, mut s) = engine();
    let i = (0..s.layers.len())
        .find(|&i| s.sheet.tracks[i].drawings().len() <= 1 && !s.layers[i].adjust)
        .expect("a still layer");
    s.active_layer = i;
    let src = s.sheet.tracks[i].layer;
    e.painter.set_active_layer(src);
    e.apply(&mut s, &Action::Other("Layer: live copy".into()));
    let j = s
        .layers
        .iter()
        .position(|l| l.live_copy)
        .expect("a live copy");
    let copy = s.sheet.tracks[j].layer;
    assert_eq!(s.sheet.tracks[j].kind, 'S');
    let ink = |e: &Engine, id: u32| {
        e.painter
            .layer_rgba(id)
            .chunks(4)
            .filter(|p| p[3] > 0)
            .count()
    };
    // a stroke on the source: the copy follows
    e.painter.set_active_layer(src);
    s.active_layer = s.sheet.tracks.iter().position(|t| t.layer == src).unwrap();
    s.tool = crate::state::Tool::Brush;
    // (the demo's still layer is locked)
    let k = s.active_layer;
    s.layers[k].locked = false;
    crate::shell::engine::frames::sync(&mut e, &mut s);
    let before = ink(&e, copy);
    // (in the corner, where nothing is painted yet)
    let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
    e.down(&s, w - 140.0, h - 20.0, 0.8, (0.0, 0.0), 0);
    for k in 1..20 {
        e.moved(w - 140.0 + k as f32 * 6.0, h - 20.0, 0.8, (0.0, 0.0), k * 8);
    }
    e.up();
    e.painter.flush();
    assert!(ink(&e, copy) > before, "it follows");
    assert_eq!(ink(&e, copy), ink(&e, src));
    let out = d.join("copy.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let p = ppstudio::Project::open(&out).unwrap();
    assert!(p.manifest.layers.iter().any(|l| l.copy_of.is_some()));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let j2 = s2
        .layers
        .iter()
        .position(|l| l.live_copy)
        .expect("still a live copy");
    let copy2 = s2.sheet.tracks[j2].layer;
    let src2 = e2
        .painter
        .layers()
        .iter()
        .find(|l| l.id == copy2)
        .unwrap()
        .props
        .copy_of;
    assert_ne!(src2, 0);
    assert_eq!(ink(&e2, copy2), ink(&e2, src2));
    // Convert to pixels
    e2.painter.set_active_layer(copy2);
    s2.active_layer = j2;
    e2.apply(&mut s2, &Action::Other("Layer: to pixels".into()));
    assert_eq!(
        e2.painter
            .layers()
            .iter()
            .find(|l| l.id == copy2)
            .unwrap()
            .props
            .copy_of,
        0
    );
}

/// A linked picture: placed from its file in the middle of the canvas, read again when the
/// file changes on disk, saved and opened still linked.
#[test]
fn a_linked_picture_follows_its_file() {
    use crate::shell::engine::link::{Link, place, tick};
    let d = dir("linked-picture");
    let file = d.join("sky.png");
    let write = |rgb: [u8; 3], when: u64| {
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
        img.save(&file).unwrap();
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(when))
            .unwrap();
    };
    write([255, 0, 0], 1_000_000);
    let (mut e, mut s) = engine();
    place(&mut e, file.clone());
    let wait = |e: &mut Engine, s: &mut State, until: &dyn Fn(&Engine) -> bool| {
        let mut t = Instant::now();
        for _ in 0..400 {
            if until(e) {
                return;
            }
            t += Duration::from_secs(3);
            tick(e, s, t);
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("waited too long");
    };
    wait(&mut e, &mut s, &|e| {
        e.painter.layers().iter().any(|l| !l.props.link.is_empty())
    });
    let id = e
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.link.is_empty())
        .unwrap()
        .id;
    let link = Link::parse(
        &e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .link,
    )
    .unwrap();
    let (cw, ch) = (e.painter.width() as i32, e.painter.height() as i32);
    assert_eq!(
        (link.x, link.y, link.w, link.h),
        ((cw - 40) / 2, (ch - 20) / 2, 40, 20)
    );
    let i = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
    assert!(s.layers[i].linked);
    assert_eq!(s.sheet.tracks[i].kind, 'S');
    let px = |e: &Engine| {
        let rgba = e.painter.layer_rgba(id);
        let (x, y) = ((cw / 2) as usize, (ch / 2) as usize);
        let k = (y * cw as usize + x) * 4;
        [rgba[k], rgba[k + 1], rgba[k + 2]]
    };
    assert_eq!(px(&e), [255, 0, 0]);
    // the file changed on disk: read again
    write([0, 0, 255], 2_000_000);
    wait(&mut e, &mut s, &|e| px(e) == [0, 0, 255]);
    // saved and opened: still linked
    let out = d.join("linked.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let l = e2
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.link.is_empty())
        .expect("linked");
    assert_eq!(Link::parse(&l.props.link).unwrap().path, file);
    assert!(s2.layers.iter().any(|l| l.linked));
}

/// A layered Photoshop file placed linked: its layers in a group, ready to rig; the file saved
/// again, only the layers that changed are redrawn, in the drawing the bones bend, and what
/// was done to them here stays. Saved and opened, still linked.
#[test]
fn a_linked_layered_file_updates_layer_by_layer_under_its_rig() {
    use crate::shell::engine::bones;
    use crate::shell::engine::link::{Link, place, tick};
    use krayumi_export::psd::{PsdItem, PsdLayer, write_psd};
    let d = dir("linked-layers");
    let file = d.join("hero.psd");
    let (w, h) = (64u32, 48u32);
    let write = |layers: &[(&str, [u8; 4])], when: u64| {
        let items: Vec<PsdItem> = layers
            .iter()
            .map(|(n, _)| {
                PsdItem::Layer(PsdLayer {
                    name: (*n).into(),
                    opacity: 1.0,
                    blend: "normal".into(),
                    visible: true,
                    clip: false,
                    info: vec![],
                })
            })
            .collect();
        let px: Vec<Vec<u8>> = layers
            .iter()
            .map(|l| l.1.repeat((w * h) as usize))
            .collect();
        let mut out = Vec::new();
        write_psd(&mut out, w, h, &px[0], &items, &mut |i| {
            (px[i].clone(), None)
        })
        .unwrap();
        std::fs::write(&file, out).unwrap();
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(when))
            .unwrap();
    };
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let green = [0, 200, 0, 255];
    write(&[("Body", red), ("Arm", red)], 1_000_000);
    let (mut e, mut s) = engine();
    let steps = e.painter.undo_depth();
    place(&mut e, file.clone());
    let mut t = Instant::now();
    let mut wait = |e: &mut Engine, s: &mut State, until: &dyn Fn(&Engine, &State) -> bool| {
        for _ in 0..400 {
            if until(e, s) {
                return;
            }
            t += Duration::from_secs(3);
            tick(e, s, t);
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("waited too long: {}", s.project.note);
    };
    let linked = |e: &Engine| -> Vec<(u32, Link)> {
        e.painter
            .layers()
            .iter()
            .filter_map(|l| Some((l.id, Link::parse(&l.props.link)?)))
            .collect()
    };
    wait(&mut e, &mut s, &|e, _| linked(e).len() == 2);
    e.tick(&mut s, Instant::now());
    let all = linked(&e);
    assert_eq!(all[1].1.layer.as_ref().unwrap().0, "Arm#1");
    assert_eq!(e.painter.undo_depth(), steps + 1, "one undo step");
    let arm = all[1].0;
    let ti = s.sheet.tracks.iter().position(|t| t.layer == arm).unwrap();
    assert_eq!(s.sheet.tracks[ti].kind, 'C', "a layer to animate");
    // rigged, posed and made: the layer shows other drawings than its own
    s.active_layer = ti;
    s.frame = 0;
    let rest = s.sheet.tracks[ti].drawing_at(0);
    for a in [
        bones::OPEN.to_string(),
        format!("{}10 20 30 20", bones::ADD),
        format!("{}0", bones::KEY),
    ] {
        e.apply(&mut s, &Action::Other(a));
    }
    s.frame = 4;
    e.apply(&mut s, &Action::Other(format!("{}0.4", bones::KEY)));
    e.apply(&mut s, &Action::Other(bones::MAKE.into()));
    e.tick(&mut s, Instant::now());
    let made = s.sheet.tracks[ti].drawing_at(4);
    assert_ne!(made, rest);
    let mid = |e: &mut Engine, d: u32| {
        crate::shell::engine::frames::load_drawings(e, &[d]);
        let (w, h) = (e.painter.width(), e.painter.height());
        let k = ((h / 2 * w + w / 2) * 4) as usize;
        e.painter.drawing_rgba(d)[k..k + 4].to_vec()
    };
    let body = e.painter.layer_drawing(all[0].0);
    // the arm painted blue in the file, a hat added
    write(&[("Body", red), ("Arm", blue), ("Hat", green)], 2_000_000);
    wait(&mut e, &mut s, &|e, _| linked(e).len() == 3);
    e.tick(&mut s, Instant::now());
    assert_eq!(mid(&mut e, rest), blue, "the drawing the bones bend");
    assert_eq!(mid(&mut e, body), red);
    assert_eq!(
        s.sheet
            .tracks
            .iter()
            .find(|t| t.layer == arm)
            .unwrap()
            .drawing_at(4),
        made
    );
    assert!(
        s.project.note.contains("Make the frames"),
        "{}",
        s.project.note
    );
    assert_eq!(s.rigs[&arm].keys.len(), 2);
    // a layer gone from the file stays here; saved half way: left alone
    write(&[("Arm", blue)], 3_000_000);
    wait(&mut e, &mut s, &|e, _| {
        linked(e).iter().all(|l| l.1.modified == 3_000_000_000)
    });
    assert_eq!(linked(&e).len(), 3);
    std::fs::write(&file, b"8BPS half").unwrap();
    for k in 0..20 {
        tick(
            &mut e,
            &mut s,
            Instant::now() + Duration::from_secs(5000 + 3 * k),
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(mid(&mut e, rest), blue);
    // saved and opened: still linked
    let out = d.join("hero.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let again = linked(&e2);
    assert_eq!(again.len(), 3);
    assert!(
        again
            .iter()
            .any(|l| l.1.layer.as_ref().unwrap().0 == "Arm#1")
    );
}

/// A shape layer: dragged out with the Shape tool (Shape layer on), its fill changed in its
/// window (one undo step), saved and opened still editable, exported as SVG, made plain.
#[test]
fn a_shape_layer_stays_editable() {
    use crate::shell::engine::shapes::{ShapeSpec, svg, tick};
    use crate::shell::engine::tools::ShapeKind;
    let d = dir("shape-layer");
    let (mut e, mut s) = engine();
    s.tool = crate::state::Tool::Shape;
    s.tooling.shape_kind = ShapeKind::Rectangle;
    s.tooling.shape_layer = true;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    let at = |x: f32, y: f32| crate::shell::engine::Sample {
        x,
        y,
        pressure: 0.5,
        tilt: (0.0, 0.0),
        ms: 0,
    };
    use crate::shell::engine::Phase;
    e.pointer(&mut s, Phase::Down, at(40.0, 40.0));
    e.pointer(&mut s, Phase::Move, at(120.0, 90.0));
    e.pointer(&mut s, Phase::Up, at(120.0, 90.0));
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.shape.is_empty())
        .expect("a shape layer");
    let id = l.id;
    let sh = ShapeSpec::parse(&l.props.shape).unwrap();
    assert_eq!((sh.kind, sh.a, sh.b), (0, (40.0, 40.0), (120.0, 90.0)));
    let i = s.sheet.tracks.iter().position(|t| t.layer == id).unwrap();
    assert!(s.layers[i].shape);
    assert_eq!(s.sheet.tracks[i].kind, 'S');
    let px = |e: &Engine| {
        let w = e.painter.width() as usize;
        let rgba = e.painter.layer_rgba(id);
        let k = (60 * w + 80) * 4;
        [rgba[k], rgba[k + 1], rgba[k + 2], rgba[k + 3]]
    };
    assert_eq!(px(&e), [255, 0, 0, 255]);
    // its window: blue, kept as one step
    s.dialogs.shape.show(id, "Rectangle");
    tick(&mut e, &mut s);
    s.dialogs.shape.set.fill = Some([0.0, 0.0, 1.0]);
    tick(&mut e, &mut s);
    assert_eq!(px(&e), [0, 0, 255, 255], "shown live");
    s.dialogs.shape.open = false;
    tick(&mut e, &mut s);
    assert!(e.painter.undo());
    assert_eq!(px(&e), [255, 0, 0, 255]);
    assert!(e.painter.redo());
    // saved and opened
    let out = d.join("shape.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let l2 = e2
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.shape.is_empty())
        .expect("still a shape");
    assert_eq!(
        ShapeSpec::parse(&l2.props.shape).unwrap().fill,
        Some([0.0, 0.0, 1.0])
    );
    assert!(
        svg(&e2)
            .contains(r##"<rect x="40" y="40" width="80" height="50" rx="0" fill="#0000ff"/>"##)
    );
    let id2 = l2.id;
    e2.painter.set_active_layer(id2);
    e2.apply(&mut s2, &Action::Other("Layer: to pixels".into()));
    assert!(
        e2.painter
            .layers()
            .iter()
            .find(|l| l.id == id2)
            .unwrap()
            .props
            .shape
            .is_empty()
    );
}

/// A pen path made a shape layer: filled when closed, saved and opened still a path,
/// changed to open (outlined) in its window, exported as an SVG path.
#[test]
fn a_pen_path_becomes_a_shape_layer() {
    use crate::shell::engine::shapes::{PATH, ShapeSpec, svg, tick};
    use crate::shell::engine::tools::pen::{PenPath, corner};
    let d = dir("path-shape");
    let (mut e, mut s) = engine();
    s.tool = crate::state::Tool::Pen;
    s.colour = [0.0, 1.0, 0.0, 1.0];
    s.tooling.pen = PenPath {
        anchors: vec![
            corner((40.0, 140.0)),
            corner((100.0, 40.0)),
            corner((160.0, 140.0)),
        ],
        closed: true,
    };
    e.apply(&mut s, &Action::Other("Pen: shape".into()));
    assert!(s.tooling.pen.anchors.is_empty(), "the path is used up");
    let l = e
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.shape.is_empty())
        .expect("a shape layer");
    let id = l.id;
    let sh = ShapeSpec::parse(&l.props.shape).unwrap();
    assert_eq!((sh.kind, sh.closed, sh.path.len()), (PATH, true, 3));
    let px = |e: &Engine, x: usize, y: usize| {
        let w = e.painter.width() as usize;
        let rgba = e.painter.layer_rgba(id);
        rgba[(y * w + x) * 4 + 3]
    };
    assert_eq!(px(&e, 100, 110), 255, "filled");
    // saved and opened: still a path
    let out = d.join("path.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let l2 = e2
        .painter
        .layers()
        .iter()
        .find(|l| !l.props.shape.is_empty())
        .expect("still a shape");
    let id2 = l2.id;
    assert_eq!(ShapeSpec::parse(&l2.props.shape).unwrap(), sh);
    // opened up in its window: outlined, no longer filled inside
    s2.dialogs.shape.show(id2, "Path");
    tick(&mut e2, &mut s2);
    s2.dialogs.shape.set.closed = false;
    s2.dialogs.shape.set.fill = None;
    s2.dialogs.shape.set.stroke = Some([0.0, 0.0, 0.0]);
    tick(&mut e2, &mut s2);
    s2.dialogs.shape.open = false;
    tick(&mut e2, &mut s2);
    let w = e2.painter.width() as usize;
    let rgba = e2.painter.layer_rgba(id2);
    assert_eq!(rgba[(110 * w + 100) * 4 + 3], 0, "open: not filled");
    assert!(svg(&e2).contains(r#"<path d="M40 140 C"#));
    assert!(e2.painter.undo(), "one step");
}

/// Artboards: the first is the whole canvas, the next goes beside it (the canvas grows, one
/// undo step), kept with the project, following the drawing when the canvas changes, each
/// exported as its own PNG.
#[test]
fn artboards_grow_the_canvas_are_kept_and_exported() {
    use crate::shell::engine::artboards::{ADD, Artboard, GAP, file_for};
    let d = dir("artboards");
    let (mut e, mut s) = engine();
    let (w, h) = (e.painter.width(), e.painter.height());
    e.apply(&mut s, &Action::Other(ADD.into()));
    assert_eq!(
        s.artboards,
        vec![Artboard {
            name: "Artboard 1".into(),
            x: 0,
            y: 0,
            w,
            h
        }]
    );
    e.apply(&mut s, &Action::Other(ADD.into()));
    assert_eq!(s.artboards.len(), 2);
    assert_eq!(s.artboards[1].x, w as i32 + GAP);
    assert_eq!(e.painter.width(), 2 * w + GAP as u32, "the canvas grew");
    assert_eq!(e.painter.height(), h);
    // saved and opened
    let out = d.join("sheet.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.artboards, s.artboards);
    // exported: one PNG each, its size
    let png = d.join("Sheet.png");
    e2.apply(&mut s2, &Action::Other(super::ARTBOARDS.into()));
    let n = super::super::artboards::export(&e2, &s2, &png).unwrap();
    assert_eq!(n, 2);
    let one = image::open(file_for(&png, "Artboard 2")).unwrap();
    assert_eq!((one.width(), one.height()), (w, h));
    // a new project has none
    carry_out(&mut e2, &mut s2, Then::New);
    assert!(s2.artboards.is_empty());
}

/// Canvas size moves shape layers with the drawing (drawn again, still editable).
#[test]
fn shape_layers_follow_the_canvas_size() {
    use crate::shell::engine::canvas_size::{Plan, apply};
    use crate::shell::engine::shapes::{ShapeSpec, make};
    let (mut e, mut s) = engine();
    s.colour = [1.0, 0.0, 0.0, 1.0];
    let id = make(&mut e, &mut s, 1, (40.0, 40.0), (120.0, 100.0));
    assert_ne!(id, 0);
    let (w, h) = (e.painter.width(), e.painter.height());
    let plan = Plan {
        from: (w, h),
        to: (w + 100, h + 50),
        scale: false,
        dx: 100,
        dy: 50,
        map: None,
    };
    apply(&mut e, &mut s, &plan).unwrap();
    let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
    let sh = ShapeSpec::parse(&l.props.shape).unwrap();
    assert_eq!((sh.a, sh.b), ((140.0, 90.0), (220.0, 150.0)));
    let cw = e.painter.width() as usize;
    let rgba = e.painter.layer_rgba(id);
    assert_eq!(rgba[(120 * cw + 180) * 4 + 3], 255, "drawn where it went");
    assert!(e.painter.undo(), "one step");
    let l = e.painter.layers().iter().find(|l| l.id == id).unwrap();
    let sh = ShapeSpec::parse(&l.props.shape).unwrap();
    assert_eq!(sh.a, (40.0, 40.0));
}

/// 3D painting: an OBJ with its material's picture opened (the picture a new layer), the
/// view drawn, the pen on the model painting the canvas where the model shows it (a seam
/// starting the stroke again), saved and opened with the model and its view, exported as
/// OBJ + MTL + PNG; a GLB opened too.
#[test]
fn a_3d_model_is_painted_through_its_view_kept_and_exported() {
    use crate::shell::engine::paint3d::{self, raster::Camera};
    use crate::shell::engine::{Phase, Sample};
    let d = dir("paint3d");
    let (mut e, mut s) = engine();
    // a square facing the view, its picture green
    std::fs::write(
        d.join("sq.obj"),
        "mtllib sq.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
    )
    .unwrap();
    std::fs::write(d.join("sq.mtl"), "newmtl a\nmap_Kd green.png\n").unwrap();
    image::save_buffer(
        d.join("green.png"),
        &[0, 200, 0, 255].repeat(16),
        4,
        4,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let layers = e.painter.layers().len();
    paint3d::place(&mut e, &mut s, &d.join("sq.obj"));
    assert!(s.paint3d.source.is_some(), "{}", s.project.note);
    assert!(s.paint3d.open);
    assert_eq!(
        e.painter.layers().len(),
        layers + 1,
        "its picture is a layer"
    );
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let tex = e.painter.layer_rgba(e.painter.active_layer());
    assert_eq!(&tex[(h / 2 * w + w / 2) * 4..][..4], &[0, 200, 0, 255]);
    // the view, square on
    s.paint3d.cam = Camera {
        yaw: 0.0,
        pitch: 0.0,
        dist: 2.0,
        light: 0.0,
    };
    s.paint3d.size = (200, 200);
    paint3d::tick(&mut e, &mut s);
    let sh = s.paint3d.shown.clone().expect("drawn");
    assert_eq!((sh.w, sh.h), (200, 200));
    let mid = (sh.uv.len() / 2) + 100;
    assert!(!sh.uv[mid][0].is_nan(), "the model in the middle");
    let area = krayumi_ui::ui::Rect::new(1000.0, 100.0, 200.0, 200.0);
    s.paint3d.area = Some(area);
    let c = paint3d::canvas_point(&s, area, 1100.0, 200.0).unwrap();
    assert!((c.0 - w as f32 / 2.0).abs() < w as f32 * 0.02, "{c:?}");
    assert!(
        paint3d::canvas_point(&s, area, 1002.0, 102.0).is_none(),
        "the desk"
    );
    assert!(paint3d::press_on(&s, 1100.0, 200.0).is_some());
    // the pen on the model: red on a new layer, where the model shows it
    e.apply(&mut s, &Action::NewLayer);
    let id = e.painter.active_layer();
    s.tool = crate::state::Tool::Brush;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    s.paint3d.pen_on = Some(area);
    let smp = |s: &State, x: f32, y: f32| {
        let (dx, dy) = crate::shell::refs::doc_point(s, area, x, y);
        Sample {
            x: dx,
            y: dy,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: 0,
        }
    };
    s.paint3d.last = paint3d::canvas_point(&s, area, 1080.0, 200.0);
    let p = smp(&s, 1080.0, 200.0);
    paint3d::pointer(&mut e, &mut s, Phase::Down, p, (1080.0, 200.0));
    for i in 0..=20 {
        let x = 1080.0 + i as f32 * 2.0;
        let p = smp(&s, x, 200.0);
        paint3d::pointer(&mut e, &mut s, Phase::Move, p, (x, 200.0));
    }
    // off the model: nothing more
    let p = smp(&s, 1002.0, 102.0);
    paint3d::pointer(&mut e, &mut s, Phase::Move, p, (1002.0, 102.0));
    let p = smp(&s, 1120.0, 200.0);
    paint3d::pointer(&mut e, &mut s, Phase::Up, p, (1120.0, 200.0));
    s.paint3d.pen_on = None;
    e.tick(&mut s, Instant::now());
    let px = e.painter.layer_rgba(id);
    let at = |x: usize, y: usize| px[(y * w + x) * 4 + 3];
    assert!(at(w / 2, h / 2) > 0, "painted in the middle of the canvas");
    assert_eq!(at(10, 10), 0, "not where the pen went off the model");
    // a far jump is a seam: the stroke ends and starts again (nothing drawn across it)
    e.apply(&mut s, &Action::NewLayer);
    let id = e.painter.active_layer();
    s.paint3d.pen_on = Some(area);
    s.paint3d.last = paint3d::canvas_point(&s, area, 1020.0, 120.0);
    let p = smp(&s, 1020.0, 120.0);
    paint3d::pointer(&mut e, &mut s, Phase::Down, p, (1020.0, 120.0));
    let p = smp(&s, 1180.0, 280.0);
    paint3d::pointer(&mut e, &mut s, Phase::Move, p, (1180.0, 280.0));
    let p = smp(&s, 1180.0, 280.0);
    paint3d::pointer(&mut e, &mut s, Phase::Up, p, (1180.0, 280.0));
    s.paint3d.pen_on = None;
    e.tick(&mut s, Instant::now());
    let px = e.painter.layer_rgba(id);
    let a = paint3d::canvas_point(&s, area, 1020.0, 120.0).unwrap();
    let b = paint3d::canvas_point(&s, area, 1180.0, 280.0).unwrap();
    let alpha = |p: (f32, f32)| px[(p.1 as usize * w + p.0 as usize) * 4 + 3];
    assert!(alpha(a) > 0 && alpha(b) > 0, "both ends painted");
    assert_eq!(
        alpha(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)),
        0,
        "not across the seam"
    );
    // saved and opened: the model and how it's seen
    let out = d.join("model.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.paint3d.source, s.paint3d.source);
    assert_eq!(s2.paint3d.cam, s.paint3d.cam);
    assert!(s2.paint3d.open);
    // exported: the OBJ reads back, its texture the canvas
    let obj = d.join("out.obj");
    paint3d::export(&e2, &s2, &obj).unwrap();
    let back = paint3d::mesh::parse_obj(&std::fs::read_to_string(&obj).unwrap()).unwrap();
    assert_eq!(back.triangles(), 2);
    assert!(
        std::fs::read_to_string(d.join("out.mtl"))
            .unwrap()
            .contains("map_Kd out texture.png")
    );
    let png = image::open(d.join("out texture.png")).unwrap();
    assert_eq!((png.width() as usize, png.height() as usize), (w, h));
    // removed; a GLB instead
    e2.apply(&mut s2, &Action::Other(paint3d::REMOVE.into()));
    assert!(s2.paint3d.source.is_none());
    std::fs::write(d.join("tri.glb"), paint3d::mesh::tests::triangle_glb()).unwrap();
    paint3d::place(&mut e2, &mut s2, &d.join("tri.glb"));
    assert_eq!(s2.paint3d.source.as_ref().unwrap().name, "tri");
    // a new project has none
    carry_out(&mut e2, &mut s2, Then::New);
    assert!(s2.paint3d.source.is_none());
}

/// The 3D view shows a stroke while it's painted (stamped on its texture), then the
/// painter's own pixels once it ends.
#[test]
fn the_3d_view_shows_the_stroke_as_it_is_painted() {
    use crate::shell::engine::paint3d::{self, raster::Camera};
    use crate::shell::engine::{Phase, Sample};
    let d = dir("paint3d-live");
    let (mut e, mut s) = engine();
    std::fs::write(
        d.join("sq.obj"),
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
    )
    .unwrap();
    paint3d::place(&mut e, &mut s, &d.join("sq.obj"));
    s.paint3d.cam = Camera {
        yaw: 0.0,
        pitch: 0.0,
        dist: 2.0,
        light: 0.0,
    };
    s.paint3d.size = (200, 200);
    paint3d::tick(&mut e, &mut s);
    let red_at_middle = |s: &State| {
        let sh = s.paint3d.shown.as_ref().unwrap();
        let i = (100 * sh.w as usize + 100) * 4;
        // (the desk-grey base is ~235 in each; red paint takes green and blue down)
        sh.rgba[i] > 150 && sh.rgba[i + 1] < 140
    };
    assert!(!red_at_middle(&s));
    e.apply(&mut s, &Action::NewLayer);
    s.tool = crate::state::Tool::Brush;
    s.colour = [1.0, 0.0, 0.0, 1.0];
    s.set_brush_px(60.0);
    let area = krayumi_ui::ui::Rect::new(0.0, 0.0, 200.0, 200.0);
    s.paint3d.area = Some(area);
    s.paint3d.pen_on = Some(area);
    let smp = |s: &State, x: f32| {
        let (dx, dy) = crate::shell::refs::doc_point(s, area, x, 100.0);
        Sample {
            x: dx,
            y: dy,
            pressure: 1.0,
            tilt: (0.0, 0.0),
            ms: 0,
        }
    };
    s.paint3d.last = paint3d::canvas_point(&s, area, 90.0, 100.0);
    let p = smp(&s, 90.0);
    paint3d::pointer(&mut e, &mut s, Phase::Down, p, (90.0, 100.0));
    for x in [94.0, 98.0, 102.0, 106.0, 110.0] {
        let p = smp(&s, x);
        paint3d::pointer(&mut e, &mut s, Phase::Move, p, (x, 100.0));
    }
    assert!(e.is_stroking());
    paint3d::tick_live(&mut e, &mut s);
    assert!(red_at_middle(&s), "shown while painted");
    let p = smp(&s, 110.0);
    paint3d::pointer(&mut e, &mut s, Phase::Up, p, (110.0, 100.0));
    s.paint3d.pen_on = None;
    e.tick(&mut s, Instant::now());
    s.tooling.refs.picture_changes += 1;
    std::thread::sleep(std::time::Duration::from_millis(130));
    paint3d::tick(&mut e, &mut s);
    assert!(s.paint3d.live.is_empty(), "the stamps went");
    assert!(red_at_middle(&s), "the painter's pixels now");
}

/// The moodboard is kept in the project: its pictures as reference pictures (once each),
/// where everything is in `extra.moodboard`; a new project starts with an empty board.
#[test]
fn the_moodboard_is_kept_in_the_project() {
    let d = dir("moodboard");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let (w, h) = (48u32, 24u32);
    let mut png = Vec::new();
    image::RgbaImage::from_raw(w, h, picture(w, h, 7))
        .unwrap()
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    s.board.open = true;
    crate::shell::moodboard_ui::take_picture(&mut s, "sky.png", png.clone()).unwrap();
    crate::shell::moodboard_ui::add_note(&mut s.board);
    s.board.items[1].text = "Dusk, warm rim light".into();
    crate::shell::moodboard_ui::add_chip(&mut s.board, [0.9, 0.5, 0.2]);
    s.board.items[0].grey = true;
    let out = d.join("with board.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    assert_eq!(back.manifest.references.len(), 1);
    assert!(back.manifest.extra.get("moodboard").is_some());
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out));
    assert_eq!(s2.board.items, s.board.items);
    assert_eq!(s2.tooling.refs.pics.len(), 1);
    assert_eq!(s2.board.items[0].file, s2.tooling.refs.pics[0].file);
}

/// The gamut mask on the wheel is kept with the project (turned as it was); a mask file
/// exported imports again into your masks.
#[test]
fn the_gamut_mask_is_kept_with_the_project_and_its_file_imports() {
    let d = dir("gamut");
    let (mut e, mut s) = engine();
    assert!(crate::shell::gamut_ui::picked(&mut s, "Triad"));
    crate::shell::gamut_ui::turn(&mut s, 75.0);
    let out = d.join("mask.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.gamut, s.gamut);
    assert_eq!(s2.gamut.as_ref().unwrap().turn, 75.0);
    // no mask: none comes back
    crate::shell::gamut_ui::set(&mut s2, None);
    let out2 = d.join("nomask.ppstudio");
    assert!(save_to(&mut e2, &mut s2, &out2));
    let (mut e3, mut s3) = engine();
    assert!(open_path(&mut e3, &mut s3, &out2));
    assert!(s3.gamut.is_none());
    // a mask file: written, read into your masks and onto the wheel
    let file = d.join("triad.krayumi-mask");
    std::fs::write(
        &file,
        crate::shell::gamut::to_file(s.gamut.as_ref().unwrap()),
    )
    .unwrap();
    let name = import_gamut(&mut s3, &file).unwrap();
    assert_eq!(name, "Triad (mine)", "a ready-made name isn't taken over");
    assert_eq!(s3.settings.gamut_masks.len(), 1);
    assert_eq!(s3.gamut.as_ref().unwrap().turn, 75.0);
    std::fs::write(&file, "nonsense").unwrap();
    assert!(import_gamut(&mut s3, &file).is_err());
}

/// The colour mixer's pad and slots are kept with the project when Keep with the project
/// is on, and left out when it's off.
#[test]
fn the_mixer_pad_is_kept_with_the_project_when_asked() {
    let d = dir("mixer");
    let (mut e, mut s) = engine();
    s.mixer.paint(40.0, 40.0, [0.2, 0.5, 0.9]);
    s.mixer.save_slot();
    let out = d.join("mix.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.mixer.pad, s.mixer.pad);
    assert_eq!(s2.mixer.slots.len(), 1);
    s2.mixer.keep = false;
    let out2 = d.join("nomix.ppstudio");
    assert!(save_to(&mut e2, &mut s2, &out2));
    let (mut e3, mut s3) = engine();
    assert!(open_path(&mut e3, &mut s3, &out2));
    assert!(s3.mixer.is_empty() && s3.mixer.slots.is_empty());
}

#[test]
fn the_drawing_library_is_saved_with_drawings_no_frame_shows() {
    let d = dir("library");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let li = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.kind == 'C')
        .expect("a cel layer");
    let layer = s.sheet.tracks[li].layer;
    let on_frame = s.sheet.tracks[li].cels[0].drawing;
    // a drawing no frame shows, only the library
    let spare = e.painter.new_drawing();
    let (w, h) = (e.painter.width(), e.painter.height());
    let px = picture(w, h, 7);
    e.painter.put_drawing(spare, &px);
    // (as the painter keeps it: linear light, so see-through edges round)
    let px = e.painter.drawing_rgba(spare);
    s.library = vec![crate::shell::engine::library::LibSet {
        name: "Hands".into(),
        layer,
        items: vec![("open".into(), on_frame), ("fist".into(), spare)],
    }];
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let back = Project::open(&out).unwrap();
    let lib = &back.manifest.timeline.library;
    assert_eq!(lib.len(), 1);
    assert_eq!(lib[0].name, "Hands");
    assert_eq!(
        lib[0]
            .items
            .iter()
            .map(|i| i.label.as_str())
            .collect::<Vec<_>>(),
        ["open", "fist"]
    );
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    assert_eq!(s2.library.len(), 1);
    let fist = s2.library[0].items[1].1;
    crate::shell::engine::frames::load_drawings(&mut e2, &[fist]);
    let got = e2.painter.drawing_rgba(fist);
    assert!(got == px, "the spare drawing, kept");
}

#[test]
fn a_rig_is_saved_with_its_rest_drawing() {
    let d = dir("rig");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
    let layer = s.sheet.tracks[li].layer;
    let other = s
        .sheet
        .tracks
        .iter()
        .find(|t| t.layer != layer)
        .unwrap()
        .layer;
    // a rest drawing no frame shows
    let rest = e.painter.new_drawing();
    let (w, h) = (e.painter.width(), e.painter.height());
    e.painter.put_drawing(rest, &picture(w, h, 3));
    let px = e.painter.drawing_rgba(rest);
    use crate::shell::engine::bones::{Bone, PoseKey, Rig};
    let rig = Rig {
        bones: vec![
            Bone {
                head: (10.0, 10.0),
                tail: (50.0, 10.0),
                parent: None,
            },
            Bone {
                head: (50.0, 10.0),
                tail: (90.0, 10.0),
                parent: Some(0),
            },
        ],
        rest,
        keys: vec![
            PoseKey {
                frame: 0,
                turns: vec![0.0, 0.0],
                ease: "inout".into(),
            },
            PoseKey {
                frame: 11,
                turns: vec![0.1, 1.2],
                ease: "linear".into(),
            },
        ],
        step: 2,
        pins: [(other, 1usize)].into(),
        paint: vec![(1, 40.0, 12.0, 9.0)],
        springs: [(
            1usize,
            crate::shell::engine::bones::Spring {
                stiff: 0.25,
                damp: 0.5,
                gravity: 0.75,
            },
        )]
        .into(),
        sliders: vec![
            crate::shell::engine::bones::PoseSlider {
                name: "Head turn".into(),
                pad: true,
                poses: vec![crate::shell::engine::bones::SliderPose {
                    at: [1.0, 0.0],
                    turns: vec![0.2, -0.1],
                }],
                keys: vec![crate::shell::engine::bones::SliderKey {
                    frame: 3,
                    at: [0.5, -0.25],
                    ease: "inout".into(),
                }],
                swaps: vec![crate::shell::engine::bones::SliderSwap {
                    at: [1.0, 0.0],
                    layer: other,
                    drawing: "D7".into(),
                }],
                ..Default::default()
            },
            crate::shell::engine::bones::PoseSlider {
                name: "elbow bent".into(),
                shapes: vec![ppstudio::SliderShape {
                    at: 1.0,
                    deformer: 0,
                    moves: vec![[0.0, 0.0], [3.0, -2.0], [0.5, 0.0]],
                }],
                driver: Some(ppstudio::SliderDriver {
                    bone: 1,
                    from: 0.0,
                    to: -1.5,
                }),
                ..Default::default()
            },
        ],
        stretch: vec![ppstudio::StretchKey {
            frame: 4,
            lengths: vec![1.0, 1.6],
            ease: "inout".into(),
        }],
        plants: vec![ppstudio::Plant {
            bone: 1,
            from: 2,
            to: 9,
            at: [40.0, 60.0],
        }],
        live: vec![ppstudio::LiveWire {
            slider: 1,
            input: "mic".into(),
            amount: 1.5,
        }],
        wind: Some(ppstudio::Wind {
            angle: 180.0,
            strength: 0.4,
            gust: 0.5,
            last: 23,
        }),
        names: vec!["upper arm".into(), "forearm".into()],
        deformers: vec![crate::shell::engine::deform::Deformer {
            kind: "curve".into(),
            rest: vec![[10.0, 10.0], [50.0, 10.0], [90.0, 10.0]],
            cols: 0,
            reach: 12.0,
            keys: vec![crate::shell::engine::deform::DeformKey {
                frame: 2,
                pts: vec![[10.0, 10.0], [50.0, 20.0], [70.0, 40.0]],
                ease: "inout".into(),
            }],
            fixed_edge: true,
        }],
        root: vec![
            crate::shell::engine::bones::RootKey {
                frame: 0,
                at: (0.0, 0.0),
            },
            crate::shell::engine::bones::RootKey {
                frame: 6,
                at: (12.5, -3.0),
            },
        ],
    };
    s.rigs.insert(layer, rig.clone());
    s.cycles = vec![ppstudio::RigCycle {
        name: "Wave".into(),
        bones: vec![ppstudio::RigBone {
            head: [0.0, 0.0],
            tail: [10.0, 0.0],
            parent: None,
            spring: None,
            name: "arm".into(),
        }],
        frames: vec![ppstudio::CycleFrame {
            turns: vec![0.5],
            shift: [1.0, 2.0],
        }],
    }];
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let (l2, r2) = s2.rigs.iter().next().expect("the rig");
    assert_eq!(r2.bones, rig.bones);
    assert_eq!(r2.keys, rig.keys);
    assert_eq!(r2.step, 2);
    assert_eq!(r2.pins.len(), 1);
    assert_eq!(r2.paint, rig.paint);
    assert_eq!(r2.springs, rig.springs);
    assert_eq!(r2.sliders, rig.sliders);
    assert_eq!(r2.names, rig.names);
    assert_eq!(r2.root, rig.root);
    assert_eq!(r2.deformers, rig.deformers);
    assert_eq!(r2.stretch, rig.stretch);
    assert_eq!(r2.plants, rig.plants);
    assert_eq!(r2.wind, rig.wind);
    assert_eq!(r2.live, rig.live);
    assert_eq!(s2.cycles, s.cycles);
    assert!(s2.sheet.tracks.iter().any(|t| t.layer == *l2));
    crate::shell::engine::frames::load_drawings(&mut e2, &[r2.rest]);
    assert!(
        e2.painter.drawing_rgba(r2.rest) == px,
        "the rest drawing, kept"
    );
}

/// Parent layers and pivots (S23-T08) are saved with the project and read back.
#[test]
fn parents_and_pivots_are_saved() {
    let d = dir("parents");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    let ls: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
    assert!(ls.len() >= 2);
    s.parents.insert(ls[1], ls[0]);
    s.pivots.insert(ls[1], (12.5, 40.0));
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &out), "{}", s2.project.note);
    let name = |s: &State, l: u32| {
        let i = s.sheet.tracks.iter().position(|t| t.layer == l).unwrap();
        s.layers[i].name.clone()
    };
    let (c, p) = s2
        .parents
        .iter()
        .next()
        .map(|(c, p)| (*c, *p))
        .expect("a parent");
    assert_eq!(name(&s2, c), name(&s, ls[1]));
    assert_eq!(name(&s2, p), name(&s, ls[0]));
    assert_eq!(s2.pivots.get(&c), Some(&(12.5, 40.0)));
}

/// Export this palette…: Adobe's .ase unless the name says .gpl, and it reads back.
#[test]
fn a_palette_exports_as_ase_or_gpl_and_reads_back() {
    let d = dir("palette-export");
    let s = State::demo();
    let mut p = d.join("Mine");
    export_palette(&s, &mut p).unwrap();
    assert_eq!(p, d.join("Mine.ase"), ".ase added");
    let back = crate::shell::palette_files::read(&p).unwrap();
    assert_eq!(back[0].colours.len(), s.palette.len());
    let mut g = d.join("Mine.gpl");
    export_palette(&s, &mut g).unwrap();
    let back = crate::shell::palette_files::read(&g).unwrap();
    assert_eq!(back[0].name, s.palette_name);
    assert_eq!(back[0].colours[0].0, s.palette[0].0);
}

/// A palette file dropped on the window goes into the app palettes.
#[test]
fn a_dropped_palette_file_is_imported() {
    let d = dir("palette-drop");
    let f = d.join("Leaves.gpl");
    std::fs::write(&f, "GIMP Palette\n0 200 0 Leaf\n").unwrap();
    let (mut e, mut s) = engine();
    s.settings.app_palettes.clear();
    assert!(dropped(&mut e, &mut s, vec![f]));
    assert_eq!(s.settings.app_palettes.len(), 1);
    assert!(s.project.note.contains("Leaves"), "{}", s.project.note);
}

/// A 16K project for a live check (S18-T36): `PP_16K_OUT=<file> cargo test -p
/// krayumi-native make_16k -- --ignored`.
#[test]
#[ignore = "makes a file for a live check"]
fn make_16k() {
    let Ok(out) = std::env::var("PP_16K_OUT") else {
        return;
    };
    let mut p = Project::new("Krayumi 0.1.0", "2026-12-08T10:00:00Z", 16384, 16384, 24);
    p.manifest.layers = vec![layer(1, "Paper"), layer(2, "Ink")];
    p.save(std::path::Path::new(&out)).unwrap();
}

/// S18-T39: a PSD with a group inside a group and a Multiply group opens as it was: the
/// groups nest, the Multiply group darkens what's under it as one, and it all comes back
/// the same from the project file.
#[test]
fn nested_groups_and_a_multiply_group_open_and_save() {
    use krayumi_export::psd::{PsdDoc, PsdItem, PsdLayer};
    let d = dir("nested-groups");
    let (w, h) = (32u32, 24u32);
    let n = (w * h) as usize;
    let layer = |name: &str, blend: &str| PsdLayer {
        name: name.into(),
        opacity: 1.0,
        blend: blend.into(),
        visible: true,
        clip: false,
        info: Vec::new(),
    };
    let red: Vec<u8> = [255, 0, 0, 255].repeat(n);
    let blue: Vec<u8> = [0, 0, 255, 255].repeat(n);
    let doc = PsdDoc {
        width: w,
        height: h,
        composite: vec![255; n * 4],
        items: vec![
            PsdItem::Layer(layer("Paper", "normal")),
            PsdItem::Group {
                name: "Shade".into(),
                opacity: 1.0,
                visible: true,
                blend: Some("multiply".into()),
                children: vec![PsdItem::Group {
                    name: "Inner".into(),
                    opacity: 1.0,
                    visible: true,
                    blend: None,
                    children: vec![PsdItem::Layer(layer("Blue", "normal"))],
                }],
            },
        ],
        pixels: vec![(red, None), (blue, None)],
    };
    let psd = d.join("nested.psd");
    std::fs::write(&psd, doc.to_bytes()).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &psd), "{}", s.project.note);
    let check = |e: &mut Engine| {
        let g = e.painter.groups().to_vec();
        assert_eq!(g.len(), 2, "{g:?}");
        let outer = g.iter().find(|x| x.name == "Shade").unwrap();
        let inner = g.iter().find(|x| x.name == "Inner").unwrap();
        assert_eq!(outer.blend, Some(brush::Blend::Multiply));
        assert_eq!(inner.parent, outer.id, "nested");
        e.painter.flush();
        let px = e.painter.rgba();
        // blue multiplied onto red: black
        assert_eq!(&px[..3], &[0, 0, 0]);
    };
    check(&mut e);
    let saved = d.join("nested.ppstudio");
    assert!(save_to(&mut e, &mut s, &saved));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &saved), "{}", s2.project.note);
    check(&mut e2);
}

/// S18-T40: the drawing's print resolution is set (Canvas size's Resolution), kept in the
/// project, and read from a PSD that says one.
#[test]
fn the_print_resolution_is_kept_and_read_from_a_psd() {
    use crate::state::Action;
    let d = dir("print-dpi");
    let (mut e, mut s) = engine();
    assert_eq!(s.print_dpi, None);
    assert_eq!(s.dpi(), s.settings.ppi as f64, "none set: the app's own");
    e.apply(
        &mut s,
        &Action::Other(format!("{}350", crate::shell::dialogs::PRINT_DPI)),
    );
    assert_eq!(s.print_dpi, Some(350));
    assert_eq!(s.dpi(), 350.0);
    // nonsense is let go
    e.apply(
        &mut s,
        &Action::Other(format!("{}0", crate::shell::dialogs::PRINT_DPI)),
    );
    assert_eq!(s.print_dpi, Some(350));
    let saved = d.join("dpi.ppstudio");
    assert!(save_to(&mut e, &mut s, &saved));
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &saved), "{}", s2.project.note);
    assert_eq!(s2.print_dpi, Some(350), "kept in the project");
    // a PSD saying 300 an inch opens at 300
    let doc = krayumi_export::psd::PsdDoc {
        width: 8,
        height: 8,
        composite: vec![255; 8 * 8 * 4],
        items: vec![krayumi_export::psd::PsdItem::Layer(
            krayumi_export::psd::PsdLayer {
                name: "Paper".into(),
                opacity: 1.0,
                blend: "normal".into(),
                visible: true,
                clip: false,
                info: Vec::new(),
            },
        )],
        pixels: vec![(vec![255; 8 * 8 * 4], None)],
    };
    let mut bytes = Vec::new();
    let mut px = |i: usize| doc.pixels[i].clone();
    krayumi_export::psd::write_psd_at(
        &mut bytes,
        8,
        8,
        &doc.composite,
        &doc.items,
        &mut px,
        krayumi_export::Space::Srgb,
        Some(300.0),
    )
    .unwrap();
    let psd = d.join("dpi.psd");
    std::fs::write(&psd, bytes).unwrap();
    let (mut e3, mut s3) = engine();
    assert!(open_path(&mut e3, &mut s3, &psd), "{}", s3.project.note);
    assert_eq!(s3.print_dpi, Some(300), "read from the PSD");
}

/// S18-T40: text read from another app's file becomes the app's own text, its first run's
/// look the text's and the others styled runs.
#[test]
fn text_from_another_apps_file_is_the_apps_own() {
    use krayumi_export::psd_text::{ReadRun, ReadText};
    let t = ReadText {
        text: "Hello world".into(),
        runs: vec![
            ReadRun {
                from: 0,
                size: 20.0,
                color: [0.0, 0.0, 1.0],
                font: "Helvetica".into(),
                bold: true,
                ..Default::default()
            },
            ReadRun {
                from: 6,
                size: 40.0,
                color: [1.0, 0.0, 0.0],
                font: "Helvetica".into(),
                underline: true,
                ..Default::default()
            },
        ],
        align: "center".into(),
        line_height: 1.4,
        letter_spacing: 2.0,
        x: 10.0,
        y: 20.0,
        width: 0.0,
    };
    let spec = crate::shell::engine::tools::text::parse_text(&super::text_of(&t)).unwrap();
    assert_eq!(spec.text, "Hello world");
    assert_eq!(
        (spec.size, spec.color.as_str(), spec.bold),
        (20.0, "#0000ff", true)
    );
    assert_eq!(spec.align, "center");
    assert_eq!((spec.x, spec.y), (10.0, 20.0));
    assert_eq!(spec.runs.len(), 1);
    let look = spec.look_at(7);
    assert_eq!(
        (look.size, look.color.as_str(), look.underline),
        (40.0, "#ff0000", true)
    );
    assert!(spec.rich());
}

/// A pose guide of a 3D figure: the project keeps the figure, so it opens with it on a
/// computer that hasn't got it (and the figure isn't taken for the 3D model painted on).
#[test]
fn a_figure_guide_takes_its_figure_along() {
    use crate::shell::engine::mannequin::{self, model};
    let d = dir("figure");
    let (mut e, mut s) = engine();
    let (id, _) = model::add_figure(&model::tests::tiny_vrm()).unwrap();
    assert!(mannequin::act(
        &mut e,
        &mut s,
        &format!("{}{id}", mannequin::FIGURE_OP)
    ));
    assert_eq!(s.mannequin.spec.model, id);
    assert_eq!(
        s.mannequin.spec.rig().joints.len(),
        mannequin::rig::body::COUNT
    );
    assert!(mannequin::act(&mut e, &mut s, mannequin::GUIDE_OP));
    let layer = s.mannequin.guide.unwrap();
    let px = e.painter.layer_rgba(layer);
    assert!(px.chunks(4).any(|p| p[3] > 0), "the figure's on the guide");
    let path = d.join("posed.ppstudio");
    assert!(save_to(&mut e, &mut s, &path), "{}", s.project.note);
    // another computer: the figure isn't among its figures
    model::forget(&id);
    assert!(model::bytes_of(&id).is_none());
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &path), "{}", s2.project.note);
    assert!(model::bytes_of(&id).is_some(), "the project brought it");
    assert!(s2.mannequin.guides.iter().any(|(_, sp)| sp.model == id));
    assert!(s2.paint3d.source.is_none(), "not a model to paint on");
}

/// A Clip Studio file opens as a new project with its layers, folders and masks, and says
/// what it left out.
#[test]
fn a_clip_studio_file_opens_with_its_layers() {
    let d = dir("clip");
    let path = d.join("Comic page.clip");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/export/tests/clip/clip-sample.clip"
        ),
        &path,
    )
    .unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    assert_eq!(s.project.name, "Comic page");
    assert_eq!((e.painter.width(), e.painter.height()), (928, 647));
    let names: Vec<String> = e
        .painter
        .layers()
        .iter()
        .map(|l| l.props.name.clone())
        .collect();
    assert!(names.iter().any(|n| n == "Paper"), "{names:?}");
    assert!(names.iter().any(|n| n == "multiply Copy"));
    let m = e
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "multiply Copy")
        .unwrap()
        .clone();
    assert_eq!(m.props.blend, brush::Blend::Multiply);
    assert!(s.project.note.contains("Left out"), "{}", s.project.note);
    assert!(s.project.unsaved);
}

/// An Aseprite file opens as a timeline: its layers, each frame held for its time, linked
/// cels as one drawing, tags as markers, its palette, and pixel-art mode on; each frame
/// looks as Aseprite draws it.
#[test]
fn an_aseprite_file_opens_as_a_timeline() {
    let fixtures = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/export/tests/aseprite"
    );
    let d = dir("aseprite");
    let path = d.join("Walk.aseprite");
    std::fs::copy(format!("{fixtures}/layers_and_tags.aseprite"), &path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    assert_eq!(s.project.name, "Walk");
    assert_eq!((e.painter.width(), e.painter.height()), (16, 16));
    let r = krayumi_export::aseprite_read::read_aseprite(&std::fs::read(&path).unwrap()).unwrap();
    let (fps, holds, _) = aseprite_timing(&r.durations);
    assert_eq!(s.fps, fps);
    assert_eq!(s.frames, holds.iter().sum::<u32>());
    assert_eq!(s.cuts.scenes[0].markers.len(), 3);
    assert!(s.pixel.on);
    // each frame as Aseprite pictures it (where its picture is solid; onion skins off)
    s.onion = false;
    let mut at = 0;
    for (k, hold) in holds.iter().enumerate() {
        assert!(crate::shell::engine::frames::apply(
            &mut e,
            &mut s,
            &crate::state::Action::GoToFrame(at)
        ));
        // (drawings decoded ahead arrive over a few ticks)
        for _ in 0..64 {
            let _ = crate::shell::engine::frames::picture(&mut e, &s);
            let Some(t) = crate::shell::engine::frames::next_tick_at(&e, &s) else {
                break;
            };
            std::thread::sleep(Duration::from_millis(1));
            crate::shell::engine::frames::tick(&mut e, &mut s, t.max(Instant::now()));
        }
        let _ = crate::shell::engine::frames::picture(&mut e, &s);
        let shown = e.painter.rgba().to_vec();
        let want = r.flattened(k);
        for (p, q) in shown.as_chunks::<4>().0.iter().zip(want.as_chunks::<4>().0) {
            if q[3] == 255 {
                assert!(
                    p[..3].iter().zip(&q[..3]).all(|(a, b)| a.abs_diff(*b) <= 2),
                    "frame {k}: {p:?} vs {q:?}"
                );
            }
        }
        at += hold;
    }
    // a palette file's colours come in as palettes
    let path = d.join("Colours.aseprite");
    std::fs::copy(format!("{fixtures}/palette.aseprite"), &path).unwrap();
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    settled(&mut e, &mut s);
    let colours: usize = s.palettes.iter().map(|p| p.1.len()).sum();
    assert!(colours >= 85, "{colours}");
}

#[test]
fn aseprite_frame_times_become_holds() {
    assert_eq!(aseprite_timing(&[100, 100, 200]), (10, vec![1, 1, 2], true));
    assert_eq!(aseprite_timing(&[83, 83, 166]).0, 12);
    let (fps, holds, exact) = aseprite_timing(&[100, 150]);
    assert_eq!((fps, holds), (10, vec![1, 2]));
    assert!(!exact);
    // never faster than 60 frames a second
    assert_eq!(aseprite_timing(&[1, 1]).0, 60);
}

/// The reporter's file (beta.4, "light test"): two layers saved with the same id, so the
/// timeline kept only one layer's drawing and the other (the colouring, a square) didn't
/// show when it was opened again. Opening such a file puts it right: the second layer gets
/// an id of its own and the drawing no frame showed; saving it again keeps both.
#[test]
fn two_layers_sharing_an_id_open_with_both_drawings() {
    let d = dir("shared-id");
    let path = d.join("light test.krayumi");
    let (w, h) = (120, 80);
    let mut p = Project::new("Krayumi 0.1.1-beta.4", "2026-12-19T16:00:00Z", w, h, 12);
    // the outline, and the colouring on a second layer: both with id 1
    let outline = picture(w, h, 1);
    let mut colour = vec![0u8; (w * h * 4) as usize];
    for px in colour.chunks_mut(4).skip(10).step_by(3) {
        px.copy_from_slice(&[120, 100, 200, 255]);
    }
    p.manifest.layers = vec![layer(1, "Layer 1"), layer(1, "Vector layer 2")];
    p.put_drawing("D8", &outline, None).unwrap();
    p.put_drawing("D5", &colour, None).unwrap();
    p.manifest.timeline.frames = vec![ppstudio::Frame {
        hold: 2,
        cels: [(1u32, "D8".to_string())].into(),
    }];
    p.save(&path).unwrap();

    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path), "{}", s.project.note);
    assert_eq!(e.painter.layers().len(), 2, "both layers open");
    let seen = seen(&mut e, &s);
    // (within a level, as every drawing that opens: the painter keeps them premultiplied,
    // so a soft edge's pixels may round by one)
    let shows = |want: &[u8]| {
        seen.drawings.values().any(|got| {
            let (colour, alpha) = drawing_diff(want, got);
            colour <= 1 && alpha <= 1
        })
    };
    assert!(
        shows(&colour),
        "the colouring's drawing is on its layer again"
    );
    assert!(shows(&outline), "and the outline's on its own");

    // saved again: an id each, a drawing each
    let out = d.join("light test again.krayumi");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let m = Project::open(&out).unwrap().manifest;
    let ids: std::collections::HashSet<u32> = m.layers.iter().map(|l| l.id).collect();
    assert_eq!(
        ids.len(),
        2,
        "an id each: {:?}",
        m.layers.iter().map(|l| l.id).collect::<Vec<_>>()
    );
    assert!(
        m.timeline.frames.iter().all(|f| f.cels.len() == 2),
        "each frame shows both layers: {:?}",
        m.timeline.frames
    );
}

/// Saving never gives two layers the same id, whatever the map from the painter's layers to
/// the file's holds (an id given out twice lost a layer's drawing on the next open).
#[test]
fn saving_gives_every_layer_its_own_id() {
    let d = dir("own-id");
    let path = d.join("chase.ppstudio");
    web_project(&path);
    let (mut e, mut s) = engine();
    assert!(open_path(&mut e, &mut s, &path));
    // (the map wrong: every layer pointed at the first layer's id)
    let first = *e.files.doc.layer_ids.values().min().unwrap();
    for v in e.files.doc.layer_ids.values_mut() {
        *v = first;
    }
    let out = d.join("again.ppstudio");
    assert!(save_to(&mut e, &mut s, &out), "{}", s.project.note);
    let m = Project::open(&out).unwrap().manifest;
    let ids: std::collections::HashSet<u32> = m.layers.iter().map(|l| l.id).collect();
    assert_eq!(ids.len(), m.layers.len(), "an id each");
}

/// #1144: always saving, as Procreate: a new drawing gets a file in the projects folder a
/// moment after its first stroke (Untitled 1), it's in Recent, and New after another
/// change writes it again instead of asking "Save first?".
#[test]
fn an_always_saved_drawing_gets_its_file_and_is_never_asked_about() {
    let (mut e, mut s) = engine();
    let folder = dir("always-saved");
    s.settings.project_folder = folder.to_string_lossy().into_owned();
    s.settings.always_save = true;
    assert!(e.apply(&mut s, &Action::File(NEW.into())));
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    s.tool = crate::state::Tool::Brush;
    stroke(&mut e, &s, 50.0, 50.0);
    let t0 = Instant::now();
    e.tick(&mut s, t0);
    assert!(s.project.unsaved, "changed");
    // (not at once: the history rests a moment first)
    e.tick(&mut s, t0 + Duration::from_millis(200));
    assert!(s.project.path.is_none(), "not yet");
    // (the history at rest a while: the stroke's last step may land a tick later, and the
    // wait starts again from it)
    for k in 1..=4u32 {
        e.tick(
            &mut s,
            t0 + ALWAYS_SAVE_AFTER * k + Duration::from_millis(250),
        );
        wait_for_save(&mut e, &mut s);
        if s.project.path.is_some() {
            break;
        }
    }
    let path = folder.join("Untitled 1.krayumi");
    assert_eq!(
        s.project.path.as_deref(),
        Some(path.as_path()),
        "its own file"
    );
    assert!(path.exists() && !s.project.unsaved);
    let canon = std::fs::canonicalize(&path).unwrap();
    assert!(
        s.project.recent.iter().any(|r| *r == canon || *r == path),
        "in Recent"
    );
    // another change, then New at once: written, not asked
    stroke(&mut e, &s, 80.0, 80.0);
    e.tick(&mut s, Instant::now());
    assert!(s.project.unsaved);
    e.apply(&mut s, &Action::File(NEW.into()));
    assert!(s.project.asking.is_none(), "never asked");
    wait_for_save(&mut e, &mut s);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.project.name, "Untitled", "the new one open");
    let (mut e2, mut s2) = engine();
    assert!(open_path(&mut e2, &mut s2, &path));
    // (both strokes kept in the file)
    let d = s2.sheet.tracks[0].drawing_at(0);
    let px = e2.drawing_rgba(d);
    let w = e2.painter.width() as usize;
    let at = |x: usize, y: usize| px[(y * w + x) * 4 + 3];
    assert!(at(60, 52) > 0 && at(90, 82) > 0, "both strokes saved");
}
