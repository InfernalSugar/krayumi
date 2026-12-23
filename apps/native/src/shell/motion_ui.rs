//! The layer's motion keys card (Layers menu → Motion keys…), as the current app's: the
//! layer's opacity, position, size and turn on this frame; moving a slider sets a key here
//! (as auto-key does); the ease to the next key; the keys, to go to; remove a key.
//!
//! S23-T01: its second tab, the timing curve from the key at or before this frame to the
//! next. Its two handles shape it (the ease becomes the key's own curve, starting from the
//! one it had); the eases and a few more shapes are starting points; a curve can be copied
//! to another key. Under the curve, its timing chart: where each frame lands between the
//! two keys, as an animator draws one. While the card is open the canvas shows the path
//! (`overlay::motion_path`), which can be bent there.
//!
//! S23-T08: its third tab, the layer's parent (its moves carry this one; a peg is an empty
//! layer to carry it) and its pivot (placed with a click, its mark dragged on the canvas).

use krayumi_gpu::Quad;
use krayumi_ui::a11y::Role;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect, id};

use crate::shell::engine::motion::{
    EASES, MORE_CURVES, PRESET_CURVES, bend, curve_of, motion_at, progress, set_key, straighten,
};
use crate::shell::kit;
use crate::state::{Action, State};

const W: f32 = 404.0;
/// The tabs: Keys, Timing curve, Parent.
const MOTION_TABS: [(&str, &str); 3] = [
    ("M12 3l8 9-8 9-8-9z", "Keys"),
    ("M3 19C11 19 13 5 21 5", "Timing curve"),
    ("M12 4v6 M6 18l6-8 6 8", "Parent"),
];
const H: f32 = 640.0;
/// The curve box's height, and how far below 0 and above 1 it shows.
const BOX_H: f32 = 140.0;
const BELOW: f32 = 0.4;
const ABOVE: f32 = 1.4;

pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    let Some(layer) = s.motion_ui else {
        return;
    };
    let Some(i) = s.sheet.tracks.iter().position(|t| t.layer == layer) else {
        s.motion_ui = None;
        return;
    };
    let name = s.layers.get(i).map_or(String::new(), |l| l.name.clone());
    let frame = s.frame;
    let keys = s.motion.get(&layer).cloned().unwrap_or_default();
    let now = motion_at(&keys, frame);
    let here = keys.iter().find(|k| k.frame == frame).cloned();
    // the stretch the curve shows: from the key at or before this frame to the next
    let seg = keys
        .iter()
        .rposition(|k| k.frame <= frame)
        .filter(|i| i + 1 < keys.len())
        .or_else(|| (keys.len() >= 2 && frame < keys[0].frame).then_some(0));
    let h = kit::card_h(f, "window/Motion", H);
    let rect = Rect::new(card.x + 16.0, kit::card_y(f, card, h, 16.0), W, h);
    let mut tab = s.motion_tab.min(2);
    let mut acts: Vec<String> = Vec::new();
    let mut pick_pivot = s.pivot_pick;
    let mut set: Option<ppstudio::MotionKey> = None;
    let mut remove = false;
    let mut close = false;
    let mut go: Option<u32> = None;
    let mut ease = s.motion_ease.clone();
    // the stretch's first key, reshaped (its curve, its ease, its path)
    let mut shaped: Vec<(usize, ppstudio::MotionKey)> = Vec::new();
    let mut held = false;
    let mut copy: Option<[f32; 4]> = None;
    let mut live = s.motion_live;
    let recording = s.motion_recording;
    let title = crate::shell::strips::ellipsize(&format!("Motion: {name}"), 24);
    let closed = kit::card(f, "window/Motion", rect, &title, |f| {
        let t = f.theme();
        let iw = f.remaining().w;
        f.icon_tabs("motion/tab", &MOTION_TABS, &mut tab, &[]);
        if tab == 0 {
            crate::shell::panel::column(f, 8.0, |f| {
                let note = if here.is_some() {
                    format!("A key on frame {}", frame + 1)
                } else {
                    format!("Frame {}: moving a slider sets a key here", frame + 1)
                };
                let l = f.lay_out(&note, &Style::body(13.0, kit::subtle()), Some(iw));
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                let mut v = [now.opacity, now.dx, now.dy, now.scale, now.angle, now.blur];
                let rows: [(&str, f32, f32, f32, &str); 6] = [
                    ("Opacity", 0.0, 1.0, 100.0, "%"),
                    ("Across", -2000.0, 2000.0, 1.0, " px"),
                    ("Down", -2000.0, 2000.0, 1.0, " px"),
                    ("Size", 0.1, 4.0, 100.0, "%"),
                    ("Turn", -180.0, 180.0, 1.0, "°"),
                    ("Blur", 0.0, 50.0, 1.0, " px"),
                ];
                let mut moved = false;
                // (each label beside its slider)
                const LABEL_W: f32 = 112.0;
                for (k, (label, lo, hi, scale, unit)) in rows.iter().enumerate() {
                    let r = f.alloc(0.0, 30.0);
                    let l = f.lay_out(
                        &format!("{label}  {}{unit}", (v[k] * scale).round()),
                        &Style::body(13.0, t.ink).weight(600),
                        Some(LABEL_W - 6.0),
                    );
                    f.put_text(&l, r.x, r.y + (30.0 - l.height) / 2.0);
                    let mut x = v[k].clamp(*lo, *hi);
                    let mut res = Default::default();
                    f.column_in(
                        Rect::new(r.x + LABEL_W, r.y, iw - LABEL_W, 30.0),
                        0.0,
                        |f| {
                            res = f.slider(&format!("motion/{k}"), &mut x, *lo, *hi, iw - LABEL_W);
                        },
                    );
                    let res: krayumi_ui::ui::Response = res;
                    held |= res.held;
                    if res.changed {
                        v[k] = x;
                        moved = true;
                    }
                }
                // the ease to the next key, in two rows of tabs
                let names: Vec<&str> = EASES.iter().map(|(_, n)| *n).collect();
                // (a timing chart, set from the timeline: none of the tabs is picked)
                let charted = crate::shell::engine::spacing::decode(&ease).is_some();
                let e = EASES
                    .iter()
                    .position(|(id, _)| *id == ease)
                    .unwrap_or(if charted { usize::MAX } else { 0 });
                let mut first = if e < 3 { e } else { usize::MAX };
                let mut second = if (3..usize::MAX).contains(&e) {
                    e - 3
                } else {
                    usize::MAX
                };
                let was = ease.clone();
                if f.tabs("motion/ease", &names[..3], &mut first).changed {
                    ease = EASES[first.min(2)].0.to_string();
                    moved = true;
                }
                if f.tabs("motion/ease-2", &names[3..], &mut second).changed {
                    ease = EASES[(second + 3).min(5)].0.to_string();
                    moved = true;
                }
                if moved {
                    // (the key's own curve and path stay; an own curve picked starts from the
                    // ease it had)
                    let mut k = here.clone().unwrap_or_else(|| {
                        ppstudio::MotionKey::plain(frame, 1.0, (0.0, 0.0), 1.0, 0.0, "linear")
                    });
                    k.opacity = v[0];
                    k.x = v[1];
                    k.y = v[2];
                    k.scale = v[3];
                    k.angle = v[4];
                    k.blur = v[5];
                    if ease == "curve" && k.curve.is_none() {
                        let from = ppstudio::MotionKey {
                            ease: was.clone(),
                            ..k.clone()
                        };
                        k.curve = curve_of(&from);
                    }
                    k.ease = ease.clone();
                    set = Some(k);
                }
                if here.is_some() {
                    f.row(36.0, |f| {
                        if f.button("motion/remove", "Remove this key", Kind::Secondary)
                            .clicked
                        {
                            remove = true;
                        }
                    });
                }
                // a live take (#405): the layer moved with the pen while it plays
                f.toggle("motion/live", "Record live", &mut live);
                if live {
                    let say = if recording {
                        "Recording: the layer follows your pen, a key on every frame."
                    } else {
                        "Press Play, then hold the pen on the canvas and move: the layer follows, a key on every frame. Shift sizes it, Alt turns it. Let go to stop."
                    };
                    let l = f.lay_out(say, &Style::body(12.0, kit::subtle()), Some(iw));
                    let r = f.alloc(0.0, l.height);
                    f.put_text(&l, r.x, r.y);
                }
                // the keys, to go to
                let l = f.lay_out("Keys", &Style::body(13.0, t.ink).weight(700), None);
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                for chunk in keys.chunks(5) {
                    f.row(32.0, |f| {
                        for k in chunk {
                            if f.button(
                                &format!("motion/go-{}", k.frame),
                                &format!("{}", k.frame + 1),
                                if k.frame == frame {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .clicked
                            {
                                go = Some(k.frame);
                            }
                        }
                    });
                }
            });
        }
        // ---- the parent and the pivot (S23-T08) ----
        if tab == 2 {
            crate::shell::panel::column(f, 8.0, |f| {
                parent_part(f, s, layer, &mut acts, &mut pick_pivot);
            });
        }
        // ---- the timing curve ----
        if tab == 1 {
            crate::shell::panel::column(f, 8.0, |f| {
                let Some(si) = seg else {
                    let l = f.lay_out(
                    "Set two keys: the curve between them shapes how the layer speeds up and slows down.",
                    &Style::body(13.0, kit::subtle()),
                    Some(iw),
                );
                    let r = f.alloc(0.0, l.height);
                    f.put_text(&l, r.x, r.y);
                    return;
                };
                let (a, b) = (&keys[si], &keys[si + 1]);
                let l = f.lay_out(
                    &format!(
                        "Frames {} to {}: across is time, up is how far along",
                        a.frame + 1,
                        b.frame + 1
                    ),
                    &Style::body(13.0, kit::subtle()),
                    Some(iw),
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                let bx = f.alloc(0.0, BOX_H);
                let bx = Rect::new(bx.x, bx.y, iw, BOX_H);
                // curve space → the box
                let to = |x: f32, y: f32| {
                    (
                        bx.x + 10.0 + x * (bx.w - 20.0),
                        bx.bottom() - (y + BELOW) / (ABOVE + BELOW) * bx.h,
                    )
                };
                let from = |px: f32, py: f32| {
                    (
                        ((px - bx.x - 10.0) / (bx.w - 20.0)).clamp(0.0, 1.0),
                        ((bx.bottom() - py) / bx.h * (ABOVE + BELOW) - BELOW)
                            .clamp(-ppstudio::CURVE_Y_MAX, ppstudio::CURVE_Y_MAX + 1.0),
                    )
                };
                f.put(
                    Quad::rect(bx.x, bx.y, bx.w, bx.h, alpha(t.ink, 0.04))
                        .radius(12.0)
                        .border(1.0, t.line),
                );
                // 0 and 1, and a line for each frame between the keys
                for y in [0.0, 1.0] {
                    f.put(Quad::segment(
                        to(0.0, y),
                        to(1.0, y),
                        1.0,
                        alpha(t.ink, 0.25),
                    ));
                }
                let span = (b.frame - a.frame).max(1);
                for j in 0..=span {
                    let x = j as f32 / span as f32;
                    f.put(Quad::segment(
                        to(x, -BELOW + 0.05),
                        to(x, ABOVE - 0.05),
                        1.0,
                        alpha(t.ink, 0.08),
                    ));
                }
                let c = curve_of(a);
                let coral = t.coral;
                match c {
                    None => {
                        // a hold: flat, then the jump
                        f.put(Quad::segment(to(0.0, 0.0), to(1.0, 0.0), 2.5, coral));
                        f.put(Quad::segment(
                            to(1.0, 0.0),
                            to(1.0, 1.0),
                            1.5,
                            alpha(coral, 0.5),
                        ));
                    }
                    Some(c) => {
                        let pts: Vec<(f32, f32)> = (0..=48)
                            .map(|j| {
                                let x = j as f32 / 48.0;
                                to(x, progress(a, x))
                            })
                            .collect();
                        for w2 in pts.windows(2) {
                            f.put(Quad::segment(w2[0], w2[1], 2.5, coral));
                        }
                        // the handles
                        let ends = [to(0.0, 0.0), to(1.0, 1.0)];
                        let hs = [to(c[0], c[1]), to(c[2], c[3])];
                        for (k, h) in hs.iter().enumerate() {
                            f.put(Quad::segment(ends[k], *h, 1.5, alpha(t.ink, 0.6)));
                        }
                        let mut c2 = c;
                        for (k, h) in hs.iter().enumerate() {
                            let name = format!("motion/curve-{k}");
                            let hr = Rect::new(h.0 - 10.0, h.1 - 10.0, 20.0, 20.0);
                            let res = f.interact(id(&name), hr);
                            f.describe(
                                &name,
                                Role::Slider,
                                if k == 0 {
                                    "Timing curve: the start's handle"
                                } else {
                                    "Timing curve: the end's handle"
                                },
                            );
                            let on = res.held || res.hovered;
                            f.put(
                                Quad::rect(
                                    h.0 - 7.0,
                                    h.1 - 7.0,
                                    14.0,
                                    14.0,
                                    if on { coral } else { t.card },
                                )
                                .radius(7.0)
                                .border(2.0, coral),
                            );
                            if res.held {
                                held = true;
                                let p = f.pointer();
                                let (x, y) = from(p.x, p.y);
                                c2[2 * k] = x;
                                c2[2 * k + 1] = y;
                            }
                        }
                        if c2 != c {
                            let mut k = a.clone();
                            k.ease = "curve".into();
                            k.curve = Some(c2);
                            shaped.push((si, k));
                        }
                    }
                }
                // the timing chart: each frame's place between the two keys
                let tc = f.alloc(0.0, 34.0);
                let tc = Rect::new(tc.x, tc.y, iw, 34.0);
                let ly = tc.y + 17.0;
                let (x0, x1) = (tc.x + 10.0, tc.right() - 10.0);
                f.put(Quad::segment((x0, ly), (x1, ly), 1.5, alpha(t.ink, 0.5)));
                for j in 0..=span {
                    let p = progress(a, j as f32 / span as f32);
                    let x = x0 + p.clamp(-0.2, 1.2) * (x1 - x0);
                    let end = j == 0 || j == span;
                    let hh = if end { 11.0 } else { 7.0 };
                    f.put(Quad::segment(
                        (x, ly - hh),
                        (x, ly + hh),
                        if end { 2.5 } else { 1.5 },
                        if end { coral } else { t.ink },
                    ));
                }
                f.describe_area(
                    "motion/chart",
                    Role::Generic,
                    "Timing chart: where each frame lands between the two keys",
                    tc,
                );
                // starting points, two to a row, and copy, paste, straighten
                let presets: Vec<(&str, [f32; 4])> = PRESET_CURVES
                    .iter()
                    .map(|(id, c)| (EASES.iter().find(|e| e.0 == *id).map_or(*id, |e| e.1), *c))
                    .chain(MORE_CURVES)
                    .collect();
                let l = f.lay_out("Start from", &Style::body(13.0, t.ink).weight(700), None);
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
                let half = (iw - 8.0) / 2.0;
                let grid = |f: &mut Frame, n: usize| {
                    let rows = n.div_ceil(2);
                    let r = f.alloc(0.0, rows as f32 * 36.0 - 4.0);
                    (0..n)
                        .map(|i| {
                            Rect::new(
                                r.x + (i % 2) as f32 * (half + 8.0),
                                r.y + (i / 2) as f32 * 36.0,
                                half,
                                32.0,
                            )
                        })
                        .collect::<Vec<Rect>>()
                };
                let cells = grid(f, presets.len());
                for ((n, c), r) in presets.iter().zip(cells) {
                    if kit::pill(
                        f,
                        &format!("motion/preset/{n}"),
                        r,
                        n,
                        Kind::Secondary,
                        true,
                    ) {
                        let mut k = a.clone();
                        k.ease = "curve".into();
                        k.curve = Some(*c);
                        shaped.push((si, k));
                    }
                }
                let cells = grid(f, 3);
                if let Some(c) = curve_of(a)
                    && kit::pill(
                        f,
                        "motion/copy-curve",
                        cells[0],
                        "Copy curve",
                        Kind::Secondary,
                        true,
                    )
                {
                    copy = Some(c);
                }
                let paste = s.motion_curve_copy;
                if kit::pill(
                    f,
                    "motion/paste-curve",
                    cells[1],
                    "Paste curve",
                    Kind::Secondary,
                    paste.is_some(),
                ) && let Some(c) = paste
                {
                    let mut k = a.clone();
                    k.ease = "curve".into();
                    k.curve = Some(c);
                    shaped.push((si, k));
                }
                let bent = bend(a, b).is_some();
                if kit::pill(
                    f,
                    "motion/straighten",
                    cells[2],
                    "Straighten path",
                    Kind::Secondary,
                    bent,
                ) && bent
                {
                    let mut two = [a.clone(), b.clone()];
                    straighten(&mut two, 0);
                    let [na, nb] = two;
                    shaped.push((si, na));
                    shaped.push((si + 1, nb));
                }
                let l = f.lay_out(
                    "On the canvas: drag the path to bend it.",
                    &Style::body(12.0, kit::subtle()),
                    Some(iw),
                );
                let r = f.alloc(0.0, l.height);
                f.put_text(&l, r.x, r.y);
            });
        }
        if kit::footer(f, &[("motion/close", "Done", Kind::Primary)]).is_some() {
            close = true;
        }
    });
    if closed || kit::esc(f) {
        close = true;
    }
    s.motion_ease = ease;
    s.motion_tab = tab;
    s.pivot_pick = pick_pivot && tab == 2;
    s.actions.extend(acts.into_iter().map(Action::Other));
    s.motion_held = held || s.motion_recording;
    s.motion_live = live;
    if copy.is_some() {
        s.motion_curve_copy = copy;
    }
    let list = s.motion.entry(layer).or_default();
    if !shaped.is_empty() {
        s.motion_shaped += 1;
    }
    for (i, k) in shaped {
        if let Some(slot) = list.get_mut(i) {
            *slot = k;
            slot.fix_shape();
        }
    }
    if let Some(k) = set {
        set_key(list, k);
    }
    if remove {
        list.retain(|k| k.frame != frame);
    }
    if list.is_empty() {
        s.motion.remove(&layer);
    }
    if let Some(fr) = go {
        s.actions.push(Action::GoToFrame(fr));
    }
    if close {
        s.motion_ui = None;
    }
}

/// The Parent tab (S23-T08): the layer carrying this one (a click: the next that can), a
/// new peg to carry it, the layers it carries, its pivot.
fn parent_part(
    f: &mut Frame,
    s: &State,
    layer: u32,
    acts: &mut Vec<String>,
    pick_pivot: &mut bool,
) {
    use crate::shell::engine::motion::would_loop;
    let t = f.theme();
    let w = f.remaining().w;
    let say = |f: &mut Frame, text: &str, size: f32, weight: u16, c: [f32; 4]| {
        let l = f.lay_out(text, &Style::body(size, c).weight(weight), Some(w));
        let r = f.alloc(0.0, l.height);
        f.put_text(&l, r.x, r.y);
    };
    let name_of = |l: u32| {
        s.sheet
            .tracks
            .iter()
            .position(|tr| tr.layer == l)
            .and_then(|i| s.layers.get(i))
            .map_or("a layer".to_string(), |x| x.name.clone())
    };
    say(
        f,
        "A parent carries this layer: its moves, size and turn come first, this layer's own keys on top.",
        12.0,
        500,
        kit::subtle(),
    );
    // the layers that can carry it (not itself, not one it carries)
    let can: Vec<u32> = s
        .sheet
        .tracks
        .iter()
        .map(|tr| tr.layer)
        .filter(|l| *l != layer && !would_loop(s, layer, *l))
        .collect();
    let now = s.parents.get(&layer).copied();
    let label = match now {
        Some(p) => format!("Parent: {} ›", name_of(p)),
        None => "Parent: none ›".to_string(),
    };
    if f.button("motion/parent", &label, Kind::Secondary).clicked {
        let next = match now.and_then(|p| can.iter().position(|l| *l == p)) {
            None if !can.is_empty() && now.is_none() => Some(can[0]),
            Some(i) if i + 1 < can.len() => Some(can[i + 1]),
            _ => None,
        };
        acts.push(match next {
            Some(p) => format!("Motion: parent {layer} {p}"),
            None => format!("Motion: parent {layer} none"),
        });
    }
    if f.button(
        "motion/peg",
        "+ Peg (an empty layer to carry it)",
        Kind::Ghost,
    )
    .clicked
    {
        acts.push(format!("Motion: peg {layer}"));
    }
    let kids: Vec<String> = s
        .parents
        .iter()
        .filter(|(_, p)| **p == layer)
        .map(|(c, _)| name_of(*c))
        .collect();
    if !kids.is_empty() {
        say(
            f,
            &format!("Carries: {}", kids.join(", ")),
            13.0,
            600,
            t.ink,
        );
    }
    // the pivot
    let pivot = s.pivots.get(&layer).copied();
    say(
        f,
        &match pivot {
            Some(p) => format!("Pivot: {:.0}, {:.0} (drag its mark to move it)", p.0, p.1),
            None => "Pivot: the canvas's middle".to_string(),
        },
        13.0,
        600,
        t.ink,
    );
    say(
        f,
        "It turns and sizes about its pivot: put a wheel's on its axle.",
        12.0,
        500,
        kit::subtle(),
    );
    let label = if *pick_pivot {
        "Click the canvas to place it…"
    } else {
        "Place the pivot"
    };
    if f.button("motion/pivot", label, Kind::Ghost).clicked {
        *pick_pivot = !*pick_pivot;
    }
    if pivot.is_some()
        && f.button("motion/pivot-reset", "Back to the middle", Kind::Ghost)
            .clicked
    {
        acts.push(format!("Motion: pivot {layer} none"));
    }
}
