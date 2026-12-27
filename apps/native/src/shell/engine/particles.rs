//! Particles for animation (S19-T09): rain, snow, sparks, dust and smoke made frame by
//! frame for you, from the top of the picture, a point, a line you drew or the shape you
//! selected.
//!
//! - **The controls:** how many a second, their speed, direction and spread, gravity, wind
//!   and turbulence (a smooth, swirling push), how long each lives, and its size, opacity and
//!   colour from birth to death. Each particle is a stamp: a dot, a soft dot, a streak (rain),
//!   a flake (snow), a spark (a streak with a glow) or a puff (smoke).
//! - **Collisions:** with the lines on the layer you had picked: particles stop there and
//!   settle (snow piling up), bounce off (sparks), or vanish (rain).
//! - **Made, not simulated live:** Make puts them on a new cel layer, one drawing per frame
//!   from the playhead, so playback, every export and Live collaboration show exactly the same
//!   frames, and the layer can be moved, retimed or painted on like any other. The same
//!   settings and take always make the same particles (they're seeded); Another take gives
//!   another. One undo step.
//! - **Warm start:** on, the first frame is already full (snow that has been falling for a
//!   while); off, the first particles leave the emitter on the first frame.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::Engine;
use super::frames::{self, Mark};
use crate::state::State;

/// The cut tray's menu item that opens the window (spelt out: practice checks look for it).
pub const OPEN: &str = "Particles…";
/// "Particles: preset <id>|from <id>|look <id>|collide <id>|set <key> <value>|colour
/// <start|end>|take|warm on|off|make|close".
pub const PREFIX: &str = "Particles: ";
pub const MAKE: &str = "Particles: make";
pub const CLOSE: &str = "Particles: close";
/// The most frames one Make lays down, and the most particles alive at once.
pub const MOST_FRAMES: u32 = 1200;
pub const MOST_ALIVE: usize = 20_000;
/// The preview's width (px) and its frames.
pub const PREVIEW_W: u32 = 360;
pub const PREVIEW_FRAMES: u32 = 48;

/// Where particles come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum From {
    /// all along the top edge, just above the picture
    #[default]
    Top,
    /// one point (`Settings::point`, shares of the picture)
    Point,
    /// along the last stroke you drew
    Stroke,
    /// anywhere inside the selection
    Selection,
}

impl From {
    pub const ALL: [(From, &'static str, &'static str); 4] = [
        (From::Top, "top", "Top edge"),
        (From::Point, "point", "A point"),
        (From::Stroke, "stroke", "Your last stroke"),
        (From::Selection, "selection", "The selection"),
    ];
}

/// What each particle looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Dot,
    #[default]
    Soft,
    Streak,
    Flake,
    Spark,
    Puff,
}

impl Look {
    pub const ALL: [(Look, &'static str, &'static str); 6] = [
        (Look::Dot, "dot", "Dot"),
        (Look::Soft, "soft", "Soft dot"),
        (Look::Streak, "streak", "Streak"),
        (Look::Flake, "flake", "Flake"),
        (Look::Spark, "spark", "Spark"),
        (Look::Puff, "puff", "Puff"),
    ];
}

/// What happens when a particle meets a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Collide {
    #[default]
    Off,
    /// stops and stays there (snow settling)
    Stop,
    /// bounces off
    Bounce,
    /// is gone (rain)
    Vanish,
}

impl Collide {
    pub const ALL: [(Collide, &'static str, &'static str); 4] = [
        (Collide::Off, "off", "Pass through"),
        (Collide::Stop, "stop", "Settle"),
        (Collide::Bounce, "bounce", "Bounce"),
        (Collide::Vanish, "vanish", "Vanish"),
    ];
}

/// Everything a Make uses. Distances are canvas pixels, times seconds, angles degrees
/// (0: right, 90: down).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub preset: String,
    pub from: From,
    /// `From::Point`'s place, as shares of the picture's width and height
    pub point: (f32, f32),
    /// particles a second
    pub rate: f32,
    pub speed: f32,
    pub direction: f32,
    pub spread: f32,
    /// pulls down (px/s²; less than 0: floats up)
    pub gravity: f32,
    /// pushes right (px/s²; less than 0: left)
    pub wind: f32,
    /// a smooth swirl (px/s)
    pub turbulence: f32,
    pub life: f32,
    pub size: (f32, f32),
    pub opacity: (f32, f32),
    pub colour: ([f32; 3], [f32; 3]),
    pub look: Look,
    pub collide: Collide,
    pub seed: u32,
    /// frames made (from the playhead)
    pub frames: u32,
    /// the first frame already full
    pub warm: bool,
}

impl Default for Settings {
    fn default() -> Self {
        preset("snow")
    }
}

/// The presets: their ids and names.
pub const PRESETS: [(&str, &str); 5] = [
    ("rain", "Rain"),
    ("snow", "Snow"),
    ("sparks", "Sparks"),
    ("dust", "Dust"),
    ("smoke", "Smoke"),
];

