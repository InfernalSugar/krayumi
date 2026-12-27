//! Scoring a round (`apps/web/src/lib/drill-metrics.ts` and `drill-grade.ts`): the
//! grader's fundamentals score, blended with plain line maths on the line drills (ADR-0002).
//!
//! - **straightness:** the largest distance of any point from the chord between the
//!   stroke's ends, over the chord's length (0 = ruler-straight);
//! - **endpoint error:** how far the stroke's ends are from the target dots (best pairing,
//!   mean distance), over the dots' distance;
//! - **angle error:** degrees between the stroke's least-squares direction and the target's;
//! - **taper:** how the stroke's pressure drops from the thick end to the thin one.
//!
//! Squares, boxes, circles and flowing curves are scored on their lines ([`crate::edges`]).

use grader::{GradeOptions, Gray, ScoreCurve, Stroke, StrokePoint, Weights};

use crate::edges::{self, EdgeMetrics};
use crate::svg::Pt;
use crate::{Drill, Target};

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}
fn dist(a: Pt, b: Pt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}
fn pt_of(p: &StrokePoint) -> Pt {
    Pt {
        x: p.x as f64,
        y: p.y as f64,
    }
}

pub fn path_length(pts: &[Pt]) -> f64 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// The longest visible (non-eraser) stroke: the one meant as "the line".
pub fn main_stroke(strokes: &[Stroke]) -> Option<&[StrokePoint]> {
    let mut best: Option<&[StrokePoint]> = None;
    let mut best_len = 0.0;
    for s in strokes {
        if s.eraser || s.points.len() < 2 {
            continue;
        }
        let pts: Vec<Pt> = s.points.iter().map(pt_of).collect();
        let len = path_length(&pts);
        if len > best_len {
            best = Some(&s.points);
            best_len = len;
        }
    }
    best
}

