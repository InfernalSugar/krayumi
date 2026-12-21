//! The brush creator (the current app's `BrushCreator`, `TexturePicker`, `BrushPreview` and
//! `BrushTestPad`): a window over the studio with a brush's settings in groups, a sample
//! stroke drawn again as they change, and a little canvas to try it on. Nothing changes in
//! My brushes until Save.
//!
//! Its texture part ([`texture_picker`]) is also the Brushes panel's Texture & shape window
//! ([`texture_window`]), which changes the brush in use straight away.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};
use serde_json::{Map, Value, json};

use super::dialog::{self, Ask, Asked};
use super::engine::brushes::{self as br, Strands, Texture, Wash, import, mine};
use super::kit;
use crate::state::State;

/// The window's size (the current app's: 1120 × 800 at most).
const SIZE: (f32, f32) = (1120.0, 800.0);
/// The sample stroke's and the try-it canvas's sizes.
const PREVIEW: (u32, u32) = (480, 120);
const PAD: (u32, u32) = (480, 220);
/// Strands: the most, and how wide the bundle goes (the current app's `STRANDS_MAX`,
/// `STRANDS_SPREAD`), and what they start at (`DEFAULT_STRANDS`, `DEFAULT_WASH`).
const STRANDS_MAX: f32 = 24.0;
const STRANDS_SPREAD: (f32, f32) = (1.0, 30.0);
const DEFAULT_STRANDS: Strands = Strands {
    count: 8,
    spread: 10.0,
    wobble: 0.35,
    taper: 0.6,
};
const DEFAULT_WASH: Wash = Wash {
    edge: 0.5,
    bleed: 0.3,
    granulation: 0.2,
};
const SIZE_RANGE: (f32, f32) = (0.5, 120.0);

/// One setting's slider.
struct Slider {
    key: &'static str,
    label: &'static str,
    left: &'static str,
    right: &'static str,
    min: f32,
    max: f32,
    /// over the logarithm (sizes)
    log: bool,
    show: fn(f32) -> String,
    hint: &'static str,
}

fn pct(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}
fn one(v: f32) -> String {
    format!("{v:.1}")
}

#[allow(clippy::too_many_arguments)]
const fn sl(
    key: &'static str,
    label: &'static str,
    left: &'static str,
    right: &'static str,
    min: f32,
    max: f32,
    show: fn(f32) -> String,
    hint: &'static str,
) -> Slider {
    Slider {
        key,
        label,
        left,
        right,
        min,
        max,
        log: false,
        show,
        hint,
    }
}

/// A group's rows.
enum Row {
    S(Slider),
    Follow,
    Textures,
    Engine,
    Strands,
    Wash,
    Stamp,
    Second,
    GrainMotion,
    Advanced,
}

/// The groups, as the current app's.
fn groups() -> &'static [(&'static str, Vec<Row>)] {
    static G: OnceLock<Vec<(&'static str, Vec<Row>)>> = OnceLock::new();
    G.get_or_init(|| {
        vec![
            (
                "Shape",
                vec![
                    Row::S(Slider {
                        log: true,
                        ..sl(
                            "size",
                            "Size",
                            "Fine",
                            "Big",
                            SIZE_RANGE.0,
                            SIZE_RANGE.1,
                            |v| {
                                if v < 10.0 {
                                    format!("{v:.1} px")
                                } else {
                                    format!("{} px", v.round())
                                }
                            },
                            "Its size at 100% on the size slider.",
                        )
                    }),
                    Row::S(sl(
                        "sizeRandom",
                        "Size wobble",
                        "Even",
                        "Uneven",
                        0.0,
                        1.0,
                        pct,
                        "",
                    )),
                    Row::S(sl("hardness", "Edge", "Soft", "Hard", 0.0, 1.0, pct, "")),
                    Row::S(sl(
                        "roundness",
                        "Tip",
                        "Round",
                        "Flat",
                        1.0,
                        10.0,
                        |v| {
                            if v < 1.05 {
                                "Round".into()
                            } else {
                                format!("{v:.1}× as wide")
                            }
                        },
                        "",
                    )),
                    Row::S(sl(
                        "angle",
                        "Tip angle",
                        "0°",
                        "180°",
                        0.0,
                        180.0,
                        |v| format!("{}°", v.round()),
                        "Turns a flat tip.",
                    )),
                    Row::Follow,
                ],
            ),
            (
                "Stroke",
                vec![
                    Row::S(sl(
                        "spacing", "Spacing", "Dotted", "Smooth", 0.5, 10.0, one, "",
                    )),
                    Row::S(sl(
                        "smoothing",
                        "Smoothing",
                        "Off",
                        "Lots",
                        0.0,
                        10.0,
                        one,
                        "The line trails a little behind the pen, so it comes out smoother.",
                    )),
                    Row::S(sl(
                        "jitter",
                        "Scatter",
                        "Clean",
                        "Scattered",
                        0.0,
                        1.5,
                        pct,
                        "",
                    )),
                    Row::S(sl(
                        "shake",
                        "Shaky line",
                        "Steady",
                        "Shaky",
                        0.0,
                        2.0,
                        pct,
                        "",
                    )),
                ],
            ),
            (
                "Pressure and speed",
                vec![
                    Row::S(sl(
                        "pressureSize",
                        "Press harder → thicker",
                        "Not at all",
                        "A lot",
                        0.0,
                        1.0,
                        pct,
                        "",
                    )),
                    Row::S(sl(
                        "pressureOpacity",
                        "Press harder → darker",
                        "Not at all",
                        "A lot",
                        0.0,
                        1.0,
                        pct,
                        "",
                    )),
                    Row::S(sl(
                        "speedSize",
                        "Draw faster →",
                        "Thinner",
                        "Thicker",
                        -1.0,
                        1.0,
                        |v| {
                            if v.abs() < 0.005 {
                                "No change".into()
                            } else {
                                pct(v.abs())
                            }
                        },
                        "",
                    )),
                    Row::S(sl(
                        "speedOpacity",
                        "Draw faster → lighter",
                        "Not at all",
                        "A lot",
                        0.0,
                        1.0,
                        pct,
                        "Speed is measured on screen, so it feels the same at any zoom.",
                    )),
                    Row::S(sl(
                        "tiltSize",
                        "Lean the pen → wider",
                        "Not at all",
                        "A lot",
                        0.0,
                        1.0,
                        pct,
                        "For pens that tell how far they lean.",
                    )),
                ],
            ),
            (
                "Colour",
                vec![
                    Row::S(sl(
                        "opacity",
                        "Opacity",
                        "See-through",
                        "Solid",
                        0.0,
                        1.0,
                        pct,
                        "Each dab, at full pressure. Dabs overlap, so lines build up darker.",
                    )),
                    Row::S(sl(
                        "smudge",
                        "Blend with the paint underneath",
                        "None",
                        "All blend",
                        0.0,
                        1.0,
                        pct,
                        "",
                    )),
                    Row::S(sl(
                        "smudgeLength",
                        "Carry blended paint",
                        "A little way",
                        "Far",
                        0.0,
                        1.0,
                        pct,
                        "",
                    )),
                    Row::S(sl(
                        "hueJitter",
                        "Colour wobble",
                        "None",
                        "Lots",
                        0.0,
                        0.5,
                        |v| pct(v * 2.0),
                        "Each dab a slightly different colour: try a bright test colour.",
                    )),
                    Row::S(sl(
                        "shadeJitter",
                        "Light and dark wobble",
                        "None",
                        "Lots",
                        0.0,
                        0.5,
                        |v| pct(v * 2.0),
                        "",
                    )),
                    Row::S(sl(
                        "strokeHueJitter",
                        "Colour wobble, per stroke",
                        "None",
                        "Lots",
                        0.0,
                        0.5,
                        |v| pct(v * 2.0),
                        "Each stroke a slightly different colour, even all through: leaves, grass.",
                    )),
                    Row::S(sl(
                        "strokeShadeJitter",
                        "Light and dark wobble, per stroke",
                        "None",
                        "Lots",
                        0.0,
                        0.5,
                        |v| pct(v * 2.0),
                        "",
                    )),
                    Row::S(sl(
                        "pressureColour",
                        "Press harder → second colour",
                        "Not at all",
                        "All the way",
                        0.0,
                        1.0,
                        pct,
                        "Blends to the second colour (the small swatch by the colour in the Colour card).",
                    )),
                    Row::S(sl(
                        "tiltColour",
                        "Lean the pen → second colour",
                        "Not at all",
                        "All the way",
                        0.0,
                        1.0,
                        pct,
                        "For pens that tell how far they lean.",
                    )),
                ],
            ),
            (
                "Wet mix",
                vec![
                    Row::S(sl(
                        "wetCharge",
                        "Paint runs out",
                        "Never",
                        "Soon",
                        0.0,
                        1.0,
                        pct,
                        "A loaded brush paints strongly at first and runs dry along a long stroke.",
                    )),
                    Row::S(sl(
                        "wetDilution",
                        "Dilution",
                        "Pure paint",
                        "Mostly water",
                        0.0,
                        1.0,
                        pct,
                        "Thinner, paler paint. Blend and Carry under Colour pull the paint underneath along.",
                    )),
                ],
            ),
            ("Grain and tip picture", vec![Row::Textures]),
            ("Grain movement", vec![Row::GrainMotion]),
            ("Second brush", vec![Row::Second]),
            ("Engine", vec![Row::Engine]),
            ("Strands", vec![Row::Strands]),
            ("Watercolour", vec![Row::Wash]),
            ("Stamp", vec![Row::Stamp]),
            ("Advanced", vec![Row::Advanced]),
        ]
    })
}

/// A picture being drawn off the window's thread (it lands here).
type Drawn = Arc<Mutex<Option<Vec<u8>>>>;

/// The sample stroke, drawn off the window's thread.
#[derive(Default)]
struct Preview {
    /// what the shown picture is of
    shown: String,
    px: Option<Arc<Vec<u8>>>,
    /// a picture being drawn, and what of
    job: Option<(String, Drawn)>,
}

/// The try-it canvas.
struct Pad {
    painter: brush::Painter,
    /// the brush set up, and what it was set up from
    brush: Option<(String, hokusai::Brush)>,
    stroking: bool,
    last: Instant,
    /// changes each time it's painted on (its picture is put up again)
    rev: u64,
}

/// A picture asked for (a tip or a grain), and its file dialog.
type AskedPic = (&'static str, Arc<Mutex<Asked>>);

/// The creator, while open.
#[derive(Clone)]
pub struct Creator {
    pub title: String,
    /// one of My brushes being edited (its id)
    pub editing: Option<mine::Custom>,
    pub base: String,
    base_name: String,
    fresh: bool,
    /// the brush file it starts from
    source: String,
    /// the settings as the brush came, as the window opened, and changes saved before
    original: Map<String, Value>,
    opened: Map<String, Value>,
    kept: Map<String, Value>,
    /// the settings now
    pub t: Map<String, Value>,
    pub tex: Texture,
    wash_shown: Wash,
    strands_shown: Strands,
    pub name: String,
    pub group: usize,
    confirm_delete: bool,
    /// the try-it colour
    pub colour: [u8; 3],
    note: String,
    asked: Option<AskedPic>,
    preview: Rc<RefCell<Preview>>,
    pad: Rc<RefCell<Option<Pad>>>,
    /// the window showed at the last pass
    was: bool,
    /// where its buttons and canvas were drawn at the last pass
    pub hits: Vec<(String, Rect)>,
    /// the Advanced page's picks
    pub adv: crate::shell::creator_advanced::AdvancedUi,
}

impl std::fmt::Debug for Creator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Creator")
            .field("title", &self.title)
            .field("base", &self.base)
            .field("group", &self.group)
            .finish_non_exhaustive()
    }
}

