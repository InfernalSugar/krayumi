use super::*;
use crate::state::{ColourStatus, Tool};

const W: u32 = 256;
const H: u32 = 128;

/// The demo's sheet (Clean: drawings 1–6 on frames 1–6, 7–12, 13–18…), its drawings
/// empty, on a small document.
fn plain() -> (Engine, State) {
    let mut s = State::demo();
    s.sheet.demo = false;
    s.frame = 0;
    s.onion = false;
    let mut e = Engine::new(W, H);
    tick(&mut e, &mut s, Instant::now());
    (e, s)
}

fn stroke(e: &mut Engine, s: &mut State, y: f32) {
    s.tool = Tool::Brush;
    s.set_brush_px(8.0);
    e.down(s, 20.0, y, 0.9, (0.0, 0.0), 0);
    for i in 1..50 {
        e.moved(20.0 + i as f32 * 4.0, y, 0.9, (0.0, 0.0), i * 4);
    }
    e.up();
    tick(e, s, Instant::now());
}

/// Ticks until nothing is due (thumbnails are made one a tick).
fn settle(e: &mut Engine, s: &mut State) {
    for _ in 0..64 {
        picture(e, s);
        let Some(at) = next_tick_at(e, s) else {
            return;
        };
        // (time goes by to when it's due: drawings put away after a pause, those decoded
        // ahead on another thread arriving)
        std::thread::sleep(std::time::Duration::from_millis(1));
        tick(e, s, at.max(Instant::now()));
    }
    panic!("still busy after 64 ticks");
}

fn go(e: &mut Engine, s: &mut State, f: u32) {
    assert!(apply(e, s, &Action::GoToFrame(f)));
    picture(e, s);
}

/// The picture as the canvas shows it.
fn shown(e: &mut Engine, s: &State) -> Vec<u8> {
    picture(e, s);
    if e.frames.onion_shown {
        e.frames.out.clone()
    } else {
        e.painter.rgba().to_vec()
    }
}

/// Pixels darker than the paper in rows y0..y1.
fn ink(px: &[u8], y0: u32, y1: u32) -> usize {
    px[(y0 * W * 4) as usize..(y1 * W * 4) as usize]
        .chunks(4)
        .filter(|p| p[0] < 200 && p[1] < 200)
        .count()
}

fn op(e: &mut Engine, s: &mut State, name: &str) {
    assert!(apply(e, s, &Action::Other(name.into())), "{name} is ours");
}

#[test]
fn the_painter_has_the_sheets_layers() {
    let (e, s) = plain();
    let names: Vec<&str> = e
        .painter
        .layers()
        .iter()
        .rev()
        .map(|l| l.props.name.as_str())
        .collect();
    assert_eq!(names, ["Clean", "Tie-down", "Rough", "Background"]);
    assert_eq!(s.layers.len(), 4);
    assert!(e.painter.layers()[0].props.locked, "Background is locked");
    assert_eq!(e.painter.active_layer(), s.sheet.tracks[0].layer);
    assert!(s.sheet.tracks.iter().all(|t| t.layer != 0));
    assert!(!e.painter.can_undo(), "setting up isn't an undo step");
}

#[test]
fn a_stroke_shows_on_its_drawings_frames_only() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0);
    let on1 = ink(&shown(&mut e, &s), 20, 40);
    assert!(on1 > 100, "painted on frame 1 ({on1} px)");
    // drawing 1 is held 6 frames: frame 4 shows it
    go(&mut e, &mut s, 3);
    assert_eq!(
        ink(&shown(&mut e, &s), 20, 40),
        on1,
        "held: frame 4 shows it"
    );
    // frame 7 is drawing 2: empty
    go(&mut e, &mut s, 6);
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), 0, "frame 7 doesn't");
    // a stroke there is drawing 2's
    stroke(&mut e, &mut s, 90.0);
    assert!(ink(&shown(&mut e, &s), 80, 100) > 100);
    go(&mut e, &mut s, 1);
    let px = shown(&mut e, &s);
    assert_eq!(ink(&px, 20, 40), on1, "back on frame 2: drawing 1");
    assert_eq!(ink(&px, 80, 100), 0, "without drawing 2's stroke");
    // undo from another frame changes that drawing, not the one showing
    assert!(apply(&mut e, &mut s, &Action::NextFrame));
    assert_eq!(s.frame, 2);
    e.painter.undo();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), on1);
    go(&mut e, &mut s, 6);
    assert_eq!(
        ink(&shown(&mut e, &s), 80, 100),
        0,
        "drawing 2's stroke undone"
    );
}

#[test]
fn a_new_drawing_goes_after_the_current_one_and_holds() {
    let (mut e, mut s) = plain();
    // (Settings: a new drawing follows the hold)
    s.settings.new_follows_hold = true;
    // frame 15: Clean's drawing 3 (frames 13–18)
    go(&mut e, &mut s, 14);
    assert!(apply(&mut e, &mut s, &Action::NewDrawing));
    assert_eq!(s.frame, 18, "on the new drawing, after drawing 3");
    let t = &s.sheet.tracks[0];
    assert_eq!(t.cels[3].hold, 6, "held as long as drawing 3");
    assert_eq!(t.first_frame_of(4), Some(24), "drawing 4 moved along");
    assert_eq!(s.frames, 54, "Clean (and so the cut) is 6 frames longer");
    assert_eq!(s.drawings, 7);
    stroke(&mut e, &mut s, 30.0);
    let n = ink(&shown(&mut e, &s), 20, 40);
    assert!(n > 100);
    for f in 18..24 {
        go(&mut e, &mut s, f);
        assert_eq!(
            ink(&shown(&mut e, &s), 20, 40),
            n,
            "held on frame {}",
            f + 1
        );
    }
    go(&mut e, &mut s, 24);
    assert_eq!(
        ink(&shown(&mut e, &s), 20, 40),
        0,
        "not on drawing 4's frames"
    );
    // duplicate: a copy, after it
    go(&mut e, &mut s, 18);
    op(&mut e, &mut s, ops::DUPLICATE_DRAWING);
    assert_eq!(s.frame, 24);
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), n, "the copy has its lines");
    let (d1, d2) = (
        s.sheet.tracks[0].drawing_at(18),
        s.sheet.tracks[0].drawing_at(24),
    );
    assert_ne!(d1, d2, "its own drawing");
}

/// As the web app's New drawing (apps/studio TimelinePanel `addDrawing`): inside a hold,
/// the new drawing goes after the whole exposure, held as long; past the layer's end it
/// starts on the current frame, held one frame.
#[test]
fn a_new_drawing_inside_a_hold_follows_the_web_app() {
    let (mut e, mut s) = plain();
    s.settings.new_follows_hold = true;
    go(&mut e, &mut s, 2); // frame 3, in drawing 1's six frames
    assert!(apply(&mut e, &mut s, &Action::NewDrawing));
    let t = &s.sheet.tracks[0];
    let holds: Vec<(u32, u32)> = t.cels.iter().map(|c| (c.drawing, c.hold)).take(3).collect();
    assert_eq!(holds[0], (1, 6), "drawing 1 keeps frames 1–6");
    assert_eq!(holds[1].1, 6, "the new one: frames 7–12");
    assert_eq!(holds[2], (2, 6), "drawing 2 moved to 13–18");
    assert_eq!(s.frame, 6);
    // past the end of a layer: on the current frame, one frame long
    s.active_layer = 0;
    let end = s.sheet.tracks[0].end();
    go(&mut e, &mut s, end - 1);
    assert!(apply(&mut e, &mut s, &Action::NewLayer));
    go(&mut e, &mut s, 10);
    assert!(apply(&mut e, &mut s, &Action::NewDrawing));
    let t = &s.sheet.tracks[0];
    assert_eq!(t.drawing_at(9), 0);
    assert_ne!(t.drawing_at(10), 0);
    assert_eq!(t.end(), 11, "one frame");
}

#[test]
fn painting_a_blank_frame_starts_a_drawing_there() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 14);
    op(&mut e, &mut s, ops::BLANK_FRAME);
    assert_eq!(s.frame, 18);
    assert_eq!(s.sheet.tracks[0].drawing_at(18), 0, "a blank");
    assert_eq!(ink(&shown(&mut e, &s), 0, H), 0);
    stroke(&mut e, &mut s, 30.0);
    let d = s.sheet.tracks[0].drawing_at(18);
    assert_ne!(d, 0, "the stroke started a drawing on the blank");
    assert_eq!(s.sheet.tracks[0].drawing_at(19), d, "held as the blank was");
    assert!(ink(&shown(&mut e, &s), 20, 40) > 100);
    go(&mut e, &mut s, 14);
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), 0);
}

