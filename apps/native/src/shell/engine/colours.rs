//! Colours (the current app's File → Image → Colours…): change the project's colour space.
//! Converting keeps how the drawing looks: every drawing of every frame, in one undo step
//! (the engine's "Colours", which also changes the space back on undo), with the colours kept
//! as numbers: editable strokes, text layers, layer styles, the current colour and the
//! palettes. Reading the numbers as the other space keeps them as they are (the drawing looks
//! more or less saturated); it isn't an undo step.

use serde_json::Value;

use super::Engine;
use super::frames;
use crate::state::State;
use krayumi_export::Space;

/// The File menu's items.
pub const TO_P3: &str = "Convert colours to Display P3";
pub const TO_SRGB: &str = "Convert colours to sRGB";
pub const READ_AS_OTHER: &str = "Read the colours as the other space";

/// A `#rrggbb` (with or without alpha after it) from one space into another; other text as
/// it is.
fn hex(v: &str, from: Space, to: Space) -> String {
    let b = v.as_bytes();
    if !(v.len() == 7 || v.len() == 9)
        || b[0] != b'#'
        || !v[1..].bytes().all(|c| c.is_ascii_hexdigit())
    {
        return v.to_string();
    }
    let ch = |i: usize| u8::from_str_radix(&v[i..i + 2], 16).unwrap_or(0);
    let [r, g, bl] = colour::Converter::new(from, to).rgb8([ch(1), ch(3), ch(5)]);
    format!("#{r:02x}{g:02x}{bl:02x}{}", &v[7..])
}

/// Every `#rrggbb` in a JSON value through [`hex`].
fn recolour_json(v: &mut Value, from: Space, to: Space) {
    match v {
        Value::String(s) => *s = hex(s, from, to),
        Value::Array(a) => a.iter_mut().for_each(|x| recolour_json(x, from, to)),
        Value::Object(o) => o.values_mut().for_each(|x| recolour_json(x, from, to)),
        _ => {}
    }
}

/// A 0–1 colour (sRGB's curve) from one space into another.
fn rgb(c: [f32; 3], from: Space, to: Space) -> [f32; 3] {
    colour::convert(c.map(|v| v as f64), from, to).map(|v| v as f32)
}

/// Carries out the menu's Colours items; whether `name` was one. How it went is the
/// project's note.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let to = match name {
        TO_P3 => Space::DisplayP3,
        TO_SRGB => Space::Srgb,
        READ_AS_OTHER => {
            let other = if e.space().is_srgb() {
                Space::DisplayP3
            } else {
                Space::Srgb
            };
            e.painter.set_space(other);
            s.project.unsaved = true;
            s.project.note = format!("Colours: {} (the same numbers)", other.label());
            return true;
        }
        _ => return false,
    };
    if e.together.live() {
        s.project.note = "Colours can't change while drawing together.".into();
        return true;
    }
    if let Err(why) = convert(e, s, to) {
        s.project.note = format!("Couldn't change the colours: {why}");
    }
    true
}

/// Convert the whole project into `to`, keeping how it looks.
pub fn convert(e: &mut Engine, s: &mut State, to: Space) -> Result<(), String> {
    let from = e.space();
    if from == to {
        s.project.note = format!("The colours are {} already.", to.label());
        return Ok(());
    }
    if s.tooling.text.is_some() {
        return Err("finish the text first".into());
    }
    if e.is_stroking() || e.painter.transforming() || e.float.is_some() {
        return Err("the canvas is busy (finish the transform or adjustment first)".into());
    }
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
    // editable strokes, their colours converted
    let strokes: Vec<(u32, Vec<_>, Vec<_>)> = drawings
        .iter()
        .filter_map(|&d| {
            let before = super::tools::lines_tool::strokes_of_drawing(e, d);
            (!before.is_empty()).then(|| {
                let after = before
                    .iter()
                    .map(|st| {
                        let mut st = st.clone();
                        st.color = hex(&st.color, from, to);
                        st
                    })
                    .collect();
                (d, before, after)
            })
        })
        .collect();
    // text layers' descriptions, in the engine's step
    let texts: Vec<(u32, String)> = e
        .painter
        .layers()
        .iter()
        .filter(|l| !l.props.text.is_empty())
        .filter_map(|l| {
            let mut v: Value = serde_json::from_str(&l.props.text).ok()?;
            recolour_json(&mut v, from, to);
            Some((l.id, v.to_string()))
        })
        .collect();
    if !e.painter.convert_colours_swapping(to, &[], &texts) {
        return Err("the canvas is busy (finish the transform or adjustment first)".into());
    }
    for (d, before, after) in strokes {
        let note = e.lines.edited(d, Some(before), after);
        if e.painter.push_note(note) {
            e.painter.join_last_edits();
        }
    }
    // layer styles' colours, joined to the step (only ones that change)
    let styled: Vec<(u32, brush::LayerProps)> = e
        .painter
        .layers()
        .iter()
        .filter_map(|l| {
            let mut p = l.props.clone();
            p.style.map_colours(|c| rgb(c, from, to));
            (p.style != l.props.style).then_some((l.id, p))
        })
        .collect();
    for (id, props) in styled {
        if e.painter.set_layer_props(id, props, true) {
            e.painter.join_last_edits();
        }
    }
    // adjustment layers' gradient maps (their stops are `#rrggbb`), joined to the step
    let maps: Vec<(u32, String)> = e
        .painter
        .layers()
        .iter()
        .filter(|l| l.props.adjust.is_some() && !l.props.adjust_spec.is_empty())
        .filter_map(|l| {
            let mut v: Value = serde_json::from_str(&l.props.adjust_spec).ok()?;
            let map = v.get_mut("map").filter(|m| m.is_array())?;
            let before = map.clone();
            recolour_json(map, from, to);
            (*map != before).then(|| (l.id, v.to_string()))
        })
        .collect();
    for (id, spec) in maps {
        let adj = super::files::spec::colour_adjust(&spec);
        if e.painter.adjustment_preview(id, adj, &spec) && e.painter.adjustment_commit() {
            e.painter.join_last_edits();
        }
    }
    // the current colour and the palettes (the app's, not the drawing's)
    let rgba = |c: [f32; 4]| {
        let [r, g, b] = rgb([c[0], c[1], c[2]], from, to);
        [r, g, b, c[3]]
    };
    s.colour = rgba(s.colour);
    for (_, c) in &mut s.palette {
        *c = rgba(*c);
    }
    for (_, list) in &mut s.palettes {
        for (_, c) in list {
            *c = rgba(*c);
        }
    }
    frames::history::record(e, s, true);
    s.project.unsaved = true;
    s.project.note = format!("Colours: {}", to.label());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_convert_and_other_text_stays() {
        assert_eq!(hex("#ff0000", Space::Srgb, Space::DisplayP3), "#ea3323");
        assert_eq!(hex("#ff000080", Space::Srgb, Space::DisplayP3), "#ea332380");
        assert_eq!(hex("#808080", Space::Srgb, Space::DisplayP3), "#808080");
        assert_eq!(hex("red", Space::Srgb, Space::DisplayP3), "red");
        assert_eq!(hex("#zzzzzz", Space::Srgb, Space::DisplayP3), "#zzzzzz");
        let mut v: Value =
            serde_json::from_str(r##"{"color":"#FF0000","box":[1,2],"s":{"c":"#ff0000"}}"##)
                .unwrap();
        recolour_json(&mut v, Space::Srgb, Space::DisplayP3);
        assert_eq!(v["color"], "#ea3323");
        assert_eq!(v["s"]["c"], "#ea3323");
        assert_eq!(v["box"][1], 2);
    }
}
