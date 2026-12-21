//! The Lip-sync dialog, as the current app's `LipSyncDialog`: the mouth layer, its mouth
//! chart (a drawing for each shape A–H, X; "Fill in order"), English or another language,
//! the timing (on ones, twos, threes), how far the mouths lead the sound, what's said,
//! making the cut long enough for the whole line; Rhubarb's progress, Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::lipsync::{self, SHAPE_INFO, SHAPES};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 560.0;

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ls) = s.lipsync.clone() else {
        return;
    };
    let busy = ls.progress.is_some();
    let name = s
        .sound
        .clips
        .get(ls.clip)
        .map_or(String::new(), |c| c.name.clone());
    let (from, frames, longer) = lipsync::range(s, ls.clip, ls.to_end).unwrap_or((0, 0, false));
    let layers = lipsync::mouth_layers(s);
    let choices = lipsync::drawing_choices(s, ls.layer);
    let mut chart = s.mouths.get(&ls.layer).cloned().unwrap_or_default();
    let h = kit::card_h(f, "window/Lip-sync", 660.0).min(f.window().h - 32.0);
    let r = Rect::new(
        win.x + (win.w - W) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        W,
        h,
    );
    let mut act = None;
    let card_closed = kit::card(
        f,
        "window/Lip-sync",
        r,
        &format!("Lip-sync “{name}”"),
        |f| {
            let iw = f.remaining().w;
            let t = f.theme();
            kit::text(
                f,
                &format!("Frames {}–{} of this cut", from + 1, from + frames.max(1)),
                13.0,
                kit::subtle(),
                600,
            );
            if longer || ls.to_end {
                let mut te = ls.to_end;
                if f.toggle_hint(
                    "lipsync/to-end",
                    "Make the cut long enough for the whole line",
                    "",
                    &mut te,
                )
                .changed
                    && !busy
                {
                    ls.to_end = te;
                }
            }
            if !ls.rhubarb {
                kit::text(
                    f,
                    "Lip-sync needs Rhubarb Lip Sync, which comes with the installed app.",
                    13.0,
                    t.coral,
                    600,
                );
            }
            // the mouth layer (a click: the next one)
            let at = layers
                .iter()
                .position(|(id, _)| *id == ls.layer)
                .unwrap_or(0);
            let lname = layers.get(at).map_or("—", |l| l.1.as_str());
            if f.button(
                "lipsync/layer",
                &format!("Mouth layer: {lname} ›"),
                Kind::Secondary,
            )
            .clicked
                && !busy
                && !layers.is_empty()
            {
                ls.layer = layers[(at + 1) % layers.len()].0;
            }
            // the chart: a drawing for each shape (a click: the next drawing of the layer)
            let cols = 3;
            let cw = (iw - 2.0 * 8.0) / cols as f32;
            for row in 0..3 {
                let rr = f.alloc(0.0, 44.0);
                for col in 0..cols {
                    let k = row * cols + col;
                    let shape = SHAPES[k];
                    let cr = Rect::new(rr.x + col as f32 * (cw + 8.0), rr.y, cw, 44.0);
                    let d = chart.get(shape).copied().unwrap_or(0);
                    let num = choices.iter().find(|c| c.0 == d).map(|c| c.1);
                    let res = f.interact(krayumi_ui::ui::id(&format!("lipsync/shape-{shape}")), cr);
                    let bg = if res.hovered {
                        alpha(t.ink, 0.1)
                    } else {
                        alpha(t.ink, 0.05)
                    };
                    f.put(Quad::rect(cr.x, cr.y, cr.w, cr.h, bg).radius(10.0));
                    let lab = format!(
                        "{shape} · {}  {}",
                        SHAPE_INFO[k].0,
                        num.map_or("—".to_string(), |n| format!("Drawing {n}"))
                    );
                    let l = f.lay_out(
                        &lab,
                        &Style::body(12.0, t.ink).weight(600),
                        Some(cr.w - 16.0),
                    );
                    f.put_text(&l, cr.x + 8.0, cr.y + (cr.h - l.height) / 2.0);
                    if res.hovered {
                        f.tooltip(
                            krayumi_ui::ui::id(&format!("lipsync/shape-{shape}")),
                            SHAPE_INFO[k].1,
                            cr,
                        );
                    }
                    if res.clicked && !busy {
                        // — , then each drawing in turn
                        let i = choices.iter().position(|c| c.0 == d);
                        let next = match i {
                            None => choices.first().map_or(0, |c| c.0),
                            Some(i) if i + 1 < choices.len() => choices[i + 1].0,
                            _ => 0,
                        };
                        chart.insert(shape.into(), next);
                    }
                }
            }
            if choices.is_empty() {
                kit::text(
                    f,
                    "Draw each mouth on its own drawing of this layer first (N makes a new drawing): A, B, C, D, E, F, then G, H and X if you like. “Fill in order” matches them up.",
                    12.0,
                    kit::subtle(),
                    500,
                );
            } else if f
                .button("lipsync/fill", "Fill in order", Kind::Secondary)
                .clicked
                && !busy
            {
                let ds: Vec<u32> = choices.iter().map(|c| c.0).collect();
                lipsync::auto_chart(&mut chart, &ds);
            }
            let mut lang = usize::from(!ls.english);
            if kit::labelled_choices(
                f,
                "lipsync/lang",
                "Language",
                &["English (hears words)", "Another language"],
                &mut lang,
            ) && !busy
            {
                ls.english = lang == 0;
            }
            let mut step = (ls.step.clamp(1, 3) - 1) as usize;
            if kit::labelled_choices(
                f,
                "lipsync/step",
                "Timing",
                &["On ones", "On twos", "On threes"],
                &mut step,
            ) && !busy
            {
                ls.step = step as u32 + 1;
            }
            let mut lead = ls.lead.min(2) as usize;
            if kit::labelled_choices(
                f,
                "lipsync/lead",
                "Mouth leads the sound by",
                &["None", "1 frame", "2 frames"],
                &mut lead,
            ) && !busy
            {
                ls.lead = lead as u32;
            }
            if ls.english {
                let mut d = ls.dialog.clone();
                f.text_field("lipsync/dialog", &mut d, "What’s said, as written", iw);
                if !busy {
                    ls.dialog = d;
                }
            }
            if let Some(p) = ls.progress {
                let pr = f.alloc(0.0, 8.0);
                f.put(Quad::rect(pr.x, pr.y, iw, 8.0, alpha(t.ink, 0.1)).radius(4.0));
                f.put(Quad::rect(pr.x, pr.y, iw * p.clamp(0.0, 1.0), 8.0, t.coral).radius(4.0));
            }
            if !ls.error.is_empty() {
                kit::text(f, &ls.error, 13.0, t.coral, 600);
            }
            let any = chart.values().any(|d| *d != 0);
            if busy {
                if kit::footer(f, &[("lipsync/stop", "Cancel", Kind::Secondary)]).is_some() {
                    act = Some("Lip-sync: cancel");
                }
            } else {
                match kit::footer(
                    f,
                    &[
                        ("lipsync/close", "Close", Kind::Secondary),
                        (
                            "lipsync/go",
                            "Lip-sync",
                            if ls.rhubarb && any {
                                Kind::Primary
                            } else {
                                Kind::Secondary
                            },
                        ),
                    ],
                ) {
                    Some(0) => act = Some("Lip-sync: close"),
                    Some(_) if ls.rhubarb && any => act = Some("Lip-sync: start"),
                    _ => {}
                }
                if kit::esc(f) {
                    act = Some("Lip-sync: close");
                }
            }
        },
    );
    if card_closed {
        if !busy {
            act = Some("Lip-sync: close");
        }
    }
    if chart != s.mouths.get(&ls.layer).cloned().unwrap_or_default() {
        s.mouths.insert(ls.layer, chart);
    }
    // (the dialog may have closed meanwhile: only while it's there)
    if s.lipsync.is_some() {
        s.lipsync = Some(ls);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