#[test]
fn onion_skin_tints_the_neighbours_under_the_drawing() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0); // drawing 1
    go(&mut e, &mut s, 12);
    stroke(&mut e, &mut s, 100.0); // drawing 3
    go(&mut e, &mut s, 6); // drawing 2: before is 1, after is 3
    s.onion = true;
    (s.settings.onion.before, s.settings.onion.after) = (1, 1);
    let px = shown(&mut e, &s);
    let at = |px: &[u8], y: u32| {
        let i = ((y * W + 100) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    let before = at(&px, 30);
    let after = at(&px, 100);
    assert!(
        before[0] > before[1] + 30,
        "the drawing before, in red: {before:?}"
    );
    assert!(
        after[1] > after[0] + 20,
        "the drawing after, in green: {after:?}"
    );
    // a stroke on drawing 2 over the onion stays dark (the onion is under it)
    s.tool = Tool::Brush;
    e.down(&s, 20.0, 30.0, 0.9, (0.0, 0.0), 0);
    for i in 1..50 {
        e.moved(20.0 + i as f32 * 4.0, 30.0, 0.9, (0.0, 0.0), i * 4);
    }
    let (_, r) = picture(&mut e, &s).expect("the stroke shows");
    assert!(r[3] <= H / 2, "the stroke's rectangle only: {r:?}");
    e.up();
    tick(&mut e, &mut s, Instant::now());
    let px = shown(&mut e, &s);
    let line = at(&px, 30);
    assert!(
        line[0] + 60 < before[0] && line[1] < before[1],
        "the line is on top, darker than the onion alone: {line:?} over {before:?}"
    );
    // off: plain again
    s.onion = false;
    let px = shown(&mut e, &s);
    assert_eq!(ink(&px, 95, 105), 0, "no onion without onion skin");
    // the range: 2 before
    s.onion = true;
    (s.settings.onion.before, s.settings.onion.after) = (2, 1);
    go(&mut e, &mut s, 14);
    let entries = onion_entries(&s);
    assert_eq!(entries.len() / 3, 3, "two before, one after: {entries:?}");
}

#[test]
fn hidden_layers_leave_the_picture_and_undo_shows_them() {
    let (mut e, mut s) = plain();
    stroke(&mut e, &mut s, 30.0);
    assert!(ink(&shown(&mut e, &s), 20, 40) > 100);
    s.layers[0].visible = false;
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(
        ink(&shown(&mut e, &s), 20, 40),
        0,
        "hidden: not in the picture"
    );
    // undo (the painter's) shows it again, and the interface follows
    assert!(e.painter.undo());
    tick(&mut e, &mut s, Instant::now());
    assert!(s.layers[0].visible);
    assert!(ink(&shown(&mut e, &s), 20, 40) > 100);
    // a locked layer takes no paint
    s.layers[0].locked = true;
    tick(&mut e, &mut s, Instant::now());
    go(&mut e, &mut s, 6);
    stroke(&mut e, &mut s, 90.0);
    assert_eq!(ink(&shown(&mut e, &s), 80, 100), 0, "locked");
}

#[test]
fn layers_are_added_duplicated_moved_and_deleted() {
    let (mut e, mut s) = plain();
    stroke(&mut e, &mut s, 30.0);
    assert!(apply(&mut e, &mut s, &Action::NewLayer));
    assert_eq!(e.painter.layers().len(), 5, "a painter layer");
    assert_eq!(s.layers.len(), 5);
    assert_eq!(s.active_layer, 0, "the new layer, above Clean, is active");
    assert_eq!(s.layers[1].name, "Clean");
    assert_eq!(e.painter.active_layer(), s.sheet.tracks[0].layer);
    // strokes go to it: a drawing on its blank frame
    stroke(&mut e, &mut s, 90.0);
    assert_ne!(s.sheet.tracks[0].drawing_at(0), 0);
    // undo twice: the stroke, then the layer
    e.painter.undo();
    e.painter.undo();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(s.layers.len(), 4, "undo took the layer away");
    e.painter.redo();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(s.layers.len(), 5, "redo brought it back");
    assert_ne!(s.sheet.tracks[0].drawing_at(0), 0, "with its cels");
    // move Clean (index 1) up, above the new layer
    s.active_layer = 1;
    op(&mut e, &mut s, ops::LAYER_UP);
    assert_eq!(s.layers[0].name, "Clean");
    assert_eq!(s.active_layer, 0, "still Clean");
    // duplicate Clean: its own copies of the drawings
    op(&mut e, &mut s, ops::DUPLICATE_LAYER);
    assert_eq!(s.layers.len(), 6);
    assert_eq!(s.active_layer, 0, "the copy is active");
    assert_eq!(s.layers[0].name, "Clean copy");
    let (a, b) = (&s.sheet.tracks[0], &s.sheet.tracks[1]);
    assert_eq!(a.cels.len(), b.cels.len());
    assert!(
        a.cels
            .iter()
            .zip(&b.cels)
            .all(|(x, y)| x.drawing != y.drawing && x.hold == y.hold)
    );
    // its frame-1 drawing has the stroke
    let d = a.drawing_at(0);
    assert!(!e.drawing_empty(d));
    // delete it
    op(&mut e, &mut s, ops::DELETE_LAYER);
    assert_eq!(s.layers.len(), 5);
    assert_eq!(s.layers[0].name, "Clean");
}

#[test]
fn hold_mark_and_frame_edits_change_the_sheet() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 14); // Clean's drawing 3 (13–18)
    op(&mut e, &mut s, ops::HOLD[0]);
    assert_eq!(s.sheet.tracks[0].cels[2].hold, 1);
    assert_eq!(s.frames, 48, "Tie-down and Rough are 48 long");
    assert_eq!(s.sheet.tracks[0].end(), 43);
    assert_eq!(
        s.sheet.tracks[0].drawing_at(14),
        4,
        "frame 15 is drawing 4 now"
    );
    op(&mut e, &mut s, ops::KEY);
    assert_eq!(s.sheet.tracks[0].cels[3].mark, Mark::Key);
    op(&mut e, &mut s, ops::IN_BETWEEN);
    assert_eq!(s.sheet.tracks[0].cels[3].mark, Mark::InBetween);
    op(&mut e, &mut s, ops::CLEAR_MARK);
    assert_eq!(s.sheet.tracks[0].cels[3].mark, Mark::None);
    op(&mut e, &mut s, ops::INSERT_FRAME);
    assert_eq!(s.sheet.tracks[0].cels[3].hold, 7);
    op(&mut e, &mut s, ops::REMOVE_FRAME);
    op(&mut e, &mut s, ops::REMOVE_FRAME);
    assert_eq!(s.sheet.tracks[0].cels[3].hold, 5);
    op(&mut e, &mut s, ops::EXTEND_HOLD);
    assert_eq!(
        s.sheet.tracks[0].cels[3].hold, 6,
        "no blank after: one more"
    );
    op(&mut e, &mut s, ops::REVERSE);
    assert_eq!(s.sheet.tracks[0].cels[0].drawing, 6);
    op(&mut e, &mut s, ops::ALL_ON[1]);
    assert!(s.sheet.tracks[0].cels.iter().all(|c| c.hold == 2));
    assert_eq!(s.frames, 48);
    s.frame = 0;
    op(&mut e, &mut s, ops::REMOVE_DRAWING);
    assert_eq!(s.sheet.tracks[0].cels.len(), 5);
    // copy and paste: on another layer, a copy of the drawing
    go(&mut e, &mut s, 0);
    op(&mut e, &mut s, ops::COPY_FRAMES);
    s.active_layer = 1;
    op(&mut e, &mut s, ops::PASTE_FRAMES);
    // (in before the playhead's frame, as the current app pastes)
    assert_eq!(s.sheet.tracks[1].cels.len(), 4);
    let pasted = s.sheet.tracks[1].cels[0];
    assert!(!s.sheet.tracks[0].drawings().contains(&pasted.drawing));
    // the loop range
    go(&mut e, &mut s, 4);
    op(&mut e, &mut s, ops::LOOP_FROM);
    go(&mut e, &mut s, 9);
    op(&mut e, &mut s, ops::LOOP_TO);
    assert_eq!(s.sheet.loop_range, Some((4, 9)));
    // previous and next drawing on the active layer (Tie-down: the paste, then 1–12, …)
    go(&mut e, &mut s, 0);
    assert!(apply(&mut e, &mut s, &Action::NextDrawing));
    assert_eq!(s.frame, pasted.hold);
    assert!(apply(&mut e, &mut s, &Action::PreviousDrawing));
    assert_eq!(s.frame, 0);
}

#[test]
fn boiling_a_held_drawing_alternates_copies_on_twos() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0);
    crate::shell::engine::boil::apply(
        &mut e,
        &mut s,
        &crate::shell::engine::boil::BoilUi::default().action(),
    );
    let t = &s.sheet.tracks[0];
    let first: Vec<(u32, u32)> = t.cels[..3].iter().map(|c| (c.drawing, c.hold)).collect();
    assert_eq!(first[0].0, 1);
    assert!(first.iter().all(|c| c.1 == 2), "{first:?}");
    assert_eq!(s.frames, 48, "the same length");
    assert!(!e.drawing_empty(first[1].0));
}

