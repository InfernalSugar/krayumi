//! The pose room in its own window (S22-T10): drag it to another monitor and pose there
//! while the drawing stays in the main window.
//!
//! The window runs on its own thread with its own graphics device, interface and a small
//! state of its own: it draws the pose room ([`super::mannequin_ui::build`]) and does every
//! action that only changes the pose itself ([`mannequin::act_pose`]). What needs the
//! drawing (Place as guide, Use as reference, gesture practice) goes to the main window,
//! which takes the pose first, does it, and sends back what changed on its side (the guide
//! layers, the practice). The two never edit the same things: the pose window owns the pose
//! and how it's seen; the main window the guides and the practice.

use std::sync::{Arc, Mutex};

use crate::shell::engine::mannequin::{self, Gesture, Mannequin, Spec};
use crate::state::{Action, State};

/// How the pose window ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Pop in (or its close button): the pose room goes back into the main window
    PopIn,
    /// Done: the mannequin's put away
    Done,
}

/// The main window's part of the mannequin (the pose window shows it, never changes it).
#[derive(Debug, Clone, PartialEq)]
struct MainPart {
    guides: Vec<(u32, Spec)>,
    guide: Option<u32>,
    placed: u32,
    gesture: Option<Gesture>,
    gesture_poses: u32,
    note: String,
    /// the light sources' lights
    lamps: Option<crate::shell::engine::mannequin::render::Lamps>,
}

impl MainPart {
    fn of(s: &State) -> MainPart {
        let m = &s.mannequin;
        MainPart {
            guides: m.guides.clone(),
            guide: m.guide,
            placed: m.placed,
            gesture: m.gesture.clone(),
            gesture_poses: m.gesture_poses,
            note: s.project.note.clone(),
            lamps: m.lamps.clone(),
        }
    }

    fn put(&self, s: &mut State) {
        let m = &mut s.mannequin;
        m.guides = self.guides.clone();
        m.guide = self.guide;
        m.placed = self.placed;
        m.gesture = self.gesture.clone();
        m.gesture_poses = self.gesture_poses;
        m.lamps = self.lamps.clone();
        s.project.note = self.note.clone();
    }
}

/// What the two windows pass each other.
#[derive(Default)]
struct Shared {
    /// the pose window's mannequin, newest
    from_window: Option<Mannequin>,
    /// actions for the main window
    actions: Vec<String>,
    /// the main window's part, newest
    from_main: Option<MainPart>,
    /// the pose window ended
    closed: Option<Closed>,
    /// the main window wants it closed
    close: bool,
    /// it couldn't open: why
    failed: Option<String>,
    /// wakes the pose window
    waker: Option<krayumi_window::Waker>,
}

/// The pose window, as the main window holds it.
pub struct PoseWindow {
    shared: Arc<Mutex<Shared>>,
    /// the main part last sent
    sent: Option<MainPart>,
}

/// The pose window's size when it opens (logical pixels).
const SIZE: (u32, u32) = (1280, 860);

impl PoseWindow {
    /// Opens the pose window on its own thread, posing `s`'s mannequin; `main` wakes the
    /// main window when the pose window has something for it.
    pub fn open(s: &State, main: krayumi_window::Waker) -> PoseWindow {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut start = s.mannequin.clone();
        start.open = true;
        start.popped = true;
        start.in_window = false;
        let part = MainPart::of(s);
        let (ui_scale, theme) = (s.settings.ui_scale, krayumi_ui::theme::current());
        let sh = shared.clone();
        let _ = std::thread::Builder::new()
            .name("pose window".into())
            .spawn(move || {
                let r = run(&sh, start, part, ui_scale, theme, &main);
                if let Ok(mut g) = sh.lock() {
                    if let Err(e) = r {
                        g.failed = Some(e.to_string());
                    }
                    g.closed.get_or_insert(Closed::PopIn);
                }
                main.wake();
            });
        PoseWindow { shared, sent: None }
    }

