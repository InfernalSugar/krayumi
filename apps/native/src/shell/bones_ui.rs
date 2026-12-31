//! Bones on screen (S15-T09): while the card is open the canvas is the bones' (not the
//! brush's): drag to draw a bone (from another's tail: its child), or, posing, drag a
//! bone's tail to turn it (a key on the frame shown when let go). The card: Draw bones /
//! Pose, the keys, on ones / twos / threes, pins (another layer turning with a bone),
//! Make the frames, Close. S23-T03: Springs, a bone picked made springy (stiffness,
//! damping, gravity: it lags, swings and settles on its own), and Bake into keys.
//! S23-T04: Sliders, poses saved along a slider or on a 2D pad, blended and added on top
//! of the keys; the slider's value keyed on frames. S23-T05: bones named (Draw), and in
//! Pose an animation saved to the drawing library and put on another rig. S23-T06: in
//! Pose, between two keys, a breakdown proposed (favour, arc) with each joint's path shown.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::bones::{
    self, ADD, BAKE, BREAKDOWN, BoneDrag as Drag, CLOSE, CYCLE_DELETE, CYCLE_NAME, CYCLE_SAVE,
    CYCLE_USE, DEFORM_KEY, DEFORM_NEW, DEFORM_REACH, DEFORM_REMOVE, DEFORM_UNKEY, DRAG_MODES,
    FIX_JOINT, KEY, MAKE, NAME, PAINT, PIN, PLANT, PLANT_AT, ROOT, SLIDER_DRIVE, SLIDER_KEY,
    SLIDER_NAME, SLIDER_NEW, SLIDER_POSE, SLIDER_REMOVE, SLIDER_SHAPE, SLIDER_SWAP, SLIDER_UNKEY,
    SLIDER_UNPOSE, SLIDER_UNSHAPE, SPRING, STEP, STRETCH, UNDO_BONE, UNKEY, UNPAINT, UNPLANT, WIND,
};
use crate::shell::engine::limbs;
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 572.0;
const PAD: f32 = 28.0;
/// The modes: an icon (24 × 24) and a name each.
const MODE_TABS: [(&str, &str); 6] = [
    (
        "M5 19L19 5 M5 19a2 2 0 1 0 0 .01 M19 5a2 2 0 1 0 0 .01",
        "Draw",
    ),
    ("M12 4a2 2 0 1 0 0 4 M12 8v6 M8 21l4-7 4 7 M6 11h12", "Pose"),
    ("M4 17c4-9 12-9 16 0", "Weights"),
    ("M7 3c7 2-7 5 0 7s-7 5 0 7 7 4 0 4", "Springs"),
    ("M4 7h16 M4 17h16 M9 5v4 M15 15v4", "Sliders"),
    ("M4 18C8 4 16 4 20 18", "Bend"),
];
const BONE: [f32; 4] = [0.95, 0.55, 0.12, 1.0];
/// a springy bone's colour
const SPRINGY: [f32; 4] = [0.16, 0.66, 0.78, 1.0];

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if s.home.shown || !s.bones_ui.open {
        return;
    }
    let layer = s.bones_ui.layer;
    let Some(rig) = s.rigs.get(&layer).cloned() else {
        return;
    };
    let posing = s.bones_ui.mode == 1;
    let weighting = s.bones_ui.mode == 2;
    let springing = s.bones_ui.mode == 3;
    let bending = s.bones_ui.mode == 5;
    let shaping = s
        .bones_ui
        .shaping
        .filter(|(i, _)| bending && rig.sliders.get(*i).is_some_and(|sl| !sl.pad));
    let drag_mode = s.bones_ui.drag_mode.min(DRAG_MODES.len() - 1);
    // (bend: the picked deformer's points shown, the one being dragged as it is)
    let mut deform_draft = s.bones_ui.deform_draft.clone();
    let mut placing = s.bones_ui.placing.clone();
    let bend_pick = s.bones_ui.deform.min(rig.deformers.len().saturating_sub(1));
    let bend_pts: Vec<(f32, f32)> = match (rig.deformers.get(bend_pick), &deform_draft) {
        // (for a slider: as its shape has them at that spot)
        (Some(d), None) if d.kind != "squash" && shaping.is_some() => {
            bones::shown_deform(s, &rig, &bones::shown_turns(s))
                .get(bend_pick)
                .cloned()
                .unwrap_or_default()
        }
        (Some(d), Some(v)) if d.kind != "squash" && v.len() == d.rest.len() => v.clone(),
        (Some(d), _) if d.kind != "squash" => {
            crate::shell::engine::deform::points_at(d, s.frame as f32)
        }
        _ => Vec::new(),
    };
    let slidering = s.bones_ui.mode == 4;
    // (sliders: bones are dragged only while making the slider's poses)
    let slider_posing = slidering && s.bones_ui.slider_edit && !rig.sliders.is_empty();
    let radius = if s.bones_ui.radius > 0.0 {
        s.bones_ui.radius
    } else {
        24.0
    };
    let mut dabs = s.bones_ui.dabs.clone();
    let mut picked = s.bones_ui.bone.min(rig.bones.len().saturating_sub(1));
    let n = rig.bones.len();
    // the pose shown: the drag's, else the keys' on this frame
    let dragging: Option<Drag> = s.bones_ui.drag;
    let mut turns: Vec<f32> = bones::shown_turns(s);
    let mut drag_now = dragging;
    let mut slider_pose: Option<Vec<f32>> = None;
    // the root's move shown: being dragged, else the keys'
    let live_shift = match dragging {
        Some(Drag::Move(from, grab)) => {
            let p = f.pointer();
            let d = s.view.to_doc(canvas, p.x, p.y);
            (from.0 + d.0 - grab.0, from.1 + d.1 - grab.1)
        }
        _ => bones::shown_shift(s),
    };
    let mut lengths = bones::shown_lengths(s, &rig);
    if let Some(Drag::Move(..)) = dragging {
        // (what's planted stays as the body moves)
        turns = bones::hold_planted(&rig, s.frame, turns, &lengths, live_shift, None);
    }
    let placed = if posing || springing || slidering || bending {
        bones::pose_full(&rig.bones, &turns, &lengths, live_shift)
    } else {
        bones::pose(&rig.bones, &vec![0.0; n])
    };
    let mut acts: Vec<String> = Vec::new();
    // the breakdown's arcs: each joint's path through it (S23-T06)
    let arcs = if posing && s.bones_ui.bd_show && s.bones_ui.bd_frame == s.frame {
        bones::joint_arcs(
            &rig,
            s.frame,
            s.bones_ui.bd_favour.unwrap_or(0.5),
            s.bones_ui.bd_arc,
            16,
        )
    } else {
        Vec::new()
    };
    // ---- the canvas: the bones', not the brush's ----
    // (the canvas-first interface: in the room its corners leave)
    let room = crate::shell::corners::clear_of(canvas);
    let h = kit::card_h(f, "window/Bones", 480.0);
    let card = Rect::new(
        room.right() - W - 16.0,
        (room.y + 16.0).min(f.window().bottom() - 8.0 - h),
        W,
        h,
    );
    let card = crate::shell::corners::clear_of_cards(card, s);
    f.overlay(|f| {
        f.block(canvas);
        let t = f.theme();
        let res = f.interact(id("bones/canvas"), canvas);
        f.describe(
            "bones/canvas",
            Role::Generic,
            if posing || slider_posing {
                "Drag a bone's end to pose it"
            } else {
                "Drag to draw a bone"
            },
        );
        let p = f.pointer();
        let doc = s.view.to_doc(canvas, p.x, p.y);
        let screen = |q: (f32, f32)| s.view.to_screen(canvas, q.0, q.1);
        // posing: the drawing bent as the bones are, a ghost over it
        if (posing || slidering || bending)
            && let Some((gw, gh, px, key)) = &s.bones_ui.ghost
        {
            let a = screen((0.0, 0.0));
            let b = screen((s.view.doc_w as f32, s.view.doc_h as f32));
            f.picture(
                &format!("bones/ghost/{key}"),
                *gw,
                *gh,
                px,
                Rect::new(a.0, a.1, b.0 - a.0, b.1 - a.1),
            );
        }
        // painting weights: what's painted (the bone picked's stronger), the stroke going on
        if weighting {
            let k = s.view.zoom.max(0.01);
            for &(bi, x, y, r) in rig.paint.iter() {
                let c = screen((x, y));
                let rr = r * k;
                let a = if bi == picked { 0.22 } else { 0.07 };
                f.put(
                    Quad::rect(c.0 - rr, c.1 - rr, rr * 2.0, rr * 2.0, alpha(BONE, a)).radius(rr),
                );
            }
            for &(x, y) in &dabs {
                let c = screen((x, y));
                let rr = radius * k;
                f.put(
                    Quad::rect(c.0 - rr, c.1 - rr, rr * 2.0, rr * 2.0, alpha(BONE, 0.25))
                        .radius(rr),
                );
            }
            let rr = radius * k;
            f.put(
                Quad::rect(p.x - rr, p.y - rr, rr * 2.0, rr * 2.0, [0.0; 4])
                    .radius(rr)
                    .border(1.5, BONE),
            );
        }
        // the bones
        for (i, b) in rig.bones.iter().enumerate() {
            let (h, tl) = (screen(placed[i].head), screen(bones::tail(b, &placed[i])));
            let width = if (weighting || springing || posing) && i == picked {
                10.0
            } else {
                6.0
            };
            let colour = if rig.springs.contains_key(&i) {
                SPRINGY
            } else {
                BONE
            };
            f.put(Quad::segment(h, tl, width, alpha(colour, 0.85)));
            f.put(
                Quad::rect(h.0 - 6.0, h.1 - 6.0, 12.0, 12.0, t.card)
                    .radius(6.0)
                    .border(2.5, BONE),
            );
            f.put(Quad::rect(tl.0 - 4.0, tl.1 - 4.0, 8.0, 8.0, BONE).radius(4.0));
            // planted: a ring round its end, a line under it
            if (posing || springing || slidering) && bones::plant_on(&rig, i, s.frame).is_some() {
                f.put(
                    Quad::rect(tl.0 - 10.0, tl.1 - 10.0, 20.0, 20.0, [0.0; 4])
                        .radius(10.0)
                        .border(2.5, SPRINGY),
                );
                f.put(Quad::rect(tl.0 - 14.0, tl.1 + 12.0, 28.0, 3.0, SPRINGY).radius(1.5));
            }
        }
        for path in &arcs {
            for (k, q) in path.iter().enumerate() {
                let c = screen(*q);
                let r = if k == 0 || k + 1 == path.len() {
                    4.0
                } else {
                    2.5
                };
                f.put(
                    Quad::rect(c.0 - r, c.1 - r, r * 2.0, r * 2.0, alpha(SPRINGY, 0.9)).radius(r),
                );
            }
        }
        // the bone being drawn
        if let Some(Drag::Draw(a)) = dragging {
            f.put(Quad::segment(screen(a), (p.x, p.y), 4.0, alpha(BONE, 0.5)));
        }
        // bend: the picked deformer's handles, its line or outline or grid; a curve placed
        if bending {
            if let Some(pl) = &placing {
                for w in pl.windows(2) {
                    f.put(Quad::segment(
                        screen(w[0]),
                        screen(w[1]),
                        3.0,
                        alpha(SPRINGY, 0.7),
                    ));
                }
                for q in pl {
                    let c = screen(*q);
                    f.put(Quad::rect(c.0 - 5.0, c.1 - 5.0, 10.0, 10.0, SPRINGY).radius(5.0));
                }
            } else if let Some(d) = rig.deformers.get(bend_pick) {
                // (for a slider: drawn on the bent drawing, where its handles are)
                let on = |q: (f32, f32)| match shaping {
                    Some(_) => bones::bend(&rig.bones, &rig.paint, &placed, q),
                    None => q,
                };
                let bend_pts: Vec<(f32, f32)> = bend_pts.iter().map(|q| on(*q)).collect();
                let lines: Vec<((f32, f32), (f32, f32))> = match d.kind.as_str() {
                    "curve" => {
                        let sp = crate::shell::engine::deform::spline(&bend_pts, 12);
                        sp.windows(2).map(|w| (w[0], w[1])).collect()
                    }
                    "envelope" => (0..bend_pts.len())
                        .map(|i| (bend_pts[i], bend_pts[(i + 1) % bend_pts.len()]))
                        .collect(),
                    "mesh" => {
                        let cols = d.cols.max(2) as usize;
                        let mut v = Vec::new();
                        for (i, q) in bend_pts.iter().enumerate() {
                            if (i + 1) % cols != 0 && i + 1 < bend_pts.len() {
                                v.push((*q, bend_pts[i + 1]));
                            }
                            if i + cols < bend_pts.len() {
                                v.push((*q, bend_pts[i + cols]));
                            }
                        }
                        v
                    }
                    _ => Vec::new(),
                };
                for (a, b) in lines {
                    f.put(Quad::segment(
                        screen(a),
                        screen(b),
                        2.0,
                        alpha(SPRINGY, 0.75),
                    ));
                }
                for (k, q) in bend_pts.iter().enumerate() {
                    if !crate::shell::engine::deform::free_point(d, k) {
                        continue;
                    }
                    let c = screen(*q);
                    f.put(
                        Quad::rect(c.0 - 6.0, c.1 - 6.0, 12.0, 12.0, t.card)
                            .radius(6.0)
                            .border(2.5, SPRINGY),
                    );
                }
                if d.kind == "squash"
                    && let Some(pv) = d.rest.first()
                {
                    let c = screen((pv[0], pv[1]));
                    f.put(Quad::rect(c.0 - 6.0, c.1 - 6.0, 12.0, 12.0, SPRINGY).radius(6.0));
                }
            }
            if res.held && p.pressed && dragging.is_none() && !card.contains(p.x, p.y) {
                if let Some(pl) = placing.as_mut() {
                    if pl.len() < 16 {
                        pl.push(doc);
                    }
                } else if let Some(k) = bend_pts
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| {
                        rig.deformers
                            .get(bend_pick)
                            .is_some_and(|d| crate::shell::engine::deform::free_point(d, *k))
                    })
                    .map(|(k, q)| {
                        let q = match shaping {
                            Some(_) => bones::bend(&rig.bones, &rig.paint, &placed, *q),
                            None => *q,
                        };
                        let c = screen(q);
                        (k, (c.0 - p.x).hypot(c.1 - p.y))
                    })
                    .filter(|(_, d)| *d < 14.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(k, _)| k)
                {
                    deform_draft = Some(bend_pts.clone());
                    drag_now = Some(Drag::Handle(k));
                }
            }
            if let (Some(Drag::Handle(k)), Some(v)) = (dragging, deform_draft.as_mut())
                && k < v.len()
            {
                v[k] = match shaping {
                    Some(_) => crate::shell::engine::limbs::unbend(
                        &rig.bones, &rig.paint, &placed, doc, v[k],
                    ),
                    None => doc,
                };
            }
        }
        if !bending && res.held && p.pressed && dragging.is_none() && !card.contains(p.x, p.y) {
            // (weights: a press on a bone picks it; elsewhere it paints)
            let on_bone = rig.bones.iter().enumerate().find(|(i, b)| {
                let (a, c) = (screen(placed[*i].head), screen(bones::tail(b, &placed[*i])));
                let (dx, dy) = (c.0 - a.0, c.1 - a.1);
                let l2 = (dx * dx + dy * dy).max(1e-6);
                let t = (((p.x - a.0) * dx + (p.y - a.1) * dy) / l2).clamp(0.0, 1.0);
                (p.x - a.0 - t * dx).hypot(p.y - a.1 - t * dy) < 10.0
            });
            let grab = if springing {
                // (springs: a press on a bone picks it)
                if let Some((i, _)) = on_bone {
                    picked = i;
                }
                None
            } else if weighting {
                match on_bone {
                    Some((i, _)) => {
                        picked = i;
                        None
                    }
                    None if n > 0 => {
                        dabs = vec![doc];
                        Some(Drag::Paint)
                    }
                    None => None,
                }
            } else if slidering && !slider_posing {
                None
            } else if posing || slider_posing {
                // the nearest posed tail, within reach on screen
                let tail = rig
                    .bones
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let q = screen(bones::tail(b, &placed[i]));
                        (i, (q.0 - p.x).hypot(q.1 - p.y))
                    })
                    .filter(|(_, d)| *d < 24.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| {
                        picked = i;
                        if posing && drag_mode == 3 && !rig.springs.contains_key(&i) {
                            Drag::Stretch(i)
                        } else {
                            Drag::Turn(i)
                        }
                    });
                // (posing: a root bone's start moves the whole rig, S23-T05)
                let root = rig.bones.iter().enumerate().any(|(i, b)| {
                    let q = screen(placed[i].head);
                    b.parent.is_none() && (q.0 - p.x).hypot(q.1 - p.y) < 14.0
                });
                if posing && root {
                    Some(Drag::Move(rig.shift_on(s.frame), doc))
                } else {
                    tail
                }
            } else {
                Some(Drag::Draw(doc))
            };
            if grab.is_some() {
                drag_now = grab;
            }
        }
        if dragging == Some(Drag::Paint)
            && p.down
            && dabs
                .last()
                .is_none_or(|l| (l.0 - doc.0).hypot(l.1 - doc.1) > radius * 0.4)
        {
            dabs.push(doc);
        }
        if let Some(Drag::Turn(i)) = dragging {
            // the bone's own turn so its tail points at the pointer
            let b = &rig.bones[i];
            let head = placed[i].head;
            let want = (doc.1 - head.1).atan2(doc.0 - head.0);
            let rest = (b.tail.1 - b.head.1).atan2(b.tail.0 - b.head.0);
            let parent = b.parent.map_or(0.0, |pi| placed[pi].turn);
            let springy = |k: usize| rig.springs.contains_key(&k);
            let limb = match drag_mode {
                1 => limbs::chain(&rig.bones, i, 2, &springy),
                2 => limbs::chain(&rig.bones, i, usize::MAX, &springy),
                _ => Vec::new(),
            };
            if limb.len() > 1 {
                turns = limbs::reach(&rig.bones, &turns, &lengths, live_shift, &limb, doc);
            } else {
                turns[i] = want - rest - parent;
            }
            // (another end that's planted stays; this one goes where it's dragged)
            turns =
                bones::hold_planted(&rig, s.frame, turns.clone(), &lengths, live_shift, Some(i));
        }
        if let Some(Drag::Stretch(i)) = dragging {
            // as long as the pointer is far along it
            let (b, pl) = (&rig.bones[i], &placed[i]);
            let own = (b.tail.0 - b.head.0).hypot(b.tail.1 - b.head.1).max(1.0);
            let way = (pl.axis.1.atan2(pl.axis.0) + pl.turn).sin_cos();
            let along = (doc.0 - pl.head.0) * way.1 + (doc.1 - pl.head.1) * way.0;
            lengths[i] = (along / own).clamp(limbs::STRETCH_MIN, limbs::STRETCH_MAX);
        }
        if !p.down && dragging.is_some() {
            match dragging {
                Some(Drag::Draw(a)) => {
                    acts.push(format!("{ADD}{} {} {} {}", a.0, a.1, doc.0, doc.1))
                }
                // (making a slider's pose: kept until it's saved, not keyed)
                Some(Drag::Turn(_)) if slidering => slider_pose = Some(turns.clone()),
                Some(Drag::Turn(i)) => {
                    // (a planted end dragged: planted there instead)
                    if bones::plant_on(&rig, i, s.frame).is_some() {
                        acts.push(format!("{PLANT_AT}{i} {:.2} {:.2}", doc.0, doc.1));
                    }
                    let v: Vec<String> = turns.iter().map(|x| format!("{x:.5}")).collect();
                    acts.push(format!("{KEY}{}", v.join(" ")));
                }
                Some(Drag::Move(from, grab)) => {
                    acts.push(format!(
                        "{ROOT}{:.2} {:.2}",
                        from.0 + doc.0 - grab.0,
                        from.1 + doc.1 - grab.1
                    ));
                }
                Some(Drag::Stretch(i)) => {
                    // (near its own length: that)
                    let k = if (lengths[i] - 1.0).abs() < 0.02 {
                        1.0
                    } else {
                        lengths[i]
                    };
                    acts.push(format!("{STRETCH}{i} {k:.4}"));
                }
                Some(Drag::Handle(_)) if shaping.is_some() => {
                    if let (Some(v), Some((si, at))) = (&deform_draft, shaping) {
                        acts.push(shape_act(s, &rig, (si, at), bend_pick, v));
                    }
                }
                Some(Drag::Handle(_)) => {
                    if let Some(v) = &deform_draft {
                        let pts: Vec<String> =
                            v.iter().map(|q| format!("{:.2} {:.2}", q.0, q.1)).collect();
                        acts.push(format!("{DEFORM_KEY}{bend_pick} {}", pts.join(" ")));
                    }
                }
                Some(Drag::Paint) => {
                    let v: Vec<String> = dabs
                        .iter()
                        .map(|d| format!("{:.1} {:.1} {radius:.1}", d.0, d.1))
                        .collect();
                    acts.push(format!("{PAINT}{picked} {}", v.join(" ")));
                    dabs.clear();
                }
                None => {}
            }
            drag_now = None;
        }
    });
    // ---- the card ----
    let mut mode = s.bones_ui.mode;
    let was_mode = mode;
    let own_turn = rig.unslid(s.frame, &turns);
    let bent = own_turn.get(picked).copied().unwrap_or(0.0);
    let shut = kit::card(f, "window/Bones", card, "Bones", |f| {
        let t = f.theme();
        f.icon_tabs("bones/mode", &MODE_TABS, &mut mode, &[]);
        let help = match mode {
            0 => {
                "Drag on the drawing to draw a bone. Start on a bone's end to join it (it turns with that bone)."
            }
            1 => {
                "Go to a frame and drag a bone's end to pose it: a key is set there. Drag the first bone's start to move the whole character. Pose at least two frames."
            }
            5 if shaping.is_some() => {
                "Drag the dots until the drawing looks right in this pose. The change comes and goes with the slider, so it's only there when it's needed."
            }
            2 => {
                "Click a bone to pick it, then paint over the parts that should follow it. Painted areas follow their bone; the rest stays automatic."
            }
            3 => {
                "Click a bone (a ponytail, a tail) and make it springy: it lags behind the bones it hangs from, swings and settles, with no keys of its own."
            }
            4 => {
                "Save poses on a slider (a smile) or a pad (a head turn). Moving it blends them on top of the keys, which stay as they are. Let go to key it on this frame."
            }
            _ => {
                "Bend the drawing where bones can't: a curve through a rubber-hose limb, an envelope round an outline, a free mesh, or squash and stretch. Keyed on frames like poses."
            }
        };
        kit::text(f, help, 12.0, kit::subtle(), 500);
        if mode == 5 {
            bend_part(f, s, &rig, &mut acts);
        } else if mode == 4 {
            sliders_part(f, s, &rig, &mut acts);
        } else {
            kit::text(
                f,
                &format!("{n} bone{}", if n == 1 { "" } else { "s" }),
                13.0,
                t.ink,
                700,
            );
            if n > 0
                && f.button("bones/undo", "Remove the last bone", Kind::Ghost)
                    .clicked
            {
                acts.push(UNDO_BONE.into());
            }
            // names: an animation goes to the bone of the same name (S23-T05)
            if mode == 0 && n > 0 {
                kit::text(
                    f,
                    "Names (an animation reused goes to the bone of the same name)",
                    12.0,
                    kit::subtle(),
                    500,
                );
                for i in 0..n {
                    let mut nm = rig.names.get(i).cloned().unwrap_or_default();
                    let before = nm.clone();
                    f.text_field(
                        &format!("bones/name/{i}"),
                        &mut nm,
                        &format!("Bone {}", i + 1),
                        W - 2.0 * PAD - 16.0,
                    );
                    if nm != before {
                        acts.push(format!("{NAME}{i} {nm}"));
                    }
                }
            }
        }
        if mode == 2 && n > 0 {
            kit::text(
                f,
                &format!("Painting for bone {} · brush {:.0} px", picked + 1, radius),
                13.0,
                t.ink,
                700,
            );
            let mut r = radius;
            if f.slider("bones/radius", &mut r, 4.0, 120.0, W - 2.0 * PAD - 16.0)
                .changed
            {
                s.bones_ui.radius = r;
            }
            if !rig.paint.is_empty()
                && f.button("bones/unpaint", "Clear painted weights", Kind::Ghost)
                    .clicked
            {
                acts.push(UNPAINT.into());
            }
        }
        if mode == 3 && n > 0 {
            let had = rig.springs.get(&picked).copied();
            let mut on = had.is_some();
            if f.toggle(
                "bones/springy",
                &format!("Bone {} is springy", picked + 1),
                &mut on,
            )
            .changed
            {
                acts.push(match on {
                    true => {
                        let d = bones::Spring::default();
                        format!("{SPRING}{picked} {} {} {}", d.stiff, d.damp, d.gravity)
                    }
                    false => format!("{SPRING}{picked} off"),
                });
            }
            if let Some(sp) = had {
                // the sliders: the values while dragging, set when let go
                let mut v = match s.bones_ui.spring_draft {
                    Some((b, d)) if b == picked => d,
                    _ => sp,
                };
                let mut held = false;
                let mut changed = false;
                for (k, label) in ["Stiffness", "Damping", "Gravity"].iter().enumerate() {
                    let x = match k {
                        0 => &mut v.stiff,
                        1 => &mut v.damp,
                        _ => &mut v.gravity,
                    };
                    kit::text(
                        f,
                        &format!("{label}  {}%", (*x * 100.0).round()),
                        13.0,
                        t.ink,
                        600,
                    );
                    let res = f.slider(
                        &format!("bones/spring/{k}"),
                        x,
                        0.0,
                        1.0,
                        W - 2.0 * PAD - 16.0,
                    );
                    held |= res.held;
                    changed |= res.changed;
                }
                if held || changed {
                    s.bones_ui.spring_draft = Some((picked, v));
                }
                if !held && s.bones_ui.spring_draft.is_some() {
                    s.bones_ui.spring_draft = None;
                    if v != sp {
                        acts.push(format!(
                            "{SPRING}{picked} {} {} {}",
                            v.stiff, v.damp, v.gravity
                        ));
                    }
                }
            }
            if !rig.springs.is_empty()
                && f.button("bones/bake", "Bake springs into keys", Kind::Ghost)
                    .clicked
            {
                acts.push(BAKE.into());
            }
        }
        if mode == 3 && !rig.springs.is_empty() {
            wind_part(f, s, &rig, &mut acts);
        }
        if mode == 1 && n > 0 {
            limb_part(f, s, &rig, (picked, bent), &mut acts);
        }
        let keys: Vec<String> = rig.keys.iter().map(|k| (k.frame + 1).to_string()).collect();
        kit::text(
            f,
            &if keys.is_empty() {
                "No keys yet".to_string()
            } else {
                format!("Keys on frames {}", keys.join(", "))
            },
            13.0,
            t.ink,
            600,
        );
        if (rig.keys.iter().any(|k| k.frame == s.frame)
            || rig.root.iter().any(|k| k.frame == s.frame)
            || rig.stretch.iter().any(|k| k.frame == s.frame))
            && f.button("bones/unkey", "Remove this frame's key", Kind::Ghost)
                .clicked
        {
            acts.push(UNKEY.into());
        }
        if mode == 1 {
            breakdown_part(f, s, &rig, &mut acts);
            reuse_part(f, s, &rig, &mut acts);
        }
        let mut step = (rig.step.clamp(1, 3) - 1) as usize;
        if f.tabs(
            "bones/step",
            &["On ones", "On twos", "On threes"],
            &mut step,
        )
        .changed
        {
            acts.push(format!("{STEP}{}", step + 1));
        }
        // pins: the other cel layers, each to a bone or none (a click: the next)
        for (i, tr) in s.sheet.tracks.iter().enumerate() {
            if tr.layer == layer || n == 0 {
                continue;
            }
            let name = s.layers.get(i).map_or(String::new(), |l| l.name.clone());
            let at = rig.pins.get(&tr.layer).copied();
            let label = match at {
                Some(b) => format!("{name}: turns with bone {} ›", b + 1),
                None => format!("{name}: not pinned ›"),
            };
            if f.button(&format!("bones/pin/{}", tr.layer), &label, Kind::Ghost)
                .clicked
            {
                let next = match at {
                    None => "0".to_string(),
                    Some(b) if b + 1 < n => (b + 1).to_string(),
                    _ => "none".into(),
                };
                acts.push(format!("{PIN}{} {next}", tr.layer));
            }
        }
        let ready = rig.drive().span().is_some_and(|(a, b)| b > a);
        let make = if ready {
            Kind::Primary
        } else {
            Kind::Secondary
        };
        match kit::footer(
            f,
            &[
                ("bones/close", "Close", Kind::Secondary),
                ("bones/make", "Make the frames", make),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            // (not posed yet: the engine says what's missing)
            Some(_) => acts.push(MAKE.into()),
            None => {}
        }
    });
    if shut {
        acts.push(CLOSE.into());
    }
    if mode != was_mode {
        s.bones_ui.shaping = None;
        s.bones_ui.deform_draft = None;
    }
    // (a tab picked, or one the card's own buttons opened)
    if mode != was_mode || s.bones_ui.mode == was_mode {
        s.bones_ui.mode = mode;
    }
    s.bones_ui.drag = drag_now;
    s.bones_ui.lengths = matches!(drag_now, Some(Drag::Stretch(_))).then_some(lengths);
    s.bones_ui.live_shift = matches!(drag_now, Some(Drag::Move(..))).then_some(live_shift);
    s.bones_ui.dabs = dabs;
    s.bones_ui.bone = picked;
    if s.bones_ui.radius <= 0.0 {
        s.bones_ui.radius = radius;
    }
    s.bones_ui.turns = turns;
    if bending {
        // (only what the canvas changed: the card's own changes stay)
        if matches!(dragging, Some(Drag::Handle(_))) || matches!(drag_now, Some(Drag::Handle(_))) {
            s.bones_ui.deform_draft = deform_draft;
        }
        if placing.is_some() && s.bones_ui.placing.is_some() {
            s.bones_ui.placing = placing;
        }
    }
    if let Some(p) = slider_pose {
        s.bones_ui.slider_pose = Some(p);
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
}

/// The action that saves deformer `di`'s points as dragged (`pts`) as slider `si`'s shape at
/// `at`: how far they are from where they'd be without it.
fn shape_act(
    s: &State,
    rig: &bones::Rig,
    (si, at): (usize, f32),
    di: usize,
    pts: &[(f32, f32)],
) -> String {
    let turns = bones::shown_turns(s);
    // (every other slider as it is; this one not there)
    let mut others = rig.sliders.clone();
    if let Some(sl) = others.get_mut(si) {
        sl.shapes.clear();
    }
    let base = limbs::deform_in(&rig.deformers, &others, s.frame as f32, &turns, &|_| None);
    let moves: Vec<String> = pts
        .iter()
        .zip(base.get(di).into_iter().flatten())
        .map(|(p, b)| format!("{:.3} {:.3}", p.0 - b.0, p.1 - b.1))
        .collect();
    format!("{SLIDER_SHAPE}{si} {at:.4} {di} {}", moves.join(" "))
}

/// The Pose tab's part about limbs: what dragging an end does, the bone picked planted or
/// let go, its length, and its joint's shape corrected.
fn limb_part(
    f: &mut Frame,
    s: &mut State,
    rig: &bones::Rig,
    (picked, bent): (usize, f32),
    acts: &mut Vec<String>,
) {
    let t = f.theme();
    let mut way = s.bones_ui.drag_mode.min(DRAG_MODES.len() - 1);
    if kit::labelled_choices(
        f,
        "bones/drag",
        "Dragging a bone's end moves",
        &DRAG_MODES,
        &mut way,
    ) {
        s.bones_ui.drag_mode = way;
    }
    kit::text(
        f,
        match way {
            1 => "Drag a hand and the arm follows: that bone and the one it hangs from.",
            2 => "Every bone up to the first follows: a tail, a spine, a tentacle.",
            3 => "Drag along a bone to make it longer and thinner, or shorter and fatter.",
            _ => "Only the bone you drag turns.",
        },
        12.0,
        kit::subtle(),
        500,
    );
    let name = rig.bone_name(picked);
    let on = bones::plant_on(rig, picked, s.frame);
    if let Some(p) = on.and_then(|i| rig.plants.get(i)) {
        kit::text(
            f,
            &format!(
                "{name}'s end is planted on frames {} to {}",
                p.from + 1,
                p.to + 1
            ),
            13.0,
            t.ink,
            600,
        );
        if f.button("bones/unplant", "Let go after this frame", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{UNPLANT}{picked}"));
        }
    } else if !rig.springs.contains_key(&picked)
        && f.button(
            "bones/plant",
            &format!("Plant {name}'s end here"),
            Kind::Ghost,
        )
        .clicked
    {
        acts.push(format!("{PLANT}{picked}"));
    }
    let long = rig.drive().lengths(s.frame as f32, rig.bones.len());
    if let Some(k) = long.get(picked).filter(|k| (**k - 1.0).abs() > 0.01) {
        kit::text(
            f,
            &format!("{name} is {:.0}% of its own length", k * 100.0),
            13.0,
            t.ink,
            600,
        );
        if f.button("bones/unstretch", "Back to its own length", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{STRETCH}{picked} 1"));
        }
    }
    if rig.bones.get(picked).is_some_and(|b| b.parent.is_some())
        && bent.abs() >= 0.15
        && f.button(
            "bones/fix",
            &format!("Correct the shape where {name} bends"),
            Kind::Ghost,
        )
        .clicked
    {
        acts.push(format!("{FIX_JOINT}{picked}"));
    }
}

/// The Springs tab's wind: on or off, the way it blows, how strong, how gusty.
fn wind_part(f: &mut Frame, s: &mut State, rig: &bones::Rig, acts: &mut Vec<String>) {
    let mut on = rig.wind.is_some();
    if f.toggle_hint(
        "bones/wind",
        "Wind",
        "Blows on every springy bone, to the cut's end.",
        &mut on,
    )
    .changed
    {
        acts.push(match on {
            true => format!("{WIND}0 0.3 0.5"),
            false => format!("{WIND}off"),
        });
    }
    let Some(w) = rig.wind else {
        return;
    };
    let mut v = s
        .bones_ui
        .wind_draft
        .unwrap_or([w.angle, w.strength, w.gust]);
    let from = match ((v[0] + 22.5).rem_euclid(360.0) / 45.0) as usize {
        0 => "to the right",
        1 => "down and right",
        2 => "down",
        3 => "down and left",
        4 => "to the left",
        5 => "up and left",
        6 => "up",
        _ => "up and right",
    };
    let mut changed =
        kit::labelled_slider(f, "bones/wind/angle", "Blows", from, &mut v[0], 0.0, 359.0);
    for (k, name, label) in [
        (1, "bones/wind/strength", "Strength"),
        (2, "bones/wind/gust", "Gusts"),
    ] {
        let value = format!("{:.0}%", v[k] * 100.0);
        changed |= kit::labelled_slider(f, name, label, &value, &mut v[k], 0.0, 1.0);
    }
    if changed {
        s.bones_ui.wind_draft = Some(v);
    }
    // (set when it's let go)
    if !f.pointer().down
        && let Some(v) = s.bones_ui.wind_draft.take()
        && v != [w.angle, w.strength, w.gust]
    {
        acts.push(format!("{WIND}{:.1} {:.3} {:.3}", v[0], v[1], v[2]));
    }
}

/// The Sliders tab's part of the card (S23-T04): the sliders, the one picked's control
/// (a slider, or a square pad), making its poses, its keys.
fn sliders_part(f: &mut Frame, s: &mut State, rig: &bones::Rig, acts: &mut Vec<String>) {
    let t = f.theme();
    let n = rig.bones.len();
    if n == 0 {
        kit::text(f, "Draw some bones first.", 13.0, t.ink, 600);
        return;
    }
    let picked = s.bones_ui.slider.min(rig.sliders.len().saturating_sub(1));
    f.row(32.0, |f| {
        // the slider picked (a click: the next one)
        if let Some(sl) = rig.sliders.get(picked) {
            let kind = if sl.pad { "pad" } else { "slider" };
            let more = if rig.sliders.len() > 1 { " ›" } else { "" };
            let label = format!("{} ({kind}){more}", sl.name);
            if f.button("bones/sliders/pick", &label, Kind::Secondary)
                .clicked
                && rig.sliders.len() > 1
            {
                s.bones_ui.slider = (picked + 1) % rig.sliders.len();
                s.bones_ui.slider_at = None;
                s.bones_ui.slider_pose = None;
                s.bones_ui.slider_edit = false;
            }
        }
    });
    f.row(32.0, |f| {
        if f.button("bones/sliders/new", "+ Slider", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{SLIDER_NEW}slider"));
        }
        if f.button("bones/sliders/new-pad", "+ Pad", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{SLIDER_NEW}pad"));
        }
    });
    let Some(sl) = rig.sliders.get(picked) else {
        kit::text(
            f,
            "No sliders yet: add a slider (one way, like a smile) or a pad (two ways, like a head turning left–right and up–down).",
            12.0,
            kit::subtle(),
            500,
        );
        return;
    };
    let mut name = sl.name.clone();
    if f.text_field(
        "bones/sliders/name",
        &mut name,
        "Name",
        W - 2.0 * PAD - 16.0,
    )
    .changed
        && name != sl.name
    {
        acts.push(format!("{SLIDER_NAME}{picked} {name}"));
    }
    // the control: the value being dragged, or the keyed one on this frame
    let driven = sl.driver.filter(|_| !sl.pad);
    let keyed = match driven {
        Some(_) => limbs::value_in(sl, s.frame as f32, &bones::shown_turns(s)),
        None => bones::slider_value(sl, s.frame as f32),
    };
    let mut at = s.bones_ui.slider_at.unwrap_or(keyed);
    let editing = s.bones_ui.slider_edit;
    let mut held = false;
    let mut moved = false;
    if sl.pad {
        let side = 150.0;
        let r = f.alloc(side, side);
        let res = f.interact(id("bones/sliders/pad"), r);
        f.describe(
            "bones/sliders/pad",
            Role::Slider,
            &format!(
                "{}: {:.0}% across, {:.0}% down",
                sl.name,
                at.0 * 100.0,
                at.1 * 100.0
            ),
        );
        let p = f.pointer();
        if res.held && p.down {
            let nx = ((p.x - r.x) / r.w * 2.0 - 1.0).clamp(-1.0, 1.0);
            let ny = ((p.y - r.y) / r.h * 2.0 - 1.0).clamp(-1.0, 1.0);
            moved = (nx, ny) != at;
            at = (nx, ny);
            held = true;
        }
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(10.0)
                .border(1.0, t.line),
        );
        let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        f.put(Quad::rect(mx - 0.5, r.y, 1.0, r.h, alpha(t.ink, 0.12)));
        f.put(Quad::rect(r.x, my - 0.5, r.w, 1.0, alpha(t.ink, 0.12)));
        // the grid's nine spots: filled where a pose is saved
        for j in 0..3 {
            for i in 0..3 {
                let c = (
                    (r.x + r.w * i as f32 / 2.0).clamp(r.x + 8.0, r.right() - 8.0),
                    (r.y + r.h * j as f32 / 2.0).clamp(r.y + 8.0, r.bottom() - 8.0),
                );
                let has = sl
                    .poses
                    .iter()
                    .any(|p| bones::pad_cell((p.at[0], p.at[1])) == (i, j));
                let fill = if has { BONE } else { [0.0; 4] };
                f.put(
                    Quad::rect(c.0 - 5.0, c.1 - 5.0, 10.0, 10.0, fill)
                        .radius(5.0)
                        .border(1.5, alpha(BONE, 0.8)),
                );
            }
        }
        let c = (
            r.x + (at.0 + 1.0) / 2.0 * r.w,
            r.y + (at.1 + 1.0) / 2.0 * r.h,
        );
        f.put(
            Quad::rect(c.0 - 8.0, c.1 - 8.0, 16.0, 16.0, t.ink)
                .radius(8.0)
                .border(2.0, t.card),
        );
    } else {
        kit::text(
            f,
            &format!("{}  {}%", sl.name, (at.0 * 100.0).round()),
            13.0,
            t.ink,
            600,
        );
        // (one a bone moves isn't moved by hand, but to pick a spot to make a pose at)
        if driven.is_none() || editing {
            let mut v = at.0;
            let res = f.slider(
                "bones/sliders/value",
                &mut v,
                0.0,
                1.0,
                W - 2.0 * PAD - 16.0,
            );
            held = res.held;
            moved = res.changed;
            at = (v, 0.0);
        }
        let poses: Vec<String> = sl
            .poses
            .iter()
            .map(|p| format!("{:.0}%", p.at[0] * 100.0))
            .collect();
        if !poses.is_empty() {
            kit::text(
                f,
                &format!("Poses at {}", poses.join(", ")),
                12.0,
                kit::subtle(),
                500,
            );
        }
        let mut shapes: Vec<u32> = sl
            .shapes
            .iter()
            .map(|h| (h.at * 100.0).round() as u32)
            .collect();
        shapes.dedup();
        if !shapes.is_empty() {
            let v: Vec<String> = shapes.iter().map(|x| format!("{x}%")).collect();
            kit::text(
                f,
                &format!("Shapes at {}", v.join(", ")),
                12.0,
                kit::subtle(),
                500,
            );
        }
        driver_part(f, s, rig, picked, acts);
    }
    let was_held = s.bones_ui.slider_at.is_some() && !editing && driven.is_none();
    if held || moved {
        s.bones_ui.slider_at = Some(at);
        if editing {
            // (a new spot: the blend there, until a bone is dragged)
            s.bones_ui.slider_pose = None;
        }
    } else if was_held {
        // let go: keyed on this frame
        acts.push(format!("{SLIDER_KEY}{picked} {:.4} {:.4}", at.0, at.1));
        s.bones_ui.slider_at = None;
    }
    let mut edit = editing;
    if f.toggle("bones/sliders/edit", "Make poses for it", &mut edit)
        .changed
    {
        s.bones_ui.slider_edit = edit;
        s.bones_ui.slider_pose = None;
        s.bones_ui.slider_at = if !edit {
            None
        } else if sl.pad || keyed.0 >= 0.5 {
            Some(keyed)
        } else {
            // (a slider starts at its far end: the pose is made there)
            Some((1.0, 0.0))
        };
    }
    if editing {
        kit::text(
            f,
            "Move it to a spot, drag the bones' ends into the pose, then save the pose there.",
            12.0,
            kit::subtle(),
            500,
        );
        let spot = s.bones_ui.slider_at.unwrap_or(at);
        let pose = s
            .bones_ui
            .slider_pose
            .clone()
            .unwrap_or_else(|| bones::shown_turns(s));
        if f.button("bones/sliders/save", "Save the pose here", Kind::Secondary)
            .clicked
        {
            let v: Vec<String> = pose.iter().map(|x| format!("{x:.5}")).collect();
            acts.push(format!(
                "{SLIDER_POSE}{picked} {:.4} {:.4} {}",
                spot.0,
                spot.1,
                v.join(" ")
            ));
        }
        let here = sl.poses.iter().any(|p| {
            if sl.pad {
                bones::pad_cell((p.at[0], p.at[1])) == bones::pad_cell(spot)
            } else {
                (p.at[0] - spot.0).abs() < 0.04
            }
        });
        if here
            && f.button("bones/sliders/unpose", "Remove the pose here", Kind::Ghost)
                .clicked
        {
            acts.push(format!(
                "{SLIDER_UNPOSE}{picked} {:.4} {:.4}",
                spot.0, spot.1
            ));
        }
        // the drawing's own shape at this spot, made in the Bend tab
        if !sl.pad {
            let has = sl.shapes.iter().any(|h| (h.at - spot.0).abs() < 0.04);
            let label = if has {
                "Change the drawing's shape here"
            } else {
                "Reshape the drawing here"
            };
            if spot.0 > 0.03 && f.button("bones/sliders/shape", label, Kind::Ghost).clicked {
                s.bones_ui.shaping = Some((picked, spot.0));
                s.bones_ui.deform_draft = None;
                s.bones_ui.mode = 5;
                if let Some(h) = sl.shapes.iter().find(|h| (h.at - spot.0).abs() < 0.04) {
                    s.bones_ui.deform = h.deformer as usize;
                }
            }
            if has
                && f.button(
                    "bones/sliders/unshape",
                    "Remove the shape here",
                    Kind::Ghost,
                )
                .clicked
            {
                acts.push(format!("{SLIDER_UNSHAPE}{picked} {:.4}", spot.0));
            }
        }
        // drawings swapped in at this spot (a mouth, an eye): one a library set
        let sets = crate::shell::engine::library::sets(s);
        if sets.is_empty() {
            kit::text(
                f,
                "To swap drawings too (a mouth for a smile), put them in a drawing library set.",
                12.0,
                kit::subtle(),
                500,
            );
        }
        let near = |a: [f32; 2]| {
            if sl.pad {
                bones::pad_cell((a[0], a[1])) == bones::pad_cell(spot)
            } else {
                (a[0] - spot.0).abs() < 0.04
            }
        };
        for (si, (set, _)) in sets.iter().enumerate() {
            let now = sl
                .swaps
                .iter()
                .find(|w| w.layer == set.layer && near(w.at))
                .and_then(|w| w.drawing.strip_prefix('D')?.parse::<u32>().ok());
            let at = now.and_then(|d| set.items.iter().position(|(_, x)| *x == d));
            let label = match at {
                Some(k) => format!("{}: {} ›", set.name, set.items[k].0),
                None => format!("{}: no swap ›", set.name),
            };
            if f.button(&format!("bones/sliders/swap/{si}"), &label, Kind::Ghost)
                .clicked
            {
                let next = match at {
                    None if !set.items.is_empty() => Some(0),
                    Some(k) if k + 1 < set.items.len() => Some(k + 1),
                    _ => None,
                };
                acts.push(format!(
                    "{SLIDER_SWAP}{picked} {:.4} {:.4} {} {}",
                    spot.0,
                    spot.1,
                    set.layer,
                    next.map_or("none".to_string(), |k| set.items[k].1.to_string())
                ));
            }
        }
    }
    let keys: Vec<String> = sl.keys.iter().map(|k| (k.frame + 1).to_string()).collect();
    kit::text(
        f,
        &if driven.is_some() {
            "It follows that bone, so it needs no keys".to_string()
        } else if keys.is_empty() {
            "Not keyed: move it and let go to key it on this frame".to_string()
        } else {
            format!("Keyed on frames {}", keys.join(", "))
        },
        12.0,
        kit::subtle(),
        500,
    );
    if sl.keys.iter().any(|k| k.frame == s.frame)
        && f.button(
            "bones/sliders/unkey",
            "Remove this frame's slider key",
            Kind::Ghost,
        )
        .clicked
    {
        acts.push(format!("{SLIDER_UNKEY}{picked}"));
    }
    if f.button(
        "bones/sliders/remove",
        &format!("Remove {}", sl.name),
        Kind::Ghost,
    )
    .clicked
    {
        acts.push(format!("{SLIDER_REMOVE}{picked}"));
    }
}

