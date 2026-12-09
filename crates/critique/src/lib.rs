//! **Check my drawing** without a reference (S15-T01): maths checks on an original drawing,
//! each a plain rule with a tip, as the website's feedback is (ADR-0002). No model is
//! involved here: the optional AI critique is the app's own, and separate (ADR-0016).
//!
//! The checks:
//!
//! - **Tangents:** two lines that touch or nearly touch without crossing or joining (they
//!   flatten depth and pull the eye).
//! - **Wobbly lines:** strokes that shake about their own smooth path.
//! - **Feathered lines:** many short, overlapping strokes where one confident line would do.
//! - **Values:** the squint test, on a blurred greyscale: too many mid-greys and too little
//!   spread between light and dark.
//! - **The eye pulled to the edge:** the strongest contrast sits at the picture's border.
//! - **Perspective:** long straight lines that head for none of the vanishing points.
//! - **Colours outside the gamut mask** in use.
//!
//! Each finding has where it is (marks, as fractions of the picture), how bad it is (0–1,
//! for ranking), a title and a tip with the real numbers. Praise comes for what's done well.
//! Everything works on a picture shrunk to [`SIDE`] at most, so a 4K drawing checks in well
//! under the two seconds the issue asks.

/// The longest side the picture is checked at.
pub const SIDE: u32 = 1024;

/// A stroke as the checks see it: its points (x, y, pressure; document pixels) and its
/// width on the canvas (px).
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub pts: Vec<(f32, f32, f32)>,
    pub width: f32,
}

/// What a check is given.
#[derive(Clone, Default)]
pub struct Input {
    /// the document's size (strokes and vanishing points are in its pixels)
    pub doc_w: f32,
    pub doc_h: f32,
    /// the picture as it shows (straight RGBA8, on white where see-through), any size: it's
    /// shrunk to [`SIDE`]
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub strokes: Vec<Stroke>,
    /// the perspective guide's vanishing points (document pixels), if one is set up
    pub vanishing: Vec<(f32, f32)>,
    /// the gamut mask in use: whether a hue (0–360) and saturation (0–1) are inside it
    pub gamut: Option<std::sync::Arc<dyn Fn(f32, f32) -> bool + Send + Sync>>,
    /// checks switched off, by id
    pub off: Vec<String>,
}

/// A place a finding points at: a circle, as fractions of the picture (x, y; r of its
/// longer side).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

/// One thing to fix.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// the check's id (`tangents`, `wobble`, `feathering`, `values`, `edge`, `perspective`,
    /// `gamut`)
    pub check: &'static str,
    /// how much it matters, 0–1 (the list is ranked by it)
    pub weight: f32,
    pub title: String,
    pub tip: String,
    pub marks: Vec<Mark>,
}

/// What a check found: fixes, most important first, and praise.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub fixes: Vec<Finding>,
    pub praise: Vec<String>,
    /// how long it took (ms)
    pub ms: f64,
}

/// Every check, its id and name (for switching them off).
pub const CHECKS: [(&str, &str); 7] = [
    ("tangents", "Tangents"),
    ("wobble", "Wobbly lines"),
    ("feathering", "Feathered lines"),
    ("values", "Values (squint test)"),
    ("edge", "Eye pulled to the edge"),
    ("perspective", "Perspective"),
    ("gamut", "Colours outside the gamut mask"),
];

/// Runs every check that's on.
pub fn check(input: &Input) -> Report {
    let t = std::time::Instant::now();
    let on = |id: &str| !input.off.iter().any(|o| o == id);
    let mut r = Report::default();
    let pic = Picture::of(input);
    if on("tangents") {
        tangents(input, &mut r);
    }
    if on("wobble") {
        wobble(input, &mut r);
    }
    if on("feathering") {
        feathering(input, &mut r);
    }
    if let Some(p) = &pic {
        if on("values") {
            values(p, &mut r);
        }
        if on("edge") {
            edge(p, &mut r);
        }
        if on("gamut")
            && let Some(g) = &input.gamut
        {
            gamut(p, g.as_ref(), &mut r);
        }
    }
    if on("perspective") {
        perspective(input, &mut r);
    }
    r.fixes.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    r.ms = t.elapsed().as_secs_f64() * 1e3;
    r
}