    /// Takes what the pose window sent (its pose, its actions) into `s`; sends it the main
    /// window's part when that changed. Whether anything came. Once the window has ended,
    /// [`PoseWindow::ended`] says how.
    pub fn sync(&mut self, s: &mut State) -> bool {
        let Ok(mut g) = self.shared.lock() else {
            return false;
        };
        let mut came = false;
        if let Some(m) = g.from_window.take() {
            take_window_part(&mut s.mannequin, m);
            came = true;
        }
        for a in g.actions.drain(..) {
            s.actions.push(Action::Other(a));
            came = true;
        }
        if let Some(why) = g.failed.take() {
            s.project.note = format!("The pose window couldn't open: {why}");
            came = true;
        }
        drop(g);
        self.send_main_part(s);
        came
    }

    /// Sends the main window's part of the mannequin when it changed since last sent.
    pub fn send_main_part(&mut self, s: &State) {
        let part = MainPart::of(s);
        if self.sent.as_ref() == Some(&part) {
            return;
        }
        if let Ok(mut g) = self.shared.lock() {
            g.from_main = Some(part.clone());
            if let Some(w) = &g.waker {
                w.wake();
            }
        }
        self.sent = Some(part);
    }

    /// How the window ended, if it has.
    pub fn ended(&self) -> Option<Closed> {
        self.shared.lock().ok().and_then(|g| g.closed)
    }

    /// Asks the pose window to close (the main window's Bring it back, or the app quitting).
    pub fn close(&self) {
        if let Ok(mut g) = self.shared.lock() {
            g.close = true;
            if let Some(w) = &g.waker {
                w.wake();
            }
        }
    }
}

impl Drop for PoseWindow {
    fn drop(&mut self) {
        self.close();
    }
}

/// The pose window's part of the mannequin taken into the main window's: the pose and how
/// it's seen, its undo, the figures, the tabs (the guides and the practice stay the main
/// window's).
fn take_window_part(m: &mut Mannequin, w: Mannequin) {
    let keep = (
        m.guides.clone(),
        m.guide,
        m.placed,
        m.gesture.clone(),
        m.gesture_poses,
    );
    let (open, in_window) = (m.open, m.in_window);
    *m = w;
    (m.guides, m.guide, m.placed, m.gesture, m.gesture_poses) = keep;
    m.open = open;
    m.in_window = in_window;
    m.popped = false;
    // (the main window's own picture is drawn again for its card)
    m.shown = None;
    m.drag = None;
    m.ring = None;
    m.ik_drag = None;
    m.held = None;
    m.panning = None;
}

