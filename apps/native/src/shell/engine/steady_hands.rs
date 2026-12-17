//! Steady hands (S15-T18): for a hand that shakes. A tremor draws a line that wobbles
//! side to side and doubles back on itself in small steps; this takes both out while
//! keeping where the line goes.
//!
//! - **Wobbles and small reversals let go:** a point closer than a dead zone to the last
//!   one kept is skipped, and so is a short step back against the way the line was going.
//! - **Averaged along the line, not in time:** the points kept are laid every 1.5 screen
//!   pixels along the line, and each is a Gaussian average of those either side of it, the
//!   same each way, so the line neither trails behind nor drifts off. A tremor at drawing
//!   speed is a ripple a few tens of pixels long: averaging over 20 pixels either side (at
//!   full strength) evens it out, while a long curve keeps its shape. (The motion filter
//!   that follows still evens out the pen's own jitter.)
//! - The cost: the line is drawn up to about 40 screen pixels behind the pen at full
//!   strength, and catches up when the pen lifts. Sizes are screen pixels, so it feels the
//!   same at every zoom.

use std::collections::VecDeque;

use super::StrokePoint;

/// The most the line is averaged over either side (one sigma, screen px), at full strength.
pub(super) const SIGMA_MAX: f32 = 20.0;
/// How far apart the points it lays along the line are (screen px).
const STEP: f32 = 1.5;

#[derive(Debug, Default)]
pub(super) struct SteadyHands {
    /// document px: a move closer than this to the last point kept is a wobble
    dead: f32,
    /// document px between the points laid along the line
    step: f32,
    /// points averaged either side, and their weights (index 0: the point itself)
    reach: usize,
    weights: Vec<f32>,
    /// the last point kept, and the way the line was going then
    kept: Option<StrokePoint>,
    dir: Option<(f32, f32)>,
    /// time since the last point kept (s), shared out over the points it lays
    since: f64,
    /// the points laid and not let out yet (and how many came before them), how many are out
    pts: VecDeque<StrokePoint>,
    first: usize,
    out: usize,
}