#[test]
fn playback_advances_at_the_frame_rate_and_loops() {
    let (mut e, mut s) = plain();
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    s.frame = 44;
    assert!(apply(&mut e, &mut s, &Action::Play));
    assert!(s.playing);
    tick(&mut e, &mut s, at(0));
    assert_eq!(s.frame, 44);
    // the next frame is due 1/24 s on
    let due = next_tick_at(&e, &s).unwrap();
    assert_eq!(due.duration_since(t0).as_micros(), 41_666);
    tick(&mut e, &mut s, at(40));
    assert_eq!(s.frame, 44, "not yet");
    assert!(tick(&mut e, &mut s, at(42)));
    assert_eq!(s.frame, 45);
    // a late loop skips ahead (no drift): 100 ms is frame +2
    tick(&mut e, &mut s, at(100));
    assert_eq!(s.frame, 46);
    // looping the cut: 48 frames, so 4 on from 44 is frame 0
    tick(&mut e, &mut s, at(167));
    assert_eq!(s.frame, 0, "looped");
    // a second of frames: 24 on
    let mut shown = 0;
    let mut last = s.frame;
    for ms in (170..=1170).step_by(5) {
        tick(&mut e, &mut s, at(ms));
        if s.frame != last {
            shown += 1;
            last = s.frame;
        }
    }
    assert_eq!(shown, 24, "24 frames in a second");
    assert!(apply(&mut e, &mut s, &Action::Stop));
    assert!(!s.playing);
    tick(&mut e, &mut s, at(1200));
    settle(&mut e, &mut s);
    assert_eq!(next_tick_at(&e, &s), None, "idle when stopped");
    // once: stops on the last frame
    s.strips.play_mode = 0;
    s.frame = 46;
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, at(2000));
    tick(&mut e, &mut s, at(2200));
    assert_eq!(s.frame, 47);
    assert!(!s.playing, "once: stopped at the end");
    // ping-pong in the loop range 5–7
    s.strips.play_mode = 2;
    s.sheet.loop_range = Some((4, 6));
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, at(3000));
    // (the frame showing, outside the range, stays until the clock has started: then the
    // range's first frame, on its time)
    assert_eq!(s.frame, 47);
    tick(&mut e, &mut s, at(3000));
    let mut seen = vec![s.frame];
    for k in 1..7 {
        tick(&mut e, &mut s, at(3000 + k * 1000 / 24 + 1));
        seen.push(s.frame);
    }
    assert_eq!(seen, [4, 5, 6, 5, 4, 5, 6]);
    // 12 fps: twice as long a frame
    s.fps = 12;
    tick(&mut e, &mut s, at(5000));
    let f0 = s.frame;
    tick(&mut e, &mut s, at(5060));
    assert_eq!(s.frame, f0, "not after 60 ms at 12 fps");
    tick(&mut e, &mut s, at(5084));
    assert_ne!(s.frame, f0);
}

#[test]
fn playback_shows_each_frames_drawings() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0);
    go(&mut e, &mut s, 5);
    let t0 = Instant::now();
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, t0);
    assert!(ink(&shown(&mut e, &s), 20, 40) > 100, "frame 6: drawing 1");
    tick(&mut e, &mut s, t0 + Duration::from_millis(42));
    assert_eq!(s.frame, 6);
    let r = picture(&mut e, &s);
    assert!(r.is_some(), "the frame change goes up");
    assert_eq!(ink(e.painter.rgba(), 20, 40), 0, "frame 7: drawing 2");
}

#[test]
fn a_stroke_uploads_only_its_rectangle() {
    let (mut e, s) = plain();
    let (_, r) = picture(&mut e, &s).expect("the first picture");
    assert_eq!(r, [0, 0, W, H], "the whole document first");
    assert!(picture(&mut e, &s).is_none(), "then nothing");
    e.down(&s, 20.0, 20.0, 0.9, (0.0, 0.0), 0);
    e.moved(40.0, 24.0, 0.9, (0.0, 0.0), 8);
    let (_, r) = picture(&mut e, &s).expect("the stroke");
    assert!(r[2] * r[3] < W * H / 4, "a small rectangle: {r:?}");
    e.up();
}

#[test]
fn opacity_drags_are_one_undo_step() {
    let (mut e, mut s) = plain();
    let t0 = Instant::now();
    let id = s.sheet.tracks[0].layer;
    let op = |e: &Engine| {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .opacity
    };
    for v in [0.8, 0.6, 0.5] {
        s.sheet.tracks[0].opacity = v;
        tick(&mut e, &mut s, t0);
    }
    assert_eq!(op(&e), 0.5);
    assert!(!e.painter.can_undo(), "not recorded while it moves");
    assert!(next_tick_at(&e, &s).is_some());
    tick(&mut e, &mut s, Instant::now() + Duration::from_millis(400));
    assert!(e.painter.can_undo(), "recorded once it rests");
    e.painter.undo();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(op(&e), 1.0);
    assert_eq!(s.sheet.tracks[0].opacity, 1.0, "the slider follows undo");
}

#[test]
fn thumbnails_follow_the_drawings() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0);
    picture(&mut e, &s);
    assert!(next_tick_at(&e, &s).is_some_and(|t| t <= Instant::now()));
    tick(&mut e, &mut s, Instant::now());
    let t = s.sheet.thumbs.get(&1).expect("drawing 1's thumbnail");
    let painted = t.px.chunks(4).filter(|p| p[3] > 40).count();
    assert!(painted > 10, "the line shows in it ({painted} px)");
    // its colour status shows for the active layer's drawings
    s.sheet.status.insert(2, ColourStatus::Done);
    derive(&mut s);
    assert_eq!(s.to_colour[1], ColourStatus::Done);
    // idle: nothing due, and a tick does nothing
    settle(&mut e, &mut s);
    assert_eq!(next_tick_at(&e, &s), None);
    assert!(idle(&e, &s));
    assert!(!tick(&mut e, &mut s, Instant::now()));
}

#[test]
fn the_demo_paints_its_drawings() {
    let mut s = State::demo();
    let mut e = Engine::new(1920, 1080);
    let started = Instant::now();
    tick(&mut e, &mut s, Instant::now());
    let took = started.elapsed();
    for t in &s.sheet.tracks {
        for d in t.drawings() {
            assert!(!e.drawing_empty(d), "drawing {d} has lines");
        }
    }
    assert_eq!(s.frame, 14);
    let t = Instant::now();
    assert!(picture(&mut e, &s).is_some());
    eprintln!(
        "demo set up in {took:?}, first picture (with onion skin) in {:?}",
        t.elapsed()
    );
    // a frame change with the onion skin
    let t = Instant::now();
    apply(&mut e, &mut s, &Action::GoToFrame(18));
    assert!(picture(&mut e, &s).is_some());
    eprintln!(
        "a new drawing's picture, onion skin and all: {:?}",
        t.elapsed()
    );
}

#[test]
#[ignore = "timing, release: cargo test --release -p krayumi-native -- --ignored onion_timing --nocapture"]
fn onion_timing() {
    let mut s = State::demo();
    let mut e = Engine::new(1920, 1080);
    tick(&mut e, &mut s, Instant::now());
    picture(&mut e, &s);
    let mut times = Vec::new();
    let mut parts = Vec::new();
    for k in 0..96u32 {
        let f = (k * 7) % 48;
        let t = Instant::now();
        apply(&mut e, &mut s, &Action::GoToFrame(f));
        picture(&mut e, &s);
        times.push(t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let ent = onion_entries(&s);
        let _ = e.painter.onion_rgba(&ent, 1);
        parts.push(t.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    parts.sort_by(f64::total_cmp);
    let p = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q) as usize];
    eprintln!(
        "frame change + picture with onion: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; onion_rgba alone p50 {:.2} p95 {:.2}",
        p(&times, 0.5),
        p(&times, 0.95),
        p(&times, 1.0),
        p(&parts, 0.5),
        p(&parts, 0.95)
    );
}

/// Animate, the demo at 1920×1080, onion skin on: 20 strokes as the window feeds them (a
/// tick and a picture per input sample). Prints tick's p50/p99 and the picture after each
/// stroke ends.
#[test]
#[ignore = "timing, release: cargo test --release -p krayumi-native -- --ignored stroke_timing --nocapture"]
fn stroke_timing() {
    let mut s = State::demo();
    s.onion = true;
    let mut e = Engine::new(1920, 1080);
    tick(&mut e, &mut s, Instant::now());
    picture(&mut e, &s);
    tick(&mut e, &mut s, Instant::now());
    let (mut ticks, mut after, mut during) = (Vec::new(), Vec::new(), Vec::new());
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    for k in 0..20u32 {
        let y = 200.0 + k as f32 * 30.0;
        e.down(&s, 300.0, y, 0.8, (0.0, 0.0), 0);
        for i in 1..60u32 {
            e.moved(300.0 + i as f32 * 12.0, y, 0.8, (0.0, 0.0), i * 4);
            let t = Instant::now();
            tick(&mut e, &mut s, Instant::now());
            ticks.push(ms(t));
            let t = Instant::now();
            picture(&mut e, &s);
            during.push(ms(t));
        }
        e.up();
        let t = Instant::now();
        tick(&mut e, &mut s, Instant::now());
        ticks.push(ms(t));
        let t = Instant::now();
        picture(&mut e, &s);
        after.push(ms(t));
        // the frames after: whatever is due
        for _ in 0..3 {
            let t = Instant::now();
            tick(&mut e, &mut s, Instant::now());
            ticks.push(ms(t));
            picture(&mut e, &s);
        }
    }
    let p = |v: &mut Vec<f64>, q: f64| {
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * q) as usize]
    };
    eprintln!(
        "tick p50 {:.3} p99 {:.3} max {:.3} ms; picture during a stroke p99 {:.3} ms; after a stroke p50 {:.3} max {:.3} ms",
        p(&mut ticks, 0.5),
        p(&mut ticks, 0.99),
        p(&mut ticks, 1.0),
        p(&mut during, 0.99),
        p(&mut after, 0.5),
        p(&mut after, 1.0)
    );
}

