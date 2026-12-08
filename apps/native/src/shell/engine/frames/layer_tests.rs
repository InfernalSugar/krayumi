//! The layers panel's edits as the engine carries them out: each one painter undo step,
//! undone and redone, with the interface's layers and groups following.

use super::*;
use crate::state::Tool;

const W: u32 = 256;
const H: u32 = 128;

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

/// Strokes that cover: the Liner, three times over.
fn dark_stroke(e: &mut Engine, s: &mut State, y: f32) {
    s.brush_id = "deevad-liner".into();
    for _ in 0..3 {
        stroke(e, s, y);
    }
    s.brush_id = "deevad-2b-pencil".into();
}

fn op(e: &mut Engine, s: &mut State, name: &str) {
    assert!(apply(e, s, &Action::Other(name.into())), "{name} is ours");
}

fn undo(e: &mut Engine, s: &mut State) {
    assert!(e.painter.undo(), "something to undo");
    tick(e, s, Instant::now());
}

fn redo(e: &mut Engine, s: &mut State) {
    assert!(e.painter.redo(), "something to redo");
    tick(e, s, Instant::now());
}

/// The picture as the canvas shows it.
fn shown(e: &mut Engine, s: &State) -> Vec<u8> {
    picture(e, s);
    e.painter.rgba().to_vec()
}

/// Pixels darker than the paper in rows y0..y1.
fn ink(px: &[u8], y0: u32, y1: u32) -> usize {
    px[(y0 * W * 4) as usize..(y1 * W * 4) as usize]
        .chunks(4)
        .filter(|p| p[0] < 200 && p[1] < 200)
        .count()
}

fn props(e: &Engine, s: &State, i: usize) -> brush::LayerProps {
    let id = s.sheet.tracks[i].layer;
    e.painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .unwrap()
        .props
        .clone()
}

#[test]
fn name_blend_clip_and_alpha_lock_are_one_undo_step_each() {
    let (mut e, mut s) = plain();
    // Tie-down (index 1): each change from the interface reaches the painter, recorded
    s.layers[1].name = "Inks".into();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(props(&e, &s, 1).name, "Inks");
    s.layers[1].blend = brush::Blend::Multiply;
    tick(&mut e, &mut s, Instant::now());
    s.layers[1].clip = true;
    tick(&mut e, &mut s, Instant::now());
    s.layers[1].alpha_lock = true;
    tick(&mut e, &mut s, Instant::now());
    let p = props(&e, &s, 1);
    assert_eq!(
        (p.blend, p.clip, p.alpha_lock),
        (brush::Blend::Multiply, true, true)
    );
    // undone one at a time, the interface following
    undo(&mut e, &mut s);
    assert!(!s.layers[1].alpha_lock && s.layers[1].clip);
    undo(&mut e, &mut s);
    assert!(!s.layers[1].clip);
    assert_eq!(s.layers[1].blend, brush::Blend::Multiply);
    undo(&mut e, &mut s);
    assert_eq!(s.layers[1].blend, brush::Blend::Normal);
    undo(&mut e, &mut s);
    assert_eq!(s.layers[1].name, "Tie-down");
    assert!(!e.painter.can_undo());
    // and redone
    for _ in 0..4 {
        redo(&mut e, &mut s);
    }
    let l = &s.layers[1];
    assert_eq!(l.name, "Inks");
    assert!(l.clip && l.alpha_lock && l.blend == brush::Blend::Multiply);
}

