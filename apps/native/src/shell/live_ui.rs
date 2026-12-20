//! The wet paint bar (S19-T08): while live watercolour is wet, a bar at the top of the
//! canvas tilts the canvas (the paint runs downhill), dries it at once, or turns the pen
//! into a hair dryer or a blot.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::live_paint::{BLOT, DRY_NOW, DRYER, TILT};
use crate::shell::kit;
use crate::state::{Action, State};

/// The tilts offered: name and downhill (right, down).
const TILTS: [(&str, [f32; 2]); 5] = [
    ("◀", [-1.0, 0.0]),
    ("▲", [0.0, -1.0]),
    ("Flat", [0.0, 0.0]),
    ("▼", [0.0, 1.0]),
    ("▶", [1.0, 0.0]),
];

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if !s.live.wet {
        return;
    }
    // (at the foot of the canvas: the top has the tool's pill)
    let w = 690.0f32.min(canvas.w - 24.0);
    let r = Rect::new(
        canvas.x + (canvas.w - w) / 2.0,
        canvas.bottom() - 46.0 - 12.0,
        w,
        46.0,
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Live", r);
        f.name_rect("canvas/wet-bar", r);
        f.put(
            Quad::rect(r.x, r.y + 4.0, r.w, r.h, t.shadow(0.16))
                .radius(23.0)
                .shadow(10.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(23.0)
                .border(1.0, t.line),
        );
        let l = f.lay_out("Wet paint", &Style::body(13.0, t.ink).weight(800), None);
        f.put_text(&l, r.x + 16.0, r.y + (r.h - l.height) / 2.0);
        let mut x = r.x + 28.0 + l.width;
        let tl = f.lay_out("Tilt", &Style::body(12.0, kit::subtle()).weight(600), None);
        f.put_text(&tl, x, r.y + (r.h - tl.height) / 2.0);
        x += tl.width + 8.0;
        for (name, d) in TILTS {
            let wd = if name == "Flat" { 48.0 } else { 32.0 };
            let on = s.live.tilt == d;
            if kit::pill(
                f,
                &format!("canvas/wet-tilt-{name}"),
                Rect::new(x, r.y + 8.0, wd, 30.0),
                name,
                if on { Kind::Primary } else { Kind::Secondary },
                true,
            ) {
                acts.push(format!("{TILT}{} {}", d[0], d[1]));
            }
            x += wd + 4.0;
        }
        x += 10.0;
        for (name, act, on) in [
            ("Hair dryer", DRYER, s.live.mode == 1),
            ("Blot", BLOT, s.live.mode == 2),
            ("Dry now", DRY_NOW, false),
        ] {
            let wd = kit::pill_width(f, name) + 16.0;
            if x + wd > r.right() - 8.0 {
                break;
            }
            if kit::pill(
                f,
                &format!("canvas/wet-{name}"),
                Rect::new(x, r.y + 8.0, wd, 30.0),
                name,
                if on { Kind::Primary } else { Kind::Ghost },
                true,
            ) {
                acts.push(act.into());
            }
            x += wd + 4.0;
        }
        let _ = alpha;
    });
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
