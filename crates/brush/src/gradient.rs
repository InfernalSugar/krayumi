//! Gradients with any number of stops (S19-T03): colour stops and opacity stops, each with a
//! midpoint to the next, in five shapes (linear, radial, reflected, diamond, angle), with
//! dithering so soft gradients don't band. The Gradient tool ([`crate::adjust::Gradient`]),
//! fill layers ([`crate::fill::Fill::Gradient`]) and the gradient map (its 256 colours:
//! [`Ramp::lut`]) all use them.

/// The most stops of each kind a gradient holds.
pub const MAX_STOPS: usize = 16;

/// A colour stop: where (0–1), its colour, and where between it and the next stop the two
/// colours are half and half (0–1 of the way; 0.5: halfway).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourStop {
    pub at: f32,
    pub colour: [f32; 3],
    pub mid: f32,
}

/// An opacity stop: where (0–1), how opaque (0–1), and its midpoint to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlphaStop {
    pub at: f32,
    pub alpha: f32,
    pub mid: f32,
}

const NO_COLOUR: ColourStop = ColourStop {
    at: 0.0,
    colour: [0.0; 3],
    mid: 0.5,
};
const NO_ALPHA: AlphaStop = AlphaStop {
    at: 0.0,
    alpha: 1.0,
    mid: 0.5,
};

/// A gradient's colours: one or more colour stops and one or more opacity stops, each kind
/// in order of where it is. (Kept in place, not on the heap: a fill's settings are copied.)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ramp {
    colours: [ColourStop; MAX_STOPS],
    nc: u8,
    alphas: [AlphaStop; MAX_STOPS],
    na: u8,
}

impl Default for Ramp {
    /// Black to white, opaque.
    fn default() -> Self {
        Ramp::two([0.0; 3], 1.0, [1.0; 3], 1.0)
    }
}

impl Ramp {
    /// From `c0` (opacity `a0`) at the start to `c1` / `a1` at the end.
    pub fn two(c0: [f32; 3], a0: f32, c1: [f32; 3], a1: f32) -> Ramp {
        Ramp::new(
            &[
                ColourStop {
                    at: 0.0,
                    colour: c0,
                    mid: 0.5,
                },
                ColourStop {
                    at: 1.0,
                    colour: c1,
                    mid: 0.5,
                },
            ],
            &[
                AlphaStop {
                    at: 0.0,
                    alpha: a0,
                    mid: 0.5,
                },
                AlphaStop {
                    at: 1.0,
                    alpha: a1,
                    mid: 0.5,
                },
            ],
        )
    }

    /// From these stops (put in order, kept in range, the first [`MAX_STOPS`] of each kind;
    /// none of a kind: black, or opaque).
    pub fn new(colours: &[ColourStop], alphas: &[AlphaStop]) -> Ramp {
        let fix = |v: f32, or: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { or };
        let mut r = Ramp {
            colours: [NO_COLOUR; MAX_STOPS],
            nc: 0,
            alphas: [NO_ALPHA; MAX_STOPS],
            na: 0,
        };
        let mut cs: Vec<ColourStop> = colours
            .iter()
            .take(MAX_STOPS)
            .map(|c| ColourStop {
                at: fix(c.at, 0.0),
                colour: c.colour.map(|v| fix(v, 0.0)),
                mid: fix(c.mid, 0.5).clamp(0.05, 0.95),
            })
            .collect();
        cs.sort_by(|a, b| a.at.total_cmp(&b.at));
        if cs.is_empty() {
            cs.push(NO_COLOUR);
        }
        let mut al: Vec<AlphaStop> = alphas
            .iter()
            .take(MAX_STOPS)
            .map(|a| AlphaStop {
                at: fix(a.at, 0.0),
                alpha: fix(a.alpha, 1.0),
                mid: fix(a.mid, 0.5).clamp(0.05, 0.95),
            })
            .collect();
        al.sort_by(|a, b| a.at.total_cmp(&b.at));
        if al.is_empty() {
            al.push(NO_ALPHA);
        }
        r.nc = cs.len() as u8;
        r.colours[..cs.len()].copy_from_slice(&cs);
        r.na = al.len() as u8;
        r.alphas[..al.len()].copy_from_slice(&al);
        r
    }

