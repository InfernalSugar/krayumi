//! The History panel (the current app's `HistoryPanel`), two tabs:
//!
//! - **Steps:** every step, oldest first, those undone greyed; a click on one goes back (or
//!   forward) to just after it, "Start" before the first. The steps are the engine's history
//!   ([`crate::shell::engine::Engine::tick`] keeps them in `s.tooling.history`).
//! - **Strokes** (change the past, S15-T05): the active layer's editable strokes, newest at
//!   the top, each with a small picture; a click picks one (the canvas marks it) and its card
//!   changes its colour, size, opacity, pressure or brush, or deletes it, keeping every later
//!   stroke as it was ([`crate::shell::engine::past`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use super::kit;
use crate::shell::engine::past::{self, PastRow};
use crate::state::{Action, State};

const ROW: f32 = 34.0;
const STROKE_ROW: f32 = 52.0;
const THUMB: u32 = 44;
/// The picked stroke's card.
const CARD_H: f32 = 236.0;

pub fn panel(f: &mut Frame, body: Rect, s: &mut State) {
    let mut tab = s.tooling.history_tab.min(1);
    let h = f.theme().control_height;
    let tabs = Rect::new(body.x, body.y, body.w, h);
    kit::choices(
        f,
        "panel/history/tab",
        tabs,
        &["Steps", "Strokes"],
        &mut tab,
    );
    #[cfg(test)]
    s.panel.hits.push(("panel/history/tabs".into(), tabs));
    if tab != s.tooling.history_tab {
        s.tooling.history_tab = tab;
        if tab == 0 && s.tooling.past.picked.is_some() {
            s.actions.push(Action::Other("Past: unpick".into()));
        }
    }
    let rest = Rect::new(
        body.x,
        body.y + h + 12.0,
        body.w,
        (body.h - h - 12.0).max(0.0),
    );
    if tab == 0 {
        steps(f, rest, s);
    } else {
        strokes(f, rest, s);
    }
}

