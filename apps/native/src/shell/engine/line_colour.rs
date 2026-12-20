//! Colour the lines from the flats (S20-T04): anime colouring's last step. Each line takes
//! a darker version of the flat colour it borders (dark brown next to skin, dark blue next
//! to blue hair), which softens the line art.
//!
//! - **Vector layer:** each stroke's own colour changes, so it stays editable (the colour
//!   the most of its points border).
//! - **Any other layer:** the colours go on a new "Line colour" layer above the lines,
//!   clipped to them; the lines' pixels never change.
//!
//! The flats are the layer picked when it's a plain layer under the lines (as Set up colour
//! layers leaves it), else the plain layer in the Flats stage under the lines, else the one
//! right under them. The lines are the Fill's Lines from layer if set, else the layer
//! picked. Strength (0–1) is how far each line goes from its own colour to the darkened
//! flat. One undo step.

use std::collections::{HashMap, VecDeque};

use super::Engine;
use super::tools::{colour, lines_tool};
use crate::state::State;

/// The action.
pub const OP: &str = "Colour lines from flats";
/// Farthest a flat colour reaches into the lines (document px).
pub const REACH: u32 = 24;
/// How dark the flat colour is made (its RGB times this).
pub const DARKEN: f32 = 0.55;
/// The new layer's name for lines that aren't strokes.
pub const LAYER_NAME: &str = "Line colour";