/// What moves a slider: by hand and keys, or a bone's bend (a click: the next bone), from
/// straight to as it's bent on the frame shown.
fn driver_part(f: &mut Frame, s: &State, rig: &bones::Rig, picked: usize, acts: &mut Vec<String>) {
    let n = rig.bones.len();
    let Some(sl) = rig.sliders.get(picked) else {
        return;
    };
    let turns = bones::shown_turns(s);
    let turn = |b: usize| turns.get(b).copied().unwrap_or(0.0);
    // (bent less than this: a quarter turn, until it's set)
    let full = |b: usize| {
        if turn(b).abs() > 0.15 {
            turn(b)
        } else {
            std::f32::consts::FRAC_PI_2
        }
    };
    let label = match sl.driver {
        Some(d) => format!("Moved by: {} bending ›", rig.bone_name(d.bone as usize)),
        None => "Moved by: you ›".to_string(),
    };
    if f.button("bones/sliders/driver", &label, Kind::Ghost)
        .clicked
    {
        let next = match sl.driver {
            None => Some(0),
            Some(d) if (d.bone as usize) + 1 < n => Some(d.bone as usize + 1),
            _ => None,
        };
        acts.push(match next {
            Some(b) => format!("{SLIDER_DRIVE}{picked} {b} 0 {:.4}", full(b)),
            None => format!("{SLIDER_DRIVE}{picked} none"),
        });
    }
    if let Some(d) = sl.driver {
        let b = d.bone as usize;
        kit::text(
            f,
            &format!(
                "0% at {:.0}°, 100% at {:.0}°",
                d.from.to_degrees(),
                d.to.to_degrees()
            ),
            12.0,
            kit::subtle(),
            500,
        );
        if (turn(b) - d.to).abs() > 0.02
            && (turn(b) - d.from).abs() > 0.15
            && f.button(
                "bones/sliders/full",
                &format!("Make this bend ({:.0}°) the 100%", turn(b).to_degrees()),
                Kind::Ghost,
            )
            .clicked
        {
            acts.push(format!(
                "{SLIDER_DRIVE}{picked} {b} {:.4} {:.4}",
                d.from,
                turn(b)
            ));
        }
    }
}

