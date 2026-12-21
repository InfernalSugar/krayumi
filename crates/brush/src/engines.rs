//! More brush engines (S19-T06): ways of painting a stroke beyond laying the brush's dabs
//! along it. Each paints with the brush itself (its tip, colour, grain and dynamics) and is
//! worked out from the stroke's points and a seed alone, so a stroke replayed from its
//! points (a line stroke, a peer's stroke in Draw together) paints the same pixels.
//!
//! - **Sketch** (Krita's sketch engine): the stroke, plus fine lines joining each point to
//!   recent nearby points of the same stroke, fewer the further apart, so going over an
//!   area builds up a web of construction lines.
//! - **Hatching**: parallel lines at a set angle and spacing, fixed to the canvas, filling
//!   the band the stroke sweeps (wider with pressure). Going over an area again never
//!   draws a line twice.
//! - **Deform**: no paint: the paint under the brush is pushed along the stroke, grown,
//!   shrunk or swirled, or smeared (each step blends in the paint from a step behind, as a
//!   finger drags wet paint: the Smudge tool's way, at any size).
//!
//! An engine rides on the strand settings ([`crate::strands::Strands::engine`]), so every
//! way a stroke is painted (live, symmetry's copies, a line stroke redrawn) carries it.

use std::collections::HashMap;

use hokusai::{Brush, BrushSetting, BrushState, TILE_SIZE};

use crate::UndoSurface;
use crate::strands::Feel;

/// What Deform does to the paint under the brush.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deform {
    Push,
    Grow,
    Shrink,
    Swirl,
    Smear,
}

impl Deform {
    pub const ALL: [Deform; 5] = [
        Deform::Push,
        Deform::Grow,
        Deform::Shrink,
        Deform::Swirl,
        Deform::Smear,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Deform::Push => "push",
            Deform::Grow => "grow",
            Deform::Shrink => "shrink",
            Deform::Swirl => "swirl",
            Deform::Smear => "smear",
        }
    }

    /// Its name, as the Brush creator shows it.
    pub fn name(self) -> &'static str {
        match self {
            Deform::Push => "Push",
            Deform::Grow => "Grow",
            Deform::Shrink => "Shrink",
            Deform::Swirl => "Swirl",
            Deform::Smear => "Smear",
        }
    }

    pub fn from_id(id: &str) -> Option<Deform> {
        Deform::ALL.into_iter().find(|d| d.id() == id)
    }
}

/// A brush engine and its settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Engine {
    /// `reach`: how far apart points may be joined, as a multiple of the brush's radius
    /// (2–40); `density`: how many of the possible joins are drawn (0–1); `weight`: how
    /// hard the joining lines press, against the stroke (0.05–1)
    Sketch {
        reach: f32,
        density: f32,
        weight: f32,
    },
    /// `angle` in degrees (0: lines across); `spacing` between lines and `width` of the
    /// band the stroke sweeps, both as multiples of the brush's radius
    Hatch {
        angle: f32,
        spacing: f32,
        width: f32,
    },
    /// what it does and how strongly (0–1)
    Deform { mode: Deform, strength: f32 },
    /// separate hairs (`hairs`, 3–48) across a band `spread` times the brush's radius,
    /// each with its own paint `load` (0: runs dry at once, 1: never) and how much it
    /// `smear`s the paint it passes through (0–1)
    Bristle {
        hairs: f32,
        spread: f32,
        load: f32,
        smear: f32,
    },
    /// particles thrown from the stroke (`count` a puff, 1–40), pulled by `gravity`
    /// (−1 up – 1 down), flung apart by `scatter` (0–1), each living `life` steps
    /// (5–200) and painting its path
    Particle {
        count: f32,
        gravity: f32,
        scatter: f32,
        life: f32,
    },
}

impl Engine {
    /// The engines' ids, as the brush creator lists them.
    pub const IDS: [&'static str; 5] = ["sketch", "hatch", "deform", "bristle", "particle"];

    pub fn id(&self) -> &'static str {
        match self {
            Engine::Sketch { .. } => "sketch",
            Engine::Hatch { .. } => "hatch",
            Engine::Deform { .. } => "deform",
            Engine::Bristle { .. } => "bristle",
            Engine::Particle { .. } => "particle",
        }
    }

    /// An engine with its usual settings.
    pub fn default_of(id: &str) -> Option<Engine> {
        Some(match id {
            "sketch" => Engine::Sketch {
                reach: 25.0,
                density: 0.5,
                weight: 0.35,
            },
            "hatch" => Engine::Hatch {
                angle: 45.0,
                spacing: 4.0,
                width: 10.0,
            },
            "deform" => Engine::Deform {
                mode: Deform::Push,
                strength: 0.5,
            },
            "bristle" => Engine::Bristle {
                hairs: 16.0,
                spread: 1.6,
                load: 0.6,
                smear: 0.0,
            },
            "particle" => Engine::Particle {
                count: 4.0,
                gravity: 0.3,
                scatter: 0.5,
                life: 24.0,
            },
            _ => return None,
        })
    }

    /// Its settings as text (as brushes and line strokes keep them): the id, then
    /// `key=value` pairs, e.g. `hatch angle=45 spacing=3 width=8`.
    pub fn spec(&self) -> String {
        match *self {
            Engine::Sketch {
                reach,
                density,
                weight,
            } => format!("sketch reach={reach} density={density} weight={weight}"),
            Engine::Hatch {
                angle,
                spacing,
                width,
            } => format!("hatch angle={angle} spacing={spacing} width={width}"),
            Engine::Deform { mode, strength } => {
                format!("deform mode={} strength={strength}", mode.id())
            }
            Engine::Bristle {
                hairs,
                spread,
                load,
                smear,
            } => format!("bristle hairs={hairs} spread={spread} load={load} smear={smear}"),
            Engine::Particle {
                count,
                gravity,
                scatter,
                life,
            } => format!("particle count={count} gravity={gravity} scatter={scatter} life={life}"),
        }
    }

