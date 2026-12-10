//! Scenes and cuts: the model's pure parts (cameras, lengths, the whole scene's frames with
//! the transitions), and the engine's actions on the demo (going between cuts, new, renamed,
//! duplicated, deleted, moved, a camera, a transition, a length), each undone and redone.

use std::time::Instant;

use super::*;
use crate::shell::engine::Engine;
use crate::state::{Action, State};

#[test]
fn cameras_as_the_current_app_makes_them() {
    // cameraOf: none is the whole canvas; kept on the canvas, rounded
    assert_eq!(Camera::of(None, 1920, 1080), Camera::whole(1920, 1080));
    let c = Camera::of(
        Some(Camera {
            x: 1800.4,
            y: -20.0,
            w: 400.6,
            h: 2000.0,
        }),
        1920,
        1080,
    );
    assert_eq!(
        c,
        Camera {
            x: 1519.0,
            y: 0.0,
            w: 401.0,
            h: 1080.0
        }
    );
    // fitCamera: 4:3 on HD is 1440 × 1080, centred; 2.39:1 is 1920 × 803
    assert_eq!(
        Camera::fit(4.0 / 3.0, 1920, 1080),
        Camera {
            x: 240.0,
            y: 0.0,
            w: 1440.0,
            h: 1080.0
        }
    );
    let wide = Camera::fit(2.39, 1920, 1080);
    assert_eq!((wide.w, wide.h, wide.y), (1920.0, 803.0, 139.0));
    // zoomCamera: in by 0.9 about the centre, the shape kept
    let z = Camera::whole(1920, 1080).zoom(0.9, 1920, 1080);
    assert_eq!((z.w, z.h, z.x, z.y), (1728.0, 972.0, 96.0, 54.0));
    // out again can't pass the canvas
    let z = z.zoom(10.0, 1920, 1080);
    assert_eq!(z, Camera::whole(1920, 1080));
    // the safe areas
    let a = Camera::whole(1000, 500).inset(0.9);
    assert_eq!((a.x, a.y, a.w, a.h), (50.0, 25.0, 900.0, 450.0));
    // placed in a 16:9 output, a 4:3 cut gets bars at its sides
    let ([x, y, w, h], k) = Camera::fit(4.0 / 3.0, 1920, 1080).place((1280.0, 720.0));
    assert_eq!((x, y, w, h), (160.0, 0.0, 960.0, 720.0));
    assert!((k - 720.0 / 1080.0).abs() < 1e-9);
}

#[test]
fn a_cuts_length_and_its_changes() {
    let mut c = CutData::default();
    c.tracks.insert(
        1,
        vec![Cel::new(1, 6, Mark::None), Cel::new(2, 6, Mark::Key)],
    );
    c.tracks.insert(2, vec![Cel::new(3, 4, Mark::None)]);
    c.tracks.insert(3, vec![Cel::new(4, 1, Mark::None)]);
    // layer 3 is static: it doesn't count
    let st = |l: u32| l == 3;
    assert_eq!(cut_len(&c, &st), 12);
    assert_eq!(
        cut_len(&CutData::default(), &st),
        1,
        "an empty cut: a frame"
    );
    // longer: the cels reaching the end are held longer
    set_length(&mut c, 20, &[3], None);
    assert_eq!(c.tracks[&1][1].hold, 14);
    assert_eq!(c.tracks[&2][0].hold, 4, "not at the end: as it was");
    assert_eq!(cut_len(&c, &st), 20);
    // shorter: what's past the end goes
    set_length(&mut c, 5, &[3], None);
    assert_eq!(c.tracks[&1], vec![Cel::new(1, 5, Mark::None)]);
    assert_eq!(c.tracks[&2], vec![Cel::new(3, 4, Mark::None)]);
    assert_eq!(cut_len(&c, &st), 5);
    // an empty cut lengthened: a blank on the layer given
    let mut e = CutData::default();
    set_length(&mut e, 30, &[], Some(7));
    assert_eq!(e.tracks[&7], vec![Cel::new(0, 30, Mark::None)]);
    assert_eq!(cut_len(&e, &|_| false), 30);
}

