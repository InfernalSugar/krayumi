//! Drawing assistants (Krita's), as the current app's `assistants.ts`: shapes a stroke
//! follows on a layer with drawing assist. An ellipse (a stroke started on it follows it),
//! concentric ellipses (the one through the start), parallel lines, an infinite ruler (a
//! stroke started on it) and a vanishing point; `strength` 0–1 pulls the stroke to it.
//! Then Krita's spline (a curve: a stroke started on it follows it) and fisheye point
//! (curvilinear perspective: lines bend as ellipses through its two vanishing points).

use serde::{Deserialize, Serialize};

use super::guides::Pt;

/// The kinds (id, name), as the current app's `ASSISTANT_KINDS`.
pub const KINDS: [(&str, &str); 7] = [
    ("ellipse", "Ellipse"),
    ("concentric", "Concentric ellipses"),
    ("parallel", "Parallel lines"),
    ("infinite", "Infinite ruler"),
    ("vanishing", "Vanishing point"),
    ("spline", "Curve"),
    ("fisheye", "Fisheye"),
];

/// How many a project keeps.
pub const MAX: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assistant {
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
    /// degrees, anticlockwise from the right (screen y down)
    pub angle: f32,
    pub strength: f32,
    /// a curve's four points (x, y each: start, two handles, end); empty for other kinds
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pts: Vec<f32>,
}

impl Assistant {
    /// A curve's four points.
    pub fn curve(&self) -> Option<[Pt; 4]> {
        (self.kind == "spline" && self.pts.len() == 8).then(|| {
            let p = &self.pts;
            [[p[0], p[1]], [p[2], p[3]], [p[4], p[5]], [p[6], p[7]]]
        })
    }
}

/// A new assistant of `kind` about the middle of a `w`×`h` canvas.
pub fn new_assistant(kind: &str, w: f32, h: f32) -> Assistant {
    let r = w.min(h) / 4.0;
    Assistant {
        kind: kind.into(),
        x: w / 2.0,
        y: h / 2.0,
        rx: r,
        ry: r * 0.5,
        angle: 0.0,
        strength: 1.0,
        // an S across the middle
        pts: if kind == "spline" {
            vec![
                w * 0.25,
                h * 0.6,
                w * 0.4,
                h * 0.3,
                w * 0.6,
                h * 0.7,
                w * 0.75,
                h * 0.4,
            ]
        } else {
            Vec::new()
        },
    }
}

/// Assistants from anywhere, checked and kept in range (`readAssistants`).
pub fn read_assistants(v: Option<&serde_json::Value>) -> Vec<Assistant> {
    let Some(list) = v.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let num = |o: &serde_json::Value, k: &str, lo: f64, hi: f64, d: f64| {
        o.get(k)
            .and_then(serde_json::Value::as_f64)
            .filter(|v| v.is_finite())
            .map_or(d, |v| v.clamp(lo, hi)) as f32
    };
    list.iter()
        .filter(|o| {
            o.get("kind")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|k| KINDS.iter().any(|(id, _)| *id == k))
        })
        .take(MAX)
        .map(|o| Assistant {
            kind: o["kind"].as_str().unwrap_or("ellipse").into(),
            x: num(o, "x", -1e5, 1e5, 0.0),
            y: num(o, "y", -1e5, 1e5, 0.0),
            rx: num(o, "rx", 1.0, 1e5, 100.0),
            ry: num(o, "ry", 1.0, 1e5, 50.0),
            angle: num(o, "angle", -1e6, 1e6, 0.0).rem_euclid(360.0),
            strength: num(o, "strength", 0.0, 1.0, 1.0),
            pts: o
                .get("pts")
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(serde_json::Value::as_f64)
                        .filter(|v| v.is_finite())
                        .map(|v| v.clamp(-1e5, 1e5) as f32)
                        .collect::<Vec<f32>>()
                })
                .filter(|p| p.len() == 8)
                .unwrap_or_default(),
        })
        // (a curve needs its points)
        .filter(|a| a.kind != "spline" || a.pts.len() == 8)
        .collect()
}

