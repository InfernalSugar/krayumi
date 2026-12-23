//! The Light sources card (Guides › Light sources…): shading from one light, in three tabs.
//! **Light**: the presets (ready looks and your own), the light (a ball or the sun), its
//! strength and colour. **Shadows**: Smooth or Cel, the shadow tones (Cel: up to four,
//! each its size, strength and colour; Smooth: one, and its softness) and the highlight.
//! **More**: how the line art splits areas, a tint over everything, Reverse and the
//! preview's strength. Build paints it in as layers. The engine does the work
//! ([`crate::shell::engine::light_guide`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::light_guide::{
    self as lg, BUILD, CLOSE, COLOURS, Editing, PREFIX, SAVE, SHADOW_COLOURS,
};
use crate::shell::engine::tools::guides::MOST_TONES;
use crate::shell::engine::tools::{LAMP_REACH, lamp_pin};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 480.0;
const H: f32 = 700.0;
const ROW: f32 = 40.0;
/// Room for a row's name on its left.
const NAME_W: f32 = 104.0;

/// Ready-made tint colours: (name, colour).
pub const TINTS: [(&str, &str); 8] = [
    ("Morning", "#ffeccc"),
    ("Sunset", "#ffb07a"),
    ("Dusk", "#6a5a8c"),
    ("Night", "#34468c"),
    ("Neon", "#ff9be6"),
    ("Stage", "#2a2140"),
    ("Sea", "#3f6f78"),
    ("Fog", "#b8bcc8"),
];

