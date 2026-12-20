//! Linked colours (S23-T02): a palette colour is linked to everything painted with it.
//!
//! - **Change it everywhere** (a colour's menu in the palette): the colour becomes the one
//!   you're painting with, and so does everything painted with it, in every drawing of
//!   the project (every layer, frame and cut), the soft edges where lines meet it too
//!   ([`brush::Painter::relink_colours`]), and editable strokes of that colour. One undo
//!   step, the palette's change with it.
//! - **Variants**: a palette's copy with the same colour names ("Day", "Night"), whose
//!   colours are then changed. **Switch the drawing to** a variant changes every colour of
//!   the palette shown into the variant's colour of the same name, everywhere at once, and
//!   shows the variant: one undo step.
//!
//! Pixels are matched by colour, not by where they came from, so anything painted in the
//! swatch's exact colour changes with it (fills, lines and paint alike), as in a studio's
//! linked palette.

use super::Engine;
use super::frames;
use crate::state::State;

/// `Palette: everywhere <i>`: colour `i` of the palette shown, and everything painted with
/// it, made the colour painted with.
pub const EVERYWHERE: &str = "Palette: everywhere ";
/// `Palette: switch-to <j>`: the drawing's colours changed from the palette shown to
/// palette `j`'s of the same names, and `j` shown.
pub const SWITCH: &str = "Palette: switch-to ";

fn rgb8(c: [f32; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn hex8(v: &str) -> Option<[u8; 3]> {
    let c = crate::settings::parse_hex(v)?;
    Some([c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8))
}

/// The pairs (old colour → new) that switching from palette `from` to palette `to`
/// makes: each colour of `from` whose name `to` has too, to that colour.
pub fn switch_pairs(
    from: &[(String, [f32; 4])],
    to: &[(String, [f32; 4])],
) -> Vec<([u8; 3], [u8; 3])> {
    from.iter()
        .filter_map(|(n, c)| {
            to.iter()
                .find(|(m, _)| m == n)
                .map(|(_, d)| (rgb8(*c), rgb8(*d)))
        })
        .filter(|(a, b)| a != b)
        .collect()
}

/// The other palettes the one shown has colour names in common with (index, name): the
/// ones the drawing can be switched to.
pub fn variants(s: &State) -> Vec<(usize, String)> {
    s.palettes
        .iter()
        .enumerate()
        .filter(|(j, (_, cols))| *j != s.palette_at && !switch_pairs(&s.palette, cols).is_empty())
        .map(|(j, (n, _))| (j, n.clone()))
        .collect()
}

/// A linked-colour action. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if let Some(i) = name.strip_prefix(EVERYWHERE) {
        let Some(i) = i
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|i| *i < s.palette.len())
        else {
            return true;
        };
        crate::shell::palettes::show(s);
        let old = rgb8(s.palette[i].1);
        let new = rgb8(s.colour);
        if old == new {
            s.project.note = "It's that colour already.".into();
            return true;
        }
        match relink(e, s, &[(old, new)]) {
            Ok(n) => {
                let at = s.palette_at;
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
                let c = [q(s.colour[0]), q(s.colour[1]), q(s.colour[2]), 1.0];
                s.palettes[at].1[i].1 = c;
                s.colour_name = s.palettes[at].1[i].0.clone();
                crate::shell::palettes::show(s);
                frames::history::record(e, s, true);
                s.relinks += 1;
                s.project.note = if n == 0 {
                    format!(
                        "{} changed (nothing was painted with it yet).",
                        s.colour_name
                    )
                } else {
                    format!("{} changed everywhere it's painted.", s.colour_name)
                };
            }
            Err(why) => s.project.note = format!("Couldn't change it everywhere: {why}"),
        }
        return true;
    }
    if let Some(j) = name.strip_prefix(SWITCH) {
        crate::shell::palettes::show(s);
        let Some(j) = j
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|j| *j < s.palettes.len() && *j != s.palette_at)
        else {
            return true;
        };
        let pairs = switch_pairs(&s.palette, &s.palettes[j].1);
        match relink(e, s, &pairs) {
            Ok(_) => {
                s.palette_at = j;
                crate::shell::palettes::show(s);
                e.frames.undo.palette_step = true;
                frames::history::record(e, s, true);
                s.relinks += 1;
                s.project.note = format!("The drawing is in “{}” now.", s.palette_name);
            }
            Err(why) => s.project.note = format!("Couldn't switch the colours: {why}"),
        }
        return true;
    }
    false
}