#[test]
fn the_whole_scenes_frames_with_its_transitions() {
    // three cuts of 24, 12 and 24 frames at 24 fps: a flash out of the first, a dissolve
    // out of the second (as `outputFrames` lays them)
    let cuts = [(0, 0, 0, 23), (0, 1, 0, 11), (0, 2, 0, 23)];
    let tr = |_s: usize, c: usize| match c {
        0 => Some(("flash".to_string(), None)),
        1 => Some(("dissolve".to_string(), None)),
        _ => None,
    };
    let out = out_frames(&cuts, &tr, 24);
    assert_eq!(out.len(), 60, "in place: the film keeps its length");
    // the flash: the last three frames of cut 1 darken, then white over the first three of 2
    assert_eq!(out[20].dim, None);
    assert_eq!(out[21].dim, Some(0.88));
    assert_eq!(out[22].dim, Some(0.76));
    assert_eq!(out[23].dim, Some(0.65));
    assert_eq!(out[24].white, Some(1.0));
    assert_eq!(out[25].white, Some(0.55));
    assert_eq!(out[26].white, Some(0.2));
    assert_eq!(out[27].white, None);
    assert_eq!(out[24].src, (0, 1, 0));
    // the dissolve: 12 frames about the cut (6 before, 6 after), eased
    let b = 36;
    assert_eq!(out[b - 7].over, None);
    let (o, a) = out[b - 6].over.unwrap();
    assert_eq!(
        o,
        (0, 2, 0),
        "the next cut's first frame over the last ones"
    );
    assert!(a > 0.0 && a < 0.05, "{a}");
    assert_eq!(out[b - 6].src, (0, 1, 6));
    // after the cut: the last frame of the cut before, the new cut's frames over it
    assert_eq!(out[b + 2].src, (0, 1, 11));
    assert_eq!(out[b + 2].over.unwrap().0, (0, 2, 2));
    let a2 = out[b + 5].over.unwrap().1;
    assert!(a2 > 0.95 && a2 < 1.0, "{a2}");
    assert_eq!(out[b + 6].over, None);
    assert_eq!(out[59].src, (0, 2, 23));
    // a hard cut: nothing over anything
    let plain = out_frames(&cuts, &|_, _| None, 24);
    assert!(
        plain
            .iter()
            .all(|f| f.dim.is_none() && f.white.is_none() && f.over.is_none())
    );
}

#[test]
fn the_actions_names_go_and_come_back() {
    let n = ops::name(ops::RENAME, 2, 3, "The chase, take 2");
    assert_eq!(
        ops::parse(&n),
        Some((ops::RENAME, 2, 3, "The chase, take 2"))
    );
    assert_eq!(
        ops::parse(&ops::name(ops::GO, 0, 1, "")),
        Some((ops::GO, 0, 1, ""))
    );
    assert_eq!(ops::parse("Cut op: go x 1"), None);
    assert_eq!(copy_name("Cut 1", ["Cut 1"].into_iter()), "Cut 1 copy");
    assert_eq!(
        copy_name("Cut 1", ["Cut 1", "Cut 1 copy"].into_iter()),
        "Cut 1 copy 2"
    );
}

/// The demo on a small canvas, its drawings empty: Scene 1 with an empty Cut 1 and Cut 2
/// open (the demo's sheet: Clean, Tie-down, Rough, a static Background, 48 frames).
fn plain() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    (s.view.doc_w, s.view.doc_h) = (256, 128);
    let mut e = Engine::new(256, 128);
    e.tick(&mut s, Instant::now());
    (e, s)
}

fn act(e: &mut Engine, s: &mut State, a: Action) {
    e.apply(s, &a);
    e.tick(s, Instant::now());
}

fn op(e: &mut Engine, s: &mut State, op: &str, si: usize, ci: usize, arg: &str) {
    act(e, s, Action::Other(ops::name(op, si, ci, arg)));
}

/// Every track's cels, by layer, of the cut open.
fn cels(s: &State) -> Vec<Vec<(u32, u32)>> {
    s.sheet
        .tracks
        .iter()
        .map(|t| t.cels.iter().map(|c| (c.drawing, c.hold)).collect())
        .collect()
}