    /// Read back from [`Engine::spec`]: settings missing or out of range take their usual
    /// or nearest value; an unknown engine is None.
    pub fn parse(spec: &str) -> Option<Engine> {
        let mut words = spec.split_whitespace();
        let mut e = Engine::default_of(words.next()?)?;
        let kv: HashMap<&str, &str> = words.filter_map(|w| w.split_once('=')).collect();
        let num = |k: &str, d: f32, lo: f32, hi: f32| {
            kv.get(k)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .map_or(d, |v| v.clamp(lo, hi))
        };
        match &mut e {
            Engine::Sketch {
                reach,
                density,
                weight,
            } => {
                *reach = num("reach", *reach, 2.0, 40.0);
                *density = num("density", *density, 0.0, 1.0);
                *weight = num("weight", *weight, 0.05, 1.0);
            }
            Engine::Hatch {
                angle,
                spacing,
                width,
            } => {
                *angle = num("angle", *angle, -180.0, 180.0);
                *spacing = num("spacing", *spacing, 1.5, 40.0);
                *width = num("width", *width, 1.0, 60.0);
            }
            Engine::Deform { mode, strength } => {
                if let Some(m) = kv.get("mode").and_then(|m| Deform::from_id(m)) {
                    *mode = m;
                }
                *strength = num("strength", *strength, 0.0, 1.0);
            }
            Engine::Bristle {
                hairs,
                spread,
                load,
                smear,
            } => {
                *hairs = num("hairs", *hairs, 3.0, 48.0).round();
                *spread = num("spread", *spread, 0.5, 6.0);
                *load = num("load", *load, 0.0, 1.0);
                *smear = num("smear", *smear, 0.0, 1.0);
            }
            Engine::Particle {
                count,
                gravity,
                scatter,
                life,
            } => {
                *count = num("count", *count, 1.0, 40.0).round();
                *gravity = num("gravity", *gravity, -1.0, 1.0);
                *scatter = num("scatter", *scatter, 0.0, 1.0);
                *life = num("life", *life, 5.0, 200.0).round();
            }
        }
        Some(e)
    }

    /// How far from the stroke's path it paints, as a multiple of the brush's radius.
    pub fn reach(&self) -> f32 {
        match *self {
            Engine::Sketch { reach, .. } => reach + 1.0,
            Engine::Hatch { width, .. } => width / 2.0 + 1.0,
            Engine::Deform { .. } => 3.0,
            Engine::Bristle { spread, .. } => spread + 1.5,
            // (a particle goes at most a few radii a step for its life)
            Engine::Particle { life, .. } => (life * 0.6 + 4.0).min(120.0),
        }
    }

    /// Whether it reads the paint already there (so it can't be redrawn from its points
    /// alone, nor painted by the GPU).
    pub fn reads_paint(&self) -> bool {
        match self {
            Engine::Deform { .. } => true,
            Engine::Bristle { smear, .. } => *smear > 0.0,
            _ => false,
        }
    }
}