// ---- the picture ----

/// The picture shrunk, as luminance (0–1) and colour.
struct Picture {
    w: usize,
    h: usize,
    lum: Vec<f32>,
    rgb: Vec<[f32; 3]>,
    /// how much ink is on it: the share of pixels not near white
    inked: f32,
}

impl Picture {
    fn of(input: &Input) -> Option<Picture> {
        let (w, h) = (input.w as usize, input.h as usize);
        if w == 0 || h == 0 || input.rgba.len() < w * h * 4 {
            return None;
        }
        let k = (w.max(h)).div_ceil(SIDE as usize).max(1);
        let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
        let mut lum = vec![0.0; sw * sh];
        let mut rgb = vec![[0.0; 3]; sw * sh];
        let mut inked = 0usize;
        for sy in 0..sh {
            for sx in 0..sw {
                let mut acc = [0.0f32; 3];
                let mut n = 0.0f32;
                for y in sy * k..((sy + 1) * k).min(h) {
                    for x in sx * k..((sx + 1) * k).min(w) {
                        let i = (y * w + x) * 4;
                        let a = input.rgba[i + 3] as f32 / 255.0;
                        for c in 0..3 {
                            // (on white paper)
                            acc[c] += (input.rgba[i + c] as f32 / 255.0) * a + (1.0 - a);
                        }
                        n += 1.0;
                    }
                }
                let c = acc.map(|v| v / n.max(1.0));
                let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                lum[sy * sw + sx] = l;
                rgb[sy * sw + sx] = c;
                if l < 0.92 {
                    inked += 1;
                }
            }
        }
        Some(Picture {
            w: sw,
            h: sh,
            lum,
            rgb,
            inked: inked as f32 / (sw * sh) as f32,
        })
    }

    /// Luminance blurred by a box of radius `r` (twice: close to a Gaussian), the squint.
    fn blurred(&self, r: usize) -> Vec<f32> {
        let mut a = self.lum.clone();
        for _ in 0..2 {
            a = box_blur(&a, self.w, self.h, r);
        }
        a
    }
}

fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0.0; w * h];
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc: f32 = row.iter().take((r + 1).min(w)).sum();
        for x in 0..w {
            let lo = x.saturating_sub(r);
            let hi = (x + r).min(w - 1);
            tmp[y * w + x] = acc / (hi - lo + 1) as f32;
            if x + r + 1 < w {
                acc += row[x + r + 1];
            }
            if x >= r {
                acc -= row[x - r];
            }
        }
    }
    let mut out = vec![0.0; w * h];
    for x in 0..w {
        let mut acc = 0.0;
        for y in 0..(r + 1).min(h) {
            acc += tmp[y * w + x];
        }
        for y in 0..h {
            let lo = y.saturating_sub(r);
            let hi = (y + r).min(h - 1);
            out[y * w + x] = acc / (hi - lo + 1) as f32;
            if y + r + 1 < h {
                acc += tmp[(y + r + 1) * w + x];
            }
            if y >= r {
                acc -= tmp[(y - r) * w + x];
            }
        }
    }
    out
}

fn percentile(v: &[f32], p: f32) -> f32 {
    let mut s: Vec<f32> = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if s.is_empty() {
        return 0.0;
    }
    s[((s.len() - 1) as f32 * p).round() as usize]
}

// ---- values: the squint test ----

