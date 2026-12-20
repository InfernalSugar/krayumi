//! The Adjust panel (Ctrl+U), as the current app's: a card over the canvas's right side
//! (in the canvas-first interface, under the Adjust button)
//! (not a pop-up: the canvas stays in view, its preview changing as the sliders move) with
//! the kinds as tabs, each kind's settings, and Apply / Cancel.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::adjust::{
    self, APPLY, AdjustUi, BALANCE, BALANCE_RANGES, BALANCE_SLIDERS, CANCEL, FILTER_GROUPS,
    FILTERS, KINDS, LAYER_KINDS, MAPS, OPEN, filter_group, filter_info,
};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 580.0;
/// One adjustment alone, opened from the Adjustments list (#1149).
const SINGLE_W: f32 = 420.0;
/// The kinds' icons (as [`KINDS`] names them).
const KIND_ICONS: [&str; 6] = [
    "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z",
    "M3 19C8 19 10 5 21 5",
    "M4 19v-9 M9 19V5 M14 19v-6 M19 19V8",
    "M4 4h16v16H4z M4 20L20 4",
    "M12 4v16 M5 9h4 M15 15h4 M5 9a2 2 0 1 0 4 0 M15 15a2 2 0 1 0 4 0",
    "M4 6h16 M7 12h10 M10 18h4",
];
const PAD: f32 = 18.0;
const CURVE: f32 = 220.0;

/// Ctrl+U opens or closes it; while it's open Enter keeps it, Escape puts it back.
pub fn keys(f: &mut Frame, s: &mut State) {
    if f.typing() {
        return;
    }
    if f.take_key("u", true) {
        s.actions.push(Action::Other(OPEN.into()));
    }
    if s.adjust.is_some() {
        if f.take_key("Return", false) || f.take_key("KP_Enter", false) {
            s.actions.push(Action::Other(APPLY.into()));
        }
        if f.take_key("Escape", false) {
            s.actions.push(Action::Other(CANCEL.into()));
        }
    }
}

/// The panel, at the canvas card's right side.
pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(mut ui) = s.adjust.clone() else {
        return;
    };
    // (as tall as what it holds, as the last pass measured it: Apply / Cancel never peek
    // out at its foot; up from its place where the window's foot is nearer)
    let key = format!("adjust/content/{}", ui.kind);
    let h = f.value(&key, height(&ui) - 2.0 * PAD) + 2.0 * PAD;
    let win = f.window();
    // (in the canvas-first interface: clear of the corners' controls)
    let room = crate::shell::corners::clear_of(card);
    let foot = if room == card {
        win.bottom() - 8.0
    } else {
        room.bottom().min(win.bottom() - 8.0)
    };
    let y = (room.y + 70.0).min(foot - h).max(win.y + 8.0);
    // (one adjustment alone: narrower, as the list's design)
    let w = if ui.single.is_some() { SINGLE_W } else { W };
    let mut rect = Rect::new(room.right() - w - 16.0, y, w, h);
    // (in the canvas-first interface: under the Adjust button that opened it, #1138)
    if room != card {
        let (bx, by) = (
            f.value(crate::shell::corners::ADJUST_AT_X, -1.0),
            f.value(crate::shell::corners::ADJUST_AT_Y, -1.0),
        );
        if bx >= 0.0 && by >= 0.0 {
            let x = (bx - 8.0).min(win.right() - w - 8.0).max(win.x + 8.0);
            let y = (by + 8.0).min(foot - h).max(win.y + 8.0);
            rect = Rect::new(x, y, w, h);
        }
    }
    let mut actions = Vec::new();
    let colour = s.colour;
    let palette: Vec<[f32; 4]> = s.palette.iter().map(|(_, c)| *c).collect();
    let mut saved = s.settings.gradient_presets.clone();
    // the filter plugins switched on (Settings › Plugins)
    let plugins = crate::plugins::filters_on(&s.settings);
    // (one switched off meanwhile: back to the built-in filters)
    if let Some(id) = &ui.plugin
        && !plugins.iter().any(|p| &p.manifest.id == id)
    {
        ui.plugin = None;
        ui.fa = filter_info(FILTERS[ui.filter.min(FILTERS.len() - 1)].0).1;
    }
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.name_rect("window/Adjust", rect);
        f.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, rect.w, rect.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.column_in(rect.inset(PAD), 10.0, |f| {
            let y0 = f.remaining().y;
            body(
                f,
                &mut ui,
                colour,
                &mut actions,
                &mut saved,
                &palette,
                &plugins,
            );
            let used = (f.remaining().y - y0 - 10.0).max(40.0);
            if (f.value(&key, used) - used).abs() > 0.5 {
                f.set_value(&key, used);
                f.again_at(std::time::Instant::now());
            }
        });
    });
    s.adjust = Some(ui);
    s.actions.extend(actions);
    s.settings.gradient_presets = saved;
}