/// `canvas`: the room the card has; `view`: the canvas the drawing shows in.
pub fn build(f: &mut Frame, canvas: Rect, view: Rect, s: &mut State) {
    let Some(ui) = s.light_guide.clone() else {
        return;
    };
    let l = s.tooling.guides.lighting.clone();
    let mine: Vec<String> = s
        .settings
        .light_presets
        .iter()
        .map(|p| p.name.clone())
        .collect();
    // (as tall as what it holds, as the last pass measured it; down over the timeline when
    // the canvas is short, and scrolling inside when the window is too)
    let need = f.value("lights/need", H);
    let top = kit::card_top(f, canvas);
    let h = need.min(f.window().bottom() - 8.0 - top);
    // (on the canvas's right, so the drawing and the light's handle stay in view; on its
    // left while the pose mannequin's card is open there)
    let w = W.min(canvas.w - 32.0);
    let mannequin = s.mannequin.open && !s.mannequin.in_window;
    // (never over the light's handle: with it under the card there'd be no way to take it
    // back, so the card changes sides, #1175; once over, it stays until the light comes
    // under it there)
    let side = |left: bool| {
        let x = if left {
            canvas.x + 16.0
        } else {
            canvas.right() - w - 16.0
        };
        Rect::new(x, top, w, h)
    };
    let covers = |left: bool| {
        l.lamps.first().is_some_and(|lamp| {
            let q = lamp_pin(
                lamp.at,
                s.view.doc_w as f32,
                s.view.doc_h as f32,
                s.view.zoom,
            );
            let (px, py) = s.view.to_screen(view, q[0], q[1]);
            side(left).inset(-LAMP_REACH).contains(px, py)
        })
    };
    let over = f.value("lights/over", 0.0) > 0.5;
    let mut left = mannequin != over;
    if l.show && covers(left) && !covers(!left) {
        left = !left;
        f.set_value("lights/over", if over { 0.0 } else { 1.0 });
    }
    let r = side(left);
    let mut acts: Vec<String> = Vec::new();
    let act = |acts: &mut Vec<String>, a: String| acts.push(a);
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/Light sources", r);
        kit::glass(f, r, kit::WINDOW_RADIUS);
        kit::card_seen(r);
        let x = r.x + 22.0;
        let iw = r.w - 44.0;
        let mut y = r.y + 20.0;
        let title = f.lay_out(
            "Light sources",
            &Style::display(22.0, t.ink).weight(800),
            None,
        );
        f.put_text(&title, x, y);
        // the preview on or off
        let mut show = l.show;
        put(
            f,
            "Show",
            12.0,
            kit::subtle(),
            700,
            x + iw - 100.0,
            y + 6.0,
            60.0,
        );
        if kit::switch(
            f,
            "lights/show",
            Rect::new(x + iw - 52.0, y, 52.0, 28.0),
            &mut show,
        ) {
            act(&mut acts, format!("{PREFIX}show {}", on_off(show)));
        }
        y += 44.0;
        let mut tab = ui.tab.min(2);
        if kit::choices(
            f,
            "lights/tab",
            Rect::new(x, y, iw, 36.0),
            &["Light", "Shadows", "More"],
            &mut tab,
        ) {
            act(&mut acts, format!("{PREFIX}tab {tab}"));
        }
        y += 36.0 + 18.0;
        let by = r.bottom() - 20.0 - 36.0;
        // what the tab holds, between the tabs and the buttons
        let area = Rect::new(x, y, iw, (by - 12.0 - y).max(0.0));
        let tall = f.value("lights/body", H - 200.0);
        let mut used = tall;
        crate::shell::panel::list(
            f,
            "lights/list",
            area,
            |_, _| tall,
            |f, lr| {
                let (x, iw) = (lr.x, lr.w);
                let end = match tab {
                    0 => light_tab(f, &l, &ui, &mine, x, lr.y, iw, &mut acts),
                    1 => shadows_tab(f, &l, &ui, x, lr.y, iw, &mut acts),
                    _ => more_tab(f, &l, x, lr.y, iw, &mut acts),
                } + 8.0;
                let note = if ui.note.is_empty() {
                    "A guide: only on screen until you Build it into layers to paint over."
                } else {
                    &ui.note
                };
                used = end + put(f, note, 11.5, kit::subtle(), 500, x, end, iw) - lr.y;
            },
        );
        // (what it needs: the rows, the note and the buttons)
        f.set_value("lights/need", (y - r.y) + used + 12.0 + 36.0 + 20.0);
        if (used - tall).abs() > 0.5 {
            f.set_value("lights/body", used);
            f.again_at(std::time::Instant::now());
        }
        if kit::pill(
            f,
            "lights/build",
            Rect::new(r.right() - 22.0 - 206.0, by, 110.0, 36.0),
            "Build",
            Kind::Primary,
            l.lit().next().is_some(),
        ) {
            act(&mut acts, BUILD.into());
        }
        if kit::pill(
            f,
            "lights/close",
            Rect::new(r.right() - 22.0 - 90.0, by, 90.0, 36.0),
            "Close",
            Kind::Secondary,
            true,
        ) {
            act(&mut acts, CLOSE.into());
        }
    });
    // (Escape puts the colour page beside it away first)
    if f.escape_pressed() && !crate::shell::corner_cards::picking() {
        acts.push(CLOSE.into());
    }
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

/// Text at (`x`, `y`), wrapped to `w`. Its height.
#[allow(clippy::too_many_arguments)]
fn put(f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32, w: f32) -> f32 {
    let lay = f.lay_out(text, &Style::body(size, c).weight(wt), Some(w));
    f.put_text(&lay, x, y);
    lay.height
}

/// A section's heading.
fn heading(f: &mut Frame, text: &str, x: f32, y: f32) -> f32 {
    let t = f.theme();
    put(f, text, 12.0, alpha(t.ink, 0.6), 800, x, y, 300.0) + 10.0
}

/// Pills in rows, wrapping inside `iw`: (key, text, picked, dot colour). Which was
/// pressed, and the y under them.
fn pills(
    f: &mut Frame,
    items: &[(String, String, bool, Option<[f32; 3]>)],
    x: f32,
    mut y: f32,
    iw: f32,
) -> (Option<usize>, f32) {
    let t = f.theme();
    let mut lx = x;
    let mut hit = None;
    for (i, (key, text, on, dot)) in items.iter().enumerate() {
        let bw = kit::pill_width(f, text) + if dot.is_some() { 18.0 } else { 0.0 };
        if lx + bw > x + iw && lx > x {
            lx = x;
            y += 38.0;
        }
        let pr = Rect::new(lx, y, bw, 32.0);
        if kit::pill(
            f,
            key,
            pr,
            text,
            if *on { Kind::Primary } else { Kind::Secondary },
            true,
        ) {
            hit = Some(i);
        }
        if let Some(c) = dot {
            f.put(
                Quad::rect(
                    pr.right() - 18.0,
                    pr.y + 11.0,
                    10.0,
                    10.0,
                    [c[0], c[1], c[2], 1.0],
                )
                .radius(5.0)
                .border(1.0, alpha(t.ink, 0.5)),
            );
        }
        lx += bw + 8.0;
    }
    (hit, y + 38.0)
}