/// Max deviation from the end-to-end chord ÷ chord length.
pub fn straightness(pts: &[Pt]) -> f64 {
    if pts.len() < 2 {
        return 1.0;
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let len = dist(a, b);
    if len < 1.0 {
        return 1.0;
    }
    let max = pts
        .iter()
        .map(|p| ((b.x - a.x) * (a.y - p.y) - (a.x - p.x) * (b.y - a.y)).abs() / len)
        .fold(0.0, f64::max);
    max / len
}

/// Mean distance from the stroke's ends to the two dots (either order) ÷ dot distance.
pub fn endpoint_error(pts: &[Pt], a: Pt, b: Pt) -> f64 {
    if pts.is_empty() {
        return 1.0;
    }
    let (s, e) = (pts[0], pts[pts.len() - 1]);
    let span = dist(a, b).max(1.0);
    let forward = (dist(s, a) + dist(e, b)) / 2.0;
    let backward = (dist(s, b) + dist(e, a)) / 2.0;
    forward.min(backward) / span
}

/// Direction of the least-squares line through the points, degrees in [0, 180).
pub fn stroke_angle(pts: &[Pt]) -> f64 {
    let k = pts.len() as f64;
    let mx = pts.iter().map(|p| p.x).sum::<f64>() / k;
    let my = pts.iter().map(|p| p.y).sum::<f64>() / k;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in pts {
        sxx += (p.x - mx).powi(2);
        syy += (p.y - my).powi(2);
        sxy += (p.x - mx) * (p.y - my);
    }
    let deg = (0.5 * (2.0 * sxy).atan2(sxx - syy) * 180.0) / std::f64::consts::PI;
    ((deg % 180.0) + 180.0) % 180.0
}

/// Smallest difference between two undirected line angles, 0–90°.
pub fn angle_error(a: f64, b: f64) -> f64 {
    let d = ((((a - b) % 180.0) + 180.0) % 180.0).abs();
    d.min(180.0 - d)
}

/// At or below `good` scores 1, at or beyond `bad` 0, linear between.
fn from_tolerance(v: f64, good: f64, bad: f64) -> f64 {
    clamp01(1.0 - (v - good) / (bad - good))
}
const STRAIGHT: (f64, f64) = (0.01, 0.08);
const ENDPOINT: (f64, f64) = (0.02, 0.22);
const ANGLE: (f64, f64) = (1.0, 20.0);
const TAPER_DROP: (f64, f64) = (0.6, 0.05);
/// Pressures that barely change (a mouse) can't show a taper.
pub const MIN_PRESSURE_RANGE: f64 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Taper {
    pub drop: f64,
    pub steadiness: f64,
    pub score: f64,
}

/// The stroke's taper, from its pen pressure (None: flat pressure, a mouse).
pub fn taper_metrics(points: &[StrokePoint], thick: Option<Pt>) -> Option<Taper> {
    if points.len() < 4 {
        return None;
    }
    let mut pts: Vec<StrokePoint> = points.to_vec();
    if let Some(t) = thick
        && dist(pt_of(&pts[pts.len() - 1]), t) < dist(pt_of(&pts[0]), t)
    {
        pts.reverse();
    }
    let ps: Vec<f64> = pts.iter().map(|p| p.pressure as f64).collect();
    let hi = ps.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo = ps.iter().copied().fold(f64::INFINITY, f64::min);
    if hi - lo < MIN_PRESSURE_RANGE {
        return None;
    }
    let mut along = vec![0.0];
    for i in 1..pts.len() {
        along.push(along[i - 1] + dist(pt_of(&pts[i - 1]), pt_of(&pts[i])));
    }
    let total = match *along.last().unwrap() {
        0.0 => 1.0,
        t => t,
    };
    let mean = |from: f64, to: f64| {
        let v: Vec<f64> = ps
            .iter()
            .enumerate()
            .filter(|(i, _)| along[*i] / total >= from && along[*i] / total <= to)
            .map(|(_, &x)| x)
            .collect();
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    let start = mean(0.0, 0.25);
    let end = mean(0.75, 1.0);
    let drop = if start > 0.0 {
        (start - end) / start
    } else {
        0.0
    };
    let smooth: Vec<f64> = (0..ps.len())
        .map(|i| {
            let win = &ps[i.saturating_sub(2)..(i + 3).min(ps.len())];
            win.iter().sum::<f64>() / win.len() as f64
        })
        .collect();
    let (mut down, mut up) = (0.0, 0.0);
    for i in 1..smooth.len() {
        let d = smooth[i] - smooth[i - 1];
        if d < 0.0 { down -= d } else { up += d }
    }
    let steadiness = if down + up > 0.0 {
        down / (down + up)
    } else {
        0.0
    };
    let drop_score = clamp01((drop - TAPER_DROP.1) / (TAPER_DROP.0 - TAPER_DROP.1));
    Some(Taper {
        drop,
        steadiness,
        score: 0.75 * drop_score + 0.25 * steadiness,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
    pub straightness: f64,
    pub endpoint_error: Option<f64>,
    pub angle_error: Option<f64>,
    pub taper: Option<Taper>,
    /// 0–1 blend of the above
    pub score: f64,
}

/// The line drills' metrics for the main stroke.
pub fn line_metrics(strokes: &[Stroke], target: &Target) -> Option<LineMetrics> {
    let raw = main_stroke(strokes)?;
    let pts: Vec<Pt> = raw.iter().map(pt_of).collect();
    let s = straightness(&pts);
    let s_score = from_tolerance(s, STRAIGHT.0, STRAIGHT.1);
    let base = LineMetrics {
        straightness: s,
        endpoint_error: None,
        angle_error: None,
        taper: None,
        score: s_score,
    };
    if let Some((a, b)) = target.taper {
        let e = endpoint_error(&pts, a, b);
        let e_score = from_tolerance(e, ENDPOINT.0, ENDPOINT.1);
        let taper = taper_metrics(raw, Some(a));
        return Some(LineMetrics {
            endpoint_error: Some(e),
            taper,
            score: match taper {
                Some(t) => 0.5 * t.score + 0.25 * s_score + 0.25 * e_score,
                None => 0.5 * s_score + 0.5 * e_score,
            },
            ..base
        });
    }
    if let Some((a, b)) = target.segment {
        let e = endpoint_error(&pts, a, b);
        return Some(LineMetrics {
            endpoint_error: Some(e),
            score: 0.5 * s_score + 0.5 * from_tolerance(e, ENDPOINT.0, ENDPOINT.1),
            ..base
        });
    }
    if let Some(angle) = target.angle {
        let err = angle_error(stroke_angle(&pts), angle);
        return Some(LineMetrics {
            angle_error: Some(err),
            score: 0.65 * from_tolerance(err, ANGLE.0, ANGLE.1) + 0.35 * s_score,
            ..base
        });
    }
    Some(base)
}

/// Share of the round score from the line metrics (the rest is the grader).
pub const LINE_METRIC_SHARE: f64 = 0.6;

/// Round score 1–10: the grader's, blended with the line metrics when there are any.
pub fn round_score(grader_score: f64, line: Option<&LineMetrics>) -> f64 {
    let s = match line {
        Some(l) => {
            (1.0 - LINE_METRIC_SHARE) * grader_score + LINE_METRIC_SHARE * (1.0 + 9.0 * l.score)
        }
        None => grader_score,
    };
    crate::js::round(s.clamp(1.0, 10.0) * 10.0) / 10.0
}

/// One round's result.
#[derive(Debug, Clone)]
pub struct RoundResult {
    /// 1–10
    pub score: f64,
    /// the grader's own 1–10
    pub grader_score: f64,
    /// 0–1, from the strokes (None: no strokes)
    pub line_confidence: Option<f64>,
    pub line: Option<LineMetrics>,
    /// a drawing of several lines: how they came out
    pub edges: Option<EdgeMetrics>,
    /// the grade, for the tips (None: a blank drawing)
    pub grade: Option<grader::Grade>,
}

/// Luminance on white, as the website reads a canvas (`toGray`).
pub fn to_gray(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = p[3] as f64 / 255.0;
            let luma = 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
            crate::js::round(luma * a + 255.0 * (1.0 - a)) as u8
        })
        .collect()
}

/// The grader's working area: the classic 800 × 600; larger drawings are scaled down.
pub const ANALYSIS_PIXELS: f64 = 800.0 * 600.0;

/// Area-average downscale of a grey picture.
fn downscale(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh];
    for y in 0..dh {
        let y0 = (y * sh) / dh;
        let y1 = (y0 + 1).max(((y + 1) * sh) / dh);
        for x in 0..dw {
            let x0 = (x * sw) / dw;
            let x1 = (x0 + 1).max(((x + 1) * sw) / dw);
            let mut sum = 0u64;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    sum += src[yy * sw + xx] as u64;
                }
            }
            out[y * dw + x] = crate::js::round(sum as f64 / ((y1 - y0) * (x1 - x0)) as f64) as u8;
        }
    }
    out
}