fn steps(f: &mut Frame, body: Rect, s: &mut State) {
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

// ---- Strokes: change the past ----

fn strokes(f: &mut Frame, body: Rect, s: &mut State) {
    let t = f.theme();
    let v = s.tooling.past.clone();
    let mut y = body.y;
    let head = f.lay_out(
        &format!("Strokes on this layer · {}", v.rows.len()),
        &Style::display(17.0, t.ink),
        None,
    );
    f.put_text(&head, body.x, y);
    y += head.height + 6.0;
    let note = |f: &mut Frame, y: &mut f32, text: &str| {
        let l = f.lay_out(
            text,
            &Style::body(13.0, kit::subtle()).weight(500),
            Some(body.w),
        );
        f.put_text(&l, body.x, *y);
        *y += l.height + 8.0;
    };
    if let Some(why) = &v.why_not {
        note(f, &mut y, why);
        return;
    }
    if v.rows.is_empty() {
        note(
            f,
            &mut y,
            "No strokes yet. Paint on this layer: every stroke is listed here, and you can \
             change any of them later without undoing what came after.",
        );
        return;
    }
    if v.baked > 0 {
        let n = v.baked;
        let (one, obj, subj) = if n == 1 {
            ("stroke", "it", "it")
        } else {
            ("strokes", "them", "they")
        };
        note(
            f,
            &mut y,
            &format!(
                "{n} older {one} became plain pixels when other paint (a fill, a filter, a \
                 transform…) went over {obj}, so {subj} can't be changed exactly any more. \
                 The rest still can."
            ),
        );
    } else {
        note(
            f,
            &mut y,
            "Pick a stroke to change it. Everything drawn after it stays as it is.",
        );
    }
    let picked = v
        .picked
        .as_ref()
        .and_then(|p| v.rows.iter().find(|r| &r.id == p));
    let card_h = if picked.is_some() { CARD_H + 10.0 } else { 0.0 };
    let list = Rect::new(body.x, y, body.w, (body.bottom() - y - card_h).max(0.0));
    let n = v.rows.len();
    let content = n as f32 * STROKE_ROW;
    let mut go: Option<String> = None;
    #[allow(unused_mut)]
    let mut hits: Vec<(String, Rect)> = Vec::new();
    f.column_in(list, 0.0, |f| {
        f.scroll_area("panel/history/strokes", list.h, content, |f| {
            // newest at the top
            for (k, row) in v.rows.iter().enumerate().rev() {
                let r = f.alloc(0.0, STROKE_ROW);
                // (rows off the list cost nothing but their place)
                if r.bottom() < list.y - STROKE_ROW || r.y > list.bottom() + STROKE_ROW {
                    continue;
                }
                let name = format!("panel/history/stroke/{k}");
                let res = f.interact(id(&name), r);
                if r.y >= list.y && r.bottom() <= list.bottom() {
                    hits.push((name.clone(), r));
                }
                let on = v.picked.as_ref() == Some(&row.id);
                if on {
                    f.put(
                        Quad::rect(r.x, r.y + 2.0, r.w, r.h - 4.0, alpha(t.coral, 0.14))
                            .radius(8.0),
                    );
                } else if res.hovered {
                    f.put(
                        Quad::rect(r.x, r.y + 2.0, r.w, r.h - 4.0, alpha(t.ink, 0.06)).radius(8.0),
                    );
                }
                let tr = Rect::new(r.x + 6.0, r.y + 4.0, 44.0, 44.0);
                f.put(Quad::rect(tr.x, tr.y, tr.w, tr.h, t.card).radius(6.0));
                let key = thumb_key(row);
                // (made only when it isn't kept yet)
                let px = if f.picture_is_kept(&key, THUMB, THUMB) {
                    Vec::new()
                } else {
                    thumbnail(row)
                };
                f.picture_kept(&key, THUMB, THUMB, &px, tr);
                let title = if row.erase {
                    format!("{} · erase mark", k + 1)
                } else {
                    format!("{} · {}", k + 1, row.brush)
                };
                let tx = tr.right() + 10.0;
                kit::put_line(
                    f,
                    &title,
                    tx,
                    r.y + 8.0,
                    14.0,
                    t.ink,
                    if on { 700 } else { 600 },
                    Some(r.right() - tx - 6.0),
                );
                let sub = format!(
                    "{} · {} %",
                    past_size_text(row.px),
                    (row.opacity * 100.0).round()
                );
                kit::put_line(f, &sub, tx, r.y + 28.0, 12.0, kit::subtle(), 500, None);
                f.describe(
                    &name,
                    krayumi_ui::a11y::Role::Button,
                    &format!("Stroke {}: {title}, {sub}", k + 1),
                );
                if res.clicked {
                    go = Some(if on { String::new() } else { row.id.clone() });
                }
            }
        });
    });
    #[cfg(test)]
    s.panel.hits.extend(hits);
    #[cfg(not(test))]
    drop(hits);
    match go {
        Some(idv) if idv.is_empty() => s.actions.push(Action::Other("Past: unpick".into())),
        Some(idv) => s.actions.push(Action::Other(format!("Past: pick {idv}"))),
        None => {}
    }
    if let Some(row) = picked {
        let at = v.rows.iter().position(|r| r.id == row.id).unwrap_or(0);
        card(
            f,
            Rect::new(body.x, body.bottom() - CARD_H, body.w, CARD_H),
            s,
            row,
            at + 1,
            v.pressure,
        );
    }
}

/// The picked stroke's card: its colour, size, opacity, pressure and brush; Delete.
fn card(f: &mut Frame, r: Rect, s: &mut State, row: &PastRow, n: usize, pressure: f32) {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(14.0));
    let inner = r.inset(12.0);
    let mut y = inner.y;
    kit::put_line(
        f,
        &format!("Stroke {n}"),
        inner.x,
        y,
        15.0,
        t.ink,
        700,
        None,
    );
    // its colour, beside the title
    let sw = Rect::new(inner.right() - 22.0, y - 2.0, 22.0, 22.0);
    f.put(
        Quad::rect(sw.x, sw.y, sw.w, sw.h, row.colour)
            .radius(11.0)
            .border(1.0, alpha(t.ink, 0.25)),
    );
    y += 28.0;
    // size, as a share of the slider's log range
    let lo = past::SIZE_MIN.ln();
    let hi = past::SIZE_MAX.ln();
    let mut k = ((row.size.max(past::SIZE_MIN).ln() - lo) / (hi - lo)).clamp(0.0, 1.0);
    if slider(
        f,
        inner,
        &mut y,
        "panel/history/past/size",
        "Size",
        &mut k,
        || past_size_text(row.px),
    ) {
        let v = (lo + k * (hi - lo)).exp();
        s.actions.push(Action::Other(format!("Past: size {v:.4}")));
    }
    let mut o = row.opacity;
    if slider(
        f,
        inner,
        &mut y,
        "panel/history/past/opacity",
        "Opacity",
        &mut o,
        || format!("{} %", (row.opacity * 100.0).round()),
    ) {
        s.actions
            .push(Action::Other(format!("Past: opacity {o:.3}")));
    }
    // pressure: the curve's power on a log scale, lighter to the left
    let mut p = 0.5 - pressure.max(0.25).log2() / 4.0;
    if slider(
        f,
        inner,
        &mut y,
        "panel/history/past/pressure",
        "Pressure",
        &mut p,
        || pressure_text(pressure),
    ) {
        let g = 2f32.powf((0.5 - p) * 4.0);
        s.actions
            .push(Action::Other(format!("Past: pressure {g:.3}")));
    }
    y += 6.0;
    let bw = (inner.w - 16.0) / 3.0;
    let mut x = inner.x;
    for (name, label, act, kind) in [
        (
            "panel/history/past/colour",
            "Colour",
            "Past: colour",
            Kind::Secondary,
        ),
        (
            "panel/history/past/brush",
            "Brush",
            "Past: brush",
            Kind::Secondary,
        ),
        (
            "panel/history/past/delete",
            "Delete",
            "Past: delete",
            Kind::Secondary,
        ),
    ] {
        let pr = Rect::new(x, y, bw, 34.0);
        #[cfg(test)]
        s.panel.hits.push((name.to_string(), pr));
        if kit::pill(f, name, pr, label, kind, true) {
            s.actions.push(Action::Other(act.into()));
        }
        x += bw + 8.0;
    }
    y += 42.0;
    kit::put_line(
        f,
        "Colour and Brush give it the ones you're painting with now.",
        inner.x,
        y,
        12.0,
        kit::subtle(),
        500,
        Some(inner.w),
    );
}