/// A track a stroke follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Track {
    Line {
        origin: Pt,
        u: Pt,
    },
    Ellipse {
        c: Pt,
        rx: f32,
        ry: f32,
        angle: f32,
    },
    /// a cubic Bézier
    Curve([Pt; 4]),
}

/// A cubic Bézier's point at `t` (0–1).
fn bezier(c: &[Pt; 4], t: f32) -> Pt {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * c[0][0] + b * c[1][0] + d * c[2][0] + e * c[3][0],
        a * c[0][1] + b * c[1][1] + d * c[2][1] + e * c[3][1],
    ]
}

/// The `t` of the curve's point nearest `p`: the nearest of 64 samples, then narrowed.
fn nearest_t(c: &[Pt; 4], p: Pt) -> f32 {
    let d = |t: f32| {
        let q = bezier(c, t);
        (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)
    };
    let n = 64;
    let mut best = (0..=n)
        .map(|i| i as f32 / n as f32)
        .min_by(|a, b| d(*a).total_cmp(&d(*b)))
        .unwrap_or(0.0);
    let mut step = 1.0 / n as f32;
    for _ in 0..12 {
        step /= 2.0;
        for t in [(best - step).max(0.0), (best + step).min(1.0)] {
            if d(t) < d(best) {
                best = t;
            }
        }
    }
    best
}

/// The curve's direction at `t` (a unit vector).
fn curve_dir(c: &[Pt; 4], t: f32) -> Pt {
    let (a, b) = (
        bezier(c, (t - 0.01).max(0.0)),
        bezier(c, (t + 0.01).min(1.0)),
    );
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-6);
    [dx / l, dy / l]
}

/// A way a stroke may go: the direction it starts in, its track, how hard it's pulled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub dir: Pt,
    pub track: Track,
    pub strength: f32,
}

fn unit_of(deg: f32) -> Pt {
    let a = deg.to_radians();
    [a.cos(), -a.sin()]
}

fn local(c: Pt, angle: f32, p: Pt) -> Pt {
    let [ux, uy] = unit_of(angle);
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [dx * ux + dy * uy, -dx * uy + dy * ux]
}

fn world(c: Pt, angle: f32, q: Pt) -> Pt {
    let [ux, uy] = unit_of(angle);
    [c[0] + q[0] * ux - q[1] * uy, c[1] + q[0] * uy + q[1] * ux]
}

/// The point of `t` nearest `p` (an ellipse: along the ray from its centre, near enough).
pub fn on_track(t: Track, p: Pt) -> Pt {
    match t {
        Track::Line { origin, u } => {
            let s = (p[0] - origin[0]) * u[0] + (p[1] - origin[1]) * u[1];
            [origin[0] + s * u[0], origin[1] + s * u[1]]
        }
        Track::Ellipse { c, rx, ry, angle } => {
            let [u, v] = local(c, angle, p);
            let a = (v / ry).atan2(u / rx);
            world(c, angle, [rx * a.cos(), ry * a.sin()])
        }
        Track::Curve(k) => bezier(&k, nearest_t(&k, p)),
    }
}

fn tangent(c: Pt, rx: f32, ry: f32, angle: f32, p: Pt) -> Pt {
    let [u, v] = local(c, angle, p);
    let a = (v / ry).atan2(u / rx);
    let d = [-rx * a.sin(), ry * a.cos()];
    let [ux, uy] = unit_of(angle);
    let w = [d[0] * ux - d[1] * uy, d[0] * uy + d[1] * ux];
    let l = w[0].hypot(w[1]).max(1e-6);
    [w[0] / l, w[1] / l]
}

