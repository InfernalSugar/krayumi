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
    self, ADD, BoneDrag as Drag, CLOSE, KEY, MAKE, PIN, STEP, UNDO_BONE, UNKEY,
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
        // the bones
        for (i, b) in rig.bones.iter().enumerate() {
            let (h, tl) = (screen(placed[i].head), screen(bones::tail(b, &placed[i])));
            f.put(Quad::segment(h, tl, 6.0, alpha(BONE, 0.85)));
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
            let grab = if posing {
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
            f.tabs("bones/mode", &["Draw bones", "Pose"], &mut mode);
            let help = if mode == 0 {
                "Drag on the drawing to draw a bone. Start on a bone's end to join it (it turns with that bone)."
            } else {
                "Go to a frame and drag a bone's end to pose it: a key is set there. Pose at least two frames."
            };
            kit::text(f, help, 12.0, kit::subtle(), 500);
            kit::text(f, &format!("{n} bone{}", if n == 1 { "" } else { "s" }), 13.0, t.ink, 700);
            if n > 0 && f.button("bones/undo", "Remove the last bone", Kind::Ghost).clicked {
                acts.push(UNDO_BONE.into());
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
    s.bones_ui.turns = turns;
    s.actions.extend(acts.into_iter().map(Action::Other));
}