/// A row of colour dots (`chosen` ringed), any other colour at its end: the one picked, if
/// one was.
fn swatches(
    f: &mut Frame,
    key: &str,
    colours: &[(&str, &str)],
    chosen: &str,
    x: f32,
    y: f32,
) -> Option<String> {
    let t = f.theme();
    let mut hit = None;
    let spot = |i: usize| Rect::new(x + i as f32 * 34.0, y + 4.0, 26.0, 26.0);
    for (i, (name, c)) in colours.iter().enumerate() {
        let cr = spot(i);
        let v = lg::rgb(c);
        let on = chosen.eq_ignore_ascii_case(c);
        f.put(
            Quad::rect(cr.x, cr.y, cr.w, cr.h, [v[0], v[1], v[2], 1.0])
                .radius(13.0)
                .border(
                    if on { 3.0 } else { 1.0 },
                    if on { t.ink } else { alpha(t.ink, 0.3) },
                ),
        );
        let k = format!("{key}/{name}");
        f.name_rect(&k, cr);
        if f.interact(id(&k), cr).clicked {
            hit = Some((*c).to_string());
        }
    }
    // any other colour, from the Colour card's own page
    let own = chosen.is_empty() || colours.iter().any(|(_, c)| chosen.eq_ignore_ascii_case(c));
    let card = f.rect_of("window/Light sources").unwrap_or(spot(0));
    let any = crate::shell::corner_cards::any_colour(
        f,
        &format!("{key}/any"),
        spot(colours.len()),
        card,
        chosen,
        own,
    );
    hit.or(any)
}