fn height(ui: &AdjustUi) -> f32 {
    // (each row and the 10 px between rows)
    let rows: &[f32] = match ui.kind {
        0 => &[42.0, 42.0, 42.0, 42.0, 42.0, 36.0],
        1 => &[44.0, CURVE, 4.0, 34.0],
        2 => &[42.0, 42.0, 42.0, 42.0, 42.0],
        3 if crate::shell::engine::adjust::map_ramp(ui).is_some() => {
            &[crate::shell::gradient_ui::EDITOR_H, 44.0]
        }
        3 => &[44.0, 44.0, 44.0, 44.0, 44.0],
        BALANCE => &[44.0, 42.0, 42.0, 42.0, 36.0, 30.0],
        _ => {
            let kind = FILTERS[ui.filter.min(FILTERS.len() - 1)].0;
            let (group, _) = filter_group(ui.filter);
            let (sliders, _, mono, seeded) = filter_info(kind);
            let tab_rows = FILTER_GROUPS[group].1.div_ceil(4);
            let extra =
                usize::from(mono) + usize::from(seeded) + usize::from(kind == "colour-alpha");
            // (the group tabs, the filter tabs, switches and buttons; the sliders; the hint)
            let body = (1 + tab_rows + extra) as f32 * 54.0 + sliders.len() as f32 * 52.0 + 26.0;
            return PAD * 2.0 + 34.0 + 10.0 + 44.0 + 10.0 + body + 6.0 + 10.0 + 44.0;
        }
    };
    let body: f32 = rows.iter().map(|r| r + 10.0).sum();
    // heading, the kinds, the body, a gap, Apply / Cancel
    PAD * 2.0 + 34.0 + 10.0 + 44.0 + 10.0 + body + 6.0 + 10.0 + 44.0
}

fn label(f: &mut Frame, text: &str, value: &str) {
    let t = f.theme();
    let l = f.lay_out(text, &Style::body(13.0, t.ink).weight(600), None);
    let vl = f.lay_out(value, &Style::body(13.0, kit::subtle()).weight(600), None);
    let r = f.alloc(0.0, l.height);
    f.put_text(&l, r.x, r.y);
    f.put_text(&vl, r.right() - vl.width, r.y);
}

#[allow(clippy::too_many_arguments)]
fn slider(
    f: &mut Frame,
    name: &str,
    text: &str,
    v: &mut f32,
    min: f32,
    max: f32,
    scale: f32,
    unit: &str,
) {
    let iw = W - 2.0 * PAD;
    label(f, text, &format!("{}{unit}", (*v * scale).round()));
    let mut x = *v;
    if f.slider(&format!("adjust/{name}"), &mut x, min, max, iw)
        .changed
    {
        *v = x;
    }
}

