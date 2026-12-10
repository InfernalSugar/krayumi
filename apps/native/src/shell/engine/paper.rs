//! Paper animation (S23-T11's neighbour, S23-T12 #811): a folder of scans or phone photos
//! of drawings on pegged paper made frames that play without wobble, on a clean background.
//!
//! - **Pegs**: each picture's peg holes (or any round or slotted marks) are found in its top
//!   or bottom margin: dark, compact blobs not touching the picture's edge, two or more in a
//!   row. The first picture's pegs are where every other one's are moved to: a turn, a size
//!   and a shift (the outer two pegs decide them), so crooked scans and photos line up.
//! - **Clean-up**: the paper's own colour (the picture's brightest common tone) goes, and
//!   what's darker than it becomes ink, its strength how much darker; ink fainter than the
//!   threshold (smudges, the paper's grain, lines seen through) goes, and so do specks
//!   smaller than the dirt size. Blue or red pencil (construction lines) can be dropped.
//!
//! All plain functions on pixels: the import (`import::import_paper`) runs them on its own
//! thread, a picture at a time.

use std::path::Path;

/// "Paper: …" actions; the window.
pub const OPEN: &str = "Import paper animation…";
pub const PREFIX: &str = "Paper: ";
pub const CLOSE: &str = "Paper close";

/// Coloured pencil dropped out.
pub const DROPS: [&str; 4] = ["None", "Blue pencil", "Red pencil", "Blue and red"];

/// The clean-up's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperOpts {
    /// line the pictures up by their pegs
    pub pegs: bool,
    /// 0–1: ink fainter than this (of the way from paper to the darkest ink) goes
    pub threshold: f32,
    /// specks smaller than this (canvas px) go
    pub dirt: u32,
    /// an index into [`DROPS`]
    pub drop: usize,
    /// frames each drawing holds (1: on ones, 2: on twos)
    pub hold: u32,
}

impl Default for PaperOpts {
    fn default() -> Self {
        PaperOpts {
            pegs: true,
            threshold: 0.22,
            dirt: 6,
            drop: 0,
            hold: 2,
        }
    }
}

/// The window ([`crate::state::State::paper`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaperUi {
    pub open: bool,
    /// the folder and its pictures (in name order)
    pub folder: Option<std::path::PathBuf>,
    pub files: Vec<std::path::PathBuf>,
    pub opts: PaperOpts,
    /// the first two pictures cleaned and lined up (straight RGBA8, `PREVIEW` big), and the
    /// settings they're of
    pub preview: Option<(Pixels, Pixels)>,
    pub preview_of: Option<PaperOpts>,
    pub note: String,
}

/// Straight RGBA8, shared.
pub type Pixels = std::sync::Arc<Vec<u8>>;
/// The reference picture: its size and pegs (if found).
type Reference = ((u32, u32), Option<Vec<(f32, f32)>>);

/// The preview's size.
pub const PREVIEW: (u32, u32) = (320, 240);

/// A picture read: RGB8, its size.
pub struct Pic {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}

pub fn read(path: &Path) -> Result<Pic, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rgb = img.to_rgb8();
    Ok(Pic {
        w: rgb.width(),
        h: rgb.height(),
        rgb: rgb.into_raw(),
    })
}

fn luma(p: &[u8]) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

/// The paper's tone and the darkest ink's (luma 0–255), and the ink's colour: the 85th and
/// 2nd percentiles of the picture's brightness.
pub fn levels(p: &Pic) -> (f32, f32, [u8; 3]) {
    let mut hist = [0u32; 256];
    let step = ((p.w * p.h) as usize / 200_000).max(1);
    let mut n = 0u32;
    for px in p.rgb.chunks(3).step_by(step) {
        hist[luma(px).round().clamp(0.0, 255.0) as usize] += 1;
        n += 1;
    }
    let at = |q: f32| {
        let want = (n as f32 * q) as u32;
        let mut c = 0;
        for (i, k) in hist.iter().enumerate() {
            c += k;
            if c >= want {
                return i as f32;
            }
        }
        255.0
    };
    let (paper, dark) = (at(0.85), at(0.02));
    // the ink's colour: the average of the darkest pixels
    let mut sum = [0f32; 3];
    let mut k = 0f32;
    for px in p.rgb.chunks(3).step_by(step) {
        if luma(px) <= dark + 8.0 {
            for c in 0..3 {
                sum[c] += px[c] as f32;
            }
            k += 1.0;
        }
    }
    let ink = if k > 0.0 {
        sum.map(|v| (v / k).round() as u8)
    } else {
        [22, 22, 26]
    };
    (paper, dark.min(paper - 40.0).max(0.0), ink)
}

/// A blob's centre, size and box.
#[derive(Debug, Clone, Copy)]
struct Blob {
    x: f32,
    y: f32,
    area: u32,
    /// half its box's diagonal
    reach: f32,
}

/// The peg holes' centres (picture px), left to right: the row of two or more dark, compact
/// blobs in the top or bottom margin that best looks like pegs. None: none found.
pub fn find_pegs(p: &Pic) -> Option<Vec<(f32, f32)>> {
    find_pegs_sized(p).map(|v| v.into_iter().map(|(x, y, _)| (x, y)).collect())
}