/// A number among the settings.
fn num(t: &Map<String, Value>, k: &str) -> f32 {
    t.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

impl Creator {
    /// Opened on brush `start`: one of My brushes (edited), a bundled one (made one's own),
    /// or none (a new brush, from a plain round one).
    pub fn new(start: Option<&str>) -> Creator {
        let editing = start.filter(|s| br::is_custom(s)).and_then(mine::get);
        let base = editing
            .as_ref()
            .map(|e| e.base.clone())
            .or_else(|| start.map(String::from))
            .unwrap_or_else(|| mine::NEW_BRUSH_BASE.into());
        let base_name = br::bundled(&base).map_or("Brush", |b| b.name).to_string();
        let fresh = start.is_none();
        let source = editing
            .as_ref()
            .and_then(|e| e.source.clone())
            .or_else(|| br::bundled(&base).map(|b| b.myb.to_string()))
            .unwrap_or_default();
        let original = mine::tweaks_of(&source);
        let kept = editing
            .as_ref()
            .map(|e| e.tweaks.clone())
            .unwrap_or_default();
        let opened = if editing.is_some() {
            mine::tweaks_of(&mine::apply_tweaks(&source, &kept))
        } else {
            original.clone()
        };
        let tex = if fresh {
            Texture::default()
        } else {
            br::texture(editing.as_ref().map_or(base.as_str(), |e| e.id.as_str()))
        };
        let title = if fresh {
            "New brush".to_string()
        } else if let Some(e) = &editing {
            format!("Edit “{}”", e.name)
        } else {
            format!("Make “{base_name}” your own")
        };
        let name = match (&editing, fresh) {
            (Some(e), _) => e.name.clone(),
            (None, true) => "My brush".into(),
            (None, false) => format!("My {base_name}"),
        };
        Creator {
            title,
            wash_shown: tex.wash.unwrap_or(DEFAULT_WASH),
            strands_shown: tex
                .strands
                .filter(|s| s.count >= 2)
                .unwrap_or(DEFAULT_STRANDS),
            editing,
            base,
            base_name,
            fresh,
            source,
            t: opened.clone(),
            original,
            opened,
            kept,
            tex,
            name,
            group: 0,
            confirm_delete: false,
            colour: [0x16, 0x16, 0x1a],
            note: String::new(),
            asked: None,
            preview: Default::default(),
            pad: Default::default(),
            was: false,
            hits: Vec::new(),
            adv: Default::default(),
        }
    }

    /// What Save keeps: the changes saved before, and those made here (the current app's
    /// `changedTweaks`: opacity and its pressure curve go together).
    pub fn tweaks(&self) -> Map<String, Value> {
        let mut out = self.kept.clone();
        let mut changed = Map::new();
        for (k, b) in &self.t {
            let a = self.opened.get(k);
            let differs = match (a, b) {
                (Some(Value::Bool(a)), Value::Bool(b)) => a != b,
                (Some(a), b) => match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() > 1e-6,
                    _ => a != b,
                },
                (None, _) => true,
            };
            if differs {
                changed.insert(k.clone(), b.clone());
            }
        }
        if changed.contains_key("opacity") || changed.contains_key("pressureOpacity") {
            for k in ["opacity", "pressureOpacity"] {
                if let Some(v) = self.t.get(k) {
                    changed.insert(k.into(), v.clone());
                }
            }
        }
        out.extend(changed);
        // (the Advanced page's settings all reset: none kept from before either)
        if !self.t.contains_key("advanced") {
            out.remove("advanced");
        }
        out
    }

    /// The brush as set now, as the canvas loads it.
    pub fn myb(&self) -> String {
        mine::apply_tweaks(&self.source, &self.tweaks())
    }

    /// Kept in My brushes (as a copy: a new one); returns its id.
    pub fn save(&self, copy: bool) -> String {
        let mut n = self.name.trim().to_string();
        if n.is_empty() {
            n = "My brush".into();
        }
        if copy && self.editing.as_ref().is_some_and(|e| e.name == n) {
            n = format!("{n} copy");
        }
        let id = match (&self.editing, copy) {
            (Some(e), false) => e.id.clone(),
            _ => String::new(),
        };
        let b = mine::save(mine::Custom {
            id,
            name: n,
            base: self.base.clone(),
            tweaks: self.tweaks(),
            source: self.editing.as_ref().and_then(|e| e.source.clone()),
        });
        mine::set_texture_of(&b.id, Some(self.tex.clone()));
        b.id
    }

    /// Back to the brush as it came (changes saved before too).
    pub fn start_over(&mut self) {
        self.kept.clear();
        self.opened = self.original.clone();
        self.t = self.original.clone();
    }

    fn set(&mut self, k: &str, v: f32) {
        self.t
            .insert(k.into(), json!(((v as f64) * 1e4).round() / 1e4));
    }

    fn set_wash(&mut self, on: bool) {
        self.tex.wash = on.then_some(self.wash_shown);
    }

    fn set_strands(&mut self, on: bool) {
        self.tex.strands = on.then_some(self.strands_shown);
    }
}

// ---- the window ----

/// The creator, when open (drawn over everything).
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let Some(mut c) = s.panel.picker.creator.take() else {
        return;
    };
    let mut open = true;
    let mut was = c.was;
    let mut done: Option<Option<String>> = None;
    let title = c.title.clone();
    c.hits.clear();
    let inner = kit::modal_content(win, SIZE);
    kit::modal(
        f,
        "dialog/brush-creator",
        &mut open,
        &mut was,
        win,
        SIZE,
        &title,
        |f| {
            let _ = f.alloc(0.0, inner.h);
            done = body(f, inner, &mut c, s);
        },
    );
    c.was = was;
    match done {
        Some(pick) => {
            f.close();
            if let Some(id) = pick {
                br::pick(s, &id);
                s.panel.picker.category = "mine".into();
                s.panel.picker.query.clear();
            }
        }
        None if open => s.panel.picker.creator = Some(c),
        None => {}
    }
}