fn values(p: &Picture, r: &mut Report) {
    // (a sketch on white paper has no values to judge)
    if p.inked < 0.25 {
        return;
    }
    let b = p.blurred((p.w.max(p.h) / 80).max(2));
    let lo = percentile(&b, 0.05);
    let hi = percentile(&b, 0.95);
    let spread = hi - lo;
    let mid = b.iter().filter(|v| (0.3..=0.7).contains(*v)).count() as f32 / b.len() as f32;
    if spread < 0.45 || mid > 0.7 {
        let weight = ((0.45 - spread).max(0.0) * 1.6 + (mid - 0.7).max(0.0) * 2.0).clamp(0.3, 1.0);
        r.fixes.push(Finding {
            check: "values",
            weight,
            title: "The values are too close together".into(),
            tip: format!(
                "Squinted, your lights and darks span only {:.0} % of the range and {:.0} % of \
                 the picture is mid-grey. Pick three groups (light, mid, dark), give the subject \
                 the strongest contrast, and push the rest towards one group.",
                spread * 100.0,
                mid * 100.0
            ),
            marks: Vec::new(),
        });
    } else {
        r.praise.push(format!(
            "Clear values: squinted, your lights and darks span {:.0} % of the range.",
            spread * 100.0
        ));
    }
}

// ---- the eye pulled to the edge ----

fn edge(p: &Picture, r: &mut Report) {
    if p.inked < 0.05 {
        return;
    }
    // local contrast in a grid of cells: the spread of luminance in each
    let n = 16usize;
    let (cw, ch) = (p.w.div_ceil(n), p.h.div_ceil(n));
    let mut best = (0.0f32, 0usize, 0usize);
    let mut inner_best = 0.0f32;
    for gy in 0..n {
        for gx in 0..n {
            let mut v = Vec::new();
            for y in gy * ch..((gy + 1) * ch).min(p.h) {
                for x in gx * cw..((gx + 1) * cw).min(p.w) {
                    v.push(p.lum[y * p.w + x]);
                }
            }
            if v.is_empty() {
                continue;
            }
            let c = percentile(&v, 0.95) - percentile(&v, 0.05);
            let border = gx == 0 || gy == 0 || gx == n - 1 || gy == n - 1;
            if c > best.0 {
                best = (c, gx, gy);
            }
            if !border {
                inner_best = inner_best.max(c);
            }
        }
    }
    let (c, gx, gy) = best;
    let border = gx == 0 || gy == 0 || gx == n - 1 || gy == n - 1;
    if border && c > 0.5 && c > inner_best * 1.35 {
        r.fixes.push(Finding {
            check: "edge",
            weight: 0.45,
            title: "The strongest contrast is at the edge".into(),
            tip: format!(
                "The sharpest light-against-dark in the picture is at its border ({:.0} % \
                 against {:.0} % inside), so the eye slides off the page. Soften it, or move \
                 your strongest contrast to the subject.",
                c * 100.0,
                inner_best * 100.0
            ),
            marks: vec![Mark {
                x: (gx as f32 + 0.5) / n as f32,
                y: (gy as f32 + 0.5) / n as f32,
                r: 0.6 / n as f32,
            }],
        });
    }
}

// ---- colours outside the gamut mask ----

fn hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if max == c[0] {
        60.0 * (((c[1] - c[2]) / d).rem_euclid(6.0))
    } else if max == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

fn gamut(p: &Picture, inside: &(dyn Fn(f32, f32) -> bool + Send + Sync), r: &mut Report) {
    let mut out = 0usize;
    let mut coloured = 0usize;
    let mut sum = (0.0f32, 0.0f32);
    for (i, c) in p.rgb.iter().enumerate() {
        let (h, s, v) = hsv(*c);
        // (greys and near-white paper aren't colours to judge)
        if s < 0.15 || v < 0.08 {
            continue;
        }
        coloured += 1;
        if !inside(h, s) {
            out += 1;
            sum.0 += (i % p.w) as f32;
            sum.1 += (i / p.w) as f32;
        }
    }
    if coloured == 0 {
        return;
    }
    let share = out as f32 / coloured as f32;
    if share > 0.03 {
        r.fixes.push(Finding {
            check: "gamut",
            weight: (share * 2.0).clamp(0.3, 0.9),
            title: "Colours outside your gamut mask".into(),
            tip: format!(
                "{:.0} % of the coloured paint is outside the gamut mask you set. Bring those \
                 colours into the mask (or widen it) so the palette holds together.",
                share * 100.0
            ),
            marks: vec![Mark {
                x: sum.0 / out as f32 / p.w as f32,
                y: sum.1 / out as f32 / p.h as f32,
                r: 0.08,
            }],
        });
    } else {
        r.praise
            .push("Your colours stay inside the gamut mask.".into());
    }
}