/// As [`find_pegs`], each with the radius (picture px) of a circle round the whole hole.
pub fn find_pegs_sized(p: &Pic) -> Option<Vec<(f32, f32, f32)>> {
    // (looked for on a copy at most 900 px across)
    let k = (p.w.max(p.h) as f32 / 900.0).max(1.0);
    let (w, h) = (((p.w as f32) / k) as usize, ((p.h as f32) / k) as usize);
    if w < 20 || h < 20 {
        return None;
    }
    let (paper, dark, _) = levels(p);
    let cut = dark + (paper - dark) * 0.45;
    let mut on = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let sx = ((x as f32 + 0.5) * k) as u32;
            let sy = ((y as f32 + 0.5) * k) as u32;
            let i = ((sy.min(p.h - 1) * p.w + sx.min(p.w - 1)) * 3) as usize;
            on[y * w + x] = luma(&p.rgb[i..i + 3]) < cut;
        }
    }
    // the paper's own box (the light part of the picture: a photo can show the table round
    // it), and its top and bottom quarters, where pegs are
    let light = paper - (paper - dark) * 0.3;
    let mut rows = vec![0u32; h];
    for (y, row) in rows.iter_mut().enumerate() {
        for x in 0..w {
            let sx = ((x as f32 + 0.5) * k) as u32;
            let sy = ((y as f32 + 0.5) * k) as u32;
            let i = ((sy.min(p.h - 1) * p.w + sx.min(p.w - 1)) * 3) as usize;
            if luma(&p.rgb[i..i + 3]) >= light {
                *row += 1;
            }
        }
    }
    let span_of = |v: &[u32], across: usize| {
        let on: Vec<usize> = (0..v.len())
            .filter(|&i| v[i] as f32 > across as f32 * 0.25)
            .collect();
        (
            *on.first().unwrap_or(&0),
            *on.last().unwrap_or(&(v.len() - 1)),
        )
    };
    let (py0, py1) = span_of(&rows, w);
    let ph = (py1 - py0).max(1);
    let band = (ph as f32 * 0.27) as usize;
    let mut best: Option<(f32, Vec<Blob>)> = None;
    for (y0, y1) in [
        (py0, (py0 + band).min(h)),
        (py1.saturating_sub(band), (py1 + 1).min(h)),
    ] {
        let blobs = blobs_in(&on, w, h, y0, y1);
        // pegs: compact (filling their box), not lines, not too small or big
        let area_lo = (w * h) as f32 * 0.00008;
        let area_hi = (w * h) as f32 * 0.01;
        let good: Vec<Blob> = blobs
            .into_iter()
            .filter(|(b, bw, bh, edge)| {
                let fill = b.area as f32 / (*bw * *bh) as f32;
                let aspect = (*bw).max(*bh) as f32 / (*bw).min(*bh).max(1) as f32;
                !edge
                    && (b.area as f32) >= area_lo
                    && (b.area as f32) <= area_hi
                    && fill > 0.45
                    && aspect <= 4.5
            })
            .map(|(b, ..)| b)
            .collect();
        // the most on one line (tilted up to 20°): each pair's line, and the blobs near it
        let near = w.max(h) as f32 * 0.02;
        for (i, a) in good.iter().enumerate() {
            for c in good.iter().skip(i + 1) {
                let (dx, dy) = (c.x - a.x, c.y - a.y);
                let len = (dx * dx + dy * dy).sqrt();
                if len < 1.0 || dy.abs() > dx.abs() * 0.364 {
                    continue;
                }
                let row: Vec<Blob> = good
                    .iter()
                    .copied()
                    .filter(|b| ((b.x - a.x) * dy - (b.y - a.y) * dx).abs() / len <= near)
                    .collect();
                let xs = row.iter().map(|b| b.x);
                let span = xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min);
                // more pegs, and wider apart, is likelier
                let score = row.len() as f32 * 1000.0 + span;
                if best.as_ref().is_none_or(|(s, _)| score > *s) {
                    best = Some((score, row));
                }
            }
        }
    }
    let (_, mut row) = best?;
    row.sort_by(|a, b| a.x.total_cmp(&b.x));
    Some(
        row.iter()
            .map(|b| ((b.x + 0.5) * k, (b.y + 0.5) * k, (b.reach + 1.5) * k))
            .collect(),
    )
}

/// The connected dark blobs with a pixel in rows `y0..y1`: each with its box size and
/// whether it touches the picture's edge.
fn blobs_in(
    on: &[bool],
    w: usize,
    h: usize,
    y0: usize,
    y1: usize,
) -> Vec<(Blob, usize, usize, bool)> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for y in y0..y1 {
        for x in 0..w {
            let i = y * w + x;
            if !on[i] || seen[i] {
                continue;
            }
            seen[i] = true;
            stack.push(i);
            let (mut n, mut sx, mut sy) = (0u32, 0f64, 0f64);
            let (mut x0, mut x1, mut ya, mut yb) = (x, x, y, y);
            let mut edge = false;
            while let Some(j) = stack.pop() {
                let (px, py) = (j % w, j / w);
                n += 1;
                sx += px as f64;
                sy += py as f64;
                x0 = x0.min(px);
                x1 = x1.max(px);
                ya = ya.min(py);
                yb = yb.max(py);
                if px == 0 || py == 0 || px == w - 1 || py == h - 1 {
                    edge = true;
                }
                // (a blob bigger than any peg: given up on, marked as an edge)
                if n > (w * h / 50) as u32 {
                    edge = true;
                }
                for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (px as i64 + dx, py as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if on[q] && !seen[q] {
                        seen[q] = true;
                        stack.push(q);
                    }
                }
            }
            out.push((
                Blob {
                    x: (sx / n as f64) as f32,
                    y: (sy / n as f64) as f32,
                    area: n,
                    reach: (((x1 - x0 + 1).pow(2) + (yb - ya + 1).pow(2)) as f32).sqrt() / 2.0,
                },
                x1 - x0 + 1,
                yb - ya + 1,
                edge,
            ));
        }
    }
    out
}

