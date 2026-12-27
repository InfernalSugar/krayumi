//! Strokes on a vector layer kept as the current app keeps them: editable strokes (its line
//! data, `lines/<drawing>` in the file), so a vector layer stays one. The current app draws a
//! vector layer's drawings from their strokes on every line edit, so a stroke painted here must
//! be one it can draw again exactly: it's painted with the brush as the current app sets one
//! up to replay a stroke (the brush file's own pressure and smoothing; size, opacity and colour
//! as it sets them), its brush state seeded, and its points (x, y, pressure, tilt, time) kept.
//!
//! Each stroke is a step of the painter's history with a note of its own, so undo and redo
//! take it out of the line data and put it back. Saving adds the strokes still done to what
//! the file had for the drawing ([`Engine`]'s `files::save`).

use std::collections::HashMap;

use super::brushes::LineTexture as _;

use brush::set_brush_rgb;
use hokusai::BrushSetting;
use krayumi_together::lines::LineStroke;

/// Notes this keeps in the painter's history are numbered from here (the timeline's are small).
const NOTE_BASE: u32 = 0x4000_0000;

/// A stroke painted here, its note, and whether it's done (not undone).
#[derive(Debug, Clone)]
pub struct Added {
    pub stroke: LineStroke,
    pub note: u32,
    pub done: bool,
}

/// A stroke being painted on a vector layer.
#[derive(Debug, Clone)]
pub struct Recording {
    pub stroke: LineStroke,
    /// the layer it's on
    pub layer: u32,
    /// the eraser's: what it does to the strokes (a mark over them, cut, whole lines)
    pub eraser: Option<super::tools::lines_tool::LineErase>,
}

/// Line strokes painted here, by drawing.
#[derive(Debug, Default)]
pub struct Lines {
    pub added: HashMap<u32, Vec<Added>>,
    pub recording: Option<Recording>,
    next: u32,
    /// drawings of plain layers whose strokes the file keeps editable (their bases in the
    /// painter): a brush stroke there is one more editable stroke, as in the current app
    pub plain: std::collections::HashSet<u32>,
    /// of those, drawings other paint landed on (their strokes become plain pixels)
    pub tainted: std::collections::HashSet<u32>,
    /// strokes other paint made plain pixels, by the note of that step: (drawing, how
    /// many, whether that step is done), for the History panel's Strokes tab
    pub baked: HashMap<u32, (u32, usize, bool)>,
    /// drawings whose strokes were edited here (moved, deleted, restyled, erased): their
    /// whole list, as the current app's store keeps it (the others: the file's and those
    /// painted here after it)
    pub store: HashMap<u32, Vec<LineStroke>>,
    /// each edit's note: its drawing, and the list before and after it (None: as it was
    /// before any edit, from the file and the strokes painted)
    edits: HashMap<u32, Edited>,
}

/// An edit's drawing and its list before and after.
type Edited = (u32, Option<Vec<LineStroke>>, Option<Vec<LineStroke>>);

impl Lines {
    /// A new note's number, and a stroke id no other app's can be (strokes from several apps
    /// mix in a shared drawing).
    fn next(&mut self) -> u32 {
        self.next += 1;
        NOTE_BASE + self.next
    }

    pub fn is_note(note: u32) -> bool {
        note >= NOTE_BASE
    }

    /// The stroke being recorded is done, on `drawing`: its note (0 when there's none).
    pub fn finish(&mut self, drawing: u32) -> u32 {
        let Some(r) = self.recording.take() else {
            return 0;
        };
        if drawing == 0 || r.stroke.pts.is_empty() {
            return 0;
        }
        let mut r = r;
        plain_feel(&mut r.stroke);
        // (a drawing edited here: the stroke joins its list)
        if let Some(list) = self.store.get(&drawing) {
            let before = list.clone();
            let mut after = before.clone();
            after.push(r.stroke);
            return self.edited(drawing, Some(before), after);
        }
        let note = self.next();
        self.added.entry(drawing).or_default().push(Added {
            stroke: r.stroke,
            note,
            done: true,
        });
        note
    }

    /// A drawing's list changed by an edit here: its note (the painter's step gets it).
    pub fn edited(
        &mut self,
        drawing: u32,
        before: Option<Vec<LineStroke>>,
        after: Vec<LineStroke>,
    ) -> u32 {
        let note = self.next();
        self.store.insert(drawing, after.clone());
        self.edits.insert(note, (drawing, before, Some(after)));
        note
    }

    /// Undo (`done` false) or redo of the step with `note`.
    pub fn set_done(&mut self, note: u32, done: bool) {
        if let Some(b) = self.baked.get_mut(&note) {
            b.2 = done;
        }
        if let Some((d, before, after)) = self.edits.get(&note) {
            match if done { after } else { before } {
                Some(l) => {
                    self.store.insert(*d, l.clone());
                }
                None => {
                    self.store.remove(d);
                }
            }
            return;
        }
        for a in self.added.values_mut().flatten() {
            if a.note == note {
                a.done = done;
            }
        }
    }

