//! Help's live previews: a short script the real engine plays on a small canvas of its own,
//! over and over, with a pointer showing where the hand is and a caption saying what it
//! does. Being the app's own engine, a preview shows what the tool does today.
//!
//! The scripts are in `apps/native/help/demos.txt`:
//!
//! ```text
//! demo brush-basic
//! canvas 360 220
//! tool Brush
//! colour #16161A
//! size 6
//! say Drag to paint
//! stroke 900 30,160 120,40 220,180 330,60
//! wait 600
//! end
//! ```
//!
//! Steps: `canvas W H`; `workspace <name>`; `tool <name as on the rail>`; `brush <id>`; `colour #rrggbb`;
//! `size <px>`; `say <caption>`; `stroke <ms> x,y …` (a smooth curve through the points,
//! pressure rising and falling); `line <ms> x,y …` (straight, even pressure); `click x,y`,
//! `altclick x,y`, `shiftclick x,y`; `act <action>` (as the app's menus name them);
//! `undo`; `frame <n>` (the playhead, from 1);
//! `run <a> <b>` (played from frame a to b at 24 a second); `newlayer`; `linelayer`; `type <text>` (into the Text tool's box); `wait <ms>`;
//! `layer blend <mode>|clip|alphalock|hide|active <i>`; `adjust hue|
//! saturation|brightness|contrast|blur <n>`, `adjust filter <id>`, `adjust a <n>` (the Adjust
//! panel open: `act Adjustments`, then `act Adjust: apply`);
//! `look grey|colour|<vision id>` (how the picture shows, as the canvas menu's views);
//! `steady <percent>` (the tool's Smoothing); `preview on|off` (its stroke preview: a
//! thin line from the steadied stroke to the pen, drawn while it trails);
//! `still` (the demo changes no pixels: Hand, Measure).

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use crate::shell::engine::{Engine, Phase, Sample};
use crate::state::{Action, State, Tool};

/// One step of a demo.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// the Gradient tool's shape and its own stops (`#hex@at`…; none: the brush colour)
    Gradient(brush::gradient::Shape, Option<Box<brush::gradient::Ramp>>),
    Tool(Tool),
    Workspace(crate::state::Workspace),
    Brush(String),
    Colour([f32; 3]),
    Size(f32),
    /// the tool's Smoothing, 0–1
    Steady(f32),
    /// the tool's stroke preview on or off (S19-T18)
    Preview(bool),
    Say(String),
    /// a drag along the points over `ms` (smooth: a curve through them; snap: the pen held
    /// still at its end, so QuickShape snaps it, before it lifts)
    Drag {
        ms: u32,
        pts: Vec<(f32, f32)>,
        smooth: bool,
        snap: bool,
    },
    Click {
        at: (f32, f32),
        alt: bool,
        shift: bool,
    },
    Act(String),
    Undo,
    /// the playhead to frame n (from 1, as the timeline counts)
    Frame(u32),
    /// as [`Step::Frame`], shown for a 24th of a second (`run a b`: each one from a to b)
    Run(u32),
    /// frame n (from 1) of the whole scene shown, cut after cut, with the transitions
    /// between them as an export makes them (any other step goes back to the canvas)
    Scene(u32),
    /// a sample paper animation's shot n shown, as photographed (crooked, on a table) or
    /// lined up and cleaned (any other step goes back to the canvas)
    Paper(u32, bool),
    /// the storyboard's first page shown (its top), not the canvas (any other step goes back
    /// to the canvas)
    Board,
    /// the open cut's printed timesheet shown (its first page's top), not the canvas (any
    /// other step goes back to the canvas)
    Sheet,
    /// a sample Aseprite sprite, opened by the app's reader, its frame n shown (from 1;
    /// any other step goes back to the canvas)
    Sprite(u32),
    /// the brush painting with this engine for the rest of the demo ("": its own)
    Engine(String),
    /// the scene's sounds shown as lanes with their volume lines (S23-T16), not the canvas
    /// (any other step but `act` goes back to the canvas)
    Mix,
    /// the start page's Drawing time card (S19-T12) drawn as a picture, from sample days
    /// and the strokes the demo drew today, not the canvas (any other step but `act` goes
    /// back to the canvas)
    Hours,
    /// the header's level bar, what resting on it says, and the level-up card (S17-T22),
    /// drawn as a picture, not the canvas (any other step but `act` goes back to the canvas)
    Xp,
    /// today's challenges' card (S17-T24), drawn as a picture, not the canvas (any other step
    /// but `act` goes back to the canvas)
    Challenges,
    /// a drawing prompt's card and its score (S17-T21), drawn as a picture, not the canvas
    /// (any other step but `act` goes back to the canvas)
    Prompt,
    /// the Badges window (S17-T25), drawn as a picture, not the canvas (any other step but
    /// `act` goes back to the canvas)
    Badges,
    /// a sample tall page cut into webtoon strips (S19-T17), not the canvas (any other step
    /// but `act` goes back to the canvas)
    Webtoon,
    /// a sample printed page with its crop marks (S19-T16), not the canvas (any other step
    /// but `act` goes back to the canvas)
    Print,
    /// the open cut's frame through its camera, shaken (S23-T25), not the whole canvas
    /// (any other step but `act`, `frame` and `wait` goes back to the canvas)
    Camera,
    /// the shot board (S23-T20) drawn as a picture, not the canvas (any other step but
    /// `act` goes back to the canvas)
    Shots,
    /// the colour script (S23-T30) drawn as a picture, not the canvas (any other step but
    /// `act` goes back to the canvas)
    Script,
    /// the pose test shown (S23-T26): 0 every frame, 1 keys and breakdowns, 2 keys
    Poses(usize),
    /// the picture shown at a playback quality (S23-T27): 0 full, 1 half, 2 quarter
    Quality(usize),
    NewLayer,
    LineLayer,
    Type(String),
    Wait(u32),
    /// the active layer's blend mode (its name), clip, alpha lock or eye, as the
    /// Layer tab sets them
    Layer(String, String),
    /// the Adjust panel's setting (hue, saturation, brightness, contrast, blur, filter
    /// <id>, kind <n>, a <n>: the filter's first number), once it's open
    Adjust(String, String),
    /// how the picture shows, as the canvas menu's views: `grey`, `colour` (grey off), or a
    /// colour-blindness preview by its id (`normal`, `deuteranopia`, …)
    Look(String),
}

/// A demo: its canvas, its steps, and whether it changes pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Demo {
    pub w: u32,
    pub h: u32,
    pub steps: Vec<Step>,
    pub still: bool,
}

/// A pause after each instant step, so the eye can follow.
const BEAT: u32 = 250;
/// The pause before it starts again.
const AGAIN: u32 = 1400;

fn point(s: &str) -> Result<(f32, f32), String> {
    let (x, y) = s.split_once(',').ok_or(format!("{s}: not x,y"))?;
    Ok((
        x.trim().parse().map_err(|_| format!("{s}: not a number"))?,
        y.trim().parse().map_err(|_| format!("{s}: not a number"))?,
    ))
}

fn tool_named(name: &str) -> Option<Tool> {
    crate::shell::tools::ALL_TOOLS.into_iter().find(|t| {
        crate::shell::tools::tool_info(*t)
            .0
            .eq_ignore_ascii_case(name)
    })
}