/// The turn, size and shift taking `from`'s outer pegs onto `to`'s: (a, b, tx, ty) with
/// x' = a x − b y + tx, y' = b x + a y + ty.
pub fn similarity(from: &[(f32, f32)], to: &[(f32, f32)]) -> Option<[f32; 4]> {
    let (p1, p2) = (*from.first()?, *from.last()?);
    let (q1, q2) = (*to.first()?, *to.last()?);
    let (dx, dy) = (p2.0 - p1.0, p2.1 - p1.1);
    let (ex, ey) = (q2.0 - q1.0, q2.1 - q1.1);
    let d2 = dx * dx + dy * dy;
    if d2 < 1.0 {
        return None;
    }
    // the complex ratio (ex + i ey) / (dx + i dy)
    let a = (ex * dx + ey * dy) / d2;
    let b = (ey * dx - ex * dy) / d2;
    let tx = q1.0 - (a * p1.0 - b * p1.1);
    let ty = q1.1 - (b * p1.0 + a * p1.1);
    Some([a, b, tx, ty])
}

/// Whether a pixel is blue or red pencil (as `drop` asks).
fn dropped(px: &[f32; 3], drop: usize) -> bool {
    let (r, g, b) = (px[0], px[1], px[2]);
    let blue = b - r.max(g) > 22.0;
    let red = r - g.max(b) > 30.0;
    match drop {
        1 => blue,
        2 => red,
        3 => blue || red,
        _ => false,
    }
}

fn sample(p: &Pic, x: f32, y: f32) -> Option<[f32; 3]> {
    if x < 0.0 || y < 0.0 || x > (p.w - 1) as f32 || y > (p.h - 1) as f32 {
        return None;
    }
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(p.w - 1), (y0 + 1).min(p.h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: u32, y: u32| {
        let i = ((y * p.w + x) * 3) as usize;
        [p.rgb[i] as f32, p.rgb[i + 1] as f32, p.rgb[i + 2] as f32]
    };
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let mut o = [0.0; 3];
    for k in 0..3 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        o[k] = top + (bot - top) * fy;
    }
    Some(o)
}

/// Where the reference picture (`rw` × `rh`) sits in the canvas: its scale and offset, the
/// whole of it fitted inside.
pub fn fit((rw, rh): (u32, u32), (cw, ch): (u32, u32)) -> (f32, f32, f32) {
    let k = (cw as f32 / rw as f32).min(ch as f32 / rh as f32);
    (
        k,
        (cw as f32 - rw as f32 * k) / 2.0,
        (ch as f32 - rh as f32 * k) / 2.0,
    )
}

/// A picture lined up and cleaned into a canvas-sized drawing (straight RGBA8, the ink in
/// its own colour on nothing). `to_ref`: this picture's pegs onto the reference's (None: as
/// it is); `reference`: the reference picture's size.
pub fn clean(
    p: &Pic,
    to_ref: Option<[f32; 4]>,
    reference: (u32, u32),
    (cw, ch): (u32, u32),
    o: &PaperOpts,
) -> Vec<u8> {
    clean_pegged(p, to_ref, &[], reference, (cw, ch), o)
}

