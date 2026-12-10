//! Timesheets (S23-T09): the open cut's exposure sheet out of the app and back in.
//!
//! - **XDTS** (the exchange digital timesheet Clip Studio, OpenToonz and TVPaint 12 read and
//!   write): a first line `exchangeDigitalTimeSheet Save Data`, then JSON. Each layer is a
//!   track of the cell field (field 0), named in the time table's header; a track lists the
//!   frames where something changes: a drawing's number, `SYMBOL_NULL_CELL` (nothing from
//!   here), or `SYMBOL_HYPHEN` / `SYMBOL_TICK_1` / `SYMBOL_TICK_2` (the drawing before goes
//!   on). Written back layer first (A is the back), as the sheets are read.
//! - **Import** sets the exposures of the layers whose names match a track's (case aside),
//!   by drawing number; a number the layer doesn't have yet becomes a new, empty drawing.
//!   One undo step.
//! - **PDF**: a printable sheet, A4, 72 frames a page: frame numbers, action and dialogue
//!   notes, a column a layer (a drawing's number where it starts, a line while it's held,
//!   × for a blank; keys circled, breakdowns boxed), the camera, and a memo box to write in.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::Engine;
use super::frames::{self, Cel, Mark, cuts};
use crate::state::State;

/// "Timesheet: xdts <path>", "Timesheet: pdf <path>", "Timesheet: import <path>".
pub const PREFIX: &str = "Timesheet: ";
/// Opens the Timesheets window.
pub const OPEN: &str = "Timesheets…";
pub const CLOSE: &str = "Timesheet close";

/// An XDTS file's first line.
pub const XDTS_HEAD: &str = "exchangeDigitalTimeSheet Save Data";
const NULL: &str = "SYMBOL_NULL_CELL";
const HYPHEN: &str = "SYMBOL_HYPHEN";

/// Frames on a page of the PDF, and layers side by side on one.
pub const ROWS: u32 = 72;
pub const LAYER_COLUMNS: usize = 8;

/// The Timesheets window ([`State::timesheet`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimesheetUi {
    pub open: bool,
    /// what the last export or import did, or why it couldn't
    pub note: String,
}

/// One layer's column: its name and its exposures from frame 0 (a static layer: one cel
/// as long as the cut), with each drawing's number on the layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    /// (drawing number, 0 for a blank; hold; mark)
    pub cels: Vec<(usize, u32, Mark)>,
}

/// The open cut's sheet, as the files write it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub project: String,
    pub scene: String,
    pub cut: String,
    pub fps: u32,
    pub frames: u32,
    /// bottom layer first
    pub columns: Vec<Column>,
    pub action: BTreeMap<u32, String>,
    pub dialogue: BTreeMap<u32, String>,
    /// the cut's camera, in words, and how it goes into the next cut
    pub camera: String,
    pub transition: Option<String>,
}

/// A layer's drawings numbered as XDTS files count them here: in the order they were made
/// (the timeline numbers them as they first show, which changes with the timing, so a
/// sheet read in twice would land differently).
pub fn made_order(t: &frames::Track) -> std::collections::HashMap<u32, usize> {
    let mut ds = t.drawings();
    ds.sort_unstable();
    ds.dedup();
    ds.into_iter()
        .filter(|d| *d != 0)
        .enumerate()
        .map(|(i, d)| (d, i + 1))
        .collect()
}