    /// The strokes painted here on `drawing` that are done, in order.
    pub fn done(&self, drawing: u32) -> Vec<&LineStroke> {
        self.added
            .get(&drawing)
            .into_iter()
            .flatten()
            .filter(|a| a.done)
            .map(|a| &a.stroke)
            .collect()
    }
}

/// A line stroke's id: unique to this app's run (a base-36 count and the time it started).
pub fn stroke_id(n: u32) -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    format!("n{}~{}", base36(t), base36(n as u64))
}

fn base36(mut v: u64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(D[(v % 36) as usize]);
        v /= 36;
        if v == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A line stroke's `size` for its brush drawn `k` times as wide. The brush's radius is kept
/// as a natural log, and `size` adds its base-2 log to it ([`replay_brush`]): ×k wide is
/// ×2^ln(k) in `size` (×4 wide: ×2.6), not ×k.
pub fn scaled_size(size: f64, k: f64) -> f64 {
    if k <= 0.0 {
        return size;
    }
    size * 2f64.powf(k.ln())
}

/// The brush a line stroke is painted (and replayed) with, as the current app sets one up to
/// replay it (`setSizeScale`, `setOpacity`, `setColor`): `src` the brush file, `size` its
/// size against the file's own, `opacity` 0–1, `rgb` its colour.
pub fn replay_brush(src: &hokusai::Brush, size: f32, opacity: f32, rgb: [u8; 3]) -> hokusai::Brush {
    let mut b = src.clone();
    let natural = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = natural + size.max(0.05).log2();
    b.get_mut(BrushSetting::OpaqueMultiply).base_value = opacity.clamp(0.0, 1.0);
    set_brush_rgb(&mut b, rgb[0], rgb[1], rgb[2]);
    b
}

/// A QuickShape's stroke goes exactly along its shape: the brush's slow tracking (the line
/// trailing the pen) is off for it, live and redrawn alike.
pub fn shaped(b: &mut hokusai::Brush) {
    b.get_mut(BrushSetting::SlowTracking).base_value = 0.0;
}

/// `#rrggbb`.
pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// A new stroke's record (no points yet).
pub fn new_stroke(
    id: String,
    brush: &str,
    rgb: [u8; 3],
    size: f32,
    opacity: f32,
    px: f32,
    seed: u32,
) -> LineStroke {
    LineStroke {
        id,
        pts: Vec::new(),
        brush: brush.into(),
        color: hex(rgb),
        size: size as f64,
        opacity: opacity as f64,
        radius: (px / 2.0).clamp(0.0, 5000.0) as f64,
        seed,
        texture: None,
        shape: None,
        link: None,
        reach: None,
        smudge: false,
        erase: false,
        span: None,
        dabs: None,
        clip: Vec::new(),
        feel: None,
    }
}

/// Whether `strokes`, drawn again as the current app draws a vector layer's drawing (from
/// nothing, in order), make `rgba` (straight RGBA8, `w`×`h`), within the file's rounding.
/// None when one can't be drawn here (a brush this app hasn't, a cut piece). A textured
/// stroke is drawn textured, as the live stroke and the redraw texture it.
pub fn replays(strokes: &[&LineStroke], rgba: &[u8], w: u32, h: u32) -> Option<bool> {
    let mut brushes = Vec::new();
    for s in strokes {
        if s.dabs.is_some() || s.span.is_some() || !s.clip.is_empty() {
            return None;
        }
        let src = super::brush_by_id(&s.brush)?;
        let n = u32::from_str_radix(s.color.trim_start_matches('#'), 16).ok()?;
        let rgb = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        let mut b = replay_brush(&src, s.size as f32, s.opacity as f32, rgb);
        if s.erase {
            b.get_mut(BrushSetting::Eraser).base_value = 1.0;
        }
        if s.shape.is_some() {
            shaped(&mut b);
        }
        brushes.push(b);
    }
    let mut p = brush::Painter::new(w, h);
    let id = p.layers()[0].id;
    p.set_lines_silent(id, true);
    // (the canvas, and past its edges as far as the strokes reach, as they were painted: a
    // brush that smudges picks up the paint it laid past the edge)
    let (cols, rows) = (w.div_ceil(64) as i32, h.div_ceil(64) as i32);
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, cols - 1, rows - 1);
    for s in strokes {
        let b = super::lines_geom::bounds(s);
        if b[0] > b[2] {
            continue;
        }
        let at = |v: f32| (v / 64.0).floor() as i32;
        // (a canvas's width past each edge at most)
        x0 = x0.min(at(b[0]).max(-cols));
        y0 = y0.min(at(b[1]).max(-rows));
        x1 = x1.max(at(b[2]).min(2 * cols));
        y1 = y1.max(at(b[3]).min(2 * rows));
    }
    let mut tiles = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            tiles.extend([x, y]);
        }
    }
    if !p.lines_begin(id, &tiles) {
        return None;
    }
    let mut pictures = HashMap::new();
    for (s, b) in strokes.iter().zip(&brushes) {
        // (textured as it was painted)
        let t = super::brushes::Texture::of_line(s.texture.as_ref());
        super::brushes::style(&mut p, &t, &mut pictures);
        p.lines_stroke(b, s.seed, &s.pts, 0);
        if let Some((f, t)) = feel_of(s) {
            p.lines_feel(f, t);
        }
    }
    p.lines_commit();
    let got = p.layer_rgba(id);
    if got.len() != rgba.len() {
        return Some(false);
    }
    Some(got.chunks(4).zip(rgba.chunks(4)).all(|(a, b)| {
        a[3].abs_diff(b[3]) <= 2
            && ((a[3] < 16 && b[3] < 16) || (0..3).all(|k| a[k].abs_diff(b[k]) <= 2))
    }))
}