#[test]
fn picked_frames_copy_paste_duplicate_reverse_and_cycle() {
    let (mut e, mut s) = plain();
    // (through the engine, as the window does: its steps go into the undo history)
    fn eact(e: &mut Engine, s: &mut State, a: Action) {
        e.apply(s, &a);
        e.tick(s, Instant::now());
    }
    fn eop(e: &mut Engine, s: &mut State, name: &str) {
        eact(e, s, Action::Other(name.into()));
    }
    let spelled = |s: &State| -> Vec<u32> {
        s.sheet.tracks[0]
            .spell(0)
            .into_iter()
            .map(|f| f.0)
            .collect()
    };
    // (the history starts from the timeline as the engine first sees it, as on opening)
    e.tick(&mut s, Instant::now());
    let start = spelled(&s);
    assert_eq!(&start[..12], [1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2]);
    // frames 5–8 picked: the end of drawing 1, the start of drawing 2
    s.strips.range = Some((0, FrameRange { from: 4, to: 7 }));
    eop(&mut e, &mut s, ops::REVERSE);
    assert_eq!(&spelled(&s)[..12], [1, 1, 1, 1, 2, 2, 1, 1, 2, 2, 2, 2]);
    // copy them, paste in before frame 1: the same drawings
    eop(&mut e, &mut s, ops::COPY_FRAMES);
    s.strips.range = None;
    eact(&mut e, &mut s, Action::GoToFrame(0));
    eop(&mut e, &mut s, ops::PASTE_FRAMES);
    assert_eq!(&spelled(&s)[..8], [2, 2, 1, 1, 1, 1, 1, 1]);
    assert_eq!(
        s.strips.range,
        Some((0, FrameRange { from: 0, to: 3 })),
        "the paste is picked"
    );
    // cycle the pasted frames twice more
    eop(&mut e, &mut s, ops::CYCLE[1]);
    assert_eq!(
        &spelled(&s)[..14],
        [2, 2, 1, 1, 2, 2, 1, 1, 2, 2, 1, 1, 1, 1]
    );
    // duplicate them: new drawings, after them
    s.strips.range = Some((0, FrameRange { from: 0, to: 3 }));
    let before = s.sheet.tracks[0].drawings();
    eop(&mut e, &mut s, ops::DUPLICATE_FRAMES);
    let f = spelled(&s);
    assert_eq!(&f[..4], [2, 2, 1, 1]);
    assert!(
        f[4] != 2 && f[6] != 1 && f[4] != f[6],
        "two new drawings: {:?}",
        &f[..8]
    );
    assert!(!before.contains(&f[4]) && !before.contains(&f[6]));
    assert_eq!(s.frame, 4, "the playhead on the copy");
    // every one of those an undo step of its own
    let mut undos = 0;
    while spelled(&s) != start && undos < 10 {
        eact(&mut e, &mut s, Action::Undo);
        undos += 1;
    }
    assert_eq!(spelled(&s), start, "back where it began");
    assert_eq!(undos, 4, "reverse, paste, cycle, duplicate: a step each");
}

#[test]
fn a_dragged_hold_or_cel_changes_the_sheet_and_undoes() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let start = s.sheet.tracks[0].cels.clone();
    let hold = start[1].hold;
    e.apply(
        &mut s,
        &Action::Other(format!("{}1 {}", ops::SET_HOLD, hold + 3)),
    );
    e.tick(&mut s, Instant::now());
    assert_eq!(s.sheet.tracks[0].cels[1].hold, hold + 3);
    // the second cel moved first: the playhead on it
    e.apply(&mut s, &Action::Other(format!("{}1 0", ops::MOVE_CEL)));
    e.tick(&mut s, Instant::now());
    assert_eq!(s.sheet.tracks[0].cels[0].drawing, start[1].drawing);
    assert_eq!(s.frame, 0);
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.sheet.tracks[0].cels[0].drawing, start[0].drawing);
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.sheet.tracks[0].cels, start);
    // never past the longest hold, never under one
    e.apply(&mut s, &Action::Other(format!("{}1 5000", ops::SET_HOLD)));
    assert_eq!(s.sheet.tracks[0].cels[1].hold, Track::HOLD_MAX);
    e.apply(&mut s, &Action::Other(format!("{}1 0", ops::SET_HOLD)));
    assert_eq!(s.sheet.tracks[0].cels[1].hold, 1);
}

#[test]
fn holding_r_flips_the_drawings_around_and_letting_go_comes_back() {
    let (mut e, mut s) = plain();
    let starts: Vec<u32> = s.sheet.tracks[0]
        .spans()
        .into_iter()
        .filter(|(_, c)| c.drawing != 0)
        .map(|(a, _)| a)
        .collect();
    assert!(starts.len() >= 5, "{starts:?}");
    // inside the third drawing: the two before and two after it, back and forth
    let here = starts[2] + 1;
    go(&mut e, &mut s, here);
    assert!(apply(&mut e, &mut s, &Action::Other(ops::FLIP.into())));
    // (from when it's due, not when it was asked for: a busy computer starts it late)
    let t0 = e.frames.flip.as_ref().unwrap().next - Duration::from_millis(125);
    assert_eq!(s.frame, starts[0], "the first of them at once");
    let mut seen = vec![s.frame];
    for k in 1..=8 {
        tick(&mut e, &mut s, t0 + Duration::from_millis(125 * k + 1));
        seen.push(s.frame);
    }
    let want: Vec<u32> = [0, 1, 2, 3, 4, 3, 2, 1, 0]
        .iter()
        .map(|&i| starts[i])
        .collect();
    assert_eq!(seen, want, "8 a second, back and forth");
    assert!(
        next_tick_at(&e, &s).is_some(),
        "it keeps ticking while held"
    );
    assert!(apply(&mut e, &mut s, &Action::Other(ops::FLIP_END.into())));
    assert_eq!(s.frame, here, "back where it started");
    // Shift+R: the keys and breakdowns
    let marked: Vec<u32> = s.sheet.tracks[0]
        .spans()
        .into_iter()
        .filter(|(_, c)| matches!(c.mark, Mark::Key | Mark::Breakdown))
        .map(|(a, _)| a)
        .collect();
    assert!(apply(&mut e, &mut s, &Action::Other(ops::FLIP_KEYS.into())));
    assert!(marked.contains(&s.frame), "{} in {marked:?}", s.frame);
    assert!(apply(&mut e, &mut s, &Action::Other(ops::FLIP_END.into())));
    // nothing to flip: said so, nothing moves
    s.active_layer = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.drawings().is_empty())
        .unwrap_or(0);
    s.sheet.tracks[s.active_layer].cels.clear();
    assert!(apply(&mut e, &mut s, &Action::Other(ops::FLIP.into())));
    assert!(
        s.project.note.starts_with("Nothing to flip"),
        "{}",
        s.project.note
    );
    assert_eq!(s.frame, here);
}

#[test]
fn the_onion_skin_follows_its_settings() {
    let (_e, mut s) = plain();
    s.onion = true;
    s.frame = 14; // the active layer's third drawing
    let triples = |s: &State| -> Vec<(u32, u32, u32)> {
        onion_entries(s)
            .chunks(3)
            .map(|c| (c[0], c[1], c[2]))
            .collect()
    };
    let o = &mut s.settings.onion;
    (o.before, o.after) = (3, 0);
    let got = triples(&s);
    assert_eq!(got.len(), 2, "only two drawings before the third: {got:?}");
    assert!(got.iter().all(|t| t.1 == 0xE0453A), "before: red");
    assert!(got[0].2 < got[1].2, "farthest first, fainter");
    // its own colours and strength
    let o = &mut s.settings.onion;
    (o.before, o.after) = (0, 1);
    o.after_colour = "#123456".into();
    o.opacity = 1.0;
    let got = triples(&s);
    assert_eq!(got, [(got[0].0, 0x123456, 255)]);
    // every visible layer, never a drawing that's showing
    s.settings.onion.layers = "all".into();
    let all = triples(&s);
    assert!(all.len() > 1, "{all:?}");
    let showing: Vec<u32> = s.sheet.tracks.iter().map(|t| t.drawing_at(14)).collect();
    assert!(all.iter().all(|t| !showing.contains(&t.0)));
    // keys and breakdowns only
    s.settings.onion.layers = "active".into();
    s.settings.onion.keys_only = true;
    (s.settings.onion.before, s.settings.onion.after) = (5, 5);
    let t = &s.sheet.tracks[s.active_layer];
    for (d, ..) in triples(&s) {
        let c = t.cels.iter().find(|c| c.drawing == d).unwrap();
        assert!(
            matches!(c.mark, Mark::Key | Mark::Breakdown),
            "{d}: {:?}",
            c.mark
        );
    }
    // cleaned as the current app cleans it
    let mut st = crate::settings::Settings::default();
    st.onion.before = 9;
    st.onion.opacity = 7.0;
    st.onion.before_colour = "red".into();
    st.onion.layers = "some".into();
    let c = st.clean();
    assert_eq!(c.onion.before, 5);
    assert_eq!(c.onion.opacity, 1.0);
    assert_eq!(c.onion.before_colour, "#e0453a");
    assert_eq!(c.onion.layers, "active");
}

