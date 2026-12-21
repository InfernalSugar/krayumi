//! The Track a point card (S23-T33): the source's picture on the frame on show (click the
//! spot to follow; the patch and the path found drawn over it), what's followed (the
//! reference video or a layer), the patch's size, the layer that follows, Track and Apply.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::track::{APPLY, CLOSE, POINT, PREFIX, RUN, Source};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 460.0;
const H: f32 = 520.0;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(ui) = s.track.clone() else {
        return;
    };
    let layer_name = |id: u32| {
        s.sheet
            .tracks
            .iter()
            .position(|t| t.layer == id)
            .and_then(|i| s.layers.get(i))
            .map_or("a layer".to_string(), |l| l.name.clone())
    };
    let layers: Vec<(u32, String)> = s
        .sheet
        .tracks
        .iter()
        .map(|t| t.layer)
        .take(4)
        .map(|l| (l, layer_name(l)))
        .collect();
    let has_video = s.video_ref.is_some();
    let frame = s.frame;
    // (the canvas-first interface: in the room its corners leave, never over the timeline)
    let canvas = crate::shell::corners::clear_of(canvas);
    let h = H.min(canvas.h - 16.0).max(400.0);
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 8.0),
        W,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Track a point", r);
        crate::shell::kit::card_seen(r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, t.shadow(0.14))
                .radius(28.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(r.x, r.y, r.w, r.h, t.card)
                .radius(28.0)
                .border(1.0, t.line),
        );
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 16.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        kit::card_title(f, "Track a point", x, y);
        y += 30.0;
        put(
            f,
            &format!(
                "Click the spot to follow on frame {}; it's tracked to frame {}.",
                frame + 1,
                ui.to + 1
            ),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 24.0;
        // the picture: click to pick the spot
        let ph = 190.0;
        let well = Rect::new(x, y, iw, ph);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, kit::well()).radius(10.0));
        if let Some((_, vw, vh, px, place)) = &ui.view {
            let k = (well.w / *vw as f32).min(well.h / *vh as f32);
            let (pw, phh) = (*vw as f32 * k, *vh as f32 * k);
            let pic = Rect::new(well.x + (well.w - pw) / 2.0, well.y + (well.h - phh) / 2.0, pw, phh);
            f.picture("track/view", *vw, *vh, px, pic);
            // canvas px ↔ the picture on the card
            let [cx, cy, cw, ch] = *place;
            let to_card = |p: (f32, f32)| {
                (
                    pic.x + (p.0 - cx) / cw * pic.w,
                    pic.y + (p.1 - cy) / ch * pic.h,
                )
            };
            // the path found (each frame a dot, the one on show bigger)
            for (pf, p) in &ui.path {
                let (dx, dy) = to_card(*p);
                let (rad, c) = if *pf == frame {
                    (4.0, t.coral)
                } else {
                    (1.5, alpha(t.coral, 0.6))
                };
                f.put(Quad::rect(dx - rad, dy - rad, rad * 2.0, rad * 2.0, c).radius(rad));
            }
            // the patch round the point
            if let Some(p) = ui.point.filter(|_| ui.from == frame) {
                let (dx, dy) = to_card(p);
                let side = ui.half as f32 * 2.0 * pic.w / *vw as f32;
                f.put(
                    Quad::rect(dx - side / 2.0, dy - side / 2.0, side, side, [0.0; 4])
                        .border(2.0, [0.98, 0.78, 0.25, 1.0])
                        .radius(3.0),
                );
            }
            let res = f.interact(id("track/pick"), pic);
            f.name_rect("track/pick", pic);
            if res.clicked {
                let p = f.pointer();
                let (qx, qy) = (
                    cx + (p.x - pic.x) / pic.w * cw,
                    cy + (p.y - pic.y) / pic.h * ch,
                );
                acts.push(format!("{POINT}{qx:.1} {qy:.1}"));
            }
        } else {
            put(
                f,
                match ui.source {
                    Source::Video => "No video on this frame: go to a frame the video shows.",
                    Source::Layer(_) => "Nothing on this layer on this frame.",
                },
                12.0,
                kit::subtle(),
                600,
                x + 12.0,
                y + 12.0,
            );
        }
        y += ph + 10.0;
        // follow what
        put(f, "Follow", 13.0, t.ink, 700, x, y + 7.0);
        let mut bx = x + 66.0;
        let n = layers.len() + usize::from(has_video);
        let bw = ((iw - 66.0) / n.max(1) as f32 - 4.0).min(110.0);
        if has_video {
            if kit::pill(
                f,
                "track/source/video",
                Rect::new(bx, y, bw, 30.0),
                "Video",
                if ui.source == Source::Video {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}source video"));
            }
            bx += bw + 4.0;
        }
        for (l, name) in &layers {
            if kit::pill(
                f,
                &format!("track/source/{l}"),
                Rect::new(bx, y, bw, 30.0),
                name,
                if ui.source == Source::Layer(*l) {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}source {l}"));
            }
            bx += bw + 4.0;
        }
        y += 38.0;
        // the layer that follows
        put(f, "Moves", 13.0, t.ink, 700, x, y + 7.0);
        let mut bx = x + 66.0;
        let bw = ((iw - 66.0) / layers.len().max(1) as f32 - 4.0).min(110.0);
        for (l, name) in &layers {
            if kit::pill(
                f,
                &format!("track/target/{l}"),
                Rect::new(bx, y, bw, 30.0),
                name,
                if ui.target == Some(*l) {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!("{PREFIX}target {l}"));
            }
            bx += bw + 4.0;
        }
        y += 38.0;
        // the patch's size
        put(f, "Patch", 13.0, t.ink, 700, x, y + 7.0);
        if kit::pill(
            f,
            "track/smaller",
            Rect::new(x + 66.0, y, 30.0, 30.0),
            "−",
            Kind::Secondary,
            ui.half > 4,
        ) {
            acts.push(format!("{PREFIX}size {}", ui.half.saturating_sub(2)));
        }
        put(
            f,
            &format!("{} px", ui.half * 2 + 1),
            12.0,
            t.ink,
            700,
            x + 104.0,
            y + 8.0,
        );
        if kit::pill(
            f,
            "track/bigger",
            Rect::new(x + 150.0, y, 30.0, 30.0),
            "+",
            Kind::Secondary,
            ui.half < 40,
        ) {
            acts.push(format!("{PREFIX}size {}", ui.half + 2));
        }
        if kit::pill(
            f,
            "track/run",
            Rect::new(x + iw - 120.0, y, 120.0, 30.0),
            "Track",
            Kind::Secondary,
            ui.point.is_some(),
        ) {
            acts.push(RUN.into());
        }
        y += 40.0;
        let said = if ui.note.is_empty() {
            "Pick a spot with detail (a corner, a mark), not a plain patch. Apply gives the layer a key on every tracked frame; parent other layers to it to carry them too."
        } else {
            &ui.note
        };
        let good = ui.lost.is_none() && !ui.path.is_empty();
        put(
            f,
            said,
            11.0,
            if ui.lost.is_some() {
                t.coral
            } else if good {
                [0.18, 0.55, 0.32, 1.0]
            } else {
                kit::subtle()
            },
            600,
            x,
            y,
        );
        let by = r.bottom() - 16.0 - 34.0;
        if kit::pill(
            f,
            "track/apply",
            Rect::new(r.right() - 18.0 - 196.0, by, 100.0, 34.0),
            "Apply",
            Kind::Primary,
            !ui.path.is_empty() && ui.target.is_some(),
        ) {
            acts.push(APPLY.into());
        }
        if kit::pill(
            f,
            "track/close",
            Rect::new(r.right() - 18.0 - 90.0, by, 90.0, 34.0),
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