#[test]
fn merge_down_puts_the_layer_into_the_one_below() {
    let (mut e, mut s) = plain();
    // a new layer above Clean, painted; Clean painted elsewhere
    s.active_layer = 0;
    stroke(&mut e, &mut s, 30.0);
    assert!(apply(&mut e, &mut s, &Action::NewLayer));
    stroke(&mut e, &mut s, 90.0);
    assert_eq!(s.layers.len(), 5);
    let clean = s.sheet.tracks[1].layer;
    op(&mut e, &mut s, ops::MERGE_DOWN);
    assert_eq!(s.layers.len(), 4, "the layer went into Clean");
    assert_eq!(
        s.sheet.tracks[s.active_layer].layer, clean,
        "Clean is active"
    );
    let px = shown(&mut e, &s);
    assert!(
        ink(&px, 25, 36) > 50 && ink(&px, 85, 96) > 50,
        "both strokes show"
    );
    let d = s.sheet.tracks[0].drawing_at(0);
    let rgba = e.drawing_rgba(d);
    let has = |y0: u32, y1: u32| {
        rgba[(y0 * W * 4) as usize..(y1 * W * 4) as usize]
            .chunks(4)
            .any(|p| p[3] > 0)
    };
    assert!(has(85, 96), "Clean's drawing has the merged stroke");
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), 5, "undo: the layer is back");
    assert!(
        !s.sheet.tracks[0].cels.is_empty(),
        "with its drawing on the timeline"
    );
    let rgba = e.drawing_rgba(d);
    assert!(
        !rgba[(85 * W * 4) as usize..(96 * W * 4) as usize]
            .chunks(4)
            .any(|p| p[3] > 0),
        "and Clean's drawing without it"
    );
    redo(&mut e, &mut s);
    assert_eq!(s.layers.len(), 4);
}

#[test]
fn a_mask_hides_is_applied_and_deleted_each_undoable() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    stroke(&mut e, &mut s, 30.0);
    let full = ink(&shown(&mut e, &s), 25, 36);
    assert!(full > 50);
    // a mask: the brush goes to it, and paint on it hides
    op(&mut e, &mut s, ops::ADD_MASK);
    assert!(s.layers[0].mask && s.layers[0].editing_mask);
    dark_stroke(&mut e, &mut s, 30.0);
    assert!(s.layers[0].editing_mask, "still on the mask");
    let hidden = ink(&shown(&mut e, &s), 25, 36);
    assert!(hidden < full / 4, "the mask hides it: {hidden} of {full}");
    // painting the layer again (the toggle), then undoing the mask's stroke
    op(&mut e, &mut s, ops::EDIT_MASK);
    assert!(!s.layers[0].editing_mask);
    for _ in 0..3 {
        undo(&mut e, &mut s);
    }
    assert!(
        ink(&shown(&mut e, &s), 25, 36) >= full - 2,
        "undo: shown again"
    );
    for _ in 0..3 {
        redo(&mut e, &mut s);
    }
    assert!(ink(&shown(&mut e, &s), 25, 36) < full / 4);
    // apply: no mask, the hidden part gone from the pixels
    op(&mut e, &mut s, ops::APPLY_MASK);
    assert!(!s.layers[0].mask);
    assert!(ink(&shown(&mut e, &s), 25, 36) < full / 4);
    undo(&mut e, &mut s);
    assert!(s.layers[0].mask, "undo: the mask is back");
    // delete: everything shows again
    op(&mut e, &mut s, ops::DELETE_MASK);
    assert!(!s.layers[0].mask);
    assert!(ink(&shown(&mut e, &s), 25, 36) >= full - 2);
    undo(&mut e, &mut s);
    assert!(s.layers[0].mask);
    assert!(ink(&shown(&mut e, &s), 25, 36) < full / 4);
}

#[test]
fn another_frame_ends_painting_the_mask() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    op(&mut e, &mut s, ops::ADD_MASK);
    assert!(e.painter.is_editing_mask());
    // frame 7 shows Clean's second drawing
    assert!(apply(&mut e, &mut s, &Action::GoToFrame(6)));
    picture(&mut e, &s);
    assert!(!e.painter.is_editing_mask());
    let id = s.sheet.tracks[0].layer;
    assert_eq!(e.painter.layer_drawing(id), s.sheet.tracks[0].drawing_at(6));
}