/// Reads the demos file.
pub fn parse(text: &str) -> Result<BTreeMap<String, Demo>, String> {
    let mut out = BTreeMap::new();
    let mut cur: Option<(String, Demo)> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |e: String| format!("demos.txt line {}: {e}", n + 1);
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        if word == "demo" {
            if cur.is_some() {
                return Err(at("a demo inside a demo (no end)".into()));
            }
            cur = Some((
                rest.to_string(),
                Demo {
                    w: 360,
                    h: 220,
                    steps: Vec::new(),
                    still: false,
                },
            ));
            continue;
        }
        let Some((id, d)) = cur.as_mut() else {
            return Err(at(format!("{word} outside a demo")));
        };
        let nums = |s: &str| -> Result<Vec<(f32, f32)>, String> {
            s.split_whitespace().map(point).collect()
        };
        let step = match word {
            "end" => {
                let Some((id, d)) = cur.take() else {
                    return Err(at("end with no demo begun".into()));
                };
                if out.insert(id.clone(), d).is_some() {
                    return Err(at(format!("{id} twice")));
                }
                continue;
            }
            "canvas" => {
                let v: Vec<u32> = rest
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                let [w, h] = v[..] else {
                    return Err(at("canvas W H".into()));
                };
                (d.w, d.h) = (w.clamp(64, 1024), h.clamp(64, 1024));
                continue;
            }
            "still" => {
                d.still = true;
                continue;
            }
            "run" => {
                let v: Vec<u32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
                let (a, b) = match v[..] {
                    [a, b] if a >= 1 && a <= b && b <= 600 => (a, b),
                    _ => return Err(at("run <first> <last> (from 1)".into())),
                };
                d.steps.extend((a..=b).map(Step::Run));
                continue;
            }
            "tool" => Step::Tool(tool_named(rest).ok_or_else(|| at(format!("no tool {rest}")))?),
            "workspace" => Step::Workspace(
                crate::state::Workspace::ALL
                    .into_iter()
                    .find(|w| w.name().eq_ignore_ascii_case(rest))
                    .ok_or_else(|| at(format!("no workspace {rest}")))?,
            ),
            "brush" => Step::Brush(rest.to_string()),
            "colour" => {
                let c = crate::shell::engine::files::load::hex_colour(rest)
                    .ok_or_else(|| at(format!("{rest}: not #rrggbb")))?;
                Step::Colour([c[0], c[1], c[2]])
            }
            "size" => Step::Size(rest.parse().map_err(|_| at("size <px>".into()))?),
            "say" => Step::Say(rest.to_string()),
            "steady" => Step::Steady(
                rest.trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (0.0..=100.0).contains(v))
                    .map(|v| v / 100.0)
                    .ok_or_else(|| at("steady <0–100>".into()))?,
            ),
            "preview" => Step::Preview(match rest.trim() {
                "on" => true,
                "off" => false,
                _ => return Err(at("preview on|off".into())),
            }),
            "stroke" | "line" | "snap" => {
                let (ms, pts) = rest
                    .split_once(' ')
                    .ok_or_else(|| at("ms and points".into()))?;
                let pts = nums(pts).map_err(at)?;
                if pts.len() < 2 {
                    return Err(at("two points at least".into()));
                }
                Step::Drag {
                    ms: ms.parse().map_err(|_| at("ms".into()))?,
                    pts,
                    smooth: word == "stroke",
                    snap: word == "snap",
                }
            }
            "click" | "altclick" | "shiftclick" => Step::Click {
                at: point(rest).map_err(at)?,
                alt: word == "altclick",
                shift: word == "shiftclick",
            },
            "act" => Step::Act(rest.to_string()),
            "board" => Step::Board,
            "paper" => {
                let mut it = rest.split_whitespace();
                let n = it
                    .next()
                    .and_then(|x| x.parse().ok())
                    .ok_or_else(|| at("paper <shot> raw|clean".into()))?;
                Step::Paper(n, it.next() == Some("clean"))
            }
            "scene" => Step::Scene(
                rest.trim()
                    .parse()
                    .map_err(|_| at("scene <frame from 1>".into()))?,
            ),
            "sheet" => Step::Sheet,
            "sprite" => Step::Sprite(
                rest.trim()
                    .parse()
                    .map_err(|_| at("sprite <frame from 1>".into()))?,
            ),
            "engine" => Step::Engine(
                (!rest.trim().is_empty() && rest.trim() != "none")
                    .then(|| rest.trim().to_string())
                    .filter(|e| brush::engines::Engine::parse(e).is_some())
                    .or_else(|| (rest.trim() == "none").then(String::new))
                    .ok_or_else(|| at("engine <spec>|none".into()))?,
            ),
            "mix" => Step::Mix,
            "hours" => Step::Hours,
            "xp" => Step::Xp,
            "challenges" => Step::Challenges,
            "prompt" => Step::Prompt,
            "badges" => Step::Badges,
            "webtoon" => Step::Webtoon,
            "print" => Step::Print,
            "gradient" => {
                let mut words = rest.split_whitespace();
                let shape = words
                    .next()
                    .and_then(brush::gradient::Shape::from_id)
                    .ok_or_else(|| at("gradient <shape> #hex@at…".into()))?;
                let mut stops = Vec::new();
                for w in words {
                    let (h, a) = w
                        .split_once('@')
                        .ok_or_else(|| at(format!("gradient stop {w}?")))?;
                    let c = crate::shell::engine::files::load::hex_colour(h)
                        .ok_or_else(|| at(format!("colour {h}?")))?;
                    stops.push(brush::gradient::ColourStop {
                        at: a.parse().map_err(|_| at(format!("where {a}?")))?,
                        colour: [c[0], c[1], c[2]],
                        mid: 0.5,
                    });
                }
                Step::Gradient(
                    shape,
                    (!stops.is_empty()).then(|| Box::new(brush::gradient::Ramp::new(&stops, &[]))),
                )
            }
            "undo" => Step::Undo,
            "frame" => Step::Frame(
                rest.parse::<u32>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| at("frame <n> (from 1)".into()))?,
            ),
            "newlayer" => Step::NewLayer,
            "camera" => Step::Camera,
            "shots" => Step::Shots,
            "script" => Step::Script,
            "poses" => Step::Poses(
                rest.parse::<usize>()
                    .ok()
                    .filter(|n| *n <= 2)
                    .ok_or_else(|| at("poses 0|1|2".into()))?,
            ),
            "quality" => Step::Quality(
                rest.parse::<usize>()
                    .ok()
                    .filter(|n| *n <= 2)
                    .ok_or_else(|| at("quality 0|1|2".into()))?,
            ),
            "linelayer" => Step::LineLayer,
            "type" => Step::Type(rest.to_string()),
            "look" => {
                if !(rest == "grey"
                    || rest == "colour"
                    || colour::vision::Vision::from_id(rest).is_some())
                {
                    return Err(at(format!("look grey|colour|<vision>: {rest}")));
                }
                Step::Look(rest.to_string())
            }
            "wait" => Step::Wait(rest.parse().map_err(|_| at("wait <ms>".into()))?),
            "layer" | "adjust" => {
                let (k, v) = rest.split_once(' ').unwrap_or((rest, ""));
                let ok = match word {
                    "layer" => ["blend", "clip", "alphalock", "hide", "active"].contains(&k),
                    _ => [
                        "hue",
                        "saturation",
                        "brightness",
                        "contrast",
                        "blur",
                        "filter",
                        "kind",
                        "balance-range",
                        "balance",
                        "balance-blue",
                        "paint",
                        "a",
                    ]
                    .contains(&k),
                };
                if !ok {
                    return Err(at(format!("{word} {k}?")));
                }
                if word == "layer" {
                    Step::Layer(k.into(), v.trim().into())
                } else {
                    Step::Adjust(k.into(), v.trim().into())
                }
            }
            w => return Err(at(format!("unknown step {w}"))),
        };
        if id.is_empty() {
            return Err(at("a demo needs a name".into()));
        }
        d.steps.push(step);
    }
    if let Some((id, _)) = cur {
        return Err(format!("demos.txt: {id} has no end"));
    }
    Ok(out)
}

