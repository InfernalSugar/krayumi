//! The brush creator's Advanced page (S18-T11): every setting the brush engine has, in
//! groups, each with its base value and a curve for each input (pressure, speed, tilt…),
//! as MyPaint's own brush editor offers them. A setting changed here is kept whole (its
//! base and every curve) under the creator's "advanced" and wins over the simple sliders.

use hokusai::{BrushInput, BrushSetting};
use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, id};
use serde_json::{Map, Value, json};

/// A setting as the page shows it: its name in the file, what it's called here, its group
/// and the range its slider covers (libmypaint's `brushsettings.json`).
pub struct Info {
    pub cname: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub min: f32,
    pub max: f32,
}

macro_rules! info {
    ($($c:literal, $l:literal, $g:literal, $min:expr, $max:expr;)*) => {
        &[$(Info { cname: $c, label: $l, group: $g, min: $min, max: $max }),*]
    };
}

/// Every setting, in the page's groups (as Procreate's Brush Studio groups its own).
pub const SETTINGS: &[Info] = info! {
    "radius_logarithmic", "Size (log)", "Shape", -2.0, 6.0;
    "hardness", "Hardness", "Shape", 0.0, 1.0;
    "anti_aliasing", "Soft edge (pixels)", "Shape", 0.0, 5.0;
    "elliptical_dab_ratio", "Roundness (flat → round)", "Shape", 1.0, 10.0;
    "elliptical_dab_angle", "Tip angle", "Shape", 0.0, 180.0;
    "direction_filter", "Direction smoothing", "Shape", 0.0, 10.0;
    "radius_by_random", "Size jitter", "Shape", 0.0, 1.5;
    "snap_to_pixel", "Snap to pixels", "Shape", 0.0, 1.0;
    "dabs_per_basic_radius", "Spacing (by base size)", "Stroke path", 0.0, 6.0;
    "dabs_per_actual_radius", "Spacing (by size now)", "Stroke path", 0.0, 6.0;
    "dabs_per_second", "Dabs per second", "Stroke path", 0.0, 80.0;
    "offset_by_random", "Scatter", "Stroke path", 0.0, 25.0;
    "offset_by_speed", "Offset by speed", "Stroke path", -3.0, 3.0;
    "offset_by_speed_slowness", "Offset by speed: slowness", "Stroke path", 0.0, 15.0;
    "offset_x", "Offset across", "Stroke path", -40.0, 40.0;
    "offset_y", "Offset down", "Stroke path", -40.0, 40.0;
    "offset_angle", "Offset to the side", "Stroke path", -40.0, 40.0;
    "offset_angle_asc", "Offset by tilt", "Stroke path", -40.0, 40.0;
    "offset_angle_view", "Offset by view", "Stroke path", -40.0, 40.0;
    "offset_angle_2", "Offset to both sides", "Stroke path", -40.0, 40.0;
    "offset_angle_2_asc", "Offset to both sides by tilt", "Stroke path", -40.0, 40.0;
    "offset_angle_2_view", "Offset to both sides by view", "Stroke path", -40.0, 40.0;
    "offset_angle_adj", "Offset angle", "Stroke path", -180.0, 180.0;
    "offset_multiplier", "Offset size", "Stroke path", -2.0, 3.0;
    "slow_tracking", "Smoothing", "Stabilisation", 0.0, 10.0;
    "slow_tracking_per_dab", "Smoothing per dab", "Stabilisation", 0.0, 10.0;
    "tracking_noise", "Shake", "Stabilisation", 0.0, 12.0;
    "opaque", "Opacity", "Rendering", 0.0, 2.0;
    "opaque_multiply", "Opacity multiplier", "Rendering", 0.0, 2.0;
    "opaque_linearize", "Even out overlaps", "Rendering", 0.0, 2.0;
    "eraser", "Erases", "Rendering", 0.0, 1.0;
    "lock_alpha", "Keep the paint's shape (alpha lock)", "Rendering", 0.0, 1.0;
    "colorize", "Colourise", "Rendering", 0.0, 1.0;
    "posterize", "Posterise", "Rendering", 0.0, 1.0;
    "posterize_num", "Posterise levels", "Rendering", 1.0, 128.0;
    "color_h", "Hue", "Colour", 0.0, 1.0;
    "color_s", "Saturation", "Colour", -0.5, 1.5;
    "color_v", "Value", "Colour", -0.5, 1.5;
    "restore_color", "Back to the colour picked", "Colour", 0.0, 1.0;
    "change_color_h", "Shift hue", "Colour", -2.0, 2.0;
    "change_color_l", "Shift lightness", "Colour", -2.0, 2.0;
    "change_color_hsl_s", "Shift saturation (HSL)", "Colour", -2.0, 2.0;
    "change_color_v", "Shift value", "Colour", -2.0, 2.0;
    "change_color_hsv_s", "Shift saturation (HSV)", "Colour", -2.0, 2.0;
    "smudge", "Smudge", "Wet mix", 0.0, 1.0;
    "smudge_length", "Smudge length", "Wet mix", 0.0, 1.0;
    "smudge_length_log", "Smudge length (log)", "Wet mix", 0.0, 20.0;
    "smudge_radius_log", "Smudge reach", "Wet mix", -1.6, 1.6;
    "smudge_transparency", "Smudge see-through", "Wet mix", -1.0, 1.0;
    "paint_mode", "Pigment mixing", "Wet mix", 0.0, 1.0;
    "pressure_gain_log", "Pressure gain", "Inputs", -1.8, 1.8;
    "speed1_slowness", "Fine speed: slowness", "Inputs", 0.0, 0.2;
    "speed2_slowness", "Gross speed: slowness", "Inputs", 0.0, 3.0;
    "speed1_gamma", "Fine speed: gamma", "Inputs", -8.0, 8.0;
    "speed2_gamma", "Gross speed: gamma", "Inputs", -8.0, 8.0;
    "stroke_threshold", "Stroke starts at pressure", "Inputs", 0.0, 0.5;
    "stroke_duration_logarithmic", "Stroke length (log)", "Inputs", -1.0, 7.0;
    "stroke_holdtime", "Stroke hold", "Inputs", 0.0, 10.0;
    "custom_input", "Custom input", "Inputs", -5.0, 5.0;
    "custom_input_slowness", "Custom input: slowness", "Inputs", 0.0, 10.0;
    "gridmap_scale", "Grid map scale", "Inputs", -10.0, 10.0;
    "gridmap_scale_x", "Grid map scale across", "Inputs", 0.0, 10.0;
    "gridmap_scale_y", "Grid map scale down", "Inputs", 0.0, 10.0;
};