/// The Light tab: presets, the light's kind, strength and colour. The y under it.
#[allow(clippy::too_many_arguments)]
fn light_tab(
    f: &mut Frame,
    l: &crate::shell::engine::tools::guides::Lighting,
    _ui: &lg::LightGuideUi,
    mine: &[String],
    x: f32,
    mut y: f32,
    iw: f32,
    acts: &mut Vec<String>,
) -> f32 {
    y += heading(f, "PRESETS", x, y);
    let ready = lg::presets();
    let mut items: Vec<(String, String, bool, Option<[f32; 3]>)> = ready
        .iter()
        .map(|p| {
            (
                format!("lights/preset/{}", p.name),
                p.name.to_string(),
                l.preset == p.name,
                None,
            )
        })
        .collect();
    items.extend(mine.iter().map(|n| {
        (
            format!("lights/preset/{n}"),
            n.clone(),
            l.preset == *n,
            None,
        )
    }));
    let (hit, ny) = pills(f, &items, x, y, iw);
    if let Some(i) = hit {
        acts.push(format!("{PREFIX}preset {}", items[i].1));
    }
    y = ny;
    if let Some(p) = ready.iter().find(|p| p.name == l.preset) {
        y += put(f, p.about, 12.0, kit::subtle(), 600, x, y, iw) + 10.0;
    }
    let save = "Save this look";
    let bw = kit::pill_width(f, save);
    if kit::pill(
        f,
        "lights/save",
        Rect::new(x, y, bw, 32.0),
        save,
        Kind::Secondary,
        true,
    ) {
        acts.push(SAVE.into());
    }
    if mine.contains(&l.preset) {
        let text = format!("Delete {}", l.preset);
        let dw = kit::pill_width(f, &text);
        if kit::pill(
            f,
            "lights/forget",
            Rect::new(x + bw + 8.0, y, dw, 32.0),
            &text,
            Kind::Ghost,
            true,
        ) {
            acts.push(format!("{PREFIX}forget {}", l.preset));
        }
    }
    y += 32.0 + 22.0;
    let Some(lamp) = l.lamps.first() else {
        return y;
    };
    y += heading(f, "THE LIGHT", x, y);
    let mut kind = lamp.sun as usize;
    label(f, "Kind", Rect::new(x, y, iw, ROW));
    if kit::choices(
        f,
        "lights/kind",
        Rect::new(x + NAME_W, y + 2.0, iw - NAME_W, ROW - 4.0),
        &["Ball light", "Sun"],
        &mut kind,
    ) {
        acts.push(format!(
            "{PREFIX}light {}",
            if kind == 1 { "sun" } else { "ball" }
        ));
    }
    y += ROW + 4.0;
    y += put(
        f,
        if lamp.sun {
            "Light from one direction everywhere: drag the handle round the drawing to turn it."
        } else {
            "Each place lit from where the light is, further places in more shadow: drag the handle on the canvas."
        },
        12.0,
        kit::subtle(),
        600,
        x + NAME_W,
        y,
        iw - NAME_W,
    ) + 10.0;
    let mut v = lamp.strength * 100.0;
    if slide(
        f,
        "lights/strength",
        "Strength",
        Rect::new(x, y, iw, ROW),
        &mut v,
        5.0,
        200.0,
        "%",
    ) {
        acts.push(format!("{PREFIX}strength {}", v / 100.0));
    }
    y += ROW;
    y += put(
        f,
        "Stronger: smaller shadows, a bigger highlight.",
        12.0,
        kit::subtle(),
        600,
        x + NAME_W,
        y,
        iw - NAME_W,
    ) + 12.0;
    label(f, "Colour", Rect::new(x, y, iw, ROW));
    if let Some(c) = swatches(f, "lights/colour", &COLOURS, &lamp.colour, x + NAME_W, y) {
        acts.push(format!("{PREFIX}colour 0 {c}"));
    }
    y += ROW;
    y + 4.0
}