/// The open cut's sheet: its drawings numbered as the timeline shows them, or (`made`) in
/// the order they were made, as XDTS files have them ([`made_order`]).
pub fn sheet_of(s: &State, made: bool) -> Sheet {
    let frames = s.frames.max(1);
    let mut columns = Vec::new();
    for (i, t) in s.sheet.tracks.iter().enumerate().rev() {
        if t.layer == 0 {
            continue;
        }
        let Some(l) = s.layers.get(i) else { continue };
        if l.adjust {
            continue;
        }
        let numbers = if made {
            made_order(t)
        } else {
            t.drawing_numbers()
        };
        let num = |d: u32| {
            if d == 0 {
                0
            } else {
                numbers.get(&d).copied().unwrap_or(0)
            }
        };
        let cels = if t.kind == 'S' {
            match t.static_drawing() {
                0 => Vec::new(),
                d => vec![(num(d), frames, Mark::None)],
            }
        } else {
            t.cels
                .iter()
                .map(|c| (num(c.drawing), c.hold, c.mark))
                .collect()
        };
        columns.push(Column {
            name: l.name.clone(),
            cels,
        });
    }
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    let cut = s.cuts.open_cut();
    let cam = cuts::camera_of(s, si, ci);
    let camera = if cut.camera.is_none() {
        "Whole canvas".to_string()
    } else {
        format!(
            "{}×{} at {}, {}",
            cam.w.round(),
            cam.h.round(),
            cam.x.round(),
            cam.y.round()
        )
    };
    let more = si < s.cuts.scenes.len() && ci + 1 < s.cuts.open_scene().cuts.len();
    let transition = more
        .then(|| cuts::transition_of(s, si, ci))
        .flatten()
        .and_then(|(k, _)| cuts::TRANSITIONS.iter().find(|t| t.0 == k))
        .map(|t| t.1.to_string());
    Sheet {
        project: s.project.name.clone(),
        scene: s.cuts.open_scene().name.clone(),
        cut: cut.name.clone(),
        fps: s.fps.max(1),
        frames,
        columns,
        action: cut.action.clone(),
        dialogue: cut.dialogue.clone(),
        camera,
        transition,
    }
}

// ---- XDTS ----

/// The sheet as an XDTS file.
pub fn xdts(sh: &Sheet) -> String {
    let mut tracks = Vec::new();
    for (no, c) in sh.columns.iter().enumerate() {
        let mut frames = Vec::new();
        let mut at = 0u32;
        let mut last: Option<usize> = None;
        for &(n, hold, _) in &c.cels {
            if at >= sh.frames {
                break;
            }
            let v = if n == 0 {
                NULL.to_string()
            } else {
                n.to_string()
            };
            // (the same drawing again straight after: still a new exposure, written again)
            if last != Some(n) || n != 0 {
                frames.push(json!({"frame": at, "data": [{"id": 0, "values": [v]}]}));
            }
            last = Some(n);
            at += hold;
        }
        // (where the layer's exposures end before the cut does: nothing from there)
        if at < sh.frames && last.is_some_and(|n| n != 0) {
            frames.push(json!({"frame": at, "data": [{"id": 0, "values": [NULL]}]}));
        }
        tracks.push(json!({"trackNo": no, "frames": frames}));
    }
    let names: Vec<&str> = sh.columns.iter().map(|c| c.name.as_str()).collect();
    let doc = json!({
        "header": {"scene": sh.scene, "cut": sh.cut},
        "timeTables": [{
            "name": sh.cut,
            "duration": sh.frames,
            "timeTableHeaders": [{"fieldId": 0, "names": names}],
            "fields": [{"fieldId": 0, "tracks": tracks}],
        }],
        "version": 5,
    });
    format!("{XDTS_HEAD}\n{doc}\n")
}

/// What an XDTS track says on a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// a drawing, by its number on the layer
    Drawing(usize),
    /// nothing from here
    Blank,
    /// the drawing before goes on
    Same,
}

/// An XDTS file read: its length and each named track's entries (frame → what), in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub duration: u32,
    pub tracks: Vec<(String, Vec<(u32, Entry)>)>,
}

