//! Branches on screen (S15-T06): the Branches tab of File › Versions…, and the Compare
//! window. The engine does the work ([`crate::shell::engine::branches`]); this asks for it
//! with `Branches: …` actions.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::shell::engine::branches::{self, BranchesUi, CompareUi, Stands};
use crate::shell::engine::frames::sheet::Thumb;
use crate::state::{Action, State};

/// The Branches tab, inside the Versions window: what it asks for, if anything.
pub fn tab(f: &mut Frame, b: &mut BranchesUi) -> Option<String> {
    let t = f.theme();
    let mut ask = None;
    kit::text(
        f,
        &format!(
            "You're on {}. A branch is a whole version of the project that splits off here: \
             try another direction, switch between them, compare them and take the best \
             parts. Branches are saved in the project's file and share its pixels, so each \
             costs only what's different.",
            b.current
        ),
        13.0,
        kit::subtle(),
        500,
    );
    let w = f.remaining().w;
    f.row(f.theme().control_height, |f| {
        f.text_field(
            "dialog/branches/name",
            &mut b.new_name,
            "Name (optional)",
            (w - 230.0).max(120.0),
        );
        f.then_right();
        if f.button("dialog/branches/new", "New branch from here", Kind::Primary)
            .clicked
        {
            ask = Some(format!("Branches: new {}", b.new_name.trim()));
            b.new_name.clear();
        }
    });
    if !b.new_name.trim().is_empty()
        && kit::button(
            f,
            "dialog/branches/rename",
            &format!("Rename {} to {}", b.current, b.new_name.trim()),
            Kind::Ghost,
            true,
        )
    {
        ask = Some(format!("Branches: rename {}", b.new_name.trim()));
        b.new_name.clear();
    }
    if b.others.is_empty() {
        kit::text(
            f,
            "No other branches yet. New branch from here keeps the project as it is now \
             as \"Main\", and you go on in the new branch.",
            14.0,
            t.ink,
            600,
        );
        return ask;
    }
    kit::text(f, "Other branches", 15.0, t.ink, 700);
    for (i, (id, name, made)) in b.others.clone().iter().enumerate() {
        let row = f.alloc(0.0, 52.0);
        f.put(Quad::rect(row.x, row.y, row.w, row.h - 6.0, kit::well()).radius(12.0));
        kit::put_line(
            f,
            name,
            row.x + 14.0,
            row.y + 6.0,
            15.0,
            t.ink,
            700,
            Some(row.w * 0.4),
        );
        let when = if *made == 0 {
            "the start".to_string()
        } else {
            branches::made_text(*made)
        };
        kit::put_line(
            f,
            &format!("made {when}"),
            row.x + 14.0,
            row.y + 26.0,
            12.0,
            kit::subtle(),
            500,
            None,
        );
        let mut x = row.right() - 8.0;
        for (label, what, kind) in [
            ("Delete", "delete", Kind::Ghost),
            ("Compare", "compare", Kind::Secondary),
            ("Switch", "switch", Kind::Secondary),
        ] {
            let pw = kit::pill_width(f, label);
            x -= pw;
            if kit::pill(
                f,
                &format!("dialog/branches/{i}/{what}"),
                Rect::new(x, row.y + 5.0, pw, 36.0),
                label,
                kind,
                true,
            ) {
                ask = Some(format!("Branches: {what} {id}"));
            }
            x -= 6.0;
        }
    }
    ask
}

const COMPARE_SIZE: (f32, f32) = (1060.0, 760.0);

/// The Compare window, while there's a comparison.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut c) = s.branches.compare.clone() else {
        return;
    };
    let mut open = true;
    let mut was = s.dialogs.compare_was;
    let current = s.branches.current.clone();
    let mut asks: Vec<String> = Vec::new();
    kit::modal(
        f,
        "dialog/compare",
        &mut open,
        &mut was,
        win,
        COMPARE_SIZE,
        &format!("Compare {current} and {}", c.name),
        |f| body(f, &mut c, &current, &mut asks),
    );
    s.dialogs.compare_was = was;
    if !open {
        asks.push("Branches: uncompare".into());
    } else if let Some(now) = s.branches.compare.as_mut() {
        now.mode = c.mode;
        now.split = c.split;
        now.marks = c.marks;
    }
    for a in asks {
        s.actions.push(Action::Other(a));
    }
}

