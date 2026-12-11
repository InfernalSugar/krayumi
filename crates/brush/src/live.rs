//! Live watercolour (S19-T08): paint that keeps flowing and drying after the stroke, after
//! Curtis et al.'s "Computer-generated watercolor" (1997), simplified to run on the
//! processor: a grid over the wet area holds each cell's water, its flow, the pigment
//! carried in the water and the pigment settled into the paper.
//!
//! Each step:
//! - **Flow**: water runs from deeper to shallower cells and downhill when the canvas is
//!   tilted, carrying its pigment with it. Wet paint creeps into dry paper only where it's
//!   wet enough, and slowly, so washes bleed in soft blooms.
//! - **Edge darkening**: pigment drifts to where the wash meets dry paper, so it dries
//!   with a darker rim.
//! - **Settling and granulation**: pigment settles out of the water into the paper,
//!   faster in the paper's hollows (a fixed paper texture), so it dries speckled.
//! - **Drying**: water evaporates (fastest at the edges); a dry cell keeps all its
//!   pigment. After the drying time every cell is dry.
//!
//! Everything is a fixed step at a time with no clock and no randomness (the paper is a
//! fixed pattern of the canvas position), so the same paint and the same events give the
//! same picture anywhere.

/// How live paint behaves (each 0–1, but the drying time in steps).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveCfg {
    /// how readily the water flows and bleeds
    pub flow: f32,
    /// how speckled the pigment settles
    pub granulation: f32,
    /// how dark the rim dries
    pub edge: f32,
    /// steps until it's all dry (30 a second)
    pub life: u32,
}

impl Default for LiveCfg {
    fn default() -> Self {
        LiveCfg {
            flow: 0.6,
            granulation: 0.4,
            edge: 0.5,
            life: 300,
        }
    }
}

/// Steps a second (the app runs them at this pace; a drying time in seconds is this many).
pub const STEPS_PER_SECOND: u32 = 30;

/// Water below this counts as dry.
const DRY: f32 = 0.004;
/// Water needed before a wet cell spreads into dry paper.
const BLEED_FROM: f32 = 0.12;

/// A wet area: its grid (`w` × `h` cells of `cell` × `cell` canvas pixels, from canvas
/// pixel `x0`, `y0`) and what each cell holds.
#[derive(Debug, Clone)]
pub struct Wet {
    pub x0: i32,
    pub y0: i32,
    pub w: usize,
    pub h: usize,
    pub cell: usize,
    /// water depth (0: dry)
    water: Vec<f32>,
    /// flow, cells a step
    u: Vec<f32>,
    v: Vec<f32>,
    /// pigment carried in the water, and settled, premultiplied RGBA (0–1)
    pig: Vec<[f32; 4]>,
    dep: Vec<[f32; 4]>,
    /// the paper's height (0–1): hollows hold more pigment
    paper: Vec<f32>,
    /// which way the canvas tilts (downhill: +x right, +y down), 0–1 each way
    pub tilt: [f32; 2],
    /// steps taken, and when it's all dry
    pub age: u32,
}

/// The paper's texture at a canvas cell: a fixed, rough pattern (two octaves of hashed
/// value noise).
fn paper_at(cx: i32, cy: i32) -> f32 {
    let h = |x: i32, y: i32| {
        let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        n ^= n >> 15;
        n = n.wrapping_mul(0x2C1B_3C6D);
        n ^= n >> 13;
        (n >> 8) as f32 / (1u32 << 24) as f32
    };
    let smooth = |x: i32, y: i32, s: i32| {
        let (fx, fy) = (x.div_euclid(s), y.div_euclid(s));
        let (tx, ty) = (
            x.rem_euclid(s) as f32 / s as f32,
            y.rem_euclid(s) as f32 / s as f32,
        );
        let a = h(fx, fy) + (h(fx + 1, fy) - h(fx, fy)) * tx;
        let b = h(fx, fy + 1) + (h(fx + 1, fy + 1) - h(fx, fy + 1)) * tx;
        a + (b - a) * ty
    };
    0.6 * smooth(cx, cy, 5) + 0.3 * smooth(cx, cy, 2) + 0.1 * h(cx, cy)
}