/// The ways a stroke starting at `p` may go (`reach` px: how near an ellipse or an
/// infinite ruler a stroke must start to follow it).
pub fn choices_at(list: &[Assistant], p: Pt, reach: f32) -> Vec<Choice> {
    let mut out = Vec::new();
    for a in list {
        let c = [a.x, a.y];
        match a.kind.as_str() {
            "ellipse" | "concentric" => {
                let (mut rx, mut ry) = (a.rx, a.ry);
                if a.kind == "concentric" {
                    let [u, v] = local(c, a.angle, p);
                    let k = (u / a.rx).hypot(v / a.ry);
                    if k < 1e-3 {
                        continue;
                    }
                    (rx, ry) = (a.rx * k, a.ry * k);
                }
                let t = Track::Ellipse {
                    c,
                    rx,
                    ry,
                    angle: a.angle,
                };
                let on = on_track(t, p);
                if a.kind == "ellipse" && (on[0] - p[0]).hypot(on[1] - p[1]) > reach {
                    continue;
                }
                out.push(Choice {
                    dir: tangent(c, rx, ry, a.angle, on),
                    track: t,
                    strength: a.strength,
                });
            }
            "parallel" => {
                let u = unit_of(a.angle);
                out.push(Choice {
                    dir: u,
                    track: Track::Line { origin: p, u },
                    strength: a.strength,
                });
            }
            "infinite" => {
                let u = unit_of(a.angle);
                let t = Track::Line { origin: c, u };
                let on = on_track(t, p);
                if (on[0] - p[0]).hypot(on[1] - p[1]) <= reach {
                    out.push(Choice {
                        dir: u,
                        track: t,
                        strength: a.strength,
                    });
                }
            }
            "spline" => {
                let Some(k) = a.curve() else {
                    continue;
                };
                let t = nearest_t(&k, p);
                let on = bezier(&k, t);
                if (on[0] - p[0]).hypot(on[1] - p[1]) <= reach {
                    out.push(Choice {
                        dir: curve_dir(&k, t),
                        track: Track::Curve(k),
                        strength: a.strength,
                    });
                }
            }
            "fisheye" => {
                // the ellipse through both vanishing points (±rx along the horizon) and the
                // start; on the horizon, or past a vanishing point, the horizon itself
                let [u, v] = local(c, a.angle, p);
                let k = 1.0 - (u / a.rx).powi(2);
                if v.abs() < 1.0 || k <= 1e-3 {
                    let d = unit_of(a.angle);
                    out.push(Choice {
                        dir: d,
                        track: Track::Line { origin: p, u: d },
                        strength: a.strength,
                    });
                } else {
                    let ry = v.abs() / k.sqrt();
                    out.push(Choice {
                        dir: tangent(c, a.rx, ry, a.angle, p),
                        track: Track::Ellipse {
                            c,
                            rx: a.rx,
                            ry,
                            angle: a.angle,
                        },
                        strength: a.strength,
                    });
                }
            }
            _ => {
                let (dx, dy) = (a.x - p[0], a.y - p[1]);
                let l = dx.hypot(dy);
                if l < 1.0 {
                    continue;
                }
                let u = [dx / l, dy / l];
                out.push(Choice {
                    dir: u,
                    track: Track::Line { origin: p, u },
                    strength: a.strength,
                });
            }
        }
    }
    out
}

/// How well a direction fits the movement `d` (either way along it), 0–1.
pub fn fit(u: Pt, d: Pt) -> f32 {
    let l = d[0].hypot(d[1]);
    if l == 0.0 {
        return 0.0;
    }
    ((u[0] * d[0] + u[1] * d[1]) / l).abs()
}

/// The choice whose direction fits the movement `d` best.
pub fn choose(choices: &[Choice], d: Pt) -> Option<Choice> {
    choices
        .iter()
        .copied()
        .max_by(|a, b| fit(a.dir, d).total_cmp(&fit(b.dir, d)))
        .filter(|_| d[0].hypot(d[1]) > 0.0)
}

/// Where `p` goes on a stroke following `c`.
pub fn follow(c: &Choice, p: Pt) -> Pt {
    let q = on_track(c.track, p);
    [
        p[0] + (q[0] - p[0]) * c.strength,
        p[1] + (q[1] - p[1]) * c.strength,
    ]
}

