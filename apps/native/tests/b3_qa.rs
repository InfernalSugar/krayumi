//! Phase 7 batch 3 ("Scenes and cuts") checks through the library.
//!
//! - `round_trip_in_every_cut` (runs everywhere): a project as the current app writes it with
//!   three scenes, several cuts, cameras, transitions, notes, a sound clip and markers opens,
//!   every cut is edited (a stroke, a hold), it's saved, and the file has everything else as
//!   it was. With `PP_B3_OUT` set it also keeps the three files there for
//!   `tools/native-qa/b3.py`, which has the real current app open and save them.
//! - `measure_*` (`#[ignore]`, release): going to another cut at 4K × 20 layers; a scene's
//!   export; memory with a long project of many cuts. `PP_B3_OUT` gets their JSON.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use krayumi_native::shell::engine::frames::cuts::ops;
use krayumi_native::shell::engine::{Engine, Phase, Sample, files};
use krayumi_native::state::{Action, State, Tool};
use ppstudio::{Camera, Cut, Exposure, Layer, Marker, Project, Scene};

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

fn ex(d: Option<u32>, n: u32) -> Exposure {
    Exposure {
        drawing: d.map(|d| format!("D{d}")),
        length: n,
    }
}

/// A drawing: a filled rectangle of a colour.
fn rect(w: u32, h: u32, r: [u32; 4], c: [u8; 4]) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in r[1]..(r[1] + r[3]).min(h) {
        for x in r[0]..(r[0] + r[2]).min(w) {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&c);
        }
    }
    px
}

