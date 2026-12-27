//! Turn a scan or a rough into a vector layer (S20-T09): Layer › Convert to vector layer….
//! In steps, each a setting of the window: **Remove white** (the paper: ink is how dark a
//! pixel is, not how opaque), **Threshold** (how dark counts as ink), **Remove specks**
//! (dust under N px), then the ink is traced into centrelines (`brush::vectorise`) and
//! made editable strokes of the Clean-up pen, each point's pressure set so the line is as
//! wide there as the ink was (through the pen's pressure curve, `line_weight::reweight`).
//!
//! The strokes show live on a new vector layer above the picture while the window is open;
//! Compare shows the picture alone. Convert keeps them and hides the picture (one undo
//! step); Cancel takes the new layer away.

use krayumi_together::lines::{LineStroke, STRIDE};

use super::Engine;
use super::tools::{colour, lines_tool};
use crate::state::State;

pub const OPEN: &str = "Convert to vector layer…";
pub const UPDATE: &str = "Scan lines: update";
pub const APPLY: &str = "Scan lines: convert";
pub const CANCEL: &str = "Scan lines: cancel";
/// The pen the lines are drawn with.
pub const PEN: &str = "pencilpilot-clean-up-pen";

/// The window's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opts {
    /// ink is darkness on paper (a scan), not opacity (a drawing on a clear layer)
    pub remove_white: bool,
    /// 0–255: more than this is ink
    pub threshold: u8,
    /// ink pieces under this many pixels are dust
    pub speck: u32,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            remove_white: true,
            threshold: 110,
            speck: 16,
        }
    }
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanUi {
    pub layer: String,
    pub opts: Opts,
    /// showing the picture alone (the lines hidden)
    pub before: bool,
    /// lines made with these settings
    pub lines: usize,
    pub error: String,
}

/// The engine's side while the window is open.
pub struct ScanJob {
    /// the picture's layer, and its pixels (straight RGBA8)
    pub source: u32,
    pub rgba: Vec<u8>,
    /// the new vector layer, and the undo depth before it was made
    pub layer: u32,
    pub depth: usize,
}

/// How much ink each pixel holds (0–255), from straight RGBA8.
pub fn ink_of(rgba: &[u8], remove_white: bool) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if remove_white {
                // darkness, as much as it's there (Rec. 709 luma)
                let l = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
                ((255.0 - l) * p[3] as f32 / 255.0).round() as u8
            } else {
                p[3]
            }
        })
        .collect()
}

/// The ink with dust under `speck` px taken out (0 or 255 a pixel).
pub fn cleaned(ink: &[u8], w: usize, h: usize, o: &Opts) -> Vec<u8> {
    let mut on: Vec<bool> = ink.iter().map(|&a| a > o.threshold).collect();
    brush::vectorise::remove_specks(&mut on, w, h, o.speck as usize);
    on.iter().map(|&b| if b { 255 } else { 0 }).collect()
}

/// The pressure the strokes start from (their size is set for the median width there).
const MID: f32 = 0.5;
/// Time between points, s.
const STEP_S: f32 = 0.05;
/// Points at most this far apart, px.
const SPACING: f32 = 2.0;

/// A traced centreline made ready to draw: the ink's own width (the trace measures it a
/// pixel short), points every [`SPACING`] px, open ends carried out half a width to where
/// the ink ended (thinning stops short of them), a closed loop overlapping its start.
pub fn densified(v: &[brush::vectorise::VPoint]) -> Vec<brush::vectorise::VPoint> {
    use brush::vectorise::VPoint;
    let mut pts: Vec<VPoint> = v
        .iter()
        .map(|p| VPoint {
            width: p.width + 1.0,
            ..*p
        })
        .collect();
    let n = pts.len();
    if n < 2 {
        return pts;
    }
    let closed = (pts[0].x - pts[n - 1].x).hypot(pts[0].y - pts[n - 1].y) < 1.5;
    if closed {
        if n > 2 {
            pts.push(pts[1]);
        }
    } else {
        let out = |a: VPoint, b: VPoint| {
            let (dx, dy) = (a.x - b.x, a.y - b.y);
            let l = dx.hypot(dy).max(1e-3);
            let k = a.width / 2.0 / l;
            VPoint {
                x: a.x + dx * k,
                y: a.y + dy * k,
                width: a.width,
            }
        };
        let (first, last) = (out(pts[0], pts[1]), out(pts[n - 1], pts[n - 2]));
        pts.insert(0, first);
        pts.push(last);
    }
    let mut dense = vec![pts[0]];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let k = ((b.x - a.x).hypot(b.y - a.y) / SPACING).ceil().max(1.0) as usize;
        for i in 1..=k {
            let f = i as f32 / k as f32;
            dense.push(VPoint {
                x: a.x + (b.x - a.x) * f,
                y: a.y + (b.y - a.y) * f,
                width: a.width + (b.width - a.width) * f,
            });
        }
    }
    dense
}

