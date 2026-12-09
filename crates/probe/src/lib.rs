//! Krayumi's debugging recorder (the "devtools"): every stroke with its points, every action,
//! and where each frame's time goes, step by step; frames that run long and the app freezing
//! are written down with what it was doing at the time.
//!
//! It is built only into local builds: the `on` feature (set by `krayumi-native`'s
//! `devtools` feature). Without it, everything here is an empty function the compiler
//! removes, so release builds carry none of it.
//!
//! The calls are the same either way:
//! ```ignore
//! let _s = krayumi_probe::span("engine.tick");          // timed until dropped
//! krayumi_probe::event("action", || format!("{a:?}")); // the text is made only when on
//! ```

#[cfg(feature = "on")]
mod on;
#[cfg(feature = "on")]
pub use on::*;

#[cfg(not(feature = "on"))]
mod off;
#[cfg(not(feature = "on"))]
pub use off::*;

/// Whether the recorder is built in (a local build with devtools).
pub const BUILT_IN: bool = cfg!(feature = "on");

/// What the overlay shows: the recent frames and what was slow.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// the last frames' work, ms (oldest first)
    pub frames: Vec<f32>,
    /// the slowest recent frame: its time and its slowest steps (name, ms)
    pub worst: Option<(f32, Vec<(&'static str, f32)>)>,
    /// the stroke being drawn or the last one: brush, points, slowest point ms, mean ms
    pub stroke: Option<StrokeStats>,
    /// frames over the slow line, and freezes, since starting
    pub slow_frames: u64,
    pub freezes: u64,
    /// the longest freeze, ms, and what it was in
    pub longest_freeze: Option<(f32, String)>,
    /// where the logs go
    pub folder: String,
    /// recording (it can be paused from the overlay)
    pub recording: bool,
}

#[derive(Debug, Clone, Default)]
pub struct StrokeStats {
    pub brush: String,
    pub points: usize,
    pub worst_ms: f32,
    pub mean_ms: f32,
    pub live: bool,
    /// the stroke's own file, for replaying it
    pub file: Option<String>,
}

/// One recorded stroke, as written to `strokes/stroke-<n>.json` and read back for replays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recorded {
    pub brush: String,
    pub tool: String,
    pub size: f32,
    pub opacity: f32,
    pub canvas: (u32, u32),
    /// the colour (sRGB 0–1), on a line layer, QuickShape's hold (ms)
    pub colour: [f32; 3],
    pub line_layer: bool,
    pub shape_hold_ms: u32,
    /// x, y, pressure, tilt x, tilt y, ms from the stroke's first point
    pub points: Vec<[f32; 6]>,
}

impl Recorded {
    /// As JSON (no serde: the probe crate has no dependencies).
    pub fn to_json(&self, extra: &str) -> String {
        let pts: Vec<String> = self
            .points
            .iter()
            .map(|p| {
                format!(
                    "[{:.2},{:.2},{:.4},{:.3},{:.3},{}]",
                    p[0], p[1], p[2], p[3], p[4], p[5] as u32
                )
            })
            .collect();
        format!(
            "{{\"brush\":{},\"tool\":{},\"size\":{},\"opacity\":{},\"canvas\":[{},{}],\"colour\":[{:.4},{:.4},{:.4}],\"lineLayer\":{},\"shapeHoldMs\":{},{}\"points\":[{}]}}\n",
            quote(&self.brush),
            quote(&self.tool),
            self.size,
            self.opacity,
            self.canvas.0,
            self.canvas.1,
            self.colour[0],
            self.colour[1],
            self.colour[2],
            self.line_layer,
            self.shape_hold_ms,
            extra,
            pts.join(",")
        )
    }
}

/// A JSON string.
pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
