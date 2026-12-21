//! The Normal map window (S14-T13; the layer menu's "Normal map…"): make a normal-map
//! layer, how the Brush paints on it, make one from the picture, normalise, a lit preview
//! (the pointer moves the light), and save it as a PNG. The work is
//! `engine::normal_map`'s.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::normal_map::{self as nm, MODES, Mode};
use krayumi_ui::ui::Kind;

use crate::shell::kit::{self, subtle};
use crate::state::{Action, State};

/// The design's width; as tall as the tab needs (#1161).
const SIZE: (f32, f32) = (600.0, 0.0);
const ROW: f32 = 56.0;

/// The lit preview's box, at most this tall.
/// The tabs on a normal-map layer.
const TABS: [(&str, &str); 3] = [
    ("M15 3l6 6-9 9H6v-6z", "Paint"),
    ("M4 4h16v16H4z M4 15l5-5 5 5 3-3 3 3", "From the picture"),
    (
        "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M12 2v3 M12 19v3 M2 12h3 M19 12h3",
        "Preview",
    ),
];
const PREVIEW_H: f32 = 300.0;

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.normal_ui.take() else {
        return;
    };
    let mut open = true;
    let mut was = ui.was;
    let lid = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    let on = s.normals.layers.contains(&lid);
    let mut n = s.normals.clone();
    let mut acts: Vec<String> = Vec::new();
    let mut close = false;
    kit::modal(
        f,
        "dialog/normal-map",
        &mut open,
        &mut was,
        win,
        SIZE,
        "Normal map",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                "A normal map says which way each part of the drawing faces, so game engines \
                 (Godot, Unity) can light flat art. Green is up.",
                12.0,
                subtle(),
                500,
            );
            // (a normal-map layer: one part at a time, on tabs)
            let mut tab = f.value("normal-map/tab", 0.0) as usize;
            if !on {
                kit::setting(f, "This layer", "Not a normal map", ROW, |f, r| {
                    let y = r.y + (r.h - 40.0) / 2.0;
                    if kit::pill(
                        f,
                        "normal-map/new",
                        Rect::new(r.x, y, 200.0, 40.0),
                        "New normal-map layer",
                        Kind::Primary,
                        true,
                    ) {
                        acts.push(nm::NEW.into());
                    }
                    if kit::pill(
                        f,
                        "normal-map/mark",
                        Rect::new(r.x + 208.0, y, 150.0, 40.0),
                        "Make it one",
                        Kind::Secondary,
                        true,
                    ) {
                        acts.push(nm::MARK.into());
                    }
                });
            } else {
                let r = f.alloc(0.0, 74.0);
                if kit::icon_choices(f, "normal-map/tabs", r, &TABS, &mut tab) {
                    f.set_value("normal-map/tab", tab as f32);
                }
            }
            if on && tab == 0 {
                kit::setting(
                    f,
                    "The Brush paints",
                    "Where the pen tilts (a mouse: the way you draw), or flat",
                    ROW,
                    |f, r| {
                        let names: Vec<&str> = MODES.iter().map(|m| m.1).collect();
                        let i = MODES.iter().position(|m| m.0 == n.mode).unwrap_or(0);
                        let mut picked = i;
                        if kit::choices(f, "normal-map/mode", r, &names, &mut picked) && picked != i
                        {
                            n.mode = MODES[picked].0;
                        }
                    },
                );
                kit::setting(f, "Strength", "How far a dab turns it", ROW, |f, r| {
                    steps(
                        f,
                        "normal-map/strength",
                        r,
                        &[0.25, 0.5, 0.75, 1.0],
                        &mut n.strength,
                        "%",
                        100.0,
                    );
                });
                kit::setting(
                    f,
                    "Lean",
                    "How steep the Brush's normals are",
                    ROW,
                    |f, r| {
                        steps(
                            f,
                            "normal-map/lean",
                            r,
                            &[20.0, 45.0, 70.0],
                            &mut n.lean,
                            "°",
                            1.0,
                        );
                    },
                );
            }
            if on && tab == 1 {
                kit::setting(
                    f,
                    "Make it from the picture",
                    "Replaces this drawing's normals (Undo brings them back)",
                    ROW,
                    |f, r| {
                        let y = r.y + (r.h - 40.0) / 2.0;
                        if kit::pill(
                            f,
                            "normal-map/from-height",
                            Rect::new(r.x, y, 120.0, 40.0),
                            "Light as height",
                            Kind::Secondary,
                            true,
                        ) {
                            acts.push(nm::FROM_HEIGHT.into());
                        }
                        if kit::pill(
                            f,
                            "normal-map/from-shape",
                            Rect::new(r.x + 128.0, y, 170.0, 40.0),
                            "Shape and shading",
                            Kind::Secondary,
                            true,
                        ) {
                            acts.push(nm::FROM_SHAPE.into());
                        }
                    },
                );
                kit::setting(
                    f,
                    "Bumpiness",
                    "For Make it from the picture",
                    ROW,
                    |f, r| {
                        steps(
                            f,
                            "normal-map/depth",
                            r,
                            &[0.5, 1.0, 2.0, 3.0],
                            &mut n.depth,
                            "×",
                            1.0,
                        );
                    },
                );
            }
            if on && tab == 2 {
                kit::setting(
                    f,
                    "Tidy up",
                    "Every normal the right length again",
                    ROW,
                    |f, r| {
                        let y = r.y + (r.h - 40.0) / 2.0;
                        if kit::pill(
                            f,
                            "normal-map/normalise",
                            Rect::new(r.x, y, 120.0, 40.0),
                            "Normalise",
                            Kind::Secondary,
                            true,
                        ) {
                            acts.push(nm::NORMALISE.into());
                        }
                        if kit::pill(
                            f,
                            "normal-map/unmark",
                            Rect::new(r.x + 128.0, y, 170.0, 40.0),
                            "Make it a plain layer",
                            Kind::Ghost,
                            true,
                        ) {
                            acts.push(nm::UNMARK.into());
                        }
                    },
                );
            }
            // the lit preview: the pointer moves the light (its own tab on a normal-map layer)
            if !on || tab == 2 {
                let lead = "Lit preview: move the pointer over it to move the light";
                kit::text(f, lead, 13.0, t.ink, 700);
                let row = f.alloc(0.0, PREVIEW_H);
                if ui.w > 0 && ui.h > 0 && !ui.colour.is_empty() {
                    let k = (row.w / ui.w as f32).min(PREVIEW_H / ui.h as f32);
                    let (pw, ph) = (ui.w as f32 * k, ui.h as f32 * k);
                    let r = Rect::new(row.x + (row.w - pw) / 2.0, row.y, pw, ph);
                    let res = f.interact(id("normal-map/preview"), r);
                    if res.hovered || res.held {
                        let p = f.pointer();
                        n.light[0] = ((p.x - r.x) / r.w).clamp(-0.5, 1.5);
                        n.light[1] = ((p.y - r.y) / r.h).clamp(-0.5, 1.5);
                    }
                    // (paper behind see-through parts, as the canvas shows it)
                    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).border(1.0, alpha(t.ink, 0.15)));
                    let lit = nm::lit(&ui.colour, &ui.normal, ui.w, ui.h, n.light);
                    f.picture("normal-map/lit", ui.w, ui.h, &lit, r);
                    // the light
                    let (lx, ly) = (r.x + n.light[0] * r.w, r.y + n.light[1] * r.h);
                    if r.contains(lx, ly) {
                        f.put(
                            Quad::rect(lx - 7.0, ly - 7.0, 14.0, 14.0, [1.0, 0.9, 0.5, 1.0])
                                .radius(7.0)
                                .border(2.0, t.ink),
                        );
                    }
                }
                kit::setting(
                    f,
                    "Light height",
                    "Low lights skim the bumps",
                    ROW,
                    |f, r| {
                        steps(
                            f,
                            "normal-map/light-height",
                            r,
                            &[0.1, 0.35, 0.8],
                            &mut n.light[2],
                            "",
                            0.0,
                        );
                    },
                );
            }
            if on {
                kit::setting(
                    f,
                    "Save",
                    "PNG and sprite-sheet exports put it beside them (_normal)",
                    ROW,
                    |f, r| {
                        let y = r.y + (r.h - 40.0) / 2.0;
                        if kit::pill(
                            f,
                            "normal-map/export",
                            Rect::new(r.x, y, 200.0, 40.0),
                            nm::EXPORT,
                            Kind::Secondary,
                            true,
                        ) {
                            acts.push(nm::EXPORT.into());
                        }
                    },
                );
            }
            if !ui.note.is_empty() {
                kit::text(f, &ui.note, 12.0, subtle(), 600);
            }
            if kit::footer(f, &[("normal-map/close", "Close", Kind::Secondary)]).is_some() {
                close = true;
            }
        },
    );
    if close {
        open = false;
        f.close();
    }
    // settings changed: as actions (kept with the project)
    let old = &s.normals;
    if n.mode != old.mode {
        let m = match n.mode {
            Mode::Auto => "auto",
            Mode::Direction => "direction",
            Mode::Flat => "flat",
        };
        acts.push(format!("{}{m}", nm::MODE));
    }
    for (now, was, key) in [
        (n.strength, old.strength, nm::STRENGTH),
        (n.lean, old.lean, nm::LEAN),
        (n.depth, old.depth, nm::DEPTH),
    ] {
        if (now - was).abs() > 1e-6 {
            acts.push(format!("{key}{now}"));
        }
    }
    if n.light != old.light {
        let [x, y, z] = n.light;
        acts.push(format!("{}{x} {y} {z}", nm::LIGHT));
    }
    ui.was = was;
    s.normal_ui = Some(ui);
    if !open {
        acts.push(nm::CLOSE.into());
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
}

/// A row of choices for a number: `values`, shown as `v × scale` and `unit` (scale 0: low,
/// middle, high), the nearest one picked.
fn steps(f: &mut Frame, name: &str, r: Rect, values: &[f32], v: &mut f32, unit: &str, scale: f32) {
    let names: Vec<String> = if scale == 0.0 {
        ["Low", "Middle", "High"]
            .iter()
            .take(values.len())
            .map(|x| x.to_string())
            .collect()
    } else {
        values
            .iter()
            .map(|x| {
                let v = x * scale;
                if (v - v.round()).abs() < 1e-3 {
                    format!("{}{unit}", v.round() as i32)
                } else {
                    format!("{v:.1}{unit}")
                }
            })
            .collect()
    };
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let i = values
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - *v).abs().total_cmp(&(b.1 - *v).abs()))
        .map_or(0, |(i, _)| i);
    let mut picked = i;
    if kit::choices(f, name, r, &names, &mut picked) && picked != i {
        *v = values[picked];
    }
}
