//! Storyboard pages (S23-T10): the open scene's cuts as panels, each its first frame (the
//! storyboard stage's layers when the project has some), its action and dialogue notes,
//! its length and a camera move drawn as arrows; printed as a PDF, 3 or 6 panels a page,
//! landscape or portrait. The same panels play as the animatic (the whole scene playing).
//!
//! A panel's notes are its cut's exposure-sheet notes: the panel edits the one on the cut's
//! first frame and lists the others, so a note changed in either shows in both.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use super::Engine;
use super::export::worker;
use super::frames::{self, cuts};
use crate::state::{Action, State};

/// "Board: note <scene> <cut> action|dialogue <text>", "Board: camera <scene> <cut> <move>",
/// "Board: pdf <path>", "Board: play".
pub const PREFIX: &str = "Board: ";
/// Opens the Storyboard window.
pub const OPEN: &str = "Storyboard…";
pub const CLOSE: &str = "Board close";

/// The camera moves a panel can show: id (in the file), name, arrows.
pub const MOVES: [(&str, &str); 7] = [
    ("", "Still"),
    ("pan-left", "Pan left"),
    ("pan-right", "Pan right"),
    ("pan-up", "Tilt up"),
    ("pan-down", "Tilt down"),
    ("zoom-in", "Push in"),
    ("zoom-out", "Pull out"),
];

/// The panel pictures' size in the window (px).
pub const THUMB: (u32, u32) = (320, 180);

/// The Storyboard window ([`State::storyboard`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardUi {
    pub open: bool,
    /// the first panel shown (the window shows a page of six)
    pub first: usize,
    /// the PDF: 6 panels a page (else 3), portrait (else landscape)
    pub six: bool,
    pub portrait: bool,
    /// what the last export did, or why it couldn't
    pub note: String,
    /// the notes as typed, not put in yet: (cut, "action"/"dialogue") → text
    pub drafts: BTreeMap<(usize, &'static str), String>,
    /// each cut's picture (straight RGBA8, [`THUMB`]), made by the engine while it's open,
    /// and the scene's edit count they're of
    pub pics: Vec<Arc<Vec<u8>>>,
    pub pics_of: Option<(usize, u64)>,
    /// what each picture is of (its first frame's drawings and its camera)
    pub sigs: Vec<u64>,
}

/// One panel, as the window and the PDF show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub cut: usize,
    pub name: String,
    pub frames: u32,
    /// the note on the first frame, then the others ("frame: text")
    pub action: String,
    pub action_more: Vec<String>,
    pub dialogue: String,
    pub dialogue_more: Vec<String>,
    pub camera_move: String,
    /// the camera's shape, width over height
    pub aspect: f64,
}

/// The open scene's panels.
pub fn panels(s: &State) -> Vec<Panel> {
    let si = s.cuts.scene;
    let Some(sc) = s.cuts.scenes.get(si) else {
        return Vec::new();
    };
    sc.cuts
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            let first = |m: &BTreeMap<u32, String>| m.get(&0).cloned().unwrap_or_default();
            let more = |m: &BTreeMap<u32, String>| -> Vec<String> {
                m.iter()
                    .filter(|(f, _)| **f != 0)
                    .map(|(f, t)| format!("{}: {t}", f + 1))
                    .collect()
            };
            let cam = cuts::camera_of(s, si, ci);
            Panel {
                cut: ci,
                name: c.name.clone(),
                frames: cuts::len_of(s, si, ci),
                action: first(&c.action),
                action_more: more(&c.action),
                dialogue: first(&c.dialogue),
                dialogue_more: more(&c.dialogue),
                camera_move: c.camera_move.clone().unwrap_or_default(),
                aspect: (cam.w / cam.h.max(1.0)).clamp(0.2, 5.0),
            }
        })
        .collect()
}

/// A length as "2.0 s · 48 f".
pub fn length_words(frames: u32, fps: u32) -> String {
    format!("{:.1} s · {frames} f", frames as f32 / fps.max(1) as f32)
}

