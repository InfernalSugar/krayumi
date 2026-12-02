//! The composition creator (the current app's `CompositionCreator`): a guide of one's own
//! made of elements (a grid, ratio lines, lines, diagonals, a spiral, a frame, a circle),
//! each solid or dashed, in one colour and opacity, started empty or from a built-in guide;
//! saved to "My compositions" and used, or written to a `.ppcomp.json` file to share. My
//! compositions can be brought in from such files ([`import`]).

use std::sync::{Arc, Mutex};

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind as BKind, Rect};

use super::dialog::{self, Ask, Asked};
use super::engine::tools::compose::{
    self as cp, Def, Element, KINDS, Kind, PRESETS, RATIOS, def_lines,
};
use super::kit;
use crate::state::State;

/// The creator's state while it's up (in [`State::composer`]), and a file dialog asked
/// (exporting the guide, or importing guides into My compositions).
#[derive(Debug, Clone, Default)]
pub struct Composer {
    pub open: bool,
    was: bool,
    pub def: Option<Def>,
    /// the element being changed
    pub at: usize,
    pub note: String,
    asked: Option<(bool, Arc<Mutex<Asked>>)>,
}

/// My compositions, read from Settings.
pub fn mine(s: &State) -> Vec<Def> {
    s.settings
        .my_compositions
        .iter()
        .filter_map(cp::read_def)
        .filter(|d| !d.id.is_empty())
        .collect()
}

/// A guide saved to My compositions (a new one gets an id; one with an id is replaced in
/// its place). Returns it.
pub fn save(s: &mut State, mut d: Def) -> Def {
    let list = mine(s);
    if d.id.is_empty() {
        d.id = cp::new_id(&list.iter().map(|x| x.id.clone()).collect::<Vec<_>>());
    }
    let v = cp::write_def(&d, true);
    match list.iter().position(|x| x.id == d.id) {
        Some(i) => {
            let at = s
                .settings
                .my_compositions
                .iter()
                .position(|x| cp::read_def(x).is_some_and(|y| y.id == list[i].id))
                .unwrap_or(i);
            s.settings.my_compositions[at] = v;
        }
        None => s.settings.my_compositions.push(v),
    }
    d
}

/// Takes a guide out of My compositions.
pub fn delete(s: &mut State, id: &str) {
    s.settings
        .my_compositions
        .retain(|x| cp::read_def(x).is_none_or(|d| d.id != id));
}

/// A guide of one's own put on the canvas, not flipped (as the current app's `useOwn`: a
/// guide started from a flipped built-in one has its flips in its elements already).
pub fn use_def(s: &mut State, d: &Def) {
    let c = &mut s.tooling.guides.composition;
    c.preset = "custom".into();
    c.custom = Some(cp::write_def(d, true));
    c.flip_x = false;
    c.flip_y = false;
}

/// Opens the creator: on the guide of one's own in use (to change it), or a new one started
/// from the built-in guide in use (empty for none).
pub fn open(s: &mut State) {
    let c = &s.tooling.guides.composition;
    let aspect = s.view.doc_w as f32 / s.view.doc_h.max(1) as f32;
    let def = match c.custom.as_ref().and_then(cp::read_def) {
        Some(d) if c.preset == "custom" => d,
        _ => Def {
            id: String::new(),
            name: "My composition".into(),
            color: cp::DEFAULT_COLOR.into(),
            opacity: cp::DEFAULT_OPACITY,
            elements: cp::preset_elements(&c.preset, aspect, c.flip_x, c.flip_y),
        },
    };
    s.composer = Composer {
        open: true,
        def: Some(def),
        ..Default::default()
    };
}

/// Bring guides in from a `.ppcomp.json` file (the file dialog asked).
pub fn import(s: &mut State) {
    let a = dialog::ask(Ask {
        title: "Composition guides to import".into(),
        save: false,
        name: None,
        filters: vec![(
            "Composition guides".into(),
            vec![format!("*{}", cp::FILE_EXT), "*.json".into()],
        )],
    });
    s.composer.asked = Some((false, Arc::new(Mutex::new(a))));
}

