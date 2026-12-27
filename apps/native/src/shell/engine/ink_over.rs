//! Ink over the rough (S20-T10): one action sets up a rough for inking. The rough fades,
//! turns blue (an inner colour overlay, so its pixels never change) and locks; a vector layer
//! comes above it in the Clean-up stage; the Brush picks the Clean-up pen with the Line art
//! steady preset. One undo step. Put the rough back gives the rough its opacity, colour,
//! lock and stage as they were, keeping the ink.
//!
//! What the rough was is kept with the project (`extra.inkOver`, by the file's layer ids),
//! so it can be put back after the project is opened again.

use serde_json::{Value, json};

use super::Engine;
use super::tools::colour;
use crate::state::{State, Tool};

/// The layer menu's items.
pub const ITEM: &str = "Ink over the rough";
pub const OFF_ITEM: &str = "Put the rough back";
/// Their actions (on the active layer).
pub const OP: &str = "Layer: ink over the rough";
pub const OFF_OP: &str = "Layer: put the rough back";
/// How faint the rough shows under the ink.
pub const ROUGH_OPACITY: f32 = 0.35;
/// Its blue, as a non-photo blue pencil.
pub const BLUE: [f32; 3] = [0.29, 0.56, 0.93];
/// The brush the ink layer starts with.
pub const PEN: &str = "pencilpilot-clean-up-pen";

/// A rough being inked over: what it was before, and its ink layer (painter ids).
#[derive(Debug, Clone, PartialEq)]
pub struct InkOver {
    pub rough: u32,
    pub ink: u32,
    pub opacity: f32,
    pub locked: bool,
    /// its own colour overlay before (on, colour, opacity)
    pub overlay: (bool, [f32; 3], f32),
    /// its stage before (None: it had none)
    pub stage: Option<String>,
}

/// The entry for layer `id`: the rough or its ink, while the rough still shows blue.
pub fn entry_of(e: &Engine, s: &State, id: u32) -> Option<usize> {
    s.ink_overs.iter().position(|o| {
        (o.rough == id || o.ink == id)
            && e.painter.layers().iter().any(|l| {
                l.id == o.rough
                    && l.props.style.inner.colour.on
                    && l.props.style.inner.colour.colour == BLUE
            })
    })
}

/// Forgets roughs no longer blue (undone, or changed by hand); each loop.
pub fn prune(e: &Engine, s: &mut State) {
    if s.ink_overs.is_empty() {
        return;
    }
    s.ink_overs.retain(|o| {
        e.painter.layers().iter().any(|l| {
            l.id == o.rough
                && l.props.style.inner.colour.on
                && l.props.style.inner.colour.colour == BLUE
        })
    });
}

/// What the layer menu offers for the layer at timeline row `i`: Ink over the rough (on
/// a plain painted layer), Put the rough back (on an inked-over rough or its ink), or
/// neither.
pub fn menu_item(s: &State, i: usize) -> Option<&'static str> {
    let l = s.layers.get(i)?;
    let id = s.sheet.tracks.get(i)?.layer;
    if s.ink_overs.iter().any(|o| o.rough == id || o.ink == id) {
        Some(OFF_ITEM)
    } else if !(l.lines || l.text || l.adjust || l.fill || l.shape) {
        Some(ITEM)
    } else {
        None
    }
}

/// Whether the layer menu offers Ink over the rough for this layer: a plain painted layer
/// not already being inked over.
pub fn offered(e: &Engine, s: &State, id: u32) -> bool {
    entry_of(e, s, id).is_none()
        && e.painter.layers().iter().any(|l| {
            l.id == id && !l.props.lines && l.props.text.is_empty() && l.props.adjust.is_none()
        })
}

