//! The Sound mixer card (S23-T16): a row a sound (mute, solo, its level), the master meter,
//! and the picked sound's fades, volume keys and "duck under" another sound. Every change is
//! an action (`engine/sound/mixer.rs`), so it's an undo step and practice can see it.

use krayumi_gpu::Quad;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::sound::mixer::{CLOSE, PREFIX, db};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 440.0;
/// The most sounds shown as rows.
const ROWS: usize = 6;

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    let Some(mut ui) = s.sound_mixer.clone() else {
        return;
    };
    let clips = s.sound.clips.clone();
    let n = clips.len().min(ROWS);
    let picked = clips.get(ui.pick).cloned();
    let h = 150.0 + n.max(1) as f32 * 40.0 + if picked.is_some() { 214.0 } else { 0.0 };
    let r = Rect::new(
        canvas.x + 16.0,
        crate::shell::kit::card_y(f, canvas, h, 16.0),
        W,
        h,
    );
    let mut acts: Vec<String> = Vec::new();
    let playhead = s.sound.cut_start + s.frame as i64;
    let mut held = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Sound mixer", r);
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
        let head = f.lay_out(
            "Sound mixer",
            &krayumi_ui::text::Style::body(18.0, t.ink).weight(800),
            None,
        );
        f.put_text(&head, x, y);
        y += 32.0;
        // the master meter: what's played, its peak held
        let mr = Rect::new(x + 60.0, y + 4.0, iw - 60.0 - 70.0, 12.0);
        let ml = f.lay_out(
            "Master",
            &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(700),
            None,
        );
        f.put_text(&ml, x, y + 2.0);
        f.put(Quad::rect(mr.x, mr.y, mr.w, mr.h, kit::well()).radius(6.0));
        f.name_rect("sound-mixer/meter", mr);
        // (−48 dB to +6 dB along the bar)
        let at = |g: f32| {
            if g <= 0.0 {
                0.0
            } else {
                ((20.0 * g.log10() + 48.0) / 54.0).clamp(0.0, 1.0)
            }
        };
        let level = at(ui.meter);
        let colour = if ui.meter >= 1.0 {
            t.coral
        } else if ui.meter >= 0.5 {
            [0.95, 0.70, 0.20, 1.0]
        } else {
            [0.30, 0.72, 0.45, 1.0]
        };
        if level > 0.0 {
            f.put(Quad::rect(mr.x, mr.y, mr.w * level, mr.h, colour).radius(6.0));
        }
        if ui.hold > 0.0 {
            f.put(Quad::rect(
                mr.x + mr.w * at(ui.hold) - 1.0,
                mr.y,
                2.0,
                mr.h,
                t.ink,
            ));
        }
        // (0 dB: where it would clip)
        f.put(Quad::rect(
            mr.x + mr.w * at(1.0),
            mr.y - 2.0,
            1.0,
            mr.h + 4.0,
            alpha(t.ink, 0.4),
        ));
        let hl = f.lay_out(
            &if ui.hold > 0.0 {
                db(ui.hold)
            } else {
                "silent".into()
            },
            &krayumi_ui::text::Style::body(12.0, if ui.hold >= 1.0 { t.coral } else { t.ink })
                .weight(600),
            None,
        );
        f.put_text(&hl, mr.right() + 10.0, y + 2.0);
        y += 30.0;
        if clips.is_empty() {
            let l = f.lay_out(
                "No sound yet: right-click the timeline's ruler › Sound from a file.",
                &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(500),
                Some(iw),
            );
            f.put_text(&l, x, y + 8.0);
            y += 40.0;
        }
        // a row a sound
        for (i, c) in clips.iter().enumerate().take(ROWS) {
            let ry = y + i as f32 * 40.0;
            let on = i == ui.pick;
            if on {
                f.put(Quad::rect(x - 8.0, ry, iw + 16.0, 36.0, kit::well()).radius(10.0));
            }
            if kit::pill(
                f,
                &format!("sound-mixer/pick/{i}"),
                Rect::new(x, ry + 4.0, 120.0, 28.0),
                &c.name,
                Kind::Ghost,
                true,
            ) {
                ui.pick = i;
            }
            if kit::pill(
                f,
                &format!("sound-mixer/mute/{i}"),
                Rect::new(x + 124.0, ry + 4.0, 30.0, 28.0),
                "M",
                if c.muted {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!(
                    "{PREFIX}{i} mute {}",
                    if c.muted { "off" } else { "on" }
                ));
            }
            if kit::pill(
                f,
                &format!("sound-mixer/solo/{i}"),
                Rect::new(x + 158.0, ry + 4.0, 30.0, 28.0),
                "S",
                if c.mix.solo {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
                true,
            ) {
                acts.push(format!(
                    "{PREFIX}{i} solo {}",
                    if c.mix.solo { "off" } else { "on" }
                ));
            }
            // the level: 0 to ×2 (+6 dB)
            f.row_in(
                Rect::new(x + 196.0, ry + 4.0, iw - 196.0 - 66.0, 28.0),
                0.0,
                |f| {
                    let mut g = c.gain.min(2.0);
                    let res = f.slider(
                        &format!("sound-mixer/level/{i}"),
                        &mut g,
                        0.0,
                        2.0,
                        iw - 262.0,
                    );
                    held |= res.held;
                    if res.changed {
                        // (near 0 dB it settles on it)
                        let g = if (g - 1.0).abs() < 0.03 { 1.0 } else { g };
                        acts.push(format!("{PREFIX}{i} level {g:.3}"));
                    }
                },
            );
            let dl = f.lay_out(
                &db(c.gain),
                &krayumi_ui::text::Style::body(12.0, t.ink).weight(600),
                None,
            );
            f.put_text(&dl, x + iw - 58.0, ry + 10.0);
        }
        y += n.max(if clips.is_empty() { 0 } else { 1 }) as f32 * 40.0 + 6.0;
        // the picked sound's fades and keys
        if let Some(c) = &picked {
            let i = ui.pick;
            f.put(Quad::rect(x, y, iw, 1.0, t.line));
            y += 10.0;
            let l = f.lay_out(
                &format!("{}: fades and volume keys", c.name),
                &krayumi_ui::text::Style::body(13.0, t.ink).weight(700),
                Some(iw),
            );
            f.put_text(&l, x, y);
            y += 26.0;
            let most = c.frames.clamp(1, 480) as f32;
            for (k, (label, v, what)) in [
                ("Fade in", c.mix.fade_in, "fade-in"),
                ("Fade out", c.mix.fade_out, "fade-out"),
            ]
            .into_iter()
            .enumerate()
            {
                let ry = y + k as f32 * 34.0;
                let ll = f.lay_out(
                    label,
                    &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(600),
                    None,
                );
                f.put_text(&ll, x, ry + 8.0);
                f.row_in(Rect::new(x + 80.0, ry, iw - 80.0 - 80.0, 28.0), 0.0, |f| {
                    let mut fv = v as f32;
                    let res = f.slider(
                        &format!("sound-mixer/{what}"),
                        &mut fv,
                        0.0,
                        most,
                        iw - 160.0,
                    );
                    held |= res.held;
                    if res.changed && fv.round() as u32 != v {
                        acts.push(format!("{PREFIX}{i} {what} {}", fv.round() as u32));
                    }
                });
                let vl = f.lay_out(
                    &format!("{v} frame{}", if v == 1 { "" } else { "s" }),
                    &krayumi_ui::text::Style::body(12.0, t.ink).weight(600),
                    None,
                );
                f.put_text(&vl, x + iw - 72.0, ry + 8.0);
            }
            y += 72.0;
            // a key at the playhead, at the level picked
            let in_clip = playhead - c.start;
            let inside = c.frames > 0 && (0..=c.frames as i64).contains(&in_clip);
            if kit::pill(
                f,
                "sound-mixer/key",
                Rect::new(x, y, 150.0, 30.0),
                "Key at playhead",
                Kind::Secondary,
                inside,
            ) {
                acts.push(format!("{PREFIX}{i} key {in_clip} {:.3}", ui.key_gain));
            }
            f.row_in(
                Rect::new(x + 160.0, y + 1.0, iw - 160.0 - 66.0, 28.0),
                0.0,
                |f| {
                    let mut g = ui.key_gain;
                    if f.slider("sound-mixer/key-gain", &mut g, 0.0, 2.0, iw - 226.0)
                        .changed
                    {
                        ui.key_gain = if (g - 1.0).abs() < 0.03 { 1.0 } else { g };
                    }
                },
            );
            let kl = f.lay_out(
                &db(ui.key_gain),
                &krayumi_ui::text::Style::body(12.0, t.ink).weight(600),
                None,
            );
            f.put_text(&kl, x + iw - 58.0, y + 8.0);
            y += 38.0;
            let kn = c.mix.keys.len();
            let klabel = match kn {
                0 => "No volume keys (right-click the clip on the timeline to add one).".into(),
                1 => "1 volume key".to_string(),
                n => format!("{n} volume keys"),
            };
            let kl = f.lay_out(
                &klabel,
                &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(500),
                Some(iw - 110.0),
            );
            f.put_text(&kl, x, y + 8.0);
            if kit::pill(
                f,
                "sound-mixer/clear-keys",
                Rect::new(x + iw - 100.0, y, 100.0, 30.0),
                "Clear keys",
                Kind::Secondary,
                kn > 0,
            ) {
                acts.push(format!("{PREFIX}{i} clear-keys"));
            }
            y += 40.0;
            // duck under another sound: music under dialogue
            let dl = f.lay_out(
                "Duck under",
                &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(600),
                None,
            );
            f.put_text(&dl, x, y + 8.0);
            let mut bx = x + 80.0;
            let mut any = false;
            for (j, o) in clips.iter().enumerate() {
                if j == i || o.frames == 0 || bx > x + iw - 90.0 {
                    continue;
                }
                any = true;
                if kit::pill(
                    f,
                    &format!("sound-mixer/duck/{j}"),
                    Rect::new(bx, y, 104.0, 30.0),
                    &o.name,
                    Kind::Secondary,
                    true,
                ) {
                    acts.push(format!("{PREFIX}{i} duck {j} {:.3}", ui.duck_gain));
                }
                bx += 110.0;
            }
            if !any {
                let l = f.lay_out(
                    "(another sound, to dip this one under it)",
                    &krayumi_ui::text::Style::body(12.0, kit::subtle()).weight(500),
                    None,
                );
                f.put_text(&l, bx, y + 8.0);
            }
            y += 38.0;
            let _ = y;
        }
        if kit::pill(
            f,
            "sound-mixer/close",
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
    ui.held = held;
    if s.sound_mixer.is_some() {
        s.sound_mixer = Some(ui);
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