/// An input as the page shows it, and the range its curves cover.
pub struct InputInfo {
    pub input: BrushInput,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
}

pub const INPUTS: &[InputInfo] = &[
    InputInfo {
        input: BrushInput::Pressure,
        label: "Pressure",
        min: 0.0,
        max: 1.0,
    },
    InputInfo {
        input: BrushInput::Speed1,
        label: "Fine speed",
        min: 0.0,
        max: 4.0,
    },
    InputInfo {
        input: BrushInput::Speed2,
        label: "Gross speed",
        min: 0.0,
        max: 4.0,
    },
    InputInfo {
        input: BrushInput::Random,
        label: "Random",
        min: 0.0,
        max: 1.0,
    },
    InputInfo {
        input: BrushInput::Stroke,
        label: "Along the stroke",
        min: 0.0,
        max: 1.0,
    },
    InputInfo {
        input: BrushInput::Direction,
        label: "Direction",
        min: 0.0,
        max: 180.0,
    },
    InputInfo {
        input: BrushInput::DirectionAngle,
        label: "Direction (360°)",
        min: 0.0,
        max: 360.0,
    },
    InputInfo {
        input: BrushInput::AttackAngle,
        label: "Attack angle",
        min: -180.0,
        max: 180.0,
    },
    InputInfo {
        input: BrushInput::TiltDeclination,
        label: "Lean",
        min: 0.0,
        max: 90.0,
    },
    InputInfo {
        input: BrushInput::TiltAscension,
        label: "Lean direction",
        min: -180.0,
        max: 180.0,
    },
    InputInfo {
        input: BrushInput::Tilt,
        label: "Tilt",
        min: 0.0,
        max: 1.0,
    },
    InputInfo {
        input: BrushInput::TiltDeclinationX,
        label: "Lean across",
        min: -90.0,
        max: 90.0,
    },
    InputInfo {
        input: BrushInput::TiltDeclinationY,
        label: "Lean down",
        min: -90.0,
        max: 90.0,
    },
    InputInfo {
        input: BrushInput::BarrelRotation,
        label: "Pen twist",
        min: 0.0,
        max: 360.0,
    },
    InputInfo {
        input: BrushInput::Viewzoom,
        label: "Zoom",
        min: -2.77,
        max: 4.15,
    },
    InputInfo {
        input: BrushInput::BrushRadius,
        label: "Base size",
        min: -2.0,
        max: 6.0,
    },
    InputInfo {
        input: BrushInput::Custom,
        label: "Custom",
        min: -5.0,
        max: 5.0,
    },
    InputInfo {
        input: BrushInput::GridmapX,
        label: "Grid across",
        min: 0.0,
        max: 256.0,
    },
    InputInfo {
        input: BrushInput::GridmapY,
        label: "Grid down",
        min: 0.0,
        max: 256.0,
    },
];

