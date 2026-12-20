//! The stroke log, as the current app keeps it (`strokes.ts`, `strokes.json` in the file):
//! every stroke painted (its brush, eraser or not, the layer and the drawing it showed, its
//! colour, size and opacity, a Clone stroke's offset, its points with their time), for the
//! drawn-live film and the grader. A stroke undone leaves the log; redone, it's back. Saving
//! adds the strokes painted here after the file's own.

use serde_json::{Value, json};

/// Notes this keeps in the painter's history are numbered from here (the timeline's are
/// small, the vector layers' from 0x4000_0000).
const NOTE_BASE: u32 = 0x2000_0000;

/// A stroke as the log keeps it (painter ids: the file's are given when saving).
#[derive(Debug, Clone, PartialEq)]
pub struct Logged {
    pub brush: String,
    pub eraser: bool,
    pub layer: u32,
    /// the drawing it was painted on (`None`: not noted, as in an old file)
    pub drawing: Option<u32>,
    pub color: String,
    pub size: f32,
    pub opacity: f32,
    /// a Clone stroke: copied from (dx, dy) away, healed, from all layers
    pub clone: Option<(f32, f32, bool, bool)>,
    /// x, y, pressure, ms since the session started
    pub points: Vec<(f32, f32, f32, f64)>,
}

#[derive(Debug, Default)]
pub struct StrokeLog {
    /// when the session started (points are timed from it)
    started: Option<std::time::Instant>,
    /// the stroke being painted
    pub current: Option<Logged>,
    /// the strokes painted here: each with its note and whether it's done (not undone)
    pub done: Vec<(Logged, u32, bool)>,
    next: u32,
}

impl StrokeLog {
    pub fn is_note(n: u32) -> bool {
        (NOTE_BASE..0x4000_0000).contains(&n)
    }

    /// A stroke begins (its points come with [`StrokeLog::point`]).
    pub fn begin(&mut self, s: Logged) {
        self.started.get_or_insert_with(std::time::Instant::now);
        self.current = Some(s);
    }

    /// A point of the stroke being painted.
    pub fn point(&mut self, x: f32, y: f32, p: f32) {
        let t = self
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1e3);
        if let Some(c) = &mut self.current {
            c.points.push((x, y, p, (t * 10.0).round() / 10.0));
        }
    }

    /// The stroke is done: its note (0: none; the painter's step gets it).
    pub fn end(&mut self) -> u32 {
        let Some(c) = self.current.take() else {
            return 0;
        };
        if c.points.is_empty() {
            return 0;
        }
        self.next += 1;
        let note = NOTE_BASE + self.next;
        self.done.push((c, note, true));
        note
    }

    /// Undo (`done` false) or redo of the step with `note`.
    pub fn set_done(&mut self, note: u32, done: bool) {
        for d in self.done.iter_mut().filter(|d| d.1 == note) {
            d.2 = done;
        }
    }

    /// A save wrote the strokes with these notes: the file has them now (strokes painted
    /// since, and those undone, stay for the next).
    pub fn saved(&mut self, notes: &[u32]) {
        self.done.retain(|d| !notes.contains(&d.1));
    }

    /// The strokes done, in order.
    pub fn strokes(&self) -> impl Iterator<Item = &Logged> {
        self.done.iter().filter(|d| d.2).map(|d| &d.0)
    }
}

/// A stroke as the current app's JSON has it (`layer`: the file's id).
pub fn to_json(s: &Logged, layer: u32) -> Value {
    let pts: Vec<Value> = s
        .points
        .iter()
        .map(|&(x, y, p, t)| json!({"x": x, "y": y, "pressure": p, "t": t}))
        .collect();
    let mut o = json!({
        "brushId": s.brush,
        "eraser": s.eraser,
        "layer": layer,
        "color": s.color,
        "size": s.size,
        "opacity": s.opacity,
        "points": pts,
    });
    // (not noted: left out, as the current app leaves `undefined` out)
    if let Some(d) = s.drawing {
        o["drawing"] = json!(d);
    }
    if let Some((dx, dy, heal, all)) = s.clone {
        o["clone"] = json!({"dx": dx, "dy": dy, "heal": heal, "all": all});
    }
    o
}