impl SteadyHands {
    /// At `amount` (0–1; 0: off) for a view zoomed `zoom` times.
    pub(super) fn new(amount: f32, zoom: f32) -> SteadyHands {
        let a = if amount.is_finite() {
            amount.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if a <= 0.0 {
            return SteadyHands::default();
        }
        let z = if zoom.is_finite() {
            zoom.max(0.01)
        } else {
            1.0
        };
        let step = STEP / z;
        let sigma = (a * SIGMA_MAX / z).max(step);
        let reach = (2.0 * sigma / step).round() as usize;
        let weights = (0..=reach)
            .map(|k| {
                let d = k as f32 * step;
                (-(d * d) / (2.0 * sigma * sigma)).exp()
            })
            .collect();
        SteadyHands {
            dead: (1.0 + 3.0 * a) / z,
            step,
            reach,
            weights,
            ..Default::default()
        }
    }

    /// Whether it's on.
    pub(super) fn on(&self) -> bool {
        self.step > 0.0
    }

    /// A point of the stroke in; the steadied points it lets out.
    pub(super) fn push(&mut self, q: StrokePoint) -> Vec<StrokePoint> {
        let (x, y, p, tilt, dt) = q;
        self.since += dt;
        let Some(k) = self.kept else {
            self.kept = Some(q);
            self.pts.push_back((x, y, p, tilt, self.since));
            self.since = 0.0;
            return self.emit(false);
        };
        let (dx, dy) = (x - k.0, y - k.1);
        let dist = dx.hypot(dy);
        // (a wobble, or a small step back the way it came)
        if dist < self.dead {
            return Vec::new();
        }
        if let Some(d) = self.dir
            && (dx * d.0 + dy * d.1) / dist < -0.3
            && dist < 3.0 * self.dead
        {
            return Vec::new();
        }
        self.dir = Some((dx / dist, dy / dist));
        let Some(&last) = self.pts.back() else {
            return Vec::new();
        };
        // points laid every step from the last one, the pressure and tilt carried between
        // the two points kept
        let before = self.pts.len();
        let (mut px, mut py) = (last.0, last.1);
        loop {
            let (ex, ey) = (x - px, y - py);
            let d = ex.hypot(ey);
            if d < self.step {
                break;
            }
            px += ex / d * self.step;
            py += ey / d * self.step;
            let t = (((px - k.0) * dx + (py - k.1) * dy) / (dist * dist)).clamp(0.0, 1.0);
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            self.pts.push_back((
                px,
                py,
                lerp(k.2, p),
                (lerp(k.3.0, tilt.0), lerp(k.3.1, tilt.1)),
                0.0,
            ));
        }
        let laid = self.pts.len() - before;
        if laid > 0 {
            let each = self.since / laid as f64;
            for q in self.pts.iter_mut().skip(before) {
                q.4 = each;
            }
            self.since = 0.0;
        }
        self.kept = Some(q);
        self.emit(false)
    }

    /// The stroke's end: the rest let out, the line ending where the pen was last kept.
    pub(super) fn end(&mut self) -> Vec<StrokePoint> {
        if let (Some(k), Some(&last)) = (self.kept, self.pts.back())
            && (k.0 - last.0).hypot(k.1 - last.1) > 1e-3
        {
            self.pts.push_back((k.0, k.1, k.2, k.3, self.since));
            self.since = 0.0;
        }
        self.emit(true)
    }

    /// The points whose neighbours are all in (`all`: every one left), averaged.
    fn emit(&mut self, all: bool) -> Vec<StrokePoint> {
        let mut out = Vec::new();
        while self.out < self.first + self.pts.len()
            && (all || self.out + self.reach < self.first + self.pts.len())
        {
            out.push(self.at(self.out));
            self.out += 1;
        }
        while self.first + self.reach < self.out && !self.pts.is_empty() {
            self.pts.pop_front();
            self.first += 1;
        }
        out
    }

    /// Point `i` averaged with those either side, as far each way as there are both.
    fn at(&self, i: usize) -> StrokePoint {
        let get = |k: usize| self.pts[k - self.first];
        let last = self.first + self.pts.len() - 1;
        let (x, y, p, tilt, dt) = get(i);
        let r = self.reach.min(i).min(last - i);
        if r == 0 {
            return (x, y, p, tilt, dt);
        }
        let (mut sx, mut sy, mut sw) = (0.0f32, 0.0f32, 0.0f32);
        for (k, &w) in self.weights.iter().enumerate().take(r + 1) {
            let both = [i - k, i + k];
            for &j in if k == 0 { &both[..1] } else { &both[..] } {
                let q = get(j);
                (sx, sy, sw) = (sx + q.0 * w, sy + q.1 * w, sw + w);
            }
        }
        (sx / sw, sy / sw, p, tilt, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number from −1 to 1, the same every run.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = (1_103_515_245 * self.0 + 12_345) % (1 << 31);
            self.0 as f32 / (1u64 << 31) as f32 * 2.0 - 1.0
        }
    }

    /// A circle of radius 200 drawn in `secs` at 240 samples a second, with a 7 Hz tremor
    /// of `trem` px across the line, half that along it, and 1.5 px of jitter.
    fn shaky_circle(secs: f32, trem: f32) -> Vec<StrokePoint> {
        let mut r = Lcg(7);
        let n = (240.0 * secs) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / 240.0;
                let a = std::f32::consts::TAU * t / secs;
                let (c, s) = (a.cos(), a.sin());
                let across = trem * (std::f32::consts::TAU * 7.0 * t).sin() + 1.5 * r.next();
                let along = 0.5 * trem * (std::f32::consts::TAU * 9.1 * t + 1.0).sin();
                (
                    200.0 * c + c * across - s * along,
                    200.0 * s + s * across + c * along,
                    0.5,
                    (0.0, 0.0),
                    1.0 / 240.0,
                )
            })
            .collect()
    }

    /// How far the points are from the circle (mean px), and the share of turns the wrong
    /// way (a circle drawn this way only turns left).
    fn score(pts: &[StrokePoint]) -> (f32, f32) {
        let dev = pts
            .iter()
            .map(|q| (q.0.hypot(q.1) - 200.0).abs())
            .sum::<f32>()
            / pts.len() as f32;
        let mut wrong = 0;
        for w in pts.windows(3) {
            let (a, b) = (
                (w[1].0 - w[0].0, w[1].1 - w[0].1),
                (w[2].0 - w[1].0, w[2].1 - w[1].1),
            );
            if a.0 * b.1 - a.1 * b.0 < 0.0 {
                wrong += 1;
            }
        }
        (dev, wrong as f32 / (pts.len() - 2) as f32)
    }

    fn steadied(pts: &[StrokePoint], amount: f32) -> Vec<StrokePoint> {
        let mut s = SteadyHands::new(amount, 1.0);
        let mut out: Vec<StrokePoint> = pts.iter().flat_map(|q| s.push(*q)).collect();
        out.extend(s.end());
        out
    }

    /// Done when (S15-T18): a drawing with simulated tremor gives clean lines.
    #[test]
    fn a_shaky_circle_comes_out_clean() {
        let raw = shaky_circle(6.0, 4.0);
        let (raw_dev, raw_wrong) = score(&raw);
        assert!(raw_dev > 2.0 && raw_wrong > 0.3, "{raw_dev} {raw_wrong}");
        let out = steadied(&raw, 1.0);
        let (dev, wrong) = score(&out);
        assert!(dev < 1.0, "off the circle by {dev} px (raw {raw_dev})");
        assert!(
            wrong < 0.1,
            "turned the wrong way {wrong} of the time (raw {raw_wrong})"
        );
        // it ends where the pen lifted, and starts where it went down
        let (a, b) = (out[0], *out.last().unwrap());
        assert!((a.0 - raw[0].0).abs() < 1e-3 && (a.1 - raw[0].1).abs() < 1e-3);
        let end = raw.last().unwrap();
        assert!((b.0 - end.0).hypot(b.1 - end.1) < 15.0, "{b:?} {end:?}");
        // a little steadies a little
        let (some, _) = score(&steadied(&raw, 0.5));
        assert!(some < raw_dev && some > dev * 0.5, "{some}");
    }

    #[test]
    fn off_lets_everything_through_and_zoom_keeps_it_on_screen() {
        let s = SteadyHands::new(0.0, 1.0);
        assert!(!s.on());
        // the same strength at 2× zoom averages over half the document pixels
        let (a, b) = (SteadyHands::new(1.0, 1.0), SteadyHands::new(1.0, 2.0));
        assert!((a.step - 2.0 * b.step).abs() < 1e-6 && (a.dead - 2.0 * b.dead).abs() < 1e-6);
        assert_eq!(a.reach, b.reach);
    }

    #[test]
    fn pressure_and_time_are_carried_along() {
        let mut s = SteadyHands::new(0.5, 1.0);
        let mut out = Vec::new();
        for i in 0..200 {
            let t = i as f32 / 199.0;
            out.extend(s.push((i as f32 * 2.0, 0.0, t, (t, -t), 0.004)));
        }
        out.extend(s.end());
        // pressure rises along the line; the time adds up to the stroke's
        assert!(out.windows(2).all(|w| w[1].2 >= w[0].2 - 1e-4));
        let total: f64 = out.iter().map(|q| q.4).sum();
        assert!((total - 199.0 * 0.004).abs() < 0.01, "{total}");
        assert!((out.last().unwrap().2 - 1.0).abs() < 0.02);
    }
}