/// The built-in demos.
// (the demos are built in, and checked by the tests: they always read)
#[allow(clippy::expect_used)]
pub fn demos() -> &'static BTreeMap<String, Demo> {
    static D: OnceLock<BTreeMap<String, Demo>> = OnceLock::new();
    D.get_or_init(|| parse(include_str!("../../help/demos.txt")).expect("the demos read"))
}

/// How long a step takes (ms).
fn length(s: &Step) -> u32 {
    match s {
        Step::Drag { ms, .. } => *ms,
        Step::Wait(ms) => *ms,
        Step::Run(_) => 42,
        Step::Click { .. } => BEAT + 150,
        // (setting up shows nothing: no wait, so the picture starts moving at once)
        Step::Say(_)
        | Step::Tool(_)
        | Step::Gradient(..)
        | Step::Colour(_)
        | Step::Size(_)
        | Step::Steady(_)
        | Step::Preview(_)
        | Step::Brush(_)
        | Step::Workspace(_) => 0,
        _ => BEAT,
    }
}

/// Where a drag is at `t` (0–1) along its points, and the pen's pressure there.
fn along(pts: &[(f32, f32)], smooth: bool, t: f32) -> (f32, f32, f32) {
    let n = pts.len() - 1;
    let f = (t.clamp(0.0, 1.0) * n as f32).min(n as f32 - 1e-4);
    let i = f.floor() as usize;
    let u = f - i as f32;
    let p = |k: isize| pts[(k.clamp(0, n as isize)) as usize];
    let (a, b, c, d) = (
        p(i as isize - 1),
        p(i as isize),
        p(i as isize + 1),
        p(i as isize + 2),
    );
    let (x, y) = if smooth {
        // Catmull-Rom through the points
        let cr = |a: f32, b: f32, c: f32, d: f32| {
            0.5 * (2.0 * b
                + (c - a) * u
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * u * u
                + (3.0 * b - a - 3.0 * c + d) * u * u * u)
        };
        (cr(a.0, b.0, c.0, d.0), cr(a.1, b.1, c.1, d.1))
    } else {
        (b.0 + (c.0 - b.0) * u, b.1 + (c.1 - b.1) * u)
    };
    let pressure = if smooth {
        0.35 + 0.6 * (t * std::f32::consts::PI).sin()
    } else {
        0.9
    };
    (x, y, pressure)
}

/// A demo playing: its own engine and state, where it is in its steps.
pub struct Run {
    pub id: String,
    demo: Demo,
    e: Engine,
    s: State,
    /// the step being played, and when it started (ms into the run)
    at: usize,
    step_t: u32,
    began: Instant,
    /// how far into the current drag it's sent (samples)
    sent: u32,
    /// the current step's instant effect is done
    fired: bool,
    /// ms into the run
    pub t: u32,
    /// where the pointer is (canvas px) and whether it's pressed
    pub pointer: Option<(f32, f32, bool)>,
    pub caption: String,
    /// the picture (straight RGBA8, over white) and a stamp that changes with it
    pub picture: Arc<Vec<u8>>,
    pub stamp: u64,
    changed: bool,
    /// the run's ended (a still frame: reduce motion)
    pub ended: bool,
    /// showing this frame of the whole scene (`scene n`), not the canvas
    scene: Option<u32>,
    /// showing a sample paper animation's shot (`paper n raw|clean`), not the canvas
    paper: Option<(u32, bool)>,
    /// showing the storyboard's page (`board`), not the canvas
    board: bool,
    /// showing the printed timesheet (`sheet`), not the canvas
    sheet: bool,
    /// showing a sample Aseprite sprite's frame (`sprite n`), not the canvas
    sprite: Option<u32>,
    /// showing the sounds' lanes (`mix`), not the canvas
    mix: bool,
    /// showing Drawing time's card (`hours`), not the canvas
    hours: bool,
    /// showing the level bar (`xp`), not the canvas
    xp: bool,
    /// showing today's challenges (`challenges`), not the canvas
    challenges: bool,
    /// showing a drawing prompt (`prompt`), not the canvas
    prompt: bool,
    /// showing the badges (`badges`), not the canvas
    badges: bool,
    /// showing webtoon strips (`webtoon`), not the canvas
    webtoon: bool,
    /// showing a printed page (`print`), not the canvas
    print: bool,
    /// showing the frame through the cut's camera (`camera`)
    camera: bool,
    /// showing the shot board (`shots`)
    shots: bool,
    script: bool,
    /// the picture shrunk this many times and grown back (`quality`)
    shrink: u32,
}

/// Frame `i` of the open scene as an export makes it: each picture over white, the
/// transition's blend, shape, darkening or white on it (the whole canvas, no camera).
fn scene_picture(e: &mut Engine, s: &State, i: u32) -> Option<Vec<u8>> {
    use crate::shell::engine::export::worker;
    use crate::shell::engine::frames::{self, cuts};
    let cs = cuts::scene_cuts(s, s.cuts.scene);
    let out = cuts::out_frames(&cs, &|a, b| cuts::transition_of(s, a, b), s.fps.max(1));
    let o = *out.get(i as usize)?;
    let mut render = |src: cuts::Source| {
        let pairs = cuts::pairs_at(s, src);
        let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
        frames::load_drawings(e, &ds);
        let mut px = e.painter.render_frame(&pairs, 1, &[]);
        for p in px.chunks_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
        px
    };
    let mut px = render(o.src);
    if let Some((src, a)) = o.over {
        let b = render(src);
        match o.shape {
            Some(sh) => worker::blend_shape(&mut px, &b, (s.view.doc_w, s.view.doc_h), sh, a),
            None => worker::blend(&mut px, &b, a),
        }
    }
    worker::effects(&mut px, o.dim, o.white);
    Some(px)
}

/// A part of the open cut's printed timesheet, `w` × `h`: its top rows, from the dialogue column's end
/// column across the layers' columns, large enough to read.
fn sheet_picture(s: &State, w: u32, h: u32) -> Vec<u8> {
    use crate::shell::engine::timesheet;
    let svg = timesheet::page_svg(&timesheet::sheet_of(s, false), 0);
    // (4 px a millimetre: the page 840 × 1188; from 70 mm across and 31 mm down)
    let k = 4.0f32;
    let (pw, ph) = ((210.0 * k) as u32, (297.0 * k) as u32);
    let Some(px) = drills::render::rasterize(&svg, pw, ph) else {
        return Vec::new();
    };
    let (x0, y0) = ((70.0 * k) as u32, (31.0 * k) as u32);
    let mut out = vec![255u8; (w * h * 4) as usize];
    for y in 0..h.min(ph - y0) {
        let from = (((y0 + y) * pw + x0) * 4) as usize;
        let n = (w.min(pw - x0) * 4) as usize;
        let to = (y * w * 4) as usize;
        out[to..to + n].copy_from_slice(&px[from..from + n]);
    }
    out
}

