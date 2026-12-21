//! The Animated clips card (S23-T17): the cut's clips (make one from the picked frames),
//! and the picked clip's places, each with its timing: start, length, how far into the clip,
//! speed, and loop / once / hold last. Every change is an action (`engine/clips.rs`).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::clips::{CLOSE, MAKE, Mode, PLACE, PREFIX, SET, clip_frames};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 460.0;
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
    let place_h = places.len().min(PLACES) as f32 * 112.0;
    let h = 184.0
        + clips.len().clamp(1, CLIPS) as f32 * 36.0
        + if picked.is_some() {
            50.0 + place_h
        } else {
            0.0
        };
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 16.0),
        W,
        h,
    );
    let frame_now = s.frame;
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Animated clips", r);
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
        kit::card_title(f, "Animated clips", x, y);
        y += 30.0;
        // make one from the picked frames
        put(
            f,
            &format!("Frames {}–{} of {layer_name} as a clip:", from + 1, to + 1),
            12.0,
            kit::subtle(),
            600,
            x,
            y,
        );
        y += 20.0;
        f.row_in(Rect::new(x, y, iw - 110.0, 34.0), 0.0, |f| {
            f.text_field(
                "clips/name",
                &mut card.name,
                "Its name (Fire, Blink…)",
                iw - 110.0,
            );
        });
        if kit::pill(
            f,
            "clips/make",
            Rect::new(x + iw - 100.0, y, 100.0, 34.0),
            "Make clip",
            Kind::Primary,
            true,
        ) {
            acts.push(format!("{MAKE}{from} {to} {}", card.name.trim()));
        }
        y += 46.0;
        // the clips
        if clips.is_empty() {
            put(
                f,
                "No clips yet. Pick frames on the timeline (click a cel, Shift+click a later one).",
                12.0,
                kit::subtle(),
                500,
                x,
                y + 8.0,
            );
            y += 36.0;
        }
        for c in clips.iter().rev().take(CLIPS) {
            let on = picked.as_ref().is_some_and(|p| p.id == c.id);
            if on {
                f.put(Quad::rect(x - 8.0, y, iw + 16.0, 32.0, kit::well()).radius(10.0));
            }
            let uses = s.clip_uses.iter().filter(|u| u.clip == c.id).count();
            if kit::pill(
                f,
                &format!("clips/pick/{}", c.id),
                Rect::new(x, y + 2.0, iw - 130.0, 28.0),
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
                Rect::new(x + iw - 124.0, y + 2.0, 58.0, 28.0),
                "Delete",
                Kind::Secondary,
                true,
            ) {
                acts.push(format!("{PREFIX}delete {}", c.id));
            }
            if kit::pill(
                f,
                &format!("clips/place/{}", c.id),
                Rect::new(x + iw - 62.0, y + 2.0, 62.0, 28.0),
                "Place",
                Kind::Secondary,
                clip_frames(s, c).is_some(),
            ) {
                card.pick = Some(c.id);
                acts.push(format!("{PLACE}{} {frame_now}", c.id));
            }
            y += 36.0;
        }
        y += 6.0;
        // the picked clip's places
        if let Some(c) = &picked {
            f.put(Quad::rect(x, y, iw, 1.0, t.line));
            y += 10.0;
            put(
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
                12.0,
                kit::subtle(),
                600,
                x,
                y,
            );
            y += 40.0;
            for (k, u) in places.iter().take(PLACES) {
                let k = *k;
                put(f, &layer_of(u.layer), 13.0, t.ink, 700, x, y);
                if kit::pill(
                    f,
                    &format!("clips/unlink/{k}"),
                    Rect::new(x + iw - 70.0, y - 4.0, 70.0, 26.0),
                    "Unlink",
                    Kind::Ghost,
                    true,
                ) {
                    acts.push(format!("{PREFIX}unlink {k}"));
                }
                y += 24.0;
                // start, length and how far in: − value +
                let mut bx = x;
                for (what, label, v, least) in [
                    ("start", "Starts", u.start + 1, 1),
                    ("length", "Frames", u.len, 1),
                    ("offset", "Into it", u.offset, 0),
                ] {
                    put(f, label, 11.0, kit::subtle(), 600, bx, y + 8.0);
                    let lx = bx + 50.0;
                    // ("start" is shown from 1)
                    let as_set = |n: u32| if what == "start" { n - 1 } else { n };
                    if kit::pill(
                        f,
                        &format!("clips/{what}-less/{k}"),
                        Rect::new(lx, y, 24.0, 28.0),
                        "−",
                        Kind::Secondary,
                        v > least,
                    ) {
                        acts.push(format!("{SET}{k} {what} {}", as_set(v - 1)));
                    }
                    let vl = f.lay_out(&v.to_string(), &Style::body(12.0, t.ink).weight(700), None);
                    f.put_text(&vl, lx + 28.0 + (30.0 - vl.width) / 2.0, y + 7.0);
                    if kit::pill(
                        f,
                        &format!("clips/{what}-more/{k}"),
                        Rect::new(lx + 62.0, y, 24.0, 28.0),
                        "+",
                        Kind::Secondary,
                        true,
                    ) {
                        acts.push(format!("{SET}{k} {what} {}", as_set(v + 1)));
                    }
                    bx += 142.0;
                }
                y += 36.0;
                // speed and what happens at its end
                let speeds = [("½×", 0.5f32), ("1×", 1.0), ("2×", 2.0)];
                let mut bx = x;
                for (label, sp) in speeds {
                    if kit::pill(
                        f,
                        &format!("clips/speed/{k}/{label}"),
                        Rect::new(bx, y, 44.0, 28.0),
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
                    bx += 48.0;
                }
                bx += 10.0;
                for m in Mode::ALL {
                    let mw = if m == Mode::Hold { 84.0 } else { 60.0 };
                    if kit::pill(
                        f,
                        &format!("clips/mode/{k}/{}", m.id()),
                        Rect::new(bx, y, mw, 28.0),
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
                y += 52.0;
            }
        }
        if kit::pill(
            f,
            "clips/close",
            Rect::new(
                r.right() - 18.0 - 90.0,
                r.bottom() - 16.0 - 34.0,
                90.0,
                34.0,
            ),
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
    if s.clips_card.is_some() {
        s.clips_card = Some(card);
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
