//! Scoring a round: 1 to 10, on one scale for every drill ([`crate::precise`]): how many
//! pixels off the drawing is, on an 800 × 600 page.
//!
//! - **One line** (ghosted lines, angles, line weight): where it starts and ends (or how it
//!   leans), how far it bends, and its taper: [`LineMetrics`].
//! - **Several lines** (boxes, circles, figures, faces…): each followed on the paper
//!   ([`crate::precise::lines`]); in the line drills, how steady they are and whether they
//!   meet too ([`crate::edges`]).
//! - **Light and dark**: the greys, and the edges between them ([`crate::precise::tones`]).
//! - **Blind contour**: only how steady the hand is, once there's enough drawn.
//! - **Real pictures**: against the picture's own lines, the same way ([`grade_picture`]).

use grader::{GradeOptions, Gray, ScoreCurve, Stroke, StrokePoint, Weights};

use crate::edges::{self, EdgeMetrics};
use crate::precise::{self, Rules, Shown, worth};
use crate::svg::Pt;
use crate::tell::{self, Tip};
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
/// About how long the angle drill's lines are, px.
const ANGLE_LONG: f64 = 280.0;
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
    // (the most it bends, in px; half that is about how far off it is along its length)
    let long = dist(pts[0], pts[pts.len() - 1]);
    let s_score = if long < 20.0 {
        0.0
    } else {
        worth(s * long / 2.0)
    };
    let base = LineMetrics {
        straightness: s,
        endpoint_error: None,
        angle_error: None,
        taper: None,
        score: s_score,
    };
    if let Some((a, b)) = target.taper {
        let e = endpoint_error(&pts, a, b);
        let e_score = worth(e * dist(a, b));
        let taper = taper_metrics(raw, Some(a));
        return Some(LineMetrics {
            endpoint_error: Some(e),
            taper,
            score: match taper {
                Some(t) => s_score * e_score * (0.4 + 0.6 * t.score),
                None => s_score * e_score,
            },
            ..base
        });
    }
    if let Some((a, b)) = target.segment {
        let e = endpoint_error(&pts, a, b);
        return Some(LineMetrics {
            endpoint_error: Some(e),
            score: s_score * worth(e * dist(a, b)),
            ..base
        });
    }
    if let Some(angle) = target.angle {
        let err = angle_error(stroke_angle(&pts), angle);
        return Some(LineMetrics {
            angle_error: Some(err),
            // (as far off as the line's own ends are, on average, turned that much about its
            // middle; a short one is judged as if it were as long as they're asked for)
            score: s_score * worth(err.to_radians().sin() * long.max(ANGLE_LONG) / 4.0),
            ..base
        });
    }
    Some(base)
}

/// 0 to 1 as a round's score: 1 to 10, to a tenth.
pub fn out_of_ten(v: f64) -> f64 {
    crate::js::round((1.0 + 9.0 * clamp01(v)) * 10.0) / 10.0
}

/// How a drill's lines are to be read.
pub fn rules(drill: &Drill, target: &Target) -> Rules {
    let by_eye = target.guide.is_none();
    Rules {
        by_eye,
        loose: match drill.id.as_str() {
            // (thirty seconds of movement, not a likeness; and one to push further than it is)
            "gesture-30-second" => 2.4,
            _ if drill.creative => 3.0,
            _ if by_eye => 1.15,
            _ => 1.0,
        },
        filled: drill.kind == "shapes" && drill.brush == "marker",
        slack: 0.0,
    }
}

/// Light and dark: how far out of focus it's seen (px), and how much where the shapes are
/// counts.
fn seen(drill: &Drill) -> (usize, f64) {
    match drill.id.as_str() {
        "hatching-patches" | "warm-hatching" => (13, 0.8),
        "warm-scribble-values" | "five-step-value-scale" => (9, 0.9),
        "soft-edge-blend" => (9, 0.9),
        "thumbnail-composition" | "three-value-thumbnail" => (5, 1.0),
        _ => (6, 1.0),
    }
}

