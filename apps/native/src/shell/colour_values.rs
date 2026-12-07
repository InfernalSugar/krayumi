//! The Colour tab's Values view (S18-T32): the colour by number, as three sliders, each
//! with a field to type in: Hue, Saturation, Brightness (HSB), or Red, Green, Blue (RGB).
//! And the previous colour: the one before this one, swapped back to with X (or the
//! quick ring's "Last colour").

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::kit::{self, subtle};
use crate::shell::panel::{hex_name, hsv_to_rgb, rgb_to_hsv};
use crate::state::State;

/// What swapping back is called (practice checks it).
pub const PREVIOUS: &str = "Previous colour";

/// A slider's row.
const ROW: f32 = 50.0;

/// One slider: its letter, its top, and the colour at a place along it (0–1).
struct Channel {
    letter: &'static str,
    name: &'static str,
    top: f32,
}

const HSB: [Channel; 3] = [
    Channel {
        letter: "H",
        name: "hue",
        top: 360.0,
    },
    Channel {
        letter: "S",
        name: "saturation",
        top: 100.0,
    },
    Channel {
        letter: "B",
        name: "brightness",
        top: 100.0,
    },
];

const RGB: [Channel; 3] = [
    Channel {
        letter: "R",
        name: "red",
        top: 255.0,
    },
    Channel {
        letter: "G",
        name: "green",
        top: 255.0,
    },
    Channel {
        letter: "B",
        name: "blue",
        top: 255.0,
    },
];

/// The colour's three numbers (0–1 each) in HSB or RGB; the hue kept for a grey.
pub fn numbers(c: [f32; 4], rgb: bool, hue: f32) -> [f32; 3] {
    if rgb {
        [c[0], c[1], c[2]]
    } else {
        let [h, s, v] = rgb_to_hsv(c);
        let h = if s < 1e-4 || v < 1e-4 { hue } else { h };
        [h / 360.0, s, v]
    }
}

/// The colour from three numbers (0–1 each).
pub fn colour_of(n: [f32; 3], rgb: bool, alpha: f32) -> [f32; 4] {
    let n = n.map(|v| v.clamp(0.0, 1.0));
    if rgb {
        [n[0], n[1], n[2], alpha]
    } else {
        let c = hsv_to_rgb(n[0] * 360.0, n[1], n[2]);
        [c[0], c[1], c[2], alpha]
    }
}

/// A number as typed into a channel's field (0 to `top`), as 0–1; none if it isn't one.
pub fn typed(text: &str, top: f32) -> Option<f32> {
    let v: f32 = text
        .trim()
        .trim_end_matches(['%', '°'])
        .trim()
        .parse()
        .ok()?;
    v.is_finite().then(|| (v / top).clamp(0.0, 1.0))
}