/// A preset's settings (snow for one it doesn't know).
pub fn preset(id: &str) -> Settings {
    let base = Settings {
        preset: id.to_string(),
        from: From::Top,
        point: (0.5, 0.5),
        rate: 60.0,
        speed: 60.0,
        direction: 90.0,
        spread: 20.0,
        gravity: 40.0,
        wind: 8.0,
        turbulence: 40.0,
        life: 25.0,
        size: (4.0, 4.0),
        opacity: (0.95, 0.95),
        colour: ([1.0, 1.0, 1.0], [0.92, 0.95, 1.0]),
        look: Look::Soft,
        collide: Collide::Stop,
        seed: 1,
        frames: 48,
        warm: true,
    };
    match id {
        "rain" => Settings {
            rate: 400.0,
            speed: 900.0,
            direction: 100.0,
            spread: 3.0,
            gravity: 400.0,
            wind: 0.0,
            turbulence: 0.0,
            life: 2.0,
            size: (1.5, 1.5),
            opacity: (0.6, 0.6),
            colour: ([0.72, 0.8, 0.9], [0.72, 0.8, 0.9]),
            look: Look::Streak,
            collide: Collide::Vanish,
            ..base
        },
        "sparks" => Settings {
            from: From::Point,
            point: (0.5, 0.6),
            rate: 120.0,
            speed: 350.0,
            direction: -90.0,
            spread: 50.0,
            gravity: 600.0,
            wind: 0.0,
            turbulence: 0.0,
            life: 0.9,
            size: (3.0, 1.0),
            opacity: (1.0, 0.0),
            colour: ([1.0, 0.92, 0.45], [0.95, 0.3, 0.1]),
            look: Look::Spark,
            collide: Collide::Bounce,
            warm: false,
            ..base
        },
        "dust" => Settings {
            from: From::Point,
            point: (0.5, 0.85),
            rate: 40.0,
            speed: 20.0,
            direction: -90.0,
            spread: 180.0,
            gravity: -5.0,
            wind: 4.0,
            turbulence: 25.0,
            life: 4.0,
            size: (2.0, 3.0),
            opacity: (0.55, 0.0),
            colour: ([0.84, 0.76, 0.6], [0.78, 0.7, 0.56]),
            look: Look::Soft,
            collide: Collide::Off,
            ..base
        },
        "smoke" => Settings {
            from: From::Point,
            point: (0.5, 0.8),
            rate: 25.0,
            speed: 50.0,
            direction: -90.0,
            spread: 15.0,
            gravity: -20.0,
            wind: 15.0,
            turbulence: 30.0,
            life: 4.0,
            size: (12.0, 60.0),
            opacity: (0.45, 0.0),
            colour: ([0.45, 0.45, 0.47], [0.75, 0.75, 0.77]),
            look: Look::Puff,
            collide: Collide::Off,
            ..base
        },
        _ => Settings {
            preset: "snow".into(),
            ..base
        },
    }
}

impl Settings {
    /// Kept to what each setting can be.
    pub fn fixed(mut self) -> Settings {
        let f = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.point = (
            f(self.point.0, 0.0, 1.0, 0.5),
            f(self.point.1, 0.0, 1.0, 0.5),
        );
        self.rate = f(self.rate, 0.0, 2000.0, 60.0);
        self.speed = f(self.speed, 0.0, 3000.0, 60.0);
        self.direction = f(self.direction, -360.0, 360.0, 90.0);
        self.spread = f(self.spread, 0.0, 180.0, 20.0);
        self.gravity = f(self.gravity, -2000.0, 2000.0, 0.0);
        self.wind = f(self.wind, -2000.0, 2000.0, 0.0);
        self.turbulence = f(self.turbulence, 0.0, 1000.0, 0.0);
        self.life = f(self.life, 0.05, 60.0, 2.0);
        self.size = (
            f(self.size.0, 0.5, 200.0, 4.0),
            f(self.size.1, 0.5, 200.0, 4.0),
        );
        self.opacity = (
            f(self.opacity.0, 0.0, 1.0, 1.0),
            f(self.opacity.1, 0.0, 1.0, 1.0),
        );
        for c in [&mut self.colour.0, &mut self.colour.1] {
            for v in c.iter_mut() {
                *v = f(*v, 0.0, 1.0, 1.0);
            }
        }
        self.frames = self.frames.clamp(1, MOST_FRAMES);
        self
    }
}

/// Where particles are born, as worked out from the picture: points to pick from (a line
/// picked along its length; inside a shape, any of them).
#[derive(Debug, Clone, PartialEq)]
pub enum Emitter {
    Top,
    Point(f32, f32),
    /// a polyline and its length so far at each point
    Line(Vec<(f32, f32)>, Vec<f32>),
    /// points inside a shape
    Area(Vec<(f32, f32)>),
}

