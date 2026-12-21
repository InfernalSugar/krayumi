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
    let h = kit::card_h(f, "window/A film of the drawing", 420.0);
    let r = Rect::new(
        win.x + (win.w - W) / 2.0,
        win.y + ((win.h - h) / 2.0).max(16.0),
        W,
        h,
    );
    let mut act = None;
    let x = kit::card(
        f,
        "window/A film of the drawing",
        r,
        "A film of the drawing",
        |f| {
            let t = f.theme();
            let iw = f.remaining().w;
            let mut k = ui.kind;
            if kit::labelled_choices(f, "film/kind", "Show", &["Timelapse", "Drawn live"], &mut k)
                && !busy
            {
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
                    14.0,
                    kit::subtle(),
                    500,
                );
                let mut v = ui.seconds;
                let label = format!("{} s", ui.seconds.round());
                if kit::labelled_slider(f, "film/seconds", "Length", &label, &mut v, 5.0, 60.0)
                    && !busy
                {
                    ui.seconds = v.round();
                }
            } else {
                kit::text(
                    f,
                    &format!(
                        "This frame's {} strokes drawn again ({:.0} s as drawn), then a dissolve into the finished frame.",
                        ui.strokes, ui.drawn_seconds
                    ),
                    14.0,
                    kit::subtle(),
                    500,
                );
                let speeds = [1.0, 2.0, 4.0, 8.0];
                let mut i = speeds.iter().position(|x| *x == ui.speed).unwrap_or(1);
                if kit::labelled_choices(
                    f,
                    "film/speed",
                    "Speed",
                    &["As drawn", "2× faster", "4×", "8×"],
                    &mut i,
                ) && !busy
                {
                    ui.speed = speeds[i];
                }
                let mut half = usize::from(ui.half);
                if kit::labelled_choices(
                    f,
                    "film/size",
                    "Size",
                    &["Full size", "Half size"],
                    &mut half,
                ) && !busy
                {
                    ui.half = half == 1;
                }
            }
            let names: Vec<&str> = FORMATS.iter().map(|x| x.0).collect();
            let mut fm = ui.format;
            if kit::labelled_choices(f, "film/format", "Saved as", &names, &mut fm) && !busy {
                ui.format = fm;
            }
            if let Some((a, b)) = ui.progress {
                let pr = f.alloc(0.0, 8.0);
                let k = a as f32 / b.max(1) as f32;
                f.put(Quad::rect(pr.x, pr.y, iw, 8.0, alpha(t.ink, 0.1)).radius(4.0));
                f.put(Quad::rect(pr.x, pr.y, iw * k.clamp(0.0, 1.0), 8.0, t.coral).radius(4.0));
            }
            if !ui.note.is_empty() {
                kit::text(f, &ui.note, 13.0, t.coral, 600);
            }
            if busy {
                if kit::footer(f, &[("film/cancel", "Cancel", Kind::Secondary)]).is_some() {
                    act = Some("Film: cancel");
                }
            } else {
                match kit::footer(
                    f,
                    &[
                        ("film/close", "Close", Kind::Secondary),
                        ("film/make", "Make the film…", Kind::Primary),
                    ],
                ) {
                    Some(0) => act = Some("Film: close"),
                    Some(_) => act = Some("Film: make"),
                    None => {}
                }
            }
        },
    );
    if (x || kit::esc(f)) && !busy {
        act = Some("Film: close");
    }
    if s.film.is_some() {
        s.film = Some(ui);
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}
