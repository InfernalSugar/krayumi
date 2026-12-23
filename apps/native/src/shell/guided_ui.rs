//! Coach mode on screen (`engine::guided`): the setup card (which picture, the pace), the
//! ghost of the next stroke over the canvas (with its start dot and arrow), and the coach's
//! card beside the canvas: the pass, the check, Retry / Accept anyway / Skip, Ink this
//! stroke / pass, and the tally at the end.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::guided::{
    self as gd, ACCEPT, CLOSE, HINTS, INK, INK_PASS, ORDER, Outcome, RETRY, SHOW, SKIP, START,
    STOP, Verdict,
};
use crate::shell::kit;
use crate::state::{Action, State};

#[allow(clippy::too_many_arguments)]
fn para(
    f: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    text: &str,
    size: f32,
    c: [f32; 4],
    weight: u16,
) -> f32 {
    let l = f.lay_out(text, &Style::body(size, c).weight(weight), Some(w));
    f.put_text(&l, x, y);
    l.height
}

fn card(f: &mut Frame, r: Rect) {
    f.block(r);
    kit::card_seen(r);
    kit::glass(f, r, kit::WINDOW_RADIUS);
}

pub fn build(f: &mut Frame, win: Rect, canvas: Rect, s: &mut State) {
    if s.home.shown {
        return;
    }
    if s.guided.run.is_some() {
        ghost(f, canvas, s);
        coach_card(f, canvas, s);
    } else if s.guided.open {
        setup(f, win, s);
    }
}