/// A labelled slider (0–1) in the card: true when it moved.
fn slider(
    f: &mut Frame,
    inner: Rect,
    y: &mut f32,
    name: &str,
    label: &str,
    v: &mut f32,
    show: impl Fn() -> String,
) -> bool {
    let t = f.theme();
    kit::put_line(f, label, inner.x, *y + 6.0, 13.0, t.ink, 600, None);
    let vl = f.lay_out(&show(), &Style::body(13.0, kit::subtle()).weight(600), None);
    f.put_text(&vl, inner.right() - vl.width, *y + 6.0);
    let sw = (inner.w - 90.0 - 70.0).max(40.0);
    let mut x = *v;
    let mut changed = false;
    f.row_in(Rect::new(inner.x + 80.0, *y, sw, 28.0), 0.0, |f| {
        changed = f.slider(name, &mut x, 0.0, 1.0, sw).changed;
    });
    *y += 36.0;
    if changed {
        *v = x;
    }
    changed
}

fn past_size_text(px: f32) -> String {
    crate::shell::engine::brushes::size_text(px)
}

fn pressure_text(g: f32) -> String {
    if (g - 1.0).abs() < 0.04 {
        "As drawn".into()
    } else if g > 1.0 {
        "Lighter".into()
    } else {
        "Firmer".into()
    }
}

/// The key a row's small picture is kept under (a new look, a new key).
fn thumb_key(r: &PastRow) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (x, y) in &r.path {
        for v in [x.to_bits(), y.to_bits()] {
            h = (h ^ v as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!(
        "past/{}/{:?}/{:.2}/{:.2}/{}/{h:x}",
        r.id, r.colour, r.px, r.opacity, r.erase
    )
}

/// A row's small picture: its path drawn in its colour, thicker for bigger strokes.
pub fn thumbnail(r: &PastRow) -> Vec<u8> {
    let n = THUMB as usize;
    let mut px = vec![0u8; n * n * 4];
    let pad = 6.0;
    let side = THUMB as f32 - 2.0 * pad;
    let rad = (r.px / 16.0).clamp(1.2, 4.5);
    let c = if r.erase {
        [0.55, 0.55, 0.6]
    } else {
        [r.colour[0], r.colour[1], r.colour[2]]
    };
    let a = r.opacity.clamp(0.25, 1.0);
    let pts: Vec<(f32, f32)> = r
        .path
        .iter()
        .map(|(x, y)| (pad + x * side, pad + y * side))
        .collect();
    let mut dot = |cx: f32, cy: f32| {
        let (x0, x1) = (
            (cx - rad - 1.0).floor() as i32,
            (cx + rad + 1.0).ceil() as i32,
        );
        let (y0, y1) = (
            (cy - rad - 1.0).floor() as i32,
            (cy + rad + 1.0).ceil() as i32,
        );
        for y in y0.max(0)..y1.min(n as i32) {
            for x in x0.max(0)..x1.min(n as i32) {
                let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) - rad).clamp(-0.5, 0.5);
                let cover = (0.5 - d) * a;
                let i = (y as usize * n + x as usize) * 4;
                let old = px[i + 3] as f32 / 255.0;
                if cover > old {
                    for k in 0..3 {
                        px[i + k] = (c[k] * 255.0).round() as u8;
                    }
                    px[i + 3] = (cover * 255.0).round() as u8;
                }
            }
        }
    };
    if pts.len() == 1 {
        dot(pts[0].0, pts[0].1);
    }
    for w in pts.windows(2) {
        let (a0, b0) = (w[0], w[1]);
        let steps = ((b0.0 - a0.0).hypot(b0.1 - a0.1) / 0.75).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let k = i as f32 / steps as f32;
            dot(a0.0 + (b0.0 - a0.0) * k, a0.1 + (b0.1 - a0.1) * k);
        }
    }
    px
}