fn body(f: &mut Frame, c: &mut CompareUi, current: &str, asks: &mut Vec<String>) {
    let t = f.theme();
    let full = f.remaining();
    let side_w = 300.0;
    let pic_w = full.w - side_w - 20.0;
    f.row(t.control_height, |f| {
        f.tabs_within(
            "dialog/compare/mode",
            &["Side by side", "Slider"],
            &mut c.mode,
            220.0,
        );
        f.then_right();
        f.toggle("dialog/compare/marks", "Mark differences", &mut c.marks);
    });
    let pct = (c.differs * 100.0).round();
    kit::text(
        f,
        &if c.diff.is_none() {
            "The canvases are different sizes: compared as pictures only.".to_string()
        } else if pct == 0.0 && c.differs > 0.0 {
            "They differ in a few pixels.".to_string()
        } else {
            format!("{pct} % of the picture differs.")
        },
        13.0,
        kit::subtle(),
        500,
    );
    let area = f.alloc(0.0, (full.bottom() - f.remaining().y).max(200.0));
    let pics = Rect::new(area.x, area.y, pic_w, area.h - 60.0);
    let side = Rect::new(area.x + pic_w + 20.0, area.y, side_w, area.h);
    let round = c.round;
    let here_label = format!("{current} (open)");
    if c.mode == 0 {
        let half = (pics.w - 12.0) / 2.0;
        let a = Rect::new(pics.x, pics.y + 22.0, half, pics.h - 22.0);
        let b = Rect::new(pics.x + half + 12.0, pics.y + 22.0, half, pics.h - 22.0);
        kit::put_line(f, &here_label, a.x, pics.y, 13.0, t.ink, 700, Some(half));
        kit::put_line(f, &c.name, b.x, pics.y, 13.0, t.ink, 700, Some(half));
        let ra = picture(f, &format!("compare/here/{round}"), c.here.as_ref(), a);
        let rb = picture(f, &format!("compare/there/{round}"), c.there.as_ref(), b);
        if c.marks {
            picture_in(f, &format!("compare/diff/{round}"), c.diff.as_ref(), ra);
            picture_in(f, &format!("compare/diff/{round}"), c.diff.as_ref(), rb);
        }
    } else {
        let r = Rect::new(pics.x, pics.y + 22.0, pics.w, pics.h - 22.0 - 40.0);
        kit::put_line(f, &here_label, r.x, pics.y, 13.0, t.ink, 700, None);
        let nl = f.lay_out(
            &c.name,
            &krayumi_ui::text::Style::body(13.0, t.ink).weight(700),
            None,
        );
        f.put_text(&nl, r.right() - nl.width, pics.y);
        let fit = picture(f, &format!("compare/there/{round}"), c.there.as_ref(), r);
        // this branch on the left of the split, the other on the right
        let start = f.here();
        picture_in(f, &format!("compare/here/{round}"), c.here.as_ref(), fit);
        let cut = Rect::new(fit.x, fit.y, fit.w * c.split, fit.h);
        f.clip_from(start, cut);
        if c.marks {
            picture_in(f, &format!("compare/diff/{round}"), c.diff.as_ref(), fit);
        }
        let x = fit.x + fit.w * c.split;
        f.put(Quad::rect(x - 1.5, fit.y, 3.0, fit.h, t.coral));
        let sl = Rect::new(r.x, r.bottom() + 8.0, r.w, 28.0);
        let mut v = c.split;
        f.row_in(sl, 0.0, |f| {
            if f.slider("dialog/compare/split", &mut v, 0.0, 1.0, sl.w)
                .changed
            {
                c.split = v;
            }
        });
    }
    // under the pictures: what Merge would do
    let note = merge_note(c);
    kit::put_line(
        f,
        &note,
        pics.x,
        area.bottom() - 52.0,
        13.0,
        kit::subtle(),
        500,
        Some(pics.w),
    );
    let bw = 200.0;
    if kit::pill(
        f,
        "dialog/compare/merge",
        Rect::new(pics.x, area.bottom() - 34.0, bw, 34.0),
        "Merge into this branch",
        Kind::Primary,
        !c.merge.is_empty(),
    ) {
        asks.push("Branches: merge".into());
    }
    let any = c
        .layers
        .iter()
        .any(|(_, st)| matches!(st, Stands::Changed | Stands::OnlyThere));
    if kit::pill(
        f,
        "dialog/compare/take-frame",
        Rect::new(pics.x + bw + 10.0, area.bottom() - 34.0, 240.0, 34.0),
        "Take every layer that differs",
        Kind::Secondary,
        any,
    ) {
        asks.push("Branches: take-frame".into());
    }
    // the layers, and Take for those that differ
    kit::put_line(f, "Layers", side.x, side.y, 15.0, t.ink, 700, None);
    let mut y = side.y + 26.0;
    let row_h = 40.0;
    let start = f.here();
    for (i, (name, st)) in c.layers.iter().enumerate() {
        if y + row_h > side.bottom() {
            break;
        }
        let r = Rect::new(side.x, y, side.w, row_h - 4.0);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(10.0));
        let (word, colour) = match st {
            Stands::Same => ("same", kit::subtle()),
            Stands::Changed => ("changed", t.coral),
            Stands::OnlyHere => ("only here", kit::subtle()),
            Stands::OnlyThere => ("only there", t.coral),
        };
        kit::put_line(
            f,
            name,
            r.x + 10.0,
            r.y + 4.0,
            13.0,
            t.ink,
            600,
            Some(r.w - 100.0),
        );
        kit::put_line(f, word, r.x + 10.0, r.y + 20.0, 11.0, colour, 600, None);
        if matches!(st, Stands::Changed | Stands::OnlyThere) {
            let pw = kit::pill_width(f, "Take");
            if kit::pill(
                f,
                &format!("dialog/compare/take/{i}"),
                Rect::new(r.right() - pw - 4.0, r.y + 3.0, pw, r.h - 6.0),
                "Take",
                Kind::Secondary,
                true,
            ) {
                asks.push(format!("Branches: take {name}"));
            }
        }
        y += row_h;
    }
    f.clip_from(start, side);
    let _ = alpha(t.ink, 1.0);
}