/// A flat colour darkened, mixed `strength` of the way from the line's own `own`.
pub fn line_colour(own: [u8; 3], flat: [u8; 3], strength: f32) -> [u8; 3] {
    let k = strength.clamp(0.0, 1.0);
    let mut out = [0u8; 3];
    for c in 0..3 {
        let dark = flat[c] as f32 * DARKEN;
        out[c] = (own[c] as f32 + (dark - own[c] as f32) * k)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    out
}

/// For each pixel of a `w` × `h` picture, the colour of the nearest flat pixel (alpha
/// 128 or more in `flats`, straight RGBA) within `reach` steps, spreading through
/// everything (4-neighbour steps). None: no flat within reach.
pub fn nearest_flats(flats: &[u8], w: usize, h: usize, reach: u32) -> Vec<Option<[u8; 3]>> {
    let n = w * h;
    let mut near: Vec<Option<[u8; 3]>> = vec![None; n];
    let mut dist = vec![u32::MAX; n];
    let mut q = VecDeque::new();
    for i in 0..n {
        if flats[i * 4 + 3] >= 128 {
            near[i] = Some([flats[i * 4], flats[i * 4 + 1], flats[i * 4 + 2]]);
            dist[i] = 0;
            q.push_back(i);
        }
    }
    while let Some(i) = q.pop_front() {
        let d = dist[i] + 1;
        if d > reach {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let mut go = |j: usize| {
            if dist[j] > d {
                dist[j] = d;
                near[j] = near[i];
                q.push_back(j);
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
    near
}

/// The layers to use: (lines, flats), painter ids; or why not.
fn layers_for(e: &Engine, s: &State) -> Result<(u32, u32), String> {
    let ls = e.painter.layers();
    let active = e.painter.active_layer();
    let line = if s.tooling.fill_ref != 0 && ls.iter().any(|l| l.id == s.tooling.fill_ref) {
        s.tooling.fill_ref
    } else {
        active
    };
    let li = ls
        .iter()
        .position(|l| l.id == line)
        .ok_or("Pick the line art's layer.")?;
    let plain = |l: &brush::Layer| {
        !l.props.lines && l.props.text.is_empty() && l.props.adjust.is_none() && l.props.visible
    };
    // the layer picked, when it's a plain layer under the lines
    if let Some(ai) = ls.iter().position(|l| l.id == active)
        && active != line
        && ai < li
        && plain(&ls[ai])
    {
        return Ok((line, active));
    }
    // a Flats layer under the lines, nearest first; else the one right under them
    let flats = (0..li)
        .rev()
        .find(|&i| plain(&ls[i]) && s.stages.get(&ls[i].id).is_some_and(|st| st == "flats"))
        .or_else(|| li.checked_sub(1).filter(|&i| plain(&ls[i])));
    match flats {
        Some(i) => Ok((line, ls[i].id)),
        None => Err(
            "Put the flat colours on a layer under the lines first (Fill › Set up colour layers)."
                .into(),
        ),
    }
}

/// Colours the lines from the flats: see the module. Whether anything changed.
pub fn run(e: &mut Engine, s: &mut State) -> bool {
    let (line, flats) = match layers_for(e, s) {
        Ok(x) => x,
        Err(why) => {
            s.project.note = why;
            return false;
        }
    };
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let flat_px = e.painter.layer_rgba(flats);
    if flat_px.len() != w * h * 4 {
        return false;
    }
    let near = nearest_flats(&flat_px, w, h, REACH);
    let strength = s.tooling.line_colour_strength;
    let done = if lines_tool::editable(e, line) && super::tools::lines_tool::is_line_layer(e, line)
    {
        strokes(e, line, &near, w, h, strength)
    } else {
        pixels(e, s, line, &near, w, h, strength)
    };
    if done {
        s.lines_coloured += 1;
        s.project.note = "The lines take the colours they border. Undo puts them back.".into();
    } else {
        s.project.note = "No lines touch the flat colours: fill the areas first.".into();
    }
    done
}

/// On a vector layer: each stroke's colour, from the flat most of its points border.
fn strokes(
    e: &mut Engine,
    line: u32,
    near: &[Option<[u8; 3]>],
    w: usize,
    h: usize,
    strength: f32,
) -> bool {
    let list = lines_tool::strokes_of(e, line);
    let mut next = list.clone();
    let mut changed = false;
    for st in &mut next {
        if st.erase {
            continue;
        }
        let mut votes: HashMap<[u8; 3], u32> = HashMap::new();
        for p in st.pts.as_chunks::<{ krayumi_together::lines::STRIDE }>().0 {
            let (x, y) = (p[0].floor(), p[1].floor());
            if x < 0.0 || y < 0.0 || x as usize >= w || y as usize >= h {
                continue;
            }
            if let Some(c) = near[y as usize * w + x as usize] {
                *votes.entry(c).or_default() += 1;
            }
        }
        let Some((&flat, _)) = votes.iter().max_by_key(|(c, n)| (**n, **c)) else {
            continue;
        };
        let own = super::past::parse_hex(&st.color).map(|c| (c * 255.0).round() as u8);
        let col = super::lines::hex(line_colour(own, flat, strength));
        if col != st.color {
            st.color = col;
            changed = true;
        }
    }
    changed && lines_tool::edit(e, line, next)
}

/// On any other layer: a "Line colour" layer above the lines, clipped to them.
fn pixels(
    e: &mut Engine,
    s: &mut State,
    line: u32,
    near: &[Option<[u8; 3]>],
    w: usize,
    h: usize,
    strength: f32,
) -> bool {
    let src = e.painter.layer_rgba(line);
    if src.len() != w * h * 4 {
        return false;
    }
    let mut out = vec![0u8; w * h * 4];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in 0..w * h {
        if src[i * 4 + 3] == 0 {
            continue;
        }
        let Some(flat) = near[i] else { continue };
        let own = [src[i * 4], src[i * 4 + 1], src[i * 4 + 2]];
        let c = line_colour(own, flat, strength);
        out[i * 4..i * 4 + 3].copy_from_slice(&c);
        out[i * 4 + 3] = 255;
        let (x, y) = (i % w, i / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if x1 < x0 {
        return false;
    }
    let depth = e.painter.undo_depth();
    let id = colour::layer_above(e, s, line, LAYER_NAME);
    if id == 0 {
        return false;
    }
    if let Some(l) = e.painter.layers().iter().find(|l| l.id == id) {
        let mut p = l.props.clone();
        p.clip = true;
        e.painter.set_layer_props(id, p, true);
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut area = vec![0u8; bw * bh * 4];
    for y in 0..bh {
        let from = ((y0 + y) * w + x0) * 4;
        area[y * bw * 4..(y + 1) * bw * 4].copy_from_slice(&out[from..from + bw * 4]);
    }
    e.painter
        .put_area(id, x0 as i64, y0 as i64, bw as u32, bh as u32, &area);
    if !s.stages.is_empty() {
        s.stages.insert(id, "clean".into());
    }
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    super::frames::sync(e, s);
    true
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::state::Action;

    const SKIN: [u8; 3] = [250, 214, 180];
    const HAIR: [u8; 3] = [60, 90, 200];

    #[test]
    fn a_line_takes_the_flat_darker_by_strength() {
        assert_eq!(line_colour([0, 0, 0], SKIN, 0.0), [0, 0, 0]);
        let full = line_colour([0, 0, 0], SKIN, 1.0);
        assert_eq!(full, [138, 118, 99]);
        // darker than the skin, the same hue family (red the most)
        assert!(full[0] < SKIN[0] && full[0] > full[2]);
        let half = line_colour([0, 0, 0], SKIN, 0.5);
        assert!(half[0] < full[0] && half[0] > 0);
    }

    #[test]
    fn the_nearest_flat_spreads_within_reach() {
        // 10 × 1: skin at 0, hair at 9
        let mut f = vec![0u8; 40];
        f[..4].copy_from_slice(&[SKIN[0], SKIN[1], SKIN[2], 255]);
        f[36..].copy_from_slice(&[HAIR[0], HAIR[1], HAIR[2], 255]);
        let n = nearest_flats(&f, 10, 1, 3);
        assert_eq!(n[2], Some(SKIN));
        assert_eq!(n[8], Some(HAIR));
        assert_eq!(n[5], None, "out of reach of both");
    }

    /// A sheet: a flats layer (skin on the left, hair on the right) and a vector layer over
    /// it with one stroke along each.
    fn sheet(line_layer: bool) -> (Engine, State, u32, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(200, 100);
        e.tick(&mut s, Instant::now());
        let flats = e.painter.active_layer();
        let (w, h) = (200usize, 100usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 10..90 {
            for x in 10..190 {
                let c = if x < 100 { SKIN } else { HAIR };
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        assert!(e.painter.put_area(flats, 0, 0, w as u32, h as u32, &px));
        s.stages.insert(flats, "flats".into());
        let line = if line_layer {
            e.apply(&mut s, &Action::Other("Layer: new vector layer".into()));
            e.painter.active_layer()
        } else {
            e.apply(&mut s, &Action::NewLayer);
            e.painter.active_layer()
        };
        e.tick(&mut s, Instant::now());
        s.tool = crate::state::Tool::Brush;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(4.0);
        s.colour = [0.0, 0.0, 0.0, 1.0];
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        for (a, b) in [((20.0, 50.0), (80.0, 50.0)), ((120.0, 50.0), (180.0, 50.0))] {
            let p = |x: f32, y: f32, ms| crate::shell::engine::Sample {
                x,
                y,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms,
            };
            e.pointer(&mut s, crate::shell::engine::Phase::Down, p(a.0, a.1, 0));
            for k in 1..=30 {
                let f = k as f32 / 30.0;
                e.pointer(
                    &mut s,
                    crate::shell::engine::Phase::Move,
                    p(a.0 + (b.0 - a.0) * f, a.1, k * 8),
                );
            }
            e.pointer(&mut s, crate::shell::engine::Phase::Up, p(b.0, b.1, 260));
            e.tick(&mut s, Instant::now());
        }
        e.painter.flush();
        (e, s, flats, line)
    }

    #[test]
    fn line_strokes_take_their_flats_colour_in_one_undo_step() {
        let (mut e, mut s, _, line) = sheet(true);
        s.tooling.line_colour_strength = 1.0;
        let steps = e.painter.history_steps().0.len();
        assert!(e.apply(&mut s, &Action::Other(OP.into())));
        let list = lines_tool::strokes_of(&mut e, line);
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0].color,
            super::super::lines::hex(line_colour([0, 0, 0], SKIN, 1.0))
        );
        assert_eq!(
            list[1].color,
            super::super::lines::hex(line_colour([0, 0, 0], HAIR, 1.0))
        );
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        assert!(e.apply(&mut s, &Action::Undo));
        let list = lines_tool::strokes_of(&mut e, line);
        assert!(
            list.iter().all(|x| x.color == "#000000"),
            "undo puts them back"
        );
    }

    #[test]
    fn painted_lines_get_a_clipped_line_colour_layer() {
        let (mut e, mut s, _, line) = sheet(false);
        s.tooling.line_colour_strength = 1.0;
        let layers = e.painter.layers().len();
        let before = e.painter.layer_rgba(line);
        assert!(e.apply(&mut s, &Action::Other(OP.into())));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers + 1);
        let lc = e
            .painter
            .layers()
            .iter()
            .find(|l| l.props.name == LAYER_NAME)
            .unwrap();
        assert!(lc.props.clip, "clipped to the lines");
        let id = lc.id;
        let px = e.painter.layer_rgba(id);
        let at = |x: usize, y: usize| {
            let i = (y * 200 + x) * 4;
            [px[i], px[i + 1], px[i + 2]]
        };
        assert_eq!(at(50, 50), line_colour([0, 0, 0], SKIN, 1.0), "skin side");
        assert_eq!(at(150, 50), line_colour([0, 0, 0], HAIR, 1.0), "hair side");
        assert_eq!(
            e.painter.layer_rgba(line),
            before,
            "the lines' own pixels unchanged"
        );
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(e.painter.layers().len(), layers, "one undo takes it away");
    }

    #[test]
    fn without_flats_it_says_why() {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(64, 64);
        e.tick(&mut s, Instant::now());
        assert!(!run(&mut e, &mut s));
        assert!(s.project.note.contains("flat"));
    }
}