/// The Pose tab's Reuse part (S23-T05): the keys saved as an animation in the drawing
/// library; a saved animation put on this rig from the frame shown, its bones matched
/// by name (or picked), so many times over, the feet kept on the floor.
fn reuse_part(f: &mut Frame, s: &mut State, rig: &bones::Rig, acts: &mut Vec<String>) {
    let t = f.theme();
    let n = rig.bones.len();
    if n == 0 {
        return;
    }
    kit::text(f, "Reuse on another character", 13.0, t.ink, 700);
    let ready = rig.drive().span().is_some_and(|(a, b)| b > a);
    if ready
        && f.button(
            "bones/cycle/save",
            "Save the keys as an animation",
            Kind::Ghost,
        )
        .clicked
    {
        acts.push(CYCLE_SAVE.trim_end().to_string());
    }
    if s.cycles.is_empty() {
        kit::text(
            f,
            "Saved animations go in the drawing library, to put on any rig with the same bones (name them in Draw).",
            12.0,
            kit::subtle(),
            500,
        );
        return;
    }
    let ci = s.bones_ui.cycle.min(s.cycles.len() - 1);
    let c = s.cycles[ci].clone();
    let more = if s.cycles.len() > 1 { " ›" } else { "" };
    if f.button(
        "bones/cycle/pick",
        &format!("{} · {} frames{more}", c.name, c.frames.len()),
        Kind::Secondary,
    )
    .clicked
        && s.cycles.len() > 1
    {
        s.bones_ui.cycle = (ci + 1) % s.cycles.len();
        s.bones_ui.cycle_map = None;
    }
    let mut name = c.name.clone();
    if f.text_field("bones/cycle/name", &mut name, "Name", W - 2.0 * PAD - 16.0)
        .changed
        && name != c.name
    {
        acts.push(format!("{CYCLE_NAME}{ci} {name}"));
    }
    // which bone follows which: by name, or as picked (a click: the next)
    let mut map = match &s.bones_ui.cycle_map {
        Some(m) if m.len() == n => m.clone(),
        _ => bones::auto_map(&c, rig),
    };
    let src_name = |j: usize| match c.bones.get(j).map(|b| b.name.trim()) {
        Some(nm) if !nm.is_empty() => nm.to_string(),
        _ => format!("bone {}", j + 1),
    };
    let mut changed = false;
    for (i, m) in map.iter_mut().enumerate() {
        let from = m.map_or("nothing".to_string(), src_name);
        let label = format!("{} ← {from} ›", rig.bone_name(i));
        if f.button(&format!("bones/cycle/map/{i}"), &label, Kind::Ghost)
            .clicked
        {
            *m = match *m {
                None if !c.bones.is_empty() => Some(0),
                Some(j) if j + 1 < c.bones.len() => Some(j + 1),
                _ => None,
            };
            changed = true;
        }
    }
    if changed {
        s.bones_ui.cycle_map = Some(map.clone());
    }
    let mut times = (s.bones_ui.cycle_times.clamp(1, 4) - 1) as usize;
    if f.tabs("bones/cycle/times", &["Once", "×2", "×3", "×4"], &mut times)
        .changed
    {
        s.bones_ui.cycle_times = times as u32 + 1;
    }
    let mut feet = !s.bones_ui.cycle_feet_off;
    if f.toggle("bones/cycle/feet", "Keep the feet on the floor", &mut feet)
        .changed
    {
        s.bones_ui.cycle_feet_off = !feet;
    }
    let label = format!("Put it on from frame {}", s.frame + 1);
    if f.button("bones/cycle/use", &label, Kind::Secondary).clicked {
        let m: Vec<String> = map
            .iter()
            .map(|m| m.map_or("-1".to_string(), |j| j.to_string()))
            .collect();
        acts.push(format!(
            "{CYCLE_USE}{ci} {} {} map {}",
            times + 1,
            u8::from(feet),
            m.join(" ")
        ));
    }
    if f.button(
        "bones/cycle/delete",
        &format!("Delete {}", c.name),
        Kind::Ghost,
    )
    .clicked
    {
        acts.push(format!("{CYCLE_DELETE}{ci}"));
    }
}

