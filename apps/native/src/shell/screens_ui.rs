//! Export for screens (#403): what's exported, the sizes, the size the canvas is drawn at,
//! the format, Export…, and what the last export did.

use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::screens::{CLOSE, DO, FORMATS, SCALES, WHAT};
use crate::shell::kit;
use crate::state::{Action, State};

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    if !s.screens.open {
        return;
    }
    let w = 520.0;
    let h = kit::card_h(f, "window/Export for screens", 460.0);
    let r = Rect::new(
        win.x + (win.w - w) / 2.0,
        kit::card_centre_y(f, win, h),
        w,
        h,
    );
    let mut g = s.screens.clone();
    let boards = !s.artboards.is_empty();
    let mut act: Option<String> = None;
    let closed = kit::card(
        f,
        "window/Export for screens",
        r,
        "Export for screens",
        |f| {
            let t = f.theme();
            kit::text(
                f,
                "The picture at several sizes in one go, for apps and web pages: name.png, name@2x.png, name@3x.png.",
                13.0,
                kit::subtle(),
                500,
            );
            // what: artboards only when there are some
            let names: Vec<&str> = if boards {
                WHAT.to_vec()
            } else {
                vec![WHAT[0], WHAT[2]]
            };
            let mut at = if boards {
                g.what
            } else if g.what == 2 {
                1
            } else {
                0
            };
            if f.tabs("screens/what", &names, &mut at).changed {
                g.what = if boards {
                    at
                } else if at == 1 {
                    2
                } else {
                    0
                };
            }
            kit::text(f, "Sizes", 13.0, t.ink, 600);
            f.row(32.0, |f| {
                for (i, k) in SCALES.iter().enumerate() {
                    f.toggle(
                        &format!("screens/size-{k}"),
                        &format!("{k}×"),
                        &mut g.scales[i],
                    );
                }
            });
            kit::text(f, "The canvas is drawn at", 13.0, t.ink, 600);
            let labels: Vec<String> = SCALES.iter().map(|k| format!("{k}×")).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let mut c = g.canvas.min(SCALES.len() - 1);
            if f.tabs("screens/canvas", &labels, &mut c).changed {
                g.canvas = c;
            }
            let fmts: Vec<&str> = FORMATS.iter().map(|x| x.0).collect();
            let mut fm = g.format.min(FORMATS.len() - 1);
            if f.tabs("screens/format", &fmts, &mut fm).changed {
                g.format = fm;
            }
            if !g.note.is_empty() {
                kit::text(f, &g.note, 12.0, kit::subtle(), 600);
            }
            match kit::footer(
                f,
                &[
                    ("screens/export", "Export…", Kind::Primary),
                    ("screens/close", "Close", Kind::Secondary),
                ],
            ) {
                Some(0) => act = Some(DO.into()),
                Some(_) => act = Some(CLOSE.into()),
                None => {}
            }
        },
    );
    if closed || kit::esc(f) {
        act = Some(CLOSE.into());
    }
    s.screens = g;
    if let Some(a) = act {
        s.actions.push(Action::Other(a));
    }
}
