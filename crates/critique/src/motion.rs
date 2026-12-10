//! The animation coach (S15-T02): checks on an animation you drew, as a mentor's notes.
//!
//! A part of the drawing is followed from drawing to drawing ([`shapes`] finds the shapes
//! in a drawing, [`follow`] picks the same one in each next drawing), and its path, its
//! spacing, its size and its timing are read off ([`coach`]):
//!
//! - **Arcs (the path of action):** the path is split where it turns sharply (a bounce, a
//!   change of direction) and a smooth curve is fitted to each part. A drawing well off its
//!   curve breaks the arc.
//! - **Spacing:** how far the part moves each frame. Each part of the path speeds up, slows
//!   down or keeps even (ease out of a pose, ease into one, or linear), and a step that
//!   breaks that trend is uneven.
//! - **Volume:** the shape's area (holes filled). One that grows or shrinks against the
//!   drawings either side of it changes volume by accident (squash and stretch keep it).
//! - **Jitter:** a part meant to stay put that shifts a pixel or two between drawings,
//!   unless every drawing does (a boil, on purpose).
//! - **Timing:** drawings a second, ones, twos or threes, and a long hold in the middle of
//!   a move.
//!
//! Everything is in canvas pixels and frames; thresholds scale with the part's size.

/// A shape in a drawing: its ink and everything it encloses.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// the centre of its filled area
    pub x: f32,
    pub y: f32,
    /// its filled area, in pixels
    pub area: f32,
    /// its box: x0, y0, x1, y1 (inclusive)
    pub bbox: (u32, u32, u32, u32),
}

/// The shapes in a drawing (`alpha`: one byte a pixel, `w` × `h`), biggest first. A shape
/// is a connected run of ink (alpha over a quarter); what it encloses counts as its area,
/// so an outlined ball weighs as much as a filled one, and shapes inside it (a face's
/// eyes) are part of it, not shapes of their own. Specks are left out.
pub fn shapes(alpha: &[u8], w: usize, h: usize) -> Vec<Shape> {
    let ink = |i: usize| alpha[i] >= 64;
    let mut label = vec![0u32; w * h];
    let mut next = 0u32;
    let mut found: Vec<(u32, (usize, usize, usize, usize))> = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !ink(start) || label[start] != 0 {
            continue;
        }
        next += 1;
        label[start] = next;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if ink(j) && label[j] == 0 {
                        label[j] = next;
                        stack.push(j);
                    }
                }
            }
        }
        found.push((next, (x0, y0, x1, y1)));
    }
    let min_area = ((w * h) as f32 * 0.0002).max(6.0);
    let mut out: Vec<(Shape, Vec<bool>)> = Vec::new();
    for (id, (x0, y0, x1, y1)) in found {
        // the box with a pixel's margin; what's outside the shape is reached from its edge
        let bx0 = x0.saturating_sub(1);
        let by0 = y0.saturating_sub(1);
        let bx1 = (x1 + 1).min(w - 1);
        let by1 = (y1 + 1).min(h - 1);
        let (bw, bh) = (bx1 - bx0 + 1, by1 - by0 + 1);
        let mut outside = vec![false; bw * bh];
        let is_shape = |lx: usize, ly: usize| label[(by0 + ly) * w + bx0 + lx] == id;
        let mut st = Vec::new();
        for lx in 0..bw {
            for ly in [0, bh - 1] {
                if !is_shape(lx, ly) && !outside[ly * bw + lx] {
                    outside[ly * bw + lx] = true;
                    st.push((lx, ly));
                }
            }
        }
        for ly in 0..bh {
            for lx in [0, bw - 1] {
                if !is_shape(lx, ly) && !outside[ly * bw + lx] {
                    outside[ly * bw + lx] = true;
                    st.push((lx, ly));
                }
            }
        }
        while let Some((lx, ly)) = st.pop() {
            let n = [
                (lx.wrapping_sub(1), ly),
                (lx + 1, ly),
                (lx, ly.wrapping_sub(1)),
                (lx, ly + 1),
            ];
            for (nx, ny) in n {
                if nx < bw && ny < bh && !outside[ny * bw + nx] && !is_shape(nx, ny) {
                    outside[ny * bw + nx] = true;
                    st.push((nx, ny));
                }
            }
        }
        let (mut a, mut sx, mut sy) = (0f64, 0f64, 0f64);
        for ly in 0..bh {
            for lx in 0..bw {
                if !outside[ly * bw + lx] {
                    a += 1.0;
                    sx += (bx0 + lx) as f64 + 0.5;
                    sy += (by0 + ly) as f64 + 0.5;
                }
            }
        }
        if (a as f32) < min_area {
            continue;
        }
        // the filled area, over the whole drawing (to drop shapes inside it)
        let mut filled = vec![false; w * h];
        for ly in 0..bh {
            for lx in 0..bw {
                if !outside[ly * bw + lx] {
                    filled[(by0 + ly) * w + bx0 + lx] = true;
                }
            }
        }
        out.push((
            Shape {
                x: (sx / a) as f32,
                y: (sy / a) as f32,
                area: a as f32,
                bbox: (x0 as u32, y0 as u32, x1 as u32, y1 as u32),
            },
            filled,
        ));
    }
    out.sort_by(|a, b| b.0.area.total_cmp(&a.0.area));
    // a shape inside a bigger one is part of it
    let mut keep: Vec<(Shape, Vec<bool>)> = Vec::new();
    for (s, filled) in out {
        let (cx, cy) = (s.x as usize, s.y as usize);
        let inside = keep.iter().any(|(_, f)| {
            let (x0, y0, x1, y1) = s.bbox;
            f[cy.min(h - 1) * w + cx.min(w - 1)]
                && f[y0 as usize * w + x0 as usize]
                && f[y1 as usize * w + x1 as usize]
        });
        if !inside {
            keep.push((s, filled));
        }
    }
    keep.into_iter().map(|(s, _)| s).collect()
}