/// How near the drawing's lights and darks are to the answer's, 0–1: both seen a little out
/// of focus (hatching and scribbles read as the grey they make), over the shapes the answer
/// has and whatever was drawn. The grader compares patterns: four cells of one flat black
/// pass there for four steps of grey.
pub fn tone_match(drawing: &[u8], answer: &[u8], w: usize, h: usize) -> f64 {
    const CELL: usize = 20;
    let (mut sum, mut n) = (0.0, 0.0);
    for y0 in (0..h).step_by(CELL) {
        for x0 in (0..w).step_by(CELL) {
            let (mut d, mut a, mut k) = (0u64, 0u64, 0u64);
            for y in y0..(y0 + CELL).min(h) {
                for x in x0..(x0 + CELL).min(w) {
                    d += drawing[y * w + x] as u64;
                    a += answer[y * w + x] as u64;
                    k += 1;
                }
            }
            let (d, a) = (d as f64 / k as f64, a as f64 / k as f64);
            if d < 248.0 || a < 248.0 {
                sum += (d - a).abs() / 255.0;
                n += 1.0;
            }
        }
    }
    if n == 0.0 {
        return 0.0;
    }
    from_tolerance(sum / n, 0.05, 0.36)
}

/// Share of a light-and-dark round from [`tone_match`] (the rest is the grader).
pub const TONE_SHARE: f64 = 0.6;