/// As [`clean`], the peg holes (this picture's centres and radii) left out.
pub fn clean_pegged(
    p: &Pic,
    to_ref: Option<[f32; 4]>,
    holes: &[(f32, f32, f32)],
    reference: (u32, u32),
    (cw, ch): (u32, u32),
    o: &PaperOpts,
) -> Vec<u8> {
    let (paper, dark, ink) = levels(p);
    let (k, ox, oy) = fit(reference, (cw, ch));
    // the inverse of the similarity: reference → this picture
    let inv = to_ref.map(|[a, b, tx, ty]| {
        let d = a * a + b * b;
        let (ia, ib) = (a / d, -b / d);
        [ia, ib, -(ia * tx - ib * ty), -(ib * tx + ia * ty)]
    });
    let span = (paper - dark).max(1.0);
    let mut amount = vec![0u8; (cw * ch) as usize];
    for y in 0..ch {
        for x in 0..cw {
            // canvas → reference picture → this picture
            let (rx, ry) = ((x as f32 + 0.5 - ox) / k, (y as f32 + 0.5 - oy) / k);
            let (sx, sy) = match inv {
                Some([a, b, tx, ty]) => (a * rx - b * ry + tx, b * rx + a * ry + ty),
                None => (rx, ry),
            };
            if holes
                .iter()
                .any(|(hx, hy, r)| (sx - hx).powi(2) + (sy - hy).powi(2) <= r * r)
            {
                continue;
            }
            // (outside the picture: as the table round it, cleared with it below)
            let Some(px) = sample(p, sx - 0.5, sy - 0.5) else {
                amount[(y * cw + x) as usize] = 255;
                continue;
            };
            if dropped(&px, o.drop) {
                continue;
            }
            let l = 0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2];
            let v = ((paper - l) / span).clamp(0.0, 1.0);
            if v <= o.threshold {
                continue;
            }
            // (above the threshold, stretched back to full strength)
            let v = ((v - o.threshold) / (1.0 - o.threshold).max(0.01)).clamp(0.0, 1.0);
            amount[(y * cw + x) as usize] = (v.sqrt() * 255.0).round() as u8;
        }
    }
    // what joins the picture's edge (the table round a photo, a scanner lid's shadow) isn't
    // drawing: it goes
    {
        let (w, h) = (cw as usize, ch as usize);
        // (through what's as dark as dark gets, piece by piece from the edge: a piece along
        // much of the edge is the table; a line drawn up to the edge only touches it at its
        // end and stays)
        let mut gone = vec![false; w * h];
        let mut seen = vec![false; w * h];
        let on_edge = |i: usize| {
            let (x, y) = (i % w, i / w);
            x == 0 || y == 0 || x == w - 1 || y == h - 1
        };
        let most = ((2 * (w + h)) as f32 * 0.05) as usize;
        let border: Vec<usize> = (0..w)
            .flat_map(|x| [x, (h - 1) * w + x])
            .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]))
            .collect();
        for start in border {
            if amount[start] < 250 || seen[start] {
                continue;
            }
            let mut piece = Vec::new();
            let mut stack = vec![start];
            seen[start] = true;
            let mut along = 0usize;
            while let Some(i) = stack.pop() {
                piece.push(i);
                if on_edge(i) {
                    along += 1;
                }
                let (x, y) = (i % w, i / w);
                let mut go = |j: usize| {
                    if amount[j] >= 250 && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    go(i - 1);
                }
                if x + 1 < w {
                    go(i + 1);
                }
                if y > 0 {
                    go(i - w);
                }
                if y + 1 < h {
                    go(i + w);
                }
            }
            if along >= most {
                for i in piece {
                    amount[i] = 0;
                    gone[i] = true;
                }
            }
        }
        // (and the soft edge where the table meets the paper: three pixels more)
        for _ in 0..3 {
            let was = gone.clone();
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    if was[i] {
                        continue;
                    }
                    let near = (x > 0 && was[i - 1])
                        || (x + 1 < w && was[i + 1])
                        || (y > 0 && was[i - w])
                        || (y + 1 < h && was[i + w]);
                    if near {
                        gone[i] = true;
                        amount[i] = 0;
                    }
                }
            }
        }
    }
    // (what's left touching the picture's edge, if it's only a sliver along it: the table's
    // edge; a line drawn up to the edge reaches further in and stays)
    {
        let (w, h) = (cw as usize, ch as usize);
        let mut seen = vec![false; w * h];
        let border: Vec<usize> = (0..w)
            .flat_map(|x| [x, (h - 1) * w + x])
            .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]))
            .collect();
        for start in border {
            if amount[start] == 0 || seen[start] {
                continue;
            }
            let mut piece = Vec::new();
            let mut stack = vec![start];
            seen[start] = true;
            let mut deepest = 0usize;
            while let Some(i) = stack.pop() {
                piece.push(i);
                let (x, y) = (i % w, i / w);
                deepest = deepest.max(x.min(w - 1 - x).min(y).min(h - 1 - y));
                let mut go = |j: usize| {
                    if amount[j] > 0 && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    go(i - 1);
                }
                if x + 1 < w {
                    go(i + 1);
                }
                if y > 0 {
                    go(i - w);
                }
                if y + 1 < h {
                    go(i + w);
                }
            }
            if deepest <= 6 {
                for i in piece {
                    amount[i] = 0;
                }
            }
        }
    }
    // specks: pieces of ink smaller than the dirt size go
    if o.dirt > 0 {
        let mut on: Vec<bool> = amount.iter().map(|&a| a > 0).collect();
        brush::vectorise::remove_specks(&mut on, cw as usize, ch as usize, o.dirt as usize);
        for (a, keep) in amount.iter_mut().zip(&on) {
            if !keep {
                *a = 0;
            }
        }
    }
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    for (i, a) in amount.iter().enumerate() {
        if *a > 0 {
            out[i * 4..i * 4 + 4].copy_from_slice(&[ink[0], ink[1], ink[2], *a]);
        }
    }
    out
}