impl Wet {
    /// A dry grid over canvas pixels `x0..x0 + w * cell`, `y0..`.
    pub fn new(x0: i32, y0: i32, w: usize, h: usize, cell: usize) -> Wet {
        let n = w * h;
        let mut paper = Vec::with_capacity(n);
        for y in 0..h {
            for x in 0..w {
                paper.push(paper_at(
                    x0 / cell as i32 + x as i32,
                    y0 / cell as i32 + y as i32,
                ));
            }
        }
        Wet {
            x0,
            y0,
            w,
            h,
            cell: cell.max(1),
            water: vec![0.0; n],
            u: vec![0.0; n],
            v: vec![0.0; n],
            pig: vec![[0.0; 4]; n],
            dep: vec![[0.0; 4]; n],
            paper,
            tilt: [0.0; 2],
            age: 0,
        }
    }

    /// Paint laid at a cell: premultiplied pigment and its water.
    pub fn add(&mut self, x: usize, y: usize, pigment: [f32; 4], water: f32) {
        if x >= self.w || y >= self.h {
            return;
        }
        let i = y * self.w + x;
        for k in 0..4 {
            self.pig[i][k] += pigment[k];
        }
        self.water[i] += water.max(0.0);
        self.age = 0;
    }

    /// Whether any of it is still wet.
    pub fn wet(&self) -> bool {
        self.water.iter().any(|&h| h > DRY)
    }

    /// A cell's paint as it shows now: settled plus carried, premultiplied, alpha at most 1.
    pub fn paint(&self, i: usize) -> [f32; 4] {
        let (d, p) = (self.dep[i], self.pig[i]);
        let mut c = [d[0] + p[0], d[1] + p[1], d[2] + p[2], d[3] + p[3]];
        if c[3] > 1.0 {
            let k = 1.0 / c[3];
            for v in &mut c {
                *v *= k;
            }
        }
        c
    }

