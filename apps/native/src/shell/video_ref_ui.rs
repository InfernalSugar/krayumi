//! The Reference video card (S23-T15): the video under the drawing, how it looks (show,
//! opacity, tint), which scene frame it starts on, whether exports have it, and its sound
//! onto the timeline. Every change is an action (`engine/video_ref.rs`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::files::PICK_VIDEO_REF;
use crate::shell::engine::video_ref::{CLOSE, HERE, OFFSET, OPACITY, PREFIX, TINT, Tint};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 420.0;
const H: f32 = 420.0;

/// What the card says about the video: being read, read, or why it can't show.
pub fn status(s: &State) -> String {
    let Some(v) = &s.video_ref else {
        return String::new();
    };
    if let Some(e) = &s.video_status.error {
        return e.clone();
    }
    let n = s.video_status.frames;
    let secs = n as f32 / s.fps.max(1) as f32;
    let span = format!(
        "scene frames {}–{}",
        v.offset + 1,
        v.offset + n.max(1) as i64
    );
    if s.video_status.reading {
        format!("Reading… {n} frames so far")
    } else {
        format!("{n} frames ({secs:.1} s) on {span}")
    }
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut card) = s.video_card.clone() else {
        return;
    };
    let Some(v) = s.video_ref.clone() else {
        s.video_card = None;
        return;
    };
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, H, 16.0),
        W,
        H,
    );
    let mut acts: Vec<String> = Vec::new();
    let said = status(s);
    let failed = s.video_status.error.is_some();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Reference video", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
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
            l.height
        };
        put(f, "Reference video", 22.0, t.ink, 800, x, y);
        y += 30.0;
        put(f, &v.name(), 13.0, t.ink, 700, x, y);
        y += 20.0;
        let h = put(
            f,
            &said,
            12.0,
            if failed { t.coral } else { kit::subtle() },
            500,
            x,
            y,
        );
        y += h.max(16.0) + 10.0;
        // show it
        let mut shown = v.shown;
        let tr = Rect::new(x + iw - 52.0, y - 2.0, 52.0, 28.0);
        put(f, "Show it", 13.0, t.ink, 600, x, y + 4.0);
        if kit::switch(f, "video-ref/show", tr, &mut shown) {
            acts.push(format!(
                "{PREFIX}show {}",
                if shown { "on" } else { "off" }
            ));
        }
        y += 38.0;
        // opacity
        put(f, "Opacity", 13.0, t.ink, 600, x, y + 6.0);
        f.row_in(Rect::new(x + 90.0, y, iw - 90.0 - 50.0, 28.0), 0.0, |f| {
            let mut o = v.opacity;
            if f.slider("video-ref/opacity", &mut o, 0.0, 1.0, iw - 140.0).changed {
                acts.push(format!("{OPACITY}{o:.3}"));
            }
        });
        put(
            f,
            &format!("{}%", (v.opacity * 100.0).round()),
            12.0,
            t.ink,
            600,
            x + iw - 40.0,
            y + 6.0,
        );
        y += 38.0;
        // tint
        put(f, "Look", 13.0, t.ink, 600, x, y + 6.0);
        let mut bx = x + 60.0;
        let bw = (iw - 60.0) / Tint::ALL.len() as f32 - 4.0;
        for tint in Tint::ALL {
            if kit::pill(
                f,
                &format!("video-ref/tint/{}", tint.id()),
                Rect::new(bx, y, bw, 30.0),
                tint.label(),
                if v.tint == tint {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{TINT}{}", tint.id()));
            }
            bx += bw + 4.0;
        }
        y += 36.0;
        put(
            f,
            if v.tint == Tint::Colour {
                "Its own colours, as on a light table: your lines stay dark."
            } else {
                "A light table: its darks in the tint, its lights white; your lines stay dark."
            },
            11.0,
            kit::subtle(),
            500,
            x,
            y,
        );
        y += 26.0;
        // where it starts
        put(f, "Starts on frame", 13.0, t.ink, 600, x, y + 8.0);
        let first = v.offset;
        if kit::pill(
            f,
            "video-ref/earlier",
            Rect::new(x + 122.0, y, 32.0, 32.0),
            "−",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{OFFSET}{}", first - 1));
        }
        f.row_in(Rect::new(x + 158.0, y, 70.0, 32.0), 0.0, |f| {
            if f.text_field("video-ref/offset", &mut card.offset, "frame", 70.0)
                .changed
                && let Ok(n) = card.offset.trim().parse::<i64>()
            {
                acts.push(format!("{OFFSET}{}", n - 1));
            }
        });
        if kit::pill(
            f,
            "video-ref/later",
            Rect::new(x + 232.0, y, 32.0, 32.0),
            "+",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{OFFSET}{}", first + 1));
        }
        if kit::pill(
            f,
            "video-ref/here",
            Rect::new(x + iw - 104.0, y, 104.0, 32.0),
            "At playhead",
            Kind::Secondary,
            true,
        ) {
            acts.push(HERE.into());
        }
        y += 44.0;
        // exports
        let mut ex = v.export;
        put(f, "Include in exports", 13.0, t.ink, 600, x, y + 4.0);
        if kit::switch(
            f,
            "video-ref/export",
            Rect::new(x + iw - 52.0, y - 2.0, 52.0, 28.0),
            &mut ex,
        ) {
            acts.push(format!(
                "{PREFIX}export {}",
                if ex { "on" } else { "off" }
            ));
        }
        y += 24.0;
        put(
            f,
            "Off: exports never have it. On: videos and pictures of this cut, at the project's frame rate.",
            11.0,
            kit::subtle(),
            500,
            x,
            y,
        );
        y += 34.0;
        // the rest
        let bw = (iw - 12.0) / 3.0;
        if kit::pill(
            f,
            "video-ref/sound",
            Rect::new(x, y, bw, 34.0),
            "Use its sound",
            Kind::Secondary,
            !failed,
        ) {
            acts.push(format!("{PREFIX}sound"));
        }
        if kit::pill(
            f,
            "video-ref/another",
            Rect::new(x + bw + 6.0, y, bw, 34.0),
            "Another video…",
            Kind::Secondary,
            true,
        ) {
            acts.push(PICK_VIDEO_REF.into());
        }
        if kit::pill(
            f,
            "video-ref/remove",
            Rect::new(x + 2.0 * (bw + 6.0), y, bw, 34.0),
            "Take it out",
            Kind::Secondary,
            true,
        ) {
            acts.push(format!("{PREFIX}remove"));
            acts.push(CLOSE.into());
        }
        if kit::pill(
            f,
            "video-ref/close",
            Rect::new(r.right() - 18.0 - 90.0, r.bottom() - 16.0 - 34.0, 90.0, 34.0),
            "Close",
            Kind::Primary,
            true,
        ) {
            acts.push(CLOSE.into());
        }
    });
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    if s.video_card.is_some() {
        s.video_card = Some(card);
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
