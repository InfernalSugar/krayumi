//! The Drawing library window (beside the canvas): each set with its drawings as small
//! pictures. A click puts one on the frame shown (linked), Shift+click puts a copy, a
//! right-click takes it out of the set. Add this drawing (to the set picked, or a new set
//! named as typed), Export the set as a pack, Import a pack, Delete a set. S23-T05: the
//! rig animations saved from Bones are listed too.

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::library::{self, ADD, CLOSE, DELETE, EXPORT, IMPORT, REMOVE, USE};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 400.0;
const CELL: f32 = 64.0;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if s.home.shown || !s.library_ui.open {
        return;
    }
    let sets = library::sets(s);
    let r = Rect::new(
        card.right() - W - 16.0,
        kit::card_top(f, card),
        W,
        kit::card_room(f).min(820.0),
    );
    let mut acts: Vec<String> = Vec::new();
    let mut name = s.library_ui.name.clone();
    let mut pick = s.library_ui.set;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Drawing library", r);
        crate::shell::kit::card_seen(r);
        f.put(Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14)).radius(28.0).shadow(18.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(28.0).border(1.0, t.line));
        let inner = r.inset(18.0);
        let l = f.lay_out("Drawing library", &Style::display(22.0, t.ink).weight(800), None);
        f.put_text(&l, inner.x, inner.y + 4.0);
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::close_button(f, "library/close", cr) || crate::shell::kit::esc(f) {
            acts.push(CLOSE.into());
        }
        f.describe("library/close", Role::Button, "Close the drawing library");
        let mut y = inner.y + 44.0;
        // add this frame's drawing: to the set picked, or a new one
        let into = pick.filter(|i| *i < s.library.len());
        let label = match into {
            Some(i) => format!("Add this drawing to “{}”", s.library[i].name),
            None => "Add this drawing to a new set".to_string(),
        };
        let aw = kit::pill_width(f, &label).min(inner.w);
        if kit::pill(f, "library/add", Rect::new(inner.x, y, aw, 36.0), &label, Kind::Primary, true) {
            acts.push(match into {
                Some(i) => format!("{ADD}{i}"),
                None => format!("{ADD}new {}", name.trim()),
            });
            name.clear();
        }
        y += 44.0;
        f.column_in(Rect::new(inner.x, y, inner.w, 40.0), 0.0, |f| {
            f.text_field("library/name", &mut name, "A new set's name (hands, blinks…)", inner.w - 8.0);
        });
        y += 46.0;
        let nw = kit::pill_width(f, "New set");
        if kit::pill(f, "library/new", Rect::new(inner.x, y, nw, 32.0), "New set", Kind::Secondary, true) {
            pick = None;
        }
        let iw = kit::pill_width(f, "Import a pack…");
        if kit::pill(f, "library/import", Rect::new(inner.x + nw + 8.0, y, iw, 32.0), "Import a pack…", Kind::Ghost, true) {
            acts.push(IMPORT.into());
        }
        y += 38.0;
        // (a rig animation saved in another project: S23-T05 follow-up)
        let mw = kit::pill_width(f, "Import an animation…").min(inner.w);
        if kit::pill(f, "library/cycle-import", Rect::new(inner.x, y, mw, 32.0), "Import an animation…", Kind::Ghost, true) {
            acts.push(library::IMPORT_MOVE.into());
        }
        y += 42.0;
        let help = "Click: use on this frame (linked: fixing it fixes every use). Shift+click: a copy. Right-click: out of the set.";
        let hl = f.lay_out(help, &Style::body(11.0, kit::subtle()).weight(500), Some(inner.w));
        f.put_text(&hl, inner.x, y);
        y += hl.height + 10.0;
        // the sets
        let body = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(40.0));
        let key = "library/body/height";
        let content = f.value(key, body.h).max(body.h);
        let mut measured = content;
        let shift = f.mods().shift;
        f.column_in(body, 0.0, |f| {
            f.scroll_area("library/body", body.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let mut y = top;
                let x = body.x;
                let w = body.w - 12.0;
                if sets.is_empty() {
                    let l = f.lay_out(
                        "No sets yet. Draw a hand, a mouth or an eye, then Add this drawing.",
                        &Style::body(13.0, kit::subtle()).weight(500),
                        Some(w),
                    );
                    f.put_text(&l, x, y);
                    y += l.height;
                }
                for (si, (set, mouth)) in sets.iter().enumerate() {
                    let picked = pick == Some(si) && !mouth;
                    let hr = Rect::new(x, y, w, 30.0);
                    let hname = format!("library/set/{si}");
                    let res = f.interact(id(&hname), hr);
                    f.describe(&hname, Role::Button, &format!("Pick the set {}", set.name));
                    if picked || res.hovered {
                        f.put(Quad::rect(hr.x - 4.0, hr.y, hr.w + 8.0, hr.h, alpha(t.coral, if picked { 0.14 } else { 0.06 })).radius(8.0));
                    }
                    let l = f.lay_out(&format!("{} · {}", set.name, set.items.len()), &Style::body(14.0, t.ink).weight(800), Some(w - 150.0));
                    f.put_text(&l, x, y + (30.0 - l.height) / 2.0);
                    if res.clicked && !mouth {
                        pick = Some(si);
                    }
                    // export; delete (the library's own sets)
                    let ew = kit::pill_width(f, "Export…") - 10.0;
                    let er = Rect::new(hr.right() - ew - if *mouth { 0.0 } else { 74.0 }, y + 1.0, ew, 28.0);
                    if kit::pill(f, &format!("library/export/{si}"), er, "Export…", Kind::Ghost, true) {
                        acts.push(format!("{EXPORT}{si}"));
                    }
                    if !mouth {
                        let dr = Rect::new(hr.right() - 70.0, y + 1.0, 70.0, 28.0);
                        if kit::pill(f, &format!("library/delete/{si}"), dr, "Delete", Kind::Ghost, true) {
                            acts.push(format!("{DELETE}{si}"));
                        }
                    }
                    y += 36.0;
                    // its drawings
                    let per = ((w + 8.0) / (CELL + 8.0)).floor().max(1.0) as usize;
                    for (k, (label, d)) in set.items.iter().enumerate() {
                        let (cx, cy) = (x + (k % per) as f32 * (CELL + 8.0), y + (k / per) as f32 * (CELL + 24.0));
                        let c = Rect::new(cx, cy, CELL, CELL);
                        let iname = format!("library/item/{si}/{k}");
                        let res = f.interact(id(&iname), Rect::new(cx, cy, CELL, CELL + 18.0));
                        f.describe(&iname, Role::Button, &format!("Use {label} from {} on this frame", set.name));
                        f.put(Quad::rect(c.x, c.y, c.w, c.h, [1.0, 1.0, 1.0, 1.0]).radius(8.0).border(if res.hovered { 2.0 } else { 1.0 }, if res.hovered { t.coral } else { t.line }));
                        if let Some(th) = s.sheet.thumbs.get(d) {
                            let kk = (CELL - 6.0) / th.w.max(th.h) as f32;
                            let (tw, tht) = (th.w as f32 * kk, th.h as f32 * kk);
                            f.picture(&format!("library/thumb/{d}"), th.w, th.h, &th.px, Rect::new(c.x + (CELL - tw) / 2.0, c.y + (CELL - tht) / 2.0, tw, tht));
                        }
                        let ll = f.lay_out(label, &Style::body(11.0, t.ink).weight(600), Some(CELL));
                        f.put_text(&ll, cx, cy + CELL + 2.0);
                        if res.hovered {
                            f.tooltip(id(&iname), "Click: linked · Shift+click: a copy · Right-click: out of the set", c);
                        }
                        if res.clicked {
                            acts.push(if shift { format!("{USE}copy {si} {k}") } else { format!("{USE}{si} {k}") });
                        }
                        if res.context && !mouth {
                            acts.push(format!("{REMOVE}{si} {k}"));
                        }
                    }
                    let rows = set.items.len().div_ceil(per);
                    y += rows as f32 * (CELL + 24.0) + 12.0;
                }
                // the rig animations saved from Bones (S23-T05)
                if !s.cycles.is_empty() {
                    let l = f.lay_out("Saved animations · put them on a rig in Bones › Pose", &Style::body(12.0, kit::subtle()).weight(700), Some(w));
                    f.put_text(&l, x, y + 4.0);
                    y += l.height + 12.0;
                    for (ci, c) in s.cycles.iter().enumerate() {
                        let l = f.lay_out(&format!("{} · {} frames · {} bones", c.name, c.frames.len(), c.bones.len()), &Style::body(14.0, t.ink).weight(700), Some(w - 170.0));
                        f.put_text(&l, x, y + (30.0 - l.height) / 2.0);
                        let ew = kit::pill_width(f, "Export…") - 10.0;
                        let er = Rect::new(x + w - 74.0 - ew, y + 1.0, ew, 28.0);
                        if kit::pill(f, &format!("library/cycle-export/{ci}"), er, "Export…", Kind::Ghost, true) {
                            acts.push(format!("{}{ci}", library::EXPORT_MOVE));
                        }
                        f.describe(&format!("library/cycle-export/{ci}"), Role::Button, &format!("Save the animation {} to use in other projects", c.name));
                        let dr = Rect::new(x + w - 70.0, y + 1.0, 70.0, 28.0);
                        if kit::pill(f, &format!("library/cycle-delete/{ci}"), dr, "Delete", Kind::Ghost, true) {
                            acts.push(format!("{}{ci}", crate::shell::engine::bones::CYCLE_DELETE));
                        }
                        f.describe(&format!("library/cycle-delete/{ci}"), Role::Button, &format!("Delete the saved animation {}", c.name));
                        y += 36.0;
                    }
                }
                let _ = f.alloc(0.0, (y - top).max(0.0));
                measured = y - top + 12.0;
            });
        });
        f.set_value(key, measured);
    });
    s.library_ui.name = name;
    s.library_ui.set = pick;
    s.actions.extend(acts.into_iter().map(Action::Other));
}