/// Lines to draw an assistant with (as the current app's `assistantLines`).
pub fn lines(a: &Assistant, w: f32, h: f32) -> Vec<Vec<Pt>> {
    let span = w.hypot(h);
    let c = [a.x, a.y];
    let ellipse = |rx: f32, ry: f32| -> Vec<Pt> {
        (0..=72)
            .map(|i| {
                let t = i as f32 / 72.0 * std::f32::consts::TAU;
                world(c, a.angle, [rx * t.cos(), ry * t.sin()])
            })
            .collect()
    };
    let u = unit_of(a.angle);
    let line = |o: Pt| -> Vec<Pt> {
        vec![
            [o[0] - u[0] * span, o[1] - u[1] * span],
            [o[0] + u[0] * span, o[1] + u[1] * span],
        ]
    };
    match a.kind.as_str() {
        "ellipse" => vec![ellipse(a.rx, a.ry)],
        "concentric" => [0.5, 1.0, 1.5]
            .iter()
            .map(|k| ellipse(a.rx * k, a.ry * k))
            .collect(),
        "infinite" => vec![line(c)],
        "spline" => a
            .curve()
            .map(|k| vec![(0..=64).map(|i| bezier(&k, i as f32 / 64.0)).collect()])
            .unwrap_or_default(),
        "fisheye" => {
            let mut out: Vec<Vec<Pt>> = [0.15, 0.35, 0.6, 1.0, 1.6, 2.6]
                .iter()
                .map(|k| ellipse(a.rx, a.rx * k))
                .collect();
            out.push(line(c));
            out
        }
        "parallel" => {
            let n = [-u[1], u[0]];
            (-2..=2)
                .map(|k| {
                    let k = k as f32 * span * 0.1;
                    line([a.x + n[0] * k, a.y + n[1] * k])
                })
                .collect()
        }
        _ => (0..12)
            .map(|i| {
                let t = i as f32 / 12.0 * std::f32::consts::TAU;
                vec![c, [a.x + t.cos() * span, a.y + t.sin() * span]]
            })
            .collect(),
    }
}