    pub fn colours(&self) -> &[ColourStop] {
        &self.colours[..self.nc as usize]
    }

    pub fn alphas(&self) -> &[AlphaStop] {
        &self.alphas[..self.na as usize]
    }

    /// The colour and opacity at `t` (0–1; outside: the ends').
    pub fn sample(&self, t: f32) -> ([f32; 3], f32) {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cs = self.colours();
        let (i, u) = between(cs.len(), |k| cs[k].at, |k| cs[k].mid, t);
        let colour = match u {
            None => cs[i].colour,
            Some(u) => {
                [0, 1, 2].map(|k| cs[i].colour[k] + (cs[i + 1].colour[k] - cs[i].colour[k]) * u)
            }
        };
        let al = self.alphas();
        let (j, v) = between(al.len(), |k| al[k].at, |k| al[k].mid, t);
        let alpha = match v {
            None => al[j].alpha,
            Some(v) => al[j].alpha + (al[j + 1].alpha - al[j].alpha) * v,
        };
        (colour, alpha)
    }

    /// The other way round: the end is the start.
    pub fn reversed(&self) -> Ramp {
        // (a stop's midpoint is towards the next one, which is now the one before it)
        let cs: Vec<ColourStop> = self.colours().to_vec();
        let mut rc: Vec<ColourStop> = cs
            .iter()
            .enumerate()
            .map(|(i, c)| ColourStop {
                at: 1.0 - c.at,
                colour: c.colour,
                mid: if i > 0 { 1.0 - cs[i - 1].mid } else { 0.5 },
            })
            .collect();
        rc.reverse();
        let al: Vec<AlphaStop> = self.alphas().to_vec();
        let mut ra: Vec<AlphaStop> = al
            .iter()
            .enumerate()
            .map(|(i, a)| AlphaStop {
                at: 1.0 - a.at,
                alpha: a.alpha,
                mid: if i > 0 { 1.0 - al[i - 1].mid } else { 0.5 },
            })
            .collect();
        ra.reverse();
        Ramp::new(&rc, &ra)
    }

    /// Its colours at 256 steps (opacity left out): a gradient map's.
    pub fn lut(&self) -> [[u8; 3]; 256] {
        std::array::from_fn(|i| {
            self.sample(i as f32 / 255.0)
                .0
                .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        })
    }

    /// Whether every stop is fully opaque.
    pub fn opaque(&self) -> bool {
        self.alphas().iter().all(|a| a.alpha >= 1.0)
    }
}

/// Which of `n` stops (at `at(k)`, midpoints `mid(k)`) `t` is after, and how far towards
/// the next (None: on or past an end, or exactly on the stop).
fn between(
    n: usize,
    at: impl Fn(usize) -> f32,
    mid: impl Fn(usize) -> f32,
    t: f32,
) -> (usize, Option<f32>) {
    if n == 1 || t <= at(0) {
        return (0, None);
    }
    if t >= at(n - 1) {
        return (n - 1, None);
    }
    let i = (0..n - 1).rfind(|&k| at(k) <= t).unwrap_or(0);
    let span = at(i + 1) - at(i);
    if span <= 1e-6 {
        return (i + 1, None);
    }
    let u = (t - at(i)) / span;
    // (the midpoint: where it's half and half; each side eased straight)
    let m = mid(i);
    let u = if u < m {
        0.5 * u / m
    } else {
        0.5 + 0.5 * (u - m) / (1.0 - m)
    };
    (i, Some(u))
}

/// A gradient's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// along the line from the start to the end
    #[default]
    Linear,
    /// out from the start, round it, to the end's distance
    Radial,
    /// as Linear, mirrored back from the start
    Reflected,
    /// out from the start in a diamond, a corner at the end
    Diamond,
    /// round the start (a cone), starting at the end's direction
    Angle,
}