/// Guides from a file's text into My compositions: how many, and a note.
pub fn import_text(s: &mut State, text: &str) -> (usize, String) {
    let defs = cp::read_file(text);
    let n = defs.len();
    let mut last = None;
    for d in defs {
        last = Some(save(s, d));
    }
    if let Some(d) = last {
        use_def(s, &d);
    }
    let note = if n == 0 {
        "That file couldn't be read as a composition guide.".to_string()
    } else {
        format!(
            "{n} composition{} added to My compositions.",
            if n == 1 { "" } else { "s" }
        )
    };
    (n, note)
}

/// The file dialog's answer, when it comes: the guide written, or the guides read in.
pub fn poll(f: &mut Frame, s: &mut State) {
    let Some((export, a)) = s.composer.asked.clone() else {
        return;
    };
    f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
    let Some(answer) = a.lock().ok().and_then(|a| a.answer()) else {
        return;
    };
    s.composer.asked = None;
    let Some(path) = answer else {
        return;
    };
    if export {
        let Some(d) = s.composer.def.clone() else {
            return;
        };
        let mut path = path;
        if !path.to_string_lossy().ends_with(".json") {
            path = std::path::PathBuf::from(format!("{}{}", path.to_string_lossy(), cp::FILE_EXT));
        }
        s.composer.note = match std::fs::write(&path, cp::file_text(&[d])) {
            Ok(()) => format!(
                "Written to {}",
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            ),
            Err(e) => format!("Couldn't write it: {e}"),
        };
    } else {
        let text = std::fs::metadata(&path)
            .ok()
            .filter(|m| m.len() <= cp::MAX_FILE)
            .and_then(|_| std::fs::read_to_string(&path).ok())
            .unwrap_or_default();
        let (_, note) = import_text(s, &text);
        s.composer.note = note;
    }
}

type Seg2 = ((f32, f32), (f32, f32));

/// A polyline's pieces.
fn segments(pts: &[(f32, f32)]) -> Vec<Seg2> {
    pts.windows(2).map(|w| (w[0], w[1])).collect()
}

/// A polyline dashed: `dash` on, `dash` off, the pattern carried on round its corners (a
/// dashed circle, frame or spiral dashed all along, as the canvas draws it).
fn dashes(pts: &[(f32, f32)], dash: f32) -> Vec<Seg2> {
    let mut out = Vec::new();
    let mut phase = 0.0f32;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1e-4 {
            continue;
        }
        let at = |t: f32| (a.0 + (b.0 - a.0) * t / len, a.1 + (b.1 - a.1) * t / len);
        let mut t = 0.0;
        while t < len {
            let run = (dash - phase % dash).min(len - t);
            if (phase / dash) as i64 % 2 == 0 {
                out.push((at(t), at(t + run)));
            }
            t += run;
            phase += run;
        }
    }
    out
}