/// The window's content in `r`. Some when it closes (Some(id): the brush to use now).
fn body(f: &mut Frame, r: Rect, c: &mut Creator, s: &mut State) -> Option<Option<String>> {
    let t = f.theme();
    // the name, at the top
    let top = Rect::new(r.x, r.y, r.w, 44.0);
    let l = f.lay_out("Name", &Style::body(13.0, t.ink).weight(600), None);
    f.put_text(&l, top.x, top.y + (44.0 - l.height) / 2.0);
    f.row_in(
        Rect::new(top.x + l.width + 12.0, top.y, 320.0, 44.0),
        0.0,
        |f| {
            f.text_field("creator/name", &mut c.name, "Brush name", 320.0);
        },
    );
    if c.name.chars().count() > 40 {
        c.name = c.name.chars().take(40).collect();
    }
    let foot_h = 44.0;
    let mid = Rect::new(
        r.x,
        top.bottom() + 14.0,
        r.w,
        r.h - 44.0 - 14.0 - foot_h - 14.0,
    );
    // the groups (left), the settings (middle), the preview and try-it canvas (right)
    let gw = 190.0;
    let tw = (PREVIEW.0 as f32).min((mid.w - gw - 300.0).max(220.0));
    let gr = Rect::new(mid.x, mid.y, gw, mid.h);
    let sr = Rect::new(gr.right() + 16.0, mid.y, mid.w - gw - tw - 40.0, mid.h);
    let tr = Rect::new(sr.right() + 24.0, mid.y, tw, mid.h);
    // (closer together in a short window: Back to… keeps its place under them)
    let step = ((gr.h - 60.0) / groups().len() as f32).clamp(28.0, 42.0);
    for (i, (name, _)) in groups().iter().enumerate() {
        let b = Rect::new(gr.x, gr.y + i as f32 * step, gr.w, step - 4.0);
        c.hits.push((format!("creator/group/{i}"), b));
        let res = f.interact(id(&format!("creator/group/{i}")), b);
        let on = c.group == i;
        if on || res.hovered {
            f.put(
                Quad::rect(
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    alpha(t.ink, if on { 0.1 } else { 0.05 }),
                )
                .radius(10.0),
            );
        }
        let l = f.lay_out(
            name,
            &Style::body(14.0, t.ink).weight(if on { 700 } else { 500 }),
            Some(b.w - 20.0),
        );
        f.put_text(&l, b.x + 12.0, b.y + (b.h - l.height) / 2.0);
        if res.clicked {
            c.group = i;
        }
    }
    settings(f, sr, c);
    try_it(f, tr, c);
    // the buttons, at the bottom
    let fr = Rect::new(r.x, r.bottom() - foot_h, r.w, foot_h);
    let mut x = fr.x;
    let mut out = None;
    // (where each button is: tests press them)
    let placed: RefCell<Vec<(String, Rect)>> = RefCell::new(Vec::new());
    let left = |f: &mut Frame, x: &mut f32, name: &str, text: &str| -> bool {
        let w = kit::pill_width(f, text);
        let b = Rect::new(*x, fr.y, w, foot_h);
        placed.borrow_mut().push((name.into(), b));
        *x += w + 8.0;
        kit::pill(f, name, b, text, Kind::Ghost, true)
    };
    if let Some(e) = c.editing.clone() {
        if c.confirm_delete {
            let l = f.lay_out(
                "Delete this brush?",
                &Style::body(14.0, t.coral).weight(700),
                None,
            );
            f.put_text(&l, x, fr.y + (foot_h - l.height) / 2.0);
            x += l.width + 12.0;
            if left(f, &mut x, "creator/delete-yes", "Delete") {
                super::brushes_ui::menu_picked(s, &e.id, "Delete");
                out = Some(Some(e.base.clone()));
            }
            if left(f, &mut x, "creator/delete-no", "Keep") {
                c.confirm_delete = false;
            }
        } else if left(f, &mut x, "creator/delete", "Delete brush") {
            c.confirm_delete = true;
        }
    }
    let back = if c.editing.is_some() || c.fresh {
        "Start over".to_string()
    } else {
        format!("Back to {}", c.base_name)
    };
    if left(f, &mut x, "creator/start-over", &back) {
        c.start_over();
    }
    let mut x = fr.right();
    let mut right = |f: &mut Frame, name: &str, text: &str, kind: Kind| -> bool {
        let w = kit::pill_width(f, text);
        x -= w;
        let b = Rect::new(x, fr.y, w, foot_h);
        placed.borrow_mut().push((name.into(), b));
        x -= 8.0;
        kit::pill(f, name, b, text, kind, true)
    };
    let editing = c.editing.is_some();
    if right(
        f,
        "creator/save",
        if editing {
            "Save"
        } else {
            "Save to My brushes"
        },
        Kind::Primary,
    ) {
        out = Some(Some(c.save(false)));
    }
    if editing && right(f, "creator/save-copy", "Save as a copy", Kind::Ghost) {
        out = Some(Some(c.save(true)));
    }
    if right(f, "creator/cancel", "Cancel", Kind::Ghost) {
        out = Some(None);
    }
    c.hits.extend(placed.into_inner());
    out
}

/// Which group is the textures' (checks).
#[cfg(test)]
/// The Advanced page's place among the groups.
pub fn advanced_group() -> usize {
    groups()
        .iter()
        .position(|(_, rows)| matches!(rows.first(), Some(Row::Advanced)))
        .unwrap()
}

pub fn texture_group() -> usize {
    groups()
        .iter()
        .position(|(_, rows)| matches!(rows.first(), Some(Row::Textures)))
        .unwrap_or(0)
}

/// The shown group's settings in `r`.
fn settings(f: &mut Frame, r: Rect, c: &mut Creator) {
    let t = f.theme();
    let (title, rows) = &groups()[c.group.min(groups().len() - 1)];
    let l = f.lay_out(title, &Style::display(20.0, t.ink).weight(800), None);
    f.put_text(&l, r.x, r.y);
    let area = Rect::new(r.x, r.y + l.height + 12.0, r.w, r.h - l.height - 12.0);
    if matches!(rows.first(), Some(Row::Textures)) {
        let mut tex = c.tex.clone();
        let mut note = std::mem::take(&mut c.note);
        if texture_picker(f, area, "creator", &mut tex, &mut c.asked, &mut note, None) {
            c.tex = tex;
        }
        c.note = note;
        return;
    }
    // (a group taller than the window scrolls: its height as the last pass laid it out)
    let key = format!("creator/settings/{}", c.group);
    let content = f.value(&format!("{key}/h"), 0.0);
    let max = (content - area.h).max(0.0);
    let off = f.glide_scroll(&key, area, max, true);
    let start = f.here();
    let mut y = area.y - off;
    f.reach_only_in(area, |f| group_rows(f, &mut y, area, rows, c));
    f.set_value(&format!("{key}/h"), y + off - area.y);
    // (slider knobs and focus rings reach a little past the column's sides)
    f.clip_from(
        start,
        Rect::new(area.x - 16.0, area.y, area.w + 32.0, area.h),
    );
    if max > 0.0 {
        let t = f.theme();
        let _ = off;
        f.scroll_bar(
            &key,
            Rect::new(area.right() + 10.0, area.y, 4.0, area.h),
            area.h,
            max,
            alpha(t.ink, 0.25),
            24.0,
        );
    }
}