/// The pose window's thread: its window, drawn when something changes, until it's closed.
fn run(
    shared: &Arc<Mutex<Shared>>,
    start: Mannequin,
    part: MainPart,
    ui_scale: f32,
    theme: krayumi_ui::theme::Theme,
    main: &krayumi_window::Waker,
) -> Result<(), Box<dyn std::error::Error>> {
    use krayumi_gpu::{Gpu, Renderer2d};
    use krayumi_ui::ui::{Rect, Ui};
    use krayumi_window::{InputEvent, PenPhase, PointerEvent, Window};

    super::mannequin_ui::mark_pose_window();
    let gpu = Gpu::new()?;
    let mut win = Window::open(
        &gpu,
        krayumi_window::Options {
            title: "Krayumi · Pose".into(),
            app_id: crate::paths::APP_ID.into(),
            size: SIZE,
            maximized: false,
        },
    )?;
    if let Ok(mut g) = shared.lock() {
        g.waker = Some(win.waker());
    }
    let mut r = Renderer2d::new(&gpu)?;
    let mut ui = Ui::new(win.scale() as f32 * ui_scale);
    ui.theme = theme;
    let mut s = State::demo();
    s.home.shown = false;
    s.mannequin = start;
    part.put(&mut s);
    let k = ui_scale.max(0.1) as f64;
    let mut dirty = true;
    let mut sent = s.mannequin.clone();
    loop {
        if !win.is_open() {
            break;
        }
        // the main window's word: close, or its part changed
        if let Ok(mut g) = shared.lock() {
            if g.close {
                break;
            }
            if let Some(p) = g.from_main.take() {
                p.put(&mut s);
                dirty = true;
            }
        }
        for ev in win.take_input() {
            dirty = true;
            match ev {
                InputEvent::Pointer(PointerEvent::Move { x, y, .. })
                | InputEvent::Pointer(PointerEvent::Enter { x, y }) => {
                    ui.pointer_moved((x / k) as f32, (y / k) as f32)
                }
                InputEvent::Pointer(PointerEvent::Leave) => ui.pointer_left(),
                InputEvent::Pointer(PointerEvent::Button {
                    button,
                    pressed,
                    x,
                    y,
                    ..
                }) => {
                    ui.pointer_moved((x / k) as f32, (y / k) as f32);
                    match button {
                        // (the right button: the pose room has no menus)
                        0x111 => {}
                        _ => ui.pointer_button(pressed),
                    }
                }
                InputEvent::Pointer(PointerEvent::Scroll { dy, .. }) => {
                    ui.scrolled((dy / k) as f32)
                }
                // a pen poses as the mouse does
                InputEvent::Pen(p) => {
                    let (x, y) = ((p.sample.x / k) as f32, (p.sample.y / k) as f32);
                    match p.phase {
                        PenPhase::Down => {
                            ui.pointer_moved(x, y);
                            ui.pointer_button(true);
                        }
                        PenPhase::Up => {
                            ui.pointer_moved(x, y);
                            ui.pointer_button(false);
                        }
                        _ => ui.pointer_moved(x, y),
                    }
                }
                InputEvent::Key(key) if key.pressed => {
                    // the pose's own undo and redo
                    let n = key.name.to_ascii_lowercase();
                    if key.mods.ctrl && !key.mods.alt && (n == "z" || n == "y") {
                        let redo = key.mods.shift || n == "y";
                        s.actions.push(Action::Other(
                            if redo {
                                mannequin::REDO_OP
                            } else {
                                mannequin::UNDO_OP
                            }
                            .into(),
                        ));
                        continue;
                    }
                    ui.key(krayumi_ui::ui::Key {
                        name: key.name.clone(),
                        text: key.text.clone(),
                        ctrl: key.mods.ctrl,
                        shift: key.mods.shift,
                        alt: key.mods.alt,
                    });
                }
                InputEvent::Mods(m) => ui.set_mods(krayumi_ui::ui::Held {
                    shift: m.shift,
                    ctrl: m.ctrl,
                    alt: m.alt,
                }),
                _ => {}
            }
        }
        if dirty && win.wants_frame() {
            let (lw, lh) = win.logical_size();
            let (w, h) = (lw as f32 / k as f32, lh as f32 / k as f32);
            let whole = Rect::new(0.0, 0.0, w, h);
            ui.pass(&mut r, w, h, |f| {
                super::mannequin_ui::build(f, whole, &mut s)
            });
            // its actions: the pose's here, the drawing's to the main window
            let mut out = Vec::new();
            for a in std::mem::take(&mut s.actions) {
                if let Action::Other(name) = a {
                    if mannequin::needs_drawing(&name) {
                        out.push(name);
                    } else {
                        mannequin::act_pose(&mut s, &name);
                    }
                }
            }
            // Pop in, or Done
            let ended = if !s.mannequin.open {
                Some(Closed::Done)
            } else if !s.mannequin.popped {
                Some(Closed::PopIn)
            } else {
                None
            };
            let changed = !same_window_part(&sent, &s.mannequin);
            if changed || !out.is_empty() || ended.is_some() {
                if let Ok(mut g) = shared.lock() {
                    if changed {
                        g.from_window = Some(s.mannequin.clone());
                    }
                    g.actions.extend(out);
                    if let Some(e) = ended {
                        g.closed = Some(e);
                    }
                }
                sent = s.mannequin.clone();
                main.wake();
            }
            if ended.is_some() {
                break;
            }
            let img = win.acquire(&gpu)?;
            r.draw(&gpu, img, ui.theme.paper, ui.shown())?;
            win.present()?;
            dirty = false;
        }
        // until something comes (input, the main window's word) or the interface wants
        // another pass (a tooltip, the picture sharp again after a drag)
        match ui.next_pass_at() {
            _ if dirty && !win.wants_frame() => {
                win.wait_until(krayumi_window::clock::now_ns() + 4_000_000)?;
            }
            Some(at) => {
                let ns = at
                    .saturating_duration_since(std::time::Instant::now())
                    .as_nanos() as u64;
                win.wait_until(krayumi_window::clock::now_ns() + ns)?;
                dirty = true;
            }
            None => win.wait()?,
        }
    }
    win.close();
    Ok(())
}