/// The same shape followed through the drawings: `first` in the first drawing, then in
/// each next one the shape nearest where it was heading, of a like size (none: lost, too
/// far from anything like it).
pub fn follow(drawings: &[Vec<Shape>], first: usize) -> Vec<Option<Shape>> {
    let mut out: Vec<Option<Shape>> = Vec::with_capacity(drawings.len());
    let Some(start) = drawings.first().and_then(|d| d.get(first)) else {
        return vec![None; drawings.len()];
    };
    out.push(Some(start.clone()));
    for d in &drawings[1..] {
        let seen: Vec<&Shape> = out.iter().flatten().collect();
        let Some(last) = seen.last() else {
            out.push(None);
            continue;
        };
        // where it was heading (its last step again)
        let (px, py) = match seen.len() {
            n if n >= 2 => (
                last.x + (last.x - seen[n - 2].x),
                last.y + (last.y - seen[n - 2].y),
            ),
            _ => (last.x, last.y),
        };
        let size = last.area.sqrt().max(1.0);
        let pick = d
            .iter()
            .map(|s| {
                let dist = ((s.x - px).powi(2) + (s.y - py).powi(2)).sqrt() / size;
                let ratio = (s.area / last.area.max(1.0)).ln().abs();
                (s, dist + 1.5 * ratio)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        out.push(match pick {
            Some((s, cost)) if cost < 4.0 => Some(s.clone()),
            _ => None,
        });
    }
    out
}

/// A drawing of the part being followed: where it is and how big, on which frame and for
/// how long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// its first frame (in the cut) and how many frames it holds
    pub frame: u32,
    pub hold: u32,
    pub x: f32,
    pub y: f32,
    pub area: f32,
}

/// What a note is about (the principle it's from).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Arc,
    Spacing,
    Volume,
    Jitter,
    Timing,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Arc => "Arcs",
            Kind::Spacing => "Spacing",
            Kind::Volume => "Volume",
            Kind::Jitter => "Jitter",
            Kind::Timing => "Timing",
        }
    }
}

/// A note on the animation: what, why, which frame, where on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub kind: Kind,
    pub title: String,
    pub tip: String,
    /// the frame (in the cut) it's about
    pub frame: u32,
    /// where (canvas pixels)
    pub at: (f32, f32),
}

/// What the coach found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub poses: Vec<Pose>,
    /// the smooth curve fitted to each part of the path (canvas pixels), to draw
    pub arcs: Vec<Vec<(f32, f32)>>,
    /// each part of the path: its first and last pose, and how it moves (ease)
    pub parts: Vec<(usize, usize, String)>,
    /// each step's spacing: pixels a frame from one pose to the next
    pub speeds: Vec<f32>,
    pub notes: Vec<Note>,
    pub praise: Vec<String>,
    /// drawings a second, ones or twos, the longest hold
    pub timing: String,
}