/// A group's rows, from `y` down.
fn group_rows(f: &mut Frame, y: &mut f32, area: Rect, rows: &[Row], c: &mut Creator) {
    for row in rows {
        match row {
            Row::S(sd) => {
                let v = num(&c.t, sd.key);
                if let Some(v) = slider(f, y, area, sd, v, true) {
                    c.set(sd.key, v);
                }
            }
            Row::Follow => {
                let mut on =
                    c.t.get("followDirection")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                if check(
                    f,
                    y,
                    area,
                    "creator/follow",
                    "Tip turns with the stroke (like a calligraphy pen)",
                    &mut on,
                ) {
                    c.t.insert("followDirection".into(), json!(on));
                }
            }
            Row::Wash => {
                intro(
                    f,
                    y,
                    area,
                    "Strokes settle like watercolour when you lift the pen. Settling happens once, so these strokes stay plain pixels (they can't be moved as lines).",
                );
                let mut on = c.tex.wash.is_some();
                if check(f, y, area, "creator/wash", "Settle as watercolour", &mut on) {
                    c.set_wash(on);
                }
                let rows: [(&str, &str, &str, &str); 3] = [
                    (
                        "Wet edge",
                        "Even",
                        "Strong rim",
                        "The middle of the stroke dries paler and the edge stays dark.",
                    ),
                    (
                        "Bleed",
                        "None",
                        "Far",
                        "Paint creeps out past the stroke in soft, uneven blooms.",
                    ),
                    (
                        "Granulation",
                        "Smooth",
                        "Speckled",
                        "The pigment settles unevenly into the paper.",
                    ),
                ];
                for (i, (label, left, right, hint)) in rows.into_iter().enumerate() {
                    let w = c.wash_shown;
                    let v = [w.edge, w.bleed, w.granulation][i];
                    let sd = sl(
                        ["wash-edge", "wash-bleed", "wash-gran"][i],
                        label,
                        left,
                        right,
                        0.0,
                        1.0,
                        pct,
                        hint,
                    );
                    if let Some(v) = slider(f, y, area, &sd, v, on) {
                        let w = &mut c.wash_shown;
                        *[&mut w.edge, &mut w.bleed, &mut w.granulation][i] = v;
                        c.set_wash(true);
                    }
                }
                // live: the paint keeps flowing and drying after the stroke (S19-T08)
                *y += 6.0;
                let mut live = c.tex.live.is_some();
                if check(
                    f,
                    y,
                    area,
                    "creator/live",
                    "Keeps flowing (live watercolour)",
                    &mut live,
                ) {
                    c.tex.live = live.then(krayumi_brush_look::Live::default);
                }
                if let Some(l) = c.tex.live {
                    let flow = sl(
                        "live-flow",
                        "Flow",
                        "Stays put",
                        "Runs",
                        0.0,
                        1.0,
                        pct,
                        "How readily the wet paint spreads, bleeds and runs.",
                    );
                    if let Some(v) = slider(f, y, area, &flow, l.flow, true) {
                        c.tex.live = Some(krayumi_brush_look::Live { flow: v, ..l });
                    }
                    let secs = |v: f32| format!("{} s", v.round());
                    let dry = sl(
                        "live-dry",
                        "Drying time",
                        "Quick",
                        "Slow",
                        2.0,
                        60.0,
                        secs,
                        "How long it stays wet. Wet bar › Dry now dries it at once.",
                    );
                    if let Some(v) = slider(f, y, area, &dry, l.seconds, true) {
                        c.tex.live = Some(krayumi_brush_look::Live {
                            seconds: v.round(),
                            ..c.tex.live.unwrap_or(l)
                        });
                    }
                }
            }
            Row::Engine => {
                use brush::engines::{Deform, Engine};
                intro(
                    f,
                    y,
                    area,
                    "Another way of painting the stroke. Sketch adds fine construction lines between nearby points of the stroke. Hatching fills the stroke's path with parallel lines. Deform paints nothing: it pushes, grows, shrinks or swirls the paint under it. Bristle paints separate hairs that run dry. Particle throws dots that fly and fall.",
                );
                let now = c.tex.engine();
                let mut at = match now {
                    None => 0,
                    Some(Engine::Sketch { .. }) => 1,
                    Some(Engine::Hatch { .. }) => 2,
                    Some(Engine::Deform { .. }) => 3,
                    Some(Engine::Bristle { .. }) => 4,
                    Some(Engine::Particle { .. }) => 5,
                };
                if crate::shell::kit::choices(
                    f,
                    "creator/engine",
                    Rect::new(area.x, *y, area.w, 28.0),
                    &["Dabs", "Sketch", "Hatch", "Deform", "Bristle", "Particle"],
                    &mut at,
                ) {
                    c.tex.engine = (at > 0)
                        .then(|| Engine::default_of(Engine::IDS[at - 1]))
                        .flatten()
                        .map(|e| e.spec());
                }
                *y += 34.0;
                let Some(mut e) = c.tex.engine() else {
                    continue;
                };
                let deg = |v: f32| format!("{}°", v.round());
                let times = |v: f32| format!("{v:.1}× the size");
                let list: Vec<(Slider, f32)> = match e {
                    Engine::Sketch {
                        reach,
                        density,
                        weight,
                    } => vec![
                        (
                            sl(
                                "engine-reach",
                                "Reach",
                                "Near",
                                "Far",
                                2.0,
                                40.0,
                                times,
                                "How far apart points of the stroke may be joined.",
                            ),
                            reach,
                        ),
                        (
                            sl(
                                "engine-density",
                                "Lines",
                                "Few",
                                "Many",
                                0.0,
                                1.0,
                                pct,
                                "How many of the possible joins are drawn.",
                            ),
                            density,
                        ),
                        (
                            sl(
                                "engine-weight",
                                "Line weight",
                                "Faint",
                                "Bold",
                                0.05,
                                1.0,
                                pct,
                                "How thick and dark the joining lines are.",
                            ),
                            weight,
                        ),
                    ],
                    Engine::Hatch {
                        angle,
                        spacing,
                        width,
                    } => vec![
                        (
                            sl("engine-angle", "Angle", "-90°", "90°", -90.0, 90.0, deg, ""),
                            angle,
                        ),
                        (
                            sl(
                                "engine-spacing",
                                "Spacing",
                                "Tight",
                                "Open",
                                1.5,
                                20.0,
                                times,
                                "The gap between lines.",
                            ),
                            spacing,
                        ),
                        (
                            sl(
                                "engine-width",
                                "Width",
                                "Narrow",
                                "Wide",
                                1.0,
                                40.0,
                                times,
                                "How wide a band the stroke hatches. Pressing harder widens it.",
                            ),
                            width,
                        ),
                    ],
                    Engine::Deform { mode, strength } => {
                        let mut m = Deform::ALL.iter().position(|d| *d == mode).unwrap_or(0);
                        if crate::shell::kit::choices(
                            f,
                            "creator/engine-deform",
                            Rect::new(area.x, *y, area.w, 28.0),
                            &Deform::ALL.map(|d| d.name()),
                            &mut m,
                        ) {
                            e = Engine::Deform {
                                mode: Deform::ALL[m],
                                strength,
                            };
                            c.tex.engine = Some(e.spec());
                        }
                        *y += 34.0;
                        vec![(
                            sl(
                                "engine-strength",
                                "Strength",
                                "Gentle",
                                "Strong",
                                0.0,
                                1.0,
                                pct,
                                "Deform works on the layer's paint as it is, so it isn't kept as an editable line.",
                            ),
                            strength,
                        )]
                    }
                    Engine::Bristle {
                        hairs,
                        spread,
                        load,
                        smear,
                    } => vec![
                        (
                            sl(
                                "engine-hairs",
                                "Hairs",
                                "Few",
                                "Many",
                                3.0,
                                48.0,
                                |v| format!("{}", v.round()),
                                "Each hair paints a line of its own.",
                            ),
                            hairs,
                        ),
                        (
                            sl(
                                "engine-spread",
                                "Spread",
                                "Narrow",
                                "Wide",
                                0.5,
                                6.0,
                                times,
                                "How wide the hairs splay. Pressing harder splays them more.",
                            ),
                            spread,
                        ),
                        (
                            sl(
                                "engine-load",
                                "Paint load",
                                "Dry",
                                "Loaded",
                                0.0,
                                1.0,
                                pct,
                                "Little paint: the hairs run dry and break into streaks. Full: they never do.",
                            ),
                            load,
                        ),
                        (
                            sl(
                                "engine-smear",
                                "Smear",
                                "None",
                                "Lots",
                                0.0,
                                1.0,
                                pct,
                                "The hairs drag the colours they pass through. Smearing strokes stay pixels.",
                            ),
                            smear,
                        ),
                    ],
                    Engine::Particle {
                        count,
                        gravity,
                        scatter,
                        life,
                    } => vec![
                        (
                            sl(
                                "engine-count",
                                "Particles",
                                "Few",
                                "Many",
                                1.0,
                                40.0,
                                |v| format!("{}", v.round()),
                                "How many fly off every step of the stroke.",
                            ),
                            count,
                        ),
                        (
                            sl(
                                "engine-gravity",
                                "Gravity",
                                "Rise",
                                "Fall",
                                -1.0,
                                1.0,
                                |v| format!("{v:.1}"),
                                "Fall for rain and drips, rise for smoke and embers.",
                            ),
                            gravity,
                        ),
                        (
                            sl(
                                "engine-scatter",
                                "Scatter",
                                "Tight",
                                "Wide",
                                0.0,
                                1.0,
                                pct,
                                "How hard they're flung apart.",
                            ),
                            scatter,
                        ),
                        (
                            sl(
                                "engine-life",
                                "Trail",
                                "Short",
                                "Long",
                                5.0,
                                200.0,
                                |v| format!("{} steps", v.round()),
                                "How long each one flies, leaving dots.",
                            ),
                            life,
                        ),
                    ],
                };
                for (i, (sd, v)) in list.iter().enumerate() {
                    if let Some(v) = slider(f, y, area, sd, *v, true) {
                        match &mut e {
                            Engine::Sketch {
                                reach,
                                density,
                                weight,
                            } => *[reach, density, weight][i.min(2)] = v,
                            Engine::Hatch {
                                angle,
                                spacing,
                                width,
                            } => match i {
                                0 => *angle = v.round(),
                                1 => *spacing = (v * 2.0).round() / 2.0,
                                _ => *width = v.round().max(1.0),
                            },
                            Engine::Deform { strength, .. } => *strength = v,
                            Engine::Bristle {
                                hairs,
                                spread,
                                load,
                                smear,
                            } => match i {
                                0 => *hairs = v.round(),
                                1 => *spread = (v * 10.0).round() / 10.0,
                                2 => *load = v,
                                _ => *smear = v,
                            },
                            Engine::Particle {
                                count,
                                gravity,
                                scatter,
                                life,
                            } => match i {
                                0 => *count = v.round(),
                                1 => *gravity = (v * 10.0).round() / 10.0,
                                2 => *scatter = v,
                                _ => *life = v.round(),
                            },
                        }
                        c.tex.engine = Some(e.spec());
                    }
                }
            }
            Row::Strands => {
                intro(
                    f,
                    y,
                    area,
                    "One stroke draws a bundle of thin lines that follow it: quick hair, fur and grass.",
                );
                let mut on = c.tex.strands_on();
                if check(f, y, area, "creator/strands", "Draw in strands", &mut on) {
                    c.set_strands(on);
                }
                let st = c.strands_shown;
                let list = [
                    (
                        sl(
                            "strands-count",
                            "Strands",
                            "Few",
                            "Many",
                            2.0,
                            STRANDS_MAX,
                            |v| format!("{}", v.round()),
                            "More strands take longer to draw.",
                        ),
                        st.count as f32,
                    ),
                    (
                        sl(
                            "strands-spread",
                            "Spread",
                            "Narrow",
                            "Wide",
                            STRANDS_SPREAD.0,
                            STRANDS_SPREAD.1,
                            |v| format!("{v:.1}× the size"),
                            "How wide the bundle is. Pressing harder spreads it more.",
                        ),
                        st.spread,
                    ),
                    (
                        sl(
                            "strands-wobble",
                            "Wobble",
                            "Neat",
                            "Loose",
                            0.0,
                            1.0,
                            pct,
                            "",
                        ),
                        st.wobble,
                    ),
                    (
                        sl(
                            "strands-taper",
                            "Taper",
                            "Blunt",
                            "Pointed",
                            0.0,
                            1.0,
                            pct,
                            "Each strand starts and ends thinner, at its own place.",
                        ),
                        st.taper,
                    ),
                ];
                for (i, (sd, v)) in list.iter().enumerate() {
                    if let Some(v) = slider(f, y, area, sd, *v, on) {
                        let s = &mut c.strands_shown;
                        match i {
                            0 => s.count = v.round() as u32,
                            1 => s.spread = (v * 2.0).round() / 2.0,
                            2 => s.wobble = v,
                            _ => s.taper = v,
                        }
                        c.set_strands(true);
                    }
                }
            }
            Row::Stamp => {
                intro(
                    f,
                    y,
                    area,
                    "Each tap puts down the tip picture once, whole: leaves, stars, flowers. Drag while you press to make it bigger and turn it.",
                );
                let mut on = c.tex.stamp;
                if check(f, y, area, "creator/stamp", "Use as a stamp", &mut on) {
                    c.tex.stamp = on;
                }
                if c.tex.stamp && c.tex.tip.is_none() {
                    intro(
                        f,
                        y,
                        area,
                        "Pick a tip picture under \"Grain and tip picture\": without one, a stamp is a dot.",
                    );
                }
            }
            Row::Textures => {}
            Row::Advanced => {
                intro(
                    f,
                    y,
                    area,
                    "Every setting the brush engine has. Click one to shape how pressure, speed, tilt and more change it. A setting changed here (•) wins over the simple sliders; Reset gives it back to them.",
                );
                if let Ok(b) = hokusai::myb::from_str(&c.myb()) {
                    let mut t = c.t.clone();
                    if crate::shell::creator_advanced::page(f, area, y, &mut c.adv, &b, &mut t) {
                        c.t = t;
                    }
                }
            }
            Row::GrainMotion => {
                if c.tex.grain.is_none() {
                    intro(
                        f,
                        y,
                        area,
                        "Pick a grain under \"Grain and tip picture\" first: these change how it moves and varies.",
                    );
                } else {
                    intro(
                        f,
                        y,
                        area,
                        "The grain can go with each dab instead of staying on the paper, turned, varied at random, and filled in as you press harder.",
                    );
                    *y += 8.0;
                    let mut tex = c.tex.clone();
                    if grain_motion(f, y, area, &mut tex) {
                        c.tex = tex;
                    }
                }
            }
            Row::Second => {
                intro(
                    f,
                    y,
                    area,
                    "A whole second brush runs along the same stroke, with its own size and spacing; the paint lands where the two combine (a dual brush). Its strokes stay plain pixels.",
                );
                *y += 8.0;
                let mut tex = c.tex.clone();
                if second_brush(f, y, area, &mut tex) {
                    c.tex = tex;
                }
            }
        }
    }
}