/// A short tone as a WAV file (16-bit mono, 48 kHz).
fn tone() -> Vec<u8> {
    let n = 48_000u32;
    let mut v = Vec::new();
    v.extend(b"RIFF");
    v.extend((36 + n * 2).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(48_000u32.to_le_bytes());
    v.extend(96_000u32.to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend((n * 2).to_le_bytes());
    for i in 0..n {
        let s = ((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 8000.0) as i16;
        v.extend(s.to_le_bytes());
    }
    v
}

/// The scenes project: Ink, Colour and Anim dot layers (cels) and a static BG, three scenes
/// (Opening: Wide, Close, Reverse; Chase: A, B; Ending: Last), cameras, a flash and two
/// dissolves, notes, a sound clip and markers. `w` × `h`; `extra` cuts of 24 frames each
/// after the Ending's (for the long project).
pub fn make(path: &Path, w: u32, h: u32, extra: usize) {
    let mut p = Project::new("Krayumi test", "2026-11-29T00:00:00Z", w, h, 24);
    p.manifest.layers = vec![
        layer(4, "BG"),
        layer(2, "Colour"),
        layer(1, "Ink"),
        layer(3, "Anim dot"),
    ];
    let k = w as f32 / 640.0;
    let s = |v: u32| (v as f32 * k) as u32;
    let mut next = 1u32;
    let mut new = |p: &mut Project, r: [u32; 4], c: [u8; 4]| {
        let d = next;
        next += 1;
        let r = r.map(s);
        p.put_drawing(&format!("D{d}"), &rect(w, h, r, c), None)
            .unwrap();
        d
    };
    let bg = new(&mut p, [0, 300, 640, 60], [210, 200, 180, 255]);
    let mut cut =
        |p: &mut Project, name: &str, base: u32, camera: Option<Camera>, tr: Option<&str>| {
            let a = new(p, [20 + base, 40, 80, 60], [30, 30, 40, 255]);
            let b = new(p, [120 + base, 60, 80, 60], [30, 30, 40, 255]);
            let c = new(p, [40 + base, 160, 120, 40], [220, 80, 60, 255]);
            let dot = new(p, [300, 20 + base / 4, 16, 16], [40, 90, 220, 255]);
            Cut {
                name: name.into(),
                tracks: [
                    (1, vec![ex(Some(a), 6), ex(None, 2), ex(Some(b), 4)]),
                    (2, vec![ex(Some(c), 12)]),
                    (3, vec![ex(Some(dot), 3), ex(Some(dot), 3)]),
                    (4, vec![ex(Some(bg), 12)]),
                ]
                .into(),
                camera,
                action: [(2, "She turns".to_string())].into(),
                dialogue: if base == 0 {
                    [(4, "Hello".to_string())].into()
                } else {
                    BTreeMap::new()
                },
                transition: tr.map(String::from),
                ..Default::default()
            }
        };
    let cam = |x: f64, y: f64, cw: f64, ch: f64| {
        Some(Camera {
            x: x * k as f64,
            y: y * k as f64,
            width: cw * k as f64,
            height: ch * k as f64,
        })
    };
    let opening = vec![
        cut(
            &mut p,
            "Wide",
            0,
            cam(0.0, 0.0, 640.0, 360.0),
            Some("dissolve"),
        ),
        cut(
            &mut p,
            "Close",
            40,
            cam(160.0, 60.0, 320.0, 240.0),
            Some("flash"),
        ),
        cut(&mut p, "Reverse", 80, None, None),
    ];
    let chase = vec![
        cut(&mut p, "A", 120, cam(32.0, 18.0, 576.0, 324.0), None),
        cut(&mut p, "B", 160, None, Some("dissolve")),
    ];
    let mut ending = vec![cut(
        &mut p,
        "Last",
        200,
        cam(140.0, 0.0, 360.0, 360.0),
        None,
    )];
    for i in 0..extra {
        ending.push(cut(
            &mut p,
            &format!("Extra {}", i + 1),
            (i as u32 * 7) % 300,
            None,
            None,
        ));
    }
    p.manifest.timeline.scenes = vec![
        Scene {
            name: "Opening".into(),
            cuts: opening,
            audio: vec![ppstudio::AudioClip {
                name: "Tone".into(),
                file: "tone.wav".into(),
                start: 2,
                gain: 0.8,
                muted: false,
                ..Default::default()
            }],
            markers: vec![Marker {
                frame: 3,
                label: "hit".into(),
                strength: None,
            }],
        },
        Scene {
            name: "Chase".into(),
            cuts: chase,
            ..Default::default()
        },
        Scene {
            name: "Ending".into(),
            cuts: ending,
            markers: vec![Marker {
                frame: 1,
                label: String::new(),
                strength: None,
            }],
            ..Default::default()
        },
    ];
    let tone_file = p.put_audio(&tone(), "wav").unwrap();
    for c in &mut p.manifest.timeline.scenes[0].audio {
        c.file = tone_file.clone();
    }
    p.manifest.timeline.static_layers = vec![4];
    p.manifest.timeline.drawing_kinds = [("D2".to_string(), "key".to_string())].into();
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[4]);
    p.manifest.active_layer = 1;
    p.save(path).unwrap();
}

fn run(e: &mut Engine, s: &mut State, d: Duration) {
    let t = Instant::now();
    loop {
        e.tick(s, Instant::now());
        let acts = std::mem::take(&mut s.actions);
        for a in acts {
            e.apply(s, &a);
        }
        if t.elapsed() >= d {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn open(path: &Path) -> (Engine, State) {
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    run(&mut e, &mut s, Duration::from_millis(20));
    assert!(files::open_path(&mut e, &mut s, path), "{}", s.project.note);
    run(&mut e, &mut s, Duration::from_millis(50));
    (e, s)
}

fn op(e: &mut Engine, s: &mut State, o: &str, si: usize, ci: usize, arg: &str) {
    e.apply(s, &Action::Other(ops::name(o, si, ci, arg)));
    run(e, s, Duration::from_millis(5));
}

fn stroke(e: &mut Engine, s: &mut State, y: f32) {
    let k = e.painter.width() as f32 / 640.0;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(8.0 * k);
    let n = 30u32;
    for i in 0..=n {
        let ph = match i {
            0 => Phase::Down,
            i if i == n => Phase::Up,
            _ => Phase::Move,
        };
        e.pointer(
            s,
            ph,
            Sample {
                x: (60.0 + i as f32 * 12.0) * k,
                y: y * k,
                pressure: 0.9,
                tilt: (0.0, 0.0),
                ms: i * 4,
            },
        );
    }
    run(e, s, Duration::from_millis(10));
}

fn save(e: &mut Engine, s: &mut State, path: &Path) {
    assert!(files::save_to(e, s, path), "{}", s.project.note);
    let t = Instant::now();
    while s.project.saving && t.elapsed() < Duration::from_secs(60) {
        run(e, s, Duration::from_millis(5));
    }
    assert!(!s.project.saving);
}

fn out_dir() -> PathBuf {
    match std::env::var_os("PP_B3_OUT") {
        Some(d) => PathBuf::from(d),
        None => std::env::temp_dir().join(format!("pp-b3-qa-{}", std::process::id())),
    }
}

fn init() {
    // (no window, no sound, no session reaching out)
    unsafe {
        std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
        std::env::set_var("KRAYUMI_NO_SOUND", "1");
        std::env::set_var("KRAYUMI_RELAY", "off");
        // (settings and the recent projects in a home of its own: never the person's)
        std::env::set_var("KRAYUMI_HOME", out_dir().join("home"));
    }
}

#[test]
fn round_trip_in_every_cut() {
    init();
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("b3-scenes.ppstudio");
    make(&src, 640, 360, 0);
    let (mut e, mut s) = open(&src);
    // every scene and cut is there, the first open
    let names: Vec<Vec<String>> = s
        .cuts
        .scenes
        .iter()
        .map(|sc| sc.cuts.iter().map(|c| c.name.clone()).collect())
        .collect();
    assert_eq!(
        names,
        [
            vec!["Wide", "Close", "Reverse"],
            vec!["A", "B"],
            vec!["Last"]
        ]
    );
    assert_eq!(
        (s.project.scene.as_str(), s.cut_name.as_str()),
        ("Opening", "Wide")
    );
    assert_eq!(s.sound.clips.len(), 1);
    assert!(!s.project.unsaved);
    // edited in every cut: a stroke on its first drawing (Ink), its last drawing held longer
    let mut edited = Vec::new();
    for si in 0..s.cuts.scenes.len() {
        for ci in 0..s.cuts.scenes[si].cuts.len() {
            op(&mut e, &mut s, ops::GO, si, ci, "");
            assert_eq!((s.cuts.scene, s.cuts.cut), (si, ci));
            assert!(
                !s.project.unsaved || si + ci > 0,
                "going between cuts isn't a change"
            );
            let ink = s.layers.iter().position(|l| l.name == "Ink").unwrap();
            s.active_layer = ink;
            s.frame = 0;
            run(&mut e, &mut s, Duration::from_millis(5));
            let d = s.sheet.tracks[ink].drawing_at(0);
            stroke(&mut e, &mut s, 70.0);
            s.frame = 9;
            run(&mut e, &mut s, Duration::from_millis(5));
            e.apply(
                &mut s,
                &Action::Other(krayumi_native::shell::engine::frames::ops::HOLD_LONGER.into()),
            );
            run(&mut e, &mut s, Duration::from_millis(5));
            edited.push((si, ci, d));
        }
    }
    assert!(s.project.unsaved);
    let saved = dir.join("b3-native-saved.ppstudio");
    save(&mut e, &mut s, &saved);
    // the file: every scene, cut, camera, transition, note, sound clip and marker as it was;
    // the Ink tracks one frame longer at the end, and the strokes in each cut's first drawing
    let was = Project::open(&src).unwrap();
    let now = Project::open(&saved).unwrap();
    let (a, b) = (&was.manifest.timeline, &now.manifest.timeline);
    assert_eq!(a.scenes.len(), b.scenes.len());
    let ink_id = now
        .manifest
        .layers
        .iter()
        .find(|l| l.name == "Ink")
        .unwrap()
        .id;
    for (sa, sb) in a.scenes.iter().zip(&b.scenes) {
        assert_eq!(sa.name, sb.name);
        assert_eq!(sa.audio, sb.audio);
        assert_eq!(sa.markers, sb.markers);
        assert_eq!(sa.cuts.len(), sb.cuts.len());
        for (ca, cb) in sa.cuts.iter().zip(&sb.cuts) {
            assert_eq!(ca.name, cb.name);
            assert_eq!(ca.camera, cb.camera, "{}", ca.name);
            assert_eq!(ca.transition, cb.transition, "{}", ca.name);
            assert_eq!(ca.action, cb.action);
            assert_eq!(ca.dialogue, cb.dialogue);
            for (l, ta) in &ca.tracks {
                let tb = &cb.tracks[l];
                if *l == ink_id {
                    assert_eq!(ta.len(), tb.len());
                    assert_eq!(tb.last().unwrap().length, ta.last().unwrap().length + 1);
                    assert_eq!(ta[..2], tb[..2]);
                } else {
                    assert_eq!(ta, tb, "{} layer {l}", ca.name);
                }
            }
        }
    }
    assert_eq!(a.static_layers, b.static_layers);
    // each cut's first Ink drawing has the stroke; every other drawing is as it was
    let firsts: Vec<String> = a
        .scenes
        .iter()
        .flat_map(|sc| &sc.cuts)
        .map(|c| c.tracks[&1][0].drawing.clone().unwrap())
        .collect();
    for (n, d) in &was.manifest.drawings {
        let nd = &now.manifest.drawings[n];
        if firsts.contains(n) {
            assert_ne!(d.tiles, nd.tiles, "{n} painted");
        } else {
            assert_eq!(d.tiles, nd.tiles, "{n} as it was");
        }
    }
    let opened = ppstudio::Opened::read(std::fs::File::open(&saved).unwrap()).unwrap();
    let file = &was.manifest.timeline.scenes[0].audio[0].file;
    assert!(opened.has(&format!("audio/{file}")), "the sound file kept");
    // and back: it opens with every cut's edits
    let (_e2, s2) = open(&saved);
    assert_eq!(s2.cuts.scenes.len(), 3);
    assert_eq!(
        s2.cuts.scenes[1].cuts[1].transition.as_deref(),
        Some("dissolve")
    );
    let _ = edited;
}

/// How long a frame takes to be shown in another cut, the GPU aside (the sheet swapped, the
/// frame's drawings asked of the store), at 4K × 20 layers.
#[test]
#[ignore]
fn measure_cut_switch() {
    init();
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("b3-4k.ppstudio");
    if !path.exists() {
        make_wide(&path, 3840, 2160, 20, 6);
    }
    let (mut e, mut s) = open(&path);
    let mut times = Vec::new();
    for round in 0..3 {
        for ci in 0..s.cuts.scenes[0].cuts.len() {
            let t = Instant::now();
            let to = (ci + 1) % s.cuts.scenes[0].cuts.len();
            op(&mut e, &mut s, ops::GO, 0, to, "");
            // the picture: the painter shows the frame (the CPU's path, the slower one)
            let _ = e.picture(&s);
            times.push(t.elapsed().as_secs_f64() * 1e3);
            let _ = round;
            run(&mut e, &mut s, Duration::from_millis(30));
        }
    }
    times.sort_by(f64::total_cmp);
    let p = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    let j = format!(
        "{{\"switches\": {}, \"p50Ms\": {:.2}, \"p95Ms\": {:.2}, \"maxMs\": {:.2}}}",
        times.len(),
        p(0.5),
        p(0.95),
        p(1.0)
    );
    println!("{j}");
    std::fs::write(dir.join("cut-switch.json"), j).unwrap();
}

/// A 4K project of `layers` layers in `cuts` cuts of 24 frames, every layer a drawing on twos.
pub fn make_wide(path: &Path, w: u32, h: u32, layers: u32, cuts: usize) {
    let mut p = Project::new("Krayumi test", "2026-11-29T00:00:00Z", w, h, 24);
    p.manifest.layers = (1..=layers).map(|i| layer(i, &format!("L{i}"))).collect();
    let mut next = 1;
    let mut cs = Vec::new();
    for c in 0..cuts {
        let mut tracks = BTreeMap::new();
        for l in 1..=layers {
            let mut t = Vec::new();
            for k in 0..12 {
                let d = next;
                next += 1;
                let x = (l * 157 + k * 61 + c as u32 * 31) % (w - 400);
                let y = (l * 89 + k * 37) % (h - 300);
                let px = rect(
                    w,
                    h,
                    [x, y, 360, 260],
                    [(l * 11) as u8, (k * 20) as u8, 90, 255],
                );
                p.put_drawing(&format!("D{d}"), &px, None).unwrap();
                t.push(ex(Some(d), 2));
            }
            tracks.insert(l, t);
        }
        // (cuts framed in turn: the whole canvas, 16:9 inside it, 4:3; into the next with a
        // dissolve, a flash, a hard cut)
        let (wf, hf) = (w as f64, h as f64);
        let camera = match c % 3 {
            0 => None,
            1 => Some(Camera {
                x: wf * 0.1,
                y: hf * 0.1,
                width: wf * 0.8,
                height: hf * 0.8,
            }),
            _ => Some(Camera {
                x: (wf - hf * 4.0 / 3.0) / 2.0,
                y: 0.0,
                width: hf * 4.0 / 3.0,
                height: hf,
            }),
        };
        let transition = ["dissolve", "flash", ""][c % 3];
        cs.push(Cut {
            name: format!("Cut {}", c + 1),
            tracks,
            camera,
            transition: (!transition.is_empty()).then(|| transition.to_string()),
            ..Default::default()
        });
    }
    p.manifest.timeline.scenes = vec![Scene {
        name: "Scene 1".into(),
        cuts: cs,
        ..Default::default()
    }];
    p.manifest.timeline.frames = ppstudio::Timeline::flatten(&p.manifest.timeline.scenes, &[]);
    p.save(path).unwrap();
}

/// A scene's export (MP4 when FFmpeg is there, else PNGs): how long, its peak memory.
#[test]
#[ignore]
fn measure_scene_export() {
    init();
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    // (PP_B3_EXPORT: another project, e.g. the 4K one of `measure_cut_switch`)
    let src = match std::env::var_os("PP_B3_EXPORT") {
        Some(p) => PathBuf::from(p),
        None => {
            let p = dir.join("b3-scenes-1080.ppstudio");
            make(&p, 1920, 1080, 0);
            p
        }
    };
    let (mut e, mut s) = open(&src);
    // the formats FFmpeg can write
    e.apply(&mut s, &Action::File("Export…".into()));
    let t = Instant::now();
    while s.export.videos.is_none() && t.elapsed() < Duration::from_secs(20) {
        run(&mut e, &mut s, Duration::from_millis(20));
    }
    let mp4 = s
        .export
        .videos
        .as_ref()
        .is_some_and(|v| v.contains(&krayumi_native::shell::engine::export::Format::Mp4));
    s.export.format = if mp4 {
        krayumi_native::shell::engine::export::Format::Mp4
    } else {
        krayumi_native::shell::engine::export::Format::Png
    };
    s.export.scope = 1;
    let out = dir.join(if mp4 { "opening.mp4" } else { "opening.png" });
    let t = Instant::now();
    krayumi_native::shell::engine::export::start(&mut e, &mut s, out.clone());
    let mut peak = 0u64;
    while s.export.busy() && t.elapsed() < Duration::from_secs(300) {
        run(&mut e, &mut s, Duration::from_millis(20));
        peak = peak.max(rss_kib());
    }
    let took = t.elapsed().as_secs_f64();
    let res = format!("{:?}", s.export.status);
    let j = format!(
        "{{\"format\": \"{}\", \"seconds\": {took:.2}, \"peakRssMiB\": {:.0}, \"status\": {res:?}, \"frames\": {}}}",
        if mp4 { "mp4" } else { "png" },
        peak as f64 / 1024.0,
        krayumi_native::shell::engine::frames::cuts::scene_len(&s, 0)
    );
    println!("{j}");
    let name = src.file_stem().unwrap().to_string_lossy().to_string();
    std::fs::write(dir.join(format!("scene-export-{name}.json")), j).unwrap();
}

/// Memory with a long project (4K, 20 layers, 30 cuts of 24 frames: 7 200 drawings), open
/// and after going through every cut.
#[test]
#[ignore]
fn measure_long_project_memory() {
    init();
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("b3-long.ppstudio");
    if !path.exists() {
        make_wide(&path, 3840, 2160, 20, 30);
    }
    let (mut e, mut s) = open(&path);
    run(&mut e, &mut s, Duration::from_millis(500));
    let open_kib = rss_kib();
    let mut peak = open_kib;
    for ci in 0..s.cuts.scenes[0].cuts.len() {
        op(&mut e, &mut s, ops::GO, 0, ci, "");
        let _ = e.picture(&s);
        run(&mut e, &mut s, Duration::from_millis(40));
        peak = peak.max(rss_kib());
    }
    run(&mut e, &mut s, Duration::from_millis(500));
    let j = format!(
        "{{\"cuts\": {}, \"drawings\": {}, \"openMiB\": {:.0}, \"peakMiB\": {:.0}, \"afterMiB\": {:.0}}}",
        s.cuts.scenes[0].cuts.len(),
        e.frames.store.drawings.len(),
        open_kib as f64 / 1024.0,
        peak as f64 / 1024.0,
        rss_kib() as f64 / 1024.0
    );
    println!("{j}");
    std::fs::write(dir.join("long-memory.json"), j).unwrap();
}

/// This process's proportional set size (KiB).
fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("Pss:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// The whole scene played through (simulated time, no window): memory as it goes.
#[test]
#[ignore]
fn measure_scene_play_memory() {
    init();
    let dir = out_dir();
    let path = dir.join("b3-4k.ppstudio");
    if !path.exists() {
        make_wide(&path, 3840, 2160, 20, 6);
    }
    let (mut e, mut s) = open(&path);
    run(&mut e, &mut s, Duration::from_millis(300));
    println!(
        "open: {} MiB, painter {}",
        rss_kib() / 1024,
        e.painter.kept_drawings().len()
    );
    s.strips.play_range = 1;
    let asked = Instant::now();
    e.apply(&mut s, &Action::Play);
    // (the first tick makes the dissolves' held frames and goes to the scene's start)
    e.tick(&mut s, Instant::now());
    let _ = e.picture(&s);
    println!(
        "{{\"playToFirstFrameMs\": {:.1}}}",
        asked.elapsed().as_secs_f64() * 1e3
    );
    let t0 = Instant::now();
    for n in 0..300u64 {
        let at = t0 + Duration::from_micros(n * 1_000_000 / 24);
        e.tick(&mut s, at);
        let _ = e.picture(&s);
        if n % 24 == 0 {
            println!(
                "n {n} cut {} frame {}: {} MiB, painter {} drawings, held {}",
                s.cuts.cut,
                s.frame,
                rss_kib() / 1024,
                e.painter.kept_drawings().len(),
                e.frames.held.len()
            );
        }
    }
}

/// A scene of a project (PP_B3_SCENE_EXPORT=<project>:<scene>) exported as PNGs into
/// PP_B3_OUT, to look at.
#[test]
#[ignore]
fn export_a_scene_as_pngs() {
    init();
    let Some(v) = std::env::var_os("PP_B3_SCENE_EXPORT") else {
        return;
    };
    let v = v.to_string_lossy().to_string();
    let (path, si) = v.rsplit_once(':').unwrap();
    let si: usize = si.parse().unwrap();
    let (mut e, mut s) = open(Path::new(path));
    op(&mut e, &mut s, ops::GO, si, 0, "");
    s.export.format = krayumi_native::shell::engine::export::Format::Png;
    s.export.scope = 1;
    let out = out_dir().join(format!("scene{si}.png"));
    krayumi_native::shell::engine::export::start(&mut e, &mut s, out);
    let t = Instant::now();
    while s.export.busy() && t.elapsed() < Duration::from_secs(300) {
        run(&mut e, &mut s, Duration::from_millis(20));
    }
    println!("{:?}", s.export.status);
}