/// The Shadows tab: Smooth or Cel, the tones, the highlight. The y under it.
#[allow(clippy::too_many_arguments)]
fn shadows_tab(
    f: &mut Frame,
    l: &crate::shell::engine::tools::guides::Lighting,
    ui: &lg::LightGuideUi,
    x: f32,
    mut y: f32,
    iw: f32,
    acts: &mut Vec<String>,
) -> f32 {
    let mut style = usize::from(l.cel);
    label(f, "Style", Rect::new(x, y, iw, ROW));
    if kit::choices(
        f,
        "lights/style",
        Rect::new(x + NAME_W, y + 2.0, iw - NAME_W, ROW - 4.0),
        &["Smooth", "Cel"],
        &mut style,
    ) {
        acts.push(format!("{PREFIX}style {}", ["smooth", "cel"][style.min(1)]));
    }
    y += ROW + 4.0;
    y += put(
        f,
        if l.cel {
            "Hard-edged tones, each its own layer: up to four, each inside the last."
        } else {
            "One shadow that fades softly into the light."
        },
        12.0,
        kit::subtle(),
        600,
        x + NAME_W,
        y,
        iw - NAME_W,
    ) + 18.0;
    y += heading(f, "SHADOW", x, y);
    // which tone the controls below are for
    let k = match ui.editing {
        Editing::Tone(k) if l.cel => k.min(l.tones.len().saturating_sub(1)),
        _ => 0,
    };
    if l.cel {
        let mut items: Vec<(String, String, bool, Option<[f32; 3]>)> = l
            .tones
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    format!("lights/tone/{i}"),
                    format!("Tone {}", i + 1),
                    i == k,
                    Some(lg::rgb(&t.colour)),
                )
            })
            .collect();
        let adding = l.tones.len() < MOST_TONES;
        if adding {
            items.push(("lights/tone-add".into(), "+ Add a tone".into(), false, None));
        }
        let (hit, ny) = pills(f, &items, x, y, iw);
        match hit {
            Some(i) if i < l.tones.len() => acts.push(format!("{PREFIX}edit tone {i}")),
            Some(_) => {
                acts.push(format!("{PREFIX}tone add"));
                acts.push(format!("{PREFIX}edit tone {}", l.tones.len()));
            }
            None => {}
        }
        y = ny + 4.0;
    }
    if let Some(t) = l.tones.get(k) {
        let mut v = t.size * 100.0;
        if slide(
            f,
            "lights/tone-size",
            "Size",
            Rect::new(x, y, iw, ROW),
            &mut v,
            0.0,
            100.0,
            "%",
        ) {
            acts.push(format!("{PREFIX}tone {k} size {}", v / 100.0));
        }
        y += ROW;
        let mut v = t.opacity * 100.0;
        if slide(
            f,
            "lights/tone-opacity",
            "Strength",
            Rect::new(x, y, iw, ROW),
            &mut v,
            0.0,
            100.0,
            "%",
        ) {
            acts.push(format!("{PREFIX}tone {k} opacity {}", v / 100.0));
        }
        y += ROW;
        if !l.cel {
            let mut v = l.blur * 100.0;
            if slide(
                f,
                "lights/blur",
                "Softness",
                Rect::new(x, y, iw, ROW),
                &mut v,
                0.0,
                100.0,
                "%",
            ) {
                acts.push(format!("{PREFIX}blur {}", v / 100.0));
            }
            y += ROW;
        }
        label(f, "Colour", Rect::new(x, y, iw, ROW));
        if let Some(c) = swatches(
            f,
            "lights/tone-colour",
            &SHADOW_COLOURS,
            &t.colour,
            x + NAME_W,
            y,
        ) {
            acts.push(format!("{PREFIX}tone {k} colour {c}"));
        }
        y += ROW;
        if l.cel && l.tones.len() > 1 {
            let text = "Remove";
            let rw = kit::pill_width(f, text);
            if kit::pill(
                f,
                "lights/tone-remove",
                Rect::new(x + NAME_W, y, rw, 32.0),
                text,
                Kind::Ghost,
                true,
            ) {
                acts.push(format!("{PREFIX}tone remove {k}"));
            }
            y += 32.0;
        }
        y += 22.0;
    }
    y += heading(f, "HIGHLIGHT", x, y);
    let mut v = l.highlight * 100.0;
    if slide(
        f,
        "lights/highlight",
        "Size",
        Rect::new(x, y, iw, ROW),
        &mut v,
        0.0,
        100.0,
        "%",
    ) {
        acts.push(format!("{PREFIX}highlight {}", v / 100.0));
    }
    y += ROW;
    let mut v = l.highlight_opacity * 100.0;
    if slide(
        f,
        "lights/highlight-opacity",
        "Strength",
        Rect::new(x, y, iw, ROW),
        &mut v,
        0.0,
        100.0,
        "%",
    ) {
        acts.push(format!("{PREFIX}highlight-opacity {}", v / 100.0));
    }
    y += ROW;
    y + put(
        f,
        "In the light's colour (Light tab).",
        12.0,
        kit::subtle(),
        600,
        x + NAME_W,
        y,
        iw - NAME_W,
    ) + 12.0
}