/// The strokes for the ink of a `w` × `h` picture, in `rgb`, ids from `id`.
pub fn strokes_of(
    rgba: &[u8],
    w: usize,
    h: usize,
    o: &Opts,
    rgb: [u8; 3],
    id: &mut dyn FnMut() -> String,
) -> Vec<LineStroke> {
    let ink = cleaned(&ink_of(rgba, o.remove_white), w, h, o);
    let found = brush::vectorise::vectorise(&ink, w, h, 127);
    let curve = super::line_weight::curve_of(PEN);
    let at_mid = curve.as_ref().map_or(0.0, |c| c(MID));
    let natural = super::brushes::natural_radius(PEN).unwrap_or(0.0);
    found
        .into_iter()
        .filter(|v| v.len() >= 2)
        .map(|v| {
            let v = densified(&v);
            let mut widths: Vec<f32> = v.iter().map(|p| p.width).collect();
            widths.sort_by(f32::total_cmp);
            let median = widths[widths.len() / 2].max(1.0);
            // the size whose width at the middle pressure is the median width
            let base = median / at_mid.exp();
            let scale = 2f32.powf((base / 2.0).ln() - natural);
            let mut st = super::lines::new_stroke(id(), PEN, rgb, scale, 1.0, median, 0);
            st.pts = v
                .iter()
                // (long time steps: the pen's slow tracking doesn't lag behind the trace)
                .flat_map(|p| [p.x, p.y, MID, 0.0, 0.0, STEP_S])
                .collect();
            let f: Vec<f32> = v.iter().map(|p| p.width / median).collect();
            let mut out = super::line_weight::reweight(&st, &f, curve.as_deref());
            out.radius = out.radius.max(0.5);
            out
        })
        .collect()
}

/// Opens the window on the active layer: its lines shown live on a new vector layer.
pub fn open(e: &mut Engine, s: &mut State) {
    super::frames::catch_up(e, s);
    e.painter.flush();
    let source = e.painter.active_layer();
    let Some(l) = e.painter.layers().iter().find(|l| l.id == source) else {
        return;
    };
    let mut ui = ScanUi {
        layer: l.props.name.clone(),
        opts: s.scan_lines.as_ref().map_or_else(Opts::default, |u| u.opts),
        ..ScanUi::default()
    };
    if l.props.lines || !l.props.text.is_empty() || l.props.adjust.is_some() {
        ui.error = "Pick a layer with a picture on it: a scan, or a rough drawn in pixels.".into();
        s.scan_lines = Some(ui);
        return;
    }
    let rgba = e.painter.layer_rgba(source);
    if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        ui.error = "This layer is empty.".into();
        s.scan_lines = Some(ui);
        return;
    }
    let depth = e.painter.undo_depth();
    colour::activate(e, s, source);
    let name = format!("{} lines", l_name(&ui.layer));
    let layer = e.painter.add_line_layer(&name);
    if layer == 0 {
        ui.error = "There's no room for another layer.".into();
        s.scan_lines = Some(ui);
        return;
    }
    super::frames::sync(e, s);
    // (a drawing on it, at this frame, for the strokes to be kept in)
    if e.painter.layer_drawing(layer) == 0 {
        e.apply(s, &crate::state::Action::NewDrawing);
        super::frames::sync(e, s);
    }
    e.scan_lines = Some(ScanJob {
        source,
        rgba,
        layer,
        depth,
    });
    s.scan_lines = Some(ui);
    update(e, s);
}

fn l_name(n: &str) -> &str {
    if n.trim().is_empty() { "Scan" } else { n }
}

