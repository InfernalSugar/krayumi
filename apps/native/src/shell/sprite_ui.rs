//! The Game sprite card (View › Game sprite: tags, slices, tiles…, S19-T15): the tags
//! (named frame ranges and how they play), the slices (named boxes, 9-slice or not) and
//! the tilemap layers (a new one, its tiles to place, flipped or turned). Also, over the
//! canvas: the slices' outlines while the card is open, and the active tilemap layer's
//! grid. (The engine does the work: [`crate::shell::engine::sprite`].)

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::{alpha, hex};
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::sprite::{
    CLOSE, FLIP_X, FLIP_Y, PLACE_OFF, PLACE_ON, PREFIX, TILE_SIZES,
};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 544.0;
const SLICE: [f32; 4] = hex(0x3D6BFF);
const GRID: [f32; 4] = hex(0x16161A);

/// The painter's id of the active layer.
fn active_id(s: &State) -> Option<u32> {
    s.sheet.tracks.get(s.active_layer).map(|t| t.layer)
}

/// Over the canvas: the slices (while the card's open) and the active tilemap's grid.
pub fn overlay(f: &mut Frame, card: Rect, inner: Rect, s: &State) {
    if s.playing || s.home.shown {
        return;
    }
    let v = s.view;
    let to = |x: f32, y: f32| v.to_screen(inner, x, y);
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let outline = |f: &mut Frame, r: [f32; 4], c: [f32; 4], dash: bool| {
        let (x0, y0, x1, y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
        let pts = [to(x0, y0), to(x1, y0), to(x1, y1), to(x0, y1)];
        for k in 0..4 {
            crate::shell::scenes_ui::line(f, pts[k], pts[(k + 1) % 4], 1.5, c, dash, clip);
        }
    };
    if s.sprite.open {
        for sl in &s.sprite.slices {
            let r = sl.rect.map(|x| x as f32);
            outline(f, r, alpha(SLICE, 0.9), false);
            if let Some(n) = sl.nine {
                outline(
                    f,
                    [
                        r[0] + n[0] as f32,
                        r[1] + n[1] as f32,
                        n[2] as f32,
                        n[3] as f32,
                    ],
                    alpha(SLICE, 0.6),
                    true,
                );
            }
            let l = f.lay_out(&sl.name, &Style::body(12.0, SLICE).weight(700), None);
            let (lx, ly) = to(r[0], r[1]);
            if card.contains(lx + 1.0, ly - l.height) {
                f.put_text(&l, lx, ly - l.height - 4.0);
            }
        }
    }
    // the tilemap's grid (only when its cells are big enough on screen to see)
    let Some(m) = active_id(s).and_then(|id| s.sprite.maps.iter().find(|m| m.layer == id)) else {
        return;
    };
    if (m.tw as f32 * v.zoom) < 6.0 || m.cols * m.rows > 128 * 128 {
        return;
    }
    let (w, h) = ((m.cols * m.tw) as f32, (m.rows * m.th) as f32);
    let c = alpha(GRID, 0.22);
    for k in 0..=m.cols {
        let x = (k * m.tw) as f32;
        crate::shell::scenes_ui::line(f, to(x, 0.0), to(x, h), 1.0, c, false, clip);
    }
    for k in 0..=m.rows {
        let y = (k * m.th) as f32;
        crate::shell::scenes_ui::line(f, to(0.0, y), to(w, y), 1.0, c, false, clip);
    }
}

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if !s.sprite.open {
        return;
    }
    let th = f.theme();
    let ch = th.control_height;
    // (the canvas-first interface: in the room its corners leave)
    let card = crate::shell::corners::clear_of(card);
    let h = kit::card_h(f, "window/Game sprite", 500.0);
    let y = kit::card_top(f, card).min(f.window().bottom() - 8.0 - h);
    let rect = Rect::new(card.right() - W - 16.0, y, W, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let mut acts: Vec<String> = Vec::new();
    let mut renamed = false;
    let active = active_id(s);
    let map = active.and_then(|id| s.sprite.maps.iter().position(|m| m.layer == id));
    let frames = s.frames.max(1);
    let range = s.sheet.loop_range.unwrap_or((s.frame, s.frame));
    let has_sel = s.tooling.selection.is_some();
    let sp = &mut s.sprite;
    let closed = kit::card(f, "window/Game sprite", rect, "Game sprite", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        crate::shell::panel::column(f, 8.0, |f| {
            let r = f.alloc(0.0, 74.0);
            let mut tab = sp.tab.min(2);
            if kit::icon_choices(
                f,
                "sprite/tab",
                Rect::new(r.x, r.y, iw, 74.0),
                &[
                    ("M4 4h8l6 6-8 8-6-6z", "Tags"),
                    ("M4 4h16v16H4z M12 4v16 M4 12h16", "Slices"),
                    (
                        "M4 4h7v7H4z M13 4h7v7h-7z M4 13h7v7H4z M13 13h7v7h-7z",
                        "Tiles",
                    ),
                ],
                &mut tab,
            ) {
                sp.tab = tab;
            }
            let note = |f: &mut Frame, text: &str| {
                let l = f.lay_out(text, &Style::body(12.5, kit::subtle()), Some(iw));
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
            };
            match tab {
                0 => {
                    note(
                        f,
                        "Each tag is an animation in the sprite sheet: a name over a range of frames, played forward, in reverse or ping-pong. They show on the timeline's ruler.",
                    );
                    for (i, tag) in sp.tags.iter_mut().enumerate() {
                        f.row(ch, |f| {
                            let before = tag.name.clone();
                            f.text_field(
                                &format!("sprite/tag-name-{i}"),
                                &mut tag.name,
                                "Name",
                                150.0,
                            );
                            renamed |= tag.name != before;
                            let l = f.lay_out(
                                &format!("{}–{}", tag.from + 1, tag.to + 1),
                                &Style::body(12.0, kit::subtle()).weight(600),
                                None,
                            );
                            let r = f.alloc(58.0, ch);
                            f.put_text(&l, r.x, r.y + (ch - l.height) / 2.0);
                            let r = f.alloc(190.0, ch);
                            let mut d = tag.dir as usize;
                            if kit::choices(
                                f,
                                &format!("sprite/tag-dir-{i}"),
                                Rect::new(r.x, r.y + (ch - 32.0) / 2.0, r.w, 32.0),
                                &["→", "←", "↔"],
                                &mut d,
                            ) {
                                acts.push(format!("{PREFIX}tag-dir {i} {d}"));
                            }
                            if f.button(&format!("sprite/tag-del-{i}"), "✕", Kind::Ghost)
                                .clicked
                            {
                                acts.push(format!("{PREFIX}tag-del {i}"));
                            }
                        });
                    }
                    let label = if range.0 == range.1 {
                        format!("Add a tag on frame {}", range.0 + 1)
                    } else {
                        format!("Add a tag on frames {}–{}", range.0 + 1, range.1 + 1)
                    };
                    if f.button("sprite/tag-add", &label, Kind::Secondary).clicked {
                        acts.push(format!(
                            "{PREFIX}tag {} {}",
                            range.0.min(frames - 1),
                            range.1.min(frames - 1)
                        ));
                    }
                    note(
                        f,
                        "Set the timeline's in and out points first to tag a range.",
                    );
                }
                1 => {
                    note(
                        f,
                        "A slice is a named box: a hit box, a button. A 9-slice one has a middle that stretches, its corners staying the same.",
                    );
                    for (i, sl) in sp.slices.iter_mut().enumerate() {
                        f.row(ch, |f| {
                            let before = sl.name.clone();
                            f.text_field(
                                &format!("sprite/slice-name-{i}"),
                                &mut sl.name,
                                "Name",
                                150.0,
                            );
                            renamed |= sl.name != before;
                            let [x, y, w, h] = sl.rect;
                            let l = f.lay_out(
                                &format!("{x}, {y} · {w} × {h}"),
                                &Style::body(12.0, kit::subtle()).weight(600),
                                None,
                            );
                            let r = f.alloc(130.0, ch);
                            f.put_text(&l, r.x, r.y + (ch - l.height) / 2.0);
                            let mut nine = sl.nine.is_some();
                            let r = f.alloc(110.0, ch);
                            let lb =
                                f.lay_out("9-slice", &Style::body(12.0, t.ink).weight(600), None);
                            f.put_text(&lb, r.x, r.y + (ch - lb.height) / 2.0);
                            if kit::switch(
                                f,
                                &format!("sprite/nine-{i}"),
                                Rect::new(r.x + 56.0, r.y + (ch - 32.0) / 2.0, 52.0, 32.0),
                                &mut nine,
                            ) {
                                // (on: the middle third each way)
                                let (l, tp) = (w / 3, h / 3);
                                acts.push(if nine {
                                    format!("{PREFIX}nine {i} {l} {tp} {l} {tp}")
                                } else {
                                    format!("{PREFIX}nine {i} 0 0 0 0")
                                });
                            }
                            if f.button(&format!("sprite/slice-del-{i}"), "✕", Kind::Ghost)
                                .clicked
                            {
                                acts.push(format!("{PREFIX}slice-del {i}"));
                            }
                        });
                    }
                    let label = if has_sel {
                        "Add a slice: the selection's box"
                    } else {
                        "Add a slice: the whole canvas"
                    };
                    if f.button("sprite/slice-add", label, Kind::Secondary).clicked {
                        acts.push(format!("{PREFIX}slice"));
                    }
                }
                _ => match map.and_then(|i| sp.maps.get(i)) {
                    None => {
                        note(
                            f,
                            "A tilemap layer is painted with tiles on a grid. Paint a cell with the pixel pencil to make a tile; editing a tile changes every cell that uses it. New tilemap layer:",
                        );
                        f.row(ch, |f| {
                            for size in TILE_SIZES {
                                if f.button(
                                    &format!("sprite/tilemap-{size}"),
                                    &format!("{size} px"),
                                    Kind::Secondary,
                                )
                                .clicked
                                {
                                    acts.push(format!("{PREFIX}tilemap {size}"));
                                }
                            }
                        });
                    }
                    Some(m) => {
                        let picked = sp.tile.min(m.tiles.len().saturating_sub(1) as u32);
                        note(
                            f,
                            &if m.tiles.is_empty() {
                                format!(
                                    "{} × {} tiles, {} × {} cells. Paint a cell with the pixel pencil (pixel art on) to make the first tile.",
                                    m.tw, m.th, m.cols, m.rows
                                )
                            } else {
                                format!(
                                    "{} tiles. Tile {} is used {} time{}. Click a tile, turn on Place tiles, and click or drag on the canvas.",
                                    m.tiles.len(),
                                    picked + 1,
                                    m.uses(picked),
                                    if m.uses(picked) == 1 { "" } else { "s" }
                                )
                            },
                        );
                        // the tileset: each tile, the picked one ringed
                        let size = 40.0;
                        let per = ((iw + 6.0) / (size + 6.0)).floor().max(1.0) as usize;
                        let rows = m.tiles.len().div_ceil(per).clamp(1, 4);
                        let area = f.alloc(0.0, rows as f32 * (size + 6.0));
                        for (k, tile) in m.tiles.iter().enumerate().take(per * 4) {
                            let r = Rect::new(
                                area.x + (k % per) as f32 * (size + 6.0),
                                area.y + (k / per) as f32 * (size + 6.0),
                                size,
                                size,
                            );
                            f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(t.ink, 0.06)).radius(6.0));
                            f.picture(&format!("sprite/tile/{k}"), m.tw, m.th, tile, r);
                            let name = format!("sprite/tile-{k}");
                            let res = f.interact(krayumi_ui::ui::id(&name), r);
                            f.describe(
                                &name,
                                krayumi_ui::a11y::Role::Button,
                                &format!("Tile {}", k + 1),
                            );
                            if res.clicked {
                                acts.push(format!("{PREFIX}tile {k}"));
                            }
                            if k as u32 == picked {
                                f.put(
                                    Quad::rect(
                                        r.x - 2.0,
                                        r.y - 2.0,
                                        r.w + 4.0,
                                        r.h + 4.0,
                                        [0.0; 4],
                                    )
                                    .radius(8.0)
                                    .border(2.0, t.coral),
                                );
                            }
                        }
                        f.row(ch, |f| {
                            let lb = f.lay_out(
                                "Place tiles",
                                &Style::body(13.0, t.ink).weight(700),
                                None,
                            );
                            let r = f.alloc(lb.width + 8.0, ch);
                            f.put_text(&lb, r.x, r.y + (ch - lb.height) / 2.0);
                            let r = f.alloc(56.0, ch);
                            let mut on = sp.placing;
                            if kit::switch(
                                f,
                                "sprite/place",
                                Rect::new(r.x, r.y + (ch - 32.0) / 2.0, 52.0, 32.0),
                                &mut on,
                            ) {
                                acts.push(if on { PLACE_ON } else { PLACE_OFF }.to_string());
                            }
                            let fx = if sp.flags & FLIP_X != 0 {
                                Kind::Primary
                            } else {
                                Kind::Secondary
                            };
                            if f.button("sprite/flip-x", "Flip ↔", fx).clicked {
                                acts.push(format!("{PREFIX}flip x"));
                            }
                            let fy = if sp.flags & FLIP_Y != 0 {
                                Kind::Primary
                            } else {
                                Kind::Secondary
                            };
                            if f.button("sprite/flip-y", "Flip ↕", fy).clicked {
                                acts.push(format!("{PREFIX}flip y"));
                            }
                            if m.tw == m.th
                                && f.button("sprite/turn", "Turn ↻", Kind::Secondary).clicked
                            {
                                acts.push(format!("{PREFIX}flip turn"));
                            }
                        });
                    }
                },
            }
        });
        if kit::footer(f, &[("sprite/close", "Done", Kind::Primary)]).is_some() {
            acts.push(CLOSE.into());
        }
    });
    for t in &mut s.sprite.tags {
        t.name = t.name.chars().take(60).collect();
    }
    for sl in &mut s.sprite.slices {
        sl.name = sl.name.chars().take(60).collect();
    }
    if renamed {
        s.project.unsaved = true;
    }
    if closed || (f.escape_pressed() && acts.is_empty()) {
        acts.push(CLOSE.into());
    }
    s.actions.extend(acts.into_iter().map(Action::Other));
}