#[test]
fn the_masks_pictures_are_made_once_the_pen_rests() {
    let (mut e, mut s) = plain();
    s.active_layer = 0;
    op(&mut e, &mut s, ops::ADD_MASK);
    let id = s.sheet.tracks[0].layer;
    tick(&mut e, &mut s, Instant::now() + Duration::from_secs(1));
    let t = s.mask_thumbs.get(&id).expect("a picture of the mask");
    assert!(
        t.px.chunks(4).all(|p| p[0] == 255),
        "an empty mask is white"
    );
    dark_stroke(&mut e, &mut s, 64.0);
    e.frames.gpu.input_at = None;
    tick(&mut e, &mut s, Instant::now());
    let t = &s.mask_thumbs[&id];
    assert!(t.px.chunks(4).any(|p| p[0] < 128), "the stroke shows dark");
    op(&mut e, &mut s, ops::DELETE_MASK);
    tick(&mut e, &mut s, Instant::now());
    assert!(s.mask_thumbs.is_empty());
}

#[test]
fn groups_are_made_changed_and_taken_apart_each_undoable() {
    let (mut e, mut s) = plain();
    // Tie-down in a group
    s.active_layer = 1;
    op(&mut e, &mut s, ops::NEW_GROUP);
    assert_eq!(s.groups.len(), 1);
    let g = s.groups[0].id;
    assert_eq!(s.layers[1].group, g);
    // Clean joins it where it is, above Tie-down (dropped next to it)
    let clean = s.sheet.tracks[0].layer;
    op(
        &mut e,
        &mut s,
        &format!("{}{clean} 3 {g}", ops::MOVE_LAYER_TO),
    );
    assert_eq!(s.layers[0].group, g, "Clean is in the group");
    assert_eq!(s.layers[0].name, "Clean");
    // the group's eye and name: one step each; its opacity: one once the drag rests
    s.groups[0].visible = false;
    tick(&mut e, &mut s, Instant::now());
    assert!(!e.painter.groups()[0].visible);
    s.groups[0].name = "Character".into();
    tick(&mut e, &mut s, Instant::now());
    assert_eq!(e.painter.groups()[0].name, "Character");
    let t0 = Instant::now();
    for v in [0.8, 0.5] {
        s.groups[0].opacity = v;
        tick(&mut e, &mut s, t0);
    }
    tick(&mut e, &mut s, Instant::now() + Duration::from_millis(400));
    assert_eq!(e.painter.groups()[0].opacity, 0.5);
    undo(&mut e, &mut s);
    assert_eq!(s.groups[0].opacity, 1.0, "the drag was one step");
    undo(&mut e, &mut s);
    assert_eq!(s.groups[0].name, format!("Group {g}"));
    undo(&mut e, &mut s);
    assert!(s.groups[0].visible);
    redo(&mut e, &mut s);
    redo(&mut e, &mut s);
    redo(&mut e, &mut s);
    assert_eq!(s.groups[0].name, "Character");
    // Clean leaves it
    s.active_layer = 0;
    op(&mut e, &mut s, ops::LEAVE_GROUP);
    assert_eq!(s.layers[0].group, 0);
    undo(&mut e, &mut s);
    assert_eq!(s.layers[0].group, g);
    // ungroup: the layers stay, the group goes
    op(&mut e, &mut s, &ops::group_op(ops::UNGROUP, g));
    assert!(s.groups.is_empty());
    assert_eq!(s.layers.len(), 4);
    assert!(s.layers.iter().all(|l| l.group == 0));
    undo(&mut e, &mut s);
    assert_eq!(s.groups.len(), 1);
    // move the group down past Rough
    op(&mut e, &mut s, &ops::group_op(ops::GROUP_DOWN, g));
    assert_eq!(s.layers[0].name, "Rough");
    undo(&mut e, &mut s);
    assert_eq!(s.layers[0].name, "Clean");
    // merge it: one layer
    op(&mut e, &mut s, &ops::group_op(ops::MERGE_GROUP, g));
    assert_eq!(s.layers.len(), 3);
    assert!(s.groups.is_empty());
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), 4);
    assert_eq!(s.groups.len(), 1);
    // delete it with its layers
    op(&mut e, &mut s, &ops::group_op(ops::DELETE_GROUP, g));
    assert_eq!(s.layers.len(), 2);
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), 4);
    assert_eq!(s.layers[0].name, "Clean");
    assert!(!s.sheet.tracks[0].cels.is_empty(), "the cels came back too");
}