/// The pictures in a folder, in name order (as a scanner numbers them).
pub fn pictures_in(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp"]
                    .contains(&x.to_ascii_lowercase().as_str())
            })
        })
        .collect();
    v.sort_by(|a, b| {
        super::import::natural_cmp(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    v
}

/// Every picture lined up to the reference and cleaned (calls `each` with a drawing at a
/// time; it says false to stop): how many had no pegs found, and how many couldn't be read
/// (skipped). The reference is the first picture whose pegs are found.
pub fn process(
    files: &[std::path::PathBuf],
    canvas: (u32, u32),
    o: &PaperOpts,
    each: &mut dyn FnMut(usize, Vec<u8>) -> bool,
) -> Result<(usize, usize), String> {
    // the reference: the first picture whose pegs are found (else the first that reads)
    let mut reference: Option<Reference> = None;
    if o.pegs {
        for f in files {
            if let Ok(p) = read(f)
                && let Some(pg) = find_pegs(&p)
            {
                reference = Some(((p.w, p.h), Some(pg)));
                break;
            }
        }
    }
    let mut unpegged = 0;
    let mut made = 0;
    let mut unread = Vec::new();
    for f in files {
        // (a picture that won't read is skipped and named after)
        let p = match read(f) {
            Ok(p) => p,
            Err(_) => {
                unread.push(
                    f.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                );
                continue;
            }
        };
        let sized = if o.pegs { find_pegs_sized(&p) } else { None };
        let pegs: Option<Vec<(f32, f32)>> = sized
            .as_ref()
            .map(|v| v.iter().map(|(x, y, _)| (*x, *y)).collect());
        let r = reference.get_or_insert_with(|| ((p.w, p.h), pegs.clone()));
        let to_ref = match (&pegs, &r.1) {
            (Some(a), Some(b)) => similarity(a, b),
            _ => None,
        };
        if o.pegs && to_ref.is_none() {
            unpegged += 1;
        }
        let holes = sized.unwrap_or_default();
        if !each(made, clean_pegged(&p, to_ref, &holes, r.0, canvas, o)) {
            break;
        }
        made += 1;
    }
    if made == 0 && !unread.is_empty() {
        return Err(format!(
            "none of the pictures could be read ({})",
            unread.join(", ")
        ));
    }
    Ok((unpegged, unread.len()))
}

/// A sample for Help's preview and the checks: a sheet of `w` × `h` cream paper with three peg holes along the bottom, grain and
/// specks, a ball drawn at `ball`, and a blue construction line; turned `angle` degrees
/// about its middle and shifted by `shift` (the paper photographed crooked, on a dark
/// table).
pub fn sample_sheet(
    w: u32,
    h: u32,
    ball: (f32, f32),
    angle: f32,
    shift: (f32, f32),
    seed: u32,
) -> Pic {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (sn, cs) = angle.to_radians().sin_cos();
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    let mut rnd = seed.wrapping_mul(2654435761) | 1;
    let mut next = || {
        rnd ^= rnd << 13;
        rnd ^= rnd >> 17;
        rnd ^= rnd << 5;
        (rnd % 1000) as f32 / 1000.0
    };
    for y in 0..h {
        for x in 0..w {
            // the sheet's own point under this pixel
            let (dx, dy) = (x as f32 - cx - shift.0, y as f32 - cy - shift.1);
            let (px, py) = (cs * dx + sn * dy + cx, -sn * dx + cs * dy + cy);
            let i = ((y * w + x) * 3) as usize;
            let inside = px > 8.0 && py > 8.0 && px < w as f32 - 8.0 && py < h as f32 - 8.0;
            let mut c = if inside {
                let g = next() * 10.0;
                [238.0 - g, 230.0 - g, 210.0 - g]
            } else {
                [40.0, 36.0, 34.0]
            };
            if inside {
                // pegs: a round hole between two slots, near the bottom
                let py0 = h as f32 - 40.0;
                let hole = ((px - cx).powi(2) + (py - py0).powi(2)).sqrt() < 9.0
                    || (((px - cx + 110.0).abs() < 16.0) && (py - py0).abs() < 6.0)
                    || (((px - cx - 110.0).abs() < 16.0) && (py - py0).abs() < 6.0);
                if hole {
                    c = [40.0, 36.0, 34.0];
                }
                // the ball: a pencil ring
                let r = ((px - ball.0).powi(2) + (py - ball.1).powi(2)).sqrt();
                if (r - 24.0).abs() < 2.5 {
                    c = [70.0, 70.0, 76.0];
                }
                // a blue construction line across
                if (py - (h as f32 * 0.3)).abs() < 1.5 {
                    c = [120.0, 150.0, 230.0];
                }
            }
            rgb[i..i + 3].copy_from_slice(&c.map(|v: f32| v.clamp(0.0, 255.0) as u8));
        }
    }
    // a few specks of dust
    for _ in 0..12 {
        let (x, y) = (
            (next() * (w - 4) as f32) as u32,
            (next() * (h - 4) as f32) as u32,
        );
        let i = ((y * w + x) * 3) as usize;
        rgb[i..i + 3].copy_from_slice(&[60, 60, 60]);
    }
    Pic { w, h, rgb }
}

// ---- the window's actions ----

/// The preview being made (on a thread of its own): what it's of, and where it'll come.
pub struct PreviewRun {
    pub of: PaperOpts,
    /// the pictures it's of (another folder chosen meanwhile: thrown away)
    pub files: Vec<std::path::PathBuf>,
    pub rx: std::sync::mpsc::Receiver<Option<(Vec<u8>, Vec<u8>)>>,
}

impl std::fmt::Debug for PreviewRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("paper::PreviewRun")
    }
}

/// The first two pictures, lined up and cleaned at the preview's size.
pub fn preview_of(files: &[std::path::PathBuf], o: &PaperOpts) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut o2 = *o;
    // (dirt measured on the canvas: a smaller preview, smaller specks)
    o2.dirt = (o.dirt / 3).max(u32::from(o.dirt > 0));
    process(&files[..files.len().min(2)], PREVIEW, &o2, &mut |_, px| {
        out.push(px);
        true
    })
    .ok()?;
    let first = out.first()?.clone();
    let second = out.get(1).cloned().unwrap_or_else(|| first.clone());
    Some((first, second))
}

