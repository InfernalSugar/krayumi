//! QA for Phase 7 batch 1: the layers panel's edits and the timeline's, with painting in
//! between, on a project from the current app (masks, groups, adjustment layers, styles), all
//! in one history.
//!
//! `one_history`: a run of edits as the interface makes them (the layer's settings changed in
//! the state, the panel's named actions, the timeline's, a sound clip muted and moved, strokes
//! on the colour and on a mask, a new drawing). After each, everything that can be seen is
//! taken down: the layers and groups as the panel shows them, the exposure sheet, the loop
//! range, the sound clips, the painter's layers (settings, group, mask, pixels) and the
//! picture of every frame. Then Undo, one at a time: each must give back exactly what there
//! was one edit before (each edit is one step, no more, no less); then Redo to the end, the
//! same forwards; then everything undone and saved: the file is the one opened.
//!
//! ```sh
//! PP_B1_FIXTURES=/tmp/qa/q7/fx env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session -- \
//!   cargo test --release -p krayumi-native --test b1_undo_qa -- --include-ignored --test-threads 1
//! ```
//! (the test projects: tools/native-qa/b1-ref, `b1-ref make`; `b1-anim-1080` is used.)
//! `PP_QA_OUT` = a folder for `b1-undo.json`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use krayumi_native::shell::engine::frames::ops;
use krayumi_native::shell::engine::{Engine, Phase, Sample, files};
use krayumi_native::state::{Action, State, Tool};
use ppstudio::Project;
use serde_json::{Value, json};

fn out_dir() -> PathBuf {
    let d = std::env::var_os("PP_QA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("pp-b1-undo-{}", std::process::id())));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn init() {
    let d = out_dir();
    // (the tests run on one thread: --test-threads 1)
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", d.join("config"));
        std::env::set_var("XDG_STATE_HOME", d.join("state"));
        std::env::set_var("KRAYUMI_NO_SYSTEM_WINDOWS", "1");
        std::env::set_var("KRAYUMI_NO_SOUND", "1");
        std::env::set_var("KRAYUMI_RELAY", "off");
    }
}

fn answer(p: Option<&Path>) {
    unsafe {
        std::env::set_var(
            "KRAYUMI_DIALOG_ANSWER",
            p.map(|p| p.as_os_str().to_owned()).unwrap_or_default(),
        )
    };
}