/// A row of pill choices; the one picked is primary. Its height.
fn choices(
    f: &mut Frame,
    x: f32,
    y: f32,
    id: &str,
    items: &[&str],
    picked: usize,
    on: &mut dyn FnMut(usize),
) -> f32 {
    let mut bx = x;
    for (i, name) in items.iter().enumerate() {
        let bw = kit::pill_width(f, name);
        let pid = format!("{id}/{i}");
        if kit::pill(
            f,
            &pid,
            Rect::new(bx, y, bw, 32.0),
            name,
            if i == picked {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            true,
        ) {
            on(i);
        }
        f.describe(&pid, Role::Button, name);
        bx += bw + 6.0;
    }
    40.0
}

const SHOWS: [&str; 3] = ["One stroke", "The pass", "The whole guide"];
const ORDERS: [&str; 2] = ["Sketch first", "Ink first"];

/// The setup card: the layers to be coached through, the pace, Start.
fn setup(f: &mut Frame, win: Rect, s: &mut State) {
    let layers: Vec<(u32, String)> = s
        .layers
        .iter()
        .zip(&s.sheet.tracks)
        .filter(|(l, _)| !(l.adjust || l.text || l.lines || l.fill))
        .map(|(l, t)| (t.layer, l.name.clone()))
        .rev()
        .collect();
    let w = (win.w - 64.0).clamp(420.0, 620.0);
    let h = (win.h - 96.0).clamp(360.0, 640.0).min(kit::card_room(f));
    let r = Rect::new(
        win.x + (win.w - w) / 2.0,
        kit::card_centre_y(f, win, h),
        w,
        h,
    );
    let (show, hints, order) = (
        s.settings.coach_show as usize,
        s.settings.coach_hints,
        s.settings.coach_order as usize,
    );
    let error = s.guided.error.clone();
    let mut acts: Vec<Action> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        card(f, r);
        f.name_rect("window/Coach me", r);
        let (inner, shut) = crate::shell::panel::window_head(f, r, "Coach me through a drawing", "guided/close");
        let (x, rw) = (inner.x, inner.w);
        let mut y = inner.y;
        if shut || kit::esc(f) {
            acts.push(Action::Other(CLOSE.into()));
        }
        f.describe("guided/close", Role::Button, "Close");
        y += para(
            f,
            x,
            y,
            rw,
            "Pick a picture: a reference, a guide or a rough of your own. Its lines become strokes, in the order an artist draws them, and you draw them one by one on a new layer while the picture fades out. Each stroke is checked as you go.",
            13.0,
            kit::subtle(),
            500,
        ) + 14.0;
        y += para(f, x, y, rw, "The ghost shows", 14.0, t.ink, 700) + 6.0;
        y += choices(f, x, y, "guided/show", &SHOWS, show, &mut |i| {
            acts.push(Action::Other(format!("{SHOW}{i}")))
        });
        y += para(f, x, y, rw, "Order", 14.0, t.ink, 700) + 6.0;
        y += choices(f, x, y, "guided/order", &ORDERS, order, &mut |i| {
            acts.push(Action::Other(format!("{ORDER}{i}")))
        });
        let hl = if hints { "✓ Start dot and arrow" } else { "Start dot and arrow" };
        let hw = kit::pill_width(f, hl);
        if kit::pill(
            f,
            "guided/hints",
            Rect::new(x, y, hw, 32.0),
            hl,
            if hints { Kind::Secondary } else { Kind::Ghost },
            true,
        ) {
            acts.push(Action::Other(HINTS.into()));
        }
        f.describe("guided/hints", Role::Button, "Show where each stroke starts and its way");
        y += 46.0;
        if !error.is_empty() {
            y += para(f, x, y, rw, &error, 13.0, t.coral, 700) + 8.0;
        }
        y += para(f, x, y, rw, "Coach me through", 14.0, t.ink, 700) + 6.0;
        // the layers scroll in the room left
        let list = Rect::new(x, y, rw, (inner.bottom() - y).max(44.0));
        let content = layers.len() as f32 * 48.0;
        f.column_in(list, 0.0, |f| {
            f.scroll_area("guided/layers", list.h, content.max(list.h), |f| {
                let rw = if content > list.h { rw - 12.0 } else { rw };
                for (id, name) in &layers {
                    let row = f.alloc(0.0, 48.0);
                    let bw = kit::pill_width(f, "Start");
                    let l = f.lay_out(name, &Style::body(14.0, t.ink).weight(600), None);
                    f.put_text(&l, x, row.y + (44.0 - l.height) / 2.0);
                    let pid = format!("guided/start/{id}");
                    if kit::pill(
                        f,
                        &pid,
                        Rect::new(x + rw - bw, row.y, bw, 44.0),
                        "Start",
                        Kind::Secondary,
                        true,
                    ) {
                        acts.push(Action::Other(format!("{START}{id}")));
                    }
                    f.describe(&pid, Role::Button, &format!("Coach me through {name}"));
                }
            });
        });
    });
    s.actions.extend(acts);
}