    /// One step. Whether it's still wet after it.
    pub fn step(&mut self, cfg: &LiveCfg) -> bool {
        let (w, h) = (self.w, self.h);
        let n = w * h;
        let idx = |x: usize, y: usize| y * w + x;
        let flow = 0.05 + 0.2 * cfg.flow;
        // (only the wet part and a cell round it: the rest of the grid can't change)
        let (mut ax0, mut ay0, mut ax1, mut ay1) = (w, h, 0, 0);
        for y in 0..h {
            let row = &self.water[y * w..(y + 1) * w];
            if let (Some(a), Some(b)) = (
                row.iter().position(|&v| v > DRY),
                row.iter().rposition(|&v| v > DRY),
            ) {
                ax0 = ax0.min(a);
                ax1 = ax1.max(b + 1);
                ay0 = ay0.min(y);
                ay1 = ay1.max(y + 1);
            }
        }
        if ax1 <= ax0 {
            self.age += 1;
            return false;
        }
        let (ax0, ay0) = (ax0.saturating_sub(2), ay0.saturating_sub(2));
        let (ax1, ay1) = ((ax1 + 2).min(w), (ay1 + 2).min(h));
        // the flow follows the water's slope and the tilt, and slows
        for y in ay0..ay1 {
            for x in ax0..ax1 {
                let i = idx(x, y);
                if self.water[i] <= DRY {
                    self.u[i] = 0.0;
                    self.v[i] = 0.0;
                    continue;
                }
                let at = |xx: usize, yy: usize| self.water[idx(xx, yy)];
                let l = if x > 0 { at(x - 1, y) } else { self.water[i] };
                let r = if x + 1 < w {
                    at(x + 1, y)
                } else {
                    self.water[i]
                };
                let t = if y > 0 { at(x, y - 1) } else { self.water[i] };
                let b = if y + 1 < h {
                    at(x, y + 1)
                } else {
                    self.water[i]
                };
                self.u[i] = 0.85 * self.u[i] + 0.25 * (self.tilt[0] - (r - l) * 0.5);
                self.v[i] = 0.85 * self.v[i] + 0.25 * (self.tilt[1] - (b - t) * 0.5);
            }
        }
        // how much water leaves each cell for each neighbour (right, down, left, up)
        let mut out = vec![[0f32; 4]; n];
        for y in ay0..ay1 {
            for x in ax0..ax1 {
                let i = idx(x, y);
                let hi = self.water[i];
                if hi <= DRY {
                    continue;
                }
                let mut f = [0f32; 4];
                let dirs = [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)];
                for (k, (dx, dy)) in dirs.iter().enumerate() {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = idx(nx as usize, ny as usize);
                    let hj = self.water[j];
                    let push = (self.u[i] * *dx as f32 + self.v[i] * *dy as f32).max(0.0);
                    let mut q = flow * ((hi - hj).max(0.0) * 0.5 + push * hi);
                    if hj <= DRY {
                        // (dry paper drinks slowly, and only from a wet enough wash)
                        q = if hi > BLEED_FROM { q * 0.3 } else { 0.0 };
                    }
                    f[k] = q;
                }
                let total: f32 = f.iter().sum();
                let most = hi * 0.45;
                if total > most {
                    let k = most / total;
                    for v in &mut f {
                        *v *= k;
                    }
                }
                out[i] = f;
            }
        }
        let mut water = self.water.clone();
        let mut pig = self.pig.clone();
        for y in ay0..ay1 {
            for x in ax0..ax1 {
                let i = idx(x, y);
                let hi = self.water[i];
                if hi <= DRY {
                    continue;
                }
                let dirs = [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)];
                for (k, (dx, dy)) in dirs.iter().enumerate() {
                    let q = out[i][k];
                    if q <= 0.0 {
                        continue;
                    }
                    let j = idx((x as i32 + dx) as usize, (y as i32 + dy) as usize);
                    let share = q / hi;
                    water[i] -= q;
                    water[j] += q;
                    for c in 0..4 {
                        let m = self.pig[i][c] * share;
                        pig[i][c] -= m;
                        pig[j][c] += m;
                    }
                }
            }
        }
        self.water = water;
        self.pig = pig;
        // the rim: pigment drifts from a cell to its neighbours at the wash's edge, and the
        // edge dries faster
        let edge_cell = |water: &[f32], x: usize, y: usize| {
            let i = idx(x, y);
            water[i] > DRY
                && [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        nx < 0
                            || ny < 0
                            || nx >= w as i32
                            || ny >= h as i32
                            || water[idx(nx as usize, ny as usize)] <= DRY
                    })
        };
        let mut edges = vec![false; n];
        for y in ay0..ay1 {
            for x in ax0..ax1 {
                edges[idx(x, y)] = edge_cell(&self.water, x, y);
            }
        }
        if cfg.edge > 0.0 {
            let mut pig = self.pig.clone();
            for y in ay0..ay1 {
                for x in ax0..ax1 {
                    let i = idx(x, y);
                    if !edges[i] {
                        continue;
                    }
                    for (dx, dy) in [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let j = idx(nx as usize, ny as usize);
                        if self.water[j] > DRY && !edges[j] {
                            for c in 0..4 {
                                let m = self.pig[j][c] * 0.02 * cfg.edge;
                                pig[j][c] -= m;
                                pig[i][c] += m;
                            }
                        }
                    }
                }
            }
            self.pig = pig;
        }
        // granulation: carried pigment drifts into the paper's hollows (the lowest
        // neighbour), so it settles speckled
        if cfg.granulation > 0.0 {
            let mut pig = self.pig.clone();
            for y in ay0..ay1 {
                for x in ax0..ax1 {
                    let i = idx(x, y);
                    if self.water[i] <= DRY {
                        continue;
                    }
                    let mut low = (i, self.paper[i]);
                    for (dx, dy) in [(1i32, 0i32), (0, 1), (-1, 0), (0, -1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let j = idx(nx as usize, ny as usize);
                        if self.water[j] > DRY && self.paper[j] < low.1 {
                            low = (j, self.paper[j]);
                        }
                    }
                    if low.0 != i {
                        let k = 0.025 * cfg.granulation * (self.paper[i] - low.1).min(1.0) * 4.0;
                        for c in 0..4 {
                            let m = self.pig[i][c] * k.min(0.5);
                            pig[i][c] -= m;
                            pig[low.0][c] += m;
                        }
                    }
                }
            }
            self.pig = pig;
        }
        // drying and settling
        self.age += 1;
        let life = cfg.life.max(1) as f32;
        let evap = 1.0 / life;
        let all_dry = self.age >= cfg.life;
        for i in (ay0..ay1).flat_map(|y| (ax0..ax1).map(move |x| y * w + x)) {
            if self.water[i] <= DRY {
                continue;
            }
            let e = if edges[i] { evap * 2.0 } else { evap } * (0.5 + self.water[i]);
            self.water[i] = (self.water[i] - e).max(0.0);
            let grain = 1.0 + cfg.granulation * 2.0 * (0.5 - self.paper[i]);
            let rate = (0.015 * grain).clamp(0.0, 1.0);
            let dried = self.water[i] <= DRY || all_dry;
            for c in 0..4 {
                let m = if dried {
                    self.pig[i][c]
                } else {
                    self.pig[i][c] * rate
                };
                self.dep[i][c] += m;
                self.pig[i][c] -= m;
            }
            if dried {
                self.water[i] = 0.0;
                self.u[i] = 0.0;
                self.v[i] = 0.0;
            }
        }
        self.wet()
    }

    /// Dried at once: every cell's pigment settled where it is.
    pub fn dry_now(&mut self) {
        for i in 0..self.water.len() {
            for c in 0..4 {
                self.dep[i][c] += self.pig[i][c];
            }
            self.pig[i] = [0.0; 4];
            self.water[i] = 0.0;
            self.u[i] = 0.0;
            self.v[i] = 0.0;
        }
    }

    /// The cells within `r` canvas pixels of canvas point (`x`, `y`), each with how near the
    /// middle it is (1 there, 0 at the edge).
    fn around(&self, x: f32, y: f32, r: f32) -> Vec<(usize, f32)> {
        let c = self.cell as f32;
        let (cx, cy) = ((x - self.x0 as f32) / c, (y - self.y0 as f32) / c);
        let rc = (r / c).max(0.5);
        let mut out = Vec::new();
        let (y0, y1) = ((cy - rc).floor().max(0.0) as i64, (cy + rc).ceil() as i64);
        let (x0, x1) = ((cx - rc).floor().max(0.0) as i64, (cx + rc).ceil() as i64);
        for yy in y0..=y1.min(self.h as i64 - 1) {
            for xx in x0..=x1.min(self.w as i64 - 1) {
                let d = ((xx as f32 + 0.5 - cx).hypot(yy as f32 + 0.5 - cy)) / rc;
                if d < 1.0 {
                    out.push((yy as usize * self.w + xx as usize, 1.0 - d));
                }
            }
        }
        out
    }

    /// A hair dryer over (`x`, `y`), `r` canvas pixels round: the water there goes (by
    /// `k`, 0–1), the pigment settling where it is.
    pub fn dry_at(&mut self, x: f32, y: f32, r: f32, k: f32) {
        for (i, f) in self.around(x, y, r) {
            // (all of `k` over the inner half, fading to the edge)
            let take = (k * f * 2.0).clamp(0.0, 1.0);
            self.water[i] *= 1.0 - take;
            if self.water[i] <= DRY {
                for c in 0..4 {
                    self.dep[i][c] += self.pig[i][c];
                }
                self.pig[i] = [0.0; 4];
                self.water[i] = 0.0;
            }
        }
    }

    /// A dry brush or a tissue over (`x`, `y`): it soaks up water and the pigment in it
    /// (by `k`), and lifts a little of what's settled.
    pub fn lift_at(&mut self, x: f32, y: f32, r: f32, k: f32) {
        for (i, f) in self.around(x, y, r) {
            let take = (k * f * 2.0).clamp(0.0, 1.0);
            self.water[i] *= 1.0 - take;
            for c in 0..4 {
                self.pig[i][c] *= 1.0 - take;
                self.dep[i][c] *= 1.0 - take * 0.25;
            }
        }
    }

    /// The water at canvas pixel (`x`, `y`) (0 outside the grid).
    pub fn water_at(&self, x: i32, y: i32) -> f32 {
        let (cx, cy) = (
            (x - self.x0) / self.cell as i32,
            (y - self.y0) / self.cell as i32,
        );
        if cx < 0
            || cy < 0
            || cx as usize >= self.w
            || cy as usize >= self.h
            || x < self.x0
            || y < self.y0
        {
            return 0.0;
        }
        self.water[cy as usize * self.w + cx as usize]
    }

    /// All the pigment there is, carried and settled (it neither appears nor vanishes as
    /// it flows), as premultiplied alpha summed over the cells.
    pub fn pigment(&self) -> f32 {
        self.pig.iter().chain(&self.dep).map(|p| p[3]).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blob of wet blue paint in the middle of a 40 × 40 grid.
    fn blob(water: f32) -> Wet {
        let mut w = Wet::new(0, 0, 40, 40, 2);
        for y in 16..24 {
            for x in 16..24 {
                w.add(x, y, [0.1, 0.2, 0.6, 0.6], water);
            }
        }
        w
    }

    fn spread(w: &Wet) -> usize {
        (0..w.w * w.h).filter(|&i| w.paint(i)[3] > 0.02).count()
    }

    #[test]
    fn a_wet_wash_keeps_spreading_and_then_dries() {
        let cfg = LiveCfg {
            life: 120,
            ..LiveCfg::default()
        };
        let mut w = blob(0.6);
        let at_first = spread(&w);
        let pigment = w.pigment();
        for _ in 0..30 {
            assert!(w.step(&cfg));
        }
        let later = spread(&w);
        assert!(later > at_first + 10, "{at_first} → {later}");
        // pigment neither appears nor vanishes as it flows
        assert!((w.pigment() - pigment).abs() < pigment * 1e-3);
        // and it dries by its time
        let mut steps = 30;
        while w.step(&cfg) {
            steps += 1;
            assert!(steps <= 120, "still wet after its drying time");
        }
        assert!(!w.wet());
        let dried = spread(&w);
        for _ in 0..20 {
            w.step(&cfg);
        }
        assert_eq!(spread(&w), dried, "dry paint doesn't move");
    }

    #[test]
    fn tilting_runs_the_paint_downhill() {
        let cfg = LiveCfg {
            life: 400,
            ..LiveCfg::default()
        };
        let mut w = blob(0.8);
        w.tilt = [0.0, 1.0];
        for _ in 0..60 {
            w.step(&cfg);
        }
        // the pigment's middle has moved down (+y)
        let (mut m, mut n) = (0.0, 0.0);
        for i in 0..w.w * w.h {
            let a = w.paint(i)[3];
            m += a * (i / w.w) as f32;
            n += a;
        }
        assert!(m / n > 21.0, "middle at {}", m / n);
    }

    #[test]
    fn the_rim_dries_darker_than_the_middle() {
        let cfg = LiveCfg {
            life: 200,
            edge: 1.0,
            granulation: 0.0,
            flow: 0.2,
        };
        let mut w = blob(0.3);
        while w.step(&cfg) {}
        let a = |x: usize, y: usize| w.paint(y * w.w + x)[3];
        // a rim cell (the blob's edge, where it met dry paper) against the middle
        let rim = (14..26)
            .map(|x| a(x, 15).max(a(x, 16)))
            .fold(0.0f32, f32::max);
        assert!(rim > a(20, 20) * 1.1, "rim {rim} middle {}", a(20, 20));
    }

    #[test]
    fn granulation_speckles_an_even_wash() {
        let flat = |g: f32| {
            let cfg = LiveCfg {
                life: 120,
                granulation: g,
                edge: 0.0,
                flow: 0.1,
            };
            let mut w = blob(0.3);
            while w.step(&cfg) {}
            let v: Vec<f32> = (17..23)
                .flat_map(|y| (17..23).map(move |x| (x, y)))
                .map(|(x, y)| w.paint(y * w.w + x)[3])
                .collect();
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            v.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / v.len() as f32
        };
        assert!(
            flat(1.0) > flat(0.0) * 1.5,
            "{} vs {}",
            flat(1.0),
            flat(0.0)
        );
    }

    #[test]
    fn drying_and_lifting() {
        let cfg = LiveCfg::default();
        let mut w = blob(0.6);
        w.dry_at(40.0, 40.0, 6.0, 1.0);
        assert_eq!(w.water_at(40, 40), 0.0);
        let before = w.pigment();
        w.lift_at(36.0, 36.0, 6.0, 0.8);
        assert!(w.pigment() < before);
        w.dry_now();
        assert!(!w.wet());
        assert!(!w.clone().step(&cfg));
    }

    #[test]
    fn the_same_paint_and_events_give_the_same_picture() {
        let cfg = LiveCfg::default();
        let run = || {
            let mut w = blob(0.6);
            for k in 0..80 {
                if k == 20 {
                    w.tilt = [0.5, 0.2];
                }
                w.step(&cfg);
            }
            (0..w.w * w.h).map(|i| w.paint(i)).collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