/// Ink over the active layer: see the module.
pub fn start(e: &mut Engine, s: &mut State) {
    let rough = e.painter.active_layer();
    if !offered(e, s, rough) {
        s.project.note = "Pick the rough's layer (a painted layer) to ink over it.".into();
        return;
    }
    let Some(l) = e.painter.layers().iter().find(|l| l.id == rough) else {
        return;
    };
    let name = l.props.name.clone();
    let mut p = l.props.clone();
    let was = InkOver {
        rough,
        ink: 0,
        opacity: p.opacity,
        locked: p.locked,
        overlay: (
            p.style.inner.colour.on,
            p.style.inner.colour.colour,
            p.style.inner.colour.opacity,
        ),
        stage: s.stages.get(&rough).cloned(),
    };
    let depth = e.painter.undo_depth();
    p.opacity = ROUGH_OPACITY;
    p.locked = true;
    p.style.inner.colour.on = true;
    p.style.inner.colour.colour = BLUE;
    p.style.inner.colour.opacity = 1.0;
    e.painter.set_layer_props(rough, p, true);
    colour::activate(e, s, rough);
    let ink = e.painter.add_line_layer(&format!("Ink ({name})"));
    if ink == 0 {
        s.project.note = "There's no room for another layer.".into();
    }
    super::frames::sync(e, s);
    s.stages.insert(rough, "rough".into());
    if ink != 0 {
        s.stages.insert(ink, "clean".into());
    }
    // all of it one step
    while e.painter.undo_depth() > depth + 1 && e.painter.join_last_edits() {}
    e.frames.undo.join = true;
    if ink != 0 {
        colour::activate(e, s, ink);
    }
    s.ink_overs.retain(|o| o.rough != rough);
    s.ink_overs.push(InkOver { ink, ..was });
    s.tool = Tool::Brush;
    if crate::shell::engine::brushes::parsed(PEN).is_some() {
        s.brush_id = PEN.into();
    }
    crate::shell::engine::brushes::steady::pick(s, "Line art");
    s.inked_over += 1;
    s.project.note = format!(
        "Ink on “Ink ({name})”: the rough is faint, blue and locked under it. Layer menu › {OFF_ITEM} gives it back."
    );
}

/// Puts the rough of the active layer (the rough or its ink) back as it was: see the
/// module. One undo step; the ink stays.
pub fn stop(e: &mut Engine, s: &mut State) {
    let id = e.painter.active_layer();
    let Some(i) = entry_of(e, s, id) else {
        return;
    };
    let o = s.ink_overs.remove(i);
    let Some(l) = e.painter.layers().iter().find(|l| l.id == o.rough) else {
        return;
    };
    let mut p = l.props.clone();
    p.opacity = o.opacity;
    p.locked = o.locked;
    p.style.inner.colour.on = o.overlay.0;
    p.style.inner.colour.colour = o.overlay.1;
    p.style.inner.colour.opacity = o.overlay.2;
    e.painter.set_layer_props(o.rough, p, true);
    match o.stage {
        Some(st) => s.stages.insert(o.rough, st),
        None => s.stages.remove(&o.rough),
    };
    e.frames.undo.join = true;
    super::frames::sync(e, s);
    s.project.note = "The rough is back as it was; the ink stays.".into();
}

/// The menu's and the Help's actions; false when `name` isn't one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OP => start(e, s),
        OFF_OP => stop(e, s),
        _ => return false,
    }
    true
}

/// For the project file (by the file's layer ids).
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<Value> {
    let list: Vec<Value> = s
        .ink_overs
        .iter()
        .filter_map(|o| {
            Some(json!({
                "rough": fid(o.rough)?,
                "ink": fid(o.ink).unwrap_or(0),
                "opacity": o.opacity,
                "locked": o.locked,
                "overlay": [o.overlay.0, o.overlay.1, o.overlay.2],
                "stage": o.stage,
            }))
        })
        .collect();
    (!list.is_empty()).then_some(Value::Array(list))
}

