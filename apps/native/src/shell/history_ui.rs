//! The History panel (the current app's `HistoryPanel`): every step, oldest first, those
//! undone greyed; a click on one goes back (or forward) to just after it, "Start" before the
//! first. The steps are the engine's history ([`crate::shell::engine::Engine::tick`] keeps
//! them in `s.tooling.history`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::state::{Action, State};

const ROW: f32 = 34.0;

pub fn panel(f: &mut Frame, body: Rect, s: &mut State) {
    let t = f.theme();
    let steps = s.tooling.history.clone();
    let done = s.tooling.history_done.min(steps.len());
    let head = f.lay_out(
        &format!("History · {done} of {} done", steps.len()),
        &Style::display(17.0, t.ink),
        None,
    );
    f.put_text(&head, body.x, body.y);
    let list = Rect::new(
        body.x,
        body.y + head.height + 10.0,
        body.w,
        (body.h - head.height - 10.0).max(0.0),
    );
    let content = (steps.len() + 1) as f32 * ROW;
    // (a click: undo or redo as many times as it takes)
    let mut go: Option<isize> = None;
    f.column_in(list, 0.0, |f| {
        f.scroll_area("panel/history", list.h, content, |f| {
            for i in 0..=steps.len() {
                let r = f.alloc(0.0, ROW);
                let res = f.interact(id(&format!("panel/history/{i}")), r);
                // row 0: before the first step; row i: after step i
                let current = i == done;
                let undone = i > done;
                if current {
                    f.put(
                        Quad::rect(r.x, r.y + 2.0, r.w, r.h - 4.0, alpha(t.coral, 0.14))
                            .radius(8.0),
                    );
                } else if res.hovered {
                    f.put(
                        Quad::rect(r.x, r.y + 2.0, r.w, r.h - 4.0, alpha(t.ink, 0.06)).radius(8.0),
                    );
                }
                let text = if i == 0 {
                    "Start"
                } else {
                    steps[i - 1].as_str()
                };
                let colour = if undone { alpha(t.ink, 0.38) } else { t.ink };
                let l = f.lay_out(
                    text,
                    &Style::body(14.0, colour).weight(if current { 700 } else { 500 }),
                    None,
                );
                f.put_text(&l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                if res.clicked && !current {
                    go = Some(i as isize - done as isize);
                }
            }
        });
    });
    if let Some(n) = go {
        let a = if n < 0 { Action::Undo } else { Action::Redo };
        for _ in 0..n.unsigned_abs() {
            s.actions.push(a.clone());
        }
    }
}
