//! The layer style window (the current app's Layers panel's Layer style): a stroke around
//! the layer's paint, a drop shadow and an outer glow, each switched on and set; the canvas
//! shows them as they change. Done keeps them as one undo step; Cancel puts them back.
//! (The engine reads the layer's style into it, shows each change, and keeps or puts back:
//! [`crate::shell::engine::layer_style_tick`].)

use brush::style::{LayerStyle, PatternKind, SMART_FILTERS, SmartFilter, StrokePosition};
use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::engine::adjust::{FILTERS, filter_info};
use super::kit;
use crate::state::State;

/// The window's own state (in [`crate::shell::dialogs::DialogsUi`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleWin {
    pub open: bool,
    pub(crate) was: bool,
    /// the painter's layer it's for, and its name
    pub layer: u32,
    pub name: String,
    /// the style as set here
    pub style: LayerStyle,
    /// the engine read the layer's style into it
    pub loaded: bool,
    /// closed with Cancel: the style goes back
    pub cancelled: bool,
    /// the Screentone window: the same layer style, only its tone shown
    pub tone_mode: bool,
    /// the tone's settings while it's switched off (so switching it on again keeps them)
    pub kept_tone: brush::tone::Tone,
    /// the layer was made for it (New screentone layer): Cancel takes the layer away too
    pub made: bool,
}

impl StyleWin {
    pub fn show(&mut self, layer: u32, name: &str) {
        *self = StyleWin {
            open: true,
            layer,
            name: name.to_string(),
            ..Default::default()
        };
    }

    /// The Screentone window for a layer.
    pub fn show_tone(&mut self, layer: u32, name: &str) {
        self.show(layer, name);
        self.tone_mode = true;
    }
}

const SIZE: (f32, f32) = (560.0, 760.0);
/// The pattern overlay's patterns, as the choices show them.
const PATTERNS: [(PatternKind, &str); 4] = [
    (PatternKind::Dots, "Dots"),
    (PatternKind::Stripes, "Stripes"),
    (PatternKind::Checks, "Checks"),
    (PatternKind::Grid, "Grid"),
];
pub(crate) const ROW: f32 = 44.0;

pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if s.dialogs.style.tone_mode {
        return super::tone_ui::window(f, win, s);
    }
    let mut open = s.dialogs.style.open;
    let mut was = s.dialogs.style.was;
    let colour = [s.colour[0], s.colour[1], s.colour[2]];
    let mut done: Option<bool> = None;
    let w = &mut s.dialogs.style;
    let inner = kit::modal_content(win, SIZE);
    let title = format!("Layer style: {}", w.name);
    kit::modal(
        f,
        "dialog/style",
        &mut open,
        &mut was,
        win,
        SIZE,
        &title,
        |f| {
            let _ = f.alloc(0.0, inner.h);
            let list = Rect::new(inner.x, inner.y, inner.w, inner.h - 56.0);
            let st = &mut w.style;
            // (three outer effects, seven inner ones; their rows)
            // (and the smart filters: a heading, each filter's rows, the Add button)
            let smart: f32 = st
                .filters
                .iter()
                .flatten()
                .map(|f| {
                    2.0 + filter_info(FILTERS[f.kind.min(FILTERS.len() - 1)].0)
                        .0
                        .len() as f32
                })
                .sum();
            let content = 11.0 * 52.0 + (40.0 + smart) * ROW + 40.0;
            f.column_in(list, 0.0, |f| {
                f.scroll_area("style/scroll", list.h, content, |f| {
                    let top = f.alloc(0.0, content);
                    let mut y = top.y;
                    // the stroke
                    head(
                        f,
                        &mut y,
                        top,
                        "style/stroke",
                        "Stroke",
                        "A line around the paint",
                        &mut st.stroke.on,
                    );
                    colour_row(
                        f,
                        &mut y,
                        top,
                        "style/stroke-colour",
                        &mut st.stroke.colour,
                        colour,
                    );
                    let mut i = match st.stroke.position {
                        StrokePosition::Outside => 0,
                        StrokePosition::Inside => 1,
                        StrokePosition::Centre => 2,
                    };
                    let rr = Rect::new(top.x, y, top.w - 12.0, ROW);
                    kit::put_line(
                        f,
                        "Position",
                        rr.x,
                        rr.y + 12.0,
                        13.0,
                        f.theme().ink,
                        600,
                        None,
                    );
                    if kit::choices(
                        f,
                        "style/stroke-position",
                        Rect::new(rr.x + 130.0, rr.y, rr.w - 130.0, rr.h),
                        &["Outside", "Inside", "Centre"],
                        &mut i,
                    ) {
                        st.stroke.position = [
                            StrokePosition::Outside,
                            StrokePosition::Inside,
                            StrokePosition::Centre,
                        ][i];
                    }
                    y += ROW;
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/stroke-size",
                        "Size",
                        &mut st.stroke.size,
                        1.0,
                        100.0,
                        |v| format!("{} px", v.round()),
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/stroke-opacity",
                        "Opacity",
                        &mut st.stroke.opacity,
                        0.0,
                        1.0,
                        pct,
                    );
                    // the drop shadow
                    head(
                        f,
                        &mut y,
                        top,
                        "style/shadow",
                        "Drop shadow",
                        "A soft copy behind it",
                        &mut st.shadow.on,
                    );
                    colour_row(
                        f,
                        &mut y,
                        top,
                        "style/shadow-colour",
                        &mut st.shadow.colour,
                        colour,
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/shadow-opacity",
                        "Opacity",
                        &mut st.shadow.opacity,
                        0.0,
                        1.0,
                        pct,
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/shadow-angle",
                        "Angle",
                        &mut st.shadow.angle,
                        0.0,
                        359.0,
                        |v| format!("{}°", v.round()),
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/shadow-distance",
                        "Distance",
                        &mut st.shadow.distance,
                        0.0,
                        200.0,
                        |v| format!("{} px", v.round()),
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/shadow-blur",
                        "Blur",
                        &mut st.shadow.blur,
                        0.0,
                        100.0,
                        |v| format!("{} px", v.round()),
                    );
                    // the outer glow
                    head(
                        f,
                        &mut y,
                        top,
                        "style/glow",
                        "Outer glow",
                        "Light around the paint",
                        &mut st.glow.on,
                    );
                    colour_row(
                        f,
                        &mut y,
                        top,
                        "style/glow-colour",
                        &mut st.glow.colour,
                        colour,
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/glow-size",
                        "Size",
                        &mut st.glow.size,
                        1.0,
                        100.0,
                        |v| format!("{} px", v.round()),
                    );
                    slide(
                        f,
                        &mut y,
                        top,
                        "style/glow-opacity",
                        "Opacity",
                        &mut st.glow.opacity,
                        0.0,
                        1.0,
                        pct,
                    );
                    inner_effects(f, &mut y, top, st, colour);
                    smart_filters(f, &mut y, top, st);
                });
            });
            // Cancel / Done
            let row = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let dw = kit::pill_width(f, "Done");
            if kit::pill(
                f,
                "style/done",
                Rect::new(row.right() - dw, row.y, dw, 44.0),
                "Done",
                Kind::Primary,
                true,
            ) {
                done = Some(true);
            }
            let cw = kit::pill_width(f, "Cancel");
            if kit::pill(
                f,
                "style/cancel",
                Rect::new(row.right() - dw - 8.0 - cw, row.y, cw, 44.0),
                "Cancel",
                Kind::Ghost,
                true,
            ) {
                done = Some(false);
            }
        },
    );
    let w = &mut s.dialogs.style;
    if let Some(keep) = done {
        open = false;
        was = false;
        w.cancelled = !keep;
        f.close();
    }
    w.open = open;
    w.was = was;
}