/// Everything painted with each pair's first colour given its second: every drawing's
/// pixels (one painter step) and editable strokes of that colour (joined to it). How many
/// pixels changed.
pub fn relink(
    e: &mut Engine,
    s: &mut State,
    pairs: &[([u8; 3], [u8; 3])],
) -> Result<usize, String> {
    if e.together.live() {
        return Err("not while drawing together".into());
    }
    if s.tooling.text.is_some() {
        return Err("finish the text first".into());
    }
    if e.is_stroking() || e.painter.transforming() || e.float.is_some() {
        return Err("the canvas is busy (finish the transform or adjustment first)".into());
    }
    if pairs.is_empty() {
        return Ok(0);
    }
    // (a greyscale project: the new colours go down as their greys)
    let greyed: Vec<([u8; 3], [u8; 3])>;
    let pairs = if s.grey.on {
        greyed = pairs
            .iter()
            .map(|(o, n)| (*o, super::greyscale::grey_rgb8(*n)))
            .collect();
        &greyed[..]
    } else {
        pairs
    };
    s.playing = false;
    // every drawing in the painter (the ones put away come back: the step changes them all)
    let kept: Vec<u32> = e.frames.store.drawings.keys().copied().collect();
    frames::load_drawings(e, &kept);
    let mut drawings: Vec<u32> = e.painter.kept_drawings();
    drawings.extend(
        e.painter
            .layers()
            .iter()
            .map(|l| e.painter.layer_drawing(l.id)),
    );
    drawings.retain(|&d| d != 0);
    drawings.sort_unstable();
    drawings.dedup();
    // editable strokes painted with an old colour (to within a step)
    let near = |c: [u8; 3]| {
        pairs
            .iter()
            .find(|(o, _)| (0..3).all(|k| (c[k] as i32 - o[k] as i32).abs() <= 1))
    };
    let strokes: Vec<(u32, Vec<_>, Vec<_>)> = drawings
        .iter()
        .filter_map(|&d| {
            let before = super::tools::lines_tool::strokes_of_drawing(e, d);
            let mut any = false;
            let after: Vec<_> = before
                .iter()
                .map(|st| {
                    let mut st = st.clone();
                    if let Some((_, n)) = hex8(&st.color).and_then(near) {
                        // (a stroke's alpha, after the colour, stays)
                        let rest = st.color.get(7..).unwrap_or("").to_string();
                        st.color = format!("#{:02x}{:02x}{:02x}{rest}", n[0], n[1], n[2]);
                        any = true;
                    }
                    st
                })
                .collect();
            any.then_some((d, before, after))
        })
        .collect();
    let n = e.painter.relink_colours(pairs);
    let stepped = n > 0;
    for (d, before, after) in strokes {
        let note = e.lines.edited(d, Some(before), after);
        if e.painter.push_note(note) && stepped {
            e.painter.join_last_edits();
        }
    }
    s.project.unsaved = true;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::engine::{Phase, Sample};
    use crate::state::{Action, Tool};
    use std::time::Instant;

    fn colour_at(e: &mut Engine, x: u32, y: u32) -> [u8; 3] {
        e.painter.flush();
        let w = e.painter.width();
        let px = e.painter.rgba();
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    }

    fn stroke(e: &mut Engine, s: &mut State, pts: &[(f32, f32)]) {
        for (i, p) in pts.iter().enumerate() {
            let phase = if i == 0 {
                Phase::Down
            } else if i + 1 == pts.len() {
                Phase::Up
            } else {
                Phase::Move
            };
            e.pointer(
                s,
                phase,
                Sample {
                    x: p.0,
                    y: p.1,
                    pressure: 0.8,
                    tilt: (0.0, 0.0),
                    ms: i as u32 * 16,
                },
            );
        }
        e.tick(s, Instant::now());
    }

    /// An animation of `frames` frames, each a ring drawn in ink and filled with the
    /// palette's "Coral" (a shirt), the ring a little further along each frame.
    fn shirts(frames: u32) -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.workspace = crate::state::Workspace::Draw;
        s.onion = false;
        s.settings.quick_shape = false;
        s.settings.hold_to_move = false;
        s.settings.hold_to_pick = false;
        s.view.zoom = 1.0;
        let mut e = Engine::new(240, 160);
        e.tick(&mut s, Instant::now());
        s.tool = Tool::Brush;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(4.0);
        for f in 0..frames {
            if f > 0 {
                e.apply(
                    &mut s,
                    &Action::Other(crate::shell::engine::frames::ops::INSERT_BLANK_KEY.into()),
                );
                e.tick(&mut s, Instant::now());
            }
            let x = 60.0 + (f % 40) as f32;
            s.tool = Tool::Brush;
            s.colour = [0.086, 0.086, 0.102, 1.0];
            let ring: Vec<(f32, f32)> = (0..=24)
                .map(|k| {
                    let a = k as f32 / 24.0 * std::f32::consts::TAU;
                    (x + 30.0 * a.cos(), 80.0 + 30.0 * a.sin())
                })
                .collect();
            stroke(&mut e, &mut s, &ring);
            s.tool = Tool::Fill;
            s.colour = s.palette[1].1;
            stroke(&mut e, &mut s, &[(x, 80.0), (x, 80.0)]);
        }
        (e, s)
    }

    #[test]
    fn a_swatch_changed_everywhere_recolours_every_frame_in_one_step() {
        let frames = 200;
        let (mut e, mut s) = shirts(frames);
        let coral = rgb8(s.palette[1].1);
        e.apply(&mut s, &Action::GoToFrame(0));
        e.tick(&mut s, Instant::now());
        assert_eq!(colour_at(&mut e, 60, 80), coral);
        // the shirt goes blue
        let blue = [0.15, 0.35, 0.85, 1.0];
        s.colour = blue;
        let t = Instant::now();
        e.apply(&mut s, &Action::Other(format!("{EVERYWHERE}1")));
        let took = t.elapsed();
        e.tick(&mut s, Instant::now());
        let want = rgb8(blue);
        assert_eq!(
            s.palette[1].1,
            [
                rgb8(blue)[0] as f32 / 255.0,
                rgb8(blue)[1] as f32 / 255.0,
                rgb8(blue)[2] as f32 / 255.0,
                1.0
            ]
        );
        for f in [0, 1, 57, 199] {
            e.apply(&mut s, &Action::GoToFrame(f));
            e.tick(&mut s, Instant::now());
            let x = 60 + f % 40;
            assert_eq!(colour_at(&mut e, x, 80), want, "frame {f}");
            // the ink stays ink
            let ink = colour_at(&mut e, x + 30, 80);
            assert!(ink.iter().all(|v| *v < 80), "frame {f}: {ink:?}");
        }
        eprintln!("200 frames recoloured in {took:?}");
        // one undo: every frame and the swatch back
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(rgb8(s.palette[1].1), coral);
        for f in [0, 199] {
            e.apply(&mut s, &Action::GoToFrame(f));
            e.tick(&mut s, Instant::now());
            assert_eq!(colour_at(&mut e, 60 + f % 40, 80), coral, "frame {f}");
        }
        e.apply(&mut s, &Action::Redo);
        e.tick(&mut s, Instant::now());
        assert_eq!(colour_at(&mut e, 60 + 199 % 40, 80), want);
    }

    #[test]
    fn a_night_variant_recolours_everything_at_once() {
        let (mut e, mut s) = shirts(3);
        let coral = rgb8(s.palette[1].1);
        // a variant: the same names; its Coral made darker, its Ink lighter
        e.apply(&mut s, &Action::Other("Palette: variant".into()));
        e.tick(&mut s, Instant::now());
        assert_eq!(s.palettes.len(), 2);
        assert_eq!(s.palette_at, 1, "the variant shown, to change its colours");
        assert_eq!(s.palettes[1].0, "Mina’s palette (variant)");
        s.palettes[1].1[1].1 = [0.3, 0.1, 0.2, 1.0];
        s.palettes[1].1[0].1 = [0.6, 0.6, 0.7, 1.0];
        // (the drawing's own palette shown again, then switched)
        e.apply(&mut s, &Action::Other("Palette: pick 0".into()));
        e.tick(&mut s, Instant::now());
        assert_eq!(variants(&s), vec![(1, s.palettes[1].0.clone())]);
        e.apply(&mut s, &Action::Other(format!("{SWITCH}1")));
        e.tick(&mut s, Instant::now());
        assert_eq!(s.palette_at, 1);
        let night = rgb8([0.3, 0.1, 0.2, 1.0]);
        for f in 0..3 {
            e.apply(&mut s, &Action::GoToFrame(f));
            e.tick(&mut s, Instant::now());
            assert_eq!(colour_at(&mut e, 60 + f, 80), night, "frame {f}");
        }
        // undone in one go: the day colours, the day palette shown
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, Instant::now());
        assert_eq!(s.palette_at, 0);
        assert_eq!(colour_at(&mut e, 62, 80), coral);
    }

    #[test]
    fn pairs_follow_the_colour_names() {
        let day = vec![
            ("Skin".to_string(), [1.0, 0.8, 0.7, 1.0]),
            ("Shirt".to_string(), [1.0, 0.0, 0.0, 1.0]),
            ("Hat".to_string(), [0.0, 0.0, 0.0, 1.0]),
        ];
        let night = vec![
            ("Shirt".to_string(), [0.4, 0.0, 0.2, 1.0]),
            ("Skin".to_string(), [0.5, 0.4, 0.5, 1.0]),
        ];
        let p = switch_pairs(&day, &night);
        assert_eq!(p.len(), 2);
        assert!(p.contains(&([255, 0, 0], [102, 0, 51])));
    }
}