/// A real picture as the answer (a photo is mostly greys), not the target's own lines.
fn is_picture(answer: &[u8]) -> bool {
    answer.iter().filter(|v| (30..225).contains(*v)).count() * 5 > answer.len()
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
    /// how far off the lines (or the shapes' edges) are on average, px on an 800 × 600 page
    pub off_px: Option<f64>,
    /// light and dark: how far off the greys are, 0 to 1 of black
    pub off_grey: Option<f64>,
    /// what to say about it, the worst first, and what went well
    pub tips: Vec<Tip>,
    pub praise: Option<String>,
    /// where it's off, in the drawing's own pixels
    pub shown: Shown,
    /// the grader's measures (None: a blank drawing)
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

/// Scores one round (how: this module's own notes).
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
        off_px: None,
        off_grey: None,
        tips: Vec::new(),
        praise: None,
        shown: Shown::default(),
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
    let (small, ideal) = (d.clone(), r.clone());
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
    let mut out = RoundResult {
        score: 1.0,
        grader_score,
        line_confidence,
        line: None,
        edges: None,
        off_px: None,
        off_grey: None,
        tips: Vec::new(),
        praise: None,
        shown: Shown::default(),
        grade: Some(g),
    };
    // (px are the page's: a bigger canvas is the same drawing)
    let page = ((gw * gh) as f64 / ANALYSIS_PIXELS).sqrt();
    let mut r = rules(drill, target);
    r.loose *= page;
    if drill.blind {
        // (one short steady line isn't a contour: about as much line as the picture has)
        let ink = |g: &[u8]| g.iter().filter(|v| **v < 232).count() as f64;
        let drawn = path_total(strokes) * k / page;
        let asked = edges::lines_of(&target.answer)
            .iter()
            .map(|l| path_length(l))
            .sum::<f64>()
            .clamp(600.0, 2000.0);
        let enough = clamp01(drawn / (0.6 * asked)).powi(2);
        // (the page painted over says nothing of the hand)
        let enough = if ink(&small) > 0.4 * small.len() as f64 {
            0.0
        } else {
            enough
        };
        let steady = line_confidence.unwrap_or(0.0);
        out.score = out_of_ten(steady * enough);
        (out.tips, out.praise) = tell::blind(steady, enough);
        return out;
    }
    if is_picture(&ideal) && drill.kind == "reference" {
        let sketch = drill.id == "gesture-30-second";
        let (w, h) = (gw as u32, gh as u32);
        if let (Ok(d), Ok(p)) = (Gray::new(w, h, small), Gray::new(w, h, ideal))
            && let Some(g) = out.grade.take()
        {
            let r = of_picture(g, &d, &p, sketch, true);
            out.score = r.grade.score as f64;
            out.off_px = r.off_px;
            (out.tips, out.praise) = (r.tips, r.praise);
            out.shown = r.shown.sized(1.0 / k);
            out.grade = Some(r.grade);
        }
        return out;
    }
    if drill.kind == "values" {
        let (focus, edges) = seen(drill);
        let focus = ((focus as f64 * page).round() as usize).max(1);
        let hatching = drill.id.contains("hatching");
        let even = |g: Vec<u8>| {
            if hatching {
                precise::even_lines(&g, gw, gh)
            } else {
                g
            }
        };
        if let Some(t) = precise::tones(
            &even(small),
            &even(ideal),
            gw,
            gh,
            focus,
            if hatching { 0.03 } else { 0.0 },
            edges,
        ) {
            out.off_px = t.off_px;
            out.off_grey = Some(t.off_grey);
            out.score = out_of_ten(t.score);
            let good = tell::praise(None, Some(&t), None, out.score);
            (out.tips, out.praise) = tell::worst(tell::tones(&t, page), good);
            out.shown = t.shown.sized(1.0 / k);
        }
        return out;
    }
    // one line with a target of its own (made with a shape or a ruler, it leaves no stroke:
    // it's looked for on the paper, below)
    let single = target.segment.is_some() || target.angle.is_some() || target.taper.is_some();
    if drill.kind == "lines"
        && single
        && let Some(l) = line_metrics(strokes, target)
    {
        out.line = Some(l);
        (out.tips, out.praise) = tell::line(&l, target.taper.is_some());
        // (only to show: its score's above)
        let mut r = r;
        r.by_eye |= target.angle.is_some();
        if let Some(l) = precise::lines(&small, &ideal, gw, gh, &r) {
            out.shown = l.shown.sized(1.0 / k);
        }
        // (two or three things that are each a little out: not each at its full price)
        out.score = out_of_ten(l.score.powf(0.85) * tidy(&small, gw, gh, strokes, k, page));
        return out;
    }
    // (the angle's box is somewhere to draw it, not where it goes)
    r.by_eye |= target.angle.is_some();
    let Some(l) = precise::lines(&small, &ideal, gw, gh, &r) else {
        return out;
    };
    out.off_px = Some(l.off_px / page);
    let mut score = l.score;
    let mut tips = tell::lines(&l, page, r.loose, r.by_eye);
    if ["lines", "boxes", "ellipses"].contains(&drill.kind.as_str()) && !single {
        // the hand, too: followed where the drawing has them
        let own: Vec<Vec<Pt>> = edges::lines_of(&target.answer)
            .iter()
            .map(|p| {
                p.iter()
                    .map(|p| {
                        l.fit.back(Pt {
                            x: p.x * k,
                            y: p.y * k,
                        })
                    })
                    .collect()
            })
            .collect();
        if let Some(mut m) = edges::measure(&small, gw, gh, &own, true) {
            let shaky = if drill.skill == "line_confidence" {
                0.45
            } else {
                0.36
            };
            // (where lines meet, one's ink is in the other's way: the last bit isn't the hand's)
            score *= 1.0 - shaky * clamp01((0.88 - m.steadiness) / 0.88);
            score *= 1.0 - 0.15 * clamp01((0.9 - m.ends) / 0.9);
            score *= 1.0 - 0.4 * clamp01((m.doubled - 0.1) / 0.8);
            m.off_px = l.off_px / page;
            m.score = score;
            tips.extend(tell::hand(&m));
            out.edges = Some(m);
        }
    }
    out.score = out_of_ten(score);
    let good = tell::praise(Some(&l), None, out.edges.as_ref(), out.score);
    (out.tips, out.praise) = tell::worst(tips, good);
    out.shown = l.shown.sized(1.0 / k);
    out
}

