//! The Camera moves card (S9-T05): presets that lay a move on the cut's camera (pans,
//! zooms, trucks, across a wide background, the storyboard's arrow), its keys on a strip
//! (one picked by clicking it, moved, zoomed, eased or deleted), whether a zoom is a lens's
//! or a truck, and the multiplane: each layer's distance from the camera.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::camera::{CLOSE, DEPTH, DEPTHS, PREFIX, PRESET, PRESETS, board_preset};
use crate::shell::engine::motion::depth_of;
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 500.0;
const H: f32 = 660.0;
/// The eases, as the card names them.
const EASES: [(&str, &str); 5] = [
    ("linear", "Even"),
    ("in", "Ease in"),
    ("out", "Ease out"),
    ("inout", "In and out"),
    ("hold", "Hold"),
];

/// The nearest distance offered to `d` (an index into [`DEPTHS`]).
fn depth_at(d: f32) -> usize {
    DEPTHS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1.0 - d).abs().total_cmp(&(b.1.0 - d).abs()))
        .map_or(1, |(i, _)| i)
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.camera_ui.clone() else {
        return;
    };
    let cut = (s.cuts.scene, s.cuts.cut);
    let keys = s.cuts.open_cut().camera_keys.clone();
    let lens = s.cuts.open_cut().lens;
    let cut_name = s.cuts.open_cut().name.clone();
    let board = board_preset(s, cut);
    let frames = s.frames.max(1);
    // (bottom left of the canvas; on a short canvas, from its top down, over the timeline)
    let r = Rect::new(
        canvas.x + 16.0,
        (canvas.bottom() - H - 16.0).max(canvas.y + 8.0),
        W,
        H,
    );
    let mut acts: Vec<String> = Vec::new();
    let picked = ui
        .key
        .filter(|i| *i < keys.len())
        .or_else(|| keys.iter().position(|k| k.frame == s.frame));
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Camera moves", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        put(f, "Camera moves", 18.0, t.ink, 800, x, y);
        y += 28.0;
        put(
            f,
            &format!("{cut_name}: the camera moves between keys; Play to see it."),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 24.0;
        // the presets, three a row
        let bw = (iw - 16.0) / 3.0;
        for (i, (pid, name, _)) in PRESETS.iter().enumerate() {
            let (col, row) = (i % 3, i / 3);
            if kit::pill(
                f,
                &format!("camera/preset-{pid}"),
                Rect::new(x + col as f32 * (bw + 8.0), y + row as f32 * 38.0, bw, 32.0),
                name,
                Kind::Secondary,
                true,
            ) {
                acts.push(format!("{PRESET}{pid}"));
            }
        }
        y += 3.0 * 38.0;
        if kit::pill(
            f,
            "camera/preset-board",
            Rect::new(x, y, 200.0, 32.0),
            "As the storyboard shows",
            Kind::Ghost,
            board.is_some(),
        ) {
            acts.push(format!("{PRESET}board"));
        }
        let mut lens_on = lens;
        put(f, "Zoom as a lens", 12.0, t.ink, 600, x + 230.0, y + 8.0);
        if kit::switch(
            f,
            "camera/lens",
            Rect::new(x + iw - 52.0, y + 2.0, 52.0, 28.0),
            &mut lens_on,
        ) {
            acts.push(format!(
                "{PREFIX}lens {}",
                if lens_on { "on" } else { "off" }
            ));
        }
        y += 42.0;
        // the keys: a strip over the cut's frames
        put(
            f,
            &if keys.is_empty() {
                "No camera keys on this cut yet: pick a preset, or Key here.".to_string()
            } else {
                format!("{} keys · click one to change it", keys.len())
            },
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 20.0;
        let gr = Rect::new(x, y, iw, 40.0);
        f.put(Quad::rect(gr.x, gr.y, gr.w, gr.h, kit::well()).radius(10.0));
        let fx = |fr: u32| gr.x + 8.0 + (gr.w - 16.0) * fr as f32 / (frames.max(2) - 1) as f32;
        let mid = gr.y + gr.h / 2.0;
        for w in keys.windows(2) {
            f.put(Quad::segment(
                (fx(w[0].frame), mid),
                (fx(w[1].frame), mid),
                2.0,
                t.coral,
            ));
        }
        f.put(Quad::rect(
            fx(s.frame) - 0.5,
            gr.y + 4.0,
            1.0,
            gr.h - 8.0,
            alpha(t.ink, 0.5),
        ));
        for (i, k) in keys.iter().enumerate() {
            let on = picked == Some(i);
            let rad = if on { 6.0 } else { 4.0 };
            let c = if on { t.ink } else { t.coral };
            f.put(Quad::rect(fx(k.frame) - rad, mid - rad, rad * 2.0, rad * 2.0, c).radius(rad));
        }
        let res = f.interact(id("camera/keys"), gr);
        f.name_rect("camera/keys", gr);
        if res.clicked && !keys.is_empty() {
            let p = f.pointer();
            let near = keys
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    (fx(a.1.frame) - p.x)
                        .abs()
                        .total_cmp(&(fx(b.1.frame) - p.x).abs())
                })
                .map(|(i, _)| i);
            if let Some(i) = near {
                acts.push(format!("{PREFIX}pick {i}"));
            }
        }
        y += 48.0;
        // the key picked (or one made on this frame): moved, zoomed, eased
        let label = match picked.and_then(|i| keys.get(i)) {
            Some(k) => format!("Key on frame {}", k.frame + 1),
            None => format!("Frame {} (a key is made)", s.frame + 1),
        };
        put(f, &label, 12.0, t.ink, 700, x, y + 9.0);
        let small =
            |f: &mut Frame, i: usize, key: &str, text: &str, act: String| -> Option<String> {
                kit::pill(
                    f,
                    &format!("camera/{key}"),
                    Rect::new(x + 190.0 + i as f32 * 34.0, y, 30.0, 32.0),
                    text,
                    Kind::Secondary,
                    true,
                )
                .then_some(act)
            };
        let moves = [
            ("left", "←", "-0.05 0"),
            ("right", "→", "0.05 0"),
            ("up", "↑", "0 -0.05"),
            ("down", "↓", "0 0.05"),
        ];
        for (i, (n, l, by)) in moves.iter().enumerate() {
            if let Some(a) = small(
                f,
                i,
                &format!("nudge-{n}"),
                l,
                format!("{PREFIX}nudge {by}"),
            ) {
                acts.push(a);
            }
        }
        if let Some(a) = small(f, 4, "zoom-in", "+", format!("{PREFIX}zoom 0.9")) {
            acts.push(a);
        }
        if let Some(a) = small(f, 5, "zoom-out", "−", format!("{PREFIX}zoom 1.1")) {
            acts.push(a);
        }
        y += 40.0;
        let names: Vec<&str> = EASES.iter().map(|e| e.1).collect();
        let mut ei = picked
            .and_then(|i| keys.get(i))
            .and_then(|k| EASES.iter().position(|e| e.0 == k.ease))
            .unwrap_or(3);
        if kit::choices(f, "camera/ease", Rect::new(x, y, iw, 32.0), &names, &mut ei) {
            acts.push(format!("{PREFIX}ease {}", EASES[ei].0));
        }
        y += 40.0;
        if kit::pill(
            f,
            "camera/key-here",
            Rect::new(x, y, 110.0, 32.0),
            "Key here",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{PREFIX}key"));
        }
        if kit::pill(
            f,
            "camera/delete",
            Rect::new(x + 120.0, y, 100.0, 32.0),
            "Delete key",
            Kind::Ghost,
            picked.is_some(),
        ) {
            acts.push(format!("{PREFIX}delete key"));
        }
        y += 44.0;
        // the multiplane: each layer's distance
        put(f, "Multiplane", 14.0, t.ink, 800, x, y);
        y += 22.0;
        put(
            f,
            "Far layers move less than the camera, near ones more.",
            11.0,
            kit::subtle(),
            500,
            x,
            y,
        );
        y += 20.0;
        let rows: Vec<(u32, String)> = s
            .sheet
            .tracks
            .iter()
            .zip(&s.layers)
            .filter(|(tr, _)| tr.layer != 0)
            .map(|(tr, l)| (tr.layer, l.name.clone()))
            .rev()
            .collect();
        let room = ((r.bottom() - 84.0 - y) / 36.0).max(1.0) as usize;
        let first = ui.scroll.min(rows.len().saturating_sub(room));
        for (lid, name) in rows.iter().skip(first).take(room) {
            let d = depth_of(s, *lid);
            let di = depth_at(d);
            put(f, name, 12.0, t.ink, 700, x, y + 8.0);
            if kit::pill(
                f,
                &format!("camera/depth-near/{lid}"),
                Rect::new(x + 190.0, y, 30.0, 30.0),
                "−",
                Kind::Secondary,
                di > 0,
            ) {
                acts.push(format!("{DEPTH}{lid} {}", DEPTHS[di.saturating_sub(1)].0));
            }
            put(
                f,
                &format!("{} · {}", DEPTHS[di].1, d),
                11.0,
                t.ink,
                600,
                x + 228.0,
                y + 8.0,
            );
            if kit::pill(
                f,
                &format!("camera/depth-far/{lid}"),
                Rect::new(x + iw - 30.0, y, 30.0, 30.0),
                "+",
                Kind::Secondary,
                di + 1 < DEPTHS.len(),
            ) {
                acts.push(format!(
                    "{DEPTH}{lid} {}",
                    DEPTHS[(di + 1).min(DEPTHS.len() - 1)].0
                ));
            }
            y += 36.0;
        }
        if rows.len() > room {
            let lr = Rect::new(x, y, iw, 20.0);
            if f.interact(id("camera/more-layers"), lr).clicked {
                acts.push(format!(
                    "{PREFIX}scroll {}",
                    if first + room >= rows.len() {
                        0
                    } else {
                        first + room
                    }
                ));
            }
            put(
                f,
                &format!(
                    "Layers {}–{} of {} · click for more",
                    first + 1,
                    (first + room).min(rows.len()),
                    rows.len()
                ),
                11.0,
                kit::subtle(),
                600,
                x,
                y + 2.0,
            );
        }
        if kit::pill(
            f,
            "camera/clear",
            Rect::new(
                r.right() - 18.0 - 210.0,
                r.bottom() - 16.0 - 34.0,
                110.0,
                34.0,
            ),
            "Clear moves",
            Kind::Ghost,
            !keys.is_empty(),
        ) {
            acts.push(format!("{PREFIX}clear"));
        }
        if kit::pill(
            f,
            "camera/close",
            Rect::new(
                r.right() - 18.0 - 90.0,
                r.bottom() - 16.0 - 34.0,
                90.0,
                34.0,
            ),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