impl Emitter {
    pub fn line(pts: Vec<(f32, f32)>) -> Emitter {
        let mut acc = vec![0.0];
        for w in pts.windows(2) {
            let l = acc.last().copied().unwrap_or(0.0);
            acc.push(l + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        Emitter::Line(pts, acc)
    }

    /// Inside a selection mask (one byte a pixel), every few pixels.
    pub fn area(mask: &[u8], (w, h): (u32, u32)) -> Emitter {
        let step = ((w.max(h) / 400).max(1)) as usize;
        let mut v = Vec::new();
        for y in (0..h as usize).step_by(step) {
            for x in (0..w as usize).step_by(step) {
                if mask.get(y * w as usize + x).is_some_and(|m| *m > 127) {
                    v.push((x as f32 + 0.5, y as f32 + 0.5));
                }
            }
        }
        Emitter::Area(v)
    }

    fn is_empty(&self) -> bool {
        match self {
            Emitter::Line(p, _) => p.is_empty(),
            Emitter::Area(p) => p.is_empty(),
            _ => false,
        }
    }

    fn spawn(&self, r: &mut Rng, (w, _h): (u32, u32), margin: f32) -> (f32, f32) {
        match self {
            Emitter::Top => (r.f() * (w as f32 + 2.0 * margin) - margin, -margin),
            Emitter::Point(x, y) => (*x, *y),
            Emitter::Line(p, acc) => {
                if p.len() == 1 {
                    return p[0];
                }
                let total = acc.last().copied().unwrap_or(0.0);
                let at = r.f() * total;
                let i = acc.partition_point(|a| *a < at).clamp(1, p.len() - 1);
                let seg = acc[i] - acc[i - 1];
                let u = if seg > 0.0 {
                    (at - acc[i - 1]) / seg
                } else {
                    0.0
                };
                let (a, b) = (p[i - 1], p[i]);
                (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
            }
            Emitter::Area(p) => p[(r.next_u32() as usize) % p.len()],
        }
    }
}

/// A small, fast random number source (the same numbers for the same seed, everywhere).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(0x9E37_79B9_7F4A_7C15 ^ ((seed as u64) << 1 | 1))
    }
    pub fn next_u32(&mut self) -> u32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 32) as u32
    }
    /// 0–1
    pub fn f(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343)
        ^ (y as u32).wrapping_mul(0xD816_3841)
        ^ (z as u32).wrapping_mul(0xCB1A_B31F);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise, −1–1, over a plane and time (value noise, eased).
pub fn noise(x: f32, y: f32, z: i32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = hash(ix, iy, z) + (hash(ix + 1, iy, z) - hash(ix, iy, z)) * sx;
    let b = hash(ix, iy + 1, z) + (hash(ix + 1, iy + 1, z) - hash(ix, iy + 1, z)) * sx;
    (a + (b - a) * sy) * 2.0 - 1.0
}

/// A particle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub life: f32,
    /// its own turn (flakes) and wobble
    pub spin: f32,
    /// stopped on a line: it stays
    pub settled: bool,
    /// it's been off every line since it was born (one born on a line, as on the line it
    /// comes from, only meets lines once it has left it)
    pub clear: bool,
}

/// The particles as they move, frame after frame.
pub struct Sim {
    pub set: Settings,
    em: Emitter,
    size: (u32, u32),
    dt: f32,
    rng: Rng,
    owed: f32,
    t: u32,
    /// the lines particles meet (alpha per pixel)
    walls: Option<Arc<Vec<u8>>>,
    pub alive: Vec<Particle>,
}

impl Sim {
    /// `walls`: alpha per pixel of the lines particles meet (canvas size), with collisions on.
    pub fn new(
        set: &Settings,
        em: Emitter,
        size: (u32, u32),
        fps: u32,
        walls: Option<Arc<Vec<u8>>>,
    ) -> Sim {
        let set = set.clone().fixed();
        let mut s = Sim {
            rng: Rng::new(set.seed),
            em,
            size,
            dt: 1.0 / fps.max(1) as f32,
            owed: 0.0,
            t: 0,
            walls: walls.filter(|_| set.collide != Collide::Off),
            alive: Vec::new(),
            set,
        };
        // a warm start: as if it had been going for a lifetime already
        if s.set.warm {
            let n = ((s.set.life / s.dt).ceil() as u32).min(MOST_FRAMES * 2);
            for _ in 0..n {
                s.step();
            }
        }
        s
    }

    fn margin(&self) -> f32 {
        self.set.size.0.max(self.set.size.1) * 2.0 + 4.0
    }

    fn wall(&self, x: f32, y: f32) -> bool {
        let Some(w) = &self.walls else {
            return false;
        };
        let (cw, ch) = self.size;
        if x < 0.0 || y < 0.0 || x >= cw as f32 || y >= ch as f32 {
            return false;
        }
        w.get(y as usize * cw as usize + x as usize)
            .is_some_and(|a| *a > 96)
    }

    /// The first line met going from `a` to `b`: the last free point and the one on the
    /// line (None: the way is clear).
    fn first_wall(&self, a: (f32, f32), b: (f32, f32)) -> Option<(f32, f32, f32, f32)> {
        let n = ((b.0 - a.0).hypot(b.1 - a.1).ceil() as usize).clamp(1, 256);
        let mut free = a;
        for k in 1..=n {
            let u = k as f32 / n as f32;
            let q = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
            if self.wall(q.0, q.1) {
                return Some((free.0, free.1, q.0, q.1));
            }
            free = q;
        }
        None
    }

