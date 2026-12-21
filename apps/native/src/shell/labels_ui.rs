//! The Colour labels card (S23-T31): over the canvas's corner while it's open. The active
//! layer's label (or the layers picked together, or the group picked) set with a swatch;
//! then each label: its colour, its name (typed: "Character"), how many layers have it,
//! Show only its rows, and Pick its layers together.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::labels::{self, CLOSE, COUNT, LABELS, PREFIX};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 400.0;
const H: f32 = 560.0;
const SW: f32 = 30.0;

/// What the swatches set the label of: the group picked, the layers picked together, or the
/// active layer; its name for the card, and its label now.
fn target(s: &State) -> (String, u8, Option<u32>) {
    if let Some(g) = s.panel.group
        && let Some(gr) = s.groups.iter().find(|x| x.id == g)
    {
        return (
            format!("Group · {}", gr.name),
            s.group_labels.get(&g).copied().unwrap_or(0),
            Some(g),
        );
    }
    let picks = crate::shell::panel::picked_layers(s);
    if !picks.is_empty() {
        let first = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.layer == picks[0])
            .map_or(0, |i| labels::label_of(s, i));
        return (format!("{} layers picked", picks.len()), first, None);
    }
    let name = s
        .layers
        .get(s.active_layer)
        .map_or(String::new(), |l| l.name.clone());
    let own = s
        .sheet
        .tracks
        .get(s.active_layer)
        .and_then(|t| s.labels.get(&t.layer).copied())
        .unwrap_or(0);
    (format!("Layer · {name}"), own, None)
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if !s.labels_ui {
        return;
    }
    let r = Rect::new(
        canvas.right() - W - 16.0,
        crate::shell::kit::card_top(f, canvas),
        W,
        H.min(crate::shell::kit::card_room(f)).max(200.0),
    );
    let mut acts: Vec<String> = Vec::new();
    let (who, now, group) = target(s);
    let counts = labels::counts(s);
    let names: Vec<String> = (1..=COUNT)
        .map(|n| {
            s.label_names
                .get(n as usize - 1)
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let show = s.label_show;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Colour labels", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(r.inset(18.0), 8.0, |f| {
            f.heading("Colour labels");
            kit::text(f, &who, 12.0, kit::subtle(), 600);
            // the swatches: none, then each label (the one it has ringed)
            let row = f.alloc(W - 36.0, SW + 4.0);
            for k in 0..=COUNT {
                let x = row.x + k as f32 * (SW + 8.0);
                let sr = Rect::new(x, row.y + 2.0, SW, SW);
                let name = if k == 0 {
                    "labels/none".to_string()
                } else {
                    format!("labels/swatch/{}", k - 1)
                };
                let res = f.interact(id(&name), sr);
                match labels::colour(k) {
                    Some(c) => f.put(Quad::rect(sr.x, sr.y, sr.w, sr.h, c).radius(9.0)),
                    None => {
                        f.put(
                            Quad::rect(sr.x, sr.y, sr.w, sr.h, kit::well())
                                .radius(9.0)
                                .border(1.0, t.line),
                        );
                        f.put(
                            Quad::rect(sr.x + 6.0, sr.y + sr.h / 2.0 - 1.0, sr.w - 12.0, 2.0, t.coral)
                                .radius(1.0),
                        );
                    }
                }
                if k == now {
                    f.put(
                        Quad::rect(sr.x - 3.0, sr.y - 3.0, sr.w + 6.0, sr.h + 6.0, [0.0; 4])
                            .radius(11.0)
                            .border(2.0, t.ink),
                    );
                } else if res.hovered {
                    f.put(
                        Quad::rect(sr.x - 2.0, sr.y - 2.0, sr.w + 4.0, sr.h + 4.0, [0.0; 4])
                            .radius(10.0)
                            .border(1.0, alpha(t.ink, 0.4)),
                    );
                }
                if res.clicked {
                    acts.push(match group {
                        Some(g) => format!("{PREFIX}group {g} {k}"),
                        None => format!("{PREFIX}set {k}"),
                    });
                }
            }
            kit::text(
                f,
                "Name a label for what it's for. Show only shows its rows in the timeline and the layers panel (the canvas shows everything).",
                12.0,
                kit::subtle(),
                500,
            );
            // each label: colour, name, count, Show only, Pick
            for n in 1..=COUNT {
                let i = n as usize - 1;
                f.row(36.0, |f| {
                    let sr = f.alloc(14.0, 36.0);
                    if let Some(c) = labels::colour(n) {
                        f.put(Quad::rect(sr.x, sr.y + 11.0, 14.0, 14.0, c).radius(4.0));
                    }
                    let mut v = names[i].clone();
                    if f.text_field(&format!("labels/name/{i}"), &mut v, LABELS[i].0, 120.0)
                        .changed
                    {
                        acts.push(format!("{PREFIX}name {n} {v}"));
                    }
                    let c = counts[i];
                    let l = f.alloc(64.0, 36.0);
                    let lay = f.lay_out(
                        &format!("{c} layer{}", if c == 1 { "" } else { "s" }),
                        &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(600),
                        None,
                    );
                    f.put_text(&lay, l.x, l.y + (36.0 - lay.height) / 2.0);
                    let on = show == n;
                    if f.button(
                        &format!("labels/show/{i}"),
                        if on { "Showing" } else { "Show only" },
                        if on { Kind::Primary } else { Kind::Secondary },
                    )
                    .clicked
                    {
                        acts.push(format!("{PREFIX}show {}", if on { 0 } else { n }));
                    }
                    if f.button(&format!("labels/pick/{i}"), "Pick", Kind::Secondary)
                        .clicked
                    {
                        acts.push(format!("{PREFIX}pick {n}"));
                    }
                });
            }
            f.row(36.0, |f| {
                if show != 0
                    && f.button("labels/all", "Show every row", Kind::Secondary)
                        .clicked
                {
                    acts.push(format!("{PREFIX}show 0"));
                }
                if f.button("labels/close", "Done", Kind::Primary).clicked {
                    acts.push(CLOSE.into());
                }
            });
        });
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