fn run(e: &mut Engine, s: &mut State, for_: Duration) {
    let t = Instant::now();
    loop {
        e.tick(s, Instant::now());
        let _ = e.picture(s);
        if t.elapsed() >= for_ {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn open(path: &Path) -> (Engine, State) {
    init();
    let mut s = State::demo();
    s.onion = false;
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    run(&mut e, &mut s, Duration::from_millis(50));
    let w = Project::peek(path).unwrap().0.canvas.width;
    answer(Some(path));
    let id = s.doc_id;
    assert!(e.apply(&mut s, &Action::File(files::OPEN.into())));
    let t = Instant::now();
    while !(s.doc_id != id && e.painter.width() == w) && t.elapsed() < Duration::from_secs(60) {
        run(&mut e, &mut s, Duration::from_millis(5));
    }
    answer(None);
    assert_eq!(e.painter.width(), w, "{}", s.project.note);
    s.onion = false;
    run(&mut e, &mut s, Duration::from_millis(50));
    (e, s)
}

fn hash(b: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

fn shown(e: &mut Engine, s: &State) -> Vec<u8> {
    match e.picture(s) {
        Some((p, _)) => p.to_vec(),
        None => e.painter.rgba().to_vec(),
    }
}

/// Everything that can be seen, in parts (name, value).
fn look(e: &mut Engine, s: &mut State) -> Vec<(&'static str, String)> {
    let mut v = vec![
        // (whether the brush is on a mask is a mode, not the document: Add mask turns it on,
        // its undo and redo leave it as it is)
        (
            "layers",
            format!("{:?}", s.layers).replace("editing_mask: true", "editing_mask: false"),
        ),
        ("groups", format!("{:?}", s.groups)),
        ("frames", format!("{}", s.frames)),
        ("loop", format!("{:?}", s.sheet.loop_range)),
        (
            "sheet",
            s.sheet
                .tracks
                .iter()
                .map(|t| format!("{}:{}:{:.3}:{:?}", t.layer, t.kind, t.opacity, t.cels))
                .collect::<Vec<_>>()
                .join(" | "),
        ),
        (
            "sound",
            s.sound
                .clips
                .iter()
                .map(|c| format!("{}:{}:{}:{}", c.name, c.start, c.muted, c.gain))
                .collect::<Vec<_>>()
                .join(" | "),
        ),
    ];
    // (the painter gets the drawings showing once the frame rests, 80 ms)
    run(e, s, Duration::from_millis(150));
    let painter: Vec<String> = e
        .painter
        .layers()
        .iter()
        .map(|l| {
            let mut p = l.props.clone();
            p.adjust = None;
            // (its pixels: the painter keeps only some drawings decoded; what shows is in
            // "pictures", every frame)
            format!("{}:{:?}:g{}:m{}", l.id, p, l.group(), l.has_mask())
        })
        .collect();
    v.push(("painter", painter.join(" | ")));
    let groups: Vec<String> = e
        .painter
        .groups()
        .iter()
        .map(|g| format!("{g:?}"))
        .collect();
    v.push(("painterGroups", groups.join(" | ")));
    // every frame's picture
    let at = s.frame;
    let mut pics = Vec::new();
    for f in 0..s.frames {
        e.apply(s, &Action::GoToFrame(f));
        run(e, s, Duration::from_millis(3));
        pics.push(format!("{:x}", hash(&shown(e, s))));
    }
    e.apply(s, &Action::GoToFrame(at));
    run(e, s, Duration::from_millis(150));
    v.push(("pictures", pics.join(",")));
    v
}

fn differs(a: &[(&'static str, String)], b: &[(&'static str, String)]) -> Vec<&'static str> {
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.1 != y.1)
        .map(|(x, _)| x.0)
        .collect()
}

/// Where two looks differ, part by part: the first differing items (split at " | ").
fn explain(a: &[(&'static str, String)], b: &[(&'static str, String)], step: &str) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("step".into(), step.into());
    for (x, y) in a.iter().zip(b) {
        if x.1 == y.1 {
            continue;
        }
        let (xs, ys): (Vec<&str>, Vec<&str>) =
            (x.1.split(" | ").collect(), y.1.split(" | ").collect());
        let mut items = Vec::new();
        for i in 0..xs.len().max(ys.len()) {
            if xs.get(i) != ys.get(i) && items.len() < 3 {
                let (x, y) = (
                    xs.get(i).copied().unwrap_or(""),
                    ys.get(i).copied().unwrap_or(""),
                );
                let at = x.bytes().zip(y.bytes()).take_while(|(p, q)| p == q).count();
                let from = x[..at]
                    .char_indices()
                    .map(|(k, _)| k)
                    .rfind(|&k| k + 120 <= at)
                    .unwrap_or(0);
                let cut =
                    |v: &str| -> String { v.get(from..).unwrap_or("").chars().take(260).collect() };
                items.push(json!({"want": cut(x), "got": cut(y)}));
            }
        }
        out.insert(x.0.into(), json!(items));
    }
    Value::Object(out)
}

fn at(s: &State, name: &str) -> usize {
    s.layers
        .iter()
        .position(|l| l.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no layer {name}: {:?}",
                s.layers.iter().map(|l| &l.name).collect::<Vec<_>>()
            )
        })
}

fn pick(e: &mut Engine, s: &mut State, name: &str) {
    s.active_layer = at(s, name);
    run(e, s, Duration::from_millis(10));
}

fn op(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let ok = e.apply(s, &Action::Other(name.into()));
    run(e, s, Duration::from_millis(10));
    ok
}

fn stroke(e: &mut Engine, s: &mut State, y: f32) {
    stroke_at(e, s, 500.0, y);
}

/// A stroke from x0 for 900 px across at y (1080p coordinates).
fn stroke_at(e: &mut Engine, s: &mut State, x0: f32, y: f32) {
    let k = e.painter.width() as f32 / 1920.0;
    s.tool = Tool::Brush;
    s.brush_id = "deevad-liner".into();
    s.set_brush_px(30.0 * k);
    let n = 50u32;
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
                x: (x0 + i as f32 * 18.0) * k,
                y: y * k,
                pressure: 0.9,
                tilt: (0.0, 0.0),
                ms: i * 4,
            },
        );
    }
    run(e, s, Duration::from_millis(10));
}