/// The lines for the window's settings, shown live (or none, comparing).
pub fn update(e: &mut Engine, s: &mut State) {
    let (Some(ui), Some(job)) = (s.scan_lines.as_mut(), e.scan_lines.as_ref()) else {
        return;
    };
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let rgb = [0u8; 3];
    let mut n = 0u32;
    let mut id = || {
        n += 1;
        super::lines::stroke_id(n)
    };
    let list = strokes_of(&job.rgba, w, h, &ui.opts, rgb, &mut id);
    ui.lines = list.len();
    let layer = job.layer;
    let show = if ui.before { Vec::new() } else { list };
    lines_tool::show_live(e, layer, show);
}

/// The actions; whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => open(e, s),
        UPDATE => update(e, s),
        APPLY => {
            if let Some(ui) = s.scan_lines.as_mut() {
                ui.before = false;
            }
            update(e, s);
            lines_tool::keep_live(e);
            if let Some(job) = e.scan_lines.take() {
                // the picture hidden under its lines; all of it one step
                if let Some(l) = e.painter.layers().iter().find(|l| l.id == job.source) {
                    let mut p = l.props.clone();
                    p.visible = false;
                    e.painter.set_layer_props(job.source, p, true);
                }
                while e.painter.undo_depth() > job.depth + 1 && e.painter.join_last_edits() {}
                e.frames.undo.join = true;
                colour::activate(e, s, job.layer);
                super::frames::sync(e, s);
            }
            let n = s.scan_lines.take().map_or(0, |u| u.lines);
            s.scans_converted += 1;
            s.project.note = format!(
                "{n} line{} made, each one editable. The picture is hidden under them.",
                if n == 1 { "" } else { "s" }
            );
        }
        CANCEL => {
            if let Some(job) = e.scan_lines.take() {
                lines_tool::cancel(e, s);
                while e.painter.undo_depth() > job.depth {
                    if !e.apply(s, &crate::state::Action::Undo) {
                        break;
                    }
                }
                colour::activate(e, s, job.source);
            }
            s.scan_lines = None;
        }
        _ => return false,
    }
    true
}