/// Cut `ci`'s first frame through its camera, `w` × `h` (straight RGBA8 over white): the
/// storyboard stage's layers if any layer is in it, else every layer.
pub fn picture(e: &mut Engine, s: &State, ci: usize, size: (u32, u32)) -> Vec<u8> {
    picture_in(e, s, s.cuts.scene, ci, size, true)
}

/// Cut `ci` of scene `si`'s first frame (as [`picture`]; every layer unless `board_only`:
/// the shot board's, S23-T20).
pub fn picture_in(
    e: &mut Engine,
    s: &State,
    si: usize,
    ci: usize,
    size: (u32, u32),
    board_only: bool,
) -> Vec<u8> {
    picture_frame(e, s, (si, ci, 0), size, board_only, false)
}

/// Frame `f` of cut `ci` of scene `si` (as [`picture_in`]; `moving`: through the camera as
/// it is on that frame, its moves and shake, else as the cut sets it: the colour script's,
/// S23-T30).
pub fn picture_frame(
    e: &mut Engine,
    s: &State,
    (si, ci, f): (usize, usize, u32),
    (w, h): (u32, u32),
    board_only: bool,
    moving: bool,
) -> Vec<u8> {
    let mut pairs = cuts::pairs_at(s, (si, ci, f));
    let board: Vec<u32> = s
        .stages
        .iter()
        .filter(|(_, st)| st.as_str() == "board")
        .map(|(l, _)| *l)
        .collect();
    if board_only && !board.is_empty() {
        for p in pairs.chunks_mut(2) {
            if !board.contains(&p[0]) {
                p[1] = 0;
            }
        }
    }
    let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
    frames::load_drawings(e, &ds);
    let cam = if moving {
        cuts::camera_at(s, si, ci, f)
    } else {
        cuts::camera_of(s, si, ci)
    };
    let c = [cam.x, cam.y, cam.w, cam.h];
    // (fitted in w × h: the camera's shape inside, white round it)
    let fit = (w as f64 / cam.w).min(h as f64 / cam.h);
    let (fw, fh) = (
        ((cam.w * fit).round() as u32).clamp(1, w),
        ((cam.h * fit).round() as u32).clamp(1, h),
    );
    let k = worker::frame_shrink(c, (fw, fh));
    let src = e.painter.render_frame(&pairs, k, &[]);
    let size = e.painter.frame_size(k);
    let framed = worker::framed_frame(&src, size, k, c, (fw, fh), false);
    let mut out = vec![255u8; (w * h * 4) as usize];
    let (ox, oy) = ((w - fw) / 2, (h - fh) / 2);
    for y in 0..fh {
        for x in 0..fw {
            let i = ((y * fw + x) * 4) as usize;
            let o = (((oy + y) * w + ox + x) * 4) as usize;
            let a = framed[i + 3] as u32;
            for k in 0..3 {
                out[o + k] = ((framed[i + k] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
        }
    }
    out
}

/// While the window is open: the panels' pictures made again when the scene changed.
pub fn tick(e: &mut Engine, s: &mut State) {
    if !s.storyboard.open {
        return;
    }
    let now = (s.cuts.scene, s.cuts.rev);
    if s.storyboard.pics_of == Some(now) && s.storyboard.pics.len() == panels(s).len() {
        return;
    }
    // (only the panels whose first frame or camera changed are drawn again: a note typed
    // doesn't redraw them all)
    let si = s.cuts.scene;
    let n = s.cuts.open_scene().cuts.len();
    let sigs: Vec<u64> = (0..n)
        .map(|ci| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            cuts::pairs_at(s, (si, ci, 0)).hash(&mut h);
            let c = cuts::camera_of(s, si, ci);
            [c.x, c.y, c.w, c.h].map(f64::to_bits).hash(&mut h);
            si.hash(&mut h);
            h.finish()
        })
        .collect();
    let mut pics = std::mem::take(&mut s.storyboard.pics);
    pics.resize_with(n, || Arc::new(Vec::new()));
    for ci in 0..n {
        if s.storyboard.sigs.get(ci) != Some(&sigs[ci]) || pics[ci].is_empty() {
            pics[ci] = Arc::new(picture(e, s, ci, THUMB));
        }
    }
    s.storyboard.pics = pics;
    s.storyboard.sigs = sigs;
    s.storyboard.pics_of = Some(now);
}

// ---- the PDF ----

fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `t` in lines of at most `n` characters (words kept whole where they fit), at most
/// `most` lines (… on the last when cut).
pub fn wrap(t: &str, n: usize, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for para in t.split('\n') {
        let mut line = String::new();
        for w in para.split_whitespace() {
            let wl = w.chars().count();
            if !line.is_empty() && line.chars().count() + 1 + wl > n {
                lines.push(std::mem::take(&mut line));
            }
            if wl > n {
                // (a word longer than a line: cut into pieces)
                let cs: Vec<char> = w.chars().collect();
                for piece in cs.chunks(n) {
                    if !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                    }
                    line = piece.iter().collect();
                }
                continue;
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(l) = lines.last_mut() {
            let keep: String = l.chars().take(n.saturating_sub(1)).collect();
            *l = format!("{keep}…");
        }
    }
    lines
}

/// The page layout: (columns, rows, text beside the picture rather than under it).
pub fn layout(six: bool, portrait: bool) -> (usize, usize, bool) {
    match (six, portrait) {
        (false, false) => (3, 1, false),
        (true, false) => (3, 2, false),
        (false, true) => (1, 3, true),
        (true, true) => (2, 3, false),
    }
}

/// Where each panel of a page goes (mm): its picture box and its text box.
pub fn panel_boxes(six: bool, portrait: bool) -> Vec<([f64; 4], [f64; 4])> {
    let (pw, ph) = if portrait {
        (210.0, 297.0)
    } else {
        (297.0, 210.0)
    };
    let (cols, rows, beside) = layout(six, portrait);
    let (mx, top, bottom, gap) = (12.0, 24.0, 12.0, 6.0);
    let cw = (pw - 2.0 * mx - gap * (cols as f64 - 1.0)) / cols as f64;
    let ch = (ph - top - bottom - gap * (rows as f64 - 1.0)) / rows as f64;
    let mut v = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let (x, y) = (mx + c as f64 * (cw + gap), top + r as f64 * (ch + gap));
            if beside {
                let pw = cw * 0.55;
                let phh = (pw * 9.0 / 16.0).min(ch);
                v.push(([x, y, pw, phh], [x + pw + 5.0, y, cw - pw - 5.0, ch]));
            } else {
                let phh = (cw * 9.0 / 16.0).min(ch * 0.6);
                v.push(([x, y, cw, phh], [x, y + phh + 3.0, cw, ch - phh - 3.0]));
            }
        }
    }
    v
}

/// The arrows of a camera move over a picture box (SVG, in the box's units).
pub fn arrows_svg(mv: &str, [x, y, w, h]: [f64; 4]) -> String {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let arrow = |x0: f64, y0: f64, x1: f64, y1: f64| -> String {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let l = (dx * dx + dy * dy).sqrt().max(0.001);
        let (ux, uy) = (dx / l, dy / l);
        let head = (w.min(h) * 0.09).max(2.0);
        let (bx, by) = (x1 - ux * head, y1 - uy * head);
        let (px, py) = (-uy * head * 0.6, ux * head * 0.6);
        format!(
            "<line x1=\"{x0:.2}\" y1=\"{y0:.2}\" x2=\"{bx:.2}\" y2=\"{by:.2}\" stroke=\"#e8492f\" stroke-width=\"{:.2}\" stroke-linecap=\"round\"/>\
             <polygon points=\"{x1:.2},{y1:.2} {:.2},{:.2} {:.2},{:.2}\" fill=\"#e8492f\"/>",
            (w.min(h) * 0.025).max(0.6),
            bx + px,
            by + py,
            bx - px,
            by - py
        )
    };
    let (sx, sy) = (w * 0.3, h * 0.3);
    match mv {
        "pan-left" => arrow(cx + sx, cy, cx - sx, cy),
        "pan-right" => arrow(cx - sx, cy, cx + sx, cy),
        "pan-up" => arrow(cx, cy + sy, cx, cy - sy),
        "pan-down" => arrow(cx, cy - sy, cx, cy + sy),
        "zoom-in" | "zoom-out" => {
            // from the corners in (a push in), or from inside out (a pull out)
            let (inx, iny) = (w * 0.22, h * 0.22);
            let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
            corners
                .iter()
                .map(|(kx, ky)| {
                    let (ox, oy) = (
                        cx + kx * (w / 2.0 - w * 0.06),
                        cy + ky * (h / 2.0 - h * 0.08),
                    );
                    let (ix, iy) = (cx + kx * inx, cy + ky * iny);
                    if mv == "zoom-in" {
                        arrow(ox, oy, ix, iy)
                    } else {
                        arrow(ix, iy, ox, oy)
                    }
                })
                .collect()
        }
        _ => String::new(),
    }
}

/// Page `p`'s background (frames, texts) and its arrows, as SVG (mm); the pictures go in
/// between ([`pdf`]).
pub fn page_svg(
    s_head: &str,
    panels: &[Panel],
    fps: u32,
    six: bool,
    portrait: bool,
    p: usize,
    pages: usize,
) -> (String, String) {
    let (pw, ph) = if portrait {
        (210.0, 297.0)
    } else {
        (297.0, 210.0)
    };
    let boxes = panel_boxes(six, portrait);
    let per = boxes.len();
    let mut bg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {pw} {ph}\" width=\"{pw}mm\" height=\"{ph}mm\">\
         <rect width=\"{pw}\" height=\"{ph}\" fill=\"#ffffff\"/><g font-family=\"sans-serif\" fill=\"#16161a\">\
         <text x=\"12\" y=\"15\" font-size=\"5.5\" font-weight=\"700\">{}</text>\
         <text x=\"{:.1}\" y=\"15\" font-size=\"3\" text-anchor=\"end\">Page {} of {} · Krayumi</text>",
        esc(s_head),
        pw - 12.0,
        p + 1,
        pages
    );
    let mut over = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {pw} {ph}\" width=\"{pw}mm\" height=\"{ph}mm\">"
    );
    for (k, panel) in panels.iter().skip(p * per).take(per).enumerate() {
        let (pb, tb) = boxes[k];
        // the picture's own shape inside its box
        let fit = (pb[2] / panel.aspect).min(pb[3]);
        let (iw, ih) = (fit * panel.aspect, fit);
        let ib = [
            pb[0] + (pb[2] - iw) / 2.0,
            pb[1] + (pb[3] - ih) / 2.0,
            iw,
            ih,
        ];
        bg.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#16161a\" stroke-width=\"0.4\"/>",
            ib[0], ib[1], ib[2], ib[3]
        ));
        over.push_str(&arrows_svg(&panel.camera_move, ib));
        // the texts: cut, length, camera; action; dialogue
        let size = if six { 2.7 } else { 3.1 };
        let line_h = size * 1.35;
        let chars = ((tb[2] / (size * 0.52)) as usize).max(8);
        let mut y = tb[1] + size;
        let cam = MOVES
            .iter()
            .find(|m| m.0 == panel.camera_move)
            .map_or("", |m| m.1);
        bg.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{y:.2}\" font-size=\"{size}\" font-weight=\"700\">{} · {}{}</text>",
            tb[0],
            esc(&panel.name),
            esc(&length_words(panel.frames, fps)),
            if panel.camera_move.is_empty() {
                String::new()
            } else {
                format!(" · {}", esc(cam))
            }
        ));
        y += line_h * 1.2;
        let room = ((tb[1] + tb[3] - y) / line_h).max(1.0) as usize;
        let mut action = panel.action.clone();
        for m in &panel.action_more {
            action.push_str(&format!("\n{m}"));
        }
        let mut dialogue = panel.dialogue.clone();
        for m in &panel.dialogue_more {
            dialogue.push_str(&format!("\n{m}"));
        }
        let half = (room / 2).max(1);
        for (label, text, italic, most) in [
            (
                "Action",
                action,
                false,
                room.saturating_sub(half.min(room / 2)).max(1),
            ),
            ("Dialogue", dialogue, true, half),
        ] {
            if text.trim().is_empty() {
                continue;
            }
            let lines = wrap(
                &text,
                chars.saturating_sub(2),
                most.saturating_sub(1).max(1),
            );
            bg.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{y:.2}\" font-size=\"{:.2}\" fill=\"#8c8b92\" font-weight=\"700\">{label}</text>",
                tb[0],
                size * 0.8
            ));
            y += line_h;
            for l in lines {
                if y > tb[1] + tb[3] {
                    break;
                }
                bg.push_str(&format!(
                    "<text x=\"{:.2}\" y=\"{y:.2}\" font-size=\"{size}\"{}>{}</text>",
                    tb[0] + 1.0,
                    if italic { " font-style=\"italic\"" } else { "" },
                    esc(&l)
                ));
                y += line_h;
            }
            y += line_h * 0.4;
        }
    }
    bg.push_str("</g></svg>");
    over.push_str("</svg>");
    (bg, over)
}

