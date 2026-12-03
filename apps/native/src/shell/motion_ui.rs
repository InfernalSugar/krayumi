//! The layer's motion keys card (Layers menu → Motion keys…), as the current app's: the
//! layer's opacity, position, size and turn on this frame; moving a slider sets a key here
//! (as auto-key does); the ease to the next key; the keys, to go to; remove a key.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::motion::{EASES, motion_at, set_key};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 340.0;
const PAD: f32 = 16.0;
const H: f32 = 560.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(layer) = s.motion_ui else {
        return;
    };
    let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == layer) else {
        s.motion_ui = None;
        return;
    };
    let name = s.layers.get(i).map_or(String::new(), |l| l.name.clone());
    let frame = s.frame;
    let keys = s.motion.get(&layer).cloned().unwrap_or_default();
    let now = motion_at(&keys, frame);
    let here = keys.iter().find(|k| k.frame == frame).cloned();
    let win = f.window();
    let y = (card.bottom() - H - 16.0).max(win.y + 8.0);
    let rect = Rect::new(card.x + 16.0, y, W, H);
    let mut set: Option<ppstudio::MotionKey> = None;
    let mut remove = false;
    let mut close = false;
    let mut go: Option<u32> = None;
    let mut ease = s.motion_ease.clone();
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.put(
            Quad::rect(
                rect.x + 2.0,
                rect.y + 8.0,
                rect.w,
                rect.h,
                alpha(t.ink, 0.14),
            )
            .radius(22.0)
            .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(rect.inset(PAD), 8.0, |f| {
            f.heading(&format!("Motion: {name}"));
            let note = if here.is_some() {
                format!("A key on frame {}", frame + 1)
            } else {
                format!("Frame {}: moving a slider sets a key here", frame + 1)
            };
            let l = f.lay_out(
                &note,
                &Style::body(13.0, kit::subtle()),
                Some(W - 2.0 * PAD),
            );
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            let iw = W - 2.0 * PAD;
            let mut v = [now.opacity, now.dx, now.dy, now.scale, now.angle];
            let rows: [(&str, f32, f32, f32, &str); 5] = [
                ("Opacity", 0.0, 1.0, 100.0, "%"),
                ("Across", -2000.0, 2000.0, 1.0, " px"),
                ("Down", -2000.0, 2000.0, 1.0, " px"),
                ("Size", 0.1, 4.0, 100.0, "%"),
                ("Turn", -180.0, 180.0, 1.0, "°"),
            ];
            let mut moved = false;
            for (k, (label, lo, hi, scale, unit)) in rows.iter().enumerate() {
                let l = f.lay_out(
                    &format!("{label}  {}{unit}", (v[k] * scale).round()),
                    &Style::body(13.0, t.ink).weight(600),
                    None,
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                let mut x = v[k].clamp(*lo, *hi);
                if f.slider(&format!("motion/{k}"), &mut x, *lo, *hi, iw)
                    .changed
                {
                    v[k] = x;
                    moved = true;
                }
            }
            // the ease to the next key, in two rows of tabs
            let names: Vec<&str> = EASES.iter().map(|(_, n)| *n).collect();
            let e = EASES.iter().position(|(id, _)| *id == ease).unwrap_or(0);
            let mut first = if e < 3 { e } else { usize::MAX };
            let mut second = if e >= 3 { e - 3 } else { usize::MAX };
            if f.tabs("motion/ease", &names[..3], &mut first).changed {
                ease = EASES[first.min(2)].0.to_string();
                moved = true;
            }
            if f.tabs("motion/ease-2", &names[3..], &mut second).changed {
                ease = EASES[(second + 3).min(4)].0.to_string();
                moved = true;
            }
            if moved {
                set = Some(ppstudio::MotionKey {
                    frame,
                    opacity: v[0],
                    x: v[1],
                    y: v[2],
                    scale: v[3],
                    angle: v[4],
                    ease: ease.clone(),
                });
            }
            f.row(36.0, |f| {
                if here.is_some()
                    && f.button("motion/remove", "Remove this key", Kind::Secondary)
                        .clicked
                {
                    remove = true;
                }
                if f.button("motion/close", "Done", Kind::Primary).clicked {
                    close = true;
                }
            });
            // the keys, to go to
            let l = f.lay_out("Keys", &Style::body(13.0, t.ink).weight(700), None);
            let r = f.alloc(0.0, l.height);
            f.put_text(&l, r.x, r.y);
            for chunk in keys.chunks(5) {
                f.row(32.0, |f| {
                    for k in chunk {
                        if f.button(
                            &format!("motion/go-{}", k.frame),
                            &format!("{}", k.frame + 1),
                            if k.frame == frame {
                                Kind::Primary
                            } else {
                                Kind::Secondary
                            },
                        )
                        .clicked
                        {
                            go = Some(k.frame);
                        }
                    }
                });
            }
        });
    });
    s.motion_ease = ease;
    let list = s.motion.entry(layer).or_default();
    if let Some(k) = set {
        set_key(list, k);
    }
    if remove {
        list.retain(|k| k.frame != frame);
    }
    if list.is_empty() {
        s.motion.remove(&layer);
    }
    if let Some(fr) = go {
        s.actions.push(Action::GoToFrame(fr));
    }
    if close {
        s.motion_ui = None;
    }
}