/// Reads an XDTS file's first time table (its cell field).
pub fn read_xdts(text: &str) -> Result<Read, String> {
    let text = text.trim_start_matches('\u{feff}');
    let (head, body) = text.split_once('\n').unwrap_or((text, ""));
    if head.trim() != XDTS_HEAD {
        return Err("not an XDTS timesheet (its first line isn't the XDTS one)".into());
    }
    let v: Value = serde_json::from_str(body).map_err(|e| format!("a damaged XDTS file: {e}"))?;
    let table = v
        .get("timeTables")
        .and_then(Value::as_array)
        .and_then(|t| t.first())
        .ok_or("the XDTS file has no time table")?;
    let duration = table.get("duration").and_then(Value::as_u64).unwrap_or(0) as u32;
    let names: Vec<String> = table
        .get("timeTableHeaders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|h| h.get("fieldId").and_then(Value::as_u64) == Some(0))
        .and_then(|h| h.get("names"))
        .and_then(Value::as_array)
        .map(|n| {
            n.iter()
                .map(|x| x.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    let field = table
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|f| f.get("fieldId").and_then(Value::as_u64) == Some(0));
    let mut tracks = Vec::new();
    for t in field
        .and_then(|f| f.get("tracks"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let no = t.get("trackNo").and_then(Value::as_u64).unwrap_or(0) as usize;
        let name = names.get(no).cloned().unwrap_or_default();
        let mut entries = Vec::new();
        for fr in t
            .get("frames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(at) = fr.get("frame").and_then(Value::as_u64) else {
                continue;
            };
            let value = fr
                .get("data")
                .and_then(Value::as_array)
                .and_then(|d| d.first())
                .and_then(|d| d.get("values"))
                .and_then(Value::as_array)
                .and_then(|v| v.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            entries.push((at as u32, entry_of(value)));
        }
        entries.sort_by_key(|e| e.0);
        tracks.push((name, entries));
    }
    let duration = if duration == 0 {
        tracks
            .iter()
            .flat_map(|t| t.1.last().map(|e| e.0 + 1))
            .max()
            .unwrap_or(1)
    } else {
        duration
    };
    Ok(Read { duration, tracks })
}

fn entry_of(v: &str) -> Entry {
    match v.trim() {
        // (an empty cell, as OpenToonz reads one with no value)
        NULL | "" | "0" => Entry::Blank,
        HYPHEN => Entry::Same,
        _ if v.starts_with("SYMBOL_") => Entry::Same,
        _ => {
            // (a name like "A12" or "12a": its number)
            let digits: String = v
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            match digits.parse::<usize>() {
                Ok(n) if n > 0 => Entry::Drawing(n),
                _ => Entry::Same,
            }
        }
    }
}

/// A track's entries as exposures over `duration` frames: (drawing number, 0 blank; hold).
/// Nothing after its last drawing's run is kept as a blank.
pub fn exposures(entries: &[(u32, Entry)], duration: u32) -> Vec<(usize, u32)> {
    let mut out: Vec<(usize, u32)> = Vec::new();
    let mut now: usize = 0;
    let mut from = 0u32;
    let push = |n: usize, a: u32, b: u32, out: &mut Vec<(usize, u32)>| {
        if b > a {
            match out.last_mut() {
                // (a blank after a blank: one)
                Some(l) if l.0 == 0 && n == 0 => l.1 += b - a,
                _ => out.push((n, b - a)),
            }
        }
    };
    for (at, e) in entries {
        let at = (*at).min(duration);
        let next = match e {
            Entry::Drawing(n) => *n,
            Entry::Blank => 0,
            Entry::Same => continue,
        };
        push(now, from, at, &mut out);
        now = next;
        from = at;
    }
    push(now, from, duration, &mut out);
    while out.last().is_some_and(|l| l.0 == 0) {
        out.pop();
    }
    out
}

/// Sets the open cut's layers' exposures from an XDTS file read: those named as a track.
/// The layers set, by name, and the track names no layer has.
pub fn import(e: &mut Engine, s: &mut State, r: &Read) -> (Vec<String>, Vec<String>) {
    let mut set = Vec::new();
    let mut missing = Vec::new();
    let mut done: Vec<usize> = Vec::new();
    for (name, entries) in &r.tracks {
        let key = name.trim().to_lowercase();
        let Some(li) = s
            .layers
            .iter()
            .position(|l| l.name.trim().to_lowercase() == key && !l.adjust)
        else {
            if !name.trim().is_empty() {
                missing.push(name.clone());
            }
            continue;
        };
        // (a second track of the same name: the first one's timing stays)
        if done.contains(&li) {
            continue;
        }
        done.push(li);
        let Some(t) = s.sheet.tracks.get(li) else {
            continue;
        };
        let numbers = made_order(t);
        let mut by_number: BTreeMap<usize, u32> = numbers.iter().map(|(d, n)| (*n, *d)).collect();
        let kind = t.kind;
        let ex = exposures(entries, r.duration);
        // a number the layer hasn't got yet: a new, empty drawing (each once)
        for (n, _) in &ex {
            if *n != 0 && !by_number.contains_key(n) {
                let d = e.painter.new_drawing();
                if d != 0 {
                    e.frames.mark(d);
                    by_number.insert(*n, d);
                }
            }
        }
        let t = &mut s.sheet.tracks[li];
        if kind == 'S' {
            if let Some(d) = ex
                .iter()
                .find(|x| x.0 != 0)
                .and_then(|x| by_number.get(&x.0))
            {
                t.set_static_drawing(*d);
            }
        } else {
            let marks: BTreeMap<u32, Mark> = t.cels.iter().map(|c| (c.drawing, c.mark)).collect();
            t.cels = ex
                .iter()
                .flat_map(|&(n, hold)| {
                    let d = if n == 0 { 0 } else { by_number[&n] };
                    // (holds past a cel's longest split)
                    let mut left = hold;
                    let mut v = Vec::new();
                    while left > 0 {
                        let h = left.min(frames::Track::HOLD_MAX);
                        let m = if v.is_empty() {
                            marks.get(&d).copied().unwrap_or(Mark::None)
                        } else {
                            Mark::None
                        };
                        v.push(Cel::new(d, h, m));
                        left -= h;
                    }
                    v
                })
                .collect();
        }
        set.push(s.layers[li].name.clone());
    }
    if !set.is_empty() {
        frames::derive(s);
        s.frame = s.frame.min(s.frames.saturating_sub(1));
    }
    (set, missing)
}

// ---- the printed sheet ----

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// At most `n` characters (… when cut).
fn fit(t: &str, n: usize) -> String {
    let t = t.replace('\n', " ");
    if t.chars().count() <= n {
        t
    } else {
        format!(
            "{}…",
            t.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}

/// How many pages the printed sheet takes: frame pages × layer groups.
pub fn page_count(sh: &Sheet) -> usize {
    let rows = sh.frames.div_ceil(ROWS).max(1) as usize;
    let groups = sh.columns.len().div_ceil(LAYER_COLUMNS).max(1);
    rows * groups
}

/// Page `p` of the printed sheet, as SVG (A4, in millimetres).
pub fn page_svg(sh: &Sheet, p: usize) -> String {
    let groups = sh.columns.len().div_ceil(LAYER_COLUMNS).max(1);
    let (rp, gp) = (p / groups, p % groups);
    let first = rp as u32 * ROWS;
    let cols: Vec<&Column> = sh
        .columns
        .iter()
        .skip(gp * LAYER_COLUMNS)
        .take(LAYER_COLUMNS)
        .collect();
    let total = page_count(sh);
    let mut o = String::new();
    o.push_str(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 210 297\" width=\"210mm\" height=\"297mm\">\
         <rect width=\"210\" height=\"297\" fill=\"#ffffff\"/>\
         <g font-family=\"sans-serif\" fill=\"#16161a\">",
    );
    // the header and the memo box
    let secs = format!(
        "{} frames ({}+{}) at {} fps",
        sh.frames,
        sh.frames / sh.fps,
        sh.frames % sh.fps,
        sh.fps
    );
    o.push_str(&format!(
        "<text x=\"10\" y=\"15\" font-size=\"6\" font-weight=\"700\">{}</text>\
         <text x=\"10\" y=\"21\" font-size=\"3.4\">Scene: {} · Cut: {}</text>\
         <text x=\"10\" y=\"26\" font-size=\"3.4\">{}</text>\
         <text x=\"200\" y=\"292\" font-size=\"2.8\" text-anchor=\"end\">Sheet {} of {} · Krayumi</text>",
        esc(&fit(if sh.project.is_empty() { "Timesheet" } else { &sh.project }, 40)),
        esc(&fit(&sh.scene, 30)),
        esc(&fit(&sh.cut, 30)),
        esc(&secs),
        p + 1,
        total
    ));
    o.push_str(
        "<rect x=\"120\" y=\"9\" width=\"80\" height=\"20\" fill=\"none\" stroke=\"#16161a\" stroke-width=\"0.3\"/>\
         <text x=\"122\" y=\"13\" font-size=\"2.8\" font-weight=\"700\">Memo</text>",
    );
    // the columns: frame, action, dialogue, layers, camera
    let (top, row_h) = (40.0f64, 247.0 / ROWS as f64);
    let lw = if cols.is_empty() {
        0.0
    } else {
        (90.0 / cols.len() as f64).min(18.0)
    };
    let mut xs = vec![
        (10.0, 8.0, "Frame".to_string()),
        (18.0, 40.0, "Action".into()),
        (58.0, 30.0, "Dialogue".into()),
    ];
    let mut x = 88.0;
    for c in &cols {
        xs.push((x, lw, c.name.clone()));
        x += lw;
    }
    let cam_x = x;
    xs.push((cam_x, 200.0 - cam_x, "Camera".into()));
    for (x, w, name) in &xs {
        o.push_str(&format!(
            "<rect x=\"{x:.2}\" y=\"33\" width=\"{w:.2}\" height=\"7\" fill=\"#efece6\" stroke=\"#16161a\" stroke-width=\"0.3\"/>"
        ));
        // (a long name on two lines, smaller)
        let n = ((w / 1.45) as usize).max(4);
        let chars: Vec<char> = name.chars().collect();
        let lines: Vec<String> = if chars.len() <= n {
            vec![name.clone()]
        } else {
            vec![
                chars[..n].iter().collect(),
                fit(&chars[n..].iter().collect::<String>(), n),
            ]
        };
        let (size, ys) = if lines.len() == 1 {
            (2.6, vec![37.6])
        } else {
            (2.1, vec![36.0, 38.8])
        };
        for (l, y) in lines.iter().zip(ys) {
            o.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{y}\" font-size=\"{size}\" font-weight=\"700\" text-anchor=\"middle\">{}</text>",
                x + w / 2.0,
                esc(l)
            ));
        }
    }
    let rows = ROWS.min(sh.frames.saturating_sub(first));
    for r in 0..ROWS {
        let f = first + r;
        let y = top + r as f64 * row_h;
        let (w, colour) = if f.is_multiple_of(sh.fps) {
            (0.45, "#16161a")
        } else if f.is_multiple_of(6) {
            (0.25, "#8c8b92")
        } else {
            (0.12, "#c9c6bf")
        };
        o.push_str(&format!(
            "<line x1=\"10\" y1=\"{y:.2}\" x2=\"200\" y2=\"{y:.2}\" stroke=\"{colour}\" stroke-width=\"{w}\"/>"
        ));
        if r < rows {
            o.push_str(&format!(
                "<text x=\"16.5\" y=\"{:.2}\" font-size=\"2.3\" text-anchor=\"end\" fill=\"#555\">{}</text>",
                y + row_h - 0.8,
                f + 1
            ));
            for (map, x, n) in [(&sh.action, 19.0, 26), (&sh.dialogue, 59.0, 19)] {
                if let Some(t) = map.get(&f) {
                    o.push_str(&format!(
                        "<text x=\"{x}\" y=\"{:.2}\" font-size=\"2.3\">{}</text>",
                        y + row_h - 0.8,
                        esc(&fit(t, n))
                    ));
                }
            }
        }
    }
    let bottom = top + ROWS as f64 * row_h;
    for (x, ..) in xs.iter().skip(1) {
        o.push_str(&format!(
            "<line x1=\"{x:.2}\" y1=\"{top}\" x2=\"{x:.2}\" y2=\"{bottom:.2}\" stroke=\"#16161a\" stroke-width=\"0.3\"/>"
        ));
    }
    o.push_str(&format!(
        "<rect x=\"10\" y=\"{top}\" width=\"190\" height=\"{:.2}\" fill=\"none\" stroke=\"#16161a\" stroke-width=\"0.4\"/>",
        bottom - top
    ));
    // each layer's exposures on this page
    for (k, c) in cols.iter().enumerate() {
        let cx = 88.0 + k as f64 * lw + lw / 2.0;
        let mut at = 0u32;
        for &(n, hold, mark) in &c.cels {
            let (a, b) = (at, (at + hold).min(sh.frames));
            at += hold;
            if b <= first || a >= first + ROWS {
                continue;
            }
            let ra = a.max(first) - first;
            let rb = b.min(first + ROWS) - first;
            let y0 = top + ra as f64 * row_h;
            let starts_here = a >= first;
            if starts_here {
                let ty = y0 + row_h - 0.8;
                if n == 0 {
                    o.push_str(&format!(
                        "<text x=\"{cx:.2}\" y=\"{ty:.2}\" font-size=\"2.6\" text-anchor=\"middle\">×</text>"
                    ));
                } else {
                    o.push_str(&format!(
                        "<text x=\"{cx:.2}\" y=\"{ty:.2}\" font-size=\"2.6\" font-weight=\"700\" text-anchor=\"middle\">{n}</text>"
                    ));
                    let my = y0 + row_h / 2.0;
                    match mark {
                        Mark::Key => o.push_str(&format!(
                            "<circle cx=\"{cx:.2}\" cy=\"{my:.2}\" r=\"{:.2}\" fill=\"none\" stroke=\"#e8492f\" stroke-width=\"0.3\"/>",
                            row_h * 0.62
                        )),
                        Mark::Breakdown => o.push_str(&format!(
                            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#3d6bff\" stroke-width=\"0.3\"/>",
                            cx - row_h * 0.6,
                            y0 + 0.2,
                            row_h * 1.2,
                            row_h - 0.4
                        )),
                        _ => {}
                    }
                }
            }
            // held: a line down the column (a blank's is left empty)
            let from_row = if starts_here { ra + 1 } else { ra };
            if n != 0 && rb > from_row {
                o.push_str(&format!(
                    "<line x1=\"{cx:.2}\" y1=\"{:.2}\" x2=\"{cx:.2}\" y2=\"{:.2}\" stroke=\"#16161a\" stroke-width=\"0.3\"/>",
                    top + from_row as f64 * row_h + 0.4,
                    top + rb as f64 * row_h - 0.4
                ));
            }
        }
    }
    // the camera: its frame on the cut's first frame, the transition on its last
    if first == 0 {
        o.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"2.2\">{}</text>",
            cam_x + 1.0,
            top + row_h - 0.8,
            esc(&fit(&sh.camera, ((200.0 - cam_x) / 1.3) as usize))
        ));
    }
    let last = sh.frames - 1;
    if let Some(t) = &sh.transition
        && last >= first
        && last < first + ROWS
    {
        o.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"2.2\" fill=\"#7a5cff\">→ {}</text>",
            cam_x + 1.0,
            top + (last - first) as f64 * row_h + row_h - 0.8,
            esc(t)
        ));
    }
    o.push_str("</g></svg>");
    o
}