/// The ghost: the next stroke (or its pass, or the whole guide) over the canvas.
fn ghost(f: &mut Frame, canvas: Rect, s: &State) {
    let Some(r) = &s.guided.run else {
        return;
    };
    let Some(g) = r.guide() else {
        return;
    };
    let t = f.theme();
    let to = |x: f32, y: f32| s.view.to_screen(canvas, x, y);
    let z = s.view.zoom.max(0.05);
    let line = |f: &mut Frame, gd: &gd::Guide, c: [f32; 4], thick: f32| {
        for w in gd.pts.windows(2) {
            let wd = ((w[0].width + w[1].width) / 2.0 * z).max(thick);
            f.put(Quad::segment(to(w[0].x, w[0].y), to(w[1].x, w[1].y), wd, c));
        }
    };
    // the rest, faint
    match s.settings.coach_show {
        2 => {
            for o in r.guides.iter().skip(r.at + 1) {
                line(f, o, alpha(t.ink, 0.12), 1.0);
            }
        }
        1 => {
            for o in r
                .guides
                .iter()
                .skip(r.at + 1)
                .take_while(|o| o.pass == g.pass)
            {
                line(f, o, alpha(t.ink, 0.14), 1.0);
            }
        }
        _ => {}
    }
    line(f, g, alpha(t.coral, 0.45), 2.0);
    if s.settings.coach_hints && g.pts.len() >= 2 {
        let (sx, sy) = to(g.pts[0].x, g.pts[0].y);
        let d = 14.0;
        f.put(
            Quad::rect(sx - d / 2.0, sy - d / 2.0, d, d, t.coral)
                .radius(d / 2.0)
                .border(2.0, t.card),
        );
        // the arrow: a third of the way along, pointing on
        let k = (g.pts.len() / 3).clamp(1, g.pts.len() - 1);
        let (a, b) = (g.pts[k - 1], g.pts[k]);
        let (ax, ay) = to(b.x, b.y);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let l = dx.hypot(dy).max(1e-3);
        let (ux, uy) = (dx / l, dy / l);
        let sz = 10.0;
        let back = (ax - ux * sz, ay - uy * sz);
        f.put(Quad::segment(
            (ax, ay),
            (back.0 - uy * sz * 0.6, back.1 + ux * sz * 0.6),
            2.5,
            t.coral,
        ));
        f.put(Quad::segment(
            (ax, ay),
            (back.0 + uy * sz * 0.6, back.1 - ux * sz * 0.6),
            2.5,
            t.coral,
        ));
    }
}

