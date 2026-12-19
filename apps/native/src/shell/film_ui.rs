//! The Film dialog, as the current app's `FilmDialog`: a timelapse of the drawing being made
//! (about how long) or this frame drawn live (how fast, full or half size); MP4, WebM or GIF;
//! its progress and Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::film::FORMATS;
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 480.0;

pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut ui) = s.film.clone() else {
        return;
    };
    let busy = ui.progress.is_some();
    let h = 410.0;
    let r = Rect::new(
        win.x + (win.w - W) / 2.0,
        win.y + (win.h - h).max(0.0) / 2.0,
        W,
        h,
    );
    let mut act = None;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/A film of the drawing", r);
        f.put(Quad::rect(r.x, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14)).radius(22.0).shadow(18.0));
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(22.0).border(1.0, t.line));
        f.column_in(r.inset(20.0), 12.0, |f| {
            f.heading("A film of the drawing");
            let mut k = ui.kind;
            if f.tabs("film/kind", &["Timelapse", "Drawn live"], &mut k).changed && !busy {
                ui.kind = k;
            }
            if ui.kind == 0 {
                kit::text(
                    f,
                    &format!(
                        "{} pictures, taken after every change, played over about {} s; the finished picture at the end.",
                        ui.pictures,
                        ui.seconds.round()
                    ),
                    13.0,
                    kit::subtle(),
                    500,
                );
                let mut v = ui.seconds;
                if f.slider("film/seconds", &mut v, 5.0, 60.0, W - 40.0).changed && !busy {
                    ui.seconds = v.round();
                }
            } else {
                kit::text(
                    f,
                    &format!(
                        "This frame's {} strokes drawn again ({:.0} s as drawn), then a dissolve into the finished frame.",
                        ui.strokes, ui.drawn_seconds
                    ),
                    13.0,
                    kit::subtle(),
                    500,
                );
                let speeds = [1.0, 2.0, 4.0, 8.0];
                let mut i = speeds.iter().position(|x| *x == ui.speed).unwrap_or(1);
                if f.tabs("film/speed", &["As drawn", "2× faster", "4×", "8×"], &mut i).changed && !busy {
                    ui.speed = speeds[i];
                }
                let mut half = usize::from(ui.half);
                if f.tabs("film/size", &["Full size", "Half size"], &mut half).changed && !busy {
                    ui.half = half == 1;
                }
            }
            let names: Vec<&str> = FORMATS.iter().map(|x| x.0).collect();
            let mut fm = ui.format;
            if f.tabs("film/format", &names, &mut fm).changed && !busy {
                ui.format = fm;
            }
            if let Some((a, b)) = ui.progress {
                let pr = f.alloc(0.0, 8.0);
                let k = a as f32 / b.max(1) as f32;
                f.put(Quad::rect(pr.x, pr.y, W - 40.0, 8.0, alpha(t.ink, 0.1)).radius(4.0));
                f.put(Quad::rect(pr.x, pr.y, (W - 40.0) * k.clamp(0.0, 1.0), 8.0, t.coral).radius(4.0));
            }
            if !ui.note.is_empty() {
                kit::text(f, &ui.note, 13.0, t.coral, 600);
            }
            f.row(10.0, |f| {
                if busy {
                    if f.button("film/cancel", "Cancel", Kind::Secondary).clicked {
                        act = Some("Film: cancel");
                    }
                } else {
                    if f.button("film/make", "Make the film…", Kind::Primary).clicked {
                        act = Some("Film: make");
                    }
                    if f.button("film/close", "Close", Kind::Secondary).clicked || crate::shell::kit::esc(f) {
                        act = Some("Film: close");
                    }
                }
            });
        });
    });
    if s.film.is_some() {
        s.film = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