/// The creator, while it's up.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    poll(f, s);
    let Some(mut def) = s.composer.def.take() else {
        return;
    };
    let (mut open, mut was) = (s.composer.open, s.composer.was);
    let mut at = s.composer.at.min(def.elements.len().saturating_sub(1));
    let note = s.composer.note.clone();
    let painting = crate::shell::panel::hex_name(s.colour).to_lowercase();
    let aspect = s.view.doc_w as f32 / s.view.doc_h.max(1) as f32;
    let (mut save_it, mut export) = (false, false);
    let title = if def.id.is_empty() {
        "Make a composition guide"
    } else {
        "Change the composition guide"
    };
    kit::modal(
        f,
        "dialog/composer",
        &mut open,
        &mut was,
        win,
        (980.0, 680.0),
        title,
        |f| {
            let t = f.theme();
            let body = f.alloc(0.0, 520.0);
            // (the list of elements wants the room: the left a little over half)
            let lw = (body.w * 0.52).round();
            let left = Rect::new(body.x, body.y, lw, body.h);
            let right = Rect::new(left.right() + 24.0, body.y, body.w - lw - 24.0, body.h);
            // ---- left: its name, colour, opacity, start from, its elements ----
            f.column_in(left, 8.0, |f| {
                let mut n = def.name.clone();
                if f.text_field("composer/name", &mut n, "Name", lw).changed {
                    def.name = n.chars().take(40).collect();
                }
                f.row(32.0, |f| {
                    let r = f.alloc(lw, 32.0);
                    let mut c = def.color.clone();
                    let mut o: Vec<String> =
                        ["#e8492f", "#3d6bff", "#22a05a", "#8b5cf6", "#16161a"]
                            .iter()
                            .map(|x| x.to_string())
                            .collect();
                    if !o.contains(&painting) {
                        o.push(painting.clone());
                    }
                    if kit::colour_chips(f, "composer/colour", r, &mut c, &o) {
                        def.color = c;
                    }
                });
                let l = f.lay_out(
                    &format!("Opacity {}%", (def.opacity * 100.0).round()),
                    &Style::body(13.0, t.ink).weight(600),
                    None,
                );
                let lr = f.alloc(0.0, l.height);
                f.put_text(&l, lr.x, lr.y);
                let mut op = def.opacity;
                if f.slider("composer/opacity", &mut op, 0.05, 1.0, lw).changed {
                    def.opacity = (op * 20.0).round() / 20.0;
                }
                // start from a built-in guide (its elements in place of these)
                let names: Vec<&str> = std::iter::once("Empty")
                    .chain(PRESETS.iter().map(|p| p.1))
                    .collect();
                let k = f.value("composer/start-at", 0.0) as usize % names.len();
                let l = f.lay_out("Start from", &Style::body(13.0, t.ink).weight(600), None);
                let lr = f.alloc(0.0, l.height);
                f.put_text(&l, lr.x, lr.y);
                let clicked = {
                    let text = format!("{} ›", names[k]);
                    let rr = f.alloc(0.0, 32.0);
                    let r = Rect::new(rr.x, rr.y, kit::pill_width(f, &text), 32.0);
                    kit::pill(f, "composer/start", r, &text, BKind::Secondary, true)
                };
                // (each click: the next built-in guide's elements in place of these)
                if clicked {
                    let next = (k + 1) % names.len();
                    f.set_value("composer/start-at", next as f32);
                    def.elements = if next == 0 {
                        Vec::new()
                    } else {
                        cp::preset_elements(PRESETS[next - 1].0, aspect, false, false)
                    };
                    at = 0;
                }
                // the elements: one added (in two rows, to keep to the column), then the list
                let l = f.lay_out("Elements", &Style::body(13.0, t.ink).weight(700), None);
                let lr = f.alloc(0.0, l.height);
                f.put_text(&l, lr.x, lr.y);
                let mut add = usize::MAX;
                for (row, kinds) in KINDS.chunks(4).enumerate() {
                    let rr = f.alloc(0.0, 32.0);
                    let mut x = rr.x;
                    for (j, (_, n)) in kinds.iter().enumerate() {
                        let i = row * 4 + j;
                        let text = format!("+ {n}");
                        let w = kit::pill_width(f, &text) - 8.0;
                        let r = Rect::new(x, rr.y, w, 32.0);
                        if kit::pill(
                            f,
                            &format!("composer/add/{i}"),
                            r,
                            &text,
                            BKind::Secondary,
                            true,
                        ) {
                            add = i;
                        }
                        x += w + 8.0;
                    }
                }
                if add != usize::MAX && def.elements.len() < cp::MAX_ELEMENTS {
                    def.elements.push(Element::new(KINDS[add].0));
                    at = def.elements.len() - 1;
                }
                // (as many as there are: the list scrolls when they don't all fit); each row
                // its name (cut to its room; the one being changed in coral, the whole row's
                // width), then whether it shows, dashed, and ×
                let mut remove = None;
                let gap = t.gap;
                let content = def.elements.len() as f32 * (34.0 + gap) - gap;
                let h = f.remaining().h.max(34.0);
                f.scroll_area("composer/elements", h, content, |f| {
                    for (i, e) in def.elements.iter_mut().enumerate() {
                        let r = f.alloc(0.0, 34.0);
                        // (from the right: ×, Dashed and its switch, the shown switch)
                        let xr = Rect::new(r.right() - 30.0, r.y + 2.0, 30.0, 30.0);
                        if kit::pill(
                            f,
                            &format!("composer/el/{i}/x"),
                            xr,
                            "×",
                            BKind::Ghost,
                            true,
                        ) {
                            remove = Some(i);
                        }
                        let dl = f.lay_out("Dashed", &Style::body(t.text, t.ink), None);
                        let dx = xr.x - 12.0 - dl.width;
                        f.put_text(&dl, dx, r.y + (r.h - dl.height) / 2.0);
                        let mut d = e.dashed;
                        let dsw = Rect::new(dx - 8.0 - 44.0, r.y, 44.0, r.h);
                        if kit::switch(f, &format!("composer/el/{i}/dashed"), dsw, &mut d) {
                            e.dashed = d;
                        }
                        let mut on = e.on;
                        let osw = Rect::new(dsw.x - 16.0 - 44.0, r.y, 44.0, r.h);
                        if kit::switch(f, &format!("composer/el/{i}/on"), osw, &mut on) {
                            e.on = on;
                        }
                        let nr = Rect::new(r.x, r.y, (osw.x - 12.0 - r.x).max(40.0), r.h);
                        let res = f.interact(krayumi_ui::ui::id(&format!("composer/el/{i}")), nr);
                        let picked = i == at;
                        let (bg, fg) = if picked {
                            (t.coral, t.on_coral)
                        } else if res.hovered {
                            (t.line, t.ink)
                        } else {
                            (alpha(t.line, 0.0), t.ink)
                        };
                        f.put(Quad::rect(nr.x, nr.y, nr.w, nr.h, bg).radius(nr.h / 2.0));
                        let st = Style::body(13.0, fg).weight(600);
                        let (_, l) =
                            crate::shell::header::fit_text(f, &e.label(), &st, nr.w - 28.0);
                        f.put_text(&l, nr.x + 14.0, nr.y + (nr.h - l.height) / 2.0);
                        if res.clicked {
                            at = i;
                        }
                    }
                });
                if let Some(i) = remove {
                    def.elements.remove(i);
                    at = at.min(def.elements.len().saturating_sub(1));
                }
            });
            // ---- right: the preview, and the element being changed ----
            let ph = 260.0f32;
            let pw = (right.w).min(ph * aspect);
            let ph = pw / aspect;
            let pr = Rect::new(right.x + (right.w - pw) / 2.0, right.y, pw, ph);
            f.put(
                Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0; 4])
                    .radius(6.0)
                    .border(1.0, t.line),
            );
            let n = crate::settings::Onion::rgb(&def.color, 0xE8492F);
            let k = |sh: u32| ((n >> sh) & 255) as f32 / 255.0;
            let c = [k(16), k(8), k(0), def.opacity];
            let (solid, dashed) = def_lines(&def, pw, ph);
            let clip = [pr.x, pr.y, pr.right(), pr.bottom()];
            for (lines, d) in [(solid, false), (dashed, true)] {
                for l in lines {
                    let pts: Vec<(f32, f32)> =
                        l.iter().map(|p| (pr.x + p[0], pr.y + p[1])).collect();
                    for (a, b) in if d { dashes(&pts, 5.0) } else { segments(&pts) } {
                        f.put(Quad::segment(a, b, 1.5, c).clip(clip));
                    }
                }
            }
            let er = Rect::new(
                right.x,
                pr.bottom() + 16.0,
                right.w,
                right.bottom() - pr.bottom() - 16.0,
            );
            f.column_in(er, 8.0, |f| {
                let Some(e) = def.elements.get_mut(at) else {
                    kit::text(
                        f,
                        "Add an element on the left.",
                        13.0,
                        alpha(t.ink, 0.6),
                        500,
                    );
                    return;
                };
                let w = er.w.min(360.0);
                let slider =
                    |f: &mut Frame, name: &str, label: &str, v: &mut f32, lo: f32, hi: f32| {
                        let l = f.lay_out(label, &Style::body(13.0, t.ink).weight(600), None);
                        let lr = f.alloc(0.0, l.height);
                        f.put_text(&l, lr.x, lr.y);
                        f.slider(name, v, lo, hi, w).changed
                    };
                match &mut e.kind {
                    Kind::Grid { cols, rows } => {
                        let mut c = *cols as f32;
                        if slider(
                            f,
                            "composer/cols",
                            &format!("Columns: {cols}"),
                            &mut c,
                            1.0,
                            24.0,
                        ) {
                            *cols = c.round() as u32;
                        }
                        let mut r = *rows as f32;
                        if slider(
                            f,
                            "composer/rows",
                            &format!("Rows: {rows}"),
                            &mut r,
                            1.0,
                            24.0,
                        ) {
                            *rows = r.round() as u32;
                        }
                    }
                    Kind::Ratio {
                        ratio,
                        at,
                        from_end,
                        vertical,
                    } => {
                        let names: Vec<&str> = RATIOS.iter().map(|r| r.1).collect();
                        let mut i = RATIOS
                            .iter()
                            .position(|r| r.0 == ratio.as_str())
                            .unwrap_or(0);
                        f.row(36.0, |f| {
                            if f.tabs("composer/ratio", &names, &mut i).changed {
                                *ratio = RATIOS[i].0.into();
                            }
                        });
                        if ratio == "custom" {
                            slider(
                                f,
                                "composer/at",
                                &format!("At {}%", (*at * 100.0).round()),
                                at,
                                0.0,
                                1.0,
                            );
                        }
                        let mut d = usize::from(!*vertical);
                        f.row(36.0, |f| {
                            if f.tabs("composer/dir", &["Up and down", "Across"], &mut d)
                                .changed
                            {
                                *vertical = d == 0;
                            }
                        });
                        let mut s = usize::from(*from_end);
                        let from = if *vertical {
                            ["From the left", "From the right"]
                        } else {
                            ["From the top", "From the bottom"]
                        };
                        f.row(36.0, |f| {
                            if f.tabs("composer/from", &from, &mut s).changed {
                                *from_end = s == 1;
                            }
                        });
                    }
                    Kind::Line { a, b } => {
                        slider(f, "composer/ax", "Start across", &mut a[0], 0.0, 1.0);
                        slider(f, "composer/ay", "Start down", &mut a[1], 0.0, 1.0);
                        slider(f, "composer/bx", "End across", &mut b[0], 0.0, 1.0);
                        slider(f, "composer/by", "End down", &mut b[1], 0.0, 1.0);
                    }
                    Kind::Diagonals { corners, angled } => {
                        f.toggle("composer/corners", "Corner to corner", corners);
                        f.toggle("composer/angled", "45° from each corner", angled);
                    }
                    Kind::Spiral {
                        ratio,
                        flip_x,
                        flip_y,
                    } => {
                        slider(
                            f,
                            "composer/spiral",
                            &format!("Cut {ratio:.3}"),
                            ratio,
                            0.3,
                            0.8,
                        );
                        f.toggle("composer/sfx", "Flip across", flip_x);
                        f.toggle("composer/sfy", "Flip down", flip_y);
                    }
                    Kind::Frame { inset } => {
                        slider(
                            f,
                            "composer/inset",
                            &format!("Inset {}%", inset.round()),
                            inset,
                            0.0,
                            45.0,
                        );
                    }
                    Kind::Ellipse { c, rx, ry, circle } => {
                        f.toggle("composer/circle", "A circle", circle);
                        slider(f, "composer/cx", "Middle across", &mut c[0], 0.0, 1.0);
                        slider(f, "composer/cy", "Middle down", &mut c[1], 0.0, 1.0);
                        slider(
                            f,
                            "composer/rx",
                            if *circle { "Size" } else { "Width" },
                            rx,
                            0.01,
                            1.0,
                        );
                        if !*circle {
                            slider(f, "composer/ry", "Height", ry, 0.01, 1.0);
                        }
                    }
                }
            });
            // ---- save and use it; write it to a file; the note ----
            f.row(44.0, |f| {
                if f.button("composer/export", "Export…", BKind::Ghost).clicked {
                    export = true;
                }
                f.then_right();
                if f.button("composer/save", "Save and use it", BKind::Primary)
                    .clicked
                {
                    save_it = true;
                }
            });
            if !note.is_empty() {
                kit::text(f, &note, 12.0, alpha(t.ink, 0.6), 500);
            }
        },
    );
    s.composer.at = at;
    if save_it {
        let d = save(s, def.clone());
        use_def(s, &d);
        open = false;
    }
    if export {
        let a = dialog::ask(Ask {
            title: "Export the composition guide".into(),
            save: true,
            name: Some(cp::file_name(&def.name)),
            filters: vec![(
                "Composition guide".into(),
                vec![format!("*{}", cp::FILE_EXT)],
            )],
        });
        s.composer.asked = Some((true, Arc::new(Mutex::new(a))));
    }
    s.composer.open = open;
    s.composer.was = was;
    if open || was {
        s.composer.def = Some(def);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_dashes_every_shape_all_along() {
        // a frame (a closed polyline of four sides): dashed on every side, not drawn solid
        let frame = [
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 50.0),
            (0.0, 50.0),
            (0.0, 0.0),
        ];
        let d = dashes(&frame, 5.0);
        let on: f32 = d.iter().map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1)).sum();
        assert!((on - 150.0).abs() < 0.01, "half of 300 drawn: {on}");
        assert!(
            d.iter()
                .all(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1) <= 5.0 + 1e-3)
        );
        // the pattern goes on round a corner: 90 → 95 is one dash, 3 before it and 2 after
        let corner = [(0.0, 0.0), (93.0, 0.0), (93.0, 50.0)];
        let d = dashes(&corner, 5.0);
        let near =
            |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).abs() < 1e-3 && (p.1 - q.1).abs() < 1e-3;
        assert!(
            d.iter()
                .any(|(a, b)| near(*a, (90.0, 0.0)) && near(*b, (93.0, 0.0)))
        );
        assert!(
            d.iter()
                .any(|(a, b)| near(*a, (93.0, 0.0)) && near(*b, (93.0, 2.0)))
        );
        // a circle's many short pieces are dashed too
        let circle: Vec<(f32, f32)> = (0..=72)
            .map(|i| {
                let a = i as f32 / 72.0 * std::f32::consts::TAU;
                (50.0 + 40.0 * a.cos(), 50.0 + 40.0 * a.sin())
            })
            .collect();
        let on: f32 = dashes(&circle, 5.0)
            .iter()
            .map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1))
            .sum();
        let all: f32 = segments(&circle)
            .iter()
            .map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1))
            .sum();
        assert!(on > all * 0.4 && on < all * 0.6, "{on} of {all}");
    }

    #[test]
    fn a_guide_used_from_a_flipped_one_is_not_flipped_twice() {
        let mut s = State::demo();
        let c = &mut s.tooling.guides.composition;
        c.preset = "triangles".into();
        c.flip_x = true;
        // the creator starts from it as it shows: its flips in the elements
        open(&mut s);
        let d = s.composer.def.clone().unwrap();
        let (w, h) = (s.view.doc_w as f32, s.view.doc_h as f32);
        let before = crate::shell::engine::tools::guides::composition_lines(
            &s.tooling.guides.composition,
            w,
            h,
        );
        let d = save(&mut s, d);
        use_def(&mut s, &d);
        let g = &s.tooling.guides.composition;
        assert!(!g.flip_x && !g.flip_y, "used as made");
        let (_, after, _) = crate::shell::engine::tools::guides::custom_lines(g, w, h).unwrap();
        let key = |l: &Vec<[f32; 2]>| {
            let mut v: Vec<i64> = l
                .iter()
                .flat_map(|p| [p[0].round() as i64, p[1].round() as i64])
                .collect();
            if v.len() == 4 && (v[0], v[1]) > (v[2], v[3]) {
                v = vec![v[2], v[3], v[0], v[1]];
            }
            v
        };
        let mut a: Vec<_> = before.iter().map(key).collect();
        let mut b: Vec<_> = after.iter().map(key).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "the same lines on the canvas as before");
    }

    #[test]
    fn my_compositions_are_kept_used_imported_and_deleted() {
        let mut s = State::demo();
        // the creator opened on the guide in use: Thirds, as elements
        s.tooling.guides.composition.preset = "thirds".into();
        open(&mut s);
        let d = s.composer.def.clone().unwrap();
        assert_eq!(d.elements.len(), 1);
        assert!(d.id.is_empty(), "a new one");
        // saved and used
        let saved = save(&mut s, d);
        use_def(&mut s, &saved);
        assert_eq!(mine(&s).len(), 1);
        assert_eq!(s.tooling.guides.composition.preset, "custom");
        // opened again: the same one, to change
        open(&mut s);
        assert_eq!(s.composer.def.as_ref().unwrap().id, saved.id);
        let mut changed = s.composer.def.clone().unwrap();
        changed.name = "Changed".into();
        save(&mut s, changed);
        assert_eq!(mine(&s).len(), 1, "replaced in its place");
        assert_eq!(mine(&s)[0].name, "Changed");
        // a file brings two more, the last used
        let text = cp::file_text(&[saved.clone(), saved.clone()]);
        let (n, note) = import_text(&mut s, &text);
        assert_eq!(n, 2, "{note}");
        assert_eq!(mine(&s).len(), 3);
        let ids: std::collections::HashSet<String> = mine(&s).into_iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), 3, "each its own id");
        assert_eq!(import_text(&mut s, "nonsense").0, 0);
        delete(&mut s, &saved.id);
        assert_eq!(mine(&s).len(), 2);
    }
}