/// The coach's notes on `poses` (in order, one a drawing), at `fps`.
pub fn coach(poses: &[Pose], fps: u32) -> Report {
    let mut r = Report {
        poses: poses.to_vec(),
        ..Report::default()
    };
    if poses.len() < 3 {
        r.timing = "Draw at least three drawings to check the motion.".into();
        return r;
    }
    let areas: Vec<f32> = poses.iter().map(|p| p.area).collect();
    let size = (median(&areas) / std::f32::consts::PI).sqrt().max(2.0);
    let dist = |a: &Pose, b: &Pose| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
    // a step this small is the part held still (a few pixels of a big shape)
    let still = (size * 0.08).max(1.0);
    let steps: Vec<f32> = poses.windows(2).map(|w| dist(&w[0], &w[1])).collect();
    r.speeds = poses
        .windows(2)
        .map(|w| dist(&w[0], &w[1]) / w[1].frame.saturating_sub(w[0].frame).max(1) as f32)
        .collect();

    // ---- jitter: still parts that shift a little ----
    let tiny: Vec<bool> = steps.iter().map(|d| *d > 0.6 && *d <= still).collect();
    let tiny_n = tiny.iter().filter(|t| **t).count();
    let boil = tiny_n * 10 >= steps.len() * 8;
    if boil {
        r.praise
            .push("Every drawing shifts a little: a boil, kept steady.".into());
    } else {
        for (i, t) in tiny.iter().enumerate() {
            // between still steps (or the ends): a part meant to stay put
            let before = i == 0 || steps[i - 1] <= still;
            let after = i + 1 >= steps.len() || steps[i + 1] <= still;
            if *t && before && after {
                let p = &poses[i + 1];
                r.notes.push(Note {
                    kind: Kind::Jitter,
                    title: format!(
                        "Frame {}: it jumps {:.0} px while it should stay still",
                        p.frame + 1,
                        steps[i]
                    ),
                    tip: "Trace the held part from the drawing before (the light table, or copy it), so it doesn't wobble.".into(),
                    frame: p.frame,
                    at: (p.x, p.y),
                });
            }
        }
    }

    // ---- the path: parts split at turns and stops ----
    let moving: Vec<usize> = (0..poses.len())
        .filter(|&i| {
            let s_in = if i > 0 { steps[i - 1] } else { 0.0 };
            let s_out = steps.get(i).copied().unwrap_or(0.0);
            s_in > still || s_out > still
        })
        .collect();
    let mut parts: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    for &i in &moving {
        if let Some(&last) = cur.last()
            && (i != last + 1 || steps[last] <= still)
        {
            parts.push(std::mem::take(&mut cur));
        }
        cur.push(i);
        let n = cur.len();
        if n >= 3 {
            let (a, b, c) = (&poses[cur[n - 3]], &poses[cur[n - 2]], &poses[cur[n - 1]]);
            let (ux, uy) = (b.x - a.x, b.y - a.y);
            let (vx, vy) = (c.x - b.x, c.y - b.y);
            let cos = (ux * vx + uy * vy) / ((ux.hypot(uy) * vx.hypot(vy)).max(1e-6));
            // a sharp turn (a bounce, a change of direction): a new part from the turn
            if cos < 0.26 {
                let turn = cur[n - 2];
                cur.pop();
                parts.push(std::mem::take(&mut cur));
                cur = vec![turn, i];
            }
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts.retain(|p| p.len() >= 3);

    let arc_tol = (size * 0.25).max(4.0);
    let mut arcs_ok = 0;
    let mut spacing_ok = 0;
    for part in &parts {
        let pts: Vec<(f32, f32)> = part.iter().map(|&i| (poses[i].x, poses[i].y)).collect();
        // (curves are fitted against time: a thrown ball's path is a curve in time)
        let ts: Vec<f32> = part.iter().map(|&i| poses[i].frame as f32).collect();
        // each inner drawing against the curve through its neighbours (two each side), the
        // worst first; one off the arc is left out of the others' curves
        let mut broke = false;
        let mut off_arc: Vec<usize> = Vec::new();
        loop {
            let mut worst: Option<(usize, f32)> = None;
            for k in 1..pts.len().saturating_sub(1) {
                if off_arc.contains(&k) {
                    continue;
                }
                let near: Vec<usize> = (k.saturating_sub(2)..=(k + 2).min(pts.len() - 1))
                    .filter(|j| *j != k && !off_arc.contains(j))
                    .collect();
                if near.len() < 3 || !near.iter().any(|j| *j < k) || !near.iter().any(|j| *j > k) {
                    continue;
                }
                let local: Vec<(f32, f32)> = near.iter().map(|j| pts[*j]).collect();
                let lt: Vec<f32> = near.iter().map(|j| ts[*j]).collect();
                let Some(c) = fit(&local, &lt) else {
                    continue;
                };
                let off = distance_to(&sample(&c, &local), pts[k]);
                if worst.is_none_or(|w| off > w.1) {
                    worst = Some((k, off));
                }
            }
            match worst {
                Some((k, off)) if off > arc_tol => {
                    off_arc.push(k);
                    broke = true;
                    let p = &poses[part[k]];
                    r.notes.push(Note {
                        kind: Kind::Arc,
                        title: format!("Frame {}: {:.0} px off the arc", p.frame + 1, off),
                        tip: "Things move on smooth arcs. Draw the path first, then put this drawing on it.".into(),
                        frame: p.frame,
                        at: (p.x, p.y),
                    });
                }
                _ => break,
            }
        }
        // a long move dead straight across (not a fall or a rise): a straight in-between
        // (S23-T06)
        if !broke && pts.len() >= 4 {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let travel = dx.hypot(dy);
            let dev = pts
                .iter()
                .map(|p| ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / travel.max(1e-6))
                .fold(0.0f32, f32::max);
            if travel >= (size * 2.0).max(40.0)
                && dx.abs() > dy.abs() * 0.5
                && dev < (travel * 0.02).max(1.5)
            {
                broke = true;
                let p = &poses[part[part.len() / 2]];
                r.notes.push(Note {
                    kind: Kind::Arc,
                    title: format!(
                        "Frames {}–{}: a dead straight line",
                        poses[part[0]].frame + 1,
                        poses[part[part.len() - 1]].frame + 1
                    ),
                    tip: "Living things rarely move in a perfectly straight line. Give the middle drawing (the breakdown) a dip or a rise: with bones, Pose › Breakdown.".into(),
                    frame: p.frame,
                    at: (p.x, p.y),
                });
            }
        }
        if !broke {
            arcs_ok += 1;
        }
        // the arc to draw: a smooth curve through the drawings on it
        let on: Vec<(f32, f32)> = (0..pts.len())
            .filter(|k| !off_arc.contains(k))
            .map(|k| pts[k])
            .collect();
        r.arcs.push(spline(&on));
        // spacing along this part: pixels a frame, step by step
        let sp: Vec<f32> = part.windows(2).map(|w| r.speeds[w[0]]).collect();
        let ease = ease_of(&sp);
        r.parts
            .push((part[0], *part.last().unwrap_or(&part[0]), ease));
        let mut uneven = false;
        if sp.len() >= 4 {
            for k in 0..sp.len() {
                // the trend from the others: a line through the steps either side
                let others: Vec<(f32, f32)> = (0..sp.len())
                    .filter(|&j| j != k && (j as i32 - k as i32).abs() <= 2)
                    .map(|j| (j as f32, sp[j]))
                    .collect();
                if others.len() < 2 {
                    continue;
                }
                let want = line_at(&others, k as f32);
                let miss = (sp[k] - want).abs();
                if miss > (want.abs() * 0.4).max(size * 0.12).max(2.0) {
                    uneven = true;
                    let p = &poses[part[k + 1]];
                    let what = if sp[k] > want {
                        "jumps ahead"
                    } else {
                        "lags behind"
                    };
                    r.notes.push(Note {
                        kind: Kind::Spacing,
                        title: format!(
                            "Frame {}: the spacing {what} ({:.0} px a frame, the others say about {:.0})",
                            p.frame + 1,
                            sp[k],
                            want.max(0.0)
                        ),
                        tip: "Keep the gaps growing or shrinking evenly: draw a spacing chart and put each drawing on its tick.".into(),
                        frame: p.frame,
                        at: (p.x, p.y),
                    });
                    break;
                }
            }
        }
        if !uneven {
            spacing_ok += 1;
        }
    }
    // (one note a frame: an uneven step is often off the arc too)
    let mut seen = std::collections::HashSet::new();
    r.notes.retain(|n| seen.insert((n.frame, n.kind as u8)));

    // ---- volume: a drawing bigger or smaller than its neighbours ----
    let mut vol_ok = true;
    for i in 0..poses.len() {
        let want = match (
            i.checked_sub(1).map(|j| poses[j].area),
            poses.get(i + 1).map(|p| p.area),
        ) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (Some(a), None) | (None, Some(a)) => a,
            _ => continue,
        };
        let change = poses[i].area / want.max(1.0) - 1.0;
        if change.abs() > 0.15 {
            // (an end drawing that differs: its neighbour may be the odd one, said once)
            let p = &poses[i];
            vol_ok = false;
            r.notes.push(Note {
                kind: Kind::Volume,
                title: format!(
                    "Frame {}: it {} by {:.0}%",
                    p.frame + 1,
                    if change > 0.0 { "grows" } else { "shrinks" },
                    change.abs() * 100.0
                ),
                tip: "Keep the volume: when it squashes, let it widen as much as it flattens."
                    .into(),
                frame: p.frame,
                at: (p.x, p.y),
            });
        }
    }
    // an odd drawing makes its neighbours look odd too: only the worst of a run
    let mut vols: Vec<Note> = r
        .notes
        .iter()
        .filter(|n| n.kind == Kind::Volume)
        .cloned()
        .collect();
    if vols.len() > 1 {
        let worst = |n: &Note| -> f32 {
            let i = poses.iter().position(|p| p.frame == n.frame).unwrap_or(0);
            let (a, b) = (
                i.checked_sub(1).map(|j| poses[j].area),
                poses.get(i + 1).map(|p| p.area),
            );
            let want = match (a, b) {
                (Some(a), Some(b)) => (a + b) / 2.0,
                (Some(a), None) | (None, Some(a)) => a,
                _ => poses[i].area,
            };
            (poses[i].area / want.max(1.0) - 1.0).abs()
        };
        let mut keep: Vec<Note> = Vec::new();
        for n in vols.drain(..) {
            match keep.last_mut() {
                Some(k)
                    if poses.iter().position(|p| p.frame == n.frame).unwrap_or(0)
                        == poses.iter().position(|p| p.frame == k.frame).unwrap_or(0) + 1 =>
                {
                    if worst(&n) > worst(k) {
                        *k = n;
                    }
                }
                _ => keep.push(n),
            }
        }
        r.notes.retain(|n| n.kind != Kind::Volume);
        r.notes.extend(keep);
    }

    // ---- timing ----
    let first = poses[0].frame;
    let last = poses[poses.len() - 1].frame + poses[poses.len() - 1].hold;
    let secs = (last - first).max(1) as f32 / fps.max(1) as f32;
    let holds: Vec<u32> = poses.iter().map(|p| p.hold).collect();
    let mut count = [0usize; 4];
    for h in &holds {
        if (1..=3).contains(h) {
            count[*h as usize] += 1;
        }
    }
    let mode = (1..=3).max_by_key(|h| count[*h]).unwrap_or(2);
    let on = ["", "ones", "twos", "threes"][mode];
    let longest = poses
        .iter()
        .max_by_key(|p| p.hold)
        .copied()
        .unwrap_or(poses[0]);
    r.timing = format!(
        "{} drawings over {:.1} s: {:.0} a second, mostly on {on}; the longest hold is {} frames (frame {}).",
        poses.len(),
        secs,
        poses.len() as f32 / secs,
        longest.hold,
        longest.frame + 1
    );
    for (i, p) in poses.iter().enumerate().take(poses.len() - 1).skip(1) {
        let moving_around = steps[i - 1] > still && steps[i] > still;
        if moving_around && p.hold >= (mode as u32 * 3).max(6) {
            r.notes.push(Note {
                kind: Kind::Timing,
                title: format!(
                    "Frame {}: held {} frames in the middle of a move",
                    p.frame + 1,
                    p.hold
                ),
                tip: "A long hold mid-move looks like a stop. Shorten it, or add a moving hold (a small drift) if the pause is meant.".into(),
                frame: p.frame,
                at: (p.x, p.y),
            });
        }
    }

    if !parts.is_empty() && arcs_ok == parts.len() {
        r.praise.push("The path follows smooth arcs.".into());
    }
    if !parts.is_empty() && spacing_ok == parts.len() {
        r.praise.push("The spacing is even.".into());
    }
    if vol_ok {
        r.praise.push("The volume stays the same.".into());
    }
    r.notes.sort_by_key(|n| n.frame);
    r
}

/// How a part of the path moves, from its spacing: speeds up, slows down, both, or even.
fn ease_of(sp: &[f32]) -> String {
    if sp.len() < 3 {
        return "too few drawings to read the spacing".into();
    }
    let third = (sp.len() / 3).max(1);
    let avg = |s: &[f32]| s.iter().sum::<f32>() / s.len().max(1) as f32;
    let a = avg(&sp[..third]);
    let b = avg(&sp[sp.len() - third..]);
    let mid = avg(&sp[third..sp.len() - third]
        .iter()
        .copied()
        .chain([a.max(b)])
        .collect::<Vec<_>>());
    let slow_start = a < mid * 0.75;
    let slow_end = b < mid * 0.75;
    match (slow_start, slow_end) {
        (true, true) => "eases out of the first pose and into the last (slow in and out)".into(),
        (true, false) => "eases out of the first pose (speeds up)".into(),
        (false, true) => "eases into the last pose (slows down)".into(),
        (false, false) => "keeps even spacing (linear)".into(),
    }
}

/// A smooth curve through points: x and y each a quadratic in time (`ts`, the points'
/// frames), over the points' time span.
struct Curve {
    x: [f32; 3],
    y: [f32; 3],
    t0: f32,
    t1: f32,
}

fn fit(pts: &[(f32, f32)], ts: &[f32]) -> Option<Curve> {
    if pts.len() < 3 || ts.len() != pts.len() {
        return None;
    }
    let t0 = ts.iter().copied().fold(f32::MAX, f32::min);
    let t1 = ts.iter().copied().fold(f32::MIN, f32::max);
    let span = (t1 - t0).max(1e-3);
    let solve = |v: &dyn Fn(usize) -> f32| -> Option<[f32; 3]> {
        // least squares for a + b u + c u², u = (t − t0) / span
        let mut m = [[0f64; 3]; 3];
        let mut r = [0f64; 3];
        for (i, t) in ts.iter().enumerate() {
            let u = ((t - t0) / span) as f64;
            let row = [1.0, u, u * u];
            for a in 0..3 {
                for b in 0..3 {
                    m[a][b] += row[a] * row[b];
                }
                r[a] += row[a] * v(i) as f64;
            }
        }
        solve3(m, r).map(|s| [s[0] as f32, s[1] as f32, s[2] as f32])
    };
    let x = solve(&|i| pts[i].0)?;
    let y = solve(&|i| pts[i].1)?;
    Some(Curve {
        x,
        y,
        t0: 0.0,
        t1: 1.0,
    })
}

/// The curve as a polyline (a little past each end of `pts`).
fn sample(c: &Curve, _pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let n = 48;
    (0..=n)
        .map(|k| {
            let u = c.t0 - 0.05 + (c.t1 - c.t0 + 0.1) * k as f32 / n as f32;
            (
                c.x[0] + c.x[1] * u + c.x[2] * u * u,
                c.y[0] + c.y[1] * u + c.y[2] * u * u,
            )
        })
        .collect()
}

/// A smooth curve through points (Catmull–Rom), as a polyline.
fn spline(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let (p0, p1, p2, p3) = (
            at(i as isize - 1),
            at(i as isize),
            at(i as isize + 1),
            at(i as isize + 2),
        );
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push((f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    out.push(p[p.len() - 1]);
    out
}

/// The distance from `p` to a polyline.
fn distance_to(line: &[(f32, f32)], p: (f32, f32)) -> f32 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = (dx * dx + dy * dy).max(1e-9);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
            (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
        })
        .fold(f32::MAX, f32::min)
}

/// The least-squares line through `pts`, at `x`.
fn line_at(pts: &[(f32, f32)], x: f32) -> f32 {
    let n = pts.len() as f32;
    let mx = pts.iter().map(|p| p.0).sum::<f32>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f32>() / n;
    let sxx: f32 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let b = if sxx > 1e-9 { sxy / sxx } else { 0.0 };
    my + b * (x - mx)
}

fn solve3(mut m: [[f64; 3]; 3], mut r: [f64; 3]) -> Option<[f64; 3]> {
    for c in 0..3 {
        let p = (c..3).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))?;
        if m[p][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, p);
        r.swap(c, p);
        for row in 0..3 {
            if row != c {
                let f = m[row][c] / m[c][c];
                for k in 0..3 {
                    m[row][k] -= f * m[c][k];
                }
                r[row] -= f * r[c];
            }
        }
    }
    Some([r[0] / m[0][0], r[1] / m[1][1], r[2] / m[2][2]])
}