/// What Merge would do, in words.
fn merge_note(c: &CompareUi) -> String {
    match (c.merge.is_empty(), c.clash.is_empty()) {
        (true, true) => format!(
            "Merge: nothing to bring, only this branch changed since {} split off.",
            c.name
        ),
        (true, false) => format!(
            "Merge: both changed {}, so nothing comes on its own. Take a layer to bring it.",
            c.clash.join(", ")
        ),
        (false, true) => format!("Merge brings {} from {}.", c.merge.join(", "), c.name),
        (false, false) => format!(
            "Merge brings {}; both changed {} (kept as yours).",
            c.merge.join(", "),
            c.clash.join(", ")
        ),
    }
}

/// A picture fitted in `r` on white (see-through parts show on the paper). Where it went.
fn picture(f: &mut Frame, key: &str, p: Option<&Thumb>, r: Rect) -> Rect {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, kit::well()).radius(10.0));
    let Some(p) = p else {
        return r;
    };
    let at = fitted(p, r);
    f.put(Quad::rect(at.x, at.y, at.w, at.h, t.card));
    f.picture_kept(key, p.w, p.h, &p.px, at);
    at
}

/// A picture laid exactly over `at`.
fn picture_in(f: &mut Frame, key: &str, p: Option<&Thumb>, at: Rect) {
    if let Some(p) = p {
        f.picture_kept(key, p.w, p.h, &p.px, at);
    }
}

fn fitted(p: &Thumb, r: Rect) -> Rect {
    let (w, h) = (p.w.max(1) as f32, p.h.max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    let (dw, dh) = (w * k, h * k);
    Rect::new(r.x + (r.w - dw) / 2.0, r.y + (r.h - dh) / 2.0, dw, dh)
}