/// A line of quiet text at `y`.
fn intro(f: &mut Frame, y: &mut f32, area: Rect, text: &str) {
    let l = f.lay_out(text, &Style::body(13.0, kit::subtle()), Some(area.w));
    f.put_text(&l, area.x, *y);
    *y += l.height + 12.0;
}

/// A switch with its label at `y`: true when flipped.
fn check(f: &mut Frame, y: &mut f32, area: Rect, name: &str, label: &str, on: &mut bool) -> bool {
    let t = f.theme();
    let r = Rect::new(area.x, *y, area.w, 36.0);
    let changed = kit::switch(f, name, r, on);
    let l = f.lay_out(
        label,
        &Style::body(14.0, t.ink).weight(600),
        Some(area.w - 56.0),
    );
    f.put_text(&l, r.x + 56.0, r.y + (r.h - l.height) / 2.0);
    *y += 36.0 + 14.0;
    changed
}

/// A setting's slider at `y`, with its label, value, ends and hint. The new value, when
/// moved (and `on`: otherwise greyed and still).
fn slider(f: &mut Frame, y: &mut f32, area: Rect, sd: &Slider, v: f32, on: bool) -> Option<f32> {
    let t = f.theme();
    let ink = if on { t.ink } else { alpha(t.ink, 0.4) };
    let label = f.lay_out(
        sd.label,
        &Style::body(14.0, ink).weight(600),
        Some(area.w * 0.7),
    );
    f.put_text(&label, area.x, *y);
    let shown = f.lay_out(&(sd.show)(v), &Style::body(13.0, ink).weight(700), None);
    f.put_text(&shown, area.right() - shown.width, *y);
    *y += label.height + 4.0;
    let ends = Style::body(12.0, if on { kit::subtle() } else { alpha(t.ink, 0.3) });
    let ll = f.lay_out(sd.left, &ends, None);
    let rl = f.lay_out(sd.right, &ends, None);
    let ew = ll.width.max(rl.width).max(72.0);
    f.put_text(&ll, area.x, *y + (28.0 - ll.height) / 2.0);
    f.put_text(&rl, area.right() - rl.width, *y + (28.0 - rl.height) / 2.0);
    let sw = (area.w - 2.0 * ew - 24.0).max(60.0);
    let (to, from) = (
        |x: f32| if sd.log { x.max(1e-3).ln() } else { x },
        |x: f32| if sd.log { x.exp() } else { x },
    );
    let mut u = to(v.clamp(sd.min, sd.max));
    let mut out = None;
    f.row_in(Rect::new(area.x + ew + 12.0, *y, sw, 28.0), 0.0, |f| {
        if f.slider(
            &format!("creator/{}", sd.key),
            &mut u,
            to(sd.min),
            to(sd.max),
            sw,
        )
        .changed
            && on
        {
            out = Some(from(u).clamp(sd.min, sd.max));
        }
    });
    *y += 28.0 + 2.0;
    if !sd.hint.is_empty() {
        let l = f.lay_out(sd.hint, &Style::body(12.0, kit::subtle()), Some(area.w));
        f.put_text(&l, area.x, *y);
        *y += l.height;
    }
    *y += 16.0;
    out
}

// ---- the sample stroke and the try-it canvas ----

fn try_it(f: &mut Frame, r: Rect, c: &mut Creator) {
    let t = f.theme();
    let h2 = |f: &mut Frame, text: &str, y: f32| -> f32 {
        let l = f.lay_out(text, &Style::display(18.0, t.ink).weight(800), None);
        f.put_text(&l, r.x, y);
        y + l.height + 8.0
    };
    let mut y = h2(f, "Preview", r.y);
    let myb = c.myb();
    let key = blake3::hash(
        format!(
            "{}\n{}\n{:?}",
            serde_json::to_string(&c.tex).unwrap_or_default(),
            myb,
            c.colour
        )
        .as_bytes(),
    )
    .to_hex()
    .to_string();
    let pw = r.w;
    let ph = pw * PREVIEW.1 as f32 / PREVIEW.0 as f32;
    let pr = Rect::new(r.x, y, pw, ph);
    f.put(Quad::rect(pr.x, pr.y, pr.w, pr.h, [1.0, 1.0, 1.0, 1.0]).radius(10.0));
    {
        let mut p = c.preview.borrow_mut();
        // the picture asked for, when it isn't the one shown or being drawn
        let asked = p.job.as_ref().map(|j| j.0.clone());
        if p.shown != key && asked.is_none() {
            let slot = Arc::new(Mutex::new(None));
            let out = slot.clone();
            let (m, tex, colour) = (myb.clone(), c.tex.clone(), c.colour);
            std::thread::spawn(move || {
                let px = preview_px(&m, &tex, colour);
                if let Ok(mut o) = out.lock() {
                    *o = Some(px);
                }
            });
            p.job = Some((key.clone(), slot));
        }
        let came = p.job.as_ref().and_then(|(k, j)| {
            j.lock()
                .ok()
                .and_then(|mut j| j.take())
                .map(|px| (k.clone(), px))
        });
        if let Some((k, px)) = came {
            p.shown = k;
            p.px = Some(Arc::new(px));
            p.job = None;
        }
        if let Some(px) = &p.px {
            f.picture("creator/preview", PREVIEW.0, PREVIEW.1, px, pr);
        }
        if p.job.is_some() || p.shown != key {
            f.again_at(Instant::now() + std::time::Duration::from_millis(30));
        }
    }
    y = pr.bottom() + 6.0;
    let l = f.lay_out(
        "Light pressure → firm → light.",
        &Style::body(12.0, kit::subtle()),
        Some(r.w),
    );
    f.put_text(&l, r.x, y);
    y += l.height + 18.0;
    y = h2(f, "Try it", y);
    // the colour: a few to try with
    let colours: [[u8; 3]; 6] = [
        [0x16, 0x16, 0x1a],
        [0xE8, 0x49, 0x2F],
        [0x3D, 0x6B, 0xFF],
        [0x2F, 0x9E, 0x5B],
        [0xF2, 0xB1, 0x2C],
        [0x9B, 0x4D, 0xD6],
    ];
    for (i, col) in colours.iter().enumerate() {
        let b = Rect::new(r.x + i as f32 * 34.0, y, 28.0, 28.0);
        let res = f.interact(id(&format!("creator/colour/{i}")), b);
        let rgba = [
            col[0] as f32 / 255.0,
            col[1] as f32 / 255.0,
            col[2] as f32 / 255.0,
            1.0,
        ];
        let q = Quad::rect(b.x, b.y, b.w, b.h, rgba).radius(14.0);
        f.put(if c.colour == *col {
            q.border(3.0, t.ink)
        } else {
            q
        });
        if res.clicked {
            c.colour = *col;
        }
    }
    let clear = Rect::new(r.right() - 80.0, y - 4.0, 80.0, 36.0);
    let cleared = kit::pill(f, "creator/clear", clear, "Clear", Kind::Ghost, true);
    y += 40.0;
    let dw = r.w;
    let dh = (dw * PAD.1 as f32 / PAD.0 as f32).min((r.bottom() - y - 30.0).max(60.0));
    let dr = Rect::new(r.x, y, dw, dh);
    c.hits.push(("creator/pad".into(), dr));
    pad(f, dr, c, &myb, cleared);
    let l = f.lay_out(
        "Your next stroke uses the brush as it's set now.",
        &Style::body(12.0, kit::subtle()),
        Some(r.w),
    );
    f.put_text(&l, r.x, dr.bottom() + 6.0);
}

/// The sample stroke's picture, in `colour` (the current app's `BrushPreview`).
fn preview_px(myb: &str, tex: &Texture, colour: [u8; 3]) -> Vec<u8> {
    let mut px = br::preview::draw(myb, tex, PREVIEW.0, PREVIEW.1);
    if colour != [0x16, 0x16, 0x1a] {
        // (drawn in ink on white: the ink turned into the colour, as paint over paper)
        for p in px.chunks_mut(4) {
            let k = 1.0 - p[0].min(p[1]).min(p[2]) as f32 / 255.0;
            let k = (k / (1.0 - 0x16 as f32 / 255.0)).min(1.0);
            for i in 0..3 {
                p[i] = (255.0 + (colour[i] as f32 - 255.0) * k).round() as u8;
            }
        }
    }
    px
}

/// The try-it canvas at `r`: the pointer paints on it with the brush as set now.
fn pad(f: &mut Frame, r: Rect, c: &mut Creator, myb: &str, clear: bool) {
    let mut slot = c.pad.borrow_mut();
    if slot.is_none() || clear {
        *slot = Some(Pad {
            painter: brush::Painter::new(PAD.0, PAD.1),
            brush: None,
            stroking: false,
            last: Instant::now(),
            rev: 0,
        });
    }
    let Some(p) = slot.as_mut() else {
        return;
    };
    let res = f.interact(id("creator/pad"), r);
    let ptr = f.pointer();
    let (x, y) = (
        (ptr.x - r.x) * PAD.0 as f32 / r.w,
        (ptr.y - r.y) * PAD.1 as f32 / r.h,
    );
    let want = format!("{myb}{:?}", c.colour);
    if p.brush.as_ref().is_none_or(|b| b.0 != want) && !p.stroking {
        p.brush = hokusai::myb::from_str(myb)
            .ok()
            .map(|src| (want, br::setup(&src, 1.0, 1.0, c.colour, false)));
    }
    if let Some((_, b)) = &p.brush {
        if res.held && ptr.down {
            let now = Instant::now();
            if !p.stroking {
                br::style(&mut p.painter, &c.tex, &mut HashMap::new());
                // (its second brush along the stroke too)
                let dual = c.tex.dual_brush.as_ref().and_then(|d| {
                    let src = br::parsed(&d.id)?;
                    Some((
                        br::setup(&src, d.size, 1.0, c.colour, false),
                        d.engine_mode(),
                    ))
                });
                p.painter.set_dual_brush(dual);
                p.painter.begin_stroke();
                p.stroking = true;
                p.last = now;
            }
            let dt = now.duration_since(p.last).as_secs_f32().max(0.001);
            p.last = now;
            p.painter.stroke_to(b, x, y, 0.6, 0.0, 0.0, dt as f64);
            p.painter.flush();
            p.rev += 1;
        } else if p.stroking {
            p.painter.end_stroke(b);
            p.painter.flush();
            p.stroking = false;
            p.rev += 1;
        }
    }
    let rgba = p.painter.rgba();
    f.picture("creator/pad", PAD.0, PAD.1, rgba, r);
    let t = f.theme();
    f.put(
        Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
            .radius(10.0)
            .border(1.0, t.line),
    );
}