#[test]
fn sync_markers_go_on_scene_frames_and_come_off_again() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let act = |e: &mut Engine, s: &mut State, a: Action| {
        e.apply(s, &a);
        e.tick(s, Instant::now());
    };
    act(&mut e, &mut s, Action::GoToFrame(5));
    act(&mut e, &mut s, Action::Other(ops::MARKER.into()));
    act(&mut e, &mut s, Action::GoToFrame(9));
    // tapped while playing: only adds (twice is still one)
    act(&mut e, &mut s, Action::Other(ops::MARKER_ADD.into()));
    act(&mut e, &mut s, Action::Other(ops::MARKER_ADD.into()));
    let at = |s: &State| -> Vec<u32> { cut_markers(s).into_iter().map(|m| m.0).collect() };
    assert_eq!(at(&s), [5, 9]);
    // placed by the scene's frame: the cut's start counts
    let start = cuts::cut_start(&s, s.cuts.scene, s.cuts.cut);
    assert_eq!(
        s.cuts
            .open_scene()
            .markers
            .iter()
            .map(|m| m.frame as i64)
            .collect::<Vec<_>>(),
        [start + 5, start + 9]
    );
    // off again; going to one
    act(&mut e, &mut s, Action::Other(ops::MARKER_OFF.into()));
    assert_eq!(at(&s), [5]);
    act(
        &mut e,
        &mut s,
        Action::Other(format!("{}{}", ops::MARKER_GO, start + 5)),
    );
    assert_eq!(s.frame, 5);
    // each one an undo step
    act(&mut e, &mut s, Action::Undo);
    assert_eq!(at(&s), [5, 9]);
    act(&mut e, &mut s, Action::Undo);
    act(&mut e, &mut s, Action::Undo);
    assert!(at(&s).is_empty(), "{:?}", at(&s));
}

#[test]
fn the_exposure_sheet_writes_drawings_and_notes() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let act = |e: &mut Engine, s: &mut State, a: String| {
        e.apply(s, &Action::Other(a));
        e.tick(s, Instant::now());
    };
    let start = s.sheet.tracks[0].cels.clone();
    let n = s.sheet.tracks[0].drawing_numbers().len();
    // drawing 1 written on frame 3: over the rest of what was there
    act(&mut e, &mut s, format!("{}3 1", ops::SET_KEY));
    let first = start[0].drawing;
    assert_eq!(s.sheet.tracks[0].drawing_at(3), first);
    assert_eq!(s.frame, 3);
    // the next number: a new, empty drawing
    act(&mut e, &mut s, format!("{}8 {}", ops::SET_KEY, n + 1));
    let d = s.sheet.tracks[0].drawing_at(8);
    assert!(!start.iter().any(|c| c.drawing == d), "a new drawing");
    // one it doesn't know: nothing
    let before = s.sheet.tracks[0].cels.clone();
    act(&mut e, &mut s, format!("{}9 {}", ops::SET_KEY, n + 5));
    assert_eq!(s.sheet.tracks[0].cels, before);
    // x: an empty cel
    act(&mut e, &mut s, format!("{}0 x", ops::SET_KEY));
    assert_eq!(s.sheet.tracks[0].drawing_at(0), 0);
    // notes in this cut's action and dialogue columns, and off again
    act(
        &mut e,
        &mut s,
        format!("{}action 4 She jumps", ops::SET_NOTE),
    );
    act(&mut e, &mut s, format!("{}dialogue 4 Hey!", ops::SET_NOTE));
    assert_eq!(
        s.cuts.open_cut().action.get(&4).map(String::as_str),
        Some("She jumps")
    );
    assert_eq!(
        s.cuts.open_cut().dialogue.get(&4).map(String::as_str),
        Some("Hey!")
    );
    act(&mut e, &mut s, format!("{}action 4 ", ops::SET_NOTE));
    assert!(!s.cuts.open_cut().action.contains_key(&4));
    // all undoable, back to the start
    for _ in 0..8 {
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
    }
    assert_eq!(s.sheet.tracks[0].cels, start);
    assert!(s.cuts.open_cut().dialogue.is_empty());
}

#[test]
fn pinned_frames_show_on_the_light_table_in_blue() {
    let (mut e, mut s) = plain();
    s.onion = false;
    go(&mut e, &mut s, 0);
    assert!(onion_entries(&s).is_empty(), "nothing over the canvas");
    // frame 13 pinned (drawing 3), then back to frame 1
    go(&mut e, &mut s, 12);
    assert!(apply(&mut e, &mut s, &Action::Other(ops::PIN.into())));
    go(&mut e, &mut s, 0);
    let ent = onion_entries(&s);
    let d3 = s.sheet.tracks[s.active_layer].drawing_at(12);
    assert_eq!(
        ent,
        [d3, PIN_COLOUR, 153],
        "blue, even with the onion skin off"
    );
    // on the pinned frame itself: nothing (it's showing)
    go(&mut e, &mut s, 12);
    assert!(onion_entries(&s).is_empty());
    // another cut lets the pins go; unpin all
    s.pins_in = (9, 9);
    assert!(light_table(&s).is_empty());
    s.pins_in = (s.cuts.scene, s.cuts.cut);
    assert!(apply(&mut e, &mut s, &Action::Other(ops::UNPIN_ALL.into())));
    assert!(s.pins.is_empty());
}

#[test]
fn stages_are_guessed_from_names_as_the_current_app_guesses() {
    let by = |n: &str| guess_stage(n, false, false, false);
    for (name, want) in [
        ("Storyboard", Some("board")),
        ("Board 2", Some("board")),
        ("Rough", Some("rough")),
        ("sketch", Some("rough")),
        ("Guide lines", Some("rough")),
        ("Picture 1", Some("rough")),
        ("Tie-down", Some("tiedown")),
        ("Tiedown", Some("tiedown")),
        ("Lines", Some("clean")),
        ("Ink", Some("clean")),
        ("Line art", Some("clean")),
        ("Clean-up", Some("clean")),
        ("Colour (Lines)", Some("flats")),
        ("Color", Some("flats")),
        ("Flats", Some("flats")),
        ("Shadow (Lines)", Some("shade")),
        ("Shade", Some("shade")),
        ("Highlight", Some("shade")),
        ("Rim light", Some("shade")),
        ("Tone", Some("shade")),
        ("Tones", Some("shade")),
        ("Tone lines (Lines)", Some("tone")),
        ("BG", Some("comp")),
        ("Background", Some("comp")),
        ("Layer 1", None),
        ("Toby", None),
    ] {
        assert_eq!(by(name), want, "{name}");
    }
    assert_eq!(guess_stage("Layer 2", true, false, false), Some("clean"));
    assert_eq!(guess_stage("Curves", false, true, false), Some("comp"));
    assert_eq!(guess_stage("Layer 3", false, false, true), Some("comp"));
    assert_eq!(
        guess_stage("Rough", true, false, false),
        Some("rough"),
        "a name wins"
    );
}

#[test]
fn a_layers_stage_is_set_sorted_and_undone() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let act = |e: &mut Engine, s: &mut State, a: String| {
        e.apply(s, &Action::Other(a));
        e.tick(s, Instant::now());
    };
    let id0 = s.sheet.tracks[0].layer;
    act(&mut e, &mut s, format!("{}shade", ops::SET_STAGE));
    assert_eq!(s.stages.get(&id0).map(String::as_str), Some("shade"));
    // sorted from the names (Clean, Tie-down, Rough, Background): the one set stays
    act(&mut e, &mut s, ops::SORT_STAGES.into());
    let by_name = |s: &State, n: &str| {
        let i = s.layers.iter().position(|l| l.name == n).unwrap();
        s.stages.get(&s.sheet.tracks[i].layer).cloned()
    };
    assert_eq!(s.stages.get(&id0).map(String::as_str), Some("shade"));
    assert_eq!(by_name(&s, "Tie-down").as_deref(), Some("tiedown"));
    assert_eq!(by_name(&s, "Rough").as_deref(), Some("rough"));
    assert_eq!(by_name(&s, "Background").as_deref(), Some("comp"));
    // none; each step undone
    act(&mut e, &mut s, format!("{}none", ops::SET_STAGE));
    assert!(!s.stages.contains_key(&id0));
    for _ in 0..3 {
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
    }
    assert!(s.stages.is_empty(), "{:?}", s.stages);
}