/// Scores one round: blind drills on line confidence alone; line drills the grader blended
/// with the line maths; the rest the grader's fundamentals score with the drill's weights.
/// `drawing` and `answer` are grey pictures `w` × `h` (the answer as `to_gray` reads its
/// SVG drawn on white).
pub fn grade_round(
    drill: &Drill,
    w: usize,
    h: usize,
    drawing: &[u8],
    answer: &[u8],
    strokes: &[Stroke],
    target: &Target,
) -> RoundResult {
    let blank = RoundResult {
        score: 1.0,
        grader_score: 1.0,
        line_confidence: None,
        line: None,
        edges: None,
        grade: None,
    };
    // (ink on the paper is a drawing, whatever made it: Fill, a shape or a selection leave
    // no strokes)
    let inked = drawing.iter().filter(|v| **v < 240).count() >= 12;
    if !inked || drawing.len() != w * h || answer.len() != w * h {
        return blank;
    }
    let weights = drill.weights.map(|v| Weights {
        placement: v.placement as f32,
        outline: v.outline as f32,
        silhouette: v.silhouette as f32,
        grid: v.grid as f32,
        tone: v.tone as f32,
        ssim: v.ssim as f32,
        line_confidence: v.line_confidence as f32,
        keypoints: v.keypoints as f32,
        angles: 0.0,
    });
    let curve = drill.curve.map(|c| {
        let d = ScoreCurve::default();
        ScoreCurve {
            floor: c.floor.map_or(d.floor, |v| v as f32),
            pass: c.pass.map_or(d.pass, |v| v as f32),
            gamma: c.gamma.map_or(d.gamma, |v| v as f32),
        }
    });
    // the grader works at 800 × 600 at most
    let area = (w * h) as f64;
    let (gw, gh, k) = if area <= ANALYSIS_PIXELS * 1.05 {
        (w, h, 1.0)
    } else {
        let k = (ANALYSIS_PIXELS / area).sqrt();
        (
            (crate::js::round(w as f64 * k) as usize).max(1),
            (crate::js::round(h as f64 * k) as usize).max(1),
            k,
        )
    };
    let scaled: Vec<Stroke> = strokes
        .iter()
        .map(|s| Stroke {
            points: s
                .points
                .iter()
                .map(|p| StrokePoint {
                    x: (p.x as f64 * k) as f32,
                    y: (p.y as f64 * k) as f32,
                    ..*p
                })
                .collect(),
            ..s.clone()
        })
        .collect();
    let (d, r) = if k == 1.0 {
        (drawing.to_vec(), answer.to_vec())
    } else {
        (
            downscale(drawing, w, h, gw, gh),
            downscale(answer, w, h, gw, gh),
        )
    };
    let opts = GradeOptions {
        strokes: scaled,
        weights,
        curve,
        relevance_gate: Some(drill.kind != "values"),
        ..GradeOptions::default()
    };
    let (Ok(d), Ok(r)) = (
        Gray::new(gw as u32, gh as u32, d),
        Gray::new(gw as u32, gh as u32, r),
    ) else {
        return blank;
    };
    let Ok(g) = grader::grade_with(&d, &r, &opts) else {
        return blank;
    };
    if g.flags.iter().any(|f| f == "blank") {
        return blank;
    }
    let line_confidence = g.measurement("line_confidence").map(|v| v as f64);
    let grader_score = g.score as f64;
    if drill.blind {
        let score = crate::js::round((1.0 + 9.0 * line_confidence.unwrap_or(0.0)) * 10.0) / 10.0;
        return RoundResult {
            score,
            grader_score,
            line_confidence,
            line: None,
            edges: None,
            grade: Some(g),
        };
    }
    // one line with a target of its own; or several, each followed on the paper
    let single = drill.kind == "lines"
        && (target.segment.is_some() || target.angle.is_some() || target.taper.is_some());
    let line = if single {
        line_metrics(strokes, target)
    } else {
        None
    };
    let edges = (!single && ["lines", "boxes", "ellipses"].contains(&drill.kind.as_str()))
        .then(|| {
            let marked = target.guide.is_some();
            edges::measure(drawing, w, h, &edges::lines_of(&target.answer), marked)
        })
        .flatten();
    let score = match &edges {
        Some(m) => {
            // (drawn by eye, with nothing on the canvas to aim for: how much it looks like the
            // target counts too)
            let share = if target.guide.is_some() { 1.0 } else { 0.8 };
            let s = share * (1.0 + 9.0 * m.score) + (1.0 - share) * grader_score;
            crate::js::round(s.clamp(1.0, 10.0) * 10.0) / 10.0
        }
        // (light and dark: the greys themselves as well as their pattern)
        None if drill.kind == "values" => {
            let t = 1.0 + 9.0 * tone_match(drawing, answer, w, h);
            let s = TONE_SHARE * t + (1.0 - TONE_SHARE) * grader_score;
            crate::js::round(s.clamp(1.0, 10.0) * 10.0) / 10.0
        }
        None => round_score(grader_score, line.as_ref()),
    };
    RoundResult {
        score,
        grader_score,
        line_confidence,
        line,
        edges,
        grade: Some(g),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(pts: &[(f32, f32, f32)]) -> Stroke {
        Stroke {
            brush_id: "pen".into(),
            eraser: false,
            points: pts
                .iter()
                .map(|&(x, y, pressure)| StrokePoint {
                    x,
                    y,
                    pressure,
                    t: 0.0,
                })
                .collect(),
        }
    }

    #[test]
    fn the_line_maths_as_the_website_has_it() {
        let straight: Vec<Pt> = (0..=10)
            .map(|i| Pt {
                x: i as f64 * 10.0,
                y: 0.0,
            })
            .collect();
        assert_eq!(straightness(&straight), 0.0);
        let bent = [
            Pt { x: 0.0, y: 0.0 },
            Pt { x: 50.0, y: 10.0 },
            Pt { x: 100.0, y: 0.0 },
        ];
        assert!((straightness(&bent) - 0.1).abs() < 1e-12);
        let a = Pt { x: 0.0, y: 0.0 };
        let b = Pt { x: 100.0, y: 0.0 };
        assert_eq!(endpoint_error(&straight, b, a), 0.0, "either direction");
        assert!((stroke_angle(&[a, Pt { x: 10.0, y: 10.0 }]) - 45.0).abs() < 1e-9);
        assert_eq!(angle_error(10.0, 170.0), 20.0);
        // a thick → thin stroke tapers; flat pressure (a mouse) gives none
        let taper: Vec<(f32, f32, f32)> = (0..20)
            .map(|i| (i as f32 * 10.0, 0.0, 1.0 - i as f32 / 20.0))
            .collect();
        let t = taper_metrics(&stroke(&taper).points, Some(a)).unwrap();
        assert!(t.score > 0.9, "{t:?}");
        let flat: Vec<(f32, f32, f32)> = (0..20).map(|i| (i as f32 * 10.0, 0.0, 0.5)).collect();
        assert!(taper_metrics(&stroke(&flat).points, Some(a)).is_none());
        assert_eq!(round_score(5.0, None), 5.0);
        let perfect = LineMetrics {
            straightness: 0.0,
            endpoint_error: Some(0.0),
            angle_error: None,
            taper: None,
            score: 1.0,
        };
        assert_eq!(round_score(5.0, Some(&perfect)), 8.0);
    }

    #[test]
    fn grey_reads_as_the_website_reads_it() {
        assert_eq!(
            to_gray(&[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0]),
            vec![255, 0, 255]
        );
    }
}