#[test]
fn going_between_cuts_keeps_each_cuts_cels() {
    let (mut e, mut s) = plain();
    assert_eq!((s.cuts.scene, s.cuts.cut), (0, 1));
    assert_eq!(s.cut_name, "Cut 2");
    let cut2 = cels(&s);
    assert_eq!(s.frames, 48);
    // to Cut 1: empty, a frame long
    op(&mut e, &mut s, ops::GO, 0, 0, "");
    assert_eq!(s.cut_name, "Cut 1");
    assert_eq!(s.frames, 1);
    assert!(
        cels(&s)
            .iter()
            .all(|t| t.iter().all(|c| c.0 == 0) || t.len() <= 1)
    );
    // a new drawing here (in Cut 1)
    act(&mut e, &mut s, Action::NewDrawing);
    let d = s.sheet.tracks[0]
        .cels
        .iter()
        .find(|c| c.drawing != 0)
        .unwrap()
        .drawing;
    let cut1 = cels(&s);
    // back: Cut 2 as it was; again: Cut 1 with its drawing
    op(&mut e, &mut s, ops::GO, 0, 1, "");
    assert_eq!(cels(&s), cut2);
    assert_eq!(s.frames, 48);
    op(&mut e, &mut s, ops::GO, 0, 0, "");
    assert_eq!(cels(&s), cut1);
    assert_eq!(s.sheet.tracks[0].drawing_at(0), d);
    // the sound's place: Cut 2 starts after Cut 1's frames
    op(&mut e, &mut s, ops::GO, 0, 1, "");
    assert_eq!(s.sound.cut_start, len_of(&s, 0, 0) as i64);
    // going between cuts isn't an undo step: the undo takes the new drawing out of Cut 1
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(cels(&s), cut2, "the cut open stays as it is");
    op(&mut e, &mut s, ops::GO, 0, 0, "");
    assert!(
        s.sheet.tracks[0].cels.iter().all(|c| c.drawing != d),
        "undone in Cut 1: {:?}",
        cels(&s)
    );
}

#[test]
fn new_renamed_duplicated_moved_and_deleted_cuts_undo_and_redo() {
    let (mut e, mut s) = plain();
    // a camera on Cut 2, then a new cut after it: framed the same, open, empty
    op(&mut e, &mut s, ops::CAMERA, 0, 1, "10 20 128 72");
    let cam = s.cuts.open_cut().camera.unwrap();
    assert_eq!((cam.x, cam.y, cam.w, cam.h), (10.0, 20.0, 128.0, 72.0));
    op(&mut e, &mut s, ops::NEW_CUT, 0, 1, "");
    assert_eq!(s.cuts.scenes[0].cuts.len(), 3);
    assert_eq!((s.cuts.cut, s.cut_name.as_str()), (2, "Cut 3"));
    assert_eq!(s.cuts.open_cut().camera, Some(cam));
    assert_eq!(s.frames, 1);
    // undo: back to two cuts, Cut 2 open again
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(s.cuts.scenes[0].cuts.len(), 2);
    assert_eq!(s.cuts.cut, 1);
    assert_eq!(s.frames, 48);
    act(&mut e, &mut s, Action::Redo);
    assert_eq!(s.cuts.scenes[0].cuts.len(), 3);
    assert_eq!(s.cuts.cut, 1, "undo and redo leave the cut open as it is");
    op(&mut e, &mut s, ops::GO, 0, 2, "");
    // rename, transition, length
    op(&mut e, &mut s, ops::RENAME, 0, 2, "Close-up");
    assert_eq!(s.cut_name, "Close-up");
    op(&mut e, &mut s, ops::TRANSITION, 0, 1, "dissolve");
    assert_eq!(
        s.cuts.scenes[0].cuts[1].transition.as_deref(),
        Some("dissolve")
    );
    op(&mut e, &mut s, ops::LENGTH, 0, 2, "36");
    assert_eq!(s.frames, 36);
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(s.frames, 1);
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(s.cuts.scenes[0].cuts[1].transition, None);
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(s.cut_name, "Cut 3");
    act(&mut e, &mut s, Action::Redo);
    act(&mut e, &mut s, Action::Redo);
    act(&mut e, &mut s, Action::Redo);
    assert_eq!((s.cut_name.as_str(), s.frames), ("Close-up", 36));
    // duplicate Cut 2: its own drawings, the same timing
    op(&mut e, &mut s, ops::GO, 0, 1, "");
    let before = cels(&s);
    op(&mut e, &mut s, ops::DUPLICATE, 0, 1, "");
    assert_eq!(s.cuts.scenes[0].cuts.len(), 4);
    assert_eq!((s.cuts.cut, s.cut_name.as_str()), (2, "Cut 2 copy"));
    let copy = cels(&s);
    assert_eq!(copy.len(), before.len());
    for (a, b) in copy.iter().zip(&before) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert_eq!(x.1, y.1, "the same holds");
            assert!((x.0 == 0) == (y.0 == 0));
            assert!(x.0 == 0 || x.0 != y.0, "its own drawings");
        }
    }
    // move it to the start, then delete it: Cut 2 is open again after
    op(&mut e, &mut s, ops::MOVE, 0, 2, "-1");
    op(&mut e, &mut s, ops::MOVE, 0, 1, "-1");
    assert_eq!(s.cuts.cut, 0);
    assert_eq!(s.cuts.scenes[0].cuts[0].name, "Cut 2 copy");
    op(&mut e, &mut s, ops::DELETE, 0, 0, "");
    assert_eq!(s.cuts.scenes[0].cuts.len(), 3);
    let names: Vec<&str> = s.cuts.scenes[0]
        .cuts
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["Cut 1", "Cut 2", "Close-up"]);
    // the last cut of a scene can't go
    op(&mut e, &mut s, ops::NEW_SCENE, 0, 0, "");
    assert_eq!((s.cuts.scene, s.project.scene.as_str()), (1, "Scene 2"));
    op(&mut e, &mut s, ops::DELETE, 1, 0, "");
    assert_eq!(s.cuts.scenes[1].cuts.len(), 1);
    // the scene: renamed, moved first, deleted; undone
    op(&mut e, &mut s, ops::RENAME_SCENE, 1, 0, "Rooftop");
    op(&mut e, &mut s, ops::MOVE_SCENE, 1, 0, "-1");
    assert_eq!(
        (s.cuts.scene, s.cuts.scenes[0].name.as_str()),
        (0, "Rooftop")
    );
    op(&mut e, &mut s, ops::DELETE_SCENE, 0, 0, "");
    assert_eq!(s.cuts.scenes.len(), 1);
    assert_eq!(s.project.scene, "Scene 1");
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(s.cuts.scenes.len(), 2);
    assert_eq!(s.cuts.scenes[0].name, "Rooftop");
}

