//! The debugging tool's overlay (local builds with devtools only; F12): the last frames'
//! times as bars, the slowest recent frame's steps, the stroke being drawn, slow frames and
//! freezes so far, and where the recordings are.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::kit;

pub fn build(f: &mut Frame, canvas: Rect) {
    if !crate::devtools::OVERLAY.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(snap) = krayumi_probe::snapshot() else {
        return;
    };
    let (w, h) = (380.0, 360.0);
    let r = Rect::new(canvas.x + canvas.w - w - 12.0, canvas.y + 12.0, w, h);
    let mut pause = None;
    let mut hide = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Devtools", r);
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, alpha(t.card, 0.94))
                .radius(14.0)
                .border(1.0, t.line),
        );
        // the frames' bars: green under 16.7 ms, amber to the slow line, red past it
        let g = Rect::new(r.x + 14.0, r.y + 40.0, r.w - 28.0, 70.0);
        f.put(Quad::rect(g.x, g.y, g.w, g.h, alpha(t.ink, 0.05)).radius(6.0));
        let n = snap.frames.len().max(1);
        let bw = g.w / 240.0;
        for (i, ms) in snap.frames.iter().enumerate() {
            let x = g.x + g.w - (n - i) as f32 * bw;
            let bh = (ms / 50.0).min(1.0) * g.h;
            let c = if *ms < 16.7 {
                [0.30, 0.72, 0.42, 1.0]
            } else if *ms < 25.0 {
                [0.92, 0.66, 0.20, 1.0]
            } else {
                [0.88, 0.25, 0.22, 1.0]
            };
            f.put(Quad::rect(x, g.y + g.h - bh, bw.max(1.0), bh, c));
        }
        // (the 60 fps line)
        let y60 = g.y + g.h - 16.7 / 50.0 * g.h;
        f.put(Quad::rect(g.x, y60, g.w, 1.0, alpha(t.ink, 0.3)));
        f.column_in(
            Rect::new(r.x + 14.0, r.y + 10.0, r.w - 28.0, r.h - 20.0),
            4.0,
            |f| {
                let last = snap.frames.last().copied().unwrap_or(0.0);
                kit::text(
                    f,
                    &format!(
                        "Devtools · {last:.1} ms · slow {} · freezes {}",
                        snap.slow_frames, snap.freezes
                    ),
                    13.0,
                    t.ink,
                    700,
                );
                f.alloc(0.0, 76.0);
                if let Some((ms, steps)) = &snap.worst {
                    kit::text(
                        f,
                        &format!("Slowest recent frame: {ms:.1} ms"),
                        12.0,
                        t.ink,
                        600,
                    );
                    for (name, ms) in steps.iter().take(4) {
                        kit::text(
                            f,
                            &format!("  {ms:>7.2} ms  {name}"),
                            11.0,
                            kit::subtle(),
                            500,
                        );
                    }
                }
                if let Some(st) = &snap.stroke {
                    kit::text(
                        f,
                        &format!(
                            "{} {} · {} points · a point {:.2} ms, worst {:.2}",
                            if st.live { "Drawing" } else { "Last stroke" },
                            st.brush,
                            st.points,
                            st.mean_ms,
                            st.worst_ms
                        ),
                        11.0,
                        t.ink,
                        500,
                    );
                }
                if let Some((ms, what)) = &snap.longest_freeze {
                    kit::text(
                        f,
                        &format!("Longest freeze {ms:.0} ms in {what}"),
                        11.0,
                        t.ink,
                        500,
                    );
                }
                kit::text(f, &snap.folder, 10.0, kit::subtle(), 400);
                f.row(30.0, |f| {
                    let label = if snap.recording {
                        "Pause recording"
                    } else {
                        "Record"
                    };
                    if f.button("devtools/record", label, Kind::Secondary).clicked {
                        pause = Some(!snap.recording);
                    }
                    if f.button("devtools/hide", "Hide (F12)", Kind::Secondary)
                        .clicked
                    {
                        hide = true;
                    }
                });
            },
        );
    });
    if let Some(on) = pause {
        krayumi_probe::set_recording(on);
    }
    if hide {
        crate::devtools::toggle_overlay();
    }
}
