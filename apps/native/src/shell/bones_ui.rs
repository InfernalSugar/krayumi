//! Bones on screen (S15-T09): while the card is open the canvas is the bones' (not the
//! brush's): drag to draw a bone (from another's tail: its child), or, posing, drag a
//! bone's tail to turn it (a key on the frame shown when let go). The card: Draw bones /
//! Pose, the keys, on ones / twos / threes, pins (another layer turning with a bone),
//! Make the frames, Close.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::bones::{
    self, ADD, BoneDrag as Drag, CLOSE, KEY, MAKE, PAINT, PIN, STEP, UNDO_BONE, UNKEY, UNPAINT,
};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 340.0;
const BONE: [f32; 4] = [0.95, 0.55, 0.12, 1.0];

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
    let mut turns: Vec<f32> = match dragging {
        Some(Drag::Turn(_)) if s.bones_ui.turns.len() == n => s.bones_ui.turns.clone(),
        _ => bones::turns_at(&rig.keys, s.frame, n),
    };
    let mut drag_now = dragging;
    let placed = if posing {
        bones::pose(&rig.bones, &turns)
    } else {
        bones::pose(&rig.bones, &vec![0.0; n])
    };
    let mut acts: Vec<String> = Vec::new();
    // ---- the canvas: the bones', not the brush's ----
    let card = Rect::new(
        canvas.right() - W - 16.0,
        canvas.y + 16.0,
        W,
        (canvas.h - 32.0).min(560.0),
    );
    f.overlay(|f| {
        f.block(canvas);
        let t = f.theme();
        let res = f.interact(id("bones/canvas"), canvas);
        f.describe(
            "bones/canvas",
            Role::Generic,
            if posing {
                "Drag a bone's end to pose it"
            } else {
                "Drag to draw a bone"
            },
        );
        let p = f.pointer();
        let doc = s.view.to_doc(canvas, p.x, p.y);
        let screen = |q: (f32, f32)| s.view.to_screen(canvas, q.0, q.1);
        // posing: the drawing bent as the bones are, a ghost over it
        if posing && let Some((gw, gh, px, key)) = &s.bones_ui.ghost {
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
            let width = if weighting && i == picked { 10.0 } else { 6.0 };
            f.put(Quad::segment(h, tl, width, alpha(BONE, 0.85)));
            f.put(
                Quad::rect(h.0 - 6.0, h.1 - 6.0, 12.0, 12.0, t.card)
                    .radius(6.0)
                    .border(2.5, BONE),
            );
            f.put(Quad::rect(tl.0 - 4.0, tl.1 - 4.0, 8.0, 8.0, BONE).radius(4.0));
        }
        // the bone being drawn
        if let Some(Drag::Draw(a)) = dragging {
            f.put(Quad::segment(screen(a), (p.x, p.y), 4.0, alpha(BONE, 0.5)));
        }
        if res.held && p.pressed && dragging.is_none() && !card.contains(p.x, p.y) {
            // (weights: a press on a bone picks it; elsewhere it paints)
            let on_bone = rig.bones.iter().enumerate().find(|(i, b)| {
                let (a, c) = (screen(placed[*i].head), screen(bones::tail(b, &placed[*i])));
                let (dx, dy) = (c.0 - a.0, c.1 - a.1);
                let l2 = (dx * dx + dy * dy).max(1e-6);
                let t = (((p.x - a.0) * dx + (p.y - a.1) * dy) / l2).clamp(0.0, 1.0);
                (p.x - a.0 - t * dx).hypot(p.y - a.1 - t * dy) < 10.0
            });
            let grab = if weighting {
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
            } else if posing {
                // the nearest posed tail, within reach on screen
                rig.bones
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let q = screen(bones::tail(b, &placed[i]));
                        (i, (q.0 - p.x).hypot(q.1 - p.y))
                    })
                    .filter(|(_, d)| *d < 24.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| Drag::Turn(i))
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
            turns[i] = want - rest - parent;
        }
        if !p.down && dragging.is_some() {
            match dragging {
                Some(Drag::Draw(a)) => {
                    acts.push(format!("{ADD}{} {} {} {}", a.0, a.1, doc.0, doc.1))
                }
                Some(Drag::Turn(_)) => {
                    let v: Vec<String> = turns.iter().map(|x| format!("{x:.5}")).collect();
                    acts.push(format!("{KEY}{}", v.join(" ")));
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
    f.overlay(|f| {
        let t = f.theme();
        f.block(card);
        f.name_rect("window/Bones", card);
        f.put(Quad::rect(card.x, card.y, card.w, card.h, t.card).radius(20.0).border(1.0, t.line).shadow(16.0));
        f.column_in(card.inset(16.0), 8.0, |f| {
            f.heading("Bones");
            f.tabs("bones/mode", &["Draw bones", "Pose", "Weights"], &mut mode);
            let help = match mode {
                0 => "Drag on the drawing to draw a bone. Start on a bone's end to join it (it turns with that bone).",
                1 => "Go to a frame and drag a bone's end to pose it: a key is set there. Pose at least two frames. The orange ghost shows the drawing bent.",
                _ => "Click a bone to pick it, then paint over the parts that should follow it. Painted areas follow their bone; the rest stays automatic.",
            };
            kit::text(f, help, 12.0, kit::subtle(), 500);
            kit::text(f, &format!("{n} bone{}", if n == 1 { "" } else { "s" }), 13.0, t.ink, 700);
            if n > 0 && f.button("bones/undo", "Remove the last bone", Kind::Ghost).clicked {
                acts.push(UNDO_BONE.into());
            }
            if mode == 2 && n > 0 {
                kit::text(f, &format!("Painting for bone {} · brush {:.0} px", picked + 1, radius), 13.0, t.ink, 700);
                let mut r = radius;
                if f.slider("bones/radius", &mut r, 4.0, 120.0, W - 32.0).changed {
                    s.bones_ui.radius = r;
                }
                if !rig.paint.is_empty() && f.button("bones/unpaint", "Clear painted weights", Kind::Ghost).clicked {
                    acts.push(UNPAINT.into());
                }
            }
            let keys: Vec<String> = rig.keys.iter().map(|k| (k.frame + 1).to_string()).collect();
            kit::text(
                f,
                &if keys.is_empty() { "No keys yet".to_string() } else { format!("Keys on frames {}", keys.join(", ")) },
                13.0,
                t.ink,
                600,
            );
            if rig.keys.iter().any(|k| k.frame == s.frame)
                && f.button("bones/unkey", "Remove this frame's key", Kind::Ghost).clicked
            {
                acts.push(UNKEY.into());
            }
            let mut step = (rig.step.clamp(1, 3) - 1) as usize;
            if f.tabs("bones/step", &["On ones", "On twos", "On threes"], &mut step).changed {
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
                if f.button(&format!("bones/pin/{}", tr.layer), &label, Kind::Ghost).clicked {
                    let next = match at {
                        None => "0".to_string(),
                        Some(b) if b + 1 < n => (b + 1).to_string(),
                        _ => "none".into(),
                    };
                    acts.push(format!("{PIN}{} {next}", tr.layer));
                }
            }
            f.row(36.0, |f| {
                let ready = rig.keys.len() >= 2;
                if f.button("bones/make", "Make the frames", if ready { Kind::Primary } else { Kind::Secondary }).clicked && ready {
                    acts.push(MAKE.into());
                }
                if f.button("bones/close", "Close", Kind::Secondary).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
    });
    s.bones_ui.mode = mode;
    s.bones_ui.drag = drag_now;
    s.bones_ui.dabs = dabs;
    s.bones_ui.bone = picked;
    if s.bones_ui.radius <= 0.0 {
        s.bones_ui.radius = radius;
    }
    s.bones_ui.turns = turns;
    s.actions.extend(acts.into_iter().map(Action::Other));
}