/// From the project file (`pid`: a file's layer id → the painter's).
pub fn from_json(v: Option<&Value>, pid: impl Fn(u32) -> Option<u32>) -> Vec<InkOver> {
    let Some(a) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    a.iter()
        .filter_map(|o| {
            let id = |k: &str| u32::try_from(o.get(k)?.as_u64()?).ok();
            let ov = o.get("overlay")?.as_array()?;
            let c = ov.get(1)?.as_array()?;
            let f = |v: Option<&Value>| v.and_then(Value::as_f64).map(|x| x as f32);
            let colour = [f(c.first())?, f(c.get(1))?, f(c.get(2))?];
            let opacity = f(o.get("opacity"))?;
            Some(InkOver {
                rough: pid(id("rough")?)?,
                ink: id("ink").and_then(&pid).unwrap_or(0),
                opacity: if opacity.is_finite() {
                    opacity.clamp(0.0, 1.0)
                } else {
                    1.0
                },
                locked: o.get("locked")?.as_bool()?,
                overlay: (
                    ov.first()?.as_bool()?,
                    colour.map(|x| {
                        if x.is_finite() {
                            x.clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    }),
                    f(ov.get(2))?.clamp(0.0, 1.0),
                ),
                stage: o
                    .get("stage")
                    .and_then(Value::as_str)
                    .filter(|st| ppstudio::STAGES.contains(st))
                    .map(str::to_string),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::state::Action;

    fn engine() -> (Engine, State) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.frame = 0;
        s.onion = false;
        let mut e = Engine::new(200, 150);
        e.tick(&mut s, Instant::now());
        (e, s)
    }

    fn props(e: &Engine, id: u32) -> brush::LayerProps {
        e.painter
            .layers()
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .props
            .clone()
    }

    #[test]
    fn one_action_sets_up_the_rough_the_ink_and_the_pen_and_one_undo_takes_it_back() {
        let (mut e, mut s) = engine();
        let rough = e.painter.active_layer();
        let before = props(&e, rough);
        let layers = e.painter.layers().len();
        let steps = e.painter.history_steps().0.len();
        assert!(e.apply(&mut s, &Action::Other(OP.into())));
        e.tick(&mut s, Instant::now());
        let p = props(&e, rough);
        assert_eq!(p.opacity, ROUGH_OPACITY);
        assert!(p.locked);
        assert!(p.style.inner.colour.on && p.style.inner.colour.colour == BLUE);
        assert_eq!(e.painter.layers().len(), layers + 1);
        let ink = e.painter.active_layer();
        assert_ne!(ink, rough);
        assert!(props(&e, ink).lines, "a vector layer");
        // above the rough
        let at = |id: u32| e.painter.layers().iter().position(|l| l.id == id).unwrap();
        assert_eq!(at(ink), at(rough) + 1);
        assert_eq!(s.stages.get(&ink).map(String::as_str), Some("clean"));
        assert_eq!(s.stages.get(&rough).map(String::as_str), Some("rough"));
        assert_eq!(s.tool, Tool::Brush);
        assert_eq!(s.brush_id, PEN);
        assert!(s.settings.ink_snap, "the Line art preset");
        assert_eq!(e.painter.history_steps().0.len(), steps + 1, "one step");
        // one undo: the rough as it was, no ink layer
        assert!(e.apply(&mut s, &Action::Undo));
        e.tick(&mut s, Instant::now());
        assert_eq!(props(&e, rough), before);
        assert_eq!(e.painter.layers().len(), layers);
    }

    #[test]
    fn putting_the_rough_back_keeps_the_ink() {
        let (mut e, mut s) = engine();
        let rough = e.painter.active_layer();
        let before = props(&e, rough);
        e.apply(&mut s, &Action::Other(OP.into()));
        let ink = e.painter.active_layer();
        assert!(entry_of(&e, &s, ink).is_some());
        assert!(!offered(&e, &s, rough), "not twice");
        e.apply(&mut s, &Action::Other(OFF_OP.into()));
        e.tick(&mut s, Instant::now());
        assert_eq!(props(&e, rough), before, "the rough as it was");
        assert!(!s.stages.contains_key(&rough), "and its stage");
        assert!(
            e.painter.layers().iter().any(|l| l.id == ink),
            "the ink stays"
        );
        assert!(s.ink_overs.is_empty());
        assert!(offered(&e, &s, rough), "it can be inked over again");
    }

    #[test]
    fn what_the_rough_was_goes_through_the_file() {
        let (mut e, mut s) = engine();
        e.apply(&mut s, &Action::Other(OP.into()));
        let v = to_json(&s, Some).unwrap();
        let back = from_json(Some(&v), Some);
        assert_eq!(back, s.ink_overs);
        // a layer that's gone, odd numbers: left out or kept in range
        let odd = json!([{"rough": 9, "ink": 0, "opacity": 5.0, "locked": false,
            "overlay": [false, [2.0, 0.0, 0.0], 1.0], "stage": "nonsense"}]);
        let got = from_json(Some(&odd), Some);
        assert_eq!(got[0].opacity, 1.0);
        assert_eq!(got[0].overlay.1, [1.0, 0.0, 0.0]);
        assert_eq!(got[0].stage, None);
        assert!(from_json(Some(&odd), |_| None).is_empty());
    }
}