    /// One frame on.
    pub fn step(&mut self) {
        let dt = self.dt;
        let set = self.set.clone();
        // born
        if !self.em.is_empty() {
            self.owed += set.rate * dt;
            let margin = self.margin();
            while self.owed >= 1.0 {
                self.owed -= 1.0;
                if self.alive.len() >= MOST_ALIVE {
                    continue;
                }
                let (x, y) = self.em.spawn(&mut self.rng, self.size, margin);
                let a = (set.direction + (self.rng.f() * 2.0 - 1.0) * set.spread).to_radians();
                let sp = set.speed * (0.75 + 0.5 * self.rng.f());
                let life = set.life * (0.7 + 0.6 * self.rng.f());
                // (born somewhere within the frame, not all on its start)
                let early = self.rng.f() * dt;
                self.alive.push(Particle {
                    x: x + a.cos() * sp * early,
                    y: y + a.sin() * sp * early,
                    vx: a.cos() * sp,
                    vy: a.sin() * sp,
                    age: early,
                    life,
                    spin: self.rng.f() * std::f32::consts::TAU,
                    settled: false,
                    clear: false,
                });
            }
        }
        // moved
        let z = (self.t / 6) as i32;
        let blend = (self.t % 6) as f32 / 6.0;
        let (cw, ch) = (self.size.0 as f32, self.size.1 as f32);
        let far = self.margin() + set.size.1.max(set.size.0) * 4.0 + 200.0;
        let mut kept = Vec::with_capacity(self.alive.len());
        for mut p in std::mem::take(&mut self.alive) {
            if p.settled {
                kept.push(p);
                continue;
            }
            p.age += dt;
            if p.age >= p.life {
                continue;
            }
            let ax = set.wind;
            let ay = set.gravity;
            if set.turbulence > 0.0 {
                let (nx, ny) = (p.x / 140.0, p.y / 140.0);
                let tx = noise(nx, ny, z) * (1.0 - blend) + noise(nx, ny, z + 1) * blend;
                let ty = noise(nx + 31.7, ny + 11.3, z) * (1.0 - blend)
                    + noise(nx + 31.7, ny + 11.3, z + 1) * blend;
                // (a swirling push, with a little drag so it never runs away)
                p.vx += tx * set.turbulence * dt * 3.0 - p.vx * 0.6 * dt;
                p.vy += ty * set.turbulence * dt * 3.0 - p.vy * 0.6 * dt;
            }
            p.vx += ax * dt;
            p.vy += ay * dt;
            let (nx, ny) = (p.x + p.vx * dt, p.y + p.vy * dt);
            if !p.clear && !self.wall(p.x, p.y) {
                p.clear = true;
            }
            // (along its way, a pixel at a time, so a fast one can't jump over a thin line)
            if p.clear
                && self.walls.is_some()
                && let Some((fx, fy, hx, hy)) = self.first_wall((p.x, p.y), (nx, ny))
            {
                match set.collide {
                    Collide::Stop => {
                        (p.x, p.y) = (fx, fy);
                        p.settled = true;
                        kept.push(p);
                        continue;
                    }
                    Collide::Vanish => continue,
                    Collide::Bounce => {
                        // (off whichever way it hit: back along the axis that's blocked)
                        let (dx, dy) = (hx - fx, hy - fy);
                        if self.wall(fx, fy + dy) || dx.abs() < 1e-3 {
                            p.vy = -p.vy * 0.45;
                        }
                        if self.wall(fx + dx, fy) && dx.abs() >= 1e-3 {
                            p.vx = -p.vx * 0.45;
                        }
                        p.vx *= 0.85;
                        (p.x, p.y) = (fx, fy);
                        kept.push(p);
                        continue;
                    }
                    Collide::Off => {}
                }
            }
            p.x = nx;
            p.y = ny;
            if p.x < -far || p.x > cw + far || p.y < -far * 2.0 || p.y > ch + far {
                continue;
            }
            kept.push(p);
        }
        self.alive = kept;
        self.t += 1;
    }