fn pct(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

/// An effect's heading with its switch.
fn head(f: &mut Frame, y: &mut f32, top: Rect, name: &str, title: &str, note: &str, on: &mut bool) {
    let t = f.theme();
    *y += 8.0;
    let r = Rect::new(top.x, *y, top.w - 12.0, 44.0);
    let l = f.lay_out(title, &Style::display(17.0, t.ink).weight(800), None);
    f.put_text(&l, r.x, r.y + 2.0);
    let n = f.lay_out(note, &Style::body(12.0, kit::subtle()), None);
    f.put_text(&n, r.x, r.y + 2.0 + l.height + 2.0);
    kit::switch(f, name, Rect::new(r.right() - 48.0, r.y, 48.0, 44.0), on);
    *y += 44.0;
}

/// Its colour: a chip, and Use the colour (the one painted with).
fn colour_row(f: &mut Frame, y: &mut f32, top: Rect, name: &str, c: &mut [f32; 3], now: [f32; 3]) {
    colour_row_named(f, y, top, name, "Colour", c, now);
}

/// [`colour_row`] with its own label.
#[allow(clippy::too_many_arguments)]
pub(crate) fn colour_row_named(
    f: &mut Frame,
    y: &mut f32,
    top: Rect,
    name: &str,
    label: &str,
    c: &mut [f32; 3],
    now: [f32; 3],
) {
    let t = f.theme();
    let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
    kit::put_line(f, label, r.x, r.y + 12.0, 13.0, t.ink, 600, None);
    let chip = Rect::new(r.x + 130.0, r.y + 8.0, 28.0, 28.0);
    f.put(
        Quad::rect(chip.x, chip.y, chip.w, chip.h, [c[0], c[1], c[2], 1.0])
            .radius(14.0)
            .border(1.0, alpha(t.ink, 0.25)),
    );
    let text = "Use the colour";
    let w = kit::pill_width(f, text) - 8.0;
    let nc = Rect::new(chip.right() + 10.0, r.y + 6.0, 32.0, 32.0);
    f.put(
        Quad::rect(
            nc.x + 6.0,
            nc.y + 6.0,
            20.0,
            20.0,
            [now[0], now[1], now[2], 1.0],
        )
        .radius(10.0)
        .border(1.0, alpha(t.ink, 0.25)),
    );
    if kit::pill(
        f,
        name,
        Rect::new(nc.right() + 4.0, r.y + 4.0, w, 36.0),
        text,
        Kind::Ghost,
        true,
    ) {
        *c = now;
    }
    *y += ROW;
}

/// A setting's slider with its value.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slide(
    f: &mut Frame,
    y: &mut f32,
    top: Rect,
    name: &str,
    label: &str,
    v: &mut f32,
    min: f32,
    max: f32,
    show: fn(f32) -> String,
) {
    let t = f.theme();
    let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
    kit::put_line(f, label, r.x, r.y + 12.0, 13.0, t.ink, 600, None);
    let vl = f.lay_out(
        &show(*v),
        &Style::body(13.0, kit::subtle()).weight(600),
        None,
    );
    f.put_text(&vl, r.right() - vl.width, r.y + 12.0);
    let sw = r.w - 130.0 - 80.0;
    let mut x = *v;
    f.row_in(Rect::new(r.x + 130.0, r.y + 8.0, sw, 28.0), 0.0, |f| {
        if f.slider(name, &mut x, min, max, sw).changed {
            *v = if max > 1.0 {
                x.round()
            } else {
                (x * 100.0).round() / 100.0
            };
        }
    });
    *y += ROW;
}