/// A small integer hash → 0–1.
fn hash01(a: u32, b: u32, c: u32) -> f32 {
    let mut h = a
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(b.wrapping_mul(0x85EB_CA77))
        .wrapping_add(c.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// The most earlier points a Sketch point looks back at, and joins it may make.
const SKETCH_BACK: usize = 400;
const SKETCH_JOINS: usize = 6;

/// One stroke painted by an engine.
pub(crate) struct EnginePen {
    cfg: Engine,
    seed: u32,
    feel: Feel,
    /// the stroke itself (Sketch)
    main: BrushState,
    /// Sketch: the points kept to join to, each with how far along the path it is
    history: Vec<([f32; 2], f32)>,
    /// how long the path is so far
    path: f32,
    /// Hatching: each line's stretches already drawn (along the line, px)
    drawn: HashMap<i64, Vec<(f32, f32)>>,
    /// the last point, and the last place Deform worked
    last: Option<[f32; 2]>,
    deformed_at: Option<[f32; 2]>,
    /// lines drawn so far (each seeded on its own)
    lines: u32,
    /// Sketch: the brush lightened for its joining lines (made once a stroke)
    thin: Option<Brush>,
    /// Bristle: each hair's place across, size, paint left and last point; the way the
    /// stroke goes (smoothed)
    hairs: Vec<Hair>,
    dir: Option<[f32; 2]>,
    /// Particle: those flying, how many thrown, and the path since the last puff
    particles: Vec<Particle>,
    thrown: u32,
    since_puff: f32,
}

/// A bristle's hair.
struct Hair {
    /// across the band, −1 – 1
    place: f32,
    /// its thickness, a share of the brush's radius
    size: f32,
    /// paint left, 0–1
    load: f32,
    last: Option<[f32; 2]>,
}

/// A particle: where, how fast, how old.
struct Particle {
    at: [f32; 2],
    /// where it last left a dot
    dot: Option<[f32; 2]>,
    v: [f32; 2],
    age: u32,
    life: u32,
    size: f32,
}

impl EnginePen {
    pub fn new(cfg: Engine, seed: u32) -> Self {
        EnginePen {
            cfg,
            seed,
            feel: Feel::default(),
            main: BrushState::new(seed),
            history: Vec::new(),
            path: 0.0,
            drawn: HashMap::new(),
            last: None,
            deformed_at: None,
            lines: 0,
            thin: None,
            hairs: match cfg {
                Engine::Bristle { hairs, load, .. } => {
                    let n = hairs.max(1.0) as u32;
                    (0..n)
                        .map(|j| {
                            let r = |k: u32| hash01(seed, j, k);
                            let even = if n == 1 {
                                0.0
                            } else {
                                2.0 * j as f32 / (n - 1) as f32 - 1.0
                            };
                            Hair {
                                place: (even + (r(1) - 0.5) * 0.6 / n as f32).clamp(-1.0, 1.0),
                                size: 0.12 + 0.14 * r(2),
                                // (hairs carry a little more or less than each other)
                                load: (0.75 + 0.25 * r(3)) * (0.3 + 0.7 * load.max(0.05)),
                                last: None,
                            }
                        })
                        .collect()
                }
                _ => Vec::new(),
            },
            dir: None,
            particles: Vec::new(),
            thrown: 0,
            since_puff: f32::MAX,
        }
    }

    pub fn feel(&mut self, f: &Feel) {
        self.feel = *f;
        f.put(&mut self.main);
    }

    fn radius(brush: &Brush) -> f32 {
        brush
            .get(BrushSetting::Radius)
            .base_value
            .exp()
            .clamp(0.2, 1000.0)
    }

    /// A line of the brush's own from `a` to `b`, pressing `pressure`, as a stroke of its
    /// own (its own seeded state, its own smudge bucket).
    fn line(
        &mut self,
        brush: &Brush,
        s: &mut UndoSurface,
        a: [f32; 2],
        b: [f32; 2],
        pressure: f32,
    ) {
        let mut st = BrushState::new(self.seed.wrapping_mul(7919).wrapping_add(self.lines + 1));
        self.lines = self.lines.wrapping_add(1);
        self.feel.put(&mut st);
        let pen = s.pen;
        // (within this copy's smudge buckets: `STRAND_PENS` a copy)
        s.pen = pen + 1 + self.lines % 63;
        s.pressure = pressure;
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        brush.stroke_to(&mut st, s, a[0], a[1], pressure, 0.0, 0.0, 0.0);
        // (drawn at an even, unhurried pace: a speed the brush's dynamics read as steady)
        let steps = (len / 4.0).ceil().max(1.0) as usize;
        for k in 1..=steps {
            let t = k as f32 / steps as f32;
            brush.stroke_to(
                &mut st,
                s,
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                pressure,
                0.0,
                0.0,
                (len / steps as f32 / 600.0) as f64,
            );
        }
        brush.finish_stroke(&mut st, s);
        s.pen = pen;
    }

    /// One point of the stroke (6 numbers: x, y, pressure, x tilt, y tilt, seconds).
    pub fn stroke_to(&mut self, brush: &Brush, s: &mut UndoSurface, p: &[f32]) {
        let Some(p) = p.get(..6) else {
            return;
        };
        let here = [p[0], p[1]];
        let r = Self::radius(brush);
        if let Some(l) = self.last {
            self.path += (here[0] - l[0]).hypot(here[1] - l[1]);
        }
        match self.cfg {
            Engine::Sketch {
                reach,
                density,
                weight,
            } => {
                s.pressure = p[2];
                brush.stroke_to(&mut self.main, s, p[0], p[1], p[2], p[3], p[4], p[5] as f64);
                let gap = (r * 0.75).max(2.0);
                if self
                    .history
                    .last()
                    .is_some_and(|(q, _)| (q[0] - here[0]).hypot(q[1] - here[1]) < gap)
                {
                    self.last = Some(here);
                    return;
                }
                let far = reach * r;
                let i = self.history.len() as u32;
                let mut joins = 0;
                let from = self.history.len().saturating_sub(SKETCH_BACK);
                let back: Vec<(usize, ([f32; 2], f32))> = self.history[from..]
                    .iter()
                    .copied()
                    .enumerate()
                    .rev()
                    .collect();
                for (j, (q, at)) in back {
                    let d = (q[0] - here[0]).hypot(q[1] - here[1]);
                    // (only across a bend: points the path went a good way round to get
                    // from, not the ones just behind on the same run, which are the line)
                    let along = self.path - at;
                    if d < r * 3.0 || d > far || along < d * 1.4 {
                        continue;
                    }
                    let k = density * (1.0 - d / far);
                    if hash01(self.seed, i, (from + j) as u32) < k {
                        // (the joins: the brush made thinner and lighter by `weight`,
                        // whatever its own pressure curves do)
                        let thin = self.thin.get_or_insert_with(|| {
                            // (the joins: the brush lighter by `weight`, steady, with no
                            // pressure or taper swings that would leave a short join too
                            // faint to see; its size is kept, as changing it on a copy of
                            // some brushes leaves dabs too small to draw)
                            let mut t = brush.clone();
                            t.get_mut(BrushSetting::Opaque).base_value = 0.15 + 0.6 * weight;
                            t.get_mut(BrushSetting::Opaque).inputs.clear();
                            t.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
                            t.get_mut(BrushSetting::OpaqueMultiply).inputs.clear();
                            t
                        });
                        let thin = thin.clone();
                        self.line(&thin, s, here, q, p[2].max(0.5));
                        joins += 1;
                        if joins >= SKETCH_JOINS {
                            break;
                        }
                    }
                }
                self.history.push((here, self.path));
            }
            Engine::Hatch {
                angle,
                spacing,
                width,
            } => {
                let a = angle.to_radians();
                let (d, n) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
                let sp = (spacing * r).max(1.5);
                let band = width * r * (0.35 + 0.65 * p[2].clamp(0.0, 1.0)) / 2.0;
                // (the band swept from the last point to this one: its corners' reach)
                let prev = self.last.unwrap_or(here);
                let steps = ((here[0] - prev[0]).hypot(here[1] - prev[1]) / (band * 0.5).max(1.0))
                    .ceil()
                    .max(1.0) as usize;
                for k in 0..=steps {
                    let t = k as f32 / steps as f32;
                    let c = [
                        prev[0] + (here[0] - prev[0]) * t,
                        prev[1] + (here[1] - prev[1]) * t,
                    ];
                    let cn = c[0] * n[0] + c[1] * n[1];
                    let cd = c[0] * d[0] + c[1] * d[1];
                    let lo = ((cn - band) / sp).ceil() as i64;
                    let hi = ((cn + band) / sp).floor() as i64;
                    for line in lo..=hi {
                        let off = line as f32 * sp - cn;
                        let half = (band * band - off * off).max(0.0).sqrt();
                        if half < 0.5 {
                            continue;
                        }
                        let (t0, t1) = (cd - half, cd + half);
                        let pieces = uncovered(self.drawn.entry(line).or_default(), t0, t1);
                        for (u0, u1) in pieces {
                            let at = |u: f32| {
                                [
                                    line as f32 * sp * n[0] + u * d[0],
                                    line as f32 * sp * n[1] + u * d[1],
                                ]
                            };
                            self.line(brush, s, at(u0), at(u1), p[2]);
                        }
                    }
                }
            }
            Engine::Deform {
                mode: Deform::Smear,
                strength,
            } => {
                // a smear: from where it last smeared to here, in short even steps (no
                // ridges), each blending in the paint from a step behind. The blend says how
                // much of the paint under the brush moves with it: the rest slips out
                // behind, so paint is carried about reach / (1 − k) (twice the brush's size
                // at the usual strength), however short the steps.
                let reach = r * (0.6 + 0.4 * p[2].clamp(0.0, 1.0));
                let k = (0.15 + 0.6 * strength.clamp(0.0, 1.0)).clamp(0.0, 0.95);
                // (the stroke's first point: where it starts from)
                let from = *self.deformed_at.get_or_insert(here);
                let (dx, dy) = (here[0] - from[0], here[1] - from[1]);
                let d = dx.hypot(dy);
                // (each step shifts by its length: steps of a few pixels at most, or their
                // shifts show as ridges)
                let sub = (reach * 0.012).clamp(0.75, 3.0);
                if d >= sub && strength > 0.0 {
                    // (a long jump: never a step longer than half the brush, or it leaves gaps)
                    let most = 256.max((d / (reach * 0.5).max(1.0)).ceil() as usize);
                    let n = ((d / sub).ceil() as usize).clamp(1, most);
                    let step = d / n as f32;
                    let dir = [dx / d, dy / d];
                    for i in 1..=n {
                        let t = i as f32 / n as f32;
                        let c = [from[0] + dx * t, from[1] + dy * t];
                        let w = Warp {
                            c,
                            reach,
                            mode: Deform::Smear,
                            strength: k,
                            dir,
                            step,
                        };
                        if s.gpu.is_some() {
                            s.record_warp(w);
                        } else {
                            w.apply(s);
                        }
                    }
                    self.deformed_at = Some(here);
                }
            }
            Engine::Deform { mode, strength } => {
                let reach = r * 2.0 * (0.5 + 0.5 * p[2].clamp(0.0, 1.0));
                let dir = self.last.map(|l| [here[0] - l[0], here[1] - l[1]]);
                let step = (reach * 0.25).max(1.0);
                let due = self
                    .deformed_at
                    .is_none_or(|q| (q[0] - here[0]).hypot(q[1] - here[1]) >= step);
                if due && strength > 0.0 {
                    let dir = dir
                        .map(|v| {
                            let l = v[0].hypot(v[1]);
                            if l > 1e-3 {
                                [v[0] / l, v[1] / l]
                            } else {
                                [0.0, 0.0]
                            }
                        })
                        .unwrap_or([0.0, 0.0]);
                    if s.gpu.is_some() {
                        // (the GPU warps the paint as it has it, in the stroke's order)
                        s.record_warp(Warp {
                            c: here,
                            reach,
                            mode,
                            strength,
                            dir,
                            step,
                        });
                    } else {
                        deform(s, here, reach, mode, strength, dir, step);
                    }
                    self.deformed_at = Some(here);
                }
            }
            Engine::Bristle {
                spread,
                smear,
                load,
                ..
            } => {
                // the way the stroke goes, smoothed over a couple of brush widths
                if let Some(l) = self.last {
                    let (dx, dy) = (here[0] - l[0], here[1] - l[1]);
                    let len = dx.hypot(dy);
                    if len > 1e-3 {
                        let u = [dx / len, dy / len];
                        let k = (len / (4.0 * r).max(2.0)).min(1.0);
                        let d = self
                            .dir
                            .map_or(u, |o| [o[0] + (u[0] - o[0]) * k, o[1] + (u[1] - o[1]) * k]);
                        let dl = d[0].hypot(d[1]).max(1e-6);
                        self.dir = Some([d[0] / dl, d[1] / dl]);
                    }
                }
                let Some(d) = self.dir else {
                    self.last = Some(here);
                    return;
                };
                let n = [-d[1], d[0]];
                let width = spread * r * (0.55 + 0.45 * p[2].clamp(0.0, 1.0));
                let colour = brush_colour(brush);
                let opaque = brush.get(BrushSetting::Opaque).base_value.clamp(0.0, 1.0);
                let hardness = brush.get(BrushSetting::Hardness).base_value.clamp(0.0, 1.0);
                // (a hair runs dry over about this much path: soon at load 0, never at 1)
                let dry_over = if load >= 0.99 {
                    f32::MAX
                } else {
                    r * (4.0 + 60.0 * load * load) / (1.0 - load).max(0.05)
                };
                // (each hair thinner than the gap to the next, so they stay apart)
                let gap = 2.0 * width / (self.hairs.len().max(2) - 1) as f32;
                for hair in &mut self.hairs {
                    let at = [
                        here[0] + n[0] * hair.place * width,
                        here[1] + n[1] * hair.place * width,
                    ];
                    let from = hair.last.unwrap_or(at);
                    hair.last = Some(at);
                    let len = (at[0] - from[0]).hypot(at[1] - from[1]);
                    let hr = (r * hair.size * (0.7 + 0.6 * p[2].clamp(0.0, 1.0)))
                        .min(gap * 0.3)
                        .max(0.5);
                    let steps = (len / (hr * 0.6)).ceil().max(1.0) as usize;
                    for k in 1..=steps {
                        if hair.load <= 0.02 {
                            break;
                        }
                        let t = k as f32 / steps as f32;
                        let (x, y) = (
                            from[0] + (at[0] - from[0]) * t,
                            from[1] + (at[1] - from[1]) * t,
                        );
                        // (smear: the hair's colour leans to the paint it's passing over; a
                        // stroke the GPU paints reads that there, as it paints)
                        if smear > 0.0 && s.gpu.is_some() {
                            s.pick_next = Some(Pick {
                                at: (x as i64, y as i64),
                                smear,
                                colour,
                            });
                            dab(s, x, y, hr, colour, opaque * hair.load.min(1.0), hardness);
                            continue;
                        }
                        let c = if smear > 0.0 {
                            let under = pixel(s, x as i64, y as i64);
                            if under[3] > 0.0 {
                                let k = smear * (under[3] / 32768.0);
                                [0, 1, 2].map(|i| colour[i] * (1.0 - k) + under[i] / under[3] * k)
                            } else {
                                colour
                            }
                        } else {
                            colour
                        };
                        dab(s, x, y, hr, c, opaque * hair.load.min(1.0), hardness);
                    }
                    hair.load = (hair.load - len / dry_over).max(0.0);
                }
            }
            Engine::Particle {
                count,
                gravity,
                scatter,
                life,
            } => {
                let colour = brush_colour(brush);
                let opaque = brush.get(BrushSetting::Opaque).base_value.clamp(0.0, 1.0);
                let moved = self
                    .last
                    .map(|l| [here[0] - l[0], here[1] - l[1]])
                    .unwrap_or([0.0, 0.0]);
                self.since_puff += moved[0].hypot(moved[1]);
                // a puff every brush-radius of path (and where the stroke starts)
                if self.since_puff >= r.max(2.0) {
                    self.since_puff = 0.0;
                    for _ in 0..count as u32 {
                        let k = self.thrown;
                        self.thrown = self.thrown.wrapping_add(1);
                        let h = |i: u32| hash01(self.seed, k, i);
                        let a = h(1) * std::f32::consts::TAU;
                        let speed = r * 0.25 * (0.3 + scatter * 1.7) * (0.4 + 0.6 * h(2));
                        self.particles.push(Particle {
                            at: [here[0] + (h(3) - 0.5) * r, here[1] + (h(4) - 0.5) * r],
                            dot: None,
                            v: [
                                a.cos() * speed + moved[0] * 0.35,
                                a.sin() * speed + moved[1] * 0.35,
                            ],
                            age: 0,
                            life: ((life * (0.6 + 0.8 * h(5))) as u32).max(2),
                            size: (r * (0.12 + 0.2 * h(6))).max(0.5),
                        });
                    }
                    if self.particles.len() > 4000 {
                        let extra = self.particles.len() - 4000;
                        self.particles.drain(..extra);
                    }
                }
                self.fly(s, colour, opaque, gravity, r);
            }
        }
        self.last = Some(here);
    }

    pub fn finish(&mut self, brush: &Brush, s: &mut UndoSurface) {
        match self.cfg {
            Engine::Sketch { .. } => {
                brush.finish_stroke(&mut self.main, s);
            }
            // (the particles in the air fly on until they land)
            Engine::Particle { gravity, .. } => {
                let r = Self::radius(brush);
                let colour = brush_colour(brush);
                let opaque = brush.get(BrushSetting::Opaque).base_value.clamp(0.0, 1.0);
                for _ in 0..400 {
                    if self.particles.is_empty() {
                        break;
                    }
                    self.fly(s, colour, opaque, gravity, r);
                }
            }
            _ => {}
        }
    }

    /// One step of every particle: pulled, slowed, moved, its path painted, fading as it
    /// ages; the spent ones gone.
    fn fly(&mut self, s: &mut UndoSurface, colour: [f32; 3], opaque: f32, gravity: f32, r: f32) {
        for q in &mut self.particles {
            q.v[1] += gravity * r * 0.04;
            q.v = [q.v[0] * 0.95, q.v[1] * 0.95];
            let from = q.at;
            q.at = [q.at[0] + q.v[0], q.at[1] + q.v[1]];
            q.age += 1;
            let fade = 1.0 - q.age as f32 / q.life as f32;
            let _ = from;
            // (a dot once it's gone a few of its own sizes: sparks and spray, not lines)
            let size = (q.size * (0.4 + 0.6 * fade)).max(0.4);
            if q.dot
                .is_none_or(|d| (q.at[0] - d[0]).hypot(q.at[1] - d[1]) >= size * 3.0)
            {
                q.dot = Some(q.at);
                dab(
                    s,
                    q.at[0],
                    q.at[1],
                    size,
                    colour,
                    opaque * fade.max(0.0) * 0.9,
                    0.7,
                );
            }
        }
        self.particles.retain(|q| q.age < q.life);
    }
}

/// The brush's colour, linear RGB.
fn brush_colour(brush: &Brush) -> [f32; 3] {
    let g = |k: BrushSetting| brush.get(k).base_value;
    let c = hokusai::color::hsv_to_rgb(hokusai::color::Hsv {
        h: g(BrushSetting::ColorH),
        s: g(BrushSetting::ColorS),
        v: g(BrushSetting::ColorV),
    });
    [c.r, c.g, c.b]
}

/// One round dab of `colour` (linear) on the surface.
fn dab(
    s: &mut UndoSurface,
    x: f32,
    y: f32,
    radius: f32,
    colour: [f32; 3],
    opaque: f32,
    hardness: f32,
) {
    if opaque <= 0.0 {
        return;
    }
    let d = hokusai::Dab {
        x,
        y,
        radius,
        color: hokusai::color::RgbaF32 {
            r: colour[0],
            g: colour[1],
            b: colour[2],
            a: 1.0,
        },
        opaque: opaque.min(1.0),
        hardness: hardness.max(0.05),
        alpha_eraser: 1.0,
        aspect_ratio: 1.0,
        angle: 0.0,
        lock_alpha: 0.0,
        colorize: 0.0,
        posterize: 0.0,
        posterize_num: 0.0,
        paint: 0.0,
        anti_aliasing: 1.0,
    };
    hokusai::TiledSurface::draw_dab(s, &d);
}

/// The parts of `t0..t1` not yet in `drawn` (which then takes them in).
fn uncovered(drawn: &mut Vec<(f32, f32)>, t0: f32, t1: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let mut at = t0;
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    for &(a, b) in drawn.iter() {
        if b <= at {
            continue;
        }
        if a >= t1 {
            break;
        }
        if a > at {
            out.push((at, a.min(t1)));
        }
        at = at.max(b);
        if at >= t1 {
            break;
        }
    }
    if at < t1 {
        out.push((at, t1));
    }
    out.retain(|(a, b)| b - a >= 0.5);
    // (kept merged, so the list stays short)
    drawn.push((t0, t1));
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::with_capacity(drawn.len());
    for &(a, b) in drawn.iter() {
        match merged.last_mut() {
            Some(m) if a <= m.1 => m.1 = m.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    *drawn = merged;
    out
}

/// A bristle dab whose colour leans to the paint under it (smear): read where it's painted,
/// as it's painted (see [`crate::gpu_dabs`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pick {
    pub(crate) at: (i64, i64),
    pub(crate) smear: f32,
    /// the hair's own colour (linear)
    pub(crate) colour: [f32; 3],
}

impl Pick {
    /// The dab's colour over paint `under` (premultiplied, 0–32768), as the bristle engine
    /// works it out.
    pub(crate) fn colour_over(&self, under: [f32; 4]) -> [f32; 3] {
        if under[3] > 0.0 {
            let k = self.smear * (under[3] / 32768.0);
            [0, 1, 2].map(|i| self.colour[i] * (1.0 - k) + under[i] / under[3] * k)
        } else {
            self.colour
        }
    }

    /// Its colour as the surface has the paint now.
    pub(crate) fn colour_on(&self, s: &UndoSurface) -> [f32; 3] {
        self.colour_over(pixel(s, self.at.0, self.at.1))
    }
}

/// One step of Deform, kept to be done in the stroke's order (by the GPU).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Warp {
    pub(crate) c: [f32; 2],
    pub(crate) reach: f32,
    pub(crate) mode: Deform,
    pub(crate) strength: f32,
    pub(crate) dir: [f32; 2],
    pub(crate) step: f32,
}

impl Warp {
    /// Done here, on the surface.
    pub(crate) fn apply(&self, s: &mut UndoSurface) {
        deform(
            s,
            self.c,
            self.reach,
            self.mode,
            self.strength,
            self.dir,
            self.step,
        );
    }

    /// The margin it reads past its reach (px), as `deform` takes it.
    pub(crate) fn margin(&self) -> i64 {
        (self.step * 1.5).ceil() as i64 + 2
    }
}

/// The paint (premultiplied, 0–32768) at a canvas pixel, as the surface has it now.
pub(crate) fn pixel(s: &UndoSurface, x: i64, y: i64) -> [f32; 4] {
    let ts = TILE_SIZE as i64;
    let key = (x.div_euclid(ts) as i32, y.div_euclid(ts) as i32);
    let (px, py) = (x.rem_euclid(ts) as usize, y.rem_euclid(ts) as usize);
    s.tiles
        .get(&key)
        .map_or([0.0; 4], |t| t[py][px].map(|v| v as f32))
}

/// Deform's dab: the paint within `reach` of `c` moved (pushed along `dir`, grown, shrunk
/// or swirled), more in the middle than at the edge.
fn deform(
    s: &mut UndoSurface,
    c: [f32; 2],
    reach: f32,
    mode: Deform,
    strength: f32,
    dir: [f32; 2],
    step: f32,
) {
    let r = reach.max(1.0);
    let (x0, y0) = ((c[0] - r).floor() as i64, (c[1] - r).floor() as i64);
    let (x1, y1) = ((c[0] + r).ceil() as i64, (c[1] + r).ceil() as i64);
    // the source around it, read before anything's written (pushes read up to a step back)
    let m = (step * 1.5).ceil() as i64 + 2;
    let (sx0, sy0) = (x0 - m, y0 - m);
    let (sw, sh) = (
        (x1 - x0 + 1 + 2 * m) as usize,
        (y1 - y0 + 1 + 2 * m) as usize,
    );
    let mut src = Vec::with_capacity(sw * sh);
    for y in 0..sh as i64 {
        for x in 0..sw as i64 {
            src.push(pixel(s, sx0 + x, sy0 + y));
        }
    }
    let sample = |fx: f32, fy: f32| -> [f32; 4] {
        let (gx, gy) = (fx - sx0 as f32 - 0.5, fy - sy0 as f32 - 0.5);
        let (ix, iy) = (gx.floor(), gy.floor());
        let (ax, ay) = (gx - ix, gy - iy);
        let at = |x: f32, y: f32| {
            let (x, y) = (x as i64, y as i64);
            if x < 0 || y < 0 || x >= sw as i64 || y >= sh as i64 {
                [0.0; 4]
            } else {
                src[y as usize * sw + x as usize]
            }
        };
        let (p00, p10, p01, p11) = (
            at(ix, iy),
            at(ix + 1.0, iy),
            at(ix, iy + 1.0),
            at(ix + 1.0, iy + 1.0),
        );
        let mut o = [0.0; 4];
        for k in 0..4 {
            let top = p00[k] + (p10[k] - p00[k]) * ax;
            let bot = p01[k] + (p11[k] - p01[k]) * ax;
            o[k] = top + (bot - top) * ay;
        }
        o
    };
    let ts = TILE_SIZE as i64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (qx, qy) = (x as f32 + 0.5, y as f32 + 0.5);
            let (vx, vy) = (qx - c[0], qy - c[1]);
            let d = vx.hypot(vy);
            if d >= r {
                continue;
            }
            let f = {
                let u = 1.0 - (d / r) * (d / r);
                u * u
            };
            let k = strength * f;
            let (fx, fy) = match mode {
                // (the paint here comes from behind: what was there moves forward)
                Deform::Push => (qx - dir[0] * step * 1.2 * k, qy - dir[1] * step * 1.2 * k),
                Deform::Grow => {
                    let g = 1.0 - 0.12 * k;
                    (c[0] + vx * g, c[1] + vy * g)
                }
                Deform::Shrink => {
                    let g = 1.0 + 0.12 * k;
                    (c[0] + vx * g, c[1] + vy * g)
                }
                Deform::Swirl => {
                    let a = -0.25 * k;
                    let (sa, ca) = a.sin_cos();
                    (c[0] + vx * ca - vy * sa, c[1] + vx * sa + vy * ca)
                }
                // (the paint a step behind, blended in below)
                Deform::Smear => (qx - dir[0] * step, qy - dir[1] * step),
            };
            let mut v = sample(fx, fy);
            let here = pixel(s, x, y);
            if mode == Deform::Smear {
                // (nothing from behind, as past the canvas's edge: nothing carried in)
                if v[3] <= 0.0 {
                    continue;
                }
                // blended over what's here, most in the middle: the paint carried along
                // fades as it goes
                for (o, h) in v.iter_mut().zip(here) {
                    *o = h + (*o - h) * k.min(1.0);
                }
            }
            if v == here {
                continue;
            }
            let key = (x.div_euclid(ts) as i32, y.div_euclid(ts) as i32);
            let (px, py) = (x.rem_euclid(ts) as usize, y.rem_euclid(ts) as usize);
            let t = hokusai::TiledSurface::tile_request_start(s, key.0, key.1);
            t[py][px] = v.map(|c| c.round().clamp(0.0, 32768.0) as u16);
            hokusai::TiledSurface::tile_request_end(s, key.0, key.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Painter, set_brush_rgb};

    /// A small hard round pen, opaque black.
    fn pen() -> Brush {
        let mut b = Brush::new();
        b.get_mut(BrushSetting::Radius).base_value = 1.0f32.ln();
        b.get_mut(BrushSetting::Opaque).base_value = 1.0;
        b.get_mut(BrushSetting::Hardness).base_value = 0.9;
        b.get_mut(BrushSetting::DabsPerActualRadius).base_value = 3.0;
        set_brush_rgb(&mut b, 0, 0, 0);
        b
    }

    fn stroke(p: &mut Painter, b: &Brush, pts: &[(f32, f32)]) {
        for &(x, y) in pts {
            p.stroke_to(b, x, y, 1.0, 0.0, 0.0, 0.01);
        }
        p.end_stroke(b);
    }

    fn alpha(p: &Painter) -> Vec<u8> {
        p.layer_rgba(p.active_layer())
            .as_chunks::<4>()
            .0
            .iter()
            .map(|q| q[3])
            .collect()
    }

    #[test]
    fn sketch_joins_points_of_the_stroke_across_its_curve() {
        let mut b = pen();
        // (radius 2: joins reach 80 px, across the ring)
        b.get_mut(BrushSetting::Radius).base_value = 2.0f32.ln();
        let mut p = Painter::new(200, 200);
        let plain = {
            let mut q = Painter::new(200, 200);
            let ring: Vec<(f32, f32)> = (0..=60)
                .map(|i| {
                    let a = i as f32 / 60.0 * std::f32::consts::TAU;
                    (100.0 + 40.0 * a.cos(), 100.0 + 40.0 * a.sin())
                })
                .collect();
            stroke(&mut q, &b, &ring);
            p.set_engine(Engine::parse("sketch reach=40 density=0.8 weight=1"));
            stroke(&mut p, &b, &ring);
            alpha(&q)
        };
        let sketched = alpha(&p);
        // the ring's inside gets joining lines; a plain ring's doesn't
        let inside = |a: &[u8]| {
            (80..120)
                .flat_map(|y| (80..120).map(move |x| (x, y)))
                .filter(|&(x, y)| a[y * 200 + x] > 0)
                .count()
        };
        assert_eq!(inside(&plain), 0);
        assert!(inside(&sketched) > 20, "{}", inside(&sketched));
    }

    #[test]
    fn hatching_paints_parallel_lines_at_its_angle() {
        let b = pen();
        let mut p = Painter::new(200, 200);
        p.set_engine(Engine::parse("hatch angle=0 spacing=8 width=40"));
        // a horizontal stroke through the middle: lines across (horizontal), 8 px apart
        stroke(&mut p, &b, &[(20.0, 100.0), (100.0, 100.0), (180.0, 100.0)]);
        let a = alpha(&p);
        let col: Vec<bool> = (60..140).map(|y| a[y * 200 + 100] > 128).collect();
        let runs = col.windows(2).filter(|w| !w[0] && w[1]).count();
        assert!((3..=6).contains(&runs), "{runs} lines crossed");
        // and along a line, it's unbroken
        let y = (60..140).find(|&y| a[y * 200 + 100] > 200).unwrap();
        assert!((40..160).all(|x| a[y * 200 + x] > 100));
    }

    #[test]
    fn deform_moves_paint_and_paints_none() {
        let mut p = Painter::new(120, 120);
        // a square of paint
        let mut px = vec![0u8; 120 * 120 * 4];
        for y in 40..80 {
            for x in 40..80 {
                px[(y * 120 + x) * 4..(y * 120 + x) * 4 + 4].copy_from_slice(&[200, 30, 30, 255]);
            }
        }
        let id = p.active_layer();
        assert!(p.replace_layer_rgba(id, &px, false));
        let before: u32 = alpha(&p).iter().map(|&v| v as u32).sum();
        let mut big = pen();
        big.get_mut(BrushSetting::Radius).base_value = 10.0f32.ln();
        p.set_engine(Engine::parse("deform mode=push strength=1"));
        // push the square's right edge further right
        stroke(
            &mut p,
            &big,
            &[(70.0, 60.0), (78.0, 60.0), (86.0, 60.0), (94.0, 60.0)],
        );
        let a = alpha(&p);
        assert!(a[60 * 120 + 84] > 0, "pushed out");
        let after: u32 = a.iter().map(|&v| v as u32).sum();
        // no paint added: about as much as before (resampling blurs a little)
        assert!(
            (after as f32 / before as f32 - 1.0).abs() < 0.25,
            "{before} → {after}"
        );
        // and one undo takes it back
        assert!(p.undo());
        assert_eq!(p.layer_rgba(id), px);
        // swirl, grow and shrink each change it too
        for m in ["swirl", "grow", "shrink"] {
            let mut q = Painter::new(120, 120);
            let qid = q.active_layer();
            assert!(q.replace_layer_rgba(qid, &px, false));
            q.set_engine(Engine::parse(&format!("deform mode={m} strength=1")));
            // (across the square's right edge)
            stroke(
                &mut q,
                &big,
                &[(70.0, 60.0), (76.0, 60.0), (82.0, 60.0), (88.0, 60.0)],
            );
            assert_ne!(q.layer_rgba(qid), px, "{m}");
        }
    }

    #[test]
    fn specs_read_back_and_clamp() {
        for id in Engine::IDS {
            let e = Engine::default_of(id).unwrap();
            assert_eq!(Engine::parse(&e.spec()), Some(e));
        }
        assert_eq!(
            Engine::parse("hatch angle=30 spacing=999"),
            Some(Engine::Hatch {
                angle: 30.0,
                spacing: 40.0,
                width: 10.0
            })
        );
        assert_eq!(
            Engine::parse("deform mode=swirl"),
            Some(Engine::Deform {
                mode: Deform::Swirl,
                strength: 0.5
            })
        );
        assert_eq!(Engine::parse("nope"), None);
        assert_eq!(Engine::parse(""), None);
    }

    #[test]
    fn bristles_paint_separate_hairs_that_run_dry() {
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 10.0f32.ln();
        let mut p = Painter::new(400, 120);
        p.set_engine(Engine::parse(
            "bristle hairs=12 spread=1.6 load=0.2 smear=0",
        ));
        let pts: Vec<(f32, f32)> = (0..=60).map(|i| (20.0 + i as f32 * 6.0, 60.0)).collect();
        stroke(&mut p, &b, &pts);
        let a = alpha(&p);
        // across the stroke near its start: several separate hairs (gaps between)
        let col: Vec<bool> = (30..90).map(|y| a[y * 400 + 40] > 40).collect();
        let hairs = col.windows(2).filter(|w| !w[0] && w[1]).count();
        assert!(hairs >= 4, "{hairs} hairs");
        // they run dry: much less paint at the end than at the start
        let ink = |x0: usize| {
            (30..90)
                .flat_map(|y| (x0..x0 + 30).map(move |x| (x, y)))
                .map(|(x, y)| a[y * 400 + x] as u32)
                .sum::<u32>()
        };
        assert!(ink(330) * 3 < ink(30), "{} → {}", ink(30), ink(330));
    }

    #[test]
    fn particles_fly_from_the_stroke_and_fall() {
        let mut b = pen();
        b.get_mut(BrushSetting::Radius).base_value = 6.0f32.ln();
        let mut p = Painter::new(300, 300);
        p.set_engine(Engine::parse(
            "particle count=8 gravity=1 scatter=0.6 life=60",
        ));
        stroke(&mut p, &b, &[(50.0, 60.0), (150.0, 60.0), (250.0, 60.0)]);
        let a = alpha(&p);
        let below = (100..300)
            .flat_map(|y| (0..300).map(move |x| (x, y)))
            .filter(|&(x, y)| a[y * 300 + x] > 0)
            .count();
        let above = (0..40)
            .flat_map(|y| (0..300).map(move |x| (x, y)))
            .filter(|&(x, y)| a[y * 300 + x] > 0)
            .count();
        // gravity pulls them down: far more paint below the stroke than above it
        assert!(
            below > 200 && below > above * 4,
            "below {below} above {above}"
        );
    }

    #[test]
    fn bristle_and_particle_strokes_are_the_same_every_time() {
        for spec in [
            "bristle hairs=20 spread=2 load=0.5 smear=0",
            "particle count=5 gravity=0.4 scatter=0.8 life=30",
        ] {
            let run = || {
                let b = pen();
                let mut p = Painter::new(200, 120);
                p.set_engine(Engine::parse(spec));
                stroke(&mut p, &b, &[(20.0, 60.0), (90.0, 40.0), (180.0, 70.0)]);
                p.layer_rgba(p.active_layer())
            };
            assert_eq!(run(), run(), "{spec}");
        }
    }

    #[test]
    fn hatching_never_draws_a_stretch_twice() {
        let mut d = Vec::new();
        assert_eq!(uncovered(&mut d, 0.0, 10.0), vec![(0.0, 10.0)]);
        assert_eq!(uncovered(&mut d, 5.0, 15.0), vec![(10.0, 15.0)]);
        assert!(uncovered(&mut d, 2.0, 14.0).is_empty());
        assert_eq!(
            uncovered(&mut d, -3.0, 20.0),
            vec![(-3.0, 0.0), (15.0, 20.0)]
        );
        assert_eq!(d, vec![(-3.0, 20.0)]);
    }
}
