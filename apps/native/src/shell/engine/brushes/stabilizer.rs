//! Steady lines, the current app's "pulled string" (`stabilizer.ts`): the brush's tip hangs
//! on a string behind the pen and only moves when the string is pulled tight, so wobbles
//! shorter than the string never reach the paper. Pressure is smoothed the same way. At
//! pen-up the tip catches up to where the pen lifted, so the stroke still ends there. A
//! string of length 0 is no smoothing.

/// A point of the tip: document pixels, pressure 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tip {
    pub x: f32,
    pub y: f32,
    pub p: f32,
}

/// The string's length in screen pixels for an amount (0–1): gentle at first, long at the
/// top (the current app's `stringLength`).
pub fn string_length(amount: f32) -> f32 {
    80.0 * amount.clamp(0.0, 1.0).powf(1.5)
}

/// A tip as the stabilizer keeps it (in f64, as the current app works it out: the points
/// it gives are the same to the last bit).
#[derive(Debug, Clone, Copy, PartialEq)]
struct T64 {
    x: f64,
    y: f64,
    p: f64,
}

impl T64 {
    fn of(t: Tip) -> T64 {
        T64 {
            x: t.x as f64,
            y: t.y as f64,
            p: t.p as f64,
        }
    }
    fn tip(self) -> Tip {
        Tip {
            x: self.x as f32,
            y: self.y as f32,
            p: self.p as f32,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stabilizer {
    /// the string, document pixels (0: the tip is the pen)
    pub length: f32,
    /// where the brush is
    tip: Option<T64>,
    /// where the pen last was
    last: Option<T64>,
}

impl Stabilizer {
    /// A stroke starts at `at`.
    pub fn reset(&mut self, at: Option<Tip>) {
        self.tip = at.map(T64::of);
        self.last = self.tip;
    }

    /// The pen moved: where the tip goes, or None while the string is slack.
    pub fn push(&mut self, x: f32, y: f32, p: f32) -> Option<Tip> {
        let now = T64::of(Tip { x, y, p });
        self.last = Some(now);
        let tip = match self.tip {
            Some(t) if self.length > 0.0 => t,
            _ => {
                self.tip = Some(now);
                return Some(now.tip());
            }
        };
        let (dx, dy) = (now.x - tip.x, now.y - tip.y);
        let d = dx.hypot(dy);
        let len = self.length as f64;
        if d <= len {
            return None;
        }
        // pulled tight: the tip moves straight towards the pen, the string's length behind
        let moved = d - len;
        let k = moved / d;
        // the pressure follows as far as the tip went, against the string
        let f = moved / (moved + len);
        let t = T64 {
            x: tip.x + dx * k,
            y: tip.y + dy * k,
            p: tip.p + (now.p - tip.p) * f,
        };
        self.tip = Some(t);
        Some(t.tip())
    }

    /// Stroke preview (S19-T18): where the brush is and where the pen is, while the string
    /// trails it (none with no string, or with the tip on the pen). The tip's catch-up at
    /// pen-up runs straight along this line, so the finished stroke ends as previewed.
    pub fn trail(&self) -> Option<(Tip, Tip)> {
        let (Some(tip), Some(last)) = (self.tip, self.last) else {
            return None;
        };
        if self.length <= 0.0 || (last.x - tip.x).hypot(last.y - tip.y) < 0.5 {
            return None;
        }
        Some((tip.tip(), last.tip()))
    }

    /// Pen-up: the tip's way to where the pen stopped (`step` document pixels apart; none
    /// when it's there).
    pub fn catch_up(&mut self, step: f32) -> Vec<Tip> {
        let (Some(tip), Some(last)) = (self.tip, self.last) else {
            return Vec::new();
        };
        let d = (last.x - tip.x).hypot(last.y - tip.y);
        if d < 0.01 && (last.p - tip.p).abs() < 0.001 {
            return Vec::new();
        }
        let n = (d / (step as f64).max(0.5)).ceil().clamp(1.0, 32.0) as usize;
        let out = (1..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                T64 {
                    x: tip.x + (last.x - tip.x) * t,
                    y: tip.y + (last.y - tip.y) * t,
                    p: tip.p + (last.p - tip.p) * t,
                }
                .tip()
            })
            .collect();
        self.tip = Some(last);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_runs_from_the_tip_to_the_pen_and_the_stroke_ends_on_it() {
        let mut s = Stabilizer {
            length: 10.0,
            ..Default::default()
        };
        s.reset(None);
        let p = |x: f32, y: f32| (x, y);
        assert!(s.trail().is_none());
        s.push(0.0, 0.0, 0.5);
        for k in 1..=30 {
            s.push(k as f32, (k as f32 * 0.3).sin() * 4.0, 0.5);
        }
        let (tip, pen) = s.trail().expect("the string trails the pen");
        assert!(((pen.x - tip.x).hypot(pen.y - tip.y) - 10.0).abs() < 0.01);
        assert_eq!(p(pen.x, pen.y), p(30.0, (30.0f32 * 0.3).sin() * 4.0));
        // the catch-up lies on the previewed line and ends at the pen
        let way = s.catch_up(2.0);
        for q in &way {
            let cross = (pen.x - tip.x) * (q.y - tip.y) - (pen.y - tip.y) * (q.x - tip.x);
            assert!(cross.abs() < 0.01, "off the preview: {q:?}");
        }
        let end = way.last().unwrap();
        assert_eq!(p(end.x, end.y), p(pen.x, pen.y));
        assert!(s.trail().is_none());
        // no string, no preview
        let mut none = Stabilizer::default();
        none.reset(None);
        none.push(0.0, 0.0, 0.5);
        none.push(40.0, 0.0, 0.5);
        assert!(none.trail().is_none());
    }

    #[test]
    fn no_string_is_the_pen() {
        let mut s = Stabilizer::default();
        s.reset(Some(Tip {
            x: 0.0,
            y: 0.0,
            p: 0.5,
        }));
        assert_eq!(
            s.push(3.0, 4.0, 0.7),
            Some(Tip {
                x: 3.0,
                y: 4.0,
                p: 0.7
            })
        );
        assert!(s.catch_up(4.0).is_empty());
    }

    #[test]
    fn the_tip_trails_by_the_string_and_catches_up() {
        let mut s = Stabilizer {
            length: 10.0,
            ..Default::default()
        };
        s.reset(Some(Tip {
            x: 0.0,
            y: 0.0,
            p: 0.0,
        }));
        // slack: nothing
        assert_eq!(s.push(6.0, 0.0, 1.0), None);
        // pulled: 10 px behind
        let t = s.push(30.0, 0.0, 1.0).unwrap();
        assert!((t.x - 20.0).abs() < 1e-5 && t.y == 0.0);
        // pressure: as far as the tip went against the string (20 / 30)
        assert!((t.p - 2.0 / 3.0).abs() < 1e-5, "{}", t.p);
        let rest = s.catch_up(4.0);
        assert_eq!(rest.len(), 3);
        assert_eq!(rest.last().unwrap().x, 30.0);
        assert_eq!(rest.last().unwrap().p, 1.0);
        assert!(s.catch_up(4.0).is_empty());
    }

    #[test]
    fn its_length_grows_gently() {
        assert_eq!(string_length(0.0), 0.0);
        assert_eq!(string_length(1.0), 80.0);
        assert!((string_length(0.5) - 28.284271).abs() < 1e-4);
        assert_eq!(string_length(3.0), 80.0);
    }
}