// ---- pictures: tips and grains ----

/// The library's and My pictures of a kind ("tip" or "grain"): (id, name).
fn pictures_of(kind: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = mine::pictures()
        .into_iter()
        .filter(|p| p.kind == kind)
        .map(|p| (p.id.clone(), p.name.clone()))
        .collect();
    out.extend(
        br::PICTURES
            .iter()
            .filter(|p| p.kind == kind)
            .map(|p| (p.id.to_string(), p.id.to_string())),
    );
    // the content packs' paper textures (S17-T04)
    if kind == "grain" {
        out.extend(br::pack_papers());
    }
    out
}

/// A picture's thumbnail (ink on white, `THUMB` square), made once.
const THUMB: u32 = 44;
fn thumb_of(id: &str) -> Option<Arc<Vec<u8>>> {
    type Kept = Mutex<HashMap<String, Arc<Vec<u8>>>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some(px) = kept.lock().ok()?.get(id) {
        return Some(px.clone());
    }
    let p = br::picture(id)?;
    let g = import::shrink(
        import::Grey {
            w: p.w,
            h: p.h,
            px: p.px.clone(),
        },
        THUMB,
    );
    let mut px = vec![255u8; (THUMB * THUMB * 4) as usize];
    let (ox, oy) = ((THUMB - g.w) / 2, (THUMB - g.h) / 2);
    for y in 0..g.h {
        for x in 0..g.w {
            let v = 255 - g.px[(y * g.w + x) as usize];
            let i = (((y + oy) * THUMB + x + ox) * 4) as usize;
            px[i..i + 3].copy_from_slice(&[v, v, v]);
        }
    }
    let px = Arc::new(px);
    kept.lock().ok()?.insert(id.to_string(), px.clone());
    Some(px)
}

/// A row of pictures to choose from (a scrolling box `h` tall at `y`): the "none" choice
/// first, an add button last. The id picked, if one was (Some(None): none).
#[allow(clippy::too_many_arguments)]
fn pics(
    f: &mut Frame,
    name: &str,
    area: Rect,
    y: f32,
    h: f32,
    list: &[(String, String)],
    chosen: Option<&str>,
    none: &str,
    add: bool,
) -> (Option<Option<String>>, bool, f32) {
    let t = f.theme();
    let cell = THUMB as f32 + 8.0;
    let cols = ((area.w - 12.0) / cell).floor().max(1.0) as usize;
    let n = list.len() + 1 + add as usize;
    let rows = n.div_ceil(cols);
    let content = rows as f32 * cell;
    // (whole rows show)
    let h = ((h - 8.0) / cell).floor().max(1.0) * cell + 8.0;
    let bx = Rect::new(area.x, y, area.w, h.min(content + 8.0));
    f.put(Quad::rect(bx.x, bx.y, bx.w, bx.h, kit::well()).radius(10.0));
    let mut picked = None;
    let mut adding = false;
    f.column_in(bx.inset(4.0), 0.0, |f| {
        f.scroll_area(&format!("{name}/scroll"), bx.h - 8.0, content, |f| {
            let top = f.alloc(0.0, content);
            for k in 0..n {
                let (col, row) = (k % cols, k / cols);
                let cr = Rect::new(
                    top.x + col as f32 * cell,
                    top.y + row as f32 * cell,
                    cell - 4.0,
                    cell - 4.0,
                );
                // (only those in sight are drawn: there are hundreds)
                if cr.bottom() < bx.y || cr.y > bx.bottom() {
                    continue;
                }
                let res = f.interact(id(&format!("{name}/{k}")), cr);
                let item = if k == 0 { None } else { list.get(k - 1) };
                f.describe(
                    &format!("{name}/{k}"),
                    krayumi_ui::a11y::Role::ListItem,
                    item.map_or(none, |(_, n)| n.as_str()),
                );
                let on = match item {
                    Some((pid, _)) => chosen == Some(pid.as_str()),
                    None => k == 0 && chosen.is_none(),
                };
                f.put(Quad::rect(cr.x, cr.y, cr.w, cr.h, t.card).radius(8.0));
                match (k, item) {
                    (0, _) => {
                        let l = f.lay_out(none, &Style::body(11.0, t.ink).weight(600), Some(cr.w));
                        f.put_text(
                            &l,
                            cr.x + (cr.w - l.width) / 2.0,
                            cr.y + (cr.h - l.height) / 2.0,
                        );
                    }
                    (_, Some((pid, pname))) => {
                        if let Some(px) = thumb_of(pid) {
                            f.picture_kept(
                                &format!("thumb/{pid}"),
                                THUMB,
                                THUMB,
                                &px,
                                cr.inset(2.0),
                            );
                        }
                        if res.hovered {
                            f.tooltip(id(&format!("{name}/{k}")), pname, cr);
                        }
                    }
                    _ => {
                        let l = f.lay_out("+", &Style::display(22.0, t.ink).weight(700), None);
                        f.put_text(
                            &l,
                            cr.x + (cr.w - l.width) / 2.0,
                            cr.y + (cr.h - l.height) / 2.0,
                        );
                    }
                }
                if on {
                    f.put(
                        Quad::rect(cr.x, cr.y, cr.w, cr.h, [0.0; 4])
                            .radius(8.0)
                            .border(3.0, t.coral),
                    );
                } else if res.hovered {
                    f.put(
                        Quad::rect(cr.x, cr.y, cr.w, cr.h, [0.0; 4])
                            .radius(8.0)
                            .border(1.5, t.ink),
                    );
                }
                if res.clicked {
                    match item {
                        Some((pid, _)) => picked = Some(Some(pid.clone())),
                        None if k == 0 => picked = Some(None),
                        None => adding = true,
                    }
                }
            }
        });
    });
    (picked, adding, bx.h)
}