impl Shape {
    pub const ALL: [Shape; 5] = [
        Shape::Linear,
        Shape::Radial,
        Shape::Reflected,
        Shape::Diamond,
        Shape::Angle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Linear => "Linear",
            Shape::Radial => "Radial",
            Shape::Reflected => "Reflected",
            Shape::Diamond => "Diamond",
            Shape::Angle => "Angle",
        }
    }

    /// As files keep it.
    pub fn id(self) -> &'static str {
        match self {
            Shape::Linear => "linear",
            Shape::Radial => "radial",
            Shape::Reflected => "reflected",
            Shape::Diamond => "diamond",
            Shape::Angle => "angle",
        }
    }

    pub fn from_id(id: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|s| s.id() == id)
    }

    /// Where (x, y) is along a gradient of this shape from `from` to `to` (0–1).
    pub fn t_at(self, from: (f32, f32), to: (f32, f32), x: f32, y: f32) -> f32 {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let len = len2.sqrt();
        let (fx, fy) = (x - from.0, y - from.1);
        let t = match self {
            Shape::Linear => (fx * dx + fy * dy) / len2,
            Shape::Radial => (fx * fx + fy * fy).sqrt() / len,
            Shape::Reflected => ((fx * dx + fy * dy) / len2).abs(),
            Shape::Diamond => {
                // (along the line and across it, each as a share of its length)
                let along = (fx * dx + fy * dy) / len2;
                let across = (fx * -dy + fy * dx) / len2;
                along.abs() + across.abs()
            }
            Shape::Angle => {
                // (counter-clockwise on the screen from the end's direction, as
                // Photoshop's angle gradient goes)
                let a = dy.atan2(dx) - fy.atan2(fx);
                a.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
            }
        };
        t.clamp(0.0, 1.0)
    }
}

/// A pixel's dither (−0.5…0.5 of a step): interleaved gradient noise, so a soft gradient's
/// steps break up evenly with no pattern to see.
pub fn dither(x: i64, y: i64) -> f32 {
    let v = 0.067_110_56 * x as f32 + 0.005_837_15 * y as f32;
    (52.982_918 * v.fract()).fract() - 0.5
}