fn group_id(s: &State, name: &str) -> u32 {
    s.groups
        .iter()
        .find(|g| g.name == name)
        .unwrap_or_else(|| panic!("no group {name}: {:?}", s.groups))
        .id
}

type Step = (&'static str, Box<dyn Fn(&mut Engine, &mut State)>);

fn steps() -> Vec<Step> {
    let rest = Duration::from_millis(450);
    vec![
        (
            "stroke on Colour",
            Box::new(|e, s| {
                pick(e, s, "Colour");
                stroke(e, s, 600.0);
            }),
        ),
        (
            "rename Body",
            Box::new(|e, s| {
                let i = at(s, "Body");
                s.layers[i].name = "Body renamed".into();
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "hide Glow FX",
            Box::new(|e, s| {
                let i = at(s, "Glow FX");
                s.layers[i].visible = false;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "lock Title text",
            Box::new(|e, s| {
                let i = at(s, "Title text");
                s.layers[i].locked = true;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "opacity of Overlay paint",
            Box::new(move |e, s| {
                let i = at(s, "Overlay paint");
                s.sheet.tracks[i].opacity = 0.3;
                run(e, s, rest);
            }),
        ),
        (
            "blend of Shadowed: multiply",
            Box::new(|e, s| {
                let i = at(s, "Shadowed");
                s.layers[i].blend = brush::Blend::Multiply;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "Clip B unclipped",
            Box::new(|e, s| {
                let i = at(s, "Clip B");
                s.layers[i].clip = false;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "alpha lock on Clip base",
            Box::new(|e, s| {
                let i = at(s, "Clip base");
                s.layers[i].alpha_lock = true;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "stroke on Clip base, alpha locked",
            Box::new(|e, s| {
                pick(e, s, "Clip base");
                stroke_at(e, s, 1300.0, 450.0);
            }),
        ),
        (
            "duplicate Body",
            Box::new(|e, s| {
                pick(e, s, "Body renamed");
                assert!(op(e, s, ops::DUPLICATE_LAYER));
            }),
        ),
        (
            "merge Clip A down",
            Box::new(|e, s| {
                pick(e, s, "Clip A");
                assert!(op(e, s, ops::MERGE_DOWN));
            }),
        ),
        (
            "add a mask to Colour",
            Box::new(|e, s| {
                pick(e, s, "Colour");
                assert!(op(e, s, ops::ADD_MASK));
            }),
        ),
        (
            "paint on Colour's mask",
            Box::new(|e, s| {
                pick(e, s, "Colour");
                if !s.layers[s.active_layer].editing_mask {
                    op(e, s, ops::EDIT_MASK);
                }
                s.colour = [0.0, 0.0, 0.0, 1.0];
                stroke(e, s, 650.0);
                op(e, s, ops::EDIT_MASK);
            }),
        ),
        (
            "apply Colour's mask",
            Box::new(|e, s| {
                pick(e, s, "Colour");
                assert!(op(e, s, ops::APPLY_MASK));
            }),
        ),
        (
            "delete Body's mask",
            Box::new(|e, s| {
                pick(e, s, "Body renamed");
                assert!(op(e, s, ops::DELETE_MASK));
            }),
        ),
        (
            "new group from Locked",
            Box::new(|e, s| {
                pick(e, s, "Locked");
                assert!(op(e, s, ops::NEW_GROUP));
            }),
        ),
        (
            "rename the group Character",
            Box::new(|e, s| {
                let g = group_id(s, "Character");
                let k = s.groups.iter().position(|x| x.id == g).unwrap();
                s.groups[k].name = "Hero".into();
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "group Hero's opacity",
            Box::new(move |e, s| {
                let k = s.groups.iter().position(|x| x.name == "Hero").unwrap();
                s.groups[k].opacity = 0.5;
                run(e, s, rest);
            }),
        ),
        (
            "hide the group Faded",
            Box::new(|e, s| {
                let k = s.groups.iter().position(|x| x.name == "Faded").unwrap();
                s.groups[k].visible = false;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "move the group Faded up",
            Box::new(|e, s| {
                let g = group_id(s, "Faded");
                assert!(op(e, s, &ops::group_op(ops::GROUP_UP, g)));
            }),
        ),
        (
            "ungroup Hidden group",
            Box::new(|e, s| {
                let g = group_id(s, "Hidden group");
                assert!(op(e, s, &ops::group_op(ops::UNGROUP, g)));
            }),
        ),
        (
            "merge the group Hero",
            Box::new(|e, s| {
                let g = group_id(s, "Hero");
                assert!(op(e, s, &ops::group_op(ops::MERGE_GROUP, g)));
            }),
        ),
        (
            "Anim dot dragged to the 4th place from the bottom",
            Box::new(|e, s| {
                let i = at(s, "Anim dot");
                let id = s.sheet.tracks[i].layer;
                assert!(op(e, s, &format!("{}{id} 3 0", ops::MOVE_LAYER_TO)));
            }),
        ),
        (
            "frame 1: Anim dot's hold longer",
            Box::new(|e, s| {
                pick(e, s, "Anim dot");
                e.apply(s, &Action::GoToFrame(1));
                assert!(op(e, s, ops::HOLD_LONGER));
            }),
        ),
        (
            "mark it a key",
            Box::new(|e, s| {
                assert!(op(e, s, ops::KEY));
            }),
        ),
        (
            "insert a frame",
            Box::new(|e, s| {
                assert!(op(e, s, ops::INSERT_FRAME));
            }),
        ),
        (
            "duplicate the drawing",
            Box::new(|e, s| {
                assert!(op(e, s, ops::DUPLICATE_DRAWING));
            }),
        ),
        (
            "stroke on the duplicate",
            Box::new(|e, s| {
                stroke(e, s, 300.0);
            }),
        ),
        (
            "remove a drawing",
            Box::new(|e, s| {
                e.apply(s, &Action::GoToFrame(4));
                assert!(op(e, s, ops::REMOVE_DRAWING));
            }),
        ),
        (
            "loop from frame 2",
            Box::new(|e, s| {
                e.apply(s, &Action::GoToFrame(2));
                assert!(op(e, s, ops::LOOP_FROM));
            }),
        ),
        (
            "loop to frame 6",
            Box::new(|e, s| {
                e.apply(s, &Action::GoToFrame(6));
                assert!(op(e, s, ops::LOOP_TO));
            }),
        ),
        (
            "mute the sound clip",
            Box::new(|e, s| {
                s.sound.clips[0].muted = true;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "move the sound clip",
            Box::new(|e, s| {
                s.sound.clips[0].start += 3;
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "Ink made static",
            Box::new(|e, s| {
                let i = at(s, "Ink");
                // (the layer menu's switch: the interface sets the layer's kind itself)
                s.layers[i].kind = 'S';
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "a new drawing on Colour at frame 3",
            Box::new(|e, s| {
                pick(e, s, "Colour");
                e.apply(s, &Action::GoToFrame(3));
                run(e, s, Duration::from_millis(10));
                assert!(e.apply(s, &Action::NewDrawing));
                run(e, s, Duration::from_millis(10));
            }),
        ),
        (
            "painted",
            Box::new(|e, s| {
                stroke(e, s, 500.0);
            }),
        ),
        (
            "delete Centre stroke",
            Box::new(|e, s| {
                pick(e, s, "Centre stroke");
                assert!(op(e, s, ops::DELETE_LAYER));
            }),
        ),
        (
            "clear the loop range",
            Box::new(|e, s| {
                assert!(op(e, s, ops::CLEAR_LOOP));
            }),
        ),
    ]
}

#[test]
#[ignore]
fn one_history() {
    let Some(dir) = std::env::var_os("PP_B1_FIXTURES").map(PathBuf::from) else {
        eprintln!("PP_B1_FIXTURES not set");
        return;
    };
    let project =
        dir.join(std::env::var("PP_B1_UNDO_PROJECT").unwrap_or("b1-anim-1080.ppstudio".into()));
    let (mut e, mut s) = open(&project);
    let mut looks = vec![look(&mut e, &mut s)];
    let mut names = vec!["opened"];
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    for (name, f) in steps() {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut e, &mut s)));
        if r.is_err() {
            failed.push(format!("{name}: couldn't be done (see the panic above)"));
            rows.push(json!({"step": name, "done": false}));
            continue;
        }
        let l = look(&mut e, &mut s);
        let what = differs(looks.last().unwrap(), &l);
        if what.is_empty() {
            failed.push(format!("{name}: changed nothing"));
        }
        rows.push(json!({"step": name, "changed": what}));
        looks.push(l);
        names.push(name);
    }
    // undo, one at a time, back to the start
    let mut undo_rows = Vec::new();
    let mut detail: Vec<Value> = Vec::new();
    for k in (1..looks.len()).rev() {
        e.apply(&mut s, &Action::Undo);
        run(&mut e, &mut s, Duration::from_millis(20));
        let l = look(&mut e, &mut s);
        let d = differs(&looks[k - 1], &l);
        if !d.is_empty() {
            failed.push(format!("undo of \"{}\": not as before it: {d:?}", names[k]));
            if detail.len() < 6 {
                detail.push(explain(&looks[k - 1], &l, names[k]));
            }
        }
        undo_rows.push(json!({"undid": names[k], "differs": d}));
    }
    let more = e.apply(&mut s, &Action::Undo);
    run(&mut e, &mut s, Duration::from_millis(20));
    let extra = differs(&looks[0], &look(&mut e, &mut s));
    if !extra.is_empty() {
        failed.push(format!(
            "one Undo more than there were edits changed {extra:?} (apply: {more})"
        ));
    }
    // redo to the end
    let mut redo_rows = Vec::new();
    for k in 1..looks.len() {
        e.apply(&mut s, &Action::Redo);
        run(&mut e, &mut s, Duration::from_millis(20));
        let l = look(&mut e, &mut s);
        let d = differs(&looks[k], &l);
        if !d.is_empty() {
            failed.push(format!("redo of \"{}\": not as after it: {d:?}", names[k]));
        }
        redo_rows.push(json!({"redid": names[k], "differs": d}));
    }
    // all undone and saved: the file opened
    for _ in 1..looks.len() {
        e.apply(&mut s, &Action::Undo);
        run(&mut e, &mut s, Duration::from_millis(10));
    }
    let to = out_dir().join("b1-undo-all-undone.ppstudio");
    let _ = std::fs::remove_file(&to);
    answer(Some(&to));
    e.apply(&mut s, &Action::File(files::SAVE_AS.into()));
    let t = Instant::now();
    while (s.project.saving || !to.exists()) && t.elapsed() < Duration::from_secs(60) {
        run(&mut e, &mut s, Duration::from_millis(5));
    }
    answer(None);
    let (a, b) = (
        Project::open(&project).unwrap(),
        Project::open(&to).unwrap(),
    );
    let mut saved = Vec::new();
    for (n, d) in &a.manifest.drawings {
        let same = b.manifest.drawings.get(n).map(|x| {
            let mut p: Vec<_> = x.tiles.iter().map(|t| (t.x, t.y, t.hash.clone())).collect();
            let mut q: Vec<_> = d.tiles.iter().map(|t| (t.x, t.y, t.hash.clone())).collect();
            p.sort();
            q.sort();
            p == q && x.mask == d.mask
        });
        if same != Some(true) {
            saved.push(format!("drawing {n}: {same:?}"));
        }
    }
    let la: Vec<_> = a
        .manifest
        .layers
        .iter()
        .map(|l| {
            (
                &l.name,
                l.visible,
                l.opacity,
                &l.blend,
                l.clip,
                l.alpha_lock,
                l.locked,
                &l.style,
                &l.adjust,
            )
        })
        .collect();
    let lb: Vec<_> = b
        .manifest
        .layers
        .iter()
        .map(|l| {
            (
                &l.name,
                l.visible,
                l.opacity,
                &l.blend,
                l.clip,
                l.alpha_lock,
                l.locked,
                &l.style,
                &l.adjust,
            )
        })
        .collect();
    if la != lb {
        saved.push("layers".into());
    }
    if a.lines != b.lines {
        saved.push(format!(
            "line data: {:?} → {:?}",
            a.lines.keys().collect::<Vec<_>>(),
            b.lines.keys().collect::<Vec<_>>()
        ));
    }
    if a.manifest.timeline.scenes[0].audio != b.manifest.timeline.scenes[0].audio {
        saved.push("sound clips".into());
    }
    if !saved.is_empty() {
        failed.push(format!(
            "all undone and saved, the file differs from the one opened: {saved:?}"
        ));
    }
    let v: Value = json!({"steps": rows, "undo": undo_rows, "redo": redo_rows, "saved": saved, "failed": failed, "detail": detail});
    std::fs::write(out_dir().join("b1-undo.json"), v.to_string()).unwrap();
    eprintln!("{v}");
    assert!(failed.is_empty(), "{failed:#?}");
}