#[test]
fn a_stage_view_leaves_layers_out_of_the_canvas_only() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let at = |s: &State, n: &str| s.layers.iter().position(|l| l.name == n).unwrap();
    let id = |s: &State, n: &str| s.sheet.tracks[at(s, n)].layer;
    s.stages.insert(id(&s, "Rough"), "rough".into());
    s.stages.insert(id(&s, "Tie-down"), "tiedown".into());
    s.stages.insert(id(&s, "Clean"), "clean".into());
    // (Background has none: it shows in every view)
    s.stage_view = "final".into();
    let mut hidden = view_hidden_layers(&s);
    hidden.sort();
    let mut want = vec![id(&s, "Rough"), id(&s, "Tie-down")];
    want.sort();
    assert_eq!(hidden, want);
    e.tick(&mut s, Instant::now());
    let mut seen = e.painter.view_hidden();
    seen.sort();
    assert_eq!(seen, want, "the engine leaves them out");
    assert!(
        s.layers.iter().all(|l| l.visible),
        "their eyes don't change"
    );
    // a shown layer clipped to a left-out one brings it in
    let rough = at(&s, "Rough");
    if rough > 0 {
        s.layers[rough - 1].clip = true;
        s.stages.remove(&s.sheet.tracks[rough - 1].layer);
        assert!(!view_hidden_layers(&s).contains(&id(&s, "Rough")));
        s.layers[rough - 1].clip = false;
    }
    // a view of one stage: a new layer goes in it
    s.stage_view = "rough".into();
    assert_eq!(single_stage(&s).as_deref(), Some("rough"));
    e.apply(&mut s, &Action::NewLayer);
    e.tick(&mut s, Instant::now());
    let new = s.sheet.tracks[s.active_layer].layer;
    assert_eq!(s.stages.get(&new).map(String::as_str), Some("rough"));
    // custom: picked stages, in order; All: nothing left out
    s.stage_view = "custom".into();
    s.view_custom = vec!["clean".into()];
    assert!(view_hidden_layers(&s).contains(&id(&s, "Rough")));
    s.stage_view = "all".into();
    assert!(view_hidden_layers(&s).is_empty());
    e.tick(&mut s, Instant::now());
    assert!(e.painter.view_hidden().is_empty());
}

#[test]
fn the_stage_light_table_shows_a_left_out_stage_in_blue() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    s.onion = false;
    let at = |s: &State, n: &str| s.layers.iter().position(|l| l.name == n).unwrap();
    let rough = at(&s, "Rough");
    let rid = s.sheet.tracks[rough].layer;
    s.stages.insert(rid, "rough".into());
    s.stages
        .insert(s.sheet.tracks[at(&s, "Clean")].layer, "clean".into());
    s.table_stage = Some("rough".into());
    // in All, the roughs show already: nothing under
    assert!(table_layers(&s).is_empty());
    assert!(onion_entries(&s).is_empty());
    // Clean-up: the roughs under it, faint and blue
    s.stage_view = "clean".into();
    assert_eq!(table_layers(&s), [rough]);
    let d = s.sheet.tracks[rough].drawing_at(s.frame);
    assert!(overlays_on(&s));
    assert_ne!(d, 0, "the rough has a drawing here");
    assert_eq!(onion_entries(&s), [d, NON_PHOTO_BLUE, 128]);
    // its eye shut: not on the light table either
    s.layers[rough].visible = false;
    assert!(table_layers(&s).is_empty());
}

#[test]
fn traced_layers_are_named_and_staged_as_the_current_app_does() {
    assert_eq!(trace_stages(Some("rough")), ["tiedown", "clean"]);
    assert_eq!(trace_stages(None), ["tiedown", "clean"]);
    assert_eq!(trace_stages(Some("tiedown")), ["clean"]);
    assert_eq!(trace_stages(Some("board")), ["rough", "tiedown", "clean"]);
    assert!(trace_stages(Some("clean")).is_empty());
    assert!(trace_stages(Some("flats")).is_empty());
    for (from, st, want) in [
        ("Rough (Bob)", "clean", "Clean-up (Bob)"),
        ("Tie-down (Bob)", "clean", "Clean-up (Bob)"),
        ("Sketch  (Bob walk)", "tiedown", "Tie-down (Bob walk)"),
        ("Bob", "clean", "Clean-up (Bob)"),
        ("Rough", "tiedown", "Tie-down"),
        ("Bob (left)", "clean", "Clean-up (Bob (left))"),
        ("  ", "clean", "Clean-up"),
    ] {
        assert_eq!(trace_name(from, st), want, "{from}");
    }
}

#[test]
fn a_new_layer_from_this_is_timed_as_it_with_new_empty_drawings() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let rough = s.layers.iter().position(|l| l.name == "Rough").unwrap();
    s.active_layer = rough;
    let src = s.sheet.tracks[rough].clone();
    s.stages.insert(src.layer, "rough".into());
    let n = s.layers.len();
    e.apply(&mut s, &Action::Other(format!("{}tiedown", ops::TRACE)));
    e.tick(&mut s, Instant::now());
    assert_eq!(s.layers.len(), n + 1);
    // just above, active, in the next stage
    let li = s.active_layer;
    assert_eq!(s.layers[li].name, "Tie-down");
    assert_eq!(
        s.sheet.tracks[li + 1].layer,
        src.layer,
        "right above the rough"
    );
    let t = &s.sheet.tracks[li];
    assert_eq!(s.stages.get(&t.layer).map(String::as_str), Some("tiedown"));
    // the same holds and marks; new drawings, one for each of the rough's
    assert_eq!(t.cels.len(), src.cels.len());
    let mut pairs = std::collections::HashMap::new();
    for (a, b) in src.cels.iter().zip(&t.cels) {
        assert_eq!((a.hold, a.mark), (b.hold, b.mark));
        assert_eq!(a.drawing == 0, b.drawing == 0);
        if a.drawing != 0 {
            assert_ne!(a.drawing, b.drawing);
            assert_eq!(*pairs.entry(a.drawing).or_insert(b.drawing), b.drawing);
        }
    }
    // empty
    e.apply(&mut s, &Action::GoToFrame(0));
    e.tick(&mut s, Instant::now());
    let tl = s.sheet.tracks[li].layer;
    assert!(e.painter.layer_tiles(tl).is_empty(), "an empty drawing");
    // undone: gone, stage and all
    e.apply(&mut s, &Action::Undo);
    e.tick(&mut s, Instant::now());
    assert_eq!(s.layers.len(), n);
    assert!(!s.stages.contains_key(&tl));
}

#[test]
fn canvas_size_changes_every_frame_the_cameras_and_strokes_and_undoes_in_one_step() {
    use crate::shell::engine::canvas_size as cs;
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    stroke(&mut e, &mut s, 30.0);
    go(&mut e, &mut s, 6);
    stroke(&mut e, &mut s, 90.0);
    go(&mut e, &mut s, 0);
    settle(&mut e, &mut s);
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    s.cuts.edit()[si].cuts[ci].camera = Some(cuts::Camera {
        x: 10.0,
        y: 20.0,
        w: 100.0,
        h: 50.0,
    });
    e.tick(&mut s, Instant::now());
    let layer = e.painter.active_layer();
    let x0 = crate::shell::engine::tools::lines_tool::strokes_of(&mut e, layer)
        .first()
        .map(|st| st.pts[0]);
    // twice the size, the drawing in the middle
    let plan = cs::plan_resize((W, H), (2 * W, 2 * H), false, (0.5, 0.5));
    e.apply(&mut s, &Action::Other(cs::resize_action(&plan)));
    assert_eq!(
        (e.painter.width(), e.painter.height()),
        (2 * W, 2 * H),
        "{}",
        s.project.note
    );
    let px = |e: &mut Engine, s: &State, y0: u32, y1: u32| {
        picture(e, s);
        let w = e.painter.width();
        e.painter.rgba()[(y0 * w * 4) as usize..(y1 * w * 4) as usize]
            .chunks(4)
            .filter(|p| p[0] < 200)
            .count()
    };
    assert!(
        px(&mut e, &s, 84, 104) > 100,
        "frame 1's stroke moved down by 64"
    );
    assert_eq!(px(&mut e, &s, 20, 40), 0);
    go(&mut e, &mut s, 6);
    assert!(
        px(&mut e, &s, 144, 164) > 100,
        "frame 7's (it was put away) too"
    );
    let cam = s.cuts.scenes[si].cuts[ci].camera.unwrap();
    assert_eq!((cam.x, cam.y, cam.w, cam.h), (138.0, 84.0, 100.0, 50.0));
    if let Some(x0) = x0 {
        go(&mut e, &mut s, 0);
        let x1 = crate::shell::engine::tools::lines_tool::strokes_of(&mut e, layer)[0].pts[0];
        assert_eq!(x1, x0 + 128.0, "the editable stroke moved with it");
    }
    // one undo: all of it back
    assert!(e.apply(&mut s, &Action::Undo));
    e.tick(&mut s, Instant::now());
    assert_eq!((e.painter.width(), e.painter.height()), (W, H));
    let cam = s.cuts.scenes[si].cuts[ci].camera.unwrap();
    assert_eq!((cam.x, cam.y), (10.0, 20.0));
    go(&mut e, &mut s, 6);
    assert!(ink(&shown(&mut e, &s), 80, 100) > 100, "frame 7 as it was");
    if let Some(x0) = x0 {
        go(&mut e, &mut s, 0);
        let x1 = crate::shell::engine::tools::lines_tool::strokes_of(&mut e, layer)[0].pts[0];
        assert_eq!(x1, x0);
    }
    assert!(e.apply(&mut s, &Action::Redo));
    assert_eq!(e.painter.width(), 2 * W);
    // nothing selected: nothing to crop to
    e.apply(&mut s, &Action::Other(cs::CROP.into()));
    assert_eq!(s.project.note, "Select something first.");
    assert_eq!(e.painter.width(), 2 * W);
}