/// A colour (0–1) dithered at pixel (x, y) by half an 8-bit step either way.
pub fn dithered(c: [f32; 3], x: i64, y: i64) -> [f32; 3] {
    let d = dither(x, y) / 255.0;
    c.map(|v| (v + d).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops(cs: &[(f32, [f32; 3])]) -> Vec<ColourStop> {
        cs.iter()
            .map(|(at, colour)| ColourStop {
                at: *at,
                colour: *colour,
                mid: 0.5,
            })
            .collect()
    }

    #[test]
    fn three_stops_with_their_own_opacity() {
        let r = Ramp::new(
            &stops(&[
                (0.0, [1.0, 0.0, 0.0]),
                (0.5, [0.0, 1.0, 0.0]),
                (1.0, [0.0, 0.0, 1.0]),
            ]),
            &[
                AlphaStop {
                    at: 0.0,
                    alpha: 1.0,
                    mid: 0.5,
                },
                AlphaStop {
                    at: 1.0,
                    alpha: 0.0,
                    mid: 0.5,
                },
            ],
        );
        assert_eq!(r.sample(0.0), ([1.0, 0.0, 0.0], 1.0));
        assert_eq!(r.sample(0.5).0, [0.0, 1.0, 0.0]);
        assert_eq!(r.sample(1.0), ([0.0, 0.0, 1.0], 0.0));
        let (c, a) = r.sample(0.25);
        assert!((c[0] - 0.5).abs() < 1e-5 && (c[1] - 0.5).abs() < 1e-5);
        assert!((a - 0.75).abs() < 1e-5);
    }

    #[test]
    fn a_midpoint_moves_the_half_and_half() {
        let mut cs = stops(&[(0.0, [0.0; 3]), (1.0, [1.0; 3])]);
        cs[0].mid = 0.2;
        let r = Ramp::new(&cs, &[]);
        assert!((r.sample(0.2).0[0] - 0.5).abs() < 1e-5);
        assert!(r.sample(0.1).0[0] < 0.3);
        assert!(r.opaque());
    }

    #[test]
    fn stops_are_put_in_order_and_kept_in_range() {
        let r = Ramp::new(
            &stops(&[
                (0.9, [1.0; 3]),
                (-3.0, [2.0, 0.0, 0.0]),
                (f32::NAN, [0.0; 3]),
            ]),
            &[],
        );
        let at: Vec<f32> = r.colours().iter().map(|c| c.at).collect();
        assert_eq!(at, [0.0, 0.0, 0.9]);
        assert!(
            r.colours()
                .iter()
                .all(|c| c.colour.iter().all(|v| (0.0..=1.0).contains(v)))
        );
        let many = stops(&[(0.5, [0.0; 3]); 40]);
        assert_eq!(Ramp::new(&many, &[]).colours().len(), MAX_STOPS);
    }

    #[test]
    fn reversed_runs_the_other_way() {
        let mut cs = stops(&[
            (0.0, [1.0, 0.0, 0.0]),
            (0.3, [0.0, 1.0, 0.0]),
            (1.0, [0.0, 0.0, 1.0]),
        ]);
        cs[0].mid = 0.25;
        let r = Ramp::new(&cs, &[]);
        let back = r.reversed();
        for k in 0..=20 {
            let t = k as f32 / 20.0;
            let (a, b) = (r.sample(t).0, back.sample(1.0 - t).0);
            for i in 0..3 {
                assert!((a[i] - b[i]).abs() < 1e-4, "{t}: {a:?} {b:?}");
            }
        }
        assert_eq!(back.reversed().colours(), r.colours());
    }

    #[test]
    fn the_five_shapes() {
        let (f, t) = ((50.0, 50.0), (150.0, 50.0));
        assert!((Shape::Linear.t_at(f, t, 100.0, 80.0) - 0.5).abs() < 1e-5);
        assert_eq!(Shape::Linear.t_at(f, t, 0.0, 50.0), 0.0);
        assert!((Shape::Radial.t_at(f, t, 50.0, 100.0) - 0.5).abs() < 1e-5);
        assert!((Shape::Reflected.t_at(f, t, 0.0, 50.0) - 0.5).abs() < 1e-5);
        assert!((Shape::Diamond.t_at(f, t, 75.0, 75.0) - 0.5).abs() < 1e-5);
        // (a circle has the same t all round; a diamond doesn't)
        assert!(Shape::Diamond.t_at(f, t, 85.0, 85.0) > Shape::Radial.t_at(f, t, 85.0, 85.0));
        assert!(Shape::Angle.t_at(f, t, 150.0, 50.0) < 0.01);
        // (counter-clockwise on the screen: below the start is three quarters round)
        assert!((Shape::Angle.t_at(f, t, 50.0, 100.0) - 0.75).abs() < 1e-4);
        assert!((Shape::Angle.t_at(f, t, 0.0, 50.0) - 0.5).abs() < 1e-4);
        for s in Shape::ALL {
            assert_eq!(Shape::from_id(s.id()), Some(s));
        }
    }

    #[test]
    fn dither_is_small_and_averages_out() {
        let mut sum = 0.0;
        for y in 0..64 {
            for x in 0..64 {
                let d = dither(x, y);
                assert!((-0.5..=0.5).contains(&d));
                sum += d;
            }
        }
        assert!((sum / 4096.0).abs() < 0.02, "{sum}");
    }

    #[test]
    fn a_gradient_maps_lut_follows_its_stops() {
        let r = Ramp::new(&stops(&[(0.0, [0.0; 3]), (1.0, [1.0, 0.5, 0.0])]), &[]);
        let l = r.lut();
        assert_eq!(l[0], [0, 0, 0]);
        assert_eq!(l[255], [255, 128, 0]);
    }
}