/// How many pages the panels take.
pub fn page_count(n: usize, six: bool) -> usize {
    n.div_ceil(if six { 6 } else { 3 }).max(1)
}

/// The open scene's storyboard as a PDF (A4, 150 pixels an inch).
pub fn pdf(e: &mut Engine, s: &State, six: bool, portrait: bool) -> Result<Vec<u8>, String> {
    let ps = panels(s);
    let fps = s.fps.max(1);
    let (w, h) = if portrait {
        (1240u32, 1754u32)
    } else {
        (1754, 1240)
    };
    let k = w as f64 / if portrait { 210.0 } else { 297.0 };
    let pages = page_count(ps.len(), six);
    let head = format!("{} — {}", s.project.name, s.cuts.open_scene().name);
    let head = head.trim_start_matches(" — ").to_string();
    let boxes = panel_boxes(six, portrait);
    let paper = if portrait {
        krayumi_export::A4_POINTS
    } else {
        (krayumi_export::A4_POINTS.1, krayumi_export::A4_POINTS.0)
    };
    let mut doc = krayumi_export::PdfPages::new(w, h, colour::Space::Srgb).on_paper(paper);
    for p in 0..pages {
        let (bg, over) = page_svg(&head, &ps, fps, six, portrait, p, pages);
        let mut px = drills::render::rasterize(&bg, w, h).ok_or("a page couldn't be drawn")?;
        for (kk, panel) in ps
            .iter()
            .skip(p * boxes.len())
            .take(boxes.len())
            .enumerate()
        {
            let pb = boxes[kk].0;
            let fit = (pb[2] / panel.aspect).min(pb[3]);
            let (iw, ih) = (fit * panel.aspect, fit);
            let (x0, y0) = (
                ((pb[0] + (pb[2] - iw) / 2.0) * k).round() as u32,
                ((pb[1] + (pb[3] - ih) / 2.0) * k).round() as u32,
            );
            let (pw, ph) = (
                ((iw * k).round() as u32).max(1),
                ((ih * k).round() as u32).max(1),
            );
            let pic = picture(e, s, panel.cut, (pw, ph));
            for y in 0..ph.min(h.saturating_sub(y0)) {
                let from = (y * pw * 4) as usize;
                let n = (pw.min(w.saturating_sub(x0)) * 4) as usize;
                let to = (((y0 + y) * w + x0) * 4) as usize;
                px[to..to + n].copy_from_slice(&pic[from..from + n]);
            }
        }
        // the arrows over the pictures
        if let Some(top) = drills::render::rasterize(&over, w, h) {
            for (d, o) in px.chunks_mut(4).zip(top.chunks(4)) {
                let a = o[3] as u32;
                if a > 0 {
                    for c in 0..3 {
                        d[c] = ((o[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
        doc.add(&px);
    }
    Ok(doc.finish(&[
        ("Title".into(), format!("{head} storyboard")),
        ("Creator".into(), "Krayumi".into()),
    ]))
}

// ---- the actions ----

/// Carries out "Board: …" and the window's opening and closing.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.storyboard.open = true;
        s.storyboard.note.clear();
        s.storyboard.drafts.clear();
        s.storyboard.pics_of = None;
        tick(e, s);
        return true;
    }
    if name == CLOSE {
        s.storyboard.open = false;
        s.storyboard.pics.clear();
        s.storyboard.sigs.clear();
        s.storyboard.pics_of = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (what, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    match what {
        "note" | "camera" => {
            let mut it = rest.splitn(if what == "note" { 4 } else { 3 }, ' ');
            let (Some(si), Some(ci)) = (
                it.next().and_then(|x| x.parse::<usize>().ok()),
                it.next().and_then(|x| x.parse::<usize>().ok()),
            ) else {
                return false;
            };
            let Some(c) = s.cuts.scenes.get(si).and_then(|sc| sc.cuts.get(ci)) else {
                return false;
            };
            if what == "camera" {
                let mv = it.next().unwrap_or("").trim();
                let mv = MOVES
                    .iter()
                    .find(|m| m.0 == mv && !mv.is_empty())
                    .map(|m| m.0.to_string());
                if c.camera_move == mv {
                    return false;
                }
                s.cuts.edit()[si].cuts[ci].camera_move = mv;
                return true;
            }
            let col = it.next().unwrap_or("");
            let text = it.next().unwrap_or("").trim().to_string();
            let map = if col == "dialogue" {
                &c.dialogue
            } else {
                &c.action
            };
            if map.get(&0).map_or(text.is_empty(), |t| *t == text) {
                return false;
            }
            let c = &mut s.cuts.edit()[si].cuts[ci];
            let map = if col == "dialogue" {
                &mut c.dialogue
            } else {
                &mut c.action
            };
            if text.is_empty() {
                map.remove(&0);
            } else {
                map.insert(0, text);
            }
            true
        }
        "pdf" => {
            let path = Path::new(rest.trim());
            let (six, portrait) = (s.storyboard.six, s.storyboard.portrait);
            s.storyboard.note = match pdf(e, s, six, portrait)
                .and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()))
            {
                Ok(()) => format!(
                    "Saved {} ({} panels).",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into()),
                    panels(s).len()
                ),
                Err(e) => format!("Couldn't save the storyboard: {e}"),
            };
            true
        }
        "play" => {
            // the whole scene from its first cut, as the animatic
            let si = s.cuts.scene;
            s.storyboard.open = false;
            s.strips.play_range = 1;
            s.actions
                .push(Action::Other(cuts::ops::name(cuts::ops::GO, si, 0, "")));
            s.actions.push(Action::Play);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_wrap_and_cut_to_the_lines_there_are() {
        assert_eq!(
            wrap("one two three four", 9, 9),
            vec!["one two", "three", "four"]
        );
        assert_eq!(wrap("a\nb", 9, 9), vec!["a", "b"]);
        assert_eq!(wrap("aaaaaaaaaaaa", 5, 9), vec!["aaaaa", "aaaaa", "aa"]);
        let cut = wrap("one two three four five six", 9, 2);
        assert_eq!(cut.len(), 2);
        assert!(cut[1].ends_with('…'));
    }

    #[test]
    fn layouts_have_three_or_six_panels_inside_the_page() {
        for (six, portrait) in [(false, false), (true, false), (false, true), (true, true)] {
            let b = panel_boxes(six, portrait);
            assert_eq!(b.len(), if six { 6 } else { 3 });
            let (pw, ph) = if portrait {
                (210.0, 297.0)
            } else {
                (297.0, 210.0)
            };
            for (p, t) in b {
                for r in [p, t] {
                    assert!(
                        r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= pw && r[1] + r[3] <= ph,
                        "{r:?}"
                    );
                }
            }
        }
        assert_eq!(page_count(7, false), 3);
        assert_eq!(page_count(7, true), 2);
        assert_eq!(page_count(0, true), 1);
    }

    #[test]
    fn a_page_has_each_panels_notes_and_its_arrows() {
        let p = |cut: usize, mv: &str| Panel {
            cut,
            name: format!("Cut {}", cut + 1),
            frames: 48,
            action: "She turns & looks <up>".into(),
            action_more: vec!["13: a bird".into()],
            dialogue: "Hello?".into(),
            dialogue_more: vec![],
            camera_move: mv.into(),
            aspect: 16.0 / 9.0,
        };
        let ps = vec![p(0, "pan-left"), p(1, ""), p(2, "zoom-in"), p(3, "")];
        let (bg, over) = page_svg("Ember — Scene 1", &ps, 24, false, false, 0, 2);
        for t in [
            "Cut 1",
            "Cut 3",
            "2.0 s · 48 f",
            "Pan left",
            "She turns &amp; looks &lt;up&gt;",
            "13: a bird",
            "Hello?",
            "Page 1 of 2",
        ] {
            assert!(bg.contains(t), "{t}");
        }
        assert!(!bg.contains("Cut 4"), "the fourth is on the next page");
        assert_eq!(over.matches("<polygon").count(), 1 + 4);
        assert!(drills::render::rasterize(&bg, 400, 283).is_some());
    }

    /// Done when: the scene's storyboard exports to a PDF with each cut's notes, and a note
    /// edited in the panel is the cut's exposure-sheet note (and the other way round).
    #[test]
    fn a_note_edited_in_a_panel_is_the_cuts_and_the_pdf_has_it() {
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(320, 180);
        e.tick(&mut s, Instant::now());
        let si = s.cuts.scene;
        assert!(apply(&mut e, &mut s, OPEN));
        assert_eq!(s.storyboard.pics.len(), panels(&s).len());
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}note {si} 1 action She runs off")
        ));
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}note {si} 1 dialogue Wait for me!")
        ));
        assert!(apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}camera {si} 1 pan-left")
        ));
        assert_eq!(
            s.cuts.scenes[si].cuts[1].action.get(&0).map(String::as_str),
            Some("She runs off")
        );
        let p = &panels(&s)[1];
        assert_eq!(
            (
                p.action.as_str(),
                p.dialogue.as_str(),
                p.camera_move.as_str()
            ),
            ("She runs off", "Wait for me!", "pan-left")
        );
        // a note written on the exposure sheet shows in the panel
        s.cuts.edit()[si].cuts[1].action.insert(11, "a bird".into());
        assert_eq!(panels(&s)[1].action_more, vec!["12: a bird".to_string()]);
        // the same note again: nothing to do
        assert!(!apply(
            &mut e,
            &mut s,
            &format!("{PREFIX}note {si} 1 action She runs off")
        ));
        // the PDF: landscape six a page and portrait three, its pages and the panel's words
        for (six, portrait) in [(true, false), (false, true)] {
            let bytes = pdf(&mut e, &s, six, portrait).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.starts_with("%PDF"));
            let pages = page_count(panels(&s).len(), six);
            assert!(text.contains(&format!("/Count {pages}")), "{pages} pages");
        }
        let (bg, _) = page_svg("x", &panels(&s), s.fps, true, false, 0, 1);
        assert!(
            bg.contains("She runs off") && bg.contains("Wait for me!") && bg.contains("Pan left")
        );
        // the panel's picture: the size asked, opaque (white round the camera's shape)
        let pic = picture(&mut e, &s, 1, (160, 120));
        assert_eq!(pic.len(), 160 * 120 * 4);
        assert!(pic.chunks(4).all(|p| p[3] == 255));
    }
}