/// An assistant's handles: its centre (or point), a turn / size handle, an ellipse's other
/// size (`len`: the turn handle's distance for a line).
pub fn handles(a: &Assistant, len: f32) -> (Pt, Option<Pt>, Option<Pt>) {
    let [ux, uy] = unit_of(a.angle);
    let round = a.kind == "ellipse" || a.kind == "concentric";
    // (a fisheye's turn handle is its vanishing point)
    let l = if round || a.kind == "fisheye" {
        a.rx
    } else {
        len
    };
    (
        [a.x, a.y],
        (a.kind != "vanishing").then_some([a.x + ux * l, a.y + uy * l]),
        round.then_some([a.x + uy * a.ry, a.y - ux * a.ry]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Pt, b: Pt) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.5, "{a:?} vs {b:?}");
    }

    #[test]
    fn the_same_as_the_current_app() {
        // (assistants.test.ts, case for case)
        let mut e = new_assistant("ellipse", 400.0, 400.0);
        (e.rx, e.ry) = (100.0, 50.0);
        let c = choose(
            &choices_at(std::slice::from_ref(&e), [300.0, 201.0], 8.0),
            [0.0, 5.0],
        )
        .unwrap();
        near(follow(&c, [200.0, 290.0]), [200.0, 250.0]);
        assert!(choices_at(std::slice::from_ref(&e), [330.0, 200.0], 8.0).is_empty());
        e.kind = "concentric".into();
        let c = choose(
            &choices_at(std::slice::from_ref(&e), [400.0, 200.0], 8.0),
            [0.0, 1.0],
        )
        .unwrap();
        near(follow(&c, [200.0, 80.0]), [200.0, 100.0]);
        let mut par = new_assistant("parallel", 400.0, 400.0);
        par.angle = 45.0;
        let c = choose(
            &choices_at(std::slice::from_ref(&par), [10.0, 10.0], 8.0),
            [1.0, -1.0],
        )
        .unwrap();
        near(follow(&c, [20.0, 20.0]), [10.0, 10.0]);
        let mut inf = new_assistant("infinite", 400.0, 400.0);
        (inf.x, inf.y) = (0.0, 100.0);
        assert!(choices_at(std::slice::from_ref(&inf), [50.0, 150.0], 8.0).is_empty());
        let r = choose(
            &choices_at(std::slice::from_ref(&inf), [50.0, 104.0], 8.0),
            [1.0, 0.0],
        )
        .unwrap();
        near(follow(&r, [900.0, 130.0]), [900.0, 100.0]);
        let mut vp = new_assistant("vanishing", 400.0, 400.0);
        (vp.x, vp.y) = (200.0, 0.0);
        let v = choose(
            &choices_at(std::slice::from_ref(&vp), [200.0, 300.0], 8.0),
            [0.0, -1.0],
        )
        .unwrap();
        near(follow(&v, [210.0, 250.0]), [200.0, 250.0]);
        // strength
        let mut b = new_assistant("parallel", 400.0, 400.0);
        (b.angle, b.strength) = (90.0, 0.5);
        let c = choose(&choices_at(&[b], [0.0, 0.0], 8.0), [1.0, 9.0]).unwrap();
        near(follow(&c, [10.0, 50.0]), [5.0, 50.0]);
        // reading
        let v = serde_json::json!([{"kind": "ellipse", "x": 1, "y": 2, "rx": -5, "ry": 9, "angle": 400, "strength": 3}, {"kind": "nope"}]);
        let a = read_assistants(Some(&v));
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].rx, a[0].angle, a[0].strength), (1.0, 40.0, 1.0));
    }

    #[test]
    fn a_curve_is_followed_from_on_it_only() {
        let mut a = new_assistant("spline", 400.0, 400.0);
        a.pts = vec![0.0, 100.0, 100.0, 100.0, 200.0, 100.0, 300.0, 100.0];
        // a straight curve along y = 100: a stroke started on it stays on it
        let c = choose(
            &choices_at(std::slice::from_ref(&a), [50.0, 103.0], 8.0),
            [1.0, 0.0],
        )
        .unwrap();
        near(follow(&c, [150.0, 130.0]), [150.0, 100.0]);
        assert!(choices_at(std::slice::from_ref(&a), [50.0, 140.0], 8.0).is_empty());
        // an arch
        a.pts = vec![60.0, 200.0, 160.0, 100.0, 240.0, 100.0, 340.0, 200.0];
        let c = choose(
            &choices_at(std::slice::from_ref(&a), [61.0, 199.0], 8.0),
            [14.0, -14.0],
        )
        .unwrap();
        near(follow(&c, [200.0, 140.0]), [200.0, 125.0]);
        // a bent one: its nearest point
        a.pts = vec![0.0, 0.0, 0.0, 200.0, 200.0, 200.0, 200.0, 0.0];
        let k = a.curve().unwrap();
        let mid = bezier(&k, 0.5);
        near(on_track(Track::Curve(k), [mid[0], mid[1] + 20.0]), mid);
        // read back with its points; a curve without them is left out
        let v = serde_json::to_value([&a]).unwrap();
        assert_eq!(read_assistants(Some(&v))[0].pts, a.pts);
        let bad = serde_json::json!([{"kind": "spline", "x": 0, "y": 0, "pts": [1, 2]}]);
        assert!(read_assistants(Some(&bad)).is_empty());
    }

    #[test]
    fn fisheye_lines_bend_through_its_vanishing_points() {
        let mut f = new_assistant("fisheye", 400.0, 400.0);
        (f.x, f.y, f.rx, f.angle) = (200.0, 200.0, 150.0, 0.0);
        // started above the middle: the ellipse through (50, 200), (350, 200) and the start
        let c = choose(
            &choices_at(std::slice::from_ref(&f), [200.0, 140.0], 8.0),
            [1.0, 0.0],
        )
        .unwrap();
        let Track::Ellipse { rx, ry, .. } = c.track else {
            panic!("an ellipse");
        };
        assert!(
            (rx - 150.0).abs() < 1e-3 && (ry - 60.0).abs() < 0.5,
            "{rx} {ry}"
        );
        // going right it curves down toward the vanishing point
        let q = follow(&c, [300.0, 140.0]);
        assert!(q[1] > 150.0, "{q:?}");
        // on the horizon: straight along it
        let h = choose(
            &choices_at(std::slice::from_ref(&f), [100.0, 200.0], 8.0),
            [1.0, 0.0],
        )
        .unwrap();
        near(follow(&h, [180.0, 230.0]), [180.0, 200.0]);
    }
}