// ---- strokes ----

type P = (f32, f32);

fn len(s: &Stroke) -> f32 {
    s.pts
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

/// The stroke's points every `step` px along it.
fn resample(s: &Stroke, step: f32) -> Vec<P> {
    let mut out = Vec::new();
    let Some(first) = s.pts.first() else {
        return out;
    };
    out.push((first.0, first.1));
    let mut left = step;
    for w in s.pts.windows(2) {
        let (a, b) = ((w[0].0, w[0].1), (w[1].0, w[1].1));
        let mut d = (b.0 - a.0).hypot(b.1 - a.1);
        let mut at = a;
        while d >= left && d > 0.0 {
            let k = left / d;
            at = (at.0 + (b.0 - at.0) * k, at.1 + (b.1 - at.1) * k);
            out.push(at);
            d -= left;
            left = step;
        }
        left -= d;
    }
    out
}

fn seg_dist(p: P, a: P, b: P) -> (f32, P) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-9 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    };
    let q = (a.0 + dx * t, a.1 + dy * t);
    ((p.0 - q.0).hypot(p.1 - q.1), q)
}

fn cross(a: P, b: P, c: P, d: P) -> bool {
    let o = |p: P, q: P, r: P| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

fn mark(input: &Input, p: P, r_px: f32) -> Mark {
    let side = input.doc_w.max(input.doc_h).max(1.0);
    Mark {
        x: p.0 / input.doc_w.max(1.0),
        y: p.1 / input.doc_h.max(1.0),
        r: (r_px / side).max(0.012),
    }
}

/// The most strokes the pairwise checks look at (the longest ones), so a drawing of many
/// thousands of strokes still checks in moments.
pub const PAIR_STROKES: usize = 1200;

/// The strokes long enough to judge, resampled every 2 px (with their widths); the
/// longest [`PAIR_STROKES`] when there are more.
fn paths(input: &Input, min_len: f32) -> Vec<(Vec<P>, f32)> {
    let mut v: Vec<(f32, &Stroke)> = input
        .strokes
        .iter()
        .filter(|s| s.pts.len() >= 2)
        .map(|s| (len(s), s))
        .filter(|(l, _)| *l >= min_len)
        .collect();
    if v.len() > PAIR_STROKES {
        v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(PAIR_STROKES);
    }
    v.into_iter()
        .map(|(_, s)| (resample(s, 2.0), s.width.max(1.0)))
        .collect()
}

type Box4 = (f32, f32, f32, f32);

fn bbox(v: &[P]) -> Box4 {
    v.iter()
        .fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |m, p| {
            (m.0.min(p.0), m.1.min(p.1), m.2.max(p.0), m.3.max(p.1))
        })
}