#[test]
fn shift_and_trace_moves_the_onion_skin_until_the_frame_changes() {
    // (the onion skin is tinted: anything not white)
    let tinted = |px: &[u8], y0: u32, y1: u32| {
        px[(y0 * W * 4) as usize..(y1 * W * 4) as usize]
            .chunks(4)
            .filter(|p| p[0] < 240 || p[1] < 240 || p[2] < 240)
            .count()
    };
    let (mut e, mut s) = plain();
    stroke(&mut e, &mut s, 30.0);
    go(&mut e, &mut s, 6);
    s.onion = true;
    (s.settings.onion.before, s.settings.onion.after) = (1, 0);
    tick(&mut e, &mut s, Instant::now());
    assert!(
        tinted(&shown(&mut e, &s), 20, 40) > 100,
        "the drawing before, under this one"
    );
    // the drawings before, 40 px down
    s.shift.before = [0.0, 40.0, 0.0];
    let px = shown(&mut e, &s);
    assert_eq!(tinted(&px, 20, 40), 0, "moved from where it was");
    assert!(tinted(&px, 60, 80) > 100, "to 40 px lower");
    // nothing changed in the drawing itself
    assert!(
        e.painter
            .drawing_empty(e.painter.layer_drawing(e.painter.active_layer()))
    );
    // another frame: back where they belong
    go(&mut e, &mut s, 7);
    tick(&mut e, &mut s, Instant::now());
    assert!(!s.shift.on());
}

#[test]
fn colours_convert_every_frame_the_colour_and_undo_in_one_step() {
    use crate::shell::engine::colours;
    use krayumi_export::Space;
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    // red strokes on two frames (one put away in the store)
    s.colour = [1.0, 0.0, 0.0, 1.0];
    stroke(&mut e, &mut s, 30.0);
    go(&mut e, &mut s, 6);
    stroke(&mut e, &mut s, 90.0);
    go(&mut e, &mut s, 0);
    settle(&mut e, &mut s);
    // the layer's own pixels (straight colour, no paper)
    let layer = e.painter.active_layer();
    let own = |e: &mut Engine, s: &State| {
        picture(e, s);
        e.painter.layer_rgba(layer)
    };
    // the most solid pixel of a frame (its index and colour)
    let reddest = |px: &[u8]| {
        px.chunks(4)
            .enumerate()
            .max_by_key(|(_, p)| p[3])
            .map(|(i, p)| (i, [p[0], p[1], p[2]]))
            .unwrap()
    };
    let (i0, before0) = reddest(&own(&mut e, &s));
    assert!(before0[0] as i32 - before0[1] as i32 > 100, "{before0:?}");
    go(&mut e, &mut s, 6);
    let (i6, before6) = reddest(&own(&mut e, &s));
    go(&mut e, &mut s, 0);

    e.apply(&mut s, &Action::Other(colours::TO_P3.into()));
    assert_eq!(e.space(), Space::DisplayP3, "{}", s.project.note);
    let to_p3 = colour::Converter::new(Space::Srgb, Space::DisplayP3);
    let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|k| a[k].abs_diff(b[k]) <= 2);
    let now0 = own(&mut e, &s)[i0 * 4..i0 * 4 + 3].try_into().unwrap();
    assert!(near(now0, to_p3.rgb8(before0)), "{now0:?}");
    go(&mut e, &mut s, 6);
    let now6 = own(&mut e, &s)[i6 * 4..i6 * 4 + 3].try_into().unwrap();
    assert!(near(now6, to_p3.rgb8(before6)), "frame 7 too: {now6:?}");
    // the current colour, as P3's numbers for the same red
    assert!((s.colour[0] - 0.9175).abs() < 0.01 && (s.colour[1] - 0.2003).abs() < 0.01);
    // one undo: sRGB and every frame as it was
    go(&mut e, &mut s, 0);
    assert!(e.apply(&mut s, &Action::Undo));
    e.tick(&mut s, Instant::now());
    assert_eq!(e.space(), Space::Srgb);
    // the current colour is sRGB's red again
    assert!(
        (s.colour[0] - 1.0).abs() < 0.01 && s.colour[1].abs() < 0.01,
        "{:?}",
        s.colour
    );
    let back0: [u8; 3] = own(&mut e, &s)[i0 * 4..i0 * 4 + 3].try_into().unwrap();
    assert!(near(back0, before0), "{back0:?}");
    // reading the numbers as P3 changes no pixel
    e.apply(&mut s, &Action::Other(colours::READ_AS_OTHER.into()));
    assert_eq!(e.space(), Space::DisplayP3);
    let same: [u8; 3] = own(&mut e, &s)[i0 * 4..i0 * 4 + 3].try_into().unwrap();
    assert_eq!(same, back0);
}

/// F6 a keyframe (a copy of the drawing held there, its lines with it), F7 a blank one,
/// Shift+F6 the key away again, F5 and Shift+F5 a frame more and less.
#[test]
fn keyframes_and_frames_by_the_function_keys() {
    let (mut e, mut s) = plain();
    // frame 3: Clean's drawing 1 (frames 1–6), with a line on it
    go(&mut e, &mut s, 2);
    stroke(&mut e, &mut s, 30.0);
    let n = ink(&shown(&mut e, &s), 20, 40);
    assert!(n > 100);
    op(&mut e, &mut s, ops::INSERT_KEY);
    assert_eq!(s.frame, 2, "the key starts here");
    let t = &s.sheet.tracks[0];
    assert_eq!((t.cels[0].hold, t.cels[1].hold), (2, 4));
    let copy = t.cels[1].drawing;
    assert_ne!(copy, t.cels[0].drawing, "its own drawing");
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), n, "a copy, with the line");
    // F7 on that key: a blank key on the next frame
    op(&mut e, &mut s, ops::INSERT_BLANK_KEY);
    assert_eq!(s.frame, 3);
    assert_eq!(ink(&shown(&mut e, &s), 20, 40), 0, "blank");
    // Shift+F6: gone, the copy holds over it
    op(&mut e, &mut s, ops::CLEAR_KEY);
    let t = &s.sheet.tracks[0];
    assert_eq!(t.drawing_at(3), copy);
    assert_eq!(t.cels[1].hold, 4);
    // F5, Shift+F5
    let len = s.frames;
    op(&mut e, &mut s, ops::EXTEND_FRAME);
    assert_eq!(s.sheet.tracks[0].cels[1].hold, 5);
    op(&mut e, &mut s, ops::REMOVE_FRAME);
    assert_eq!(s.sheet.tracks[0].cels[1].hold, 4);
    assert_eq!(s.frames, len);
}

/// N with Settings as they start: the new drawing is one frame long, after the whole
/// exposure, whatever its hold.
#[test]
fn a_new_drawing_is_one_frame_unless_settings_say_follow() {
    let (mut e, mut s) = plain();
    assert!(!s.settings.new_follows_hold, "off to start with");
    go(&mut e, &mut s, 2); // in drawing 1's six frames
    assert!(apply(&mut e, &mut s, &Action::NewDrawing));
    let t = &s.sheet.tracks[0];
    assert_eq!(t.cels[0].hold, 6);
    assert_eq!(t.cels[1].hold, 1, "one frame");
    assert_eq!(s.frame, 6);
}

/// A layer made the reference (its menu): a Brush stroke on another layer stays inside the
/// shape of its lines it started in; with none, it goes across.
#[test]
fn a_reference_layer_keeps_the_brush_inside_its_lines() {
    let (mut e, mut s) = plain();
    s.tool = Tool::Brush;
    s.set_brush_px(8.0);
    // a wall down the middle on layer 0 (the top layer)
    s.active_layer = 0;
    sync(&mut e, &mut s);
    e.down(&s, 128.0, 0.0, 0.9, (0.0, 0.0), 0);
    for i in 1..=40 {
        e.moved(128.0, i as f32 * 4.0, 0.9, (0.0, 0.0), i * 4);
    }
    e.up();
    tick(&mut e, &mut s, Instant::now());
    let wall = s.sheet.tracks[0].layer;
    s.tooling.paint_inside = wall;
    // on layer 1: begun left of the wall, it stops there
    s.active_layer = 1;
    sync(&mut e, &mut s);
    let colour = s.sheet.tracks[1].layer;
    e.down(&s, 20.0, 64.0, 0.9, (0.0, 0.0), 200);
    for i in 1..=50 {
        e.moved(20.0 + i as f32 * 4.0, 64.0, 0.9, (0.0, 0.0), 200 + i * 4);
    }
    e.up();
    tick(&mut e, &mut s, Instant::now());
    let px = e.painter.layer_rgba(colour);
    let a = |x: u32| px[((64 * W + x) * 4 + 3) as usize];
    // (a pencil: its grain lets some through)
    assert!(a(60) > 50, "painted inside");
    assert_eq!(a(200), 0, "not past the line");
    // no reference: across
    s.tooling.paint_inside = 0;
    e.down(&s, 20.0, 100.0, 0.9, (0.0, 0.0), 600);
    for i in 1..=50 {
        e.moved(20.0 + i as f32 * 4.0, 100.0, 0.9, (0.0, 0.0), 600 + i * 4);
    }
    e.up();
    tick(&mut e, &mut s, Instant::now());
    let px = e.painter.layer_rgba(colour);
    assert!(px[((100 * W + 200) * 4 + 3) as usize] > 50);
}