/// A stroke's points (x, y).
pub fn points(st: &LineStroke) -> impl Iterator<Item = (f32, f32)> + '_ {
    st.pts.as_chunks::<STRIDE>().0.iter().map(|p| (p[0], p[1]))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::state::Action;

    #[test]
    fn white_paper_is_not_ink_and_dark_lines_are() {
        let px = [
            255, 255, 255, 255, 20, 20, 20, 255, 0, 0, 0, 0, 0, 0, 0, 128,
        ];
        assert_eq!(ink_of(&px, true), vec![0, 235, 0, 128]);
        assert_eq!(ink_of(&px, false), vec![255, 255, 0, 128]);
    }

    #[test]
    fn dust_goes_and_lines_stay() {
        // 20 × 10: a speck of 2 px and a line of 18
        let (w, h) = (20, 10);
        let mut ink = vec![0u8; w * h];
        ink[2 * w + 2] = 200;
        ink[2 * w + 3] = 200;
        for x in 1..19 {
            ink[6 * w + x] = 200;
        }
        let o = Opts {
            speck: 5,
            ..Opts::default()
        };
        let c = cleaned(&ink, w, h, &o);
        assert_eq!(c[2 * w + 2], 0, "dust gone");
        assert_eq!(c[6 * w + 10], 255, "the line stays");
    }

    /// A white "scan" `w` × `h` with black ink where `ink(x, y)`.
    fn scan(w: usize, h: usize, ink: impl Fn(f32, f32) -> bool) -> Vec<u8> {
        let mut px = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                if ink(x as f32 + 0.5, y as f32 + 0.5) {
                    let i = (y * w + x) * 4;
                    px[i..i + 3].copy_from_slice(&[15, 15, 15]);
                }
            }
        }
        px
    }

    /// The drawing: a 5 px line across, a 3 px line down, a ring 4 px wide, and dust.
    fn drawing(x: f32, y: f32) -> bool {
        let across = (y - 60.0).abs() <= 2.5 && (30.0..270.0).contains(&x);
        let down = (x - 200.0).abs() <= 1.5 && (90.0..200.0).contains(&y);
        let r = (x - 90.0).hypot(y - 150.0);
        let ring = (r - 40.0).abs() <= 2.0;
        let dust = (x - 280.0).abs() < 1.0 && (y - 20.0).abs() < 1.0;
        across || down || ring || dust
    }

    #[test]
    fn a_scan_becomes_editable_lines_matching_it_within_a_pixel() {
        let (w, h) = (300usize, 220usize);
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(w as u32, h as u32);
        e.tick(&mut s, Instant::now());
        let source = e.painter.active_layer();
        let px = scan(w, h, drawing);
        assert!(e.painter.put_area(source, 0, 0, w as u32, h as u32, &px));
        let layers = e.painter.layers().len();
        let steps = e.painter.history_steps().0.len();
        assert!(e.apply(&mut s, &Action::Other(OPEN.into())));
        assert!(s.scan_lines.as_ref().unwrap().error.is_empty());
        assert!(e.apply(&mut s, &Action::Other(APPLY.into())));
        e.tick(&mut s, Instant::now());
        e.painter.flush();
        assert_eq!(e.painter.layers().len(), layers + 1);
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        let line = e.painter.active_layer();
        assert!(lines_tool::is_line_layer(&e, line));
        let list = lines_tool::strokes_of(&mut e, line);
        assert!((3..=8).contains(&list.len()), "{} strokes", list.len());
        assert!(
            !e.painter
                .layers()
                .iter()
                .find(|l| l.id == source)
                .unwrap()
                .props
                .visible,
            "the scan hidden"
        );
        // every point on the drawing's centrelines; the drawn lines cover the ink to
        // within a pixel, and draw nothing a pixel past it
        for st in &list {
            for (x, y) in points(st) {
                let on =
                    (-1..=1).any(|dy| (-1..=1).any(|dx| drawing(x + dx as f32, y + dy as f32)));
                assert!(on, "({x}, {y}) is on the drawing");
            }
        }
        let got = e.painter.layer_rgba(line);
        if let Ok(dir) = std::env::var("PP_SAVE") {
            let mut img = image::RgbaImage::new(w as u32, h as u32);
            for y in 0..h {
                for x in 0..w {
                    let want = drawing(x as f32 + 0.5, y as f32 + 0.5);
                    let have = got[(y * w + x) * 4 + 3] > 100;
                    let c = match (want, have) {
                        (true, true) => [0, 0, 0, 255],
                        (true, false) => [255, 0, 0, 255],
                        (false, true) => [0, 120, 255, 255],
                        _ => [255, 255, 255, 255],
                    };
                    img.put_pixel(x as u32, y as u32, image::Rgba(c));
                }
            }
            img.save(format!("{dir}/scan.png")).unwrap();
        }
        let inked = |x: usize, y: usize| got[(y * w + x) * 4 + 3] > 100;
        let near = |f: &dyn Fn(usize, usize) -> bool, x: usize, y: usize| {
            (y.saturating_sub(1)..=(y + 1).min(h - 1))
                .any(|yy| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|xx| f(xx, yy)))
        };
        let (mut ink, mut covered, mut drawn, mut true_drawn) = (0, 0, 0, 0);
        for y in 0..h {
            for x in 0..w {
                let want = drawing(x as f32 + 0.5, y as f32 + 0.5) && x < 275;
                if want {
                    ink += 1;
                    if near(&inked, x, y) {
                        covered += 1;
                    }
                }
                if inked(x, y) {
                    drawn += 1;
                    let d = |xx: usize, yy: usize| drawing(xx as f32 + 0.5, yy as f32 + 0.5);
                    if near(&d, x, y) {
                        true_drawn += 1;
                    }
                }
            }
        }
        assert!(
            covered as f32 / ink as f32 > 0.97,
            "{covered}/{ink} of the ink covered"
        );
        assert!(
            true_drawn as f32 / drawn as f32 > 0.97,
            "{true_drawn}/{drawn} within 1 px"
        );
        // one undo: back as it was
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers);
        assert!(
            e.painter
                .layers()
                .iter()
                .find(|l| l.id == source)
                .unwrap()
                .props
                .visible
        );
    }

    #[test]
    fn cancel_takes_the_new_layer_away() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(120, 80);
        e.tick(&mut s, Instant::now());
        let source = e.painter.active_layer();
        let px = scan(120, 80, |x, y| {
            (y - 40.0).abs() < 2.0 && x > 10.0 && x < 110.0
        });
        e.painter.put_area(source, 0, 0, 120, 80, &px);
        let layers = e.painter.layers().len();
        e.apply(&mut s, &Action::Other(OPEN.into()));
        assert_eq!(e.painter.layers().len(), layers + 1);
        e.apply(&mut s, &Action::Other(CANCEL.into()));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers);
        assert!(s.scan_lines.is_none());
    }
}
