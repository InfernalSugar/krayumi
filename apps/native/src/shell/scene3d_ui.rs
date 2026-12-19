//! The 3D scene window (View › 3D scene…, S19-T07): the scene seen through its camera on
//! top; then Props (add from the starter set or a model file, pick one, move, size and turn
//! it), Camera (turn round, tilt, lens, distance, height, or match the perspective guides)
//! and Look (shaded, flat or lines, and the light); Lay down as a guide.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::scene3d::{
    ADD_FILE, CLOSE, LAY_DOWN, LENSES, MATCH, PREFIX, REMOVE, STYLES, props::BUILTIN,
};
use crate::shell::kit;
use crate::state::{Action, State};

pub const W: f32 = 470.0;
pub const H: f32 = 690.0;
/// The preview's size.
pub const PREVIEW: (u32, u32) = (434, 200);

const TABS: [(&str, &str); 3] = [
    ("M4 8l8-4 8 4v8l-8 4-8-4z", "Props"),
    ("M3 7h13v10H3z M16 10l5-3v10l-5-3", "Camera"),
    (
        "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M12 1v3 M12 20v3 M1 12h3 M20 12h3",
        "Look",
    ),
];

pub fn build(f: &mut Frame, canvas: Rect, s: &mut State) {
    if !s.scene3d.open {
        return;
    }
    let r = Rect::new(
        canvas.right() - W - 16.0,
        canvas.y + 8.0,
        W,
        H.min(canvas.h - 16.0).max(300.0),
    );
    let r = crate::shell::corners::clear_of_cards(r, s);
    let sc = s.scene3d.clone();
    let mut acts: Vec<String> = Vec::new();
    f.overlay(|f| {
        let t = f.theme();
        f.block(r);
        f.name_rect("window/3D scene", r);
        f.put(
            Quad::rect(r.x + 2.0, r.y + 8.0, r.w, r.h, alpha(t.ink, 0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(22.0).border(1.0, t.line));
        let x = r.x + 18.0;
        let iw = r.w - 36.0;
        let mut y = r.y + 14.0;
        let put = |f: &mut Frame, text: &str, size: f32, c: [f32; 4], wt: u16, x: f32, y: f32| {
            let l = f.lay_out(text, &Style::body(size, c).weight(wt), Some(iw));
            f.put_text(&l, x, y);
            l.height
        };
        put(f, "3D scene", 18.0, t.ink, 800, x, y);
        if kit::pill(f, "scene3d/close", Rect::new(r.right() - 92.0, y - 2.0, 74.0, 30.0), "Close", Kind::Ghost, true) || crate::shell::kit::esc(f) {
            acts.push(CLOSE.into());
        }
        y += 34.0;
        // the scene through its camera
        let (pw, ph) = PREVIEW;
        let view = Rect::new(x, y, pw as f32, ph as f32);
        f.put(Quad::rect(view.x, view.y, view.w, view.h, alpha(t.ink, 0.05)).radius(12.0));
        match &sc.preview {
            Some((_, w, h, px)) if !sc.scene.props.is_empty() => {
                f.picture("scene3d/view", *w, *h, px, Rect::new(view.x, view.y, *w as f32, *h as f32));
            }
            _ => {
                put(f, "Add a prop, a room or a street block below.", 13.0, kit::subtle(), 600, x + 16.0, y + ph as f32 / 2.0 - 8.0);
            }
        }
        y += ph as f32 + 10.0;
        let mut tab = f.value("scene3d/tab", 0.0) as usize;
        if kit::icon_choices(f, "scene3d/tabs", Rect::new(x, y, iw, 74.0), &TABS, &mut tab) {
            f.set_value("scene3d/tab", tab as f32);
        }
        y += 84.0;
        // a stepper in column 0 or 1: its name, − value +
        let stepper = |f: &mut Frame, col: usize, y: f32, key: &str, label: &str, value: String, less: Option<String>, more: Option<String>| -> Option<String> {
            let mut out = None;
            let x0 = x + col as f32 * 222.0;
            put(f, label, 12.0, t.ink, 700, x0, y + 8.0);
            if kit::pill(f, &format!("scene3d/{key}-less"), Rect::new(x0 + 88.0, y, 28.0, 28.0), "−", Kind::Secondary, less.is_some()) {
                out = less.clone();
            }
            put(f, &value, 11.0, t.ink, 700, x0 + 122.0, y + 8.0);
            if kit::pill(f, &format!("scene3d/{key}-more"), Rect::new(x0 + 180.0, y, 28.0, 28.0), "+", Kind::Secondary, more.is_some()) {
                out = more.clone();
            }
            out
        };
        let cmd = |what: &str, v: f32| format!("{PREFIX}{what} {}", (v * 1000.0).round() / 1000.0);
        match tab {
            0 => {
                // add: the starter set, and a file
                let mut px = x;
                for (id, name) in BUILTIN.iter().map(|(a, b)| (*a, *b)).chain([("", "File…")]) {
                    let w = kit::pill_width(f, name) + 18.0;
                    if px + w > x + iw {
                        px = x;
                        y += 36.0;
                    }
                    if kit::pill(f, &format!("scene3d/add-{name}"), Rect::new(px, y, w, 30.0), name, Kind::Secondary, true) {
                        acts.push(if id.is_empty() { ADD_FILE.into() } else { format!("{PREFIX}add {id}") });
                    }
                    px += w + 6.0;
                }
                y += 42.0;
                // the props: one picked
                let mut px = x;
                for (i, p) in sc.scene.props.iter().enumerate().take(16) {
                    let name: String = p.name.chars().take(16).collect();
                    let w = kit::pill_width(f, &name) + 18.0;
                    if px + w > x + iw {
                        px = x;
                        y += 36.0;
                    }
                    let kind = if i == sc.picked { Kind::Primary } else { Kind::Ghost };
                    if kit::pill(f, &format!("scene3d/prop-{i}"), Rect::new(px, y, w, 30.0), &name, kind, true) {
                        acts.push(format!("{PREFIX}pick {i}"));
                    }
                    px += w + 6.0;
                }
                if !sc.scene.props.is_empty() {
                    y += 40.0;
                }
                if let Some(p) = sc.scene.props.get(sc.picked) {
                    let rows = [
                        ("x", "Left/right", format!("{:.2} m", p.at[0]), cmd("x", p.at[0] - 0.25), cmd("x", p.at[0] + 0.25)),
                        ("z", "Back/front", format!("{:.2} m", p.at[2]), cmd("z", p.at[2] - 0.25), cmd("z", p.at[2] + 0.25)),
                        ("y", "Down/up", format!("{:.2} m", p.at[1]), cmd("y", p.at[1] - 0.1), cmd("y", p.at[1] + 0.1)),
                        ("scale", "Size", format!("{:.0} %", p.scale * 100.0), cmd("scale", p.scale / 1.1), cmd("scale", p.scale * 1.1)),
                        ("turn", "Turn", format!("{:.0}°", p.turn), cmd("turn", p.turn - 15.0), cmd("turn", p.turn + 15.0)),
                    ];
                    for (i, (k, label, value, less, more)) in rows.into_iter().enumerate() {
                        if let Some(a) = stepper(f, i % 2, y + (i / 2) as f32 * 34.0, k, label, value, Some(less), Some(more)) {
                            acts.push(a);
                        }
                    }
                    if kit::pill(f, "scene3d/remove", Rect::new(x + 222.0, y + 68.0, 120.0, 28.0), "Remove it", Kind::Ghost, true) {
                        acts.push(REMOVE.into());
                    }
                    y += 3.0 * 34.0 + 6.0;
                }
            }
            1 => {
                let c = sc.scene.cam;
                let lens_less = LENSES.iter().rev().find(|l| **l < c.lens - 0.5).map(|l| cmd("lens", *l));
                let lens_more = LENSES.iter().find(|l| **l > c.lens + 0.5).map(|l| cmd("lens", *l));
                let rows = [
                    ("yaw", "Turn round", format!("{:.0}°", c.yaw), Some(cmd("yaw", c.yaw - 15.0)), Some(cmd("yaw", c.yaw + 15.0))),
                    ("pitch", "Look down", format!("{:.0}°", c.pitch), Some(cmd("pitch", c.pitch - 5.0)), Some(cmd("pitch", c.pitch + 5.0))),
                    ("distance", "Distance", format!("{:.1} m", c.distance), Some(cmd("distance", c.distance / 1.15)), Some(cmd("distance", c.distance * 1.15))),
                    ("height", "Eye height", format!("{:.2} m", c.look_at[1]), Some(cmd("height", c.look_at[1] - 0.25)), Some(cmd("height", c.look_at[1] + 0.25))),
                    ("lens", "Lens", format!("{:.0} mm", c.lens), lens_less, lens_more),
                ];
                for (i, (k, label, value, less, more)) in rows.into_iter().enumerate() {
                    if let Some(a) = stepper(f, i % 2, y + (i / 2) as f32 * 34.0, k, label, value, less, more) {
                        acts.push(a);
                    }
                }
                if kit::pill(f, "scene3d/match", Rect::new(x + 222.0, y + 68.0, 212.0, 28.0), "Match perspective guides", Kind::Secondary, true) {
                    acts.push(MATCH.into());
                }
                y += 3.0 * 34.0 + 4.0;
                put(f, "Wide lenses (14–24 mm) stretch near things; long ones (85 mm and up) flatten.", 11.0, kit::subtle(), 500, x, y);
                y += 22.0;
            }
            _ => {
                let mut k = STYLES.iter().position(|(id, _)| *id == sc.scene.style).unwrap_or(0);
                let names: Vec<&str> = STYLES.iter().map(|(_, n)| *n).collect();
                if kit::choices(f, "scene3d/style", Rect::new(x, y, iw, 30.0), &names, &mut k) {
                    acts.push(format!("{PREFIX}style {}", STYLES[k].0));
                }
                y += 38.0;
                put(f, "Lines: the edges and folds only, to ink over. Shaded and flat show the forms too.", 11.0, kit::subtle(), 500, x, y);
                y += 34.0;
                let [ly, lu] = sc.scene.light;
                if let Some(a) = stepper(f, 0, y, "light", "Light from", format!("{ly:.0}°"), Some(cmd("light", ly - 30.0)), Some(cmd("light", ly + 30.0))) {
                    acts.push(a);
                }
                if let Some(a) = stepper(f, 1, y, "light-up", "Light height", format!("{lu:.0}°"), Some(cmd("light-up", lu - 15.0)), Some(cmd("light-up", lu + 15.0))) {
                    acts.push(a);
                }
                y += 36.0;
            }
        }
        // the note, and laying it down
        let foot = r.bottom() - 52.0;
        if !sc.note.is_empty() {
            put(f, &sc.note, 11.0, kit::subtle(), 600, x, (y + 2.0).min(foot - 32.0));
        }
        if kit::pill(f, "scene3d/lay-down", Rect::new(x, foot, iw, 36.0), "Lay down as a guide", Kind::Primary, !sc.scene.props.is_empty()) {
            acts.push(LAY_DOWN.into());
        }
    });
    for a in acts {
        s.actions.push(Action::Other(a));
    }
}