/// The storyboard's first page (landscape, three a page) fitted across `w` × `h`, its top.
/// The open cut's frame as an export makes it: through its camera on this frame (shaken),
/// `w` × `h`.
fn camera_picture(e: &mut Engine, s: &State, w: u32, h: u32) -> Vec<u8> {
    use crate::shell::engine::export::worker;
    use crate::shell::engine::frames::{self, cuts};
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    let pairs = cuts::pairs_at(s, (si, ci, s.frame));
    let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
    frames::load_drawings(e, &ds);
    let cam = cuts::camera_at(s, si, ci, s.frame);
    let c = [cam.x, cam.y, cam.w, cam.h];
    let k = worker::frame_shrink(c, (w, h));
    let src = e.painter.render_frame(&pairs, k, &[]);
    let size = e.painter.frame_size(k);
    // (finished as the cut says, S9-T04)
    let fin = crate::shell::engine::finish::finish_of(s, (si, ci)).cloned();
    let src = match &fin {
        Some(f) => {
            let p = &e.painter;
            let roles = crate::shell::engine::finish::Roles::of(
                p.layers().iter().map(|l| (l.id, l.id)),
                &s.roles,
            );
            crate::shell::engine::finish::canvas_stage(src, size, k, f, &roles, false, &|hidden| {
                p.render_frame_alpha(&pairs, k, hidden)
            })
        }
        None => src,
    };
    let mut out = worker::framed_frame(&src, size, k, c, (w, h), false);
    if let Some(f) = &fin {
        crate::shell::engine::finish::frame_stage(
            &mut out,
            (w, h),
            f,
            w as f32 / cam.w.max(1.0) as f32,
            s.frame,
        );
    }
    out
}