/// A drawing of a real picture, scored.
#[derive(Debug, Clone)]
pub struct PictureResult {
    /// the grader's measures, with this score
    pub grade: grader::Grade,
    pub off_px: Option<f64>,
    pub tips: Vec<Tip>,
    pub praise: Option<String>,
    pub shown: Shown,
}

/// Scores a drawing of a real picture (a photo, a painting), both grey and the same size, by
/// eye: by the same measure as everything else ([`precise::picture`]), with how the light
/// and dark compare for as much as it's shaded. What isn't a drawing of it at all (the
/// grader's relevance) gets next to nothing.
pub fn grade_picture(
    drawing: &Gray,
    reference: &Gray,
    opts: &GradeOptions,
) -> Result<PictureResult, grader::GradeError> {
    let g = grader::grade_with(drawing, reference, opts)?;
    let sketch = opts.mode == grader::Mode::Sketch;
    Ok(of_picture(
        g,
        drawing,
        reference,
        sketch,
        opts.relevance_gate.unwrap_or(true),
    ))
}

fn of_picture(mut g: grader::Grade, d: &Gray, p: &Gray, sketch: bool, gate: bool) -> PictureResult {
    let none = |g: grader::Grade| PictureResult {
        grade: g,
        off_px: None,
        tips: Vec::new(),
        praise: None,
        shown: Shown::default(),
    };
    if g.flags
        .iter()
        .any(|f| f == "blank" || f == "reference_blank")
    {
        return none(g);
    }
    let (w, h) = (d.width as usize, d.height as usize);
    let page = ((w * h) as f64 / ANALYSIS_PIXELS).sqrt();
    let of = grader::picture_lines(p, PICTURE_WORK);
    let r = Rules {
        by_eye: true,
        // (a photo's edges aren't drawn lines: which side of one it's drawn on is anyone's)
        loose: if sketch { 1.8 } else { 1.15 } * page,
        filled: false,
        slack: 2.5 * page,
    };
    // (painted from edge to edge, or nearly: its own edges are its lines)
    let ink = d.pixels.iter().filter(|v| **v < 232).count();
    let own = (ink * 5 > d.pixels.len() * 2).then(|| grader::picture_lines(d, PICTURE_WORK));
    let Some(l) = precise::picture(&d.pixels, w, h, &of, own.as_ref(), &r) else {
        return none(g);
    };
    let of = |name: &str| g.measurement(name).map(|v| v as f64);
    // (shaded all over: the greys are a third of it)
    let shaded = if sketch {
        0.0
    } else {
        0.35 * clamp01((of("shading").unwrap_or(0.0) - 0.35) / 0.4)
    };
    // (nobody draws every edge of a photo, nor should: that much of it is all of it)
    let like = (l.score / 0.9).min(1.0);
    let mut v = (1.0 - shaded) * like + shaded * of("tone").unwrap_or(0.0);
    // (the person's own check of the proportions)
    if let Some(k) = of("keypoints") {
        v = 0.8 * v + 0.2 * k;
    }
    let mut tips = tell::lines(&l, page, r.loose, true);
    // (halfway sure it's the picture isn't half a drawing of it)
    let relevance = of("relevance").unwrap_or(1.0).powi(3);
    if gate {
        v = relevance * v + (1.0 - relevance) * v.min(0.07);
        if relevance < 0.5 {
            tips.clear();
        }
    }
    g.score = out_of_ten(v) as f32;
    g.similarity = v as f32;
    g.passed = g.score >= 9.0;
    let good = tell::praise(Some(&l), None, None, g.score as f64)
        .filter(|_| !tips.is_empty() || relevance >= 0.5);
    let (tips, praise) = tell::worst(tips, good);
    PictureResult {
        grade: g,
        off_px: Some(l.off_px / page),
        tips,
        praise,
        shown: l.shown,
    }
}