#[test]
fn moving_a_layer_takes_the_group_it_passes() {
    let (mut e, mut s) = plain();
    s.active_layer = 1;
    op(&mut e, &mut s, ops::NEW_GROUP);
    let g = s.groups[0].id;
    // Clean moves down: past Tie-down, into its group (as the current app)
    s.active_layer = 0;
    op(&mut e, &mut s, ops::LAYER_DOWN);
    assert_eq!(s.layers[1].name, "Clean");
    assert_eq!(s.layers[1].group, g);
    undo(&mut e, &mut s);
    assert_eq!(s.layers[0].name, "Clean");
    assert_eq!(s.layers[0].group, 0);
}

/// S18-T42: picked layers merged, grouped and duplicated, Combine down and Flatten: each
/// one undo step; Alt+click on an eye solos a layer and again brings the eyes back.
#[test]
fn several_layers_merged_grouped_duplicated_flattened_and_soloed() {
    let (mut e, mut s) = plain();
    // three layers, each with a stroke
    stroke(&mut e, &mut s, 20.0);
    e.apply(&mut s, &Action::NewLayer);
    tick(&mut e, &mut s, Instant::now());
    stroke(&mut e, &mut s, 60.0);
    e.apply(&mut s, &Action::NewLayer);
    tick(&mut e, &mut s, Instant::now());
    stroke(&mut e, &mut s, 100.0);
    let n = s.layers.len();
    let ids: Vec<u32> = s.sheet.tracks.iter().map(|t| t.layer).collect();
    let before = shown(&mut e, &s);
    let steps = e.painter.history_steps().0.len();
    // the top and the bottom one merged: one fewer, the picture the same, one step
    let (top, bottom) = (ids[0], ids[n - 1]);
    op(
        &mut e,
        &mut s,
        &format!("{}{top} {bottom}", ops::MERGE_LAYERS),
    );
    assert_eq!(s.layers.len(), n - 1);
    assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
    assert_eq!(
        ink(&shown(&mut e, &s), 0, H),
        ink(&before, 0, H),
        "the picture as it was"
    );
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), n);
    // grouped
    op(
        &mut e,
        &mut s,
        &format!("{}{top} {bottom}", ops::GROUP_LAYERS),
    );
    assert_eq!(s.groups.len(), 1);
    assert_eq!(e.painter.history_steps().0.len(), steps + 1);
    undo(&mut e, &mut s);
    assert!(s.groups.is_empty());
    // duplicated: two more layers, one step
    op(
        &mut e,
        &mut s,
        &format!("{}{top} {bottom}", ops::DUPLICATE_LAYERS),
    );
    assert_eq!(s.layers.len(), n + 2);
    assert_eq!(e.painter.history_steps().0.len(), steps + 1);
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), n);
    // Combine down: the active one and the one below, in a group
    s.active_layer = 0;
    op(&mut e, &mut s, ops::COMBINE_DOWN);
    assert_eq!(s.groups.len(), 1);
    undo(&mut e, &mut s);
    // Flatten: one layer, the picture the same
    op(&mut e, &mut s, ops::FLATTEN);
    assert_eq!(s.layers.len(), 1);
    assert_eq!(ink(&shown(&mut e, &s), 0, H), ink(&before, 0, H));
    undo(&mut e, &mut s);
    assert_eq!(s.layers.len(), n);
    // solo: only that one shown, then every eye back
    crate::shell::panel::solo(&mut s, 1);
    assert!(s.layers[1].visible && !s.layers[0].visible && !s.layers[2].visible);
    crate::shell::panel::solo(&mut s, 1);
    assert!(s.layers.iter().all(|l| l.visible));
}