/// What the Advanced page keeps between frames: the setting and input picked, and a point
/// being dragged on the curve.
#[derive(Debug, Default, Clone)]
pub struct AdvancedUi {
    pub pick: Option<usize>,
    pub input: usize,
    /// the point dragged, and whether the curve was held last frame
    drag: (Option<usize>, bool),
    /// every input shown, not only the usual ones
    pub all_inputs: bool,
}

/// The inputs shown first (the rest behind More…): the ones brushes use most.
const USUAL: [BrushInput; 8] = [
    BrushInput::Pressure,
    BrushInput::Speed1,
    BrushInput::Random,
    BrushInput::Stroke,
    BrushInput::Direction,
    BrushInput::TiltDeclination,
    BrushInput::BarrelRotation,
    BrushInput::Viewzoom,
];

/// A setting as it is now in `brush`: its base and curves, as the file keeps them.
fn setting_now(brush: &hokusai::Brush, s: BrushSetting) -> Value {
    let v = brush.get(s);
    let mut inputs = Map::new();
    for m in &v.inputs {
        if m.points.len() >= 2 {
            inputs.insert(
                m.input.cname().into(),
                json!(
                    m.points
                        .iter()
                        .map(|p| [p.0 as f64, p.1 as f64])
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
    json!({"base_value": v.base_value as f64, "inputs": inputs})
}

/// The Advanced page in `area` (`y` going down): `brush` is the brush as set now (`myb`),
/// `t` the creator's settings, whose "advanced" it changes. True when it changed.
pub fn page(
    f: &mut Frame,
    area: Rect,
    y: &mut f32,
    ui: &mut AdvancedUi,
    brush: &hokusai::Brush,
    t: &mut Map<String, Value>,
) -> bool {
    let th = f.theme();
    let mut changed = false;
    let mut adv: Map<String, Value> = t
        .get("advanced")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    // the curve editor under the list, for the setting picked
    let editor_h = if ui.pick.is_none() {
        0.0
    } else if ui.all_inputs {
        236.0
    } else {
        190.0
    };
    let list_area = Rect::new(
        area.x,
        *y,
        area.w,
        (area.bottom() - *y - editor_h).max(80.0),
    );
    let row = 30.0;
    let mut groups: Vec<&str> = Vec::new();
    for s in SETTINGS {
        if !groups.contains(&s.group) {
            groups.push(s.group);
        }
    }
    let content = SETTINGS.len() as f32 * row + groups.len() as f32 * 26.0;
    let mut set: Option<(usize, f32)> = None;
    let mut picked = None;
    crate::shell::panel::list(
        f,
        "creator/advanced",
        list_area,
        |_, _| content,
        |f, r| {
            let mut yy = r.y;
            for g in &groups {
                let l = f.lay_out(g, &Style::body(12.0, alpha(th.ink, 0.6)).weight(700), None);
                f.put_text(&l, r.x, yy + 8.0);
                yy += 26.0;
                for (i, s) in SETTINGS.iter().enumerate().filter(|(_, s)| s.group == *g) {
                    let Some(bs) = BrushSetting::from_cname(s.cname) else {
                        continue;
                    };
                    let v = brush.get(bs);
                    let curves = v.inputs.iter().filter(|m| m.points.len() >= 2).count();
                    let mine = adv.contains_key(s.cname);
                    let on = ui.pick == Some(i);
                    let lr = Rect::new(r.x, yy, r.w * 0.48, row - 4.0);
                    let res = f.interact(id(&format!("creator/adv/{i}")), lr);
                    if on || res.hovered {
                        f.put(
                            Quad::rect(
                                lr.x,
                                lr.y,
                                lr.w,
                                lr.h,
                                alpha(th.ink, if on { 0.1 } else { 0.05 }),
                            )
                            .radius(6.0),
                        );
                    }
                    let text = format!(
                        "{}{}{}",
                        s.label,
                        if curves > 0 {
                            format!("  ⤳{curves}")
                        } else {
                            String::new()
                        },
                        if mine { "  •" } else { "" }
                    );
                    let l = f.lay_out(
                        &text,
                        &Style::body(12.0, th.ink).weight(if on { 700 } else { 500 }),
                        Some(lr.w - 8.0),
                    );
                    f.put_text(&l, lr.x + 6.0, lr.y + (lr.h - l.height) / 2.0);
                    if res.clicked {
                        picked = Some(i);
                    }
                    // the base value: a slider and its number
                    let sw = r.w * 0.52 - 52.0;
                    let mut u = v.base_value.clamp(s.min, s.max);
                    f.row_in(Rect::new(r.x + r.w * 0.48, yy, sw, row - 4.0), 0.0, |f| {
                        if f.slider(&format!("creator/adv-base/{i}"), &mut u, s.min, s.max, sw)
                            .changed
                        {
                            set = Some((i, u));
                        }
                    });
                    let n = f.lay_out(
                        &number(v.base_value),
                        &Style::body(11.0, alpha(th.ink, 0.7)),
                        None,
                    );
                    f.put_text(&n, r.right() - n.width, yy + (row - 4.0 - n.height) / 2.0);
                    yy += row;
                }
            }
        },
    );
    if let Some(i) = picked {
        ui.pick = if ui.pick == Some(i) { None } else { Some(i) };
        ui.drag = (None, false);
    }
    if let Some((i, u)) = set {
        let s = &SETTINGS[i];
        if let Some(bs) = BrushSetting::from_cname(s.cname) {
            let mut v = adv
                .get(s.cname)
                .cloned()
                .unwrap_or_else(|| setting_now(brush, bs));
            v["base_value"] = json!(((u as f64) * 1e4).round() / 1e4);
            adv.insert(s.cname.into(), v);
            changed = true;
        }
    }
    *y = list_area.bottom() + 8.0;
    // the picked setting's curves: an input picked from chips, its curve dragged
    if let Some(i) = ui.pick {
        let s = &SETTINGS[i];
        let Some(bs) = BrushSetting::from_cname(s.cname) else {
            return false;
        };
        let mut v = adv
            .get(s.cname)
            .cloned()
            .unwrap_or_else(|| setting_now(brush, bs));
        let l = f.lay_out(
            &format!("{}: how the inputs change it", s.label),
            &Style::body(13.0, th.ink).weight(700),
            Some(area.w),
        );
        f.put_text(&l, area.x, *y);
        *y += l.height + 6.0;
        // the inputs as chips (• one with a curve)
        let mut x = area.x;
        let shown: Vec<usize> = (0..INPUTS.len())
            .filter(|&k| {
                ui.all_inputs
                    || k == ui.input
                    || USUAL.contains(&INPUTS[k].input)
                    || v["inputs"].get(INPUTS[k].input.cname()).is_some()
            })
            .chain(std::iter::once(usize::MAX))
            .collect();
        for k in shown {
            // (the last chip: more inputs, or fewer)
            if k == usize::MAX {
                let text = if ui.all_inputs { "Fewer" } else { "More…" };
                let lt = f.lay_out(text, &Style::body(11.0, th.ink).weight(700), None);
                let w = lt.width + 14.0;
                if x + w > area.right() {
                    x = area.x;
                    *y += 24.0;
                }
                let cr = Rect::new(x, *y, w, 20.0);
                let res = f.interact(id("creator/adv-more"), cr);
                f.put(
                    Quad::rect(cr.x, cr.y, cr.w, cr.h, [0.0; 4])
                        .radius(10.0)
                        .border(1.0, alpha(th.ink, if res.hovered { 0.5 } else { 0.25 })),
                );
                f.put_text(&lt, cr.x + 7.0, cr.y + (cr.h - lt.height) / 2.0);
                if res.clicked {
                    ui.all_inputs = !ui.all_inputs;
                }
                continue;
            }
            let inp = &INPUTS[k];
            let has = v["inputs"].get(inp.input.cname()).is_some();
            let text = if has {
                format!("{} •", inp.label)
            } else {
                inp.label.to_string()
            };
            let lt = f.lay_out(&text, &Style::body(11.0, th.ink).weight(600), None);
            let w = lt.width + 14.0;
            if x + w > area.right() {
                x = area.x;
                *y += 24.0;
            }
            let cr = Rect::new(x, *y, w, 20.0);
            let res = f.interact(id(&format!("creator/adv-input/{k}")), cr);
            let on = ui.input == k;
            f.put(
                Quad::rect(
                    cr.x,
                    cr.y,
                    cr.w,
                    cr.h,
                    if on {
                        th.coral
                    } else {
                        alpha(th.ink, if res.hovered { 0.1 } else { 0.05 })
                    },
                )
                .radius(10.0),
            );
            let lt = f.lay_out(
                &text,
                &Style::body(11.0, if on { th.card } else { th.ink }).weight(600),
                None,
            );
            f.put_text(&lt, cr.x + 7.0, cr.y + (cr.h - lt.height) / 2.0);
            if res.clicked {
                ui.input = k;
                ui.drag = (None, false);
            }
            x += w + 4.0;
        }
        *y += 28.0;
        let inp = &INPUTS[ui.input.min(INPUTS.len() - 1)];
        let span = (s.max - s.min).max(0.01);
        let gr = Rect::new(
            area.x,
            *y,
            area.w - 90.0,
            (area.bottom() - *y - 4.0).clamp(60.0, 120.0),
        );
        let mut pts: Vec<(f32, f32)> = v["inputs"]
            .get(inp.input.cname())
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|p| Some((p.get(0)?.as_f64()? as f32, p.get(1)?.as_f64()? as f32)))
                    .collect()
            })
            .unwrap_or_default();
        // (the height fits the curve: a quarter of the setting's range, more as it needs)
        let tall = pts
            .iter()
            .fold(span * 0.25, |m, p| m.max(p.1.abs() * 1.25))
            .min(span);
        if curve(
            f,
            gr,
            &mut pts,
            (inp.min, inp.max),
            (-tall, tall),
            &mut ui.drag,
        ) {
            let Some(ins) = v["inputs"].as_object_mut() else {
                return false;
            };
            if pts.len() >= 2 {
                ins.insert(
                    inp.input.cname().into(),
                    json!(
                        pts.iter()
                            .map(|p| [p.0 as f64, p.1 as f64])
                            .collect::<Vec<_>>()
                    ),
                );
            } else {
                ins.remove(inp.input.cname());
            }
            adv.insert(s.cname.into(), v.clone());
            changed = true;
        }
        // its curve away, or the whole setting back as the brush had it
        let br = Rect::new(gr.right() + 10.0, gr.y, 80.0, 30.0);
        if crate::shell::kit::pill(
            f,
            "creator/adv-clear",
            br,
            "No curve",
            krayumi_ui::ui::Kind::Secondary,
            v["inputs"].get(inp.input.cname()).is_some(),
        ) {
            if let Some(ins) = v["inputs"].as_object_mut() {
                ins.remove(inp.input.cname());
            }
            adv.insert(s.cname.into(), v.clone());
            changed = true;
        }
        let rr = Rect::new(gr.right() + 10.0, gr.y + 38.0, 80.0, 30.0);
        if crate::shell::kit::pill(
            f,
            "creator/adv-reset",
            rr,
            "Reset",
            krayumi_ui::ui::Kind::Secondary,
            adv.contains_key(s.cname),
        ) {
            adv.remove(s.cname);
            changed = true;
        }
        let hint = f.lay_out(
            &format!(
                "{} {}–{} across; the change, up",
                inp.label,
                number(inp.min),
                number(inp.max)
            ),
            &Style::body(10.0, alpha(th.ink, 0.6)),
            Some(80.0),
        );
        f.put_text(&hint, gr.right() + 10.0, gr.y + 76.0);
        *y = gr.bottom() + 4.0;
    }
    if changed {
        if adv.is_empty() {
            t.remove("advanced");
        } else {
            t.insert("advanced".into(), Value::Object(adv));
        }
    }
    changed
}

fn number(v: f32) -> String {
    if v.abs() >= 100.0 || v.fract().abs() < 1e-4 {
        format!("{}", v.round())
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

/// A curve editor in `r`: points (x across `xr`, y up `yr`) drawn joined straight, as
/// MyPaint joins them; a press near a point drags it, a press elsewhere adds one, a
/// point dragged off the graph goes. True when the points changed.
fn curve(
    f: &mut Frame,
    r: Rect,
    pts: &mut Vec<(f32, f32)>,
    xr: (f32, f32),
    yr: (f32, f32),
    drag: &mut (Option<usize>, bool),
) -> bool {
    let th = f.theme();
    let to = |p: (f32, f32)| {
        (
            r.x + (p.0 - xr.0) / (xr.1 - xr.0) * r.w,
            r.bottom() - (p.1 - yr.0) / (yr.1 - yr.0) * r.h,
        )
    };
    let from = |x: f32, y: f32| {
        (
            (xr.0 + (x - r.x) / r.w * (xr.1 - xr.0)).clamp(xr.0, xr.1),
            (yr.0 + (r.bottom() - y) / r.h * (yr.1 - yr.0)).clamp(yr.0, yr.1),
        )
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, alpha(th.ink, 0.04)).radius(6.0));
    // the zero line: no change
    let (_, zy) = to((xr.0, 0.0));
    f.put(Quad::rect(r.x, zy, r.w, 1.0, alpha(th.ink, 0.25)));
    for seg in pts.windows(2) {
        let (a, b) = (to(seg[0]), to(seg[1]));
        f.put(Quad::segment(a, b, 2.0, th.coral));
    }
    for p in pts.iter() {
        let (x, y) = to(*p);
        f.put(
            Quad::rect(x - 4.0, y - 4.0, 8.0, 8.0, th.card)
                .radius(4.0)
                .border(2.0, th.coral),
        );
    }
    let res = f.interact(id("creator/adv-curve"), r.inset(-8.0));
    let ptr = f.pointer();
    let mut changed = false;
    let pressed = res.held && !drag.1;
    drag.1 = res.held;
    if pressed {
        let near = pts.iter().enumerate().map(|(i, p)| {
            let (x, y) = to(*p);
            (i, (x - ptr.x).hypot(y - ptr.y))
        });
        match near.min_by(|a, b| a.1.total_cmp(&b.1)) {
            Some((i, d)) if d < 10.0 => drag.0 = Some(i),
            _ => {
                // (a new curve starts as a line from no change at the left)
                if pts.is_empty() {
                    pts.push((xr.0, 0.0));
                }
                let new = from(ptr.x, ptr.y);
                pts.push(new);
                pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                // (it's dragged on from here)
                drag.0 = pts.iter().position(|p| *p == new);
                changed = true;
            }
        }
    }
    if let Some(i) = drag.0
        && i < pts.len()
    {
        if res.held {
            let off = !r.inset(-24.0).contains(ptr.x, ptr.y);
            if off && pts.len() > 2 {
                pts.remove(i);
                drag.0 = None;
            } else {
                pts[i] = from(ptr.x, ptr.y);
                // (kept in order, none on another's x)
                let lo = if i > 0 { pts[i - 1].0 + 1e-3 } else { xr.0 };
                let hi = if i + 1 < pts.len() {
                    pts[i + 1].0 - 1e-3
                } else {
                    xr.1
                };
                pts[i].0 = pts[i].0.clamp(lo.min(hi), hi.max(lo));
            }
            changed = true;
        } else {
            drag.0 = None;
        }
    }
    changed
}