/// The printed sheet as a PDF (A4; each page drawn at 150 pixels an inch).
pub fn pdf(sh: &Sheet) -> Result<Vec<u8>, String> {
    let (w, h) = (1240u32, 1754u32);
    let mut doc = krayumi_export::PdfPages::new(w, h, colour::Space::Srgb)
        .on_paper(krayumi_export::A4_POINTS);
    for p in 0..page_count(sh) {
        let px = drills::render::rasterize(&page_svg(sh, p), w, h)
            .ok_or("a page of the timesheet couldn't be drawn")?;
        doc.add(&px);
    }
    Ok(doc.finish(&[
        (
            "Title".into(),
            format!("{} — {} timesheet", sh.scene, sh.cut),
        ),
        ("Creator".into(), "Krayumi".into()),
    ]))
}

// ---- the actions ----

/// Carries out "Timesheet: …" and the window's opening and closing.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.timesheet = TimesheetUi {
            open: true,
            note: String::new(),
        };
        return true;
    }
    if name == CLOSE {
        s.timesheet.open = false;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (what, path) = rest.split_once(' ').unwrap_or((rest, ""));
    let path = Path::new(path.trim());
    s.timesheet.note = match what {
        "xdts" | "pdf" => {
            let sh = sheet_of(s, what == "xdts");
            let bytes = if what == "xdts" {
                Ok(xdts(&sh).into_bytes())
            } else {
                pdf(&sh)
            };
            match bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string())) {
                Ok(()) => format!(
                    "Saved {} ({} layer{}, {} frames).",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into()),
                    sh.columns.len(),
                    if sh.columns.len() == 1 { "" } else { "s" },
                    sh.frames
                ),
                Err(e) => format!("Couldn't save the timesheet: {e}"),
            }
        }
        "import" => {
            let read = std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|b| read_xdts(&String::from_utf8_lossy(&b)));
            match read {
                Err(e) => format!("Couldn't read it: {e}"),
                Ok(r) => {
                    let (set, missing) = import(e, s, &r);
                    if set.is_empty() {
                        format!(
                            "No layer here is named as the sheet's tracks ({}). Rename a layer to match and import again.",
                            fit(&missing.join(", "), 80)
                        )
                    } else if missing.is_empty() {
                        format!("Timing set on {}.", set.join(", "))
                    } else {
                        format!(
                            "Timing set on {}. No layer named {}.",
                            set.join(", "),
                            fit(&missing.join(", "), 80)
                        )
                    }
                }
            }
        }
        _ => return false,
    };
    s.timesheet.open = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Sheet {
        Sheet {
            project: "Ember".into(),
            scene: "Scene 1".into(),
            cut: "Cut 2".into(),
            fps: 24,
            frames: 30,
            columns: vec![
                Column {
                    name: "Background".into(),
                    cels: vec![(1, 30, Mark::None)],
                },
                Column {
                    name: "Clean".into(),
                    cels: vec![
                        (1, 6, Mark::Key),
                        (2, 6, Mark::None),
                        (0, 4, Mark::None),
                        (2, 2, Mark::None),
                        (3, 6, Mark::Breakdown),
                    ],
                },
            ],
            action: [(0, "She turns".to_string())].into(),
            dialogue: [(6, "Hello".to_string())].into(),
            camera: "Whole canvas".into(),
            transition: Some("Dissolve".into()),
        }
    }

    #[test]
    fn xdts_round_trips_the_exposures() {
        let sh = sheet();
        let text = xdts(&sh);
        assert!(text.starts_with("exchangeDigitalTimeSheet Save Data\n"));
        let r = read_xdts(&text).unwrap();
        assert_eq!(r.duration, 30);
        assert_eq!(r.tracks[1].0, "Clean");
        assert_eq!(
            exposures(&r.tracks[1].1, r.duration),
            vec![(1, 6), (2, 6), (0, 4), (2, 2), (3, 6)]
        );
        // the layer ends before the cut: nothing written after
        assert_eq!(exposures(&r.tracks[0].1, r.duration), vec![(1, 30)]);
        let v: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
        assert_eq!(v["version"], 5);
        assert_eq!(
            v["timeTables"][0]["timeTableHeaders"][0]["names"][1],
            "Clean"
        );
    }

    /// The shape Clip Studio writes: hyphens and ticks carry the drawing on, a null ends it,
    /// names with letters keep their number.
    #[test]
    fn a_clip_studio_sheet_reads() {
        let text = r#"exchangeDigitalTimeSheet Save Data
{"fields":null,"header":{"cut":"1","scene":"1"},"timeTables":[{"duration":24,"fields":[{"fieldId":0,"tracks":[{"frames":[{"data":[{"id":0,"values":["1"]}],"frame":0},{"data":[{"id":0,"values":["SYMBOL_HYPHEN"]}],"frame":2},{"data":[{"id":0,"values":["2"]}],"frame":4},{"data":[{"id":0,"values":["SYMBOL_TICK_1"]}],"frame":6},{"data":[{"id":0,"values":["A3"]}],"frame":8},{"data":[{"id":0,"values":["SYMBOL_NULL_CELL"]}],"frame":20}],"trackNo":0},{"frames":[{"data":[{"id":0,"values":["1"]}],"frame":0}],"trackNo":1}]},{"fieldId":5,"tracks":[]}],"name":"1","timeTableHeaders":[{"fieldId":0,"names":["Clean","BG"]}]}],"version":5}"#;
        let r = read_xdts(text).unwrap();
        assert_eq!(r.duration, 24);
        assert_eq!(r.tracks.len(), 2);
        assert_eq!(
            exposures(&r.tracks[0].1, r.duration),
            vec![(1, 4), (2, 4), (3, 12)]
        );
        assert_eq!(exposures(&r.tracks[1].1, r.duration), vec![(1, 24)]);
        assert!(read_xdts("{}").is_err());
        // an empty cell (no value, or 0) mid-track is a blank, as OpenToonz reads it
        let text = r#"exchangeDigitalTimeSheet Save Data
{"timeTables":[{"duration":10,"fields":[{"fieldId":0,"tracks":[{"frames":[{"data":[{"id":0,"values":["1"]}],"frame":0},{"data":[{"id":0,"values":[]}],"frame":3},{"data":[{"id":0,"values":["2"]}],"frame":5},{"data":[{"id":0,"values":["0"]}],"frame":8}],"trackNo":0}]}],"timeTableHeaders":[{"fieldId":0,"names":["A"]}]}]}"#;
        let r = read_xdts(text).unwrap();
        assert_eq!(exposures(&r.tracks[0].1, 10), vec![(1, 3), (0, 2), (2, 3)]);
    }

    #[test]
    fn the_printed_sheet_has_its_pages_and_writes_a_pdf() {
        let mut sh = sheet();
        assert_eq!(page_count(&sh), 1);
        let svg = page_svg(&sh, 0);
        for t in [
            "Clean",
            "Background",
            "She turns",
            "Hello",
            "→ Dissolve",
            "Memo",
        ] {
            assert!(svg.contains(t), "{t}");
        }
        sh.frames = 150;
        sh.columns = (0..10)
            .map(|i| Column {
                name: format!("L{i}"),
                cels: vec![(1, 150, Mark::None)],
            })
            .collect();
        // three pages of frames, two of layers
        assert_eq!(page_count(&sh), 6);
        assert!(page_svg(&sh, 1).contains("L8"));
        assert!(page_svg(&sh, 5).contains("L9"));
        let pdf = pdf(&sheet()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(String::from_utf8_lossy(&pdf).contains("/MediaBox [0 0 595.28 841.89]"));
    }

    /// Done when: an XDTS from Clip Studio sets the timing of the layer named as its track
    /// (a number the layer lacks: a new drawing), in one undo step; the cut's own sheet
    /// exported and read back is the same timing.
    #[test]
    fn importing_sets_a_named_layers_timing_in_one_step() {
        use crate::state::Action;
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(256, 128);
        e.tick(&mut s, Instant::now());
        let li = s.layers.iter().position(|l| l.name == "Clean").unwrap();
        let before = s.sheet.tracks[li].cels.clone();
        let id_of: BTreeMap<usize, u32> = made_order(&s.sheet.tracks[li])
            .into_iter()
            .map(|(d, n)| (n, d))
            .collect();
        let text = xdts(&Sheet {
            columns: vec![Column {
                name: "clean".into(),
                cels: vec![
                    (2, 3, Mark::None),
                    (0, 2, Mark::None),
                    (1, 5, Mark::None),
                    (40, 2, Mark::None),
                ],
            }],
            frames: 12,
            ..sheet()
        });
        let r = read_xdts(&text).unwrap();
        let (set, missing) = import(&mut e, &mut s, &r);
        e.tick(&mut s, Instant::now());
        assert_eq!(set, vec!["Clean".to_string()]);
        assert!(missing.is_empty());
        // (by the numbers the layer had: its drawings are numbered as they first show, so
        // they renumber once the timing changes)
        let t = &s.sheet.tracks[li];
        let got: Vec<(u32, u32)> = t.cels.iter().map(|c| (c.drawing, c.hold)).collect();
        assert_eq!(got[..3], [(id_of[&2], 3), (0, 2), (id_of[&1], 5)]);
        assert_eq!(got[3].1, 2);
        assert!(
            !id_of.values().any(|d| *d == got[3].0),
            "a new drawing for 40"
        );
        // back out, the same
        let again = read_xdts(&xdts(&sheet_of(&s, true))).unwrap();
        let clean = again.tracks.iter().find(|t| t.0 == "Clean").unwrap();
        assert_eq!(
            exposures(&clean.1, again.duration)
                .iter()
                .map(|x| x.1)
                .collect::<Vec<_>>(),
            vec![3, 2, 5, 2]
        );
        // the same sheet again: the same timing (numbers count the drawings as made)
        let once = s.sheet.tracks[li].cels.clone();
        import(&mut e, &mut s, &r);
        e.tick(&mut s, Instant::now());
        // (the drawings it had, the same; a number it lacked: a new empty drawing again)
        let now = &s.sheet.tracks[li].cels;
        assert_eq!(now[..3], once[..3], "importing twice lands the same");
        assert_eq!(now[3].hold, once[3].hold);
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(s.sheet.tracks[li].cels, before, "one undo step each");
    }
}
