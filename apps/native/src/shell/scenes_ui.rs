//! Scenes and cuts in the interface: a scene's or cut's right-click menu (from the
//! timeline's Scene and Cut trays), the Cut window (its name, length, the transition into
//! the next cut, its camera: a shape, the numbers, zoom, the frame and safe areas shown) and
//! the Scene window (its name), and the camera frame drawn over the canvas.
//!
//! The design has none of these (its trays list placeholders): they're made in its
//! language, the rarer actions in right-click menus as the design does elsewhere. What they
//! change goes to the engine as named actions (`engine/frames/cuts.rs` `ops`).

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::shell::engine::frames::cuts::{self, ASPECTS, Camera, TRANSITIONS, ops};
use crate::shell::kit;
use crate::state::{Action, State};

/// The menu's name.
pub const MENU: &str = "strips/cut-menu";

/// A menu line.
pub enum Item {
    Head(String),
    Item(String, String),
    Sep,
}

fn item(t: &str, hint: &str) -> Item {
    Item::Item(t.into(), hint.into())
}

/// The items of the menu about a scene (`(scene, _, true)`) or a cut (`(scene, cut, false)`).
pub fn menu_items(s: &State, (si, ci, scene): (usize, usize, bool)) -> Vec<Item> {
    let Some(sc) = s.cuts.scenes.get(si) else {
        return Vec::new();
    };
    if scene {
        let n = s.cuts.scenes.len();
        let mut v = vec![Item::Head(sc.name.clone())];
        if si != s.cuts.scene {
            v.push(item("Go to this scene", ""));
        }
        v.extend([
            item(crate::shell::engine::shots::OPEN, ""),
            item(crate::shell::engine::colour_script::OPEN, ""),
            item("Rename scene…", ""),
            item("Duplicate scene", ""),
            item("New scene after this", ""),
            Item::Sep,
        ]);
        if si > 0 {
            v.push(item("Move scene earlier", ""));
        }
        if si + 1 < n {
            v.push(item("Move scene later", ""));
        }
        if n > 1 {
            v.push(item("Delete scene", ""));
        }
        return v;
    }
    let Some(c) = sc.cuts.get(ci) else {
        return Vec::new();
    };
    let n = sc.cuts.len();
    let mut v = vec![Item::Head(c.name.clone())];
    if (si, ci) != (s.cuts.scene, s.cuts.cut) {
        v.push(item("Go to this cut", ""));
    }
    v.extend([
        item("Cut settings…", ""),
        item("Rename cut…", ""),
        item("Duplicate cut", ""),
        item("New cut after this", ""),
        item(crate::shell::engine::timesheet::OPEN, ""),
        item(crate::shell::engine::board::OPEN, ""),
        item(crate::shell::engine::shots::OPEN, ""),
        item(crate::shell::engine::colour_script::OPEN, ""),
        item(crate::shell::engine::shake::OPEN, ""),
        item(crate::shell::engine::camera::OPEN, ""),
        item(crate::shell::engine::finish::OPEN, ""),
        item(crate::shell::engine::particles::OPEN, ""),
        item(crate::shell::engine::batch::OPEN, ""),
        item(crate::shell::engine::handoff::OPEN, ""),
        item(crate::shell::engine::paper::OPEN, ""),
        item(crate::shell::engine::fill_check::OPEN, ""),
        item(crate::shell::engine::pencil_test::OPEN, ""),
        Item::Sep,
        Item::Head("Into the next cut".into()),
    ]);
    let now = c.transition.as_deref().unwrap_or("");
    for (id, label, _) in TRANSITIONS {
        v.push(item(
            &format!("→ {label}"),
            if id == now { "✓" } else { "" },
        ));
    }
    v.push(Item::Sep);
    if ci > 0 {
        v.push(item("Move cut earlier", ""));
    }
    if ci + 1 < n {
        v.push(item("Move cut later", ""));
    }
    if n > 1 {
        v.push(item("Delete cut", ""));
    }
    v
}