/// The effects inside the paint: inner shadow, inner glow, bevel and emboss, satin, and the
/// colour, gradient and pattern overlays, each switched on and set.
fn inner_effects(f: &mut Frame, y: &mut f32, top: Rect, st: &mut LayerStyle, now: [f32; 3]) {
    let deg = |v: f32| format!("{}°", v.round());
    let px = |v: f32| format!("{} px", v.round());
    let i = &mut st.inner;
    head(
        f,
        y,
        top,
        "style/ishadow",
        "Inner shadow",
        "A shadow inside the edge",
        &mut i.shadow.on,
    );
    colour_row(f, y, top, "style/ishadow-colour", &mut i.shadow.colour, now);
    slide(
        f,
        y,
        top,
        "style/ishadow-opacity",
        "Opacity",
        &mut i.shadow.opacity,
        0.0,
        1.0,
        pct,
    );
    slide(
        f,
        y,
        top,
        "style/ishadow-angle",
        "Angle",
        &mut i.shadow.angle,
        0.0,
        359.0,
        deg,
    );
    slide(
        f,
        y,
        top,
        "style/ishadow-distance",
        "Distance",
        &mut i.shadow.distance,
        0.0,
        200.0,
        px,
    );
    slide(
        f,
        y,
        top,
        "style/ishadow-blur",
        "Blur",
        &mut i.shadow.blur,
        0.0,
        100.0,
        px,
    );
    head(
        f,
        y,
        top,
        "style/iglow",
        "Inner glow",
        "Light along the inside of the edge",
        &mut i.glow.on,
    );
    colour_row(f, y, top, "style/iglow-colour", &mut i.glow.colour, now);
    slide(
        f,
        y,
        top,
        "style/iglow-size",
        "Size",
        &mut i.glow.size,
        1.0,
        100.0,
        px,
    );
    slide(
        f,
        y,
        top,
        "style/iglow-opacity",
        "Opacity",
        &mut i.glow.opacity,
        0.0,
        1.0,
        pct,
    );
    head(
        f,
        y,
        top,
        "style/bevel",
        "Bevel and emboss",
        "Raised edges, lit from one side",
        &mut i.bevel.on,
    );
    slide(
        f,
        y,
        top,
        "style/bevel-size",
        "Size",
        &mut i.bevel.size,
        1.0,
        50.0,
        px,
    );
    slide(
        f,
        y,
        top,
        "style/bevel-angle",
        "Angle",
        &mut i.bevel.angle,
        0.0,
        359.0,
        deg,
    );
    slide(
        f,
        y,
        top,
        "style/bevel-opacity",
        "Opacity",
        &mut i.bevel.opacity,
        0.0,
        1.0,
        pct,
    );
    let mut depth = i.bevel.depth / 5.0;
    slide(
        f,
        y,
        top,
        "style/bevel-depth",
        "Depth",
        &mut depth,
        0.02,
        1.0,
        |v| format!("{}%", (v * 500.0).round()),
    );
    i.bevel.depth = depth * 5.0;
    head(
        f,
        y,
        top,
        "style/satin",
        "Satin",
        "Soft folds of colour inside",
        &mut i.satin.on,
    );
    colour_row(f, y, top, "style/satin-colour", &mut i.satin.colour, now);
    slide(
        f,
        y,
        top,
        "style/satin-opacity",
        "Opacity",
        &mut i.satin.opacity,
        0.0,
        1.0,
        pct,
    );
    slide(
        f,
        y,
        top,
        "style/satin-angle",
        "Angle",
        &mut i.satin.angle,
        0.0,
        359.0,
        deg,
    );
    slide(
        f,
        y,
        top,
        "style/satin-distance",
        "Distance",
        &mut i.satin.distance,
        0.0,
        100.0,
        px,
    );
    slide(
        f,
        y,
        top,
        "style/satin-size",
        "Size",
        &mut i.satin.size,
        0.0,
        100.0,
        px,
    );
    head(
        f,
        y,
        top,
        "style/colour",
        "Colour overlay",
        "The paint all one colour",
        &mut i.colour.on,
    );
    colour_row(f, y, top, "style/colour-colour", &mut i.colour.colour, now);
    slide(
        f,
        y,
        top,
        "style/colour-opacity",
        "Opacity",
        &mut i.colour.opacity,
        0.0,
        1.0,
        pct,
    );
    head(
        f,
        y,
        top,
        "style/gradient",
        "Gradient overlay",
        "From one colour to another",
        &mut i.gradient.on,
    );
    colour_row_named(
        f,
        y,
        top,
        "style/gradient-from",
        "From",
        &mut i.gradient.from,
        now,
    );
    colour_row_named(
        f,
        y,
        top,
        "style/gradient-to",
        "To",
        &mut i.gradient.to,
        now,
    );
    slide(
        f,
        y,
        top,
        "style/gradient-angle",
        "Angle",
        &mut i.gradient.angle,
        0.0,
        359.0,
        deg,
    );
    slide(
        f,
        y,
        top,
        "style/gradient-opacity",
        "Opacity",
        &mut i.gradient.opacity,
        0.0,
        1.0,
        pct,
    );
    head(
        f,
        y,
        top,
        "style/pattern",
        "Pattern overlay",
        "Dots, stripes, checks or a grid",
        &mut i.pattern.on,
    );
    let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
    kit::put_line(
        f,
        "Pattern",
        r.x,
        r.y + 12.0,
        13.0,
        f.theme().ink,
        600,
        None,
    );
    let mut k = PATTERNS
        .iter()
        .position(|(p, _)| *p == i.pattern.kind)
        .unwrap_or(0);
    let names: Vec<&str> = PATTERNS.iter().map(|(_, n)| *n).collect();
    if kit::choices(
        f,
        "style/pattern-kind",
        Rect::new(r.x + 130.0, r.y, r.w - 130.0, r.h),
        &names,
        &mut k,
    ) {
        i.pattern.kind = PATTERNS[k].0;
    }
    *y += ROW;
    slide(
        f,
        y,
        top,
        "style/pattern-scale",
        "Scale",
        &mut i.pattern.scale,
        2.0,
        200.0,
        px,
    );
    colour_row(
        f,
        y,
        top,
        "style/pattern-colour",
        &mut i.pattern.colour,
        now,
    );
    slide(
        f,
        y,
        top,
        "style/pattern-opacity",
        "Opacity",
        &mut i.pattern.opacity,
        0.0,
        1.0,
        pct,
    );
}