fn tangents(input: &Input, r: &mut Report) {
    let ps = paths(input, 24.0);
    let boxes: Vec<Box4> = ps.iter().map(|p| bbox(&p.0)).collect();
    // (swept left to right by their boxes: only strokes whose boxes meet are compared)
    let mut order: Vec<usize> = (0..ps.len()).collect();
    order.sort_by(|a, b| {
        boxes[*a]
            .0
            .partial_cmp(&boxes[*b].0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let max_w = ps.iter().map(|p| p.1).fold(1.0, f32::max);
    let mut found: Vec<P> = Vec::new();
    for (oi, &i) in order.iter().enumerate() {
        for &j in &order[oi + 1..] {
            if boxes[j].0 > boxes[i].2 + max_w + 4.0 {
                break;
            }
            let (a, wa) = (&ps[i].0, ps[i].1);
            let (b, wb) = (&ps[j].0, ps[j].1);
            let (ba, bbx) = (boxes[i], boxes[j]);
            let tol = (wa + wb) / 2.0 + 4.0;
            if ba.0 > bbx.2 + tol || bbx.0 > ba.2 + tol || ba.1 > bbx.3 + tol || bbx.1 > ba.3 + tol
            {
                continue;
            }
            // crossing or joining at an end is fine: that's a clear overlap or a corner
            let crosses = a
                .windows(2)
                .any(|s| b.windows(2).any(|t| cross(s[0], s[1], t[0], t[1])));
            if crosses {
                continue;
            }
            // the closest place, away from both strokes' ends
            let end_gap = 8.0 + wa.max(wb);
            let away = |v: &[P], k: usize| {
                let p = v[k];
                let e0 = v[0];
                let e1 = v[v.len() - 1];
                (p.0 - e0.0).hypot(p.1 - e0.1) > end_gap && (p.0 - e1.0).hypot(p.1 - e1.1) > end_gap
            };
            let mut best = (f32::MAX, (0.0, 0.0), (0.0, 0.0));
            for (k, p) in a.iter().enumerate() {
                if !away(a, k) {
                    continue;
                }
                for (m, s) in b.windows(2).enumerate() {
                    if !away(b, m) && !away(b, m + 1) {
                        continue;
                    }
                    let (d, q) = seg_dist(*p, s[0], s[1]);
                    if d < best.0 {
                        best = (d, *p, q);
                    }
                }
            }
            // (lines running alongside each other for a while are a double line or
            // hatching, not two shapes kissing at a point)
            let near_run = {
                let mut run = 0usize;
                let mut longest = 0usize;
                for p in a.iter() {
                    let close = b.windows(2).any(|s| seg_dist(*p, s[0], s[1]).0 <= tol);
                    run = if close { run + 1 } else { 0 };
                    longest = longest.max(run);
                }
                longest as f32 * 2.0
            };
            if best.0 <= tol && near_run <= 3.0 * wa.max(wb) + 10.0 {
                let at = ((best.1.0 + best.2.0) / 2.0, (best.1.1 + best.2.1) / 2.0);
                if !found.iter().any(|f| (f.0 - at.0).hypot(f.1 - at.1) < 20.0) {
                    found.push(at);
                }
            }
        }
    }
    if found.is_empty() {
        return;
    }
    let n = found.len();
    r.fixes.push(Finding {
        check: "tangents",
        weight: (0.45 + 0.08 * n as f32).min(0.9),
        title: if n == 1 {
            "A tangent: two lines just touch".into()
        } else {
            format!("{n} tangents: lines that just touch")
        },
        tip: "Where two lines only kiss, the shapes flatten and the eye snags there. Overlap \
              them clearly (one in front of the other) or leave a clear gap."
            .into(),
        marks: found
            .iter()
            .take(12)
            .map(|p| mark(input, *p, 18.0))
            .collect(),
    });
}

/// How far a path strays from itself smoothed (px, the mean), and where most.
fn jitter(v: &[P]) -> (f32, P) {
    let k = 6;
    if v.len() < 2 * k + 3 {
        return (0.0, (0.0, 0.0));
    }
    let mut sum = 0.0f32;
    let mut n = 0.0f32;
    let mut worst = (0.0f32, v[0]);
    for i in k..v.len() - k {
        let (mut sx, mut sy) = (0.0, 0.0);
        for p in &v[i - k..=i + k] {
            sx += p.0;
            sy += p.1;
        }
        let m = (2 * k + 1) as f32;
        let d = (v[i].0 - sx / m).hypot(v[i].1 - sy / m);
        sum += d;
        n += 1.0;
        if d > worst.0 {
            worst = (d, v[i]);
        }
    }
    (sum / n.max(1.0), worst.1)
}

/// How much a path turns back and forth: sign changes of its turning, per 100 px.
fn wiggles(v: &[P]) -> f32 {
    let step = 3;
    let mut last = 0.0f32;
    let mut flips = 0;
    let mut i = step;
    while i + step < v.len() {
        let a = (v[i].0 - v[i - step].0, v[i].1 - v[i - step].1);
        let b = (v[i + step].0 - v[i].0, v[i + step].1 - v[i].1);
        let c = a.0 * b.1 - a.1 * b.0;
        let m = a.0.hypot(a.1) * b.0.hypot(b.1);
        let turn = if m > 1e-6 { c / m } else { 0.0 };
        if turn.abs() > 0.08 {
            if last != 0.0 && turn.signum() != last.signum() {
                flips += 1;
            }
            last = turn;
        }
        i += step;
    }
    flips as f32 / (v.len() as f32 * 2.0 / 100.0).max(0.1)
}

fn wobble(input: &Input, r: &mut Report) {
    let ps = paths(input, 60.0);
    if ps.is_empty() {
        return;
    }
    let mut shaky = Vec::new();
    for (v, w) in &ps {
        let (j, at) = jitter(v);
        let wig = wiggles(v);
        // (a deliberate wave turns slowly; a shaky hand flips often, by a little)
        if j > 0.35 + w * 0.03 && wig > 6.0 {
            shaky.push((j, at));
        }
    }
    let share = shaky.len() as f32 / ps.len() as f32;
    if !shaky.is_empty() && share >= 0.2 {
        shaky.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        r.fixes.push(Finding {
            check: "wobble",
            weight: (0.4 + share * 0.5).min(0.85),
            title: "Wobbly lines".into(),
            tip: format!(
                "{} of your {} longer strokes shake about their own path. Draw from the elbow \
                 or shoulder, faster and in one go; turn on Steady lines (Settings › Pen) if \
                 you like a little help.",
                shaky.len(),
                ps.len()
            ),
            marks: shaky
                .iter()
                .take(8)
                .map(|s| mark(input, s.1, 24.0))
                .collect(),
        });
    } else if ps.len() >= 5 && shaky.is_empty() {
        r.praise
            .push("Confident lines: your long strokes are smooth.".into());
    }
}

fn feathering(input: &Input, r: &mut Report) {
    // short strokes and their middles and directions
    let shorts: Vec<(P, P, f32)> = input
        .strokes
        .iter()
        .filter(|s| s.pts.len() >= 2)
        .filter_map(|s| {
            let l = len(s);
            if !(4.0..45.0).contains(&l) {
                return None;
            }
            let a = s.pts[0];
            let b = s.pts[s.pts.len() - 1];
            let d = ((b.0 - a.0) / l.max(1e-3), (b.1 - a.1) / l.max(1e-3));
            Some((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), d, l))
        })
        .collect();
    let total = input.strokes.iter().filter(|s| s.pts.len() >= 2).count();
    if shorts.len() < 12 || total == 0 {
        return;
    }
    // short strokes lying along each other, close together: one line drawn as many
    let mut clumps: Vec<P> = Vec::new();
    let mut in_clumps = 0;
    // (in a grid of 48 px cells: each short stroke is only compared with its neighbours')
    let cell = 48.0f32;
    let key = |p: P| ((p.0 / cell).floor() as i32, (p.1 / cell).floor() as i32);
    let mut grid: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
    for (i, a) in shorts.iter().enumerate() {
        grid.entry(key(a.0)).or_default().push(i);
    }
    for (i, a) in shorts.iter().enumerate() {
        let (kx, ky) = key(a.0);
        let near = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (kx + dx, ky + dy)))
            .filter_map(|k| grid.get(&k))
            .flatten()
            .map(|&j| (j, &shorts[j]))
            .filter(|(j, b)| {
                // (along each other: close along the line, hardly apart across it; hatching
                // lies side by side instead)
                let d = (b.0.0 - a.0.0, b.0.1 - a.0.1);
                let along = (d.0 * a.1.0 + d.1 * a.1.1).abs();
                let across = (d.0 * a.1.1 - d.1 * a.1.0).abs();
                *j != i
                    && along < a.2.max(b.2) * 0.9
                    && across < 4.0
                    && (a.1.0 * b.1.0 + a.1.1 * b.1.1).abs() > 0.8
            })
            .count();
        if near >= 2 {
            in_clumps += 1;
            if !clumps
                .iter()
                .any(|c| (c.0 - a.0.0).hypot(c.1 - a.0.1) < 40.0)
            {
                clumps.push(a.0);
            }
        }
    }
    let share = in_clumps as f32 / total as f32;
    if in_clumps >= 10 && share > 0.3 {
        r.fixes.push(Finding {
            check: "feathering",
            weight: (0.35 + share * 0.5).min(0.8),
            title: "Feathered lines".into(),
            tip: format!(
                "{in_clumps} short strokes overlap along each other where one line would do \
                 ({:.0} % of your strokes). Find the line in a few light passes, then draw it \
                 once, from end to end.",
                share * 100.0
            ),
            marks: clumps
                .iter()
                .take(10)
                .map(|c| mark(input, *c, 26.0))
                .collect(),
        });
    }
}