/// The texture choices (the current app's `TexturePicker`) in `area`: tip, grain and dual
/// brush, each with its sliders. True when `tex` changed.
pub fn texture_picker(
    f: &mut Frame,
    area: Rect,
    name: &str,
    tex: &mut Texture,
    asked: &mut Option<AskedPic>,
    note: &mut String,
    part: Option<usize>,
) -> bool {
    // (one part at a time, on the window's tabs: 0 the tip, 1 the grain, 2 the dual brush;
    // None, all three)
    let shown = |k: usize| part.is_none_or(|p| p == k);
    let t = f.theme();
    let mut changed = false;
    // a picture chosen in the file dialog: kept as a tip or a grain, and chosen
    if let Some((kind, a)) = asked.as_ref() {
        let answer = a.lock().ok().and_then(|a| a.answer());
        if let Some(answer) = answer {
            let kind = *kind;
            *asked = None;
            if let Some(path) = answer {
                match add_picture(&path, kind) {
                    Some(pid) => {
                        if kind == "grain" {
                            tex.grain = Some(pid);
                        } else {
                            tex.tip = Some(pid);
                        }
                        note.clear();
                        changed = true;
                    }
                    None => *note = "That picture couldn't be read.".into(),
                }
            }
        } else {
            f.again_at(Instant::now() + std::time::Duration::from_millis(60));
        }
    }
    let tips = pictures_of("tip");
    let grains = pictures_of("grain");
    let head = |f: &mut Frame, y: &mut f32, a: &str, b: &str| {
        let l = f.lay_out(
            &format!("{a}  {b}"),
            &Style::body(14.0, t.ink).weight(700),
            Some(area.w),
        );
        f.put_text(&l, area.x, *y);
        *y += l.height + 6.0;
    };
    let small = |f: &mut Frame,
                 y: &mut f32,
                 label: &str,
                 v: f32,
                 min: f32,
                 max: f32,
                 show: String|
     -> Option<f32> {
        let l = f.lay_out(
            &format!("{label}  {show}"),
            &Style::body(13.0, t.ink).weight(600),
            None,
        );
        f.put_text(&l, area.x, *y + (28.0 - l.height) / 2.0);
        let w = (area.w - 150.0).max(80.0);
        let mut u = v;
        let mut out = None;
        f.row_in(Rect::new(area.x + 150.0, *y, w, 28.0), 0.0, |f| {
            if f.slider(&format!("{name}/{label}"), &mut u, min, max, w)
                .changed
            {
                out = Some(u);
            }
        });
        *y += 34.0;
        out
    };
    // (the three grids share what the headings and the sliders leave, rather than a fixed
    // little each: the sliders show for a grain or a dual brush picked)
    // (a grain's: its strength and scale)
    let grain_rows = 2.0;
    let sliders = if tex.grain.is_some() && shown(1) {
        34.0 * grain_rows
    } else {
        0.0
    } + if tex.dual.is_some() && shown(2) {
        102.0
    } else {
        0.0
    };
    let parts = if part.is_some() { 1.0 } else { 3.0 };
    let box_h = ((area.h - 40.0 * parts - sliders) / parts).clamp(60.0, 420.0);
    let mut y = area.y;
    let (mut add_tip, mut add_grain) = (false, false);
    if shown(0) {
        head(f, &mut y, "Tip", "(the brush's shape)");
        let (p, a, bh) = pics(
            f,
            &format!("{name}/tips"),
            area,
            y,
            box_h,
            &tips,
            tex.tip.as_deref(),
            "Round",
            true,
        );
        add_tip = a;
        y += bh + 12.0;
        if let Some(p) = p {
            tex.tip = p;
            changed = true;
        }
    }
    if shown(1) {
        head(
            f,
            &mut y,
            "Grain",
            "(paper texture: paint skips its low spots)",
        );
        let (p, a, bh) = pics(
            f,
            &format!("{name}/grains"),
            area,
            y,
            box_h,
            &grains,
            tex.grain.as_deref(),
            "None",
            true,
        );
        add_grain = a;
        y += bh + 12.0;
        if let Some(p) = p {
            tex.grain = p;
            changed = true;
        }
        if tex.grain.is_some() {
            if let Some(v) = small(
                f,
                &mut y,
                "Strength",
                tex.grain_strength,
                0.0,
                1.0,
                pct(tex.grain_strength),
            ) {
                tex.grain_strength = (v * 20.0).round() / 20.0;
                changed = true;
            }
            if let Some(v) = small(
                f,
                &mut y,
                "Scale",
                tex.grain_scale,
                0.3,
                4.0,
                format!("{:.1}×", tex.grain_scale),
            ) {
                tex.grain_scale = (v * 10.0).round() / 10.0;
                changed = true;
            }
        }
    }
    if shown(2) {
        head(
            f,
            &mut y,
            "Dual brush",
            "(a second shape: paint only where both meet)",
        );
        let (p, _, bh) = pics(
            f,
            &format!("{name}/dual"),
            area,
            y,
            box_h,
            &tips,
            tex.dual.as_deref(),
            "None",
            false,
        );
        y += bh + 12.0;
        if let Some(p) = p {
            tex.dual = p;
            changed = true;
        }
        if tex.dual.is_some() {
            if let Some(v) = small(
                f,
                &mut y,
                "Size",
                tex.dual_size,
                0.1,
                1.5,
                pct(tex.dual_size),
            ) {
                tex.dual_size = (v * 20.0).round() / 20.0;
                changed = true;
            }
            if let Some(v) = small(
                f,
                &mut y,
                "Scatter",
                tex.dual_scatter,
                0.0,
                1.5,
                pct(tex.dual_scatter),
            ) {
                tex.dual_scatter = (v * 20.0).round() / 20.0;
                changed = true;
            }
            if let Some(v) = small(
                f,
                &mut y,
                "Count",
                tex.dual_count as f32,
                1.0,
                8.0,
                format!("{}", tex.dual_count),
            ) {
                tex.dual_count = v.round() as u32;
                changed = true;
            }
        }
    }
    if !note.is_empty() {
        let l = f.lay_out(note, &Style::body(12.0, t.coral).weight(600), Some(area.w));
        f.put_text(&l, area.x, y);
    }
    if (add_tip || add_grain) && asked.is_none() {
        let kind = if add_tip { "tip" } else { "grain" };
        let a = dialog::ask(Ask {
            title: if add_tip {
                "A picture as the brush's shape (dark = paint)".into()
            } else {
                "A picture as grain".into()
            },
            save: false,
            name: None,
            filters: vec![(
                "Pictures".into(),
                ["*.png", "*.jpg", "*.jpeg", "*.webp"]
                    .map(String::from)
                    .to_vec(),
            )],
        });
        *asked = Some((kind, Arc::new(Mutex::new(a))));
    }
    changed
}

/// A picture file kept as a tip or grain (as an imported picture brush's); its id.
fn add_picture(path: &std::path::Path, kind: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let file = path.file_name()?.to_string_lossy().to_string();
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let png = format!("{stem}.png");
    let list = import::read_file(
        if file.to_lowercase().ends_with(".png") {
            &file
        } else {
            &png
        },
        &bytes,
    )
    .or_else(|_| import::read_file(&file, &bytes))
    .ok()?;
    let g = list.into_iter().find_map(|b| b.tip)?;
    mine::save_picture(&stem, kind, g.w, g.h, g.px)
}

// ---- the Brushes panel's Texture & shape window ----

/// The Texture & shape window's own state.
#[derive(Clone, Default)]
pub struct TextureWin {
    pub open: bool,
    was: bool,
    asked: Option<AskedPic>,
    note: String,
    /// the brush's texture when the window opened (Cancel puts it back)
    before: Option<Texture>,
}

impl std::fmt::Debug for TextureWin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureWin")
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

/// The design's width (#1161); tall enough for a part's pictures.
const TEX_SIZE: (f32, f32) = (760.0, 0.0);
/// A part's room (its heading, its pictures, its sliders).
const TEX_PART_H: f32 = 420.0;
/// The window's tabs: one part at a time.
const TEX_TABS: [(&str, &str); 3] = [
    ("M12 3a9 9 0 100 18 9 9 0 000-18z", "Tip"),
    (
        "M4 4h16v16H4z M8 8h.01 M12 12h.01 M16 8h.01 M8 16h.01 M16 16h.01",
        "Grain",
    ),
    (
        "M9 4a6 6 0 100 12 6 6 0 000-12z M15 8a6 6 0 100 12 6 6 0 000-12z",
        "Dual brush",
    ),
];

/// The brush in use's texture (the current app's `BrushTexturePanel`), changed at once;
/// Cancel puts back what it was when the window opened.
pub fn texture_window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut w = std::mem::take(&mut s.panel.picker.texture);
    if !w.open {
        w.before = None;
        s.panel.picker.texture = w;
        return;
    }
    let bid = s.paint_brush().to_string();
    let mut tex = br::texture(&bid);
    if w.before.is_none() {
        w.before = Some(tex.clone());
    }
    let (mut open, mut was) = (w.open, w.was);
    let mut changed = false;
    let mut done: Option<bool> = None;
    let mut tab = f.value("texture/tab", 0.0) as usize;
    let room = (win.h - 2.0 * 28.0 - 36.0 - 74.0 - 140.0 - 64.0).clamp(160.0, TEX_PART_H);
    kit::modal(
        f,
        "dialog/brush-texture",
        &mut open,
        &mut was,
        win,
        TEX_SIZE,
        &format!("Texture & shape: {}", br::name(&bid)),
        |f| {
            let tr = f.alloc(0.0, 74.0);
            if kit::icon_choices(f, "texture/tabs", tr, &TEX_TABS, &mut tab) {
                f.set_value("texture/tab", tab as f32);
            }
            let r = f.alloc(0.0, room);
            changed = texture_picker(
                f,
                r,
                "texture",
                &mut tex,
                &mut w.asked,
                &mut w.note,
                Some(tab),
            );
            match kit::footer(
                f,
                &[
                    ("texture/cancel", "Cancel", Kind::Secondary),
                    ("texture/done", "Done", Kind::Primary),
                ],
            ) {
                Some(0) => done = Some(false),
                Some(_) => done = Some(true),
                None => {}
            }
        },
    );
    if changed {
        mine::set_texture_of(&bid, Some(tex));
    }
    // (closed with the × or Escape: as Cancel)
    if done.is_none() && w.open && !open {
        done = Some(false);
    }
    if let Some(keep) = done {
        if !keep && let Some(b) = w.before.take() {
            mine::set_texture_of(&bid, Some(b));
        }
        // (the × or Escape already put it away)
        if open {
            f.close();
        }
        open = false;
        was = false;
    }
    if !open {
        w.before = None;
    }
    w.open = open;
    w.was = was;
    s.panel.picker.texture = w;
}

#[cfg(test)]
impl Creator {
    /// How many of the try-it canvas's pixels are painted.
    pub fn pad_inked(&self) -> usize {
        self.pad.borrow().as_ref().map_or(0, |p| {
            p.painter.rgba().chunks(4).filter(|q| q[0] < 200).count()
        })
    }
    /// How many of the sample stroke's pixels are painted (None: not drawn yet).
    pub fn preview_inked(&self) -> Option<usize> {
        let p = self.preview.borrow();
        p.px.as_ref()
            .map(|px| px.chunks(4).filter(|q| q[0] < 200).count())
    }
}

/// The Second brush page (S18-T24): which brush runs along the stroke too, how the two
/// combine, and its size. True when `tex` changed.
fn second_brush(f: &mut Frame, y: &mut f32, area: Rect, tex: &mut Texture) -> bool {
    let mut changed = false;
    {
        let mut ids: Vec<String> = br::SECOND_BRUSHES.iter().map(|x| x.to_string()).collect();
        if let Some(d) = &tex.dual_brush
            && !ids.contains(&d.id)
        {
            ids.push(d.id.clone());
        }
        let names: Vec<String> = std::iter::once("None".to_string())
            .chain(ids.iter().map(|i| br::name(i)))
            .collect();
        let items: Vec<&str> = names.iter().map(|x| x.as_str()).collect();
        let mut at = tex
            .dual_brush
            .as_ref()
            .and_then(|d| ids.iter().position(|i| *i == d.id))
            .map_or(0, |i| i + 1);
        if crate::shell::kit::choices(
            f,
            "creator/second",
            Rect::new(area.x, *y, area.w, 28.0),
            &items,
            &mut at,
        ) {
            tex.dual_brush = (at > 0).then(|| br::DualBrush {
                id: ids[at - 1].clone(),
                ..tex.dual_brush.clone().unwrap_or_default()
            });
            changed = true;
        }
        *y += 34.0;
        if let Some(d) = tex.dual_brush.as_mut() {
            let mut m = br::DualBrush::MODES
                .iter()
                .position(|x| *x == d.mode)
                .unwrap_or(0);
            if crate::shell::kit::choices(
                f,
                "creator/second-mode",
                Rect::new(area.x, *y, area.w, 28.0),
                &["Both paint", "Cuts away", "Hard edge"],
                &mut m,
            ) {
                d.mode = br::DualBrush::MODES[m].into();
                changed = true;
            }
            *y += 34.0;
            let t = f.theme();
            let l = f.lay_out(
                &format!("Its size  {}", pct(d.size)),
                &Style::body(13.0, t.ink).weight(600),
                None,
            );
            f.put_text(&l, area.x, *y + (28.0 - l.height) / 2.0);
            let w = (area.w - 150.0).max(80.0);
            let mut u = d.size;
            f.row_in(Rect::new(area.x + 150.0, *y, w, 28.0), 0.0, |f| {
                if f.slider("creator/second-size", &mut u, 0.2, 3.0, w).changed {
                    d.size = (u * 20.0).round() / 20.0;
                    changed = true;
                }
            });
            *y += 34.0;
        }
    }
    changed
}