/// A real picture's lines are looked for at about so many pixels across.
const PICTURE_WORK: u32 = 400;

/// All the visible strokes' length.
fn path_total(strokes: &[Stroke]) -> f64 {
    strokes
        .iter()
        .filter(|s| !s.eraser)
        .map(|s| path_length(&s.points.iter().map(pt_of).collect::<Vec<_>>()))
        .sum()
}

/// One line asked for: how much of the ink is it, 0.4 to 1 (searching for it with several,
/// or a page of scribbles with a good one in it, isn't one line).
fn tidy(g: &[u8], w: usize, h: usize, strokes: &[Stroke], k: f64, page: f64) -> f64 {
    let Some(main) = main_stroke(strokes) else {
        return 1.0;
    };
    let near = 14.0 * page;
    let pts: Vec<Pt> = main
        .iter()
        .map(|p| Pt {
            x: p.x as f64 * k,
            y: p.y as f64 * k,
        })
        .collect();
    let cells = |p: Pt| ((p.x / near).floor() as i64, (p.y / near).floor() as i64);
    let mut on = std::collections::HashSet::new();
    for s in pts.windows(2) {
        let n = (dist(s[0], s[1]) / 4.0).ceil().max(1.0) as usize;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let (x, y) = cells(Pt {
                x: s[0].x + (s[1].x - s[0].x) * t,
                y: s[0].y + (s[1].y - s[0].y) * t,
            });
            for v in y - 1..=y + 1 {
                for u in x - 1..=x + 1 {
                    on.insert((u, v));
                }
            }
        }
    }
    let (mut all, mut mine) = (0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            if g[y * w + x] < 232 {
                all += 1.0;
                if on.contains(&cells(Pt {
                    x: x as f64,
                    y: y as f64,
                })) {
                    mine += 1.0;
                }
            }
        }
    }
    // (and the same line gone over again and again)
    let again = path_total(strokes) * k / path_length(&pts).max(1.0);
    let own = from_tolerance(1.0 - mine / f64::max(all, 1.0), 0.05, 0.7);
    (0.3 + 0.7 * own) * (0.6 + 0.4 * from_tolerance(again, 1.6, 4.0))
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
    }

    #[test]
    fn grey_reads_as_the_website_reads_it() {
        assert_eq!(
            to_gray(&[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0]),
            vec![255, 0, 255]
        );
    }
}