fn perspective(input: &Input, r: &mut Report) {
    if input.vanishing.is_empty() {
        return;
    }
    let mut lines = 0;
    let mut off: Vec<(f32, P)> = Vec::new();
    for s in &input.strokes {
        if s.pts.len() < 2 {
            continue;
        }
        let l = len(s);
        let a = (s.pts[0].0, s.pts[0].1);
        let b = (s.pts[s.pts.len() - 1].0, s.pts[s.pts.len() - 1].1);
        let chord = (b.0 - a.0).hypot(b.1 - a.1);
        // straight and long enough to be a line in perspective
        if chord < 80.0 || chord < l * 0.97 {
            continue;
        }
        let dir = ((b.0 - a.0) / chord, (b.1 - a.1) / chord);
        // (level and upright lines are left alone: they're often meant to be)
        let ang = dir.1.atan2(dir.0).to_degrees().rem_euclid(180.0);
        if ang.min(180.0 - ang) < 4.0 || (ang - 90.0).abs() < 4.0 {
            continue;
        }
        lines += 1;
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let best = input
            .vanishing
            .iter()
            .map(|v| {
                let to = (v.0 - mid.0, v.1 - mid.1);
                let d = to.0.hypot(to.1).max(1e-3);
                let cos = ((to.0 * dir.0 + to.1 * dir.1) / d).abs().min(1.0);
                cos.acos().to_degrees()
            })
            .fold(f32::MAX, f32::min);
        if best > 6.0 {
            off.push((best, mid));
        }
    }
    if lines == 0 {
        return;
    }
    if !off.is_empty() {
        off.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        r.fixes.push(Finding {
            check: "perspective",
            weight: (0.4 + off.len() as f32 / lines as f32 * 0.5).min(0.9),
            title: "Lines that miss the vanishing points".into(),
            tip: format!(
                "{} of {lines} straight lines head for none of your vanishing points (the worst \
                 by {:.0}°). Lay a ruler from the vanishing point, or snap to the perspective \
                 guide while you draw them.",
                off.len(),
                off[0].0
            ),
            marks: off.iter().take(8).map(|o| mark(input, o.1, 28.0)).collect(),
        });
    } else if lines >= 3 {
        r.praise.push(format!(
            "Solid perspective: all {lines} straight lines head for a vanishing point."
        ));
    }
}

pub mod motion;
pub mod proportions;

#[cfg(test)]
mod tests;