/// The Pose tab's Breakdown part (S23-T06): between two keys, a breakdown proposed from
/// them, favouring one or the other and dipping or rising on an arc; keyed with a click.
fn breakdown_part(f: &mut Frame, s: &mut State, rig: &bones::Rig, acts: &mut Vec<String>) {
    let t = f.theme();
    let Some((ia, ib)) = bones::keys_around(&rig.keys, s.frame) else {
        return;
    };
    let (a, b) = (rig.keys[ia].frame, rig.keys[ib].frame);
    kit::text(
        f,
        &format!("Breakdown between frames {} and {}", a + 1, b + 1),
        13.0,
        t.ink,
        700,
    );
    if s.bones_ui.bd_frame != s.frame {
        // (a new frame: shown again only once touched)
        s.bones_ui.bd_frame = s.frame;
        s.bones_ui.bd_show = false;
    }
    let mut favour = s.bones_ui.bd_favour.unwrap_or(0.5);
    let mut arc = s.bones_ui.bd_arc;
    let lean = if (favour - 0.5).abs() < 0.03 {
        "halfway".to_string()
    } else if favour < 0.5 {
        format!(
            "{}% towards frame {}",
            ((0.5 - favour) * 200.0).round(),
            a + 1
        )
    } else {
        format!(
            "{}% towards frame {}",
            ((favour - 0.5) * 200.0).round(),
            b + 1
        )
    };
    kit::text(f, &format!("Favour: {lean}"), 12.0, kit::subtle(), 600);
    let mut touched = f
        .slider(
            "bones/breakdown/favour",
            &mut favour,
            0.0,
            1.0,
            W - 2.0 * PAD - 16.0,
        )
        .changed;
    let bend = if arc.abs() < 0.03 {
        "straight".to_string()
    } else if arc > 0.0 {
        format!("dips {}%", (arc * 100.0).round())
    } else {
        format!("rises {}%", (-arc * 100.0).round())
    };
    kit::text(f, &format!("Arc: {bend}"), 12.0, kit::subtle(), 600);
    touched |= f
        .slider(
            "bones/breakdown/arc",
            &mut arc,
            -1.0,
            1.0,
            W - 2.0 * PAD - 16.0,
        )
        .changed;
    f.row(32.0, |f| {
        for (name, label, v) in [
            ("bones/breakdown/dip", "Dip", 0.5),
            ("bones/breakdown/straight", "Straight", 0.0),
            ("bones/breakdown/rise", "Rise", -0.5),
        ] {
            if f.button(name, label, Kind::Ghost).clicked {
                arc = v;
                touched = true;
            }
        }
    });
    if touched {
        s.bones_ui.bd_favour = Some(favour);
        s.bones_ui.bd_arc = arc;
        s.bones_ui.bd_show = true;
    }
    if f.button(
        "bones/breakdown/key",
        "Key the breakdown here",
        Kind::Secondary,
    )
    .clicked
    {
        acts.push(format!("{BREAKDOWN}{favour:.4} {arc:.4}"));
    }
}