/// The coach's card beside the canvas.
fn coach_card(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(r) = s.guided.run.clone() else {
        return;
    };
    let w = 360.0;
    // (the canvas-first interface: in the room its corners leave)
    let free = crate::shell::corners::clear_of(canvas);
    let rect = Rect::new(
        free.right() - w - 16.0,
        free.y + 16.0,
        w,
        (f.window().bottom() - free.y - 24.0).min(520.0),
    );
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    // the canvas fitted in the room left of the card, so no ghost is under it
    if r.fit {
        let room = Rect::new(free.x, free.y, (rect.x - 16.0 - free.x).max(200.0), free.h);
        let v = &mut s.view;
        let (dw, dh) = (v.doc_w as f32, v.doc_h as f32);
        let zoom = ((room.w - 48.0) / dw).min((room.h - 48.0) / dh).max(0.05);
        v.show_part(canvas, 0.0, 0.0, dw, dh);
        v.zoom = zoom;
        v.pan = (
            (room.x + room.w / 2.0) - (canvas.x + canvas.w / 2.0),
            (room.y + room.h / 2.0) - (canvas.y + canvas.h / 2.0),
        );
        if let Some(x) = s.guided.run.as_mut() {
            x.fit = false;
        }
    }
    s.canvas_ui.push(rect);
    let mut acts: Vec<Action> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        card(f, rect);
        f.name_rect("window/Coach", rect);
        let (inner, shut) = crate::shell::panel::window_head(f, rect, "Coach", "guided/stop");
        let (x, iw) = (inner.x, inner.w);
        let mut y = inner.y;
        if shut {
            acts.push(Action::Other(STOP.into()));
        }
        f.describe("guided/stop", Role::Button, "Stop coaching");
        let total = r.guides.len();
        if r.finished() {
            let (drawn, inked, skipped, mean) = gd::tally(&r);
            y += para(f, x, y, iw, &format!("All {total} strokes done"), 13.0, kit::subtle(), 600) + 10.0;
            if let Some(m) = mean {
                y += para(f, x, y, iw, &format!("{m:.1} / 10"), 28.0, t.ink, 800) + 4.0;
            }
            y += para(
                f,
                x,
                y,
                iw,
                &format!("{drawn} drawn yourself  ·  {inked} inked  ·  {skipped} skipped"),
                13.0,
                t.ink,
                600,
            ) + 8.0;
            y += para(
                f,
                x,
                y,
                iw,
                &format!("Your drawing is on the layer {}. Finish shows {} again.", gd::LAYER_NAME, r.source_name),
                13.0,
                kit::subtle(),
                500,
            ) + 12.0;
            if kit::pill(f, "guided/finish", Rect::new(x, y, iw, 40.0), "Finish", Kind::Primary, true) {
                acts.push(Action::Other(STOP.into()));
            }
            f.describe("guided/finish", Role::Button, "Finish coaching");
            return;
        }
        let Some(g) = r.guide() else {
            return;
        };
        y += para(
            f,
            x,
            y,
            iw,
            &format!("Stroke {} of {total}  ·  {}", r.at + 1, g.pass.name()),
            13.0,
            kit::subtle(),
            600,
        ) + 8.0;
        y += para(f, x, y, iw, g.pass.tip(), 14.0, t.ink, 500) + 10.0;
        if let Some((how, score)) = r.last {
            let said = match how {
                Outcome::Drawn => format!("✓ Last one: {score:.1} / 10"),
                Outcome::Inked => "✓ Last one inked for you".into(),
                Outcome::Skipped => "Last one skipped".into(),
            };
            y += para(f, x, y, iw, &said, 13.0, t.coral, 700) + 8.0;
        }
        match r.check.map(|c| (c, c.verdict())) {
            Some((c, Verdict::Partial)) => {
                y += para(
                    f,
                    x,
                    y,
                    iw,
                    &format!("On the line: keep going ({:.0}% so far).", c.covered * 100.0),
                    13.0,
                    t.ink,
                    600,
                ) + 10.0;
            }
            Some((c, Verdict::Off)) => {
                let why = if c.off > c.tolerance {
                    format!(
                        "A bit off the line: {:.0} px on average (good is under {:.0}). Try again, a little slower.",
                        c.off, c.tolerance
                    )
                } else {
                    "Right place, other way: start from the dot and follow the arrow.".into()
                };
                y += para(f, x, y, iw, &why, 13.0, t.ink, 600) + 10.0;
                let third = (iw - 12.0) / 3.0;
                for (i, (id, label, act)) in [
                    ("guided/retry", "Retry", RETRY),
                    ("guided/accept", "Accept", ACCEPT),
                    ("guided/skip", "Skip", SKIP),
                ]
                .iter()
                .enumerate()
                {
                    let rr = Rect::new(x + i as f32 * (third + 6.0), y, third, 36.0);
                    let kind = if i == 0 { Kind::Primary } else { Kind::Secondary };
                    if kit::pill(f, id, rr, label, kind, true) {
                        acts.push(Action::Other((*act).into()));
                    }
                    f.describe(id, Role::Button, label);
                }
                y += 46.0;
            }
            _ => {
                y += para(f, x, y, iw, "Draw the coral line.", 13.0, t.ink, 600) + 10.0;
            }
        }
        let half = (iw - 8.0) / 2.0;
        if kit::pill(f, "guided/ink", Rect::new(x, y, half, 36.0), "Ink this stroke", Kind::Ghost, true) {
            acts.push(Action::Other(INK.into()));
        }
        f.describe("guided/ink", Role::Button, "Ink this stroke with your brush");
        if kit::pill(
            f,
            "guided/ink-pass",
            Rect::new(x + half + 8.0, y, half, 36.0),
            "Ink this pass",
            Kind::Ghost,
            true,
        ) {
            acts.push(Action::Other(INK_PASS.into()));
        }
        f.describe("guided/ink-pass", Role::Button, "Ink the rest of this pass with your brush");
        y += 44.0;
        if r.check.is_none_or(|c| c.verdict() != Verdict::Off) {
            let sw = kit::pill_width(f, "Skip");
            if kit::pill(f, "guided/skip-now", Rect::new(x, y, sw, 32.0), "Skip", Kind::Ghost, true) {
                acts.push(Action::Other(SKIP.into()));
            }
            f.describe("guided/skip-now", Role::Button, "Skip this stroke");
        }
    });
    s.actions.extend(acts);
}