/// Smart filters: filters kept on the layer (its paint stays as it is), each switched on
/// or off, its kind stepped through, set, moved or taken off; up to four.
fn smart_filters(f: &mut Frame, y: &mut f32, top: Rect, st: &mut LayerStyle) {
    let t = f.theme();
    *y += 8.0;
    let l = f.lay_out(
        "Smart filters",
        &Style::display(17.0, t.ink).weight(800),
        None,
    );
    f.put_text(&l, top.x, *y + 2.0);
    let n = f.lay_out(
        "Filters kept on the layer: change or take them off any time",
        &Style::body(12.0, kit::subtle()),
        None,
    );
    f.put_text(&n, top.x, *y + 4.0 + l.height);
    *y += 44.0;
    let mut list: Vec<SmartFilter> = st.filters.iter().flatten().copied().collect();
    let mut change: Option<Vec<usize>> = None;
    let count = list.len();
    for (i, sf) in list.iter_mut().enumerate() {
        let kind = sf.kind.min(FILTERS.len() - 1);
        // its name with ‹ › to step through the filters, and its switch
        let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
        let mut k = kind;
        if kit::pill(
            f,
            &format!("style/smart-{i}-prev"),
            Rect::new(r.x, r.y + 4.0, 36.0, 36.0),
            "‹",
            Kind::Ghost,
            true,
        ) {
            k = (kind + FILTERS.len() - 1) % FILTERS.len();
        }
        kit::put_line(
            f,
            FILTERS[kind].1,
            r.x + 44.0,
            r.y + 12.0,
            13.0,
            t.ink,
            600,
            None,
        );
        if kit::pill(
            f,
            &format!("style/smart-{i}-next"),
            Rect::new(r.x + 220.0, r.y + 4.0, 36.0, 36.0),
            "›",
            Kind::Ghost,
            true,
        ) {
            k = (kind + 1) % FILTERS.len();
        }
        if k != kind {
            sf.kind = k;
            sf.parts = filter_info(FILTERS[k].0).1;
            change = Some(Vec::new());
        }
        let mut on = sf.on;
        kit::switch(
            f,
            &format!("style/smart-{i}-on"),
            Rect::new(r.right() - 48.0, r.y, 48.0, 44.0),
            &mut on,
        );
        if on != sf.on {
            sf.on = on;
            change = Some(Vec::new());
        }
        *y += ROW;
        for (slot, name, min, max, scale, unit) in filter_info(FILTERS[sf.kind].0).0 {
            let before = sf.parts[slot];
            let mut v = before;
            let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
            kit::put_line(f, name, r.x, r.y + 12.0, 13.0, t.ink, 600, None);
            let vl = f.lay_out(
                &format!("{}{unit}", (v * scale).round()),
                &Style::body(13.0, kit::subtle()).weight(600),
                None,
            );
            f.put_text(&vl, r.right() - vl.width, r.y + 12.0);
            let sw = r.w - 130.0 - 80.0;
            f.row_in(Rect::new(r.x + 130.0, r.y + 8.0, sw, 28.0), 0.0, |f| {
                let _ = f.slider(&format!("style/smart-{i}-{slot}"), &mut v, min, max, sw);
            });
            if v != before {
                sf.parts[slot] = v;
                change = Some(Vec::new());
            }
            *y += ROW;
        }
        // move it, take it off
        let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
        let mut x = r.x;
        for (what, label, ok) in [
            ("up", "Up", i > 0),
            ("down", "Down", i + 1 < count),
            ("remove", "Remove", true),
        ] {
            let w = kit::pill_width(f, label);
            if kit::pill(
                f,
                &format!("style/smart-{i}-{what}"),
                Rect::new(x, r.y + 2.0, w, 40.0),
                label,
                Kind::Ghost,
                ok,
            ) {
                change = Some(match what {
                    "up" => vec![i, i - 1],
                    "down" => vec![i, i + 1],
                    _ => vec![i],
                });
            }
            x += w + 8.0;
        }
        *y += ROW;
    }
    if let Some(op) = change {
        match op.as_slice() {
            [a, b] => list.swap(*a, *b),
            [a] => {
                list.remove(*a);
            }
            _ => {}
        }
    }
    let r = Rect::new(top.x, *y, top.w - 12.0, ROW);
    let label = "Add smart filter";
    let w = kit::pill_width(f, label);
    if kit::pill(
        f,
        "style/smart-add",
        Rect::new(r.x, r.y + 2.0, w, 40.0),
        label,
        Kind::Secondary,
        list.len() < SMART_FILTERS,
    ) {
        list.push(SmartFilter {
            on: true,
            kind: 0,
            parts: filter_info(FILTERS[0].0).1,
            mono: false,
            seed: 1,
        });
    }
    *y += ROW;
    let mut filters = [None; SMART_FILTERS];
    for (slot, sf) in filters.iter_mut().zip(list) {
        *slot = Some(sf);
    }
    st.filters = filters;
}
