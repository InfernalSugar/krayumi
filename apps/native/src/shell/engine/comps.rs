//! Layer comps (Photoshop's): named sets of how the layers show (eye, opacity, blend
//! mode), kept with the project; applying one sets every layer it knows at once, as one
//! undo step. For trying versions of a picture (day / night, with or without a
//! background) without making copies of it.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::Engine;
use crate::state::State;

/// Most comps a project keeps.
pub const MAX_COMPS: usize = 50;

/// How one layer shows in a comp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompLayer {
    pub visible: bool,
    /// 0–1
    pub opacity: f32,
    pub blend: brush::Blend,
}

/// A layer comp: its name, and how each layer it knows shows (by the painter's ids).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Comp {
    pub name: String,
    pub layers: BTreeMap<u32, CompLayer>,
}

/// How the layers show now, as a comp named `name`.
pub fn capture(e: &Engine, name: &str) -> Comp {
    Comp {
        name: name.chars().take(60).collect(),
        layers: e
            .painter
            .layers()
            .iter()
            .filter(|l| !e.frames.previews.contains(&l.id))
            .map(|l| {
                (
                    l.id,
                    CompLayer {
                        visible: l.props.visible,
                        opacity: l.props.opacity,
                        blend: l.props.blend,
                    },
                )
            })
            .collect(),
    }
}

/// A name for a new comp: "Comp n", the first not taken.
pub fn next_name(s: &State) -> String {
    (1..)
        .map(|n| format!("Comp {n}"))
        .find(|n| !s.comps.iter().any(|c| &c.name == n))
        .unwrap_or_default()
}

/// Add a comp of how the layers show now. False when there are already [`MAX_COMPS`].
pub fn add(e: &Engine, s: &mut State) -> bool {
    if s.comps.len() >= MAX_COMPS {
        s.project.note = format!("A project keeps at most {MAX_COMPS} layer comps.");
        return false;
    }
    let name = next_name(s);
    s.comps.push(capture(e, &name));
    s.comp_on = Some(s.comps.len() - 1);
    s.project.unsaved = true;
    true
}

/// Comp `i` takes how the layers show now (its name stays).
pub fn update(e: &Engine, s: &mut State, i: usize) {
    if let Some(c) = s.comps.get(i) {
        let name = c.name.clone();
        s.comps[i] = capture(e, &name);
        s.comp_on = Some(i);
        s.project.unsaved = true;
    }
}

/// Show comp `i`: every layer it knows that's still here takes its eye, opacity and blend
/// mode (layers it doesn't know stay as they are). One undo step; false if nothing changed.
pub fn apply(e: &mut Engine, s: &mut State, i: usize) -> bool {
    let Some(c) = s.comps.get(i).cloned() else {
        return false;
    };
    let mut steps = 0;
    let layers: Vec<(u32, brush::LayerProps)> = e
        .painter
        .layers()
        .iter()
        .map(|l| (l.id, l.props.clone()))
        .collect();
    for (id, mut p) in layers {
        let Some(cl) = c.layers.get(&id) else {
            continue;
        };
        if (p.visible, p.blend) == (cl.visible, cl.blend) && (p.opacity - cl.opacity).abs() < 1e-4 {
            continue;
        }
        p.visible = cl.visible;
        p.opacity = cl.opacity.clamp(0.0, 1.0);
        p.blend = cl.blend;
        if e.painter.set_layer_props(id, p, true) {
            steps += 1;
            if steps > 1 {
                e.painter.join_last_edits();
            }
        }
    }
    s.comp_on = Some(i);
    if steps > 0 {
        super::frames::sync(e, s);
        s.project.unsaved = true;
    }
    steps > 0
}

/// The comps card's actions ([`crate::shell::comps_ui`]).
pub fn act(e: &mut Engine, s: &mut State, name: &str) {
    use crate::shell::comps_ui::{ADD, APPLY, UPDATE};
    if name == ADD {
        add(e, s);
    } else if let Some(i) = name.strip_prefix(APPLY).and_then(|i| i.parse().ok()) {
        apply(e, s, i);
    } else if let Some(i) = name.strip_prefix(UPDATE).and_then(|i| i.parse().ok()) {
        update(e, s, i);
    }
}

/// The comps as the file keeps them (`extra.layerComps`), by the file's layer ids
/// (`fid`; layers without one are left out).
pub fn to_json(comps: &[Comp], fid: impl Fn(u32) -> u32) -> Value {
    Value::Array(
        comps
            .iter()
            .map(|c| {
                let layers: serde_json::Map<String, Value> = c
                    .layers
                    .iter()
                    .filter_map(|(id, l)| {
                        let f = fid(*id);
                        (f != 0).then(|| {
                            (
                                f.to_string(),
                                json!({
                                    "visible": l.visible,
                                    "opacity": (l.opacity * 1000.0).round() / 1000.0,
                                    "blend": l.blend.as_str(),
                                }),
                            )
                        })
                    })
                    .collect();
                json!({ "name": c.name, "layers": layers })
            })
            .collect(),
    )
}

/// The comps read from the file (`extra.layerComps`), by the painter's ids (`pid`: the
/// file's id → the painter's, None: not here). Damaged entries are left out.
pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> Vec<Comp> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|c| {
            let name: String = c.get("name")?.as_str()?.chars().take(60).collect();
            let layers = c
                .get("layers")?
                .as_object()?
                .iter()
                .filter_map(|(k, l)| {
                    let id = pid(k.parse().ok()?)?;
                    let opacity = l.get("opacity")?.as_f64()? as f32;
                    if !opacity.is_finite() {
                        return None;
                    }
                    Some((
                        id,
                        CompLayer {
                            visible: l.get("visible")?.as_bool()?,
                            opacity: opacity.clamp(0.0, 1.0),
                            blend: brush::Blend::parse(l.get("blend")?.as_str()?)?,
                        },
                    ))
                })
                .collect();
            Some(Comp { name, layers })
        })
        .take(MAX_COMPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comps_go_through_the_file_by_its_ids() {
        let mut layers = BTreeMap::new();
        layers.insert(
            7,
            CompLayer {
                visible: false,
                opacity: 0.5,
                blend: brush::Blend::Multiply,
            },
        );
        layers.insert(
            9,
            CompLayer {
                visible: true,
                opacity: 1.0,
                blend: brush::Blend::Normal,
            },
        );
        let comps = vec![Comp {
            name: "Night".into(),
            layers,
        }];
        // painter 7 → file 1; painter 9 has no file id (left out)
        let v = to_json(&comps, |p| if p == 7 { 1 } else { 0 });
        assert_eq!(v[0]["layers"].as_object().unwrap().len(), 1);
        let back = from_json(Some(&v), |f| (f == 1).then_some(70));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Night");
        assert_eq!(back[0].layers[&70], comps[0].layers[&7]);
    }

    #[test]
    fn damaged_comps_are_left_out() {
        let v = json!([
            { "name": "ok", "layers": { "1": { "visible": true, "opacity": 2, "blend": "screen" } } },
            { "name": 5, "layers": {} },
            { "name": "bad layer", "layers": { "x": {}, "1": { "visible": true, "opacity": 1, "blend": "nope" } } },
            "junk",
        ]);
        let back = from_json(Some(&v), Some);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].layers[&1].opacity, 1.0);
        assert!(back[1].layers.is_empty());
        assert!(from_json(None, Some).is_empty());
    }
}