/// Whether the pose window's part changed (what the main window takes from it).
fn same_window_part(a: &Mannequin, b: &Mannequin) -> bool {
    a.spec == b.spec
        && a.picked == b.picked
        && a.tab == b.tab
        && a.past.len() == b.past.len()
        && a.undone.len() == b.undone.len()
        && a.mine == b.mine
        && a.figures == b.figures
        && (
            a.close_posed,
            a.ringed,
            a.reached,
            a.sided,
            a.hands_posed,
            a.faced,
        ) == (
            b.close_posed,
            b.ringed,
            b.reached,
            b.sided,
            b.hands_posed,
            b.faced,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_window_takes_the_pose_but_keeps_its_guides() {
        let mut main = State::demo();
        main.mannequin.open = true;
        main.mannequin.in_window = true;
        main.mannequin.guides = vec![(7, Spec::default())];
        main.mannequin.guide = Some(7);
        main.mannequin.placed = 1;
        // the pose window's copy: a new pose, stale guides
        let mut w = main.mannequin.clone();
        w.guides.clear();
        w.guide = None;
        w.placed = 0;
        w.popped = true;
        w.spec.pose[mannequin::rig::body::L_ELBOW] = [80.0, 0.0, 0.0];
        w.ringed = 3;
        take_window_part(&mut main.mannequin, w);
        let m = &main.mannequin;
        assert_eq!(m.spec.pose[mannequin::rig::body::L_ELBOW], [80.0, 0.0, 0.0]);
        assert_eq!(m.ringed, 3);
        assert_eq!(m.guides.len(), 1, "the main window's guides kept");
        assert_eq!((m.guide, m.placed), (Some(7), 1));
        assert!(m.open && m.in_window && !m.popped);
        // and the main part goes the other way, whole
        let mut other = State::demo();
        MainPart::of(&main).put(&mut other);
        assert_eq!(other.mannequin.guides.len(), 1);
        assert_eq!(other.mannequin.guide, Some(7));
    }

    #[test]
    fn the_pose_window_does_pose_actions_and_sends_the_drawings_on() {
        assert!(mannequin::needs_drawing(mannequin::GUIDE_OP));
        assert!(mannequin::needs_drawing(mannequin::REFERENCE_OP));
        assert!(!mannequin::needs_drawing(mannequin::MIRROR_OP));
        let mut s = State::demo();
        s.mannequin.spec.pose[mannequin::rig::body::L_SHOULDER] = [0.0, 0.0, 90.0];
        let before = s.mannequin.spec.clone();
        assert!(mannequin::act_pose(&mut s, mannequin::MIRROR_OP));
        assert_eq!(s.mannequin.spec, before.mirrored());
        assert!(!mannequin::act_pose(&mut s, mannequin::GUIDE_OP));
    }
}