/// The Bend tab's part of the card (S23-T07): the deformers, adding one, the picked one's
/// squash or a curve's reach, its keys.
fn bend_part(f: &mut Frame, s: &mut State, rig: &bones::Rig, acts: &mut Vec<String>) {
    use crate::shell::engine::deform;
    let t = f.theme();
    if let Some(pts) = s.bones_ui.placing.clone() {
        kit::text(
            f,
            &format!(
                "Click along the limb, from one end to the other: {} point{} so far.",
                pts.len(),
                if pts.len() == 1 { "" } else { "s" }
            ),
            13.0,
            t.ink,
            600,
        );
        f.row(32.0, |f| {
            if pts.len() >= 2
                && f.button("bones/bend/finish", "Finish the curve", Kind::Secondary)
                    .clicked
            {
                let v: Vec<String> = pts
                    .iter()
                    .map(|p| format!("{:.1} {:.1}", p.0, p.1))
                    .collect();
                acts.push(format!("{DEFORM_NEW}curve {}", v.join(" ")));
            }
            if f.button("bones/bend/cancel", "Cancel", Kind::Ghost).clicked {
                s.bones_ui.placing = None;
            }
        });
        return;
    }
    let picked = s.bones_ui.deform.min(rig.deformers.len().saturating_sub(1));
    // reshaping for a slider: which one, and done
    let shaping = s.bones_ui.shaping;
    if let Some((si, at)) = shaping
        && let Some(sl) = rig.sliders.get(si)
    {
        kit::text(
            f,
            &format!("Reshaping for {} at {:.0}%", sl.name, at * 100.0),
            14.0,
            t.ink,
            700,
        );
        let has = sl.shapes.iter().any(|h| (h.at - at).abs() < 0.04);
        f.row(32.0, |f| {
            if f.button("bones/bend/shaped", "Done", Kind::Secondary)
                .clicked
            {
                s.bones_ui.shaping = None;
                s.bones_ui.deform_draft = None;
                s.bones_ui.mode = 1;
            }
            if has
                && f.button("bones/bend/unshape", "Start this shape over", Kind::Ghost)
                    .clicked
            {
                acts.push(format!("{SLIDER_UNSHAPE}{si} {at:.4}"));
            }
        });
    }
    if let Some(d) = rig.deformers.get(picked) {
        let more = if rig.deformers.len() > 1 { " ›" } else { "" };
        if f.button(
            "bones/bend/pick",
            &format!("{}{more}", deform::name_of(d, picked)),
            Kind::Secondary,
        )
        .clicked
            && rig.deformers.len() > 1
        {
            s.bones_ui.deform = (picked + 1) % rig.deformers.len();
            s.bones_ui.deform_draft = None;
        }
    }
    f.row(32.0, |f| {
        if f.button("bones/bend/new-curve", "+ Curve", Kind::Ghost)
            .clicked
        {
            s.bones_ui.placing = Some(Vec::new());
        }
        if f.button("bones/bend/new-envelope", "+ Envelope", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{DEFORM_NEW}envelope"));
        }
    });
    f.row(32.0, |f| {
        if f.button("bones/bend/new-mesh", "+ Mesh", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{DEFORM_NEW}mesh"));
        }
        if f.button("bones/bend/new-squash", "+ Squash & stretch", Kind::Ghost)
            .clicked
        {
            acts.push(format!("{DEFORM_NEW}squash"));
        }
    });
    let Some(d) = rig.deformers.get(picked) else {
        kit::text(
            f,
            "No deformers yet. A curve bends a limb like a hose, an envelope reshapes an outline, a mesh warps freely, squash and stretch keeps the area.",
            12.0,
            kit::subtle(),
            500,
        );
        return;
    };
    if d.kind == "squash" {
        let now = match shaping {
            Some(_) => bones::shown_deform(s, rig, &bones::shown_turns(s))
                .get(picked)
                .and_then(|v| v.first().copied())
                .unwrap_or((0.0, 90.0)),
            None => deform::points_at(d, s.frame as f32)[0],
        };
        let mut v = match &s.bones_ui.deform_draft {
            Some(x) if x.len() == 1 => x[0],
            _ => now,
        };
        let way = if v.0.abs() < 0.02 {
            "as drawn".to_string()
        } else if v.0 > 0.0 {
            format!("stretched {}%", (v.0 * 100.0).round())
        } else {
            format!("squashed {}%", (-v.0 * 100.0).round())
        };
        kit::text(
            f,
            &format!("Squash ◂ ▸ stretch: {way}"),
            12.0,
            kit::subtle(),
            600,
        );
        let a = f.slider(
            "bones/bend/amount",
            &mut v.0,
            -0.6,
            1.0,
            W - 2.0 * PAD - 16.0,
        );
        kit::text(f, &format!("Along {:.0}°", v.1), 12.0, kit::subtle(), 600);
        let b = f.slider(
            "bones/bend/angle",
            &mut v.1,
            0.0,
            180.0,
            W - 2.0 * PAD - 16.0,
        );
        let held = a.held || b.held;
        if held || a.changed || b.changed {
            s.bones_ui.deform_draft = Some(vec![v]);
        } else if s.bones_ui.deform_draft.is_some() {
            acts.push(match shaping {
                Some(at) => shape_act(s, rig, at, picked, &[v]),
                None => format!("{DEFORM_KEY}{picked} {:.4} {:.2}", v.0, v.1),
            });
            s.bones_ui.deform_draft = None;
        }
        kit::text(
            f,
            "It squashes towards the dot (the bottom of the paint): the area stays the same.",
            12.0,
            kit::subtle(),
            500,
        );
    } else {
        if d.kind == "curve" {
            let mut reach = s.bones_ui.reach_draft.unwrap_or(d.reach).max(1.0);
            kit::text(
                f,
                &format!("Reach: {reach:.0} px each side"),
                12.0,
                kit::subtle(),
                600,
            );
            let r = f.slider(
                "bones/bend/reach",
                &mut reach,
                4.0,
                160.0,
                W - 2.0 * PAD - 16.0,
            );
            if r.held || r.changed {
                s.bones_ui.reach_draft = Some(reach);
            } else if let Some(v) = s.bones_ui.reach_draft.take()
                && (v - d.reach).abs() > 0.5
            {
                acts.push(format!("{DEFORM_REACH}{picked} {v:.1}"));
            }
        }
        if shaping.is_none() {
            kit::text(
                f,
                "Drag its handles on the canvas: a key is set on this frame. It bends the drawing at rest; the bones pose it after.",
                12.0,
                kit::subtle(),
                500,
            );
        }
    }
    if shaping.is_some() {
        return;
    }
    let keys: Vec<String> = d.keys.iter().map(|k| (k.frame + 1).to_string()).collect();
    kit::text(
        f,
        &if keys.is_empty() {
            "Not keyed yet".to_string()
        } else {
            format!("Keyed on frames {}", keys.join(", "))
        },
        12.0,
        kit::subtle(),
        500,
    );
    if d.keys.iter().any(|k| k.frame == s.frame)
        && f.button("bones/bend/unkey", "Remove this frame's key", Kind::Ghost)
            .clicked
    {
        acts.push(format!("{DEFORM_UNKEY}{picked}"));
    }
    if f.button(
        "bones/bend/remove",
        &format!("Remove {}", deform::name_of(d, picked)),
        Kind::Ghost,
    )
    .clicked
    {
        acts.push(format!("{DEFORM_REMOVE}{picked}"));
    }
}