fn body(
    f: &mut Frame,
    ui: &mut AdjustUi,
    colour: [f32; 4],
    actions: &mut Vec<Action>,
    saved: &mut Vec<crate::shell::engine::gradients::Saved>,
    palette: &[[f32; 4]],
    plugins: &[krayumi_plugins::Plugin],
) {
    let on_layer = ui.layer.is_some();
    // (opened on one from the Adjustments list, #1149: its name, a way back to the list,
    // and only its own controls)
    let single = ui.single.clone();
    if let Some(name) = &single {
        if f.button("adjust/back", "‹ Adjustments", Kind::Secondary)
            .clicked
        {
            actions.push(Action::Other(CANCEL.into()));
            crate::shell::adjust_list::reopen(f);
        }
        f.heading(name);
    } else {
        f.heading(if on_layer {
            "Adjustment layer"
        } else {
            "Adjust the layer"
        });
    }
    let mut k = ui.kind;
    // (an adjustment layer: no filters, they change the pixels)
    let kinds: &[&str] = if on_layer {
        &KINDS[..LAYER_KINDS]
    } else {
        &KINDS
    };
    let tiles: Vec<(&str, &str)> = KIND_ICONS
        .iter()
        .copied()
        .zip(kinds.iter().copied())
        .collect();
    if single.is_none() && f.icon_tabs("adjust/kind", &tiles, &mut k, &[]).changed {
        ui.kind = k;
    }
    match ui.kind {
        0 => {
            slider(f, "hue", "Hue", &mut ui.hue, -180.0, 180.0, 1.0, "°");
            slider(
                f,
                "saturation",
                "Saturation",
                &mut ui.saturation,
                -1.0,
                1.0,
                100.0,
                "%",
            );
            slider(
                f,
                "brightness",
                "Brightness",
                &mut ui.brightness,
                -1.0,
                1.0,
                100.0,
                "%",
            );
            slider(
                f,
                "contrast",
                "Contrast",
                &mut ui.contrast,
                -1.0,
                1.0,
                100.0,
                "%",
            );
            if on_layer {
                kit::text(
                    f,
                    "Changes everything below it; paint on its mask to keep it off places.",
                    12.0,
                    kit::subtle(),
                    500,
                );
            } else {
                slider(f, "blur", "Blur", &mut ui.blur, 0.0, 40.0, 1.0, " px");
                let mut rc = ui.recolour;
                if f.toggle(
                    "adjust/recolour",
                    "Recolour with the colour picked",
                    &mut rc,
                )
                .changed
                {
                    ui.recolour = rc;
                }
            }
            let _ = colour;
        }
        1 => {
            let mut ch = ui.channel;
            if f.tabs("adjust/channel", &["RGB", "Red", "Green", "Blue"], &mut ch)
                .changed
            {
                ui.channel = ch;
            }
            curve_editor(f, ui);
            f.alloc(0.0, 4.0);
            kit::text(
                f,
                "Drag a point; click to add one; drag one off the box to take it away.",
                12.0,
                kit::subtle(),
                500,
            );
        }
        2 => {
            let names = [
                "Input black",
                "Input white",
                "Midtones",
                "Output black",
                "Output white",
            ];
            for (i, n) in names.iter().enumerate() {
                let (min, max, scale, unit) = if i == 2 {
                    (0.1, 9.99, 100.0, "%")
                } else {
                    (0.0, 1.0, 100.0, "%")
                };
                let mut v = ui.levels[i];
                slider(f, &format!("levels-{i}"), n, &mut v, min, max, scale, unit);
                ui.levels[i] = v;
            }
        }
        3 => {
            match crate::shell::engine::adjust::map_ramp(ui) {
                // none yet: a preset to start from
                None => {
                    for (i, (_, name, _)) in MAPS.iter().enumerate() {
                        if f.button(&format!("adjust/map-{i}"), name, Kind::Secondary)
                            .clicked
                        {
                            ui.map = Some(i);
                            ui.map_ramp = None;
                        }
                    }
                }
                // its colours in the gradient editor (the presets among its presets)
                Some(mut ramp) => {
                    let extra: Vec<(&str, brush::gradient::Ramp)> = MAPS
                        .iter()
                        .map(|(_, n, st)| (*n, crate::shell::engine::gradients::preset(st)))
                        .collect();
                    let r = f.alloc(0.0, crate::shell::gradient_ui::EDITOR_H);
                    if crate::shell::gradient_ui::editor(
                        f,
                        "adjust/map",
                        Rect::new(r.x - 10.0, r.y, r.w + 10.0, r.h),
                        &mut ramp,
                        &mut ui.map_edit,
                        [colour[0], colour[1], colour[2]],
                        saved,
                        &extra,
                        palette,
                        false,
                    ) {
                        // (a preset's colours exactly: that preset)
                        ui.map = MAPS.iter().position(|(_, _, st)| {
                            crate::shell::engine::gradients::preset(st) == ramp
                        });
                        ui.map_ramp = ui.map.is_none().then_some(ramp);
                    }
                    if f.button("adjust/map-off", "No gradient map", Kind::Secondary)
                        .clicked
                    {
                        ui.map = None;
                        ui.map_ramp = None;
                    }
                }
            }
        }
        BALANCE => {
            // the range being changed, its three sliders (cyan to red, magenta to green,
            // yellow to blue), and whether the lightness is kept
            let mut r = ui.balance_range.min(2);
            if f.tabs("adjust/balance-range", &BALANCE_RANGES, &mut r)
                .changed
            {
                ui.balance_range = r;
            }
            for (k, (from, to)) in BALANCE_SLIDERS.iter().enumerate() {
                let mut v = ui.balance[r][k];
                slider(
                    f,
                    &format!("balance-{k}"),
                    &format!("{from} – {to}"),
                    &mut v,
                    -1.0,
                    1.0,
                    100.0,
                    "",
                );
                ui.balance[r][k] = v;
            }
            let mut keep = ui.keep_light;
            if f.toggle("adjust/keep-light", "Keep lightness", &mut keep)
                .changed
            {
                ui.keep_light = keep;
            }
            kit::text(
                f,
                "Warm the shadows, cool the highlights: each range moves on its own.",
                12.0,
                kit::subtle(),
                500,
            );
        }
        _ => {
            // the groups, then the group's filters in rows of four tabs (a plugin picked:
            // none of them shows picked)
            let (group, start) = filter_group(ui.filter);
            let groups: Vec<&str> = FILTER_GROUPS.iter().map(|(n, _)| *n).collect();
            let mut g = group;
            let mut i = ui.filter;
            // (a built-in filter clicked: it takes over from a plugin)
            let mut clicked = false;
            if single.is_some() {
                // (just this filter: no other filters to pick)
            } else if f.tabs("adjust/filter-group", &groups, &mut g).changed && g != group {
                i = FILTER_GROUPS[..g].iter().map(|(_, n)| n).sum();
                clicked = true;
            } else {
                let names: Vec<&str> = FILTERS[start..start + FILTER_GROUPS[group].1]
                    .iter()
                    .map(|(_, n)| *n)
                    .collect();
                for (row, names) in names.chunks(4).enumerate() {
                    let at = start + row * 4;
                    let shown = ui.plugin.is_none() && (at..at + names.len()).contains(&i);
                    let mut picked = if shown { i - at } else { usize::MAX };
                    if f.tabs(&format!("adjust/filter-{row}"), names, &mut picked)
                        .changed
                    {
                        i = picked + at;
                        clicked = true;
                    }
                }
            }
            if clicked || i != ui.filter {
                ui.filter = i;
                ui.plugin = None;
                ui.fa = filter_info(FILTERS[i].0).1;
            }
            // your plugins (switched on in Settings › Plugins), a tab each
            if !plugins.is_empty() && single.is_none() {
                label(f, "Your plugins", "");
                let names: Vec<&str> = plugins.iter().map(|p| p.manifest.name.as_str()).collect();
                for (row, chunk) in names.chunks(3).enumerate() {
                    let at = row * 3;
                    let mut picked = ui
                        .plugin
                        .as_ref()
                        .and_then(|id| plugins.iter().position(|p| &p.manifest.id == id))
                        .filter(|k| (at..at + chunk.len()).contains(k))
                        .map_or(usize::MAX, |k| k - at);
                    if f.tabs(&format!("adjust/plugin-{row}"), chunk, &mut picked)
                        .changed
                        && let Some(p) = plugins.get(at + picked)
                    {
                        ui.plugin = Some(p.manifest.id.clone());
                        ui.fa = p.defaults();
                    }
                }
            }
            if let Some(p) = ui
                .plugin
                .as_ref()
                .and_then(|id| plugins.iter().find(|p| &p.manifest.id == id))
            {
                if !p.manifest.about.is_empty() {
                    kit::text(f, &p.manifest.about, 12.0, kit::subtle(), 500);
                }
                for (k, prm) in p.manifest.params.iter().enumerate().take(4) {
                    let (scale, unit) = if prm.max - prm.min <= 1.0 {
                        (100.0, "%")
                    } else {
                        (1.0, "")
                    };
                    let mut v = ui.fa[k];
                    slider(
                        f,
                        &format!("plugin-{k}"),
                        &prm.name,
                        &mut v,
                        prm.min,
                        prm.max,
                        scale,
                        unit,
                    );
                    ui.fa[k] = v;
                }
            } else {
                if FILTERS[ui.filter].0 == "colour-alpha"
                    && f.button("adjust/paper", "Use the current colour", Kind::Secondary)
                        .clicked
                {
                    ui.fa[1..4].copy_from_slice(&colour[..3]);
                }
                let (sliders, _, mono, seeded) = filter_info(FILTERS[ui.filter].0);
                for (k, name, min, max, scale, unit) in sliders {
                    let mut v = ui.fa[k];
                    slider(
                        f,
                        &format!("filter-{k}"),
                        name,
                        &mut v,
                        min,
                        max,
                        scale,
                        unit,
                    );
                    ui.fa[k] = v;
                }
                if let Some((_, name, ..)) = filter_info(FILTERS[ui.filter].0).0.first() {
                    label(
                        f,
                        &format!("Drag across the canvas to change {}", name.to_lowercase()),
                        "",
                    );
                }
                if mono {
                    let mut m = ui.mono;
                    if f.toggle("adjust/mono", "Grey", &mut m).changed {
                        ui.mono = m;
                    }
                }
                if seeded
                    && f.button("adjust/seed", "Another pattern", Kind::Secondary)
                        .clicked
                {
                    ui.seed = ui.seed % 9973 + 1;
                }
            }
        }
    }
    // painted on with the brush instead of over the whole layer
    if !on_layer {
        let mut on = ui.paint;
        if f.toggle("adjust/paint", "Paint it on", &mut on).changed {
            ui.paint = on;
        }
        if ui.paint {
            kit::text(
                f,
                "Paint on the canvas where it should show, with any brush; the Eraser takes it back.",
                12.0,
                kit::subtle(),
                500,
            );
        }
    }
    f.alloc(0.0, 6.0);
    let row = f.alloc(0.0, 44.0);
    let wa = kit::pill_width(f, "Apply");
    if kit::pill(
        f,
        "adjust/apply",
        Rect::new(row.x, row.y, wa, 44.0),
        "Apply",
        Kind::Primary,
        true,
    ) {
        actions.push(Action::Other(APPLY.into()));
    }
    let wc = kit::pill_width(f, "Cancel");
    if kit::pill(
        f,
        "adjust/cancel",
        Rect::new(row.x + wa + 10.0, row.y, wc, 44.0),
        "Cancel",
        Kind::Secondary,
        true,
    ) {
        actions.push(Action::Other(CANCEL.into()));
    }
}

