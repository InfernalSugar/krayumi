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
    let h = kit::card_h(f, "window/Track a point", H);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 8.0), W, h);
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(f, "window/Track a point", r, "Track a point", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        kit::text(
            f,
            &format!(
                "Click the spot to follow on frame {}; it's tracked to frame {}.",
                frame + 1,
                ui.to + 1
            ),
            14.0,
            kit::subtle(),
            500,
        );
        // the picture: click to pick the spot
        let ph = 200.0;
        let wr = f.alloc(iw, ph);
        let well = Rect::new(wr.x, wr.y, iw, ph);
        f.put(Quad::rect(well.x, well.y, well.w, well.h, kit::well()).radius(16.0));
        if let Some((_, vw, vh, px, place)) = &ui.view {
            let k = (well.w / *vw as f32).min(well.h / *vh as f32);
            let (pw, phh) = (*vw as f32 * k, *vh as f32 * k);
            let pic = Rect::new(
                well.x + (well.w - pw) / 2.0,
                well.y + (well.h - phh) / 2.0,
                pw,
                phh,
            );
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
            let l = f.lay_out(
                match ui.source {
                    Source::Video => "No video on this frame: go to a frame the video shows.",
                    Source::Layer(_) => "Nothing on this layer on this frame.",
                },
                &Style::body(14.0, kit::subtle()).weight(600),
                Some(iw - 24.0),
            );
            f.put_text(&l, well.x + 12.0, well.y + 12.0);
        }
        // follow what: the video (if any) or a layer
        let mut names: Vec<&str> = Vec::new();
        if has_video {
            names.push("Video");
        }
        names.extend(layers.iter().map(|(_, n)| n.as_str()));
        let now = match ui.source {
            Source::Video if has_video => 0,
            Source::Video => usize::MAX,
            Source::Layer(l) => layers
                .iter()
                .position(|(x, _)| *x == l)
                .map_or(usize::MAX, |i| i + usize::from(has_video)),
        };
        let mut k = now;
        if kit::labelled_choices(f, "track/source", "Follow", &names, &mut k) && k != now {
            if has_video && k == 0 {
                acts.push(format!("{PREFIX}source video"));
            } else if let Some((l, _)) = layers.get(k - usize::from(has_video)) {
                acts.push(format!("{PREFIX}source {l}"));
            }
        }
        // the layer that follows
        let lnames: Vec<&str> = layers.iter().map(|(_, n)| n.as_str()).collect();
        let now = ui
            .target
            .and_then(|t| layers.iter().position(|(x, _)| *x == t))
            .unwrap_or(usize::MAX);
        let mut k = now;
        if kit::labelled_choices(f, "track/target", "Moves", &lnames, &mut k)
            && k != now
            && let Some((l, _)) = layers.get(k)
        {
            acts.push(format!("{PREFIX}target {l}"));
        }
        // the patch's size, and Track
        let pr = f.alloc(iw, 44.0);
        kit::put_line(
            f,
            "Patch",
            pr.x,
            pr.y + 13.0,
            14.0,
            kit::subtle(),
            600,
            None,
        );
        if kit::pill(
            f,
            "track/smaller",
            Rect::new(pr.x + 70.0, pr.y, 44.0, 44.0),
            "−",
            Kind::Secondary,
            ui.half > 4,
        ) {
            acts.push(format!("{PREFIX}size {}", ui.half.saturating_sub(2)));
        }
        let sl = f.lay_out(
            &format!("{} px", ui.half * 2 + 1),
            &Style::body(14.0, t.ink).weight(700),
            None,
        );
        f.put_text(&sl, pr.x + 114.0 + (70.0 - sl.width) / 2.0, pr.y + 13.0);
        if kit::pill(
            f,
            "track/bigger",
            Rect::new(pr.x + 184.0, pr.y, 44.0, 44.0),
            "+",
            Kind::Secondary,
            ui.half < 40,
        ) {
            acts.push(format!("{PREFIX}size {}", ui.half + 2));
        }
        if kit::pill(
            f,
            "track/run",
            Rect::new(pr.right() - 130.0, pr.y, 130.0, 44.0),
            "Track",
            Kind::Secondary,
            ui.point.is_some(),
        ) {
            acts.push(RUN.into());
        }
        let said = if ui.note.is_empty() {
            "Pick a spot with detail (a corner, a mark), not a plain patch. Apply gives the layer a key on every tracked frame; parent other layers to it to carry them too."
        } else {
            &ui.note
        };
        let good = ui.lost.is_none() && !ui.path.is_empty();
        kit::text(
            f,
            said,
            13.0,
            if ui.lost.is_some() {
                t.coral
            } else if good {
                [0.18, 0.55, 0.32, 1.0]
            } else {
                kit::subtle()
            },
            600,
        );
        let can = !ui.path.is_empty() && ui.target.is_some();
        match kit::footer(
            f,
            &[
                ("track/close", "Close", Kind::Secondary),
                (
                    "track/apply",
                    "Apply",
                    if can { Kind::Primary } else { Kind::Secondary },
                ),
            ],
        ) {
            Some(0) => acts.push(CLOSE.into()),
            Some(_) if can => acts.push(APPLY.into()),
            _ => {}
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