/// The More tab: the line art, the tint, Reverse, the preview. The y under it.
fn more_tab(
    f: &mut Frame,
    l: &crate::shell::engine::tools::guides::Lighting,
    x: f32,
    mut y: f32,
    iw: f32,
    acts: &mut Vec<String>,
) -> f32 {
    y += heading(f, "LINE ART", x, y);
    let mut lines = l.lines;
    label(f, "Splits areas", Rect::new(x, y, iw, ROW));
    if kit::switch(
        f,
        "lights/lines",
        Rect::new(x + iw - 52.0, y + 6.0, 52.0, 28.0),
        &mut lines,
    ) {
        acts.push(format!("{PREFIX}lines {}", on_off(lines)));
    }
    y += ROW;
    y += put(
        f,
        if l.lines {
            "Each part your lines close off is shaded as its own shape, even in one colour."
        } else {
            "Only the colours count: one colour across a line is one shape."
        },
        12.0,
        kit::subtle(),
        600,
        x,
        y,
        iw,
    ) + 10.0;
    if l.lines {
        let mut v = l.line_strength * 100.0;
        if slide(
            f,
            "lights/line-strength",
            "Which lines",
            Rect::new(x, y, iw, ROW),
            &mut v,
            0.0,
            100.0,
            "%",
        ) {
            acts.push(format!("{PREFIX}line-strength {}", v / 100.0));
        }
        y += ROW;
        y += put(
            f,
            "Low: only dark lines count. High: lighter lines too.",
            12.0,
            kit::subtle(),
            600,
            x + NAME_W,
            y,
            iw - NAME_W,
        ) + 12.0;
    }
    y += 10.0;
    y += heading(f, "TINT", x, y);
    label(f, "Colour", Rect::new(x, y, iw, ROW));
    if let Some(c) = swatches(f, "lights/tint", &TINTS, &l.tint, x + NAME_W, y) {
        acts.push(format!("{PREFIX}tint {c}"));
    }
    y += ROW;
    let none = "No tint";
    let nw = kit::pill_width(f, none);
    if kit::pill(
        f,
        "lights/tint-none",
        Rect::new(x + NAME_W, y, nw, 32.0),
        none,
        Kind::Secondary,
        !l.tint.is_empty(),
    ) {
        acts.push(format!("{PREFIX}tint none"));
    }
    y += 32.0 + 6.0;
    if !l.tint.is_empty() {
        let mut v = l.tint_amount * 100.0;
        if slide(
            f,
            "lights/tint-amount",
            "Amount",
            Rect::new(x, y, iw, ROW),
            &mut v,
            0.0,
            100.0,
            "%",
        ) {
            acts.push(format!("{PREFIX}tint-amount {}", v / 100.0));
        }
        y += ROW;
    }
    y += 14.0;
    y += heading(f, "MORE", x, y);
    let mut rev = l.reverse;
    label(f, "Reverse", Rect::new(x, y, iw, ROW));
    if kit::switch(
        f,
        "lights/reverse",
        Rect::new(x + iw - 52.0, y + 6.0, 52.0, 28.0),
        &mut rev,
    ) {
        acts.push(format!("{PREFIX}reverse {}", on_off(rev)));
    }
    y += ROW;
    y += put(
        f,
        "Shadow on the side towards the light: for light from behind.",
        12.0,
        kit::subtle(),
        600,
        x,
        y,
        iw,
    ) + 10.0;
    let mut v = l.preview * 100.0;
    if slide(
        f,
        "lights/preview",
        "Preview",
        Rect::new(x, y, iw, ROW),
        &mut v,
        0.0,
        100.0,
        "%",
    ) {
        acts.push(format!("{PREFIX}preview {}", v / 100.0));
    }
    y + ROW
}

/// A row's name on its left.
fn label(f: &mut Frame, text: &str, r: Rect) {
    let t = f.theme();
    let lay = f.lay_out(text, &Style::body(13.0, t.ink).weight(700), None);
    f.put_text(&lay, r.x, r.y + (r.h - lay.height) / 2.0);
}

/// A slider row: its name, the slider, its value (`unit` after it). Whether it moved.
#[allow(clippy::too_many_arguments)]
fn slide(
    f: &mut Frame,
    key: &str,
    text: &str,
    r: Rect,
    v: &mut f32,
    lo: f32,
    hi: f32,
    unit: &str,
) -> bool {
    label(f, text, r);
    let shown = format!("{}{unit}", v.round());
    let lay = f.lay_out(&shown, &Style::body(13.0, kit::subtle()).weight(600), None);
    f.put_text(&lay, r.right() - lay.width, r.y + (r.h - lay.height) / 2.0);
    let sw = r.w - NAME_W - 60.0;
    let mut x = *v;
    let mut moved = false;
    f.row_in(
        Rect::new(r.x + NAME_W, r.y + (r.h - 28.0) / 2.0, sw, 28.0),
        0.0,
        |f| {
            if f.slider(key, &mut x, lo, hi, sw).changed {
                moved = true;
            }
        },
    );
    if moved {
        *v = x.round();
    }
    moved
}