/// The curve of the channel being edited: its points dragged, added by a click, taken away
/// by dragging off the box (the ends stay); the curve drawn as the engine applies it.
fn curve_editor(f: &mut Frame, ui: &mut AdjustUi) {
    let t = f.theme();
    let r = f.alloc(CURVE, CURVE);
    let r = Rect::new(r.x, r.y, CURVE, CURVE);
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.tablist).radius(8.0));
    for k in 1..4 {
        let v = k as f32 / 4.0;
        f.put(Quad::rect(r.x + r.w * v, r.y, 1.0, r.h, alpha(t.ink, 0.1)));
        f.put(Quad::rect(r.x, r.y + r.h * v, r.w, 1.0, alpha(t.ink, 0.1)));
    }
    let ch = ui.channel.min(3);
    let to_screen = |p: (f32, f32)| (r.x + p.0 * r.w, r.bottom() - p.1 * r.h);
    let to_curve = |x: f32, y: f32| {
        (
            ((x - r.x) / r.w).clamp(0.0, 1.0),
            ((r.bottom() - y) / r.h).clamp(0.0, 1.0),
        )
    };
    let res = f.interact(id("adjust/curve"), r);
    let p = f.pointer();
    if res.held && p.pressed && ui.curve_drag.is_none() {
        // a point under the press, or a new one
        let pts = &ui.curves[ch];
        let hit = pts.iter().position(|q| {
            let s = to_screen(*q);
            (s.0 - p.x).hypot(s.1 - p.y) <= 10.0
        });
        let i = match hit {
            Some(i) => i,
            None => {
                let c = to_curve(p.x, p.y);
                let pts = &mut ui.curves[ch];
                let at = pts.iter().position(|q| q.0 > c.0).unwrap_or(pts.len());
                pts.insert(at, c);
                at
            }
        };
        ui.curve_drag = Some(i);
    } else if res.held
        && let Some(i) = ui.curve_drag
    {
        let pts = &mut ui.curves[ch];
        let n = pts.len();
        if i < n {
            let outside = !r.inset(-24.0).contains(p.x, p.y);
            if outside && i > 0 && i + 1 < n {
                // dragged off: taken away
                pts.remove(i);
                ui.curve_drag = None;
            } else {
                let mut c = to_curve(p.x, p.y);
                // (between its neighbours; the ends stay at the box's sides)
                let lo = if i == 0 { 0.0 } else { pts[i - 1].0 + 0.004 };
                let hi = if i + 1 == n {
                    1.0
                } else {
                    pts[i + 1].0 - 0.004
                };
                c.0 = if i == 0 {
                    0.0
                } else if i + 1 == n {
                    1.0
                } else {
                    c.0.clamp(lo, hi)
                };
                pts[i] = c;
            }
        }
    } else if !res.held {
        ui.curve_drag = None;
    }
    // the curve, as the engine applies it
    let col = match ch {
        1 => krayumi_ui::theme::hex(0xE0453A),
        2 => krayumi_ui::theme::hex(0x22A05A),
        3 => krayumi_ui::theme::hex(0x3D6BFF),
        _ => t.ink,
    };
    let table = adjust::curve_points(&ui.curves[ch]);
    for (i, w) in table.windows(2).enumerate() {
        let (x0, y0) = to_screen((i as f32 / 255.0, w[0]));
        let (_, y1) = to_screen(((i + 1) as f32 / 255.0, w[1]));
        let (top, bottom) = (y0.min(y1), y0.max(y1));
        f.put(Quad::rect(
            x0,
            top - 1.0,
            r.w / 255.0 + 0.5,
            bottom - top + 2.0,
            col,
        ));
    }
    for q in &ui.curves[ch] {
        let (x, y) = to_screen(*q);
        f.put(
            Quad::rect(x - 5.0, y - 5.0, 10.0, 10.0, t.card)
                .radius(5.0)
                .border(2.0, col),
        );
    }
}
