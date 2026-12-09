//! Shading colours (S20-T02): shadow and highlight tints for a base colour, as anime
//! colourists pick them. A shadow isn't the colour with black in it (that makes skin look
//! dirty): it's darker, a little richer, and turned towards blue or violet. A highlight is
//! lighter, a little paler, and turned towards yellow.
//!
//! All of it in Oklab (Björn Ottosson's), where lightness, chroma and hue are what the eye
//! sees: a step in lightness looks the same size for any hue. Pure functions: the same
//! base colour and amount always give the same tints.
//!
//! Also the flats' colours for "Fill all regions" (S20-T03): distinct, readable colours
//! one after another, golden-angle hues in Oklch at mid lightness.

use crate::{decode, encode};

/// The hue shadows turn towards (Oklch degrees): violet.
pub const SHADOW_HUE: f64 = 290.0;
/// The hue highlights turn towards (Oklch degrees): a warm yellow.
pub const HIGHLIGHT_HUE: f64 = 95.0;

/// An sRGB colour (encoded 0–1) in Oklab: lightness 0–1, a (green–red), b (blue–yellow).
pub fn oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| decode(v.clamp(0.0, 1.0)));
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

/// Oklab → linear sRGB light (not clipped: outside 0–1 is outside the gamut).
fn oklab_to_linear([l, a, b]: [f64; 3]) -> [f64; 3] {
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let (l, m, s) = (l_.powi(3), m_.powi(3), s_.powi(3));
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

/// An Oklab colour as sRGB (encoded 0–1), clipped.
pub fn from_oklab(lab: [f64; 3]) -> [f64; 3] {
    oklab_to_linear(lab).map(|v| encode(v.clamp(0.0, 1.0)))
}

/// An sRGB colour as Oklch: lightness 0–1, chroma (0 grey, about 0.32 at most), hue in
/// degrees 0–360 (0 when there's no chroma).
pub fn oklch(rgb: [f64; 3]) -> [f64; 3] {
    let [l, a, b] = oklab(rgb);
    let c = a.hypot(b);
    let h = if c < 1e-9 {
        0.0
    } else {
        b.atan2(a).to_degrees().rem_euclid(360.0)
    };
    [l, c, h]
}

/// An Oklch colour as sRGB (encoded 0–1): out of the gamut, its chroma is lowered until
/// it fits (the lightness and hue kept).
pub fn from_oklch([l, c, h]: [f64; 3]) -> [f64; 3] {
    let l = l.clamp(0.0, 1.0);
    let lab = |c: f64| {
        let (sin, cos) = h.to_radians().sin_cos();
        [l, c * cos, c * sin]
    };
    let fits = |c: f64| {
        oklab_to_linear(lab(c))
            .iter()
            .all(|v| (-1e-6..=1.0 + 1e-6).contains(v))
    };
    let mut c = c.max(0.0);
    if !fits(c) {
        // (halved down to what fits; a fixed count of steps, so it's always the same)
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c = lo;
    }
    from_oklab(lab(c))
}

/// `h` turned by `k` (0–1) of the shorter way round to `to` (degrees).
fn towards(h: f64, to: f64, k: f64) -> f64 {
    let d = (to - h + 540.0).rem_euclid(360.0) - 180.0;
    (h + d * k.clamp(0.0, 1.0)).rem_euclid(360.0)
}

/// Below this chroma a colour has no hue to speak of: its tints take the target's.
const GREY: f64 = 0.02;

/// How a tint is made from the base: how far its hue turns to the target (0–1 of the way),
/// how its lightness changes (darker by a share of it, or lighter by a share of what's left
/// to white), its chroma's change (a factor) and the least chroma it keeps.
struct Recipe {
    turn: f64,
    light: f64,
    chroma: f64,
    least: f64,
}

fn tint(base: [f64; 3], target: f64, r: &Recipe, amount: f64) -> [f64; 3] {
    let a = amount.clamp(0.0, 2.0);
    let [l, c, h] = oklch(base);
    let h = if c < GREY {
        target
    } else {
        towards(h, target, r.turn * a)
    };
    let l = if r.light < 0.0 {
        l * (1.0 + r.light * a)
    } else {
        l + (1.0 - l) * r.light * a
    };
    let c = (c * (1.0 + (r.chroma - 1.0) * a)).max(r.least * a);
    from_oklch([l.clamp(0.0, 1.0), c, h])
}

/// Two shadow tints for `base` (sRGB, encoded 0–1): a light shadow and a deeper one, each
/// darker and turned towards violet ([`SHADOW_HUE`]), a little richer, never grey.
/// `amount` (0–2, 1 the usual) says how strong.
pub fn shadow_tints(base: [f64; 3], amount: f64) -> [[f64; 3]; 2] {
    [
        tint(
            base,
            SHADOW_HUE,
            &Recipe {
                turn: 0.4,
                light: -0.17,
                chroma: 1.15,
                least: 0.045,
            },
            amount,
        ),
        tint(
            base,
            SHADOW_HUE,
            &Recipe {
                turn: 0.6,
                light: -0.32,
                chroma: 1.25,
                least: 0.06,
            },
            amount,
        ),
    ]
}

/// Two highlight tints for `base`: lighter and turned towards a warm yellow
/// ([`HIGHLIGHT_HUE`]), a little paler; the second nearly white. `amount` as for
/// [`shadow_tints`].
pub fn highlight_tints(base: [f64; 3], amount: f64) -> [[f64; 3]; 2] {
    [
        tint(
            base,
            HIGHLIGHT_HUE,
            &Recipe {
                turn: 0.25,
                light: 0.4,
                chroma: 0.85,
                least: 0.02,
            },
            amount,
        ),
        tint(
            base,
            HIGHLIGHT_HUE,
            &Recipe {
                turn: 0.35,
                light: 0.7,
                chroma: 0.55,
                least: 0.015,
            },
            amount,
        ),
    ]
}

/// The golden angle (degrees): hues this far apart, one after another, never bunch up.
const GOLDEN: f64 = 137.507_764_050_037_85;

/// The `i`th flat colour (sRGB, encoded 0–1) for filling regions one after another:
/// golden-angle hues at a mid lightness (three levels in turn) and a soft chroma, so
/// neighbours differ plainly and dark lines stay readable over them.
pub fn flat_colour(i: usize) -> [f64; 3] {
    let h = (25.0 + i as f64 * GOLDEN).rem_euclid(360.0);
    let l = [0.74, 0.84, 0.66][i % 3];
    from_oklch([l, 0.12, h])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(c: [f64; 3]) -> [u8; 3] {
        c.map(|v| (v * 255.0).round() as u8)
    }

    fn rgb8(c: [u8; 3]) -> [f64; 3] {
        c.map(|v| v as f64 / 255.0)
    }

    /// The angle between two hues (0–180).
    fn apart(a: f64, b: f64) -> f64 {
        ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
    }

    #[test]
    fn oklab_goes_there_and_back() {
        for c in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [12, 200, 90],
            [242, 201, 168],
            [40, 30, 220],
        ] {
            assert_eq!(bytes(from_oklab(oklab(rgb8(c)))), c);
            assert_eq!(bytes(from_oklch(oklch(rgb8(c)))), c);
        }
        // white: lightness 1, no chroma; Ottosson's published values for red and blue
        let w = oklch([1.0; 3]);
        assert!((w[0] - 1.0).abs() < 1e-4 && w[1] < 1e-4);
        let r = oklch([1.0, 0.0, 0.0]);
        assert!((r[0] - 0.628).abs() < 1e-3 && (r[1] - 0.2577).abs() < 1e-3);
        assert!((r[2] - 29.23).abs() < 0.1);
        let b = oklch([0.0, 0.0, 1.0]);
        assert!((b[2] - 264.05).abs() < 0.1);
    }

    #[test]
    fn a_colour_out_of_the_gamut_keeps_its_lightness_and_hue() {
        // far more chroma than sRGB has at this hue
        let c = from_oklch([0.7, 0.4, 150.0]);
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)));
        let [l, ch, h] = oklch(c);
        assert!((l - 0.7).abs() < 2e-3, "{l}");
        assert!((h - 150.0).abs() < 0.5, "{h}");
        assert!(ch > 0.1 && ch < 0.4, "{ch}");
    }

    /// A skin tone's shadow is a pinkish violet, not grey: darker, its hue turned towards
    /// violet (round past pink, the shorter way), its chroma kept.
    #[test]
    fn a_skin_tone_gets_a_pinkish_violet_shadow() {
        let skin = rgb8([242, 201, 168]);
        let [l0, c0, h0] = oklch(skin);
        assert!((50.0..70.0).contains(&h0), "skin's hue {h0}");
        let [s1, s2] = shadow_tints(skin, 1.0);
        for (s, depth) in [(s1, 0.17), (s2, 0.32)] {
            let [l, c, h] = oklch(s);
            // darker, by about the share asked
            assert!(
                (l - l0 * (1.0 - depth)).abs() < 0.01,
                "lightness {l} from {l0}"
            );
            // not grey: at least as rich as the skin
            assert!(c >= c0 * 0.95 && c > 0.05, "chroma {c} from {c0}");
            // turned towards violet: nearer it than the skin is, round through pink (hue
            // under the skin's, past 0 to the 300s), never through green
            assert!(
                apart(h, SHADOW_HUE) < apart(h0, SHADOW_HUE) - 30.0,
                "hue {h}"
            );
            assert!(
                !(h0..SHADOW_HUE).contains(&h),
                "the shorter way, through pink: {h}"
            );
        }
        // the light shadow a warm pink (red's side of the skin), the deep one past pink
        // towards violet
        let (h1, h2) = (oklch(s1)[2], oklch(s2)[2]);
        assert!(h1 < 20.0 || h1 > 340.0, "pink {h1}");
        assert!((300.0..350.0).contains(&h2), "pinkish violet {h2}");
        let b = bytes(s1);
        // (red over green and blue, blue close behind green: pink, not brown)
        assert!(b[0] > b[1] && b[2] + 12 >= b[1], "{b:?}");
    }

    #[test]
    fn highlights_are_lighter_and_warmer() {
        let skin = rgb8([242, 201, 168]);
        let [l0, _, h0] = oklch(skin);
        let [a, b] = highlight_tints(skin, 1.0);
        let (la, lb) = (oklch(a)[0], oklch(b)[0]);
        assert!(la > l0 && lb > la, "{l0} {la} {lb}");
        for c in [a, b] {
            let h = oklch(c)[2];
            assert!(apart(h, HIGHLIGHT_HUE) < apart(h0, HIGHLIGHT_HUE), "{h}");
        }
        // a cool blue's highlight turns warm too, and its shadow towards violet
        let blue = rgb8([70, 110, 200]);
        let hb = oklch(blue)[2];
        assert!(apart(oklch(highlight_tints(blue, 1.0)[0])[2], HIGHLIGHT_HUE) < apart(hb, 95.0));
        assert!(apart(oklch(shadow_tints(blue, 1.0)[0])[2], SHADOW_HUE) < apart(hb, 290.0));
    }

    #[test]
    fn the_same_colour_always_gives_the_same_tints() {
        let c = rgb8([180, 90, 60]);
        assert_eq!(shadow_tints(c, 1.0), shadow_tints(c, 1.0));
        assert_eq!(highlight_tints(c, 0.7), highlight_tints(c, 0.7));
        // and they're fixed numbers (a change to the recipe shows here): a skin tone's
        let skin = rgb8([242, 201, 168]);
        assert_eq!(
            shadow_tints(skin, 1.0).map(bytes),
            [[205, 145, 154], [158, 105, 138]]
        );
        assert_eq!(
            highlight_tints(skin, 1.0).map(bytes),
            [[252, 222, 190], [255, 239, 219]]
        );
        // more amount: further from the base
        let l = |a: f64| oklch(shadow_tints(c, a)[0])[0];
        assert!(l(1.5) < l(1.0) && l(1.0) < l(0.5));
        // no amount: the base back
        assert_eq!(bytes(shadow_tints(c, 0.0)[0]), bytes(c));
    }

    #[test]
    fn a_grey_gets_tinted_shades() {
        let grey = [0.5; 3];
        let [l, c, h] = oklch(shadow_tints(grey, 1.0)[0]);
        assert!(c > 0.03 && apart(h, SHADOW_HUE) < 1.0, "{c} {h}");
        assert!(l < oklch(grey)[0]);
        // black and white don't break
        for c in [[0.0; 3], [1.0; 3]] {
            for t in shadow_tints(c, 1.0)
                .into_iter()
                .chain(highlight_tints(c, 1.0))
            {
                assert!(t.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
            }
        }
    }

    #[test]
    fn flat_colours_differ_and_stay_readable() {
        let all: Vec<[u8; 3]> = (0..64).map(|i| bytes(flat_colour(i))).collect();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j], "{i} and {j}");
            }
        }
        // neighbours plainly apart (Oklab distance), and none dark
        for i in 0..63 {
            let (a, b) = (oklab(flat_colour(i)), oklab(flat_colour(i + 1)));
            let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            assert!(d > 0.1, "{i}: {d}");
            assert!(a[0] > 0.6);
        }
        assert_eq!(flat_colour(5), flat_colour(5));
    }
}