/// A drawing's line data split as the current app splits it: the strokes' part, and a plain
/// layer's base after it ("PPB1", a u32 length, the engine's packing of the pixels under the
/// strokes). None when it isn't line data.
pub fn split(bytes: &[u8]) -> Option<(Vec<LineStroke>, Option<&[u8]>)> {
    let strokes = krayumi_together::lines::decode_lines(bytes).ok()?;
    let head = 8 + u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let end = head
        + (4 - head % 4) % 4
        + strokes
            .iter()
            .flat_map(|s| std::iter::once(&s.pts).chain(s.clip.iter().map(|c| &c.pts)))
            .map(|p| p.len() / 6 * 6 * 4)
            .sum::<usize>();
    if bytes.len() < end + 8 || &bytes[end..end + 4] != b"PPB1" {
        return Some((strokes, None));
    }
    let n = u32::from_le_bytes(bytes[end + 4..end + 8].try_into().ok()?) as usize;
    let base = bytes.get(end + 8..end + 8 + n)?;
    Some((strokes, Some(base)))
}

/// Line data as the current app writes it: the strokes, and for a plain layer's drawing the
/// pixels under them after ("PPB1", u32 length, the engine's packing).
pub fn encode(strokes: &[LineStroke], base: Option<&[u8]>) -> Vec<u8> {
    let mut out = krayumi_together::lines::encode_lines(strokes);
    if let Some(b) = base {
        out.extend_from_slice(b"PPB1");
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}

/// A stroke's feel as it's kept (its twist added point by point as it's drawn).
pub fn feel_kept(f: &brush::Feel) -> krayumi_together::lines::StrokeFeel {
    use krayumi_together::lines::{StrokeFeel, StrokeMix};
    StrokeFeel {
        zoom: ((f.view_zoom as f64) * 1000.0).round() / 1000.0,
        twist: Vec::new(),
        mix: f.mix_to.map(|c| StrokeMix {
            to: {
                let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                format!("#{r:02x}{g:02x}{b:02x}")
            },
            pressure: f.mix_by_pressure as f64,
            tilt: f.mix_by_tilt as f64,
        }),
    }
}

/// A finished stroke's feel, its plain parts left out (no twist, zoom 1, no mix): None
/// when nothing's left.
pub fn plain_feel(s: &mut LineStroke) {
    if let Some(f) = s.feel.as_mut() {
        if f.twist.iter().all(|t| *t == 0.0) || f.twist.len() != s.pts.len() / 6 {
            f.twist.clear();
        }
        if f.zoom == 1.0 && f.twist.is_empty() && f.mix.is_none() {
            s.feel = None;
        }
    }
}

/// How a kept stroke is drawn again: its feel, and its twist at each point.
pub fn feel_of(s: &LineStroke) -> Option<(brush::Feel, Option<Vec<f32>>)> {
    let f = s.feel.as_ref()?;
    let mix_to = f.mix.as_ref().and_then(|m| {
        let c = crate::settings::parse_hex(&m.to)?;
        Some([c[0], c[1], c[2]])
    });
    let feel = brush::Feel {
        view_zoom: (f.zoom as f32).max(0.01),
        barrel: 0.0,
        mix_to,
        mix_by_pressure: f.mix.as_ref().map_or(0.0, |m| m.pressure as f32),
        mix_by_tilt: f.mix.as_ref().map_or(0.0, |m| m.tilt as f32),
    };
    Some((feel, (!f.twist.is_empty()).then(|| f.twist.clone())))
}