/// While the window is open: the preview made again when the settings or the folder change.
pub fn tick(e: &mut super::Engine, s: &mut crate::state::State) -> bool {
    if let Some(run) = &e.paper_preview
        && let Ok(got) = run.rx.try_recv()
    {
        let of = run.of;
        let current = run.files == s.paper.files;
        e.paper_preview = None;
        if !current {
            return true;
        }
        if let Some((a, b)) = got {
            s.paper.preview = Some((std::sync::Arc::new(a), std::sync::Arc::new(b)));
        }
        s.paper.preview_of = Some(of);
        return true;
    }
    if !s.paper.open || s.paper.files.is_empty() || e.paper_preview.is_some() {
        return false;
    }
    if s.paper.preview_of == Some(s.paper.opts) {
        return false;
    }
    let files = s.paper.files.clone();
    let o = s.paper.opts;
    let (tx, rx) = std::sync::mpsc::channel();
    if std::thread::Builder::new()
        .name("paper preview".into())
        .spawn(move || {
            let _ = tx.send(preview_of(&files, &o));
        })
        .is_ok()
    {
        e.paper_preview = Some(PreviewRun {
            of: o,
            files: s.paper.files.clone(),
            rx,
        });
    }
    false
}

/// Carries out "Paper: …" and the window's opening and closing.
pub fn apply(e: &mut super::Engine, s: &mut crate::state::State, name: &str) -> bool {
    if name == OPEN {
        s.paper.open = true;
        s.paper.note.clear();
        return true;
    }
    if name == CLOSE {
        s.paper.open = false;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (what, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    match what {
        "folder" => {
            let dir = std::path::PathBuf::from(arg.trim());
            let files = pictures_in(&dir);
            s.paper.note = if files.is_empty() {
                "No pictures in that folder (PNG, JPEG, TIFF, BMP or WebP).".into()
            } else {
                format!("{} pictures, in name order.", files.len())
            };
            s.paper.folder = Some(dir);
            s.paper.files = files;
            s.paper.preview = None;
            s.paper.preview_of = None;
            true
        }
        "import" => {
            if s.paper.files.is_empty() {
                s.paper.note = "Choose a folder of scans first.".into();
                return true;
            }
            let files = s.paper.files.clone();
            super::import::import_paper(e, s, files, s.paper.opts);
            s.paper.open = false;
            crate::shell::tour::did(s, "import:paper");
            true
        }
        _ => false,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub use super::sample_sheet as sheet;

    /// Where the ink's middle is in a drawing (the ring's centre), and how much ink.
    pub fn ink_centre(px: &[u8], w: u32) -> ((f32, f32), u32) {
        let (mut sx, mut sy, mut n) = (0f64, 0f64, 0u32);
        for (i, p) in px.chunks(4).enumerate() {
            if p[3] > 128 {
                sx += (i as u32 % w) as f64;
                sy += (i as u32 / w) as f64;
                n += 1;
            }
        }
        if n == 0 {
            return ((0.0, 0.0), 0);
        }
        (((sx / n as f64) as f32, (sy / n as f64) as f32), n)
    }

    #[test]
    fn pegs_are_found_and_crooked_sheets_line_up() {
        let (w, h) = (480u32, 360u32);
        let straight = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 1);
        let pegs0 = find_pegs(&straight).expect("pegs");
        let holes0 = find_pegs_sized(&straight).unwrap();
        assert_eq!(pegs0.len(), 3);
        assert!(
            (pegs0[1].0 - 240.0).abs() < 2.0 && (pegs0[1].1 - 320.0).abs() < 2.0,
            "{pegs0:?}"
        );
        let o = PaperOpts {
            drop: 1,
            ..Default::default()
        };
        let canvas = (w, h);
        let want = clean_pegged(&straight, None, &holes0, (w, h), canvas, &o);
        let (c0, n0) = ink_centre(&want, w);
        assert!(n0 > 100);
        assert!(
            (c0.0 - 200.0).abs() < 1.5 && (c0.1 - 150.0).abs() < 1.5,
            "only the ring: {c0:?}"
        );
        for (k, (angle, shift)) in [
            (2.5, (12.0, -7.0)),
            (-3.0, (-15.0, 9.0)),
            (1.2, (4.0, 18.0)),
        ]
        .into_iter()
        .enumerate()
        {
            let crooked = sheet(w, h, (200.0, 150.0), angle, shift, k as u32 + 2);
            let pegs = find_pegs(&crooked).expect("pegs on the crooked one");
            let t = similarity(&pegs, &pegs0).unwrap();
            let holes = find_pegs_sized(&crooked).unwrap();
            let got = clean_pegged(&crooked, Some(t), &holes, (w, h), canvas, &o);
            let (c, n) = ink_centre(&got, w);
            assert!(
                (c.0 - c0.0).abs() < 1.0 && (c.1 - c0.1).abs() < 1.0,
                "{c:?} vs {c0:?}"
            );
            assert!(
                (n as f32 - n0 as f32).abs() < n0 as f32 * 0.15,
                "{n} vs {n0}"
            );
        }
    }

    #[test]
    fn the_paper_dirt_and_blue_pencil_go() {
        let (w, h) = (480u32, 360u32);
        let p = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 1);
        let o = PaperOpts {
            drop: 1,
            pegs: false,
            ..Default::default()
        };
        let px = clean(&p, None, (w, h), (w, h), &o);
        // the paper: nothing; the blue line: nothing; the ring: ink
        let at = |x: u32, y: u32| px[((y * w + x) * 4 + 3) as usize];
        assert_eq!(at(400, 60), 0, "paper");
        assert_eq!(at(400, (h as f32 * 0.3) as u32), 0, "blue pencil");
        assert!(at(224, 150) > 150, "the ring's ink");
        // kept, the blue line is ink
        let keep = clean(
            &p,
            None,
            (w, h),
            (w, h),
            &PaperOpts {
                drop: 0,
                pegs: false,
                ..o
            },
        );
        assert!(keep[((((h as f32 * 0.3) as u32) * w + 400) * 4 + 3) as usize] > 0);
        // no lone specks left
        let mut on: Vec<bool> = px.chunks(4).map(|q| q[3] > 0).collect();
        let before = on.iter().filter(|b| **b).count();
        brush::vectorise::remove_specks(&mut on, w as usize, h as usize, o.dirt as usize);
        assert_eq!(on.iter().filter(|b| **b).count(), before);
    }

    /// Done when: 24 crooked shots of a paper animation import as frames that play without
    /// wobble (each ring exactly where it was drawn on the paper) on a clean background, onto
    /// a new layer on top, on twos, one undo step.
    #[test]
    fn twenty_four_crooked_shots_import_without_wobble() {
        use std::time::{Duration, Instant};
        let (w, h) = (480u32, 360u32);
        let d = std::env::temp_dir().join(format!("pp-paper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ball = |i: u32| {
            (
                120.0 + i as f32 * 10.0,
                190.0 + (i as f32 * 0.5).sin() * 40.0,
            )
        };
        for i in 0..24u32 {
            let a = ((i * 37 % 11) as f32 - 5.0) * 0.6;
            let sh = (((i * 13) % 9) as f32 - 4.0) * 4.0;
            let p = sheet(w, h, ball(i), a, (sh, -sh * 0.7), i + 3);
            image::RgbImage::from_raw(w, h, p.rgb)
                .unwrap()
                .save(d.join(format!("scan_{:02}.png", i + 1)))
                .unwrap();
        }
        let files = pictures_in(&d);
        assert_eq!(files.len(), 24);
        assert!(files[0].ends_with("scan_01.png") && files[23].ends_with("scan_24.png"));
        // the pictures processed: each ring where it was drawn (the first sheet is straight
        // enough to be the reference: lined up to it, every one is as drawn plus its tilt)
        // (the blue construction line dropped: only the rings are ink)
        let o = PaperOpts {
            drop: 1,
            ..Default::default()
        };
        let mut got: Vec<((f32, f32), u32)> = Vec::new();
        let r = process(&files, (w, h), &o, &mut |_, px| {
            got.push(ink_centre(&px, w));
            true
        })
        .unwrap();
        assert_eq!(r, (0, 0), "every one's pegs found, every one read");
        assert_eq!(got.len(), 24);
        // relative to the first: the rings move exactly as drawn
        // (in the first picture's own tilt: it's the one the rest are lined up to)
        let (c0, _) = got[0];
        let b0 = ball(0);
        // (the first shot's tilt, as made above for i = 0)
        let a0 = (-5.0f32 * 0.6).to_radians();
        let (sn, cs) = a0.sin_cos();
        for (i, (c, n)) in got.iter().enumerate() {
            let (dx, dy) = (ball(i as u32).0 - b0.0, ball(i as u32).1 - b0.1);
            let want = (c0.0 + cs * dx - sn * dy, c0.1 + sn * dx + cs * dy);
            assert!(*n > 50, "frame {i}: ink");
            assert!(
                (c.0 - want.0).abs() < 0.75 && (c.1 - want.1).abs() < 0.75,
                "frame {i}: {c:?} vs {want:?}"
            );
        }
        // into a project: a new layer on top, on twos
        let mut s = crate::state::State::demo();
        s.sheet.demo = false;
        let mut e = super::super::Engine::new(w, h);
        e.tick(&mut s, Instant::now());
        let layers0 = s.layers.len();
        s.paper.files = files;
        s.paper.opts = o;
        assert!(apply(&mut e, &mut s, &format!("{PREFIX}import")));
        let t = Instant::now();
        while super::super::import::busy(&e) && t.elapsed() < Duration::from_secs(120) {
            e.tick(&mut s, Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        e.tick(&mut s, Instant::now());
        assert_eq!(s.layers.len(), layers0 + 1);
        assert!(
            s.project.note.starts_with("Imported 24 frames"),
            "{}",
            s.project.note
        );
        // (from the playhead: a blank before them if it wasn't on the first frame)
        let t = s
            .sheet
            .tracks
            .iter()
            .find(|t| t.cels.iter().filter(|c| c.drawing != 0).count() == 24)
            .expect("a track of 24 drawings");
        assert!(
            t.cels
                .iter()
                .filter(|c| c.drawing != 0)
                .all(|c| c.hold == 2)
        );
        let top = s
            .sheet
            .tracks
            .iter()
            .position(|x| x.layer == t.layer)
            .unwrap();
        assert_eq!(top, 0, "on top");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn similarity_maps_the_outer_pegs() {
        let from = [(10.0, 10.0), (50.0, 12.0), (110.0, 10.0)];
        let to = [(0.0, 0.0), (100.0, 0.0)];
        let [a, b, tx, ty] = similarity(&from, &to).unwrap();
        let m = |(x, y): (f32, f32)| (a * x - b * y + tx, b * x + a * y + ty);
        let (p, q) = (m(from[0]), m(from[2]));
        assert!(
            p.0.abs() < 1e-3 && p.1.abs() < 1e-3 && (q.0 - 100.0).abs() < 1e-3 && q.1.abs() < 1e-3
        );
    }

    /// From the review: a line drawn up to the picture's edge stays; a 10° tilt lines up;
    /// a photo where the paper is 60% of the frame still has its pegs found; the reference is
    /// the first picture with pegs; a picture that won't read is skipped and counted.
    #[test]
    fn edge_lines_big_tilts_small_paper_and_bad_files() {
        let (w, h) = (480u32, 360u32);
        let o = PaperOpts {
            drop: 1,
            pegs: false,
            ..Default::default()
        };
        // a ground line across the whole picture, table border and all
        let mut p = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 1);
        for x in 0..w {
            for y in 299..302 {
                let i = ((y * w + x) * 3) as usize;
                p.rgb[i..i + 3].copy_from_slice(&[60, 60, 64]);
            }
        }
        let px = clean(&p, None, (w, h), (w, h), &o);
        // (and on a scan whose paper fills the frame, the line in black ink)
        let mut full = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 1);
        for (i, c) in full.rgb.chunks_mut(3).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            if x < 8 || y < 8 || x >= w - 8 || y >= h - 8 {
                c.copy_from_slice(&[236, 228, 208]);
            }
            if (299..302).contains(&y) {
                c.copy_from_slice(&[20, 20, 22]);
            }
        }
        let fpx = clean(&full, None, (w, h), (w, h), &o);
        let fkept = (0..w)
            .filter(|x| fpx[((300 * w + x) * 4 + 3) as usize] > 0)
            .count();
        assert!(
            fkept as u32 > w * 9 / 10,
            "a black line to the edge of a scan stays: {fkept}"
        );
        let kept = (0..w)
            .filter(|x| px[((300 * w + x) * 4 + 3) as usize] > 0)
            .count();
        assert!(
            kept as u32 > w * 8 / 10,
            "the ground line stays: {kept} of {w}"
        );
        // a 10° tilt
        let straight = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 1);
        let tilted = sheet(w, h, (200.0, 150.0), 10.0, (6.0, -4.0), 2);
        let (r, t) = (
            find_pegs(&straight).unwrap(),
            find_pegs(&tilted).expect("pegs at 10°"),
        );
        let tr = similarity(&t, &r).unwrap();
        let o2 = PaperOpts {
            drop: 1,
            ..Default::default()
        };
        let holes = find_pegs_sized(&tilted).unwrap();
        let (c, _) = ink_centre(
            &clean_pegged(&tilted, Some(tr), &holes, (w, h), (w, h), &o2),
            w,
        );
        assert!(
            (c.0 - 200.0).abs() < 1.5 && (c.1 - 150.0).abs() < 1.5,
            "{c:?}"
        );
        // the paper 60% of a dark photo
        let small = sheet(w, h, (200.0, 150.0), 0.0, (0.0, 0.0), 3);
        let (bw, bh) = (w * 5 / 3, h * 5 / 3);
        let mut big = vec![30u8; (bw * bh * 3) as usize];
        let (ox, oy) = ((bw - w) / 2, (bh - h) / 2);
        for y in 0..h {
            let from = (y * w * 3) as usize;
            let to = (((oy + y) * bw + ox) * 3) as usize;
            big[to..to + (w * 3) as usize]
                .copy_from_slice(&small.rgb[from..from + (w * 3) as usize]);
        }
        let big = Pic {
            w: bw,
            h: bh,
            rgb: big,
        };
        assert!(
            find_pegs(&big).is_some(),
            "pegs on paper smaller than the photo"
        );
        // the reference is the first with pegs; a bad file is skipped
        let d = std::env::temp_dir().join(format!("pp-paper-ref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut first = sheet(w, h, (200.0, 150.0), 2.0, (5.0, 3.0), 4);
        // (its pegs painted out)
        for y in 300..345 {
            for x in 100..380 {
                let i = ((y * w + x) * 3) as usize;
                first.rgb[i..i + 3].copy_from_slice(&[236, 228, 208]);
            }
        }
        image::RgbImage::from_raw(w, h, first.rgb)
            .unwrap()
            .save(d.join("a1.png"))
            .unwrap();
        for (k, a) in [(2u32, -2.0f32), (3, 1.5)] {
            let p = sheet(w, h, (200.0, 150.0), a, (0.0, 0.0), k + 5);
            image::RgbImage::from_raw(w, h, p.rgb)
                .unwrap()
                .save(d.join(format!("a{k}.png")))
                .unwrap();
        }
        std::fs::write(d.join("a4.png"), b"not a png").unwrap();
        let files = pictures_in(&d);
        let mut centres = Vec::new();
        let r = process(&files, (w, h), &o2, &mut |_, px| {
            centres.push(ink_centre(&px, w).0);
            true
        })
        .unwrap();
        assert_eq!(r, (1, 1), "the first had no pegs, one couldn't be read");
        assert_eq!(centres.len(), 3);
        assert!(
            (centres[1].0 - centres[2].0).abs() < 1.0 && (centres[1].1 - centres[2].1).abs() < 1.0,
            "{centres:?}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