/// A stroke from the current app's JSON (`layer`, `drawing` as the file has them).
pub fn from_json(v: &Value) -> Option<Logged> {
    let pts = v["points"]
        .as_array()?
        .iter()
        .filter_map(|p| {
            Some((
                p["x"].as_f64()? as f32,
                p["y"].as_f64()? as f32,
                p["pressure"].as_f64().unwrap_or(0.5) as f32,
                p["t"].as_f64().unwrap_or(0.0),
            ))
        })
        .collect();
    Some(Logged {
        brush: v["brushId"].as_str()?.to_string(),
        eraser: v["eraser"].as_bool().unwrap_or(false),
        layer: v["layer"].as_u64().map_or(u32::MAX, |l| l as u32),
        drawing: v["drawing"].as_u64().map(|d| d as u32),
        color: v["color"].as_str().unwrap_or("#16161a").to_string(),
        size: v["size"].as_f64().unwrap_or(1.0) as f32,
        opacity: v["opacity"].as_f64().unwrap_or(1.0) as f32,
        clone: v.get("clone").filter(|c| c.is_object()).map(|c| {
            (
                c["dx"].as_f64().unwrap_or(0.0) as f32,
                c["dy"].as_f64().unwrap_or(0.0) as f32,
                c["heal"].as_bool().unwrap_or(false),
                c["all"].as_bool().unwrap_or(false),
            )
        }),
        points: pts,
    })
}

/// The file's log with `more` after it (a JSON array each).
pub fn appended(old: &[u8], more: &[Value]) -> Vec<u8> {
    if more.is_empty() {
        return old.to_vec();
    }
    let items: Vec<String> = more.iter().map(|v| v.to_string()).collect();
    let body = items.join(",");
    let t = std::str::from_utf8(old).unwrap_or("").trim_end();
    match t.strip_suffix(']') {
        Some(head) if head.trim_start().starts_with('[') => {
            let head = head.trim_end();
            let sep = if head.trim_start() == "[" { "" } else { "," };
            format!("{head}{sep}{body}]").into_bytes()
        }
        _ => format!("[{body}]").into_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke() -> Logged {
        Logged {
            brush: "deevad-2b-pencil".into(),
            eraser: false,
            layer: 3,
            drawing: Some(7),
            color: "#112233".into(),
            size: 1.5,
            opacity: 0.8,
            clone: None,
            points: vec![(1.0, 2.0, 0.5, 0.0), (3.0, 4.0, 0.6, 16.0)],
        }
    }

    #[test]
    fn kept_as_the_current_app_keeps_it_and_undone() {
        let mut log = StrokeLog::default();
        log.begin(stroke());
        let n = log.end();
        assert!(StrokeLog::is_note(n));
        assert_eq!(log.strokes().count(), 1);
        log.set_done(n, false);
        assert_eq!(log.strokes().count(), 0);
        log.set_done(n, true);
        let v = to_json(log.strokes().next().unwrap(), 9);
        assert_eq!(v["brushId"], "deevad-2b-pencil");
        assert_eq!(
            (v["layer"].as_u64(), v["drawing"].as_u64()),
            (Some(9), Some(7))
        );
        assert_eq!(v["points"][1]["t"], 16.0);
        let back = from_json(&v).unwrap();
        assert_eq!(
            back,
            Logged {
                layer: 9,
                ..stroke()
            }
        );
        // after the file's own
        assert_eq!(appended(b"[]", &[json!(1)]), b"[1]");
        assert_eq!(
            appended(b"[{\"a\":1}]\n", &[json!(2), json!(3)]),
            b"[{\"a\":1},2,3]"
        );
        assert_eq!(appended(b"", &[json!(1)]), b"[1]");
        assert_eq!(appended(b"[5]", &[]), b"[5]");
    }
}