/// What a pick in that menu does.
pub fn menu_picked(s: &mut State, (si, ci, scene): (usize, usize, bool), picked: &str) {
    let push = |s: &mut State, op: &str, arg: &str| {
        s.actions.push(Action::Other(ops::name(
            op,
            si,
            if scene { 0 } else { ci },
            arg,
        )));
    };
    if picked == crate::shell::engine::paper::OPEN {
        // (into the cut right-clicked: it's opened first)
        if !scene && (si, ci) != (s.cuts.scene, s.cuts.cut) {
            push(s, ops::GO, "");
        }
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::shots::OPEN
        || picked == crate::shell::engine::colour_script::OPEN
    {
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::fill_check::OPEN
        || picked == crate::shell::engine::pencil_test::OPEN
    {
        // (the cut right-clicked: it's opened first)
        if !scene && (si, ci) != (s.cuts.scene, s.cuts.cut) {
            push(s, ops::GO, "");
        }
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::shake::OPEN
        || picked == crate::shell::engine::camera::OPEN
        || picked == crate::shell::engine::finish::OPEN
        || picked == crate::shell::engine::particles::OPEN
    {
        // (the shake of the cut right-clicked: it's opened first)
        if !scene && (si, ci) != (s.cuts.scene, s.cuts.cut) {
            push(s, ops::GO, "");
        }
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::batch::OPEN || picked == crate::shell::engine::handoff::OPEN
    {
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::board::OPEN {
        // (the storyboard of the scene right-clicked: it's opened first)
        if (si, ci) != (s.cuts.scene, s.cuts.cut) && si != s.cuts.scene {
            push(s, ops::GO, "");
        }
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if picked == crate::shell::engine::timesheet::OPEN {
        // (the sheet of the cut right-clicked: it's opened first)
        if !scene && (si, ci) != (s.cuts.scene, s.cuts.cut) {
            push(s, ops::GO, "");
        }
        s.actions.push(Action::Other(picked.into()));
        return;
    }
    if let Some(label) = picked.strip_prefix("→ ") {
        if let Some((id, ..)) = TRANSITIONS.iter().find(|t| t.1 == label) {
            push(s, ops::TRANSITION, id);
        }
        return;
    }
    match picked {
        "Go to this scene" | "Go to this cut" => push(s, ops::GO, ""),
        "Rename scene…" => {
            let snap = s_ref(s);
            s.dialogs.cut.show(snap, (si, 0, true));
        }
        "Cut settings…" | "Rename cut…" => {
            let snap = s_ref(s);
            s.dialogs.cut.show(snap, (si, ci, false));
        }
        "Duplicate scene" => push(s, ops::DUPLICATE_SCENE, ""),
        "Duplicate cut" => push(s, ops::DUPLICATE, ""),
        "New scene after this" => push(s, ops::NEW_SCENE, ""),
        "New cut after this" => push(s, ops::NEW_CUT, ""),
        "Move scene earlier" => push(s, ops::MOVE_SCENE, "-1"),
        "Move scene later" => push(s, ops::MOVE_SCENE, "1"),
        "Move cut earlier" => push(s, ops::MOVE, "-1"),
        "Move cut later" => push(s, ops::MOVE, "1"),
        "Delete scene" => push(s, ops::DELETE_SCENE, ""),
        "Delete cut" => push(s, ops::DELETE, ""),
        _ => {}
    }
}

/// (the window's drafts are filled from a snapshot of the state it's about)
fn s_ref(s: &State) -> Snapshot {
    Snapshot {
        cuts: s.cuts.clone(),
        frames: (0..s.cuts.scenes.len())
            .map(|si| {
                (0..s.cuts.scenes[si].cuts.len())
                    .map(|ci| cuts::len_of(s, si, ci))
                    .collect()
            })
            .collect(),
        doc: (s.view.doc_w, s.view.doc_h),
    }
}

/// What the Cut window is filled from.
pub struct Snapshot {
    cuts: cuts::Cuts,
    frames: Vec<Vec<u32>>,
    doc: (u32, u32),
}

/// The Cut (or Scene) window: which, and the fields being typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CutWin {
    pub open: bool,
    was: bool,
    /// (scene, cut, it's the scene's)
    pub about: (usize, usize, bool),
    pub name: String,
    pub length: String,
    /// the transition's length in frames, as typed ("": its default)
    pub tlen: String,
    /// the camera's x, y, w, h
    pub cam: [String; 4],
}

impl CutWin {
    /// Opened about a scene or cut, its fields as it is.
    pub fn show(&mut self, s: Snapshot, about: (usize, usize, bool)) {
        let (si, ci, scene) = about;
        let Some(sc) = s.cuts.scenes.get(si) else {
            return;
        };
        self.open = true;
        self.about = about;
        if scene {
            self.name = sc.name.clone();
            return;
        }
        let Some(c) = sc.cuts.get(ci) else {
            return;
        };
        self.name = c.name.clone();
        self.length = s.frames[si][ci].to_string();
        self.tlen = c.transition_len.map_or(String::new(), |n| n.to_string());
        self.fill_camera(Camera::of(c.camera, s.doc.0, s.doc.1));
    }

    fn fill_camera(&mut self, c: Camera) {
        self.cam = [c.x, c.y, c.w, c.h].map(|v| format!("{}", v.round() as i64));
    }
}

/// Opens the Cut window on the open cut (the timeline's camera button, a key).
pub fn open_cut_settings(s: &mut State) {
    let about = (s.cuts.scene, s.cuts.cut, false);
    let snap = s_ref(s);
    s.dialogs.cut.show(snap, about);
}

const SIZE: (f32, f32) = (640.0, 700.0);
const ROW: f32 = 56.0;

/// The Cut or Scene window, when it's up.
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    let mut open = s.dialogs.cut.open;
    let mut was = s.dialogs.cut.was;
    let (si, ci, scene) = s.dialogs.cut.about;
    let valid = s
        .cuts
        .scenes
        .get(si)
        .is_some_and(|sc| scene || ci < sc.cuts.len());
    if open && !valid {
        open = false;
    }
    let (dw, dh) = (s.view.doc_w, s.view.doc_h);
    let fps = s.fps.max(1);
    let s_fps = fps;
    let (camera, transition, cut_name) = if valid && !scene {
        let c = &s.cuts.scenes[si].cuts[ci];
        (
            Camera::of(c.camera, dw, dh),
            c.transition.clone().unwrap_or_default(),
            c.name.clone(),
        )
    } else {
        (Camera::whole(dw, dh), String::new(), String::new())
    };
    let has_camera = valid && !scene && s.cuts.scenes[si].cuts[ci].camera.is_some();
    let mut show = s.cuts.show_camera;
    let mut safe = s.cuts.safe_areas;
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut done = false;
    let w = &mut s.dialogs.cut;
    let heading = if scene {
        "Scene".to_string()
    } else {
        format!("Cut: {cut_name}")
    };
    let size = if scene { (520.0, 280.0) } else { SIZE };
    kit::modal(
        f,
        "dialog/cut",
        &mut open,
        &mut was,
        win,
        size,
        &heading,
        |f| {
            kit::setting(f, "Name", "", ROW, |f, r| {
                f.column_in(
                    Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, r.w, 44.0),
                    0.0,
                    |f| {
                        f.text_field("cut/name", &mut w.name, "Name", r.w);
                    },
                );
            });
            if !scene {
                let secs = w
                    .length
                    .trim()
                    .parse::<u32>()
                    .map_or(String::new(), |n| format!("{:.1} s", n as f32 / fps as f32));
                kit::setting(f, "Length", &format!("Frames ({secs})"), ROW, |f, r| {
                    f.column_in(
                        Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 120.0, 44.0),
                        0.0,
                        |f| {
                            f.text_field("cut/length", &mut w.length, "", 120.0);
                        },
                    );
                });
                let was_i = TRANSITIONS
                    .iter()
                    .position(|t| t.0 == transition)
                    .unwrap_or(0);
                let note = TRANSITIONS[was_i].2;
                kit::setting(f, "Into the next cut", note, ROW, |f, r| {
                    // (seven of them: stepped through, the name between the arrows)
                    let y = r.y + (r.h - 40.0) / 2.0;
                    let n = TRANSITIONS.len();
                    let mut i = was_i;
                    if kit::pill(
                        f,
                        "cut/transition-prev",
                        Rect::new(r.x, y, 40.0, 40.0),
                        "‹",
                        Kind::Secondary,
                        true,
                    ) {
                        i = (was_i + n - 1) % n;
                    }
                    f.describe(
                        "cut/transition-prev",
                        krayumi_ui::a11y::Role::Button,
                        "Previous transition",
                    );
                    let name = Rect::new(r.x + 48.0, y, 190.0, 40.0);
                    f.name_rect("cut/transition", name);
                    let l = f.lay_out(
                        TRANSITIONS[was_i].1,
                        &krayumi_ui::text::Style::body(14.0, f.theme().ink).weight(700),
                        Some(name.w),
                    );
                    f.put_text(
                        &l,
                        name.x + (name.w - l.width) / 2.0,
                        y + (40.0 - l.height) / 2.0,
                    );
                    if kit::pill(
                        f,
                        "cut/transition-next",
                        Rect::new(name.right() + 8.0, y, 40.0, 40.0),
                        "›",
                        Kind::Secondary,
                        true,
                    ) {
                        i = (was_i + 1) % n;
                    }
                    f.describe(
                        "cut/transition-next",
                        krayumi_ui::a11y::Role::Button,
                        "Next transition",
                    );
                    if i != was_i {
                        out.push((ops::TRANSITION, TRANSITIONS[i].0.into()));
                    }
                });
                if !transition.is_empty() && transition != "flash" {
                    let fps = s_fps;
                    let note = format!(
                        "Frames, centred on the cut (empty: {})",
                        cuts::transition_frames(&transition, None, fps)
                    );
                    kit::setting(f, "Transition length", &note, ROW, |f, r| {
                        f.column_in(
                            Rect::new(r.x, r.y + (r.h - 44.0) / 2.0, 120.0, 44.0),
                            0.0,
                            |f| {
                                f.text_field("cut/transition-length", &mut w.tlen, "", 120.0);
                            },
                        );
                    });
                }
                kit::setting(
                    f,
                    "Camera",
                    "The part of the canvas the cut shows",
                    ROW,
                    |f, r| {
                        let mut names = vec!["Whole canvas"];
                        names.extend(ASPECTS.iter().map(|a| a.0));
                        let now = if !has_camera {
                            0
                        } else {
                            ASPECTS
                                .iter()
                                .position(|a| Camera::fit(a.1, dw, dh) == camera)
                                .map_or(usize::MAX, |i| i + 1)
                        };
                        let mut i = now;
                        if kit::choices(f, "cut/shape", r, &names, &mut i) && i != now {
                            let c = match i {
                                0 => None,
                                k => Some(Camera::fit(ASPECTS[k - 1].1, dw, dh)),
                            };
                            out.push((ops::CAMERA, camera_arg(c)));
                            w.fill_camera(c.unwrap_or(Camera::whole(dw, dh)));
                        }
                    },
                );
                kit::setting(f, "X · Y · W · H", "Canvas pixels", ROW, |f, r| {
                    let fw = ((r.w - 3.0 * 8.0) / 4.0).max(40.0);
                    for (k, field) in w.cam.iter_mut().enumerate() {
                        f.column_in(
                            Rect::new(
                                r.x + k as f32 * (fw + 8.0),
                                r.y + (r.h - 44.0) / 2.0,
                                fw,
                                44.0,
                            ),
                            0.0,
                            |f| {
                                f.text_field(&format!("cut/cam/{k}"), field, "", fw);
                            },
                        );
                    }
                });
                kit::setting(f, "Zoom", "About the camera's centre", ROW, |f, r| {
                    let bw = 120.0;
                    let y = r.y + (r.h - 40.0) / 2.0;
                    let zin = Rect::new(r.x, y, bw, 40.0);
                    let zout = Rect::new(r.x + bw + 8.0, y, bw, 40.0);
                    for (rect, label, k) in [(zin, "Zoom in", 0.9), (zout, "Zoom out", 1.0 / 0.9)] {
                        if kit::pill(
                            f,
                            &format!("cut/{label}"),
                            rect,
                            label,
                            Kind::Secondary,
                            true,
                        ) {
                            let c = camera.zoom(k, dw, dh);
                            out.push((ops::CAMERA, camera_arg(Some(c))));
                            w.fill_camera(c);
                        }
                    }
                });
                kit::setting(
                    f,
                    "Show the camera frame",
                    "Over the canvas",
                    ROW,
                    |f, r| {
                        kit::switch(f, "cut/show", r, &mut show);
                    },
                );
                kit::setting(f, "Safe areas", "Action 90 %, title 80 %", ROW, |f, r| {
                    kit::switch(f, "cut/safe", r, &mut safe);
                });
            }
            f.alloc(0.0, 8.0);
            if kit::button(f, "cut/done", "Done", Kind::Primary, true) {
                done = true;
            }
        },
    );
    let w = s.dialogs.cut.clone();
    let push = |s: &mut State, op: &str, arg: &str| {
        s.actions.push(Action::Other(ops::name(
            op,
            si,
            if scene { 0 } else { ci },
            arg,
        )));
    };
    for (op, arg) in out {
        push(s, op, &arg);
    }
    s.cuts.show_camera = show;
    s.cuts.safe_areas = safe;
    let closing = done || (was && !open);
    if valid && closing {
        // the typed fields, once (one undo step each)
        let name = w.name.trim();
        let now = if scene {
            s.cuts.scenes[si].name.clone()
        } else {
            s.cuts.scenes[si].cuts[ci].name.clone()
        };
        if !name.is_empty() && name != now {
            push(
                s,
                if scene {
                    ops::RENAME_SCENE
                } else {
                    ops::RENAME
                },
                name,
            );
        }
        if !scene {
            if let Ok(n) = w.length.trim().parse::<u32>()
                && n >= 1
                && n != cuts::len_of(s, si, ci)
            {
                push(s, ops::LENGTH, &n.to_string());
            }
            // the transition's length: a number, or empty for its default
            let typed = w.tlen.trim();
            let want = if typed.is_empty() {
                Some(0)
            } else {
                typed.parse::<u32>().ok()
            };
            let had = s.cuts.scenes[si].cuts[ci].transition_len.unwrap_or(0);
            if let Some(n) = want
                && n != had
                && !transition.is_empty()
            {
                push(s, ops::TRANSITION_LEN, &n.to_string());
            }
            let v: Vec<f64> = w.cam.iter().filter_map(|x| x.trim().parse().ok()).collect();
            if let [x, y, cw, ch] = v[..]
                && cw >= 1.0
                && ch >= 1.0
            {
                let c = Camera::of(Some(Camera { x, y, w: cw, h: ch }), dw, dh);
                if c != camera && !(c == Camera::whole(dw, dh) && !has_camera) {
                    push(s, ops::CAMERA, &camera_arg(Some(c)));
                }
            }
        }
    }
    s.dialogs.cut.open = open && !done;
    s.dialogs.cut.was = if done { false } else { was };
}

/// A camera as the action takes it ("" the whole canvas).
pub fn camera_arg(c: Option<Camera>) -> String {
    c.map_or(String::new(), |c| {
        format!("{} {} {} {}", c.x, c.y, c.w, c.h)
    })
}

// ---- the camera over the canvas ----

const FRAME: [f32; 4] = krayumi_ui::theme::hex(0x3D6BFF);
const SAFE: [f32; 4] = [0.24, 0.42, 1.0, 0.55];
const OUTSIDE: [f32; 4] = [22.0 / 255.0, 22.0 / 255.0, 26.0 / 255.0, 0.32];

/// The open cut's camera over the canvas (not while playing: playback shows only what's
/// inside it): outside it dimmed (when the view isn't turned), its frame, its safe areas.
/// `inner` is the view's rectangle.
pub fn overlay(f: &mut Frame, card: Rect, inner: Rect, s: &State) {
    if s.playing || !s.cuts.show_camera || s.home.shown {
        return;
    }
    let cut = s.cuts.open_cut();
    if cut.camera.is_none()
        && !s.cuts.safe_areas
        && cut.shake.is_empty()
        && cut.camera_keys.is_empty()
    {
        return;
    }
    let (dw, dh) = (s.view.doc_w, s.view.doc_h);
    // (moved and shaken on this frame, S9-T05 and S23-T25)
    let c = crate::shell::engine::frames::cuts::camera_at(s, s.cuts.scene, s.cuts.cut, s.frame);
    let v = s.view;
    let to = |x: f64, y: f64| v.to_screen(inner, x as f32, y as f32);
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let upright = (v.angle.rem_euclid(std::f32::consts::FRAC_PI_2)).abs() < 1e-4
        || (v.angle.rem_euclid(std::f32::consts::FRAC_PI_2) - std::f32::consts::FRAC_PI_2).abs()
            < 1e-4;
    let screen_rect = |c: Camera| {
        let (a, b) = (to(c.x, c.y), to(c.x + c.w, c.y + c.h));
        let (x0, y0, x1, y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    };
    if upright {
        // outside the camera, on the document, dimmed
        let d = screen_rect(Camera::whole(dw, dh));
        let r = screen_rect(c);
        for q in [
            Rect::new(d.x, d.y, d.w, r.y - d.y),
            Rect::new(d.x, r.bottom(), d.w, d.bottom() - r.bottom()),
            Rect::new(d.x, r.y, r.x - d.x, r.h),
            Rect::new(r.right(), r.y, d.right() - r.right(), r.h),
        ] {
            if q.w > 0.0 && q.h > 0.0 {
                f.put(Quad::rect(q.x, q.y, q.w, q.h, OUTSIDE).clip(clip));
            }
        }
    }
    let mut edge = |c: Camera, width: f32, colour: [f32; 4], dash: bool| {
        let pts = [
            to(c.x, c.y),
            to(c.x + c.w, c.y),
            to(c.x + c.w, c.y + c.h),
            to(c.x, c.y + c.h),
        ];
        for k in 0..4 {
            line(f, pts[k], pts[(k + 1) % 4], width, colour, dash, clip);
        }
    };
    edge(c, 2.0, FRAME, false);
    if s.cuts.safe_areas {
        edge(c.inset(0.9), 1.0, SAFE, true);
        edge(c.inset(0.8), 1.0, SAFE, true);
        // the centre's cross
        let (cx, cy, k) = (c.x + c.w / 2.0, c.y + c.h / 2.0, c.h * 0.03);
        line(f, to(cx, cy - k), to(cx, cy + k), 1.0, SAFE, false, clip);
        line(f, to(cx - k, cy), to(cx + k, cy), 1.0, SAFE, false, clip);
    }
}

/// A line in screen space (dashed: 6 on, 5 off), as small squares where it's slanted.
pub(crate) fn line(
    f: &mut Frame,
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
    c: [f32; 4],
    dash: bool,
    clip: [f32; 4],
) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 1e-3 {
        return;
    }
    let hw = width / 2.0;
    let straight = dx.abs() < 0.01 || dy.abs() < 0.01;
    let (on, off) = if dash { (6.0, 5.0) } else { (len, 0.0) };
    let mut t = 0.0;
    while t < len {
        let run = on.min(len - t);
        if straight {
            let (x0, y0) = (a.0 + dx * t / len, a.1 + dy * t / len);
            let (x1, y1) = (a.0 + dx * (t + run) / len, a.1 + dy * (t + run) / len);
            f.put(
                Quad::rect(
                    x0.min(x1) - hw,
                    y0.min(y1) - hw,
                    (x1 - x0).abs() + width,
                    (y1 - y0).abs() + width,
                    c,
                )
                .clip(clip),
            );
        } else {
            let step = 1.5f32;
            let mut u = 0.0;
            while u <= run {
                let (x, y) = (a.0 + dx * (t + u) / len, a.1 + dy * (t + u) / len);
                f.put(Quad::rect(x - hw, y - hw, width, width, c).clip(clip));
                u += step;
            }
        }
        t += on + off;
    }
}