fn median(v: &[f32]) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s.get(s.len() / 2).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(frame: u32, hold: u32, x: f32, y: f32, area: f32) -> Pose {
        Pose {
            frame,
            hold,
            x,
            y,
            area,
        }
    }

    /// A ball (radius 20) bouncing across: three hops, the spacing slowing at the top of
    /// each hop and fast at the floor, on twos.
    fn bouncing() -> Vec<Pose> {
        let mut out = Vec::new();
        let area = std::f32::consts::PI * 400.0;
        let mut f = 0;
        for hop in 0..3 {
            for k in 0..=8 {
                if hop > 0 && k == 0 {
                    continue;
                }
                let u = k as f32 / 8.0;
                let x = 60.0 + (hop as f32 + u) * 240.0;
                // a parabola: floor at 500, top at 500 - 220
                let y = 500.0 - 220.0 * 4.0 * u * (1.0 - u);
                out.push(pose(f, 2, x, y, area));
                f += 2;
            }
        }
        out
    }

    /// A pendulum: a ball on a circle (pivot at 400, 100; length 300) swinging from −40° to
    /// 40°, easing out of and into each end.
    fn pendulum() -> Vec<Pose> {
        let area = std::f32::consts::PI * 400.0;
        (0..=12)
            .map(|k| {
                let s = (1.0 - (std::f32::consts::PI * k as f32 / 12.0).cos()) / 2.0;
                let a = (-40.0 + 80.0 * s).to_radians();
                pose(
                    k * 2,
                    2,
                    400.0 + 300.0 * a.sin(),
                    100.0 + 300.0 * a.cos(),
                    area,
                )
            })
            .collect()
    }

    /// A head turning: a shape drifting right and back a little while its outline
    /// narrows, with the same area throughout.
    fn head_turn() -> Vec<Pose> {
        let area = 12_000.0;
        (0..10)
            .map(|k| {
                pose(
                    k * 2,
                    2,
                    500.0 + 6.0 * k as f32,
                    300.0,
                    area * (1.0 + 0.004 * k as f32),
                )
            })
            .collect()
    }

    fn kinds(r: &Report) -> Vec<Kind> {
        r.notes.iter().map(|n| n.kind).collect()
    }

    #[test]
    fn clean_tests_have_no_notes() {
        for (name, p) in [
            ("ball", bouncing()),
            ("pendulum", pendulum()),
            ("head", head_turn()),
        ] {
            let r = coach(&p, 24);
            assert!(r.notes.is_empty(), "{name}: {:#?}", r.notes);
            assert!(!r.timing.is_empty());
        }
    }

    #[test]
    fn a_long_straight_move_is_found_but_an_arc_or_a_fall_is_not() {
        let area = std::f32::consts::PI * 400.0;
        // a head sliding 160 px across, dead level
        let flat: Vec<Pose> = (0..9)
            .map(|k| pose(k * 2, 2, 100.0 + 20.0 * k as f32, 300.0, area))
            .collect();
        let r = coach(&flat, 24);
        let straight: Vec<&Note> = r
            .notes
            .iter()
            .filter(|n| n.title.contains("straight"))
            .collect();
        assert_eq!(straight.len(), 1, "{:#?}", r.notes);
        assert_eq!(straight[0].frame, 8);
        assert!(!r.praise.iter().any(|p| p.contains("arcs")));
        // the same with a dip in the middle: an arc
        let dip: Vec<Pose> = (0..9)
            .map(|k| {
                let u = k as f32 / 8.0;
                pose(
                    k * 2,
                    2,
                    100.0 + 20.0 * k as f32,
                    300.0 + 40.0 * 4.0 * u * (1.0 - u),
                    area,
                )
            })
            .collect();
        assert!(
            !coach(&dip, 24).notes.iter().any(|n| n.kind == Kind::Arc),
            "{:#?}",
            coach(&dip, 24).notes
        );
        // a fall straight down is left alone
        let fall: Vec<Pose> = (0..9)
            .map(|k| pose(k * 2, 2, 300.0, 100.0 + 25.0 * k as f32, area))
            .collect();
        assert!(
            !coach(&fall, 24)
                .notes
                .iter()
                .any(|n| n.title.contains("straight"))
        );
    }

    #[test]
    fn a_broken_arc_is_found() {
        let mut p = pendulum();
        // one drawing pushed off the swing's circle
        p[6].y -= 30.0;
        let r = coach(&p, 24);
        let arcs: Vec<&Note> = r.notes.iter().filter(|n| n.kind == Kind::Arc).collect();
        assert_eq!(arcs.len(), 1, "{:#?}", r.notes);
        assert_eq!(arcs[0].frame, 12);
        // and in a bouncing ball's hop
        let mut b = bouncing();
        b[11].y += 40.0;
        let r = coach(&b, 24);
        assert!(
            r.notes
                .iter()
                .any(|n| n.kind == Kind::Arc && n.frame == b[11].frame),
            "{:#?}",
            r.notes
        );
    }

    #[test]
    fn an_uneven_ease_is_found() {
        let mut p = pendulum();
        // a drawing slid along the circle: too far on, then too little after it
        let a = (-40.0f32 + 80.0 * 0.45).to_radians();
        p[5].x = 400.0 + 300.0 * a.sin();
        p[5].y = 100.0 + 300.0 * a.cos();
        let r = coach(&p, 24);
        assert!(kinds(&r).contains(&Kind::Spacing), "{:#?}", r.notes);
        assert!(
            !kinds(&r).contains(&Kind::Arc),
            "it stays on the arc: {:#?}",
            r.notes
        );
        // the ease is read off
        assert!(
            r.parts.iter().any(|p| p.2.contains("slow in and out")),
            "{:?}",
            r.parts
        );
    }

    #[test]
    fn a_volume_change_is_found() {
        let mut h = head_turn();
        h[4].area *= 0.7;
        let r = coach(&h, 24);
        let v: Vec<&Note> = r.notes.iter().filter(|n| n.kind == Kind::Volume).collect();
        assert_eq!(v.len(), 1, "{:#?}", r.notes);
        assert_eq!(v[0].frame, 8);
        assert!(v[0].title.contains("shrinks"));
    }

    #[test]
    fn jitter_is_found_but_a_boil_is_left_alone() {
        // still, but one drawing shifts by 2 px
        let mut p: Vec<Pose> = (0..8)
            .map(|k| pose(k * 2, 2, 300.0, 300.0, 5000.0))
            .collect();
        p[4].x += 2.0;
        p[5].x += 2.0;
        let r = coach(&p, 24);
        assert!(kinds(&r).contains(&Kind::Jitter), "{:#?}", r.notes);
        // every drawing a little off: a boil
        let b: Vec<Pose> = (0..8)
            .map(|k| {
                pose(
                    k * 2,
                    2,
                    300.0 + [0.0, 1.5, -1.0, 1.0][k as usize % 4],
                    300.0,
                    5000.0,
                )
            })
            .collect();
        let r = coach(&b, 24);
        assert!(!kinds(&r).contains(&Kind::Jitter), "{:#?}", r.notes);
        assert!(r.praise.iter().any(|p| p.contains("boil")));
    }

    #[test]
    fn a_hold_in_the_middle_of_a_move_is_timed() {
        let mut p = bouncing();
        p[3].hold = 10;
        let r = coach(&p, 24);
        assert!(
            r.notes
                .iter()
                .any(|n| n.kind == Kind::Timing && n.frame == p[3].frame),
            "{:#?}",
            r.notes
        );
        assert!(r.timing.contains("mostly on twos"), "{}", r.timing);
    }

    fn disc(w: usize, h: usize, cx: f32, cy: f32, r: f32, ring: bool) -> Vec<u8> {
        let mut a = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                if d <= r && (!ring || d >= r - 3.0) {
                    a[y * w + x] = 255;
                }
            }
        }
        a
    }

    #[test]
    fn an_outlined_ball_weighs_as_much_as_a_filled_one_and_eyes_are_part_of_the_face() {
        let (w, h) = (200, 160);
        let filled = shapes(&disc(w, h, 60.0, 70.0, 30.0, false), w, h);
        let ring = shapes(&disc(w, h, 60.0, 70.0, 30.0, true), w, h);
        assert_eq!(filled.len(), 1);
        assert_eq!(ring.len(), 1);
        assert!((filled[0].area - ring[0].area).abs() / filled[0].area < 0.03);
        assert!((ring[0].x - 60.0).abs() < 0.5 && (ring[0].y - 70.0).abs() < 0.5);
        // a face: a ring with two eyes inside, and a ball beside it
        let mut face = disc(w, h, 60.0, 70.0, 30.0, true);
        for (a, b) in face.iter_mut().zip(disc(w, h, 50.0, 62.0, 4.0, false)) {
            *a = (*a).max(b);
        }
        for (a, b) in face.iter_mut().zip(disc(w, h, 70.0, 62.0, 4.0, false)) {
            *a = (*a).max(b);
        }
        for (a, b) in face.iter_mut().zip(disc(w, h, 160.0, 120.0, 12.0, false)) {
            *a = (*a).max(b);
        }
        let s = shapes(&face, w, h);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(s[0].area > s[1].area);
    }

    #[test]
    fn following_keeps_to_the_same_shape() {
        let (w, h) = (300, 200);
        // a big ball moving right, a small one moving left, crossing near each other
        let frames: Vec<Vec<Shape>> = (0..6)
            .map(|k| {
                let mut a = disc(w, h, 40.0 + 40.0 * k as f32, 80.0, 20.0, false);
                for (x, y) in
                    a.iter_mut()
                        .zip(disc(w, h, 260.0 - 40.0 * k as f32, 130.0, 8.0, false))
                {
                    *x = (*x).max(y);
                }
                shapes(&a, w, h)
            })
            .collect();
        let small = frames[0].iter().position(|s| s.area < 500.0).unwrap();
        let path = follow(&frames, small);
        for (k, s) in path.iter().enumerate() {
            let s = s.as_ref().expect("found");
            assert!(
                (s.x - (260.0 - 40.0 * k as f32)).abs() < 1.0,
                "frame {k}: {s:?}"
            );
        }
    }
}