/// The Grain movement page (S18-T18): the grain moving with the dabs, turned, varied and
/// filled in by pressure. True when `tex` changed.
fn grain_motion(f: &mut Frame, y: &mut f32, area: Rect, tex: &mut Texture) -> bool {
    let t = f.theme();
    let mut changed = false;
    let small =
        |f: &mut Frame, y: &mut f32, label: &str, v: f32, min: f32, max: f32, show: String| {
            let l = f.lay_out(
                &format!("{label}  {show}"),
                &Style::body(13.0, t.ink).weight(600),
                None,
            );
            f.put_text(&l, area.x, *y + (28.0 - l.height) / 2.0);
            let w = (area.w - 150.0).max(80.0);
            let mut u = v;
            let mut out = None;
            f.row_in(Rect::new(area.x + 150.0, *y, w, 28.0), 0.0, |f| {
                if f.slider(&format!("creator/grain/{label}"), &mut u, min, max, w)
                    .changed
                {
                    out = Some(u);
                }
            });
            *y += 34.0;
            out
        };
    // moving with the brush, or fixed to the paper; soft or hard (S18-T18)
    let gm = &mut tex.grain_motion;
    for (k, (label, on)) in [
        ("Moves with the brush", &mut gm.moving),
        ("Harder grain", &mut gm.subtract),
    ]
    .into_iter()
    .enumerate()
    {
        if crate::shell::kit::switch(
            f,
            &format!("creator/grain-{k}"),
            Rect::new(area.x, *y, 44.0, 28.0),
            on,
        ) {
            changed = true;
        }
        let l = f.lay_out(label, &Style::body(13.0, t.ink).weight(600), None);
        f.put_text(&l, area.x + 52.0, *y + (28.0 - l.height) / 2.0);
        *y += 32.0;
    }
    let deg = |v: f32| format!("{}°", v.round());
    if let Some(v) = small(f, y, "Turn", gm.rotation, -180.0, 180.0, deg(gm.rotation)) {
        gm.rotation = (v / 5.0).round() * 5.0;
        changed = true;
    }
    if let Some(v) = small(
        f,
        y,
        "Depth wobble",
        gm.depth_jitter,
        0.0,
        1.0,
        pct(gm.depth_jitter),
    ) {
        gm.depth_jitter = (v * 20.0).round() / 20.0;
        changed = true;
    }
    if gm.moving
        && let Some(v) = small(
            f,
            y,
            "Place wobble",
            gm.offset_jitter,
            0.0,
            1.0,
            pct(gm.offset_jitter),
        )
    {
        gm.offset_jitter = (v * 20.0).round() / 20.0;
        changed = true;
    }
    if let Some(v) = small(
        f,
        y,
        "Press → fills in",
        gm.pressure,
        0.0,
        1.0,
        pct(gm.pressure),
    ) {
        gm.pressure = (v * 20.0).round() / 20.0;
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() {
        let d =
            crate::paths::test_root().join(format!("creator-{:?}", std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(d));
    }

    #[test]
    fn a_bundled_brush_made_ones_own_keeps_only_what_changed() {
        fresh();
        let mut c = Creator::new(Some("deevad-liner"));
        assert!(c.editing.is_none());
        assert!(c.title.starts_with("Make “"), "{}", c.title);
        assert!(c.tweaks().is_empty(), "nothing changed yet");
        c.set("size", 30.0);
        let t = c.tweaks();
        assert_eq!(t.keys().collect::<Vec<_>>(), ["size"]);
        // opacity and its pressure curve go together
        c.set("opacity", 0.5);
        let t = c.tweaks();
        assert!(t.contains_key("opacity") && t.contains_key("pressureOpacity"));
        c.tex.grain = Some("paper".into());
        let id = c.save(false);
        assert!(br::is_custom(&id));
        let kept = mine::get(&id).unwrap();
        assert_eq!(kept.base, "deevad-liner");
        assert_eq!(kept.name, c.name);
        let b = hokusai::myb::from_str(&br::source(&id).unwrap()).unwrap();
        assert!((b.get(hokusai::BrushSetting::Radius).base_value - 30f32.ln()).abs() < 1e-4);
        assert_eq!(br::texture(&id).grain.as_deref(), Some("paper"));

        // opened again: edited, as saved
        let mut e = Creator::new(Some(&id));
        assert_eq!(e.editing.as_ref().map(|x| x.id.as_str()), Some(id.as_str()));
        assert!((num(&e.t, "size") - 30.0).abs() < 1e-3);
        assert_eq!(e.tex.grain.as_deref(), Some("paper"));
        e.set("hardness", 1.0);
        assert_eq!(e.save(false), id, "Save keeps it in its place");
        let t = mine::get(&id).unwrap().tweaks;
        assert!(
            t.contains_key("size") && t.contains_key("hardness"),
            "{t:?}"
        );
        let copy = e.save(true);
        assert_ne!(copy, id);
        assert_eq!(mine::get(&copy).unwrap().name, format!("{} copy", e.name));
        // Start over: the brush as it came
        e.start_over();
        assert!(e.tweaks().is_empty());
        assert!((num(&e.t, "size") - num(&e.original, "size")).abs() < 1e-6);
    }

    /// S18-T11: a setting changed on the Advanced page (its base and a curve) reaches the
    /// brush, wins over the simple sliders, is saved, and comes back when the brush is
    /// opened again; Reset gives it back.
    #[test]
    fn advanced_settings_reach_the_brush_and_keep() {
        use hokusai::{BrushInput, BrushSetting};
        fresh();
        let mut c = Creator::new(Some("deevad-liner"));
        c.t.insert(
            "advanced".into(),
            json!({"hardness": {"base_value": 0.33, "inputs": {"speed1": [[0, 0], [4, -0.2]]}},
                   "not_a_setting": {"base_value": 1}}),
        );
        c.set("hardness", 0.9);
        let b = hokusai::myb::from_str(&c.myb()).unwrap();
        let h = b.get(BrushSetting::Hardness);
        assert!(
            (h.base_value - 0.33).abs() < 1e-4,
            "Advanced wins: {}",
            h.base_value
        );
        let speed = h
            .inputs
            .iter()
            .find(|m| m.input == BrushInput::Speed1)
            .unwrap();
        assert_eq!(speed.points.len(), 2);
        let id = c.save(false);
        let again = Creator::new(Some(&id));
        let adv = again.t["advanced"].as_object().unwrap();
        assert!(adv.contains_key("hardness") && !adv.contains_key("not_a_setting"));
        let b = hokusai::myb::from_str(&again.myb()).unwrap();
        assert!((b.get(BrushSetting::Hardness).base_value - 0.33).abs() < 1e-4);
        // Reset: back to the sliders
        let mut c = again;
        c.t.remove("advanced");
        c.set("hardness", 0.9);
        let b = hokusai::myb::from_str(&c.myb()).unwrap();
        assert!((b.get(BrushSetting::Hardness).base_value - 0.9).abs() < 1e-3);
    }

    /// Every setting the brush engine has is on the Advanced page, and every input.
    #[test]
    fn the_advanced_page_has_every_setting_and_input() {
        use crate::shell::creator_advanced::{INPUTS, SETTINGS};
        for s in hokusai::BrushSetting::ALL {
            assert!(
                SETTINGS.iter().any(|i| i.cname == s.cname()),
                "{}",
                s.cname()
            );
        }
        for i in hokusai::BrushInput::ALL {
            assert!(INPUTS.iter().any(|x| x.input == *i), "{}", i.cname());
        }
        assert!(SETTINGS.iter().all(|s| s.min < s.max));
    }

    #[test]
    fn a_new_brush_starts_plain() {
        fresh();
        let c = Creator::new(None);
        assert_eq!(c.title, "New brush");
        assert_eq!(c.name, "My brush");
        assert_eq!(c.base, mine::NEW_BRUSH_BASE);
        assert_eq!(c.tex, Texture::default());
        assert!(!c.myb().is_empty());
    }

    #[test]
    fn strands_and_watercolour_switch_on_with_their_last_settings() {
        fresh();
        let mut c = Creator::new(None);
        c.set_strands(true);
        assert_eq!(c.tex.strands, Some(DEFAULT_STRANDS));
        c.strands_shown.count = 12;
        c.set_strands(false);
        assert!(!c.tex.strands_on());
        c.set_strands(true);
        assert_eq!(c.tex.strands.unwrap().count, 12);
        c.set_wash(true);
        assert_eq!(c.tex.wash, Some(DEFAULT_WASH));
        assert!(c.tex.pixels_only());
    }

    #[test]
    fn a_picture_file_becomes_a_tip() {
        fresh();
        let dir = crate::paths::test_root().join("creator-pic");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("leaf.png");
        let mut img = image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 255, 255, 255]));
        for y in 8..24 {
            for x in 8..24 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        img.save(&path).unwrap();
        let pid = add_picture(&path, "tip").expect("kept");
        let p = br::picture(&pid).unwrap();
        assert_eq!(p.kind, "tip");
        assert!(p.px.iter().any(|&v| v > 200), "dark is paint");
        assert!(pictures_of("tip").iter().any(|(i, _)| *i == pid));
        assert!(thumb_of(&pid).is_some());
    }
}