    /// The particles as they are now, drawn on a clear picture `scale` times the canvas's
    /// size (straight RGBA8).
    pub fn draw(&self, scale: f32) -> (u32, u32, Vec<u8>) {
        let w = ((self.size.0 as f32 * scale).round() as u32).max(1);
        let h = ((self.size.1 as f32 * scale).round() as u32).max(1);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for p in &self.alive {
            stamp(&mut px, (w, h), &self.set, p, self.dt, scale);
        }
        (w, h, px)
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Lays colour `c` at coverage `a` (0–1) over pixel (x, y), straight alpha.
fn over(px: &mut [u8], (w, h): (u32, u32), x: i32, y: i32, c: [f32; 3], a: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || a <= 0.002 {
        return;
    }
    let o = ((y as u32 * w + x as u32) * 4) as usize;
    let da = px[o + 3] as f32 / 255.0;
    let na = a + da * (1.0 - a);
    if na <= 0.0 {
        return;
    }
    for k in 0..3 {
        let d = px[o + k] as f32 / 255.0;
        let v = (c[k] * a + d * da * (1.0 - a)) / na;
        px[o + k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    px[o + 3] = (na * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// A disc at (cx, cy), radius r: hard-edged (`soft` 0) to fully soft (`soft` 1).
fn disc(
    px: &mut [u8],
    size: (u32, u32),
    (cx, cy): (f32, f32),
    r: f32,
    c: [f32; 3],
    a: f32,
    soft: bool,
) {
    let r = r.max(0.35);
    let reach = r + 1.0;
    for y in (cy - reach).floor() as i32..=(cy + reach).ceil() as i32 {
        for x in (cx - reach).floor() as i32..=(cx + reach).ceil() as i32 {
            let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let cov = if soft {
                let k = (1.0 - (d / r).powi(2)).max(0.0);
                k * k
            } else {
                (r + 0.5 - d).clamp(0.0, 1.0)
            };
            // (smaller than a pixel: fainter, not bigger)
            let tiny = (r * 2.0).min(1.0);
            over(px, size, x, y, c, a * cov * tiny);
        }
    }
}

/// A line from a to b, width `r`·2, fading from `fade` at a to 1 at b.
#[allow(clippy::too_many_arguments)]
fn segment(
    px: &mut [u8],
    size: (u32, u32),
    a: (f32, f32),
    b: (f32, f32),
    r: f32,
    c: [f32; 3],
    al: f32,
    fade: f32,
) {
    let r = r.max(0.4);
    let (x0, x1) = (a.0.min(b.0) - r - 1.0, a.0.max(b.0) + r + 1.0);
    let (y0, y1) = (a.1.min(b.1) - r - 1.0, a.1.max(b.1) + r + 1.0);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = (dx * dx + dy * dy).max(1e-6);
    for y in y0.floor() as i32..=y1.ceil() as i32 {
        for x in x0.floor() as i32..=x1.ceil() as i32 {
            let (px_, py_) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = (((px_ - a.0) * dx + (py_ - a.1) * dy) / l2).clamp(0.0, 1.0);
            let (qx, qy) = (a.0 + dx * t, a.1 + dy * t);
            let d = (px_ - qx).hypot(py_ - qy);
            let cov = (r + 0.5 - d).clamp(0.0, 1.0) * (r * 2.0).min(1.0);
            over(px, size, x, y, c, al * cov * lerp(fade, 1.0, t));
        }
    }
}

/// One particle drawn (at `scale`).
fn stamp(px: &mut [u8], size: (u32, u32), set: &Settings, p: &Particle, dt: f32, scale: f32) {
    let t = (p.age / p.life).clamp(0.0, 1.0);
    // (a small preview draws each a little bigger than it is, or it would vanish)
    let r = lerp(set.size.0, set.size.1, t) / 2.0 * scale.max(0.5);
    let a = lerp(set.opacity.0, set.opacity.1, t);
    let (c0, c1) = set.colour;
    let c = [
        lerp(c0[0], c1[0], t),
        lerp(c0[1], c1[1], t),
        lerp(c0[2], c1[2], t),
    ];
    let at = (p.x * scale, p.y * scale);
    // (how far it moves in a frame: a streak's length)
    let (mx, my) = if p.settled {
        (0.0, 0.0)
    } else {
        (p.vx * dt * scale, p.vy * dt * scale)
    };
    match set.look {
        Look::Dot => disc(px, size, at, r, c, a, false),
        Look::Soft => disc(px, size, at, r * 1.4, c, a, true),
        Look::Puff => disc(px, size, at, r * 1.6, c, a * 0.8, true),
        Look::Streak => segment(
            px,
            size,
            (at.0 - mx * 1.5, at.1 - my * 1.5),
            at,
            r,
            c,
            a,
            0.1,
        ),
        Look::Spark => {
            disc(px, size, at, r * 3.0, c, a * 0.35, true);
            segment(
                px,
                size,
                (at.0 - mx * 1.2, at.1 - my * 1.2),
                at,
                r,
                c,
                a,
                0.0,
            );
        }
        Look::Flake => {
            let arm = r * 1.6;
            for k in 0..3 {
                let ang = p.spin + p.age * 0.8 + k as f32 * std::f32::consts::PI / 3.0;
                let (dx, dy) = (ang.cos() * arm, ang.sin() * arm);
                segment(
                    px,
                    size,
                    (at.0 - dx, at.1 - dy),
                    (at.0 + dx, at.1 + dy),
                    (r * 0.22).max(0.45),
                    c,
                    a,
                    1.0,
                );
            }
            disc(px, size, at, r * 0.45, c, a, false);
        }
    }
}

/// The window's state (in [`State::particles`]).
#[derive(Debug, Clone, Default)]
pub struct ParticlesUi {
    pub set: Settings,
    /// the preview's frames (small, straight RGBA8) and their size
    pub preview: Arc<Vec<Vec<u8>>>,
    pub preview_size: (u32, u32),
    /// when the preview started playing
    pub started: Option<std::time::Instant>,
    pub note: String,
    /// particles layers made (for practice)
    pub made: u32,
}

/// The emitter Settings ask for, from the picture: None (with why) when it can't be had.
fn emitter_of(e: &Engine, set: &Settings, size: (u32, u32)) -> Result<Emitter, String> {
    match set.from {
        From::Top => Ok(Emitter::Top),
        From::Point => Ok(Emitter::Point(
            set.point.0 * size.0 as f32,
            set.point.1 * size.1 as f32,
        )),
        From::Stroke => {
            let pts: Vec<(f32, f32)> = e
                .strokelog
                .strokes()
                .last()
                .map(|s| s.points.iter().map(|p| (p.0, p.1)).collect())
                .unwrap_or_default();
            if pts.is_empty() {
                Err("Draw a line first: the particles come from your last stroke.".into())
            } else {
                Ok(Emitter::line(pts))
            }
        }
        From::Selection => {
            if !e.painter.has_selection() {
                return Err("Select a shape first: the particles come from inside it.".into());
            }
            let em = Emitter::area(&e.painter.selection_mask(), size);
            if em.is_empty() {
                Err("The selection is empty.".into())
            } else {
                Ok(em)
            }
        }
    }
}

/// The lines particles meet: the picked layer's pixels as they are now (alpha only).
fn walls_of(e: &mut Engine, set: &Settings) -> Option<Arc<Vec<u8>>> {
    if set.collide == Collide::Off {
        return None;
    }
    let l = e.painter.active_layer();
    let px = e.painter.layer_rgba(l);
    Some(Arc::new(px.chunks(4).map(|p| p[3]).collect()))
}

/// The preview made again (after a change).
fn remake_preview(e: &mut Engine, s: &mut State) {
    let Some(ui) = s.particles.as_mut() else {
        return;
    };
    let size = (e.painter.width(), e.painter.height());
    let set = ui.set.clone();
    let em = match emitter_of(e, &set, size) {
        Ok(em) => {
            ui.note.clear();
            em
        }
        Err(why) => {
            ui.note = why;
            ui.preview = Arc::new(Vec::new());
            return;
        }
    };
    let walls = walls_of(e, &set);
    let scale = PREVIEW_W as f32 / size.0.max(1) as f32;
    let mut sim = Sim::new(&set, em, size, s.fps, walls);
    let mut out = Vec::new();
    let mut psize = (1, 1);
    for _ in 0..PREVIEW_FRAMES.min(set.frames.max(1)) {
        sim.step();
        let (w, h, px) = sim.draw(scale);
        psize = (w, h);
        out.push(px);
    }
    let Some(ui) = s.particles.as_mut() else {
        return;
    };
    ui.preview = Arc::new(out);
    ui.preview_size = psize;
    ui.started = Some(std::time::Instant::now());
}

/// Opens the window (the settings as last left).
pub fn open(e: &mut Engine, s: &mut State) {
    let was = s.particles.take().unwrap_or_default();
    s.particles = Some(ParticlesUi {
        note: String::new(),
        ..was
    });
    remake_preview(e, s);
}

/// Makes the particles: a new cel layer above the active one, a drawing a frame from the
/// playhead. One undo step. How many frames.
pub fn make(e: &mut Engine, s: &mut State) -> u32 {
    let Some(ui) = s.particles.clone() else {
        return 0;
    };
    let set = ui.set.clone().fixed();
    let size = (e.painter.width(), e.painter.height());
    let em = match emitter_of(e, &set, size) {
        Ok(em) => em,
        Err(why) => {
            if let Some(u) = s.particles.as_mut() {
                u.note = why;
            }
            return 0;
        }
    };
    frames::catch_up(e, s);
    let walls = walls_of(e, &set);
    let name = format!(
        "Particles: {}",
        PRESETS
            .iter()
            .find(|p| p.0 == set.preset)
            .map_or("Your own", |p| p.1)
    );
    super::tools::new_named_layer(e, s, &name);
    frames::sync(e, s);
    let layer = e.painter.active_layer();
    let Some(ti) = s.sheet.tracks.iter().position(|t| t.layer == layer) else {
        return 0;
    };
    s.sheet.tracks[ti].kind = 'C';
    s.sheet.tracks[ti].cels.clear();
    let f0 = s.frame;
    let n = set.frames.min(MOST_FRAMES);
    let mut sim = Sim::new(&set, em, size, s.fps, walls);
    let mut spelt = s.sheet.tracks[ti].spell(f0 + n);
    for j in 0..n {
        sim.step();
        let (_, _, px) = sim.draw(1.0);
        let d = e.painter.new_drawing();
        frames::load_drawings(e, &[d]);
        e.painter.show_drawings(&[layer, d]);
        if e.painter.replace_layer_rgba(layer, &px, true) {
            e.painter.join_last_edits();
        }
        spelt[(f0 + j) as usize] = (d, Mark::None);
    }
    s.sheet.tracks[ti].unspell(&spelt);
    // (the new layer and its frames: one step)
    e.frames.undo.join = true;
    frames::sync(e, s);
    frames::show(e, s);
    s.project.unsaved = true;
    if let Some(u) = s.particles.as_mut() {
        u.made += 1;
        u.note = format!("Made {n} frames on the layer \"{name}\": play to see them.");
    }
    n
}

/// The particles' actions. Whether it was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        open(e, s);
        return true;
    }
    let Some(op) = name.strip_prefix(PREFIX) else {
        return false;
    };
    if s.particles.is_none() {
        return true;
    }
    if op == "close" {
        s.particles = None;
        return true;
    }
    if op == "make" {
        make(e, s);
        return true;
    }
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let Some(ui) = s.particles.as_mut() else {
        return true;
    };
    let set = &mut ui.set;
    let (key, rest) = op.split_once(' ').unwrap_or((op, ""));
    match key {
        "preset" => {
            let take = set.seed;
            *set = preset(rest);
            set.seed = take;
        }
        "from" => {
            if let Some(f) = From::ALL.iter().find(|f| f.1 == rest) {
                set.from = f.0;
            }
        }
        "look" => {
            if let Some(l) = Look::ALL.iter().find(|l| l.1 == rest) {
                set.look = l.0;
            }
        }
        "collide" => {
            if let Some(c) = Collide::ALL.iter().find(|c| c.1 == rest) {
                set.collide = c.0;
            }
        }
        "colour" => match rest {
            "start" => set.colour.0 = colour,
            "end" => set.colour.1 = colour,
            _ => {}
        },
        "take" => set.seed = set.seed.wrapping_add(1),
        "warm" => set.warm = rest == "on",
        "set" => {
            let (k, v) = rest.split_once(' ').unwrap_or((rest, ""));
            let Ok(v) = v.trim().parse::<f32>() else {
                return true;
            };
            match k {
                "rate" => set.rate = v,
                "speed" => set.speed = v,
                "direction" => set.direction = v,
                "spread" => set.spread = v,
                "gravity" => set.gravity = v,
                "wind" => set.wind = v,
                "turbulence" => set.turbulence = v,
                "life" => set.life = v,
                "size-start" => set.size.0 = v,
                "size-end" => set.size.1 = v,
                "opacity-start" => set.opacity.0 = v,
                "opacity-end" => set.opacity.1 = v,
                "frames" => set.frames = v.max(1.0) as u32,
                "x" => set.point.0 = v,
                "y" => set.point.1 = v,
                _ => {}
            }
        }
        _ => {}
    }
    *set = set.clone().fixed();
    remake_preview(e, s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        set: &Settings,
        em: Emitter,
        size: (u32, u32),
        frames: u32,
        walls: Option<Arc<Vec<u8>>>,
    ) -> Vec<Vec<u8>> {
        let mut sim = Sim::new(set, em, size, 24, walls);
        (0..frames)
            .map(|_| {
                sim.step();
                sim.draw(1.0).2
            })
            .collect()
    }

    fn ink(px: &[u8]) -> usize {
        px.chunks(4).filter(|p| p[3] > 0).count()
    }

    #[test]
    fn the_same_settings_make_the_same_frames_and_another_take_differs() {
        for (id, _) in PRESETS {
            let set = preset(id);
            let em = match set.from {
                From::Top => Emitter::Top,
                _ => Emitter::Point(80.0, 70.0),
            };
            let a = run(&set, em.clone(), (160, 120), 12, None);
            let b = run(&set, em.clone(), (160, 120), 12, None);
            assert_eq!(a, b, "{id}: not the same twice");
            assert!(a.iter().any(|f| ink(f) > 0), "{id}: nothing drawn");
            let other = Settings {
                seed: set.seed + 1,
                ..set.clone()
            };
            assert_ne!(
                a,
                run(&other, em, (160, 120), 12, None),
                "{id}: takes match"
            );
        }
    }

    #[test]
    fn snow_falls_from_a_drawn_line_and_settles_on_the_ground() {
        let (w, h) = (200u32, 160u32);
        // a line across the top third; the ground: a solid band at the bottom
        let line = Emitter::line(vec![(20.0, 40.0), (100.0, 30.0), (180.0, 45.0)]);
        let mut ground = vec![0u8; (w * h) as usize];
        for y in 140..h {
            for x in 0..w {
                ground[(y * w + x) as usize] = 255;
            }
        }
        let set = Settings {
            warm: false,
            rate: 200.0,
            speed: 80.0,
            gravity: 60.0,
            life: 30.0,
            ..preset("snow")
        };
        let mut sim = Sim::new(&set, line, (w, h), 24, Some(Arc::new(ground)));
        sim.step();
        // born on the line: none above it, none far below yet
        for p in &sim.alive {
            assert!(p.y > 20.0 && p.y < 60.0, "born off the line: {p:?}");
            assert!(p.x > 10.0 && p.x < 190.0);
        }
        for _ in 0..96 {
            sim.step();
        }
        let settled: Vec<&Particle> = sim.alive.iter().filter(|p| p.settled).collect();
        assert!(settled.len() > 20, "snow settles on the ground");
        for p in settled {
            assert!(
                p.y >= 120.0 && p.y < 141.0,
                "settled on top of the ground: {p:?}"
            );
        }
        // nothing passes through it (well inside the picture: off its sides there's no
        // ground, and a flake can drift back in under it)
        assert!(
            sim.alive
                .iter()
                .filter(|p| p.x >= 30.0 && p.x < w as f32 - 30.0)
                .all(|p| p.y < 141.0)
        );
    }

    #[test]
    fn rain_vanishes_on_lines_and_sparks_bounce() {
        let (w, h) = (120u32, 120u32);
        let mut floor = vec![0u8; (w * h) as usize];
        for x in 0..w {
            for y in 80..84 {
                floor[(y * w + x) as usize] = 255;
            }
        }
        let floor = Arc::new(floor);
        let rain = Settings {
            warm: false,
            ..preset("rain")
        };
        let mut sim = Sim::new(&rain, Emitter::Top, (w, h), 24, Some(floor.clone()));
        for _ in 0..48 {
            sim.step();
            assert!(
                sim.alive
                    .iter()
                    .filter(|p| p.x >= 0.0 && p.x < w as f32)
                    .all(|p| p.y < 84.0),
                "rain went through the line"
            );
        }
        let sparks = Settings {
            warm: false,
            direction: 90.0,
            spread: 10.0,
            life: 3.0,
            ..preset("sparks")
        };
        let mut sim = Sim::new(&sparks, Emitter::Point(60.0, 40.0), (w, h), 24, Some(floor));
        let mut went_up = false;
        for _ in 0..30 {
            sim.step();
            went_up |= sim.alive.iter().any(|p| p.vy < 0.0 && p.age > 0.2);
            assert!(
                sim.alive
                    .iter()
                    .filter(|p| p.x >= 0.0 && p.x < w as f32)
                    .all(|p| p.y < 84.0)
            );
        }
        assert!(went_up, "sparks bounce back up off the line");
    }

    #[test]
    fn a_warm_start_is_full_at_once_and_smoke_grows_and_fades() {
        let snow = preset("snow");
        let warm = run(&snow, Emitter::Top, (200, 150), 1, None);
        let cold = run(
            &Settings {
                warm: false,
                ..snow
            },
            Emitter::Top,
            (200, 150),
            1,
            None,
        );
        assert!(ink(&warm[0]) > ink(&cold[0]) * 3);
        // half-way down the picture already, warm
        let lower = |px: &[u8]| px.chunks(4).skip(200 * 100).filter(|p| p[3] > 0).count();
        assert!(lower(&warm[0]) > 0 && lower(&cold[0]) == 0);
        // smoke: puffs bigger and fainter as they rise
        let smoke = Settings {
            warm: false,
            turbulence: 0.0,
            wind: 0.0,
            spread: 0.0,
            ..preset("smoke")
        };
        let mut sim = Sim::new(&smoke, Emitter::Point(100.0, 140.0), (200, 150), 24, None);
        for _ in 0..40 {
            sim.step();
        }
        let old = sim.alive.iter().map(|p| p.age).fold(0.0f32, f32::max);
        assert!(old > 1.0);
        let oldest = sim.alive.iter().find(|p| p.age == old).unwrap();
        assert!(oldest.y < 120.0, "smoke rises");
    }

    #[test]
    fn settings_come_back_from_a_file_and_are_kept_in_range() {
        let set = preset("sparks");
        let back: Settings = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!(back, set);
        let wild = Settings {
            rate: f32::NAN,
            life: -4.0,
            frames: 999_999,
            opacity: (3.0, -1.0),
            ..set
        }
        .fixed();
        assert_eq!(wild.rate, 60.0);
        assert_eq!(wild.life, 0.05);
        assert_eq!(wild.frames, MOST_FRAMES);
        assert_eq!(wild.opacity, (1.0, 0.0));
    }

    #[test]
    fn a_line_and_an_area_emit_where_they_are() {
        let mut r = Rng::new(7);
        let em = Emitter::line(vec![(0.0, 0.0), (100.0, 0.0)]);
        for _ in 0..50 {
            let (x, y) = em.spawn(&mut r, (100, 100), 4.0);
            assert!((0.0..=100.0).contains(&x) && y == 0.0);
        }
        let mut mask = vec![0u8; 100 * 100];
        for y in 40..60 {
            for x in 10..30 {
                mask[y * 100 + x] = 255;
            }
        }
        let em = Emitter::area(&mask, (100, 100));
        for _ in 0..50 {
            let (x, y) = em.spawn(&mut r, (100, 100), 4.0);
            assert!((10.0..30.0).contains(&x) && (40.0..60.0).contains(&y));
        }
        assert!(Emitter::area(&[0; 100], (10, 10)).is_empty());
    }
    #[test]
    fn make_lays_snow_from_a_stroke_on_a_new_layer_a_drawing_a_frame_in_one_step() {
        use crate::shell::engine::{Phase, Sample};
        use std::time::Instant;
        let (w, h) = (200u32, 140u32);
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        s.frame = 0;
        // a line drawn across the top: where the snow comes from
        s.tool = crate::state::Tool::Brush;
        for (k, x) in (20..=180).step_by(10).enumerate() {
            let phase = if k == 0 { Phase::Down } else { Phase::Move };
            e.pointer(
                &mut s,
                phase,
                Sample {
                    x: x as f32,
                    y: 30.0,
                    pressure: 0.6,
                    tilt: (0.0, 0.0),
                    ms: k as u32 * 16,
                },
            );
        }
        e.pointer(
            &mut s,
            Phase::Up,
            Sample {
                x: 180.0,
                y: 30.0,
                pressure: 0.6,
                tilt: (0.0, 0.0),
                ms: 400,
            },
        );
        e.tick(&mut s, Instant::now());
        let layers = s.sheet.tracks.len();
        let depth = e.painter.undo_depth();
        for a in [
            OPEN,
            "Particles: preset snow",
            "Particles: from stroke",
            "Particles: warm off",
            "Particles: set frames 12",
            "Particles: colour start",
        ] {
            assert!(apply(&mut e, &mut s, a), "{a}");
        }
        let ui = s.particles.as_ref().unwrap();
        assert!(ui.note.is_empty(), "{}", ui.note);
        assert_eq!(ui.preview.len(), 12);
        let set = ui.set.clone();
        // (the lines it meets: the stroke's layer, picked as Make starts)
        let walls = walls_of(&mut e, &set);
        assert!(walls.is_some());
        assert_eq!(make(&mut e, &mut s), 12);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks.len(), layers + 1);
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.layer == e.painter.active_layer())
            .unwrap()
            .clone();
        assert_eq!(t.kind, 'C');
        let ds: Vec<u32> = (0..12).map(|f| t.drawing_at(f)).collect();
        assert_eq!(
            ds.iter().collect::<std::collections::HashSet<_>>().len(),
            12,
            "a drawing a frame: {ds:?}"
        );
        // the frames are the simulation's, frame for frame (what playback and export show)
        let mut sim = Sim::new(
            &set,
            emitter_of(&e, &set, (w, h)).unwrap(),
            (w, h),
            s.fps,
            walls,
        );
        for (f, d) in ds.iter().enumerate() {
            sim.step();
            let want = sim.draw(1.0).2;
            frames::load_drawings(&mut e, &[*d]);
            let got = e.drawing_rgba(*d);
            assert_eq!(got.len(), want.len());
            let differ = got
                .chunks(4)
                .zip(want.chunks(4))
                .filter(|(a, b)| a[3].abs_diff(b[3]) > 2)
                .count();
            assert!(differ < 4, "frame {f}: {differ} pixels differ");
        }
        // falling: lower on the last frame than on the first
        let low = |px: &[u8]| {
            px.chunks(4)
                .enumerate()
                .filter(|(_, p)| p[3] > 0)
                .map(|(i, _)| i as u32 / w)
                .max()
                .unwrap_or(0)
        };
        assert!(low(&e.drawing_rgba(ds[11])) > low(&e.drawing_rgba(ds[0])) + 5);
        // one undo takes it all away
        assert!(e.apply(&mut s, &crate::state::Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks.len(), layers);
        assert_eq!(e.painter.undo_depth(), depth);
    }
}
