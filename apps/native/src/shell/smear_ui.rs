//! The Smear and motion blur card (S8-T04): the style (smear, multiples, motion blur), how
//! far back it reaches, how many copies, Make (for the frame on show).

use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::smear::{CLOSE, MAKE, PREFIX, STYLES};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 460.0;
const H: f32 = 330.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.smear.clone() else {
        return;
    };
    let h = kit::card_h(f, "window/Smear and motion blur", H);
    let r = Rect::new(
        (canvas.right() - W - 16.0).max(canvas.x + 8.0),
        kit::card_y(f, canvas, h, 16.0),
        W,
        h,
    );
    let frame = s.frame;
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(
        f,
        "window/Smear and motion blur",
        r,
        "Smear and motion blur",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                &format!(
                    "Frame {}: drawn behind it, from how it moved since the drawing before.",
                    frame + 1
                ),
                12.0,
                kit::subtle(),
                600,
            );
            let iw = f.remaining().w;
            let copies = ui.style == "multiples";
            let noted = !ui.note.is_empty();
            let body = f.alloc(
                iw,
                40.0 + 24.0
                    + 32.0
                    + if copies { 38.0 } else { 0.0 }
                    + if noted { 36.0 } else { 0.0 },
            );
            let x = body.x;
            let mut y = body.y;
            let put =
                |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
                    let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
                    f.put_text(&l, x, y);
                };
            let names: Vec<&str> = STYLES.iter().map(|x| x.1).collect();
            let mut si = STYLES.iter().position(|x| x.0 == ui.style).unwrap_or(0);
            if kit::choices(f, "smear/style", Rect::new(x, y, iw, 34.0), &names, &mut si) {
                acts.push(format!("{PREFIX}style {}", STYLES[si].0));
            }
            y += 40.0;
            put(f, STYLES[si].2, 11.0, kit::subtle(), 500, x, y);
            y += 24.0;
            let stepper = |f: &mut Frame,
                           y: f32,
                           key: &str,
                           label: &str,
                           value: String,
                           less: Option<String>,
                           more: Option<String>|
             -> Option<String> {
                let mut out = None;
                put(f, label, 13.0, t.ink, 700, x, y + 8.0);
                if kit::pill(
                    f,
                    &format!("smear/{key}-less"),
                    Rect::new(x + 170.0, y, 30.0, 30.0),
                    "−",
                    Kind::Secondary,
                    less.is_some(),
                ) {
                    out = less.clone();
                }
                put(f, &value, 12.0, t.ink, 700, x + 210.0, y + 8.0);
                if kit::pill(
                    f,
                    &format!("smear/{key}-more"),
                    Rect::new(x + 320.0, y, 30.0, 30.0),
                    "+",
                    Kind::Secondary,
                    more.is_some(),
                ) {
                    out = more.clone();
                }
                out
            };
            let n = (ui.strength * 10.0).round() as i32;
            if let Some(a) = stepper(
                f,
                y,
                "strength",
                "Reaches back",
                if n >= 10 {
                    "All the way".to_string()
                } else {
                    format!("{} %", n * 10)
                },
                (n > 1).then(|| format!("{PREFIX}strength {}", (n - 1) as f32 / 10.0)),
                (n < 10).then(|| format!("{PREFIX}strength {}", (n + 1) as f32 / 10.0)),
            ) {
                acts.push(a);
            }
            y += 38.0;
            if copies {
                if let Some(a) = stepper(
                    f,
                    y,
                    "copies",
                    "Copies",
                    format!("{}", ui.copies),
                    (ui.copies > 1).then(|| format!("{PREFIX}copies {}", ui.copies - 1)),
                    (ui.copies < 8).then(|| format!("{PREFIX}copies {}", ui.copies + 1)),
                ) {
                    acts.push(a);
                }
                y += 38.0;
            }
            if noted {
                put(f, &ui.note, 11.0, kit::subtle(), 600, x, y);
            }
            match kit::footer(
                f,
                &[
                    ("smear/make", "Make", Kind::Primary),
                    ("smear/close", "Close", Kind::Secondary),
                ],
            ) {
                Some(0) => acts.push(MAKE.into()),
                Some(_) => acts.push(CLOSE.into()),
                None => {}
            }
        },
    );
    if closed || f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