/// The view at `x`, `y`, `w` wide: HSB / RGB, then a slider and a field for each number.
/// Returns its height.
pub fn view(f: &mut Frame, x: f32, y: f32, w: f32, s: &mut State) -> f32 {
    let t = f.theme();
    let mut k = usize::from(s.settings.colour_values_rgb);
    let cw = (w * 0.5).min(160.0);
    if kit::choices(
        f,
        "panel/values-kind",
        Rect::new(x, y, cw, 32.0),
        &["HSB", "RGB"],
        &mut k,
    ) {
        s.settings.colour_values_rgb = k == 1;
    }
    let rgb = s.settings.colour_values_rgb;
    let chans = if rgb { &RGB } else { &HSB };
    let mut n = numbers(s.colour, rgb, s.panel.hue);
    let mut changed = false;
    let mut yy = y + 32.0 + 8.0;
    for (i, ch) in chans.iter().enumerate() {
        let row = Rect::new(x, yy, w, ROW);
        let l = f.lay_out(ch.letter, &Style::body(13.0, t.ink).weight(800), None);
        f.put_text(&l, row.x, row.y + (ROW - l.height) / 2.0);
        // the number's field on the right
        let fw = 58.0;
        let fr = Rect::new(
            row.right() - fw,
            row.y + (ROW - t.control_height) / 2.0,
            fw,
            t.control_height,
        );
        let name = format!("panel/value/{}", ch.name);
        let mut text = std::mem::take(&mut s.panel.values[i]);
        if !f.has_focus(&name) {
            text = format!("{}", (n[i] * ch.top).round() as i32);
        }
        let mut typed_now = false;
        f.row_in(fr, 0.0, |f| {
            typed_now = f.text_field(&name, &mut text, "0", fw).changed;
        });
        if typed_now && let Some(v) = typed(&text, ch.top) {
            n[i] = v;
            changed = true;
        }
        if f.has_focus(&name) && (f.take_key("Return", false) || f.take_key("KP_Enter", false)) {
            f.unfocus();
        }
        s.panel.values[i] = text;
        // the slider: its colours along it, the knob where the number is
        let track = Rect::new(
            row.x + 22.0,
            row.y + (ROW - 18.0) / 2.0,
            row.w - 22.0 - fw - 12.0,
            18.0,
        );
        let res = f.interact(id(&format!("panel/slider/{}", ch.name)), track);
        if res.held {
            let p = f.pointer();
            n[i] = ((p.x - track.x) / track.w).clamp(0.0, 1.0);
            changed = true;
        }
        // (round ends in the end colours, the middle in short overlapping pieces)
        let cap = track.h / 2.0;
        // (the hue's track shows every hue at full strength: on a dark colour it would
        // all look the same)
        let at = |u: f32| {
            let mut m = if !rgb && i == 0 { [0.0, 1.0, 1.0] } else { n };
            m[i] = u;
            colour_of(m, rgb, 1.0)
        };
        f.put(Quad::rect(track.x, track.y, track.h, track.h, at(0.0)).radius(cap));
        f.put(Quad::rect(track.right() - track.h, track.y, track.h, track.h, at(1.0)).radius(cap));
        let (x0, x1) = (track.x + cap, track.right() - cap);
        let steps = 48;
        for k in 0..steps {
            let (u0, u1) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
            let sx = x0 + u0 * (x1 - x0);
            let sw = (u1 - u0) * (x1 - x0) + 1.0;
            f.put(Quad::rect(sx, track.y, sw, track.h, at((u0 + u1) / 2.0)));
        }
        f.put(
            Quad::rect(track.x, track.y, track.w, track.h, [0.0; 4])
                .radius(track.h / 2.0)
                .border(1.0, alpha(t.ink, 0.15)),
        );
        let kx = track.x + n[i] * track.w;
        let kd = 22.0;
        f.put(
            Quad::rect(
                kx - kd / 2.0,
                track.y + (track.h - kd) / 2.0,
                kd,
                kd,
                colour_of(n, rgb, 1.0),
            )
            .radius(kd / 2.0)
            .border(3.0, t.card),
        );
        f.put(
            Quad::rect(
                kx - kd / 2.0 - 1.0,
                track.y + (track.h - kd) / 2.0 - 1.0,
                kd + 2.0,
                kd + 2.0,
                [0.0; 4],
            )
            .radius(kd / 2.0 + 1.0)
            .border(1.0, alpha(t.ink, 0.3)),
        );
        if res.hovered {
            f.tooltip(id(&format!("panel/slider/{}", ch.name)), ch.name, track);
        }
        yy += ROW;
    }
    if changed {
        let c = colour_of(n, rgb, s.colour[3]);
        if !rgb {
            s.panel.hue = n[0] * 360.0;
        }
        if c != s.colour {
            s.colour = c;
            s.colour_name = hex_name(c);
        }
    }
    let note = "X swaps back to the colour before this one";
    let l = f.lay_out(note, &Style::body(12.0, subtle()).weight(600), Some(w));
    f.put_text(&l, x, yy + 2.0);
    yy + 2.0 + l.height - y
}

/// Keeps the colour before this one: when the colour changes and settles (not while the
/// pointer's held: a drag on a slider is one change), the one it was becomes the previous.
pub fn track_previous(s: &mut State, held: bool) {
    if held || s.colour == s.colour_settled {
        return;
    }
    s.colour_before = s.colour_settled;
    s.colour_settled = s.colour;
}

/// X: the previous colour and this one swap.
pub fn swap_previous(s: &mut State) {
    let before = s.colour_before;
    s.colour_before = s.colour;
    s.colour = [before[0], before[1], before[2], s.colour[3]];
    s.colour_settled = s.colour;
    s.colour_name = hex_name(s.colour);
    crate::shell::tour::did(s, format!("act:{PREVIOUS}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_both_ways_and_typed_ones_are_read() {
        let c = [0.2, 0.6, 0.4, 1.0];
        for rgb in [false, true] {
            let back = colour_of(numbers(c, rgb, 0.0), rgb, 1.0);
            for k in 0..3 {
                assert!((back[k] - c[k]).abs() < 1e-4, "{rgb}: {back:?}");
            }
        }
        // a grey keeps the hue it was given
        assert_eq!(
            numbers([0.5, 0.5, 0.5, 1.0], false, 200.0)[0],
            200.0 / 360.0
        );
        assert_eq!(typed("180", 360.0), Some(0.5));
        assert_eq!(typed(" 50 % ", 100.0), Some(0.5));
        assert_eq!(typed("300", 255.0), Some(1.0), "kept in range");
        assert_eq!(typed("red", 255.0), None);
    }

    #[test]
    fn x_swaps_with_the_colour_before_and_a_drag_is_one_change() {
        let mut s = State::demo();
        let a = s.colour;
        let red = [1.0, 0.0, 0.0, 1.0];
        let blue = [0.0, 0.0, 1.0, 1.0];
        // a drag through red to blue: one change, from a
        s.colour = red;
        track_previous(&mut s, true);
        s.colour = blue;
        track_previous(&mut s, true);
        track_previous(&mut s, false);
        assert_eq!(s.colour_before, a);
        swap_previous(&mut s);
        assert_eq!(s.colour, a);
        track_previous(&mut s, false);
        swap_previous(&mut s);
        assert_eq!(s.colour, blue, "and back");
    }
}