/// S23-T27: at half quality, Play makes each frame's picture ahead (half the size, the
/// frames of one drawing sharing one), shows them in place of compositing, and keeps those
/// of frames nothing changed on for the next play.
#[test]
fn playing_fast_shows_pictures_made_ahead_and_keeps_those_of_untouched_frames() {
    let (mut e, mut s) = plain();
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 30.0);
    settle(&mut e, &mut s);
    s.strips.play_quality = 1;
    let made = |e: &mut Engine| {
        let t = Instant::now();
        loop {
            e.frames.fast.take();
            if e.frames.fast.ready() == e.frames.fast.total || t.elapsed().as_secs() > 20 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let t0 = Instant::now();
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, t0);
    let total = e.frames.fast.total;
    assert!(
        total > 1 && total < s.frames as usize,
        "{total} pictures for {} frames",
        s.frames
    );
    made(&mut e);
    assert_eq!(e.frames.fast.ready(), total);
    tick(&mut e, &mut s, t0 + Duration::from_millis(5));
    let f = s.cuts.fast.clone().expect("playing fast");
    let pic = f.pic.expect("the frame's picture");
    assert_eq!((pic.w, pic.h), (W / 2, H / 2));
    assert_eq!(f.quality, 1);
    // frame 1's picture has the stroke (rows 20–40 of the canvas: 10–20 of the picture)
    if s.frame == 0 {
        let ink_rows = pic.rgba[(10 * pic.w * 4) as usize..(20 * pic.w * 4) as usize]
            .chunks(4)
            .filter(|p| p[3] > 0 && p[0] < 200)
            .count();
        assert!(ink_rows > 20, "{ink_rows}");
    }
    apply(&mut e, &mut s, &Action::Stop);
    tick(&mut e, &mut s, t0 + Duration::from_millis(300));
    assert!(s.cuts.fast.is_none());
    // painted on frame 1 again: only its picture is made again
    go(&mut e, &mut s, 0);
    stroke(&mut e, &mut s, 80.0);
    settle(&mut e, &mut s);
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(e.frames.fast.total, total);
    assert_eq!(e.frames.fast.ready(), total - 1, "the rest kept");
    made(&mut e);
    assert_eq!(e.frames.fast.ready(), total);
    apply(&mut e, &mut s, &Action::Stop);
}

/// S23-T26: playing a keys-only pose test, the painter shows each layer's last key.
#[test]
fn a_pose_test_plays_the_keys_at_their_timing() {
    let (mut e, mut s) = plain();
    let t = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
    let layer = s.sheet.tracks[t].layer;
    // the first cel a key, the next two not, the fourth a breakdown
    let cels = &mut s.sheet.tracks[t].cels;
    cels[0].mark = Mark::Key;
    cels[1].mark = Mark::None;
    cels[2].mark = Mark::None;
    cels[3].mark = Mark::Breakdown;
    let hold0 = cels[0].hold;
    let key = cels[0].drawing;
    let bd = cels[3].drawing;
    let start3: u32 = cels[..3].iter().map(|c| c.hold).sum();
    s.strips.play_poses = 2;
    s.frame = hold0;
    s.playing = true;
    assert!(show(&mut e, &s) || e.painter.layer_drawing(layer) == key);
    assert_eq!(
        e.painter.layer_drawing(layer),
        key,
        "keys only: the key held"
    );
    s.strips.play_poses = 1;
    s.frame = start3;
    show(&mut e, &s);
    assert_eq!(
        e.painter.layer_drawing(layer),
        bd,
        "keys and breakdowns: the breakdown"
    );
    // not playing: every frame as it is
    s.playing = false;
    s.frame = hold0;
    show(&mut e, &s);
    assert_eq!(
        e.painter.layer_drawing(layer),
        s.sheet.tracks[t].drawing_at(hold0)
    );
}

/// S23-T27's measure (run by hand: `cargo test --release -- --ignored four_k`): a 4K
/// canvas with 20 layers, each a drawing on every other frame, played at half quality. Once
/// its pictures are made, a frame on show takes well under a 24 fps frame (41.7 ms).
#[test]
#[ignore]
fn four_k_with_twenty_layers_plays_at_24_fps_at_half_quality() {
    let (w, h) = (3840u32, 2160u32);
    let mut s = State::demo();
    s.sheet.demo = false;
    s.onion = false;
    let mut e = Engine::new(w, h);
    tick(&mut e, &mut s, Instant::now());
    // 20 cel layers, 48 frames, a drawing every 2 frames, each a band of paint
    while s.layers.len() < 20 {
        apply(&mut e, &mut s, &Action::NewLayer);
        tick(&mut e, &mut s, Instant::now());
    }
    let frames = 48u32;
    for li in 0..s.sheet.tracks.len() {
        let mut cels = Vec::new();
        for k in 0..frames / 2 {
            let d = e.painter.new_drawing();
            let mut px = vec![0u8; (w * h * 4) as usize];
            let y0 = ((li as u32 * 97 + k * 31) % (h - 200)) as usize;
            for y in y0..y0 + 120 {
                for x in 0..w as usize {
                    let o = (y * w as usize + x) * 4;
                    px[o..o + 4].copy_from_slice(&[(li * 12) as u8, 40, 200, 255]);
                }
            }
            assert!(e.painter.put_drawing(d, &px));
            cels.push(Cel::new(d, 2, Mark::None));
        }
        s.sheet.tracks[li].kind = 'C';
        s.sheet.tracks[li].cels = cels;
    }
    derive(&mut s);
    settle(&mut e, &mut s);
    s.strips.play_quality = 1;
    let t0 = Instant::now();
    apply(&mut e, &mut s, &Action::Play);
    tick(&mut e, &mut s, t0);
    let total = e.frames.fast.total;
    loop {
        e.frames.fast.take();
        if e.frames.fast.ready() == total || t0.elapsed().as_secs() > 600 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let made = t0.elapsed();
    assert_eq!(e.frames.fast.ready(), total);
    // a second of play: each tick's cost
    let start = Instant::now();
    let mut worst = Duration::ZERO;
    let mut shown = 0;
    let mut last = s.frame;
    for ms in (0..1000).step_by(5) {
        let a = Instant::now();
        tick(&mut e, &mut s, start + Duration::from_millis(ms));
        worst = worst.max(a.elapsed());
        if s.frame != last {
            shown += 1;
            last = s.frame;
            assert!(
                s.cuts.fast.as_ref().is_some_and(|f| f.pic.is_some()),
                "frame {} pictured",
                s.frame
            );
        }
    }
    eprintln!(
        "4K × 20 layers, {frames} frames: {total} pictures made in {:.1} s; playing, the worst tick {:.2} ms; {shown} frames a second",
        made.as_secs_f64(),
        worst.as_secs_f64() * 1000.0
    );
    assert!(shown >= 23, "{shown} frames in a second");
    assert!(worst < Duration::from_millis(20), "{worst:?}");
}

/// A picture imported onto its new layer in an animation (the new layer blank on this
/// frame) stays once placed, and is there again after another frame was shown (it was put
/// away as a blank, the audit of 2026-12-13 found).
#[test]
fn an_imported_picture_stays_on_its_new_layer_once_placed() {
    let (mut e, mut s) = plain();
    let frame = s.frame;
    let rgba = vec![200u8; 40 * 30 * 4];
    crate::shell::engine::tools::import_picture(&mut e, &mut s, "Picture", 40, 30, rgba);
    let layer = e.painter.active_layer();
    e.apply(&mut s, &Action::Other("Transform: commit".into()));
    settle(&mut e, &mut s);
    let has_paint = |e: &Engine| e.painter.layer_rgba(layer).chunks(4).any(|p| p[3] > 150);
    assert!(has_paint(&e), "placed");
    go(&mut e, &mut s, frame + 1);
    settle(&mut e, &mut s);
    go(&mut e, &mut s, frame);
    settle(&mut e, &mut s);
    assert!(has_paint(&e), "still there after another frame was shown");
}

/// Frames boxed on several layers (the timeline's box, 12-21): a frame tool reverses each
/// layer's picked frames, not only the first's.
#[test]
fn a_frame_tool_works_on_every_boxed_layer() {
    let (mut e, mut s) = plain();
    e.tick(&mut s, Instant::now());
    let spelled = |s: &State, li: usize| -> Vec<u32> {
        s.sheet.tracks[li]
            .spell(0)
            .into_iter()
            .map(|f| f.0)
            .collect()
    };
    // the same on the second layer as on the first: its drawings, in its timing
    let first = s.sheet.tracks[0].cels.clone();
    assert!(s.sheet.tracks.len() >= 2, "two layers to box");
    s.sheet.tracks[1].cels = first;
    s.sheet.tracks[1].kind = 'C';
    let before: Vec<Vec<u32>> = (0..2).map(|li| spelled(&s, li)).collect();
    let r = FrameRange { from: 4, to: 7 };
    s.strips.boxed = vec![(0, r), (1, r)];
    s.strips.range = Some((0, r));
    e.apply(&mut s, &Action::Other(ops::REVERSE.into()));
    e.tick(&mut s, Instant::now());
    for (li, was) in before.iter().enumerate().take(2) {
        let now = spelled(&s, li);
        assert_ne!(now[..12], was[..12], "layer {li} reversed");
        let mut want = was.clone();
        want[4..8].reverse();
        assert_eq!(now[..12], want[..12], "layer {li}");
    }
    assert_eq!(s.strips.boxed.len(), 2, "still boxed");
}