fn board_picture(e: &mut Engine, s: &State, w: u32, h: u32) -> Vec<u8> {
    use crate::shell::engine::board;
    let ps = board::panels(s);
    let (bg, over) = board::page_svg("", &ps, s.fps.max(1), false, false, 0, 1);
    // (the page drawn so 140 mm fill `w`: the first panel and a half, readable)
    let k = w as f64 / 140.0;
    let (pw_all, ph) = ((297.0 * k).round() as u32, (210.0 * k).round() as u32);
    let Some(mut px) = drills::render::rasterize(&bg, pw_all, ph) else {
        return Vec::new();
    };
    for (kk, (pb, _)) in board::panel_boxes(false, false)
        .iter()
        .enumerate()
        .take(ps.len())
    {
        let p = &ps[kk];
        let fit = (pb[2] / p.aspect).min(pb[3]);
        let (iw, ih) = (fit * p.aspect, fit);
        let x0 = ((pb[0] + (pb[2] - iw) / 2.0) * k).round() as u32;
        let y0 = ((pb[1] + (pb[3] - ih) / 2.0) * k).round() as u32;
        let (pw, phh) = (((iw * k) as u32).max(1), ((ih * k) as u32).max(1));
        let pic = board::picture(e, s, p.cut, (pw, phh));
        for y in 0..phh.min(ph.saturating_sub(y0)) {
            let n = (pw.min(pw_all.saturating_sub(x0)) * 4) as usize;
            let to = (((y0 + y) * pw_all + x0) * 4) as usize;
            px[to..to + n].copy_from_slice(&pic[(y * pw * 4) as usize..(y * pw * 4) as usize + n]);
        }
    }
    if let Some(top) = drills::render::rasterize(&over, pw_all, ph) {
        for (d, o) in px.chunks_mut(4).zip(top.chunks(4)) {
            let a = o[3] as u32;
            for (c, oc) in d[..3].iter_mut().zip(&o[..3]) {
                *c = ((*oc as u32 * a + *c as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
    // (from 8 mm across and 20 mm down)
    let (x0, y0) = (
        (8.0 * k) as u32,
        ((20.0 * k) as u32).min(ph.saturating_sub(h)),
    );
    let mut out = vec![255u8; (w * h * 4) as usize];
    for y in 0..h.min(ph - y0) {
        let from = (((y0 + y) * pw_all + x0) * 4) as usize;
        let n = (w.min(pw_all - x0) * 4) as usize;
        out[(y * w * 4) as usize..(y * w * 4) as usize + n].copy_from_slice(&px[from..from + n]);
    }
    out
}

/// A sample paper animation's shot `n` (a ball going across), `w` × `h`: as photographed,
/// or lined up by its pegs to the first shot and cleaned (over white).
/// The sample Aseprite sprite's frame `n` (from 0) as the app opens it, each of its pixels
/// a square, in the middle of a paper-white `w × h`.
fn sprite_picture(n: u32, w: u32, h: u32) -> Vec<u8> {
    use std::sync::OnceLock;
    static SPRITE: OnceLock<Option<krayumi_export::aseprite_read::ReadAseprite>> = OnceLock::new();
    let mut out: Vec<u8> = [255u8, 255, 255, 255]
        .iter()
        .copied()
        .cycle()
        .take((w * h * 4) as usize)
        .collect();
    let Some(r) = SPRITE
        .get_or_init(|| {
            krayumi_export::aseprite_read::read_aseprite(
                &krayumi_export::aseprite_read::demo_sprite(),
            )
            .ok()
        })
        .as_ref()
    else {
        return out;
    };
    let pic = r.flattened((n as usize).min(r.durations.len().saturating_sub(1)));
    let k = (w.min(h) / r.width.max(r.height)).max(1);
    let (ox, oy) = (
        (w.saturating_sub(r.width * k)) / 2,
        (h.saturating_sub(r.height * k)) / 2,
    );
    for y in 0..h.min(r.height * k) {
        for x in 0..w.min(r.width * k) {
            let s = (((y / k) * r.width + x / k) * 4) as usize;
            let a = pic[s + 3] as u32;
            let d = (((oy + y) * w + ox + x) * 4) as usize;
            for c in 0..3 {
                out[d + c] = ((pic[s + c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            }
        }
    }
    out
}

fn paper_picture(n: u32, clean: bool, w: u32, h: u32) -> Vec<u8> {
    use crate::shell::engine::paper;
    let shot = |i: u32| {
        let a = ((i * 37 % 11) as f32 - 5.0) * 0.5;
        let sh = (((i * 13) % 9) as f32 - 4.0) * 3.0;
        let ball = (
            70.0 + i as f32 * 22.0,
            110.0 - (i as f32 * 0.7).sin() * 30.0,
        );
        paper::sample_sheet(w, h, ball, a, (sh, -sh * 0.6), i + 1)
    };
    let p = shot(n);
    if !clean {
        return p
            .rgb
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect();
    }
    let reference = shot(0);
    let o = paper::PaperOpts {
        drop: 1,
        dirt: 4,
        ..Default::default()
    };
    let (Some(r), Some(here)) = (paper::find_pegs(&reference), paper::find_pegs_sized(&p)) else {
        return vec![255; (w * h * 4) as usize];
    };
    let mine: Vec<(f32, f32)> = here.iter().map(|(x, y, _)| (*x, *y)).collect();
    let t = paper::similarity(&mine, &r);
    let px = paper::clean_pegged(&p, t, &here, (w, h), (w, h), &o);
    px.chunks(4)
        .flat_map(|c| {
            let a = c[3] as u32;
            let f = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
            [f(c[0]), f(c[1]), f(c[2]), 255]
        })
        .collect()
}

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "demo::Run({}, {} ms)", self.id, self.t)
    }
}

impl Run {
    pub fn new(id: &str, demo: &Demo) -> Run {
        let mut s = State::demo();
        // (a blank project: none of the sample animation)
        s.sheet.demo = false;
        s.workspace = crate::state::Workspace::Draw;
        s.frame = 0;
        s.onion = false;
        s.view.doc_w = demo.w;
        s.view.doc_h = demo.h;
        s.brush_id = "deevad-liner".into();
        s.set_brush_px(6.0);
        s.colour = [0.09, 0.09, 0.1, 1.0];
        // (a preview's strokes aren't your drawing time)
        s.settings.drawing_time = false;
        let mut e = Engine::new(demo.w, demo.h);
        // (recording: a made-up voice, never the computer's microphone)
        e.recorder = Some(krayumi_sound::record::Recorder::sample_voice());
        crate::shell::engine::perform::pretend(&mut e);
        e.tools.typesetter = Some(crate::shell::engine::tools::text::Typesetter::own_font_only());
        e.heal_inline = true;
        let mut r = Run {
            id: id.to_string(),
            demo: demo.clone(),
            e,
            s,
            at: 0,
            step_t: 0,
            began: Instant::now(),
            sent: 0,
            fired: false,
            t: 0,
            pointer: None,
            caption: String::new(),
            scene: None,
            sheet: false,
            sprite: None,
            mix: false,
            hours: false,
            xp: false,
            challenges: false,
            prompt: false,
            badges: false,
            webtoon: false,
            print: false,
            camera: false,
            shots: false,
            script: false,
            shrink: 1,
            board: false,
            paper: None,
            picture: Arc::new(Vec::new()),
            stamp: 1,
            changed: true,
            ended: false,
        };
        // (the engine and the timeline settle, as the window's first passes do)
        for _ in 0..3 {
            r.frame();
        }
        r.draw();
        r
    }

    /// What the window does each pass: the actions asked for, the engine's tick.
    fn frame(&mut self) {
        for a in std::mem::take(&mut self.s.actions) {
            self.e.apply(&mut self.s, &a);
        }
        self.e.tick(&mut self.s, Instant::now());
        let _ = self.e.picture(&self.s);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.demo.w, self.demo.h)
    }

    fn sample(&self, x: f32, y: f32, pressure: f32) -> Sample {
        Sample {
            x,
            y,
            pressure,
            tilt: (0.0, 0.0),
            ms: self.t,
        }
    }

    fn act(&mut self, a: Action) {
        self.e.apply(&mut self.s, &a);
        self.changed = true;
    }

    /// Plays on to `t` ms into the run. Starts again after its last step and a pause
    /// (unless `once`: it stays at its end).
    pub fn advance_to(&mut self, t: u32, once: bool) {
        while self.t < t {
            // (in steps of a frame or so, so drags send their samples along the way)
            let next = (self.t + 16).min(t);
            self.t = next;
            self.play();
            // (a character performed live: on the preview's own clock)
            if self.s.perform.as_ref().is_some_and(|u| u.live) {
                let now = self.began + std::time::Duration::from_millis(self.t as u64);
                self.changed |= crate::shell::engine::perform::tick(&mut self.e, &mut self.s, now);
            }
            self.frame();
            if self.at >= self.demo.steps.len() {
                if once {
                    self.ended = true;
                    self.draw();
                    return;
                }
                if self.t >= self.step_t + AGAIN {
                    *self = Run::new(&self.id.clone(), &self.demo.clone());
                    return;
                }
            }
        }
        self.draw();
    }

    /// Carries out what's due at `self.t`.
    fn play(&mut self) {
        while let Some(step) = self.demo.steps.get(self.at).cloned() {
            let into = self.t.saturating_sub(self.step_t);
            match &step {
                Step::Drag {
                    ms,
                    pts,
                    smooth,
                    snap,
                } => {
                    // the samples due: one per 8 ms
                    let total = (*ms / 8).max(2);
                    let due = ((into as f32 / (*ms).max(1) as f32) * total as f32).min(total as f32)
                        as u32;
                    while self.sent <= due.min(total) {
                        let k = self.sent as f32 / total as f32;
                        let (x, y, p) = along(pts, *smooth, k);
                        let phase = match self.sent {
                            0 => Phase::Down,
                            n if n == total => Phase::Up,
                            _ => Phase::Move,
                        };
                        // (held still at the end: as long as QuickShape waits, then lifted)
                        if phase == Phase::Up && *snap {
                            self.e.tick(
                                &mut self.s,
                                Instant::now() + std::time::Duration::from_millis(700),
                            );
                        }
                        let smp = self.sample(x, y, p);
                        self.e.pointer(&mut self.s, phase, smp);
                        self.pointer = Some((x, y, phase != Phase::Up));
                        self.changed = true;
                        self.sent += 1;
                    }
                    if self.sent <= total {
                        return;
                    }
                    self.e.painter.flush();
                }
                _ if !self.fired => {
                    self.step_once(&step);
                    self.fired = true;
                }
                _ => {}
            }
            if into < length(&step) {
                return;
            }
            self.at += 1;
            self.step_t += length(&step);
            self.sent = 0;
            self.fired = false;
        }
    }

    /// An instant step's effect (once, as it starts).
    fn step_once(&mut self, step: &Step) {
        if !matches!(step, Step::Paper(..) | Step::Wait(_) | Step::Say(_)) {
            self.paper = None;
        }
        if !matches!(step, Step::Sprite(_) | Step::Wait(_) | Step::Say(_)) {
            self.sprite = None;
        }
        if !matches!(step, Step::Board | Step::Wait(_) | Step::Say(_)) {
            self.board = false;
        }
        if !matches!(step, Step::Scene(_) | Step::Wait(_) | Step::Say(_)) {
            self.scene = None;
        }
        if !matches!(step, Step::Sheet | Step::Wait(_) | Step::Say(_)) {
            self.sheet = false;
        }
        if !matches!(
            step,
            Step::Mix | Step::Wait(_) | Step::Say(_) | Step::Act(_) | Step::Frame(_) | Step::Run(_)
        ) {
            self.mix = false;
        }
        if !matches!(
            step,
            Step::Hours | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.hours = false;
        }
        if !matches!(step, Step::Xp | Step::Wait(_) | Step::Say(_) | Step::Act(_)) {
            self.xp = false;
        }
        if !matches!(
            step,
            Step::Challenges | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.challenges = false;
        }
        if !matches!(
            step,
            Step::Prompt | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.prompt = false;
        }
        if !matches!(
            step,
            Step::Badges | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.badges = false;
        }
        if !matches!(
            step,
            Step::Webtoon | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.webtoon = false;
        }
        if !matches!(
            step,
            Step::Print | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.print = false;
        }
        if !matches!(
            step,
            Step::Camera
                | Step::Wait(_)
                | Step::Say(_)
                | Step::Act(_)
                | Step::Frame(_)
                | Step::Run(_)
        ) {
            self.camera = false;
        }
        if !matches!(
            step,
            Step::Shots | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.shots = false;
        }
        if !matches!(
            step,
            Step::Script | Step::Wait(_) | Step::Say(_) | Step::Act(_)
        ) {
            self.script = false;
        }
        match step {
            Step::Gradient(shape, ramp) => {
                self.s.tooling.gradient_shape = *shape;
                self.s.tooling.gradient_ramp = ramp.as_deref().copied();
            }
            Step::Tool(t) => self.s.tool = *t,
            Step::Workspace(w) => self.s.workspace = *w,
            Step::Brush(b) => self.s.brush_id = b.clone(),
            Step::Colour(c) => self.s.colour = [c[0], c[1], c[2], 1.0],
            Step::Size(px) => self.s.set_brush_px(*px),
            Step::Steady(v) => crate::shell::engine::brushes::set_smoothing(&mut self.s, *v),
            Step::Preview(on) => {
                let sm = &mut self.s.settings.smoothing;
                match self.s.tool {
                    Tool::Eraser => sm.eraser_preview = *on,
                    Tool::Smudge => sm.smudge_preview = *on,
                    _ => sm.brush_preview = *on,
                }
            }
            Step::Say(c) => self.caption = c.clone(),
            Step::Look(l) => {
                match l.as_str() {
                    "grey" => self.s.look.grey = true,
                    "colour" => self.s.look.grey = false,
                    v => {
                        if let Some(v) = colour::vision::Vision::from_id(v) {
                            self.s.look.vision = v;
                        }
                    }
                }
                self.changed = true;
            }
            Step::Click { at, alt, shift } => {
                (self.s.tooling.alt, self.s.tooling.shift) = (*alt, *shift);
                let down = self.sample(at.0, at.1, 0.9);
                self.e.pointer(&mut self.s, Phase::Down, down);
                self.e.pointer(&mut self.s, Phase::Up, down);
                (self.s.tooling.alt, self.s.tooling.shift) = (false, false);
                self.e.painter.flush();
                self.pointer = Some((at.0, at.1, true));
                self.changed = true;
            }
            Step::Act(a) => self.act(Action::Other(a.clone())),
            Step::Undo => self.act(Action::Undo),
            Step::Frame(n) | Step::Run(n) => self.act(Action::GoToFrame(n - 1)),
            Step::Board => {
                self.board = true;
                self.changed = true;
            }
            Step::Paper(n, clean) => {
                self.paper = Some((*n, *clean));
                self.changed = true;
            }
            Step::Scene(n) => {
                self.scene = Some(n.saturating_sub(1));
                self.changed = true;
            }
            Step::Sheet => {
                self.sheet = true;
                self.changed = true;
            }
            Step::Sprite(n) => {
                self.sprite = Some(n.saturating_sub(1));
                self.changed = true;
            }
            Step::Engine(e) => {
                self.s.tooling.engine_try = (!e.is_empty()).then(|| e.clone());
            }
            Step::Mix => {
                self.mix = true;
                self.changed = true;
            }
            Step::Hours => {
                self.hours = true;
                self.changed = true;
            }
            Step::Xp => {
                self.xp = true;
                self.changed = true;
            }
            Step::Challenges => {
                self.challenges = true;
                self.changed = true;
            }
            Step::Prompt => {
                self.prompt = true;
                self.changed = true;
            }
            Step::Badges => {
                self.badges = true;
                self.changed = true;
            }
            Step::Webtoon => {
                self.webtoon = true;
                self.changed = true;
            }
            Step::Print => {
                self.print = true;
                self.changed = true;
            }
            Step::Camera => {
                self.camera = true;
                self.changed = true;
            }
            Step::Shots => {
                self.shots = true;
                self.changed = true;
            }
            Step::Script => {
                self.script = true;
                self.changed = true;
            }
            Step::Poses(n) => {
                self.s.strips.play_poses = *n;
                self.s.strips.pose_demo = *n > 0;
                self.e.tick(&mut self.s, Instant::now());
                self.changed = true;
            }
            Step::Quality(n) => {
                self.shrink = crate::shell::engine::frames::fast::SHRINK[*n];
                self.changed = true;
            }
            Step::NewLayer => self.act(Action::NewLayer),
            Step::LineLayer => {
                self.act(Action::NewLayer);
                let l = self.e.painter.active_layer();
                self.e.painter.set_lines_silent(l, true);
            }
            Step::Type(text) => {
                if let Some(t) = self.s.tooling.text.as_mut() {
                    t.text = text.clone();
                }
                self.act(Action::Other("Text: changed".into()));
            }
            Step::Layer(k, v) => {
                let i = if k == "active" {
                    v.parse::<usize>().unwrap_or(0)
                } else {
                    self.s.active_layer
                };
                if let Some(l) = self.s.layers.get_mut(i) {
                    match k.as_str() {
                        "blend" => {
                            if let Some(b) = brush::Blend::ALL
                                .into_iter()
                                .find(|b| b.label().eq_ignore_ascii_case(v))
                            {
                                l.blend = b;
                            }
                        }
                        "clip" => l.clip = !l.clip,
                        "alphalock" => l.alpha_lock = !l.alpha_lock,
                        "hide" => l.visible = !l.visible,
                        _ => self.s.active_layer = i,
                    }
                }
                self.e.tick(&mut self.s, Instant::now());
                self.changed = true;
            }
            Step::Adjust(k, v) => {
                use crate::shell::engine::adjust::FILTERS;
                if let Some(a) = self.s.adjust.as_mut() {
                    let n: f32 = v.parse().unwrap_or(0.0);
                    match k.as_str() {
                        "hue" => a.hue = n,
                        "saturation" => a.saturation = n,
                        "brightness" => a.brightness = n,
                        "contrast" => a.contrast = n,
                        "blur" => a.blur = n,
                        "kind" => a.kind = n as usize,
                        // (colour balance: the range, and its red / blue sliders)
                        "balance-range" => a.balance_range = (n as usize).min(2),
                        "balance" => a.balance[a.balance_range.min(2)][0] = n,
                        "balance-blue" => a.balance[a.balance_range.min(2)][2] = n,
                        // (painted on with the brush)
                        "paint" => a.paint = n != 0.0,
                        "a" => a.fa[0] = n,
                        _ => {
                            if let Some(i) = FILTERS.iter().position(|f| f.0 == v) {
                                a.kind = crate::shell::engine::adjust::FILTER_KIND;
                                a.filter = i;
                            }
                        }
                    }
                }
                self.e.tick(&mut self.s, Instant::now());
                self.changed = true;
            }
            Step::Wait(_) | Step::Drag { .. } => {}
        }
    }

    /// The picture made again if anything changed: the drawing over white.
    fn draw(&mut self) {
        if !self.changed {
            return;
        }
        self.changed = false;
        self.e.painter.flush();
        let (w, h) = (self.demo.w, self.demo.h);
        // (the painter's own picture: a stroke shows as it's drawn, as on the canvas; a
        // frame rendered would leave out the stroke in progress until it ends)
        // (a sketchbook: its own view, the demo's size)
        let live = self.s.perform.as_ref().and_then(|u| u.shot.clone());
        let px = if let Some((_, lw, lh, px)) = live.filter(|x| (x.1, x.2) == (w, h)) {
            // (the character on its stage)
            debug_assert_eq!(px.len(), (lw * lh * 4) as usize);
            px.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| {
                    let a = p[3] as u32;
                    let on = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
                    [on(p[0]), on(p[1]), on(p[2]), 255]
                })
                .collect()
        } else if let Some((n, clean)) = self.paper {
            paper_picture(n, clean, w, h)
        } else if let Some(n) = self.sprite {
            sprite_picture(n, w, h)
        } else if self.board {
            board_picture(&mut self.e, &self.s, w, h)
        } else if let Some(i) = self.scene {
            scene_picture(&mut self.e, &self.s, i).unwrap_or_default()
        } else if self.sheet {
            sheet_picture(&self.s, w, h)
        } else if self.camera {
            camera_picture(&mut self.e, &self.s, w, h)
        } else if self.shots {
            let svg = crate::shell::engine::shots::board_svg(&self.s, w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.script {
            script_picture(&mut self.e, &mut self.s, w, h)
        } else if self.webtoon {
            let svg = crate::shell::engine::webtoon::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.print {
            let svg = crate::shell::engine::print::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.hours {
            let svg = crate::shell::engine::drawtime::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.xp {
            let svg = crate::shell::xp_ui::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.challenges {
            let svg = crate::shell::xp_ui::challenges_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.prompt {
            let svg = crate::shell::prompts_ui::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.badges {
            let svg = crate::shell::badges_ui::sample_svg(w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.mix {
            let svg = crate::shell::engine::sound::mixer::mix_svg(&self.s, w, h);
            drills::render::rasterize(&svg, w, h).unwrap_or_default()
        } else if self.e.sketch.is_some() {
            crate::shell::engine::sketch::redraw_next(&mut self.e);
            crate::shell::engine::sketch::picture(&mut self.e, &mut self.s, w, h)
                .map(<[u8]>::to_vec)
                .unwrap_or_default()
        } else {
            let mut px = self.e.painter.rgba().to_vec();
            // the reference video, as the canvas shows it (S23-T15)
            if let Some(v) = self.s.video_ref.as_ref().filter(|v| v.shown) {
                use crate::shell::engine::video_ref;
                let at = video_ref::scene_frame(&self.s);
                if let Some(j) = video_ref::frame_at(v, at, self.e.video.len())
                    .and_then(|i| self.e.video.jpeg(i))
                {
                    video_ref::composite(&mut px, (w, h), &j, v);
                }
            }
            px
        };
        let mut out = vec![255u8; (w * h * 4) as usize];
        if px.len() == out.len() {
            for (o, p) in out.chunks_mut(4).zip(px.chunks(4)) {
                let a = p[3] as u32;
                for c in 0..3 {
                    o[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
                }
            }
        }
        // (at a playback quality: shrunk and grown back, as playing fast shows it)
        if self.shrink > 1 {
            let k = self.shrink;
            let mut small = out.clone();
            for y in 0..h {
                for x in 0..w {
                    let (bx, by) = (x / k * k, y / k * k);
                    let mut acc = [0u32; 3];
                    let mut n = 0;
                    for yy in by..(by + k).min(h) {
                        for xx in bx..(bx + k).min(w) {
                            let o = ((yy * w + xx) * 4) as usize;
                            for c in 0..3 {
                                acc[c] += out[o + c] as u32;
                            }
                            n += 1;
                        }
                    }
                    let o = ((y * w + x) * 4) as usize;
                    for c in 0..3 {
                        small[o + c] = (acc[c] / n.max(1)) as u8;
                    }
                }
            }
            out = small;
        }
        // (how it shows, as the canvas's shader does: a colour-blindness preview, then grey)
        // (a steadied stroke trailing the pen: its stroke preview, as the canvas draws it)
        if let Some((a, b)) = self.e.steady_trail() {
            preview_line(&mut out, (w, h), a, b, self.s.colour);
        }
        self.s.look.vision.simulate_rgba8(&mut out);
        if self.s.look.grey {
            for o in out.chunks_mut(4) {
                let v = (0.2126 * o[0] as f32 + 0.7152 * o[1] as f32 + 0.0722 * o[2] as f32).round()
                    as u8;
                o[..3].fill(v);
            }
        }
        self.picture = Arc::new(out);
        self.stamp += 1;
    }
}

/// The stroke preview drawn into a demo's picture: a thin line, dark under the brush's
/// colour, from `a` to `b` (as `canvas::steady_preview_quads` on the canvas).
fn preview_line(out: &mut [u8], (w, h): (u32, u32), a: (f32, f32), b: (f32, f32), c: [f32; 4]) {
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    let n = l.ceil().max(1.0) as usize;
    let mut blend = |x: f32, y: f32, rgb: [f32; 3], al: f32| {
        let (xi, yi) = (x.round() as i64, y.round() as i64);
        if xi < 0 || yi < 0 || xi >= w as i64 || yi >= h as i64 {
            return;
        }
        let o = ((yi as u32 * w + xi as u32) * 4) as usize;
        for k in 0..3 {
            let v = out[o + k] as f32 / 255.0;
            out[o + k] = ((v + (rgb[k] - v) * al) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    };
    for k in 0..=n {
        let u = k as f32 / n as f32;
        let (x, y) = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            blend(x + dx, y + dy, [0.09, 0.09, 0.1], 0.2);
        }
        blend(x, y, [c[0], c[1], c[2]], 0.8);
    }
}

/// A demo playing in the Help card (shared, as the window's state is cloned), and whether
/// it was asked for (reduce motion's ▶: it plays, once).
#[derive(Clone, Default)]
pub struct Player(
    pub Option<std::rc::Rc<std::cell::RefCell<(Run, Instant)>>>,
    bool,
);

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("demo::Player")
    }
}

impl PartialEq for Player {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::rc::Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Player {
    /// Plays demo `id` (from the start if it's another), on to now; `still`: run to its end
    /// once and stay there (reduce motion).
    pub fn play(&mut self, id: &str, still: bool) -> Option<std::cell::RefMut<'_, (Run, Instant)>> {
        let demo = demos().get(id)?;
        let fresh = self.0.as_ref().is_none_or(|p| p.borrow().0.id != id);
        if fresh {
            // (another card's: still again)
            self.1 &= self.0.is_none();
            self.0 = Some(std::rc::Rc::new(std::cell::RefCell::new((
                Run::new(id, demo),
                Instant::now(),
            ))));
        }
        let mut g = self.0.as_ref()?.borrow_mut();
        if still && self.1 {
            if !g.0.ended {
                let t = g.1.elapsed().as_millis() as u32;
                g.0.advance_to(t, true);
            }
        } else if still {
            if !g.0.ended {
                g.0.advance_to(u32::MAX / 2, true);
            }
        } else {
            let t = g.1.elapsed().as_millis() as u32;
            if g.0.t > t {
                // (it started again: its clock too)
                g.1 = Instant::now() - std::time::Duration::from_millis(g.0.t as u64);
            }
            let t = g.1.elapsed().as_millis() as u32;
            g.0.advance_to(t, false);
            if g.0.t < 16 {
                g.1 = Instant::now();
            }
        }
        Some(g)
    }

    /// Plays it once more from the start (reduce motion's ▶).
    pub fn restart(&mut self) {
        self.0 = None;
        self.1 = true;
    }
}

/// The colour script (S23-T30) as a `w` × `h` picture: every picture made, the strip
/// fitted in, on paper.
fn script_picture(e: &mut Engine, s: &mut State, w: u32, h: u32) -> Vec<u8> {
    use crate::shell::engine::colour_script;
    colour_script::make_all(e, s);
    let (px, sw, sh) = colour_script::sheet(s);
    let Some(img) = image::RgbaImage::from_raw(sw, sh, px) else {
        return Vec::new();
    };
    let k = (w as f32 / sw as f32).min(h as f32 / sh as f32);
    let (fw, fh) = (
        ((sw as f32 * k) as u32).clamp(1, w),
        ((sh as f32 * k) as u32).clamp(1, h),
    );
    let small = image::imageops::resize(&img, fw, fh, image::imageops::FilterType::Triangle);
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([0xFB, 0xF8, 0xF3, 255]));
    image::imageops::overlay(
        &mut out,
        &small,
        ((w - fw) / 2) as i64,
        ((h - fh) / 2) as i64,
    );
    out.into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_read_and_mistakes_are_found() {
        let d = parse(
            "demo a\ncanvas 200 100\ntool Brush\nstroke 300 10,10 50,50 90,10\nwait 100\nend\n",
        )
        .unwrap();
        assert_eq!((d["a"].w, d["a"].h, d["a"].steps.len()), (200, 100, 3));
        assert!(
            parse("demo a\ntool Nope\nend")
                .unwrap_err()
                .contains("no tool")
        );
        assert!(
            parse("demo a\nstroke 100 1,1\nend")
                .unwrap_err()
                .contains("two points")
        );
        assert!(
            parse("demo a\nwiggle\nend")
                .unwrap_err()
                .contains("unknown")
        );
        assert!(parse("demo a\nwait 1").unwrap_err().contains("no end"));
        assert!(parse("tool Brush").unwrap_err().contains("outside"));
    }

    #[test]
    fn a_curve_goes_through_its_points() {
        let pts = [(0.0, 0.0), (100.0, 50.0), (200.0, 0.0)];
        let (x, y, _) = along(&pts, true, 0.5);
        assert!((x - 100.0).abs() < 1e-3 && (y - 50.0).abs() < 1e-3);
        let (x, _, p) = along(&pts, false, 1.0);
        assert!((x - 200.0).abs() < 0.1 && p > 0.8);
    }

    /// Reduce motion: a demo shows its end at once; its ▶ plays it, from the start.
    #[test]
    fn a_still_demo_plays_when_asked() {
        let (id, _) = demos().iter().find(|(_, d)| !d.still).unwrap();
        let mut p = Player::default();
        assert!(p.play(id, true).unwrap().0.ended);
        p.restart();
        assert!(!p.play(id, true).unwrap().0.ended, "it plays");
        let other = demos().keys().find(|k| *k != id).unwrap();
        assert!(
            p.play(other, true).unwrap().0.ended,
            "another card's is still"
        );
    }

    /// Every built-in demo plays to its end and changes its picture (but those marked
    /// still), and starts again.
    #[test]
    fn every_demo_plays_and_changes_the_picture() {
        let mut bad = Vec::new();
        for (id, d) in demos() {
            let mut r = Run::new(id, d);
            let blank = r.picture.clone();
            r.advance_to(60_000, true);
            if !r.ended {
                bad.push(format!("{id}: doesn't end"));
            }
            if !d.still && *r.picture == *blank {
                bad.push(format!("{id}: its picture doesn't change"));
            }
            let mut again = Run::new(id, d);
            let total: u32 = d.steps.iter().map(length).sum();
            again.advance_to(total + AGAIN + 100, false);
            if again.t >= total {
                bad.push(format!("{id}: doesn't start again"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn the_stroke_preview_leads_a_steadied_stroke_and_goes_when_it_ends() {
        let d = &demos()["stroke-preview"];
        let mut r = Run::new("stroke-preview", d);
        r.advance_to(1500, true);
        let ((tx, ty), (px, py)) = r.e.steady_trail().expect("the preview shows mid-stroke");
        assert!((px - tx).hypot(py - ty) > 20.0, "the line trails the pen");
        // (drawn: the pixel where the pen is takes the preview's blue)
        let o = ((py.round() as u32 * d.w + px.round() as u32) * 4) as usize;
        let at = &r.picture[o..o + 3];
        assert!(
            at[2] > at[0] + 40,
            "the preview is drawn at the pen: {at:?}"
        );
        // turned off, the same stroke shows none
        let mut off = d.clone();
        for st in &mut off.steps {
            if *st == Step::Preview(true) {
                *st = Step::Preview(false);
            }
        }
        let mut o = Run::new("stroke-preview", &off);
        o.advance_to(1500, true);
        assert!(o.e.steady_trail().is_none());
        r.advance_to(60_000, true);
        assert!(r.e.steady_trail().is_none(), "gone once the pen lifts");
    }

    /// Every demo's last frame in one picture (PP_SAVE=<folder>), to look over.
    #[test]
    #[ignore = "a picture to look at: PP_SAVE=<folder>"]
    fn demo_sheet() {
        let Ok(dir) = std::env::var("PP_SAVE") else {
            return;
        };
        // (PP_DEMO=<id>: that one only, at several moments, full size)
        if let Ok(only) = std::env::var("PP_DEMO") {
            let d = &demos()[&only];
            // (PP_MS=<ms>,<ms>…: those moments instead)
            let moments: Vec<u32> = std::env::var("PP_MS")
                .ok()
                .map(|v| v.split(',').filter_map(|m| m.trim().parse().ok()).collect())
                .unwrap_or_else(|| vec![1500, 3000, 4200, 60_000]);
            for ms in moments {
                let mut r = Run::new(&only, d);
                r.advance_to(ms, true);
                let img = image::RgbaImage::from_raw(d.w, d.h, r.picture.to_vec()).unwrap();
                img.save(format!("{dir}/demo-{only}-{ms}.png")).unwrap();
            }
            return;
        }
        let list: Vec<(&String, &Demo)> = demos().iter().collect();
        let (cw, ch) = (360u32, 220u32);
        let cols = 4u32;
        let rows = (list.len() as u32).div_ceil(cols);
        let mut sheet = image::RgbaImage::from_pixel(
            cols * (cw + 8),
            rows * (ch + 8),
            image::Rgba([120, 120, 120, 255]),
        );
        for (i, (id, d)) in list.iter().enumerate() {
            let mut r = Run::new(id, d);
            r.advance_to(60_000, true);
            let img = image::RgbaImage::from_raw(d.w, d.h, r.picture.to_vec()).unwrap();
            let img = image::imageops::resize(&img, cw, ch, image::imageops::FilterType::Triangle);
            let (x, y) = ((i as u32 % cols) * (cw + 8), (i as u32 / cols) * (ch + 8));
            image::imageops::overlay(&mut sheet, &img, x as i64, y as i64);
        }
        sheet.save(format!("{dir}/demo-sheet.png")).unwrap();
    }

    #[test]
    #[ignore = "debug"]
    fn demo_frames() {
        let (Ok(dir), Ok(id)) = (std::env::var("PP_SAVE"), std::env::var("DEMO")) else {
            return;
        };
        let d = &demos()[&id];
        let mut r = Run::new(&id, d);
        let mut t = 0;
        for (i, st) in d.steps.iter().enumerate() {
            t += length(st);
            r.advance_to(t, true);
            let img = image::RgbaImage::from_raw(d.w, d.h, r.picture.to_vec()).unwrap();
            img.save(format!("{dir}/{id}-{i}.png")).unwrap();
        }
    }
}