#[test]
fn a_parked_cuts_frames_are_read_as_the_sheet_would() {
    let (mut e, mut s) = plain();
    let here = pairs_at(&s, (0, 1, 14));
    op(&mut e, &mut s, ops::GO, 0, 0, "");
    // read from the model now (Cut 2 parked): the same pairs
    assert_eq!(pairs_at(&s, (0, 1, 14)), here);
    assert_eq!(scene_len(&s, 0), 1 + 48);
    assert_eq!(cut_start(&s, 0, 1), 1);
}

#[test]
fn the_whole_scene_plays_cut_after_cut_with_its_transitions() {
    let (mut e, mut s) = plain();
    // Cut 1: 12 frames (a blank held), into Cut 2 (48) with a dissolve, then a new Cut 3 (6)
    // after a flash
    op(&mut e, &mut s, ops::LENGTH, 0, 0, "12");
    op(&mut e, &mut s, ops::TRANSITION, 0, 0, "dissolve");
    op(&mut e, &mut s, ops::TRANSITION, 0, 1, "flash");
    op(&mut e, &mut s, ops::NEW_CUT, 0, 1, "");
    op(&mut e, &mut s, ops::LENGTH, 0, 2, "6");
    op(&mut e, &mut s, ops::CAMERA, 0, 1, "0 0 128 72");
    assert_eq!(scene_len(&s, 0), 12 + 48 + 6);
    s.strips.play_range = 1;
    s.strips.play_mode = 0;
    e.apply(&mut s, &Action::Play);
    e.tick(&mut s, Instant::now());
    assert_eq!((s.cuts.cut, s.frame), (0, 0), "from the scene's start");
    // (the clock starts once the first frame's drawings are in)
    let (t0, _, _) = e.frames.play_clock().unwrap();
    // (the dissolve's two held frames are made on another thread meanwhile)
    let wait = Instant::now();
    while e.frames.held.len() < 2 && wait.elapsed() < std::time::Duration::from_secs(10) {
        e.tick(&mut s, t0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(e.frames.held.len(), 2);
    let at = |n: u64| t0 + std::time::Duration::from_micros(n * 1_000_000 / 24 + 100);
    let mut seen = Vec::new();
    for n in 1..68u64 {
        e.tick(&mut s, at(n));
        seen.push((s.cuts.cut, s.frame, s.cuts.fx.clone()));
    }
    // frame 12 of the scene is Cut 2's first: the dissolve's second half, Cut 1's last frame
    // held over it, fading
    let (c, f, fx) = &seen[11];
    assert_eq!((*c, *f), (1, 0));
    let fx = fx.clone().unwrap();
    let (held, a) = fx.held.unwrap();
    assert!(a > 0.4 && a < 0.6, "{a}");
    assert_eq!(
        held.camera,
        Camera::whole(256, 128),
        "Cut 1's camera: the whole canvas"
    );
    assert_eq!(
        fx.camera,
        Camera {
            x: 0.0,
            y: 0.0,
            w: 128.0,
            h: 72.0
        }
    );
    // before the cut: Cut 1 playing, Cut 2's first frame held over it
    let (c, _, fx) = &seen[8];
    assert_eq!(*c, 0);
    assert!(fx.as_ref().unwrap().held.is_some());
    // the flash: Cut 2's last three frames darkened, Cut 3's first white
    let (c, f, fx) = &seen[58];
    assert_eq!((*c, *f), (1, 47));
    assert_eq!(fx.as_ref().unwrap().dim, Some(0.65));
    let (c, f, fx) = &seen[59];
    assert_eq!((*c, *f), (2, 0));
    assert_eq!(fx.as_ref().unwrap().white, Some(1.0));
    // once: it stops at the scene's end, on the last cut
    assert!(!s.playing);
    assert_eq!(s.cuts.cut, 2);
    assert!(s.cuts.fx.is_none() || !s.playing);
    // playing didn't make the cuts' changes undo steps of their own, nor unsaved changes of
    // going between them
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(
        s.cuts.scenes[0].cuts[1].camera, None,
        "the last step: the camera"
    );
}

#[test]
fn each_scene_keeps_its_own_sound() {
    let (mut e, mut s) = plain();
    assert_eq!(s.sound.clips.len(), 1, "the demo's line of dialogue");
    op(&mut e, &mut s, ops::NEW_SCENE, 0, 1, "");
    assert!(s.sound.clips.is_empty(), "a new scene has none");
    // moved first: still the new scene's (none)
    op(&mut e, &mut s, ops::MOVE_SCENE, 1, 0, "-1");
    assert_eq!(s.cuts.scene, 0);
    assert!(s.sound.clips.is_empty());
    // the first scene, now second, has its clip
    op(&mut e, &mut s, ops::GO, 1, 1, "");
    assert_eq!(s.sound.clips.len(), 1);
    assert_eq!(s.sound.cut_start, 1, "Cut 2 after Cut 1's frame");
    op(&mut e, &mut s, ops::GO, 0, 0, "");
    assert!(s.sound.clips.is_empty());
    assert_eq!(s.sound.cut_start, 0);
}

/// S23-T12: a transition's own length, centred on the cut; fades through black and white,
/// a wipe and an iris.
#[test]
fn transitions_have_a_length_and_the_new_kinds() {
    let cuts = [(0, 0, 0, 23), (0, 1, 0, 23)];
    let with = |kind: &str, len: Option<u32>| {
        let k = kind.to_string();
        out_frames(&cuts, &move |_, c| (c == 0).then(|| (k.clone(), len)), 24)
    };
    // a 12-frame dissolve: 6 frames each side of the cut, rising
    let d = with("dissolve", Some(12));
    let over: Vec<usize> = (0..48).filter(|&i| d[i].over.is_some()).collect();
    assert_eq!(over, (18..30).collect::<Vec<_>>());
    let a: Vec<f32> = over.iter().map(|&i| d[i].over.unwrap().1).collect();
    assert!(a.windows(2).all(|w| w[0] < w[1]), "{a:?}");
    // the default is half a second
    let d = with("dissolve", None);
    assert_eq!(d.iter().filter(|o| o.over.is_some()).count(), 12);
    // through black: brightness down to nearly none at the cut, back up after
    let f = with("fade-black", Some(10));
    let dims: Vec<f32> = (19..29).map(|i| f[i].dim.unwrap()).collect();
    assert!(
        dims[0] > 0.8 && dims[4] < 0.1 && dims[5] < 0.1 && dims[9] > 0.8,
        "{dims:?}"
    );
    assert!(f[18].dim.is_none() && f[29].dim.is_none());
    assert!(f.iter().all(|o| o.over.is_none()));
    let f = with("fade-white", Some(10));
    assert!(f[23].white.unwrap() > 0.9);
    // a wipe and an iris: shaped, growing, the incoming cut over
    for (k, sh) in [("wipe", Shape::Wipe), ("iris", Shape::Iris)] {
        let w = with(k, Some(8));
        let ks: Vec<(f32, Shape)> = (20..28)
            .map(|i| (w[i].over.unwrap().1, w[i].shape.unwrap()))
            .collect();
        assert!(ks.iter().all(|x| x.1 == sh));
        assert!(ks.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(
            w[20].over.unwrap().0,
            (0, 1, 0),
            "the incoming cut's first frame"
        );
        assert_eq!(w[25].over.unwrap().0, (0, 1, 1), "the incoming cut playing");
    }
    // a length out of range is held in range
    assert_eq!(transition_frames("dissolve", Some(1), 24), 2);
    assert_eq!(
        transition_frames("dissolve", Some(999), 24),
        TRANSITION_MOST
    );
    assert_eq!(transition_frames("flash", Some(40), 24), 5);
}
