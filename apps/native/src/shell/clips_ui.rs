//! The Animated clips card (S23-T17): the cut's clips (make one from the picked frames),
//! and the picked clip's places, each with its timing: start, length, how far into the clip,
//! speed, and loop / once / hold last. Every change is an action (`engine/clips.rs`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::clips::{CLOSE, MAKE, Mode, PLACE, PREFIX, SET, clip_frames};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 500.0;
/// The most clips and places listed.
const CLIPS: usize = 4;
const PLACES: usize = 4;

/// The frames "Make a clip" takes: the picked frames on the active layer, else the cel under
/// the playhead.
pub fn picked_frames(s: &State) -> (u32, u32) {
    let li = s.active_layer;
    s.strips
        .range
        .filter(|(l, _)| *l == li)
        .map(|(_, r)| r.clean())
        .or_else(|| {
            s.sheet
                .tracks
                .get(li)
                .and_then(|t| t.exposure_range(s.frame))
        })
        .map_or((s.frame, s.frame), |r| (r.from, r.to))
}

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut card) = s.clips_card.clone() else {
        return;
    };
    let clips = s.anim_clips.clone();
    let picked = card
        .pick
        .and_then(|p| clips.iter().find(|c| c.id == p))
        .cloned();
    let places: Vec<(usize, crate::shell::engine::clips::ClipUse)> = s
        .clip_uses
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, u)| picked.as_ref().is_some_and(|c| c.id == u.clip))
        // (the places in this cut: each is set up in its own cut)
        .filter(|(_, u)| u.cut == crate::shell::engine::clips::open_cut(s))
        .collect();
    let (from, to) = picked_frames(s);
    let layer_name = s
        .layers
        .get(s.active_layer)
        .map_or(String::new(), |l| l.name.clone());
    let layer_of = |id: u32| {
        s.sheet
            .tracks
            .iter()
            .position(|t| t.layer == id)
            .and_then(|i| s.layers.get(i))
            .map_or("a layer".to_string(), |l| l.name.clone())
    };
    let open_here = picked.as_ref().is_some_and(|c| clip_frames(s, c).is_some());
    let h = kit::card_h(f, "window/Animated clips", 420.0);
    let r = Rect::new(canvas.x + 16.0, kit::card_y(f, canvas, h, 16.0), W, h);
    let frame_now = s.frame;
    let mut acts: Vec<String> = Vec::new();
    let closed = kit::card(f, "window/Animated clips", r, "Animated clips", |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
        };
        // make one from the picked frames
        kit::text(
            f,
            &format!("Frames {}–{} of {layer_name} as a clip:", from + 1, to + 1),
            14.0,
            kit::subtle(),
            500,
        );
        let nr = f.alloc(iw, 44.0);
        f.row_in(Rect::new(nr.x, nr.y, iw - 130.0, 44.0), 0.0, |f| {
            f.text_field(
                "clips/name",
                &mut card.name,
                "Its name (Fire, Blink…)",
                iw - 130.0,
            );
        });
        if kit::pill(
            f,
            "clips/make",
            Rect::new(nr.x + iw - 120.0, nr.y, 120.0, 44.0),
            "Make clip",
            Kind::Primary,
            true,
        ) {
            acts.push(format!("{MAKE}{from} {to} {}", card.name.trim()));
        }
        // the clips
        if clips.is_empty() {
            kit::text(
                f,
                "No clips yet. Pick frames on the timeline (click a cel, Shift+click a later one).",
                14.0,
                kit::subtle(),
                500,
            );
        }
        for c in clips.iter().rev().take(CLIPS) {
            let row = f.alloc(iw, 40.0);
            let (x, y) = (row.x, row.y);
            let on = picked.as_ref().is_some_and(|p| p.id == c.id);
            if on {
                f.put(Quad::rect(x - 8.0, y - 2.0, iw + 16.0, 44.0, kit::well()).radius(12.0));
            }
            let uses = s.clip_uses.iter().filter(|u| u.clip == c.id).count();
            if kit::pill(
                f,
                &format!("clips/pick/{}", c.id),
                Rect::new(x, y, iw - 150.0, 40.0),
                &format!(
                    "{} · {} frames · {} · used {uses}×",
                    c.name,
                    c.len(),
                    layer_of(c.layer)
                ),
                Kind::Ghost,
                true,
            ) {
                card.pick = Some(c.id);
            }
            if kit::pill(
                f,
                &format!("clips/delete/{}", c.id),
                Rect::new(x + iw - 144.0, y, 70.0, 40.0),
                "Delete",
                Kind::Secondary,
                true,
            ) {
                acts.push(format!("{PREFIX}delete {}", c.id));
            }
            if kit::pill(
                f,
                &format!("clips/place/{}", c.id),
                Rect::new(x + iw - 70.0, y, 70.0, 40.0),
                "Place",
                Kind::Secondary,
                clip_frames(s, c).is_some(),
            ) {
                card.pick = Some(c.id);
                acts.push(format!("{PLACE}{} {frame_now}", c.id));
            }
        }
        // the picked clip's places
        if let Some(c) = &picked {
            let ln = f.alloc(iw, 1.0);
            f.put(Quad::rect(ln.x, ln.y, iw, 1.0, t.line));
            kit::text(
                f,
                &if !open_here {
                    format!("{}: its layer or cut is gone.", c.name)
                } else if places.is_empty() {
                    format!(
                        "{}: not placed yet. Place puts it on a new layer at the playhead.",
                        c.name
                    )
                } else {
                    format!(
                        "{}: each place plays it on its own layer and timing.",
                        c.name
                    )
                },
                14.0,
                kit::subtle(),
                500,
            );
            for (k, u) in places.iter().take(PLACES) {
                let k = *k;
                let hr = f.alloc(iw, 36.0);
                put(f, &layer_of(u.layer), 15.0, t.ink, 700, hr.x, hr.y + 9.0);
                if kit::pill(
                    f,
                    &format!("clips/unlink/{k}"),
                    Rect::new(hr.right() - 84.0, hr.y, 84.0, 36.0),
                    "Unlink",
                    Kind::Secondary,
                    true,
                ) {
                    acts.push(format!("{PREFIX}unlink {k}"));
                }
                // start, length and how far in: − value +
                let sr = f.alloc(iw, 40.0);
                let cw = iw / 3.0;
                for (i, (what, label, v, least)) in [
                    ("start", "Starts", u.start + 1, 1),
                    ("length", "Frames", u.len, 1),
                    ("offset", "Into it", u.offset, 0),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = sr.x + i as f32 * cw;
                    put(f, label, 12.0, kit::subtle(), 600, bx, sr.y + 12.0);
                    let lx = bx + 52.0;
                    // ("start" is shown from 1)
                    let as_set = |n: u32| if what == "start" { n - 1 } else { n };
                    if kit::pill(
                        f,
                        &format!("clips/{what}-less/{k}"),
                        Rect::new(lx, sr.y + 2.0, 28.0, 36.0),
                        "−",
                        Kind::Secondary,
                        v > least,
                    ) {
                        acts.push(format!("{SET}{k} {what} {}", as_set(v - 1)));
                    }
                    let vl = f.lay_out(&v.to_string(), &Style::body(13.0, t.ink).weight(700), None);
                    f.put_text(&vl, lx + 30.0 + (24.0 - vl.width) / 2.0, sr.y + 12.0);
                    if kit::pill(
                        f,
                        &format!("clips/{what}-more/{k}"),
                        Rect::new(lx + 56.0, sr.y + 2.0, 28.0, 36.0),
                        "+",
                        Kind::Secondary,
                        true,
                    ) {
                        acts.push(format!("{SET}{k} {what} {}", as_set(v + 1)));
                    }
                }
                // speed and what happens at its end
                let mr = f.alloc(iw, 40.0);
                let speeds = [("½×", 0.5f32), ("1×", 1.0), ("2×", 2.0)];
                let mut bx = mr.x;
                for (label, sp) in speeds {
                    if kit::pill(
                        f,
                        &format!("clips/speed/{k}/{label}"),
                        Rect::new(bx, mr.y, 48.0, 40.0),
                        label,
                        if (u.speed - sp).abs() < 1e-3 {
                            Kind::Primary
                        } else {
                            Kind::Secondary
                        },
                        true,
                    ) {
                        acts.push(format!("{SET}{k} speed {sp}"));
                    }
                    bx += 52.0;
                }
                bx += 10.0;
                let mw = (mr.right() - bx - 4.0 * (Mode::ALL.len() as f32 - 1.0))
                    / Mode::ALL.len() as f32;
                for m in Mode::ALL {
                    if kit::pill(
                        f,
                        &format!("clips/mode/{k}/{}", m.id()),
                        Rect::new(bx, mr.y, mw, 40.0),
                        m.label(),
                        if u.mode == m {
                            Kind::Primary
                        } else {
                            Kind::Secondary
                        },
                        true,
                    ) {
                        acts.push(format!("{SET}{k} mode {}", m.id()));
                    }
                    bx += mw + 4.0;
                }
            }
        }
        if kit::footer(f, &[("clips/close", "Close", Kind::Secondary)]).is_some() {
            acts.push(CLOSE.into());
        }
    });
    if closed {
        acts.push(CLOSE.into());
    }
    if f.escape_pressed() {
        acts.push(CLOSE.into());
    }
    if s.clips_card.is_some() {
        s.clips_card = Some(card);
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
