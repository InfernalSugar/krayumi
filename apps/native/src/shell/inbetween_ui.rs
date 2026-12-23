//! The In-betweens card (S8-T02, S8-T05): the keys it goes between, on ones or twos, the
//! spacing (the key's timing chart or an ease), Make; then the review strip: each
//! in-between's picture and how far along it is, Accept, earlier / later, Redo; Accept all;
//! Check with the coach.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::inbetween::{ACCEPT, CLOSE, MAKE, PREFIX};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 584.0;
/// What it holds under its title: the spacing, the review strip and the buttons.
const BODY_H: f32 = 26.0 + 40.0 + 44.0 + 22.0 + 200.0 + 16.0 + 36.0;
/// The spacings offered (id, name): the key's own chart first.
const EASES: [(&str, &str); 5] = [
    ("chart", "Key's chart"),
    ("even", "Even"),
    ("in", "Ease in"),
    ("out", "Ease out"),
    ("inout", "In and out"),
];

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.inbetween.clone() else {
        return;
    };
    let h = kit::card_h(f, "window/In-betweens", BODY_H + 100.0);
    let r = Rect::new(
        canvas.x + 16.0,
        kit::card_y(f, canvas, h, 16.0),
        W.min(canvas.w - 32.0).max(360.0),
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let frame_now = s.frame;
    let closed = kit::card(f, "window/In-betweens", r, "In-betweens", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let body = f.alloc(iw, BODY_H);
        let x = body.x;
        let mut y = body.y;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        put(f, &ui.note, 12.0, kit::subtle(), 600, x, y);
        y += 26.0;
        // the spacing and ones or twos
        let names: Vec<&str> = EASES.iter().map(|e| e.1).collect();
        let mut ei = EASES.iter().position(|e| e.0 == ui.ease).unwrap_or(4);
        if kit::choices(
            f,
            "inbetween/ease",
            Rect::new(x, y, iw, 32.0),
            &names,
            &mut ei,
        ) {
            acts.push(format!("{PREFIX}ease {}", EASES[ei].0));
        }
        y += 40.0;
        put(f, "On twos", 12.0, t.ink, 600, x, y + 6.0);
        let mut twos = ui.twos;
        if kit::switch(
            f,
            "inbetween/twos",
            Rect::new(x + 70.0, y, 52.0, 28.0),
            &mut twos,
        ) {
            acts.push(format!("{PREFIX}twos {}", if twos { "on" } else { "off" }));
        }
        if kit::pill(
            f,
            "inbetween/make",
            Rect::new(x + iw - 150.0, y - 2.0, 150.0, 34.0),
            if ui.items.is_empty() {
                "Make in-betweens"
            } else {
                "Make again"
            },
            Kind::Primary,
            ui.a.1 != 0,
        ) {
            acts.push(MAKE.into());
        }
        y += 44.0;
        // the review strip
        put(f, "Review", 14.0, t.ink, 800, x, y);
        y += 22.0;
        let cell_w = 104.0;
        let cell_h = 200.0;
        let fits = ((iw + 8.0) / (cell_w + 8.0)).floor().max(1.0) as usize;
        if ui.items.is_empty() {
            put(
                f,
                "Make them, then accept each one, move it nearer a key, or put it back where the chart says.",
                12.0,
                kit::subtle(),
                500,
                x,
                y,
            );
        }
        // (the strip starts at the in-between on show, so a long one scrolls with the playhead)
        let first = ui
            .items
            .iter()
            .position(|it| it.frame >= frame_now)
            .unwrap_or(0)
            .min(ui.items.len().saturating_sub(fits));
        for (k, it) in ui.items.iter().enumerate().skip(first).take(fits) {
            let cx = x + (k - first) as f32 * (cell_w + 8.0);
            let cell = Rect::new(cx, y, cell_w, cell_h);
            let on = it.frame == frame_now;
            f.put(
                Quad::rect(cell.x, cell.y, cell.w, cell.h, kit::well())
                    .radius(12.0)
                    .border(if on { 2.0 } else { 0.0 }, t.coral),
            );
            let pic = Rect::new(cell.x + 4.0, cell.y + 4.0, cell.w - 8.0, 72.0);
            if let Some((tw, th, px)) = &it.thumb {
                let kk = (pic.w / *tw as f32).min(pic.h / *th as f32);
                let (dw, dh) = (*tw as f32 * kk, *th as f32 * kk);
                f.picture(
                    &format!("inbetween/thumb/{}/{}", it.drawing, (it.t * 1000.0) as i32),
                    *tw,
                    *th,
                    px,
                    Rect::new(
                        pic.x + (pic.w - dw) / 2.0,
                        pic.y + (pic.h - dh) / 2.0,
                        dw,
                        dh,
                    ),
                );
            }
            let go = f.interact(id(&format!("inbetween/go/{k}")), pic);
            f.name_rect(&format!("inbetween/go/{k}"), pic);
            if go.clicked {
                acts.push(format!("{PREFIX}go {k}"));
            }
            put(
                f,
                &format!("Frame {} · {}%", it.frame + 1, (it.t * 100.0).round()),
                11.0,
                t.ink,
                700,
                cell.x + 6.0,
                cell.y + 80.0,
            );
            let bx = cell.x + 4.0;
            let bw = cell.w - 8.0;
            if it.accepted {
                put(
                    f,
                    "✓ Accepted",
                    11.0,
                    t.coral,
                    800,
                    cell.x + 6.0,
                    cell.y + 104.0,
                );
            } else {
                if kit::pill(
                    f,
                    &format!("inbetween/accept/{k}"),
                    Rect::new(bx, cell.y + 100.0, bw, 28.0),
                    "Accept",
                    Kind::Secondary,
                    !ui.lines,
                ) {
                    acts.push(format!("{ACCEPT}{k}"));
                }
                let half = (bw - 4.0) / 2.0;
                if kit::pill(
                    f,
                    &format!("inbetween/earlier/{k}"),
                    Rect::new(bx, cell.y + 132.0, half, 28.0),
                    "◀",
                    Kind::Secondary,
                    it.t > 0.0,
                ) {
                    acts.push(format!("{PREFIX}earlier {k}"));
                }
                if kit::pill(
                    f,
                    &format!("inbetween/later/{k}"),
                    Rect::new(bx + half + 4.0, cell.y + 132.0, half, 28.0),
                    "▶",
                    Kind::Secondary,
                    it.t < 1.0,
                ) {
                    acts.push(format!("{PREFIX}later {k}"));
                }
                if kit::pill(
                    f,
                    &format!("inbetween/redo/{k}"),
                    Rect::new(bx, cell.y + 164.0, bw, 28.0),
                    "Redo",
                    Kind::Ghost,
                    (it.t - it.chart_t).abs() > 1e-4,
                ) {
                    acts.push(format!("{PREFIX}redo {k}"));
                }
            }
        }
        // the foot
        let fy = body.bottom() - 36.0;
        if kit::pill(
            f,
            "inbetween/accept-all",
            Rect::new(x, fy, 110.0, 36.0),
            "Accept all",
            Kind::Secondary,
            !ui.lines && ui.items.iter().any(|it| !it.accepted),
        ) {
            acts.push(format!("{ACCEPT}all"));
        }
        if kit::pill(
            f,
            "inbetween/coach",
            Rect::new(x + 118.0, fy, 170.0, 36.0),
            "Check with the coach",
            Kind::Ghost,
            !ui.items.is_empty(),
        ) {
            acts.push(format!("{PREFIX}coach"));
        }
        if kit::pill(
            f,
            "inbetween/close",
            Rect::new(x + iw - 90.0, fy, 90.0, 36.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    if closed || f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
