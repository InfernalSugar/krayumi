//! Apps drawing together in one process, on loopback (no relay): hosting, joining, the
//! project arriving, strokes going both ways, access, chat, leaving and coming back; what
//! this app doesn't show going round unchanged.

use std::time::{Duration, Instant};

use super::net::{Cmd, Start};
use super::ops;
use crate::shell::engine::{Engine, Phase, Sample};
use crate::state::{Action, State, Tool, Workspace};

/// How long the two pictures have to become the same (s). Edits that get lost never
/// arrive, however long this is; a slow machine (a shared CI runner) needs the time.
const SAME_WITHIN: u64 = 30;
/// Each step's own deadline, this many times as long, for the same reason.
const SLOW: u64 = 3;

/// These tests run one at a time, even in one process with the rest (each runs apps with
/// their own sessions and threads: several at once on a small machine starve each other
/// past their deadlines).
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

struct App {
    e: Engine,
    s: State,
    /// a GPU making its pictures, as on screen (the stress test)
    gpu: Option<crate::shell::engine::GpuLink>,
}

impl App {
    fn new(name: &str) -> App {
        let mut s = State::demo();
        s.workspace = Workspace::Draw;
        s.together.name = name.into();
        let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
        e.together.offline = true;
        e.together.stats_on = true;
        e.together.identity = Some(krayumi_share::Identity::generate());
        e.tick(&mut s, Instant::now());
        App { e, s, gpu: None }
    }

    /// An app whose pictures the GPU makes, frame by frame, as on screen.
    fn with_gpu(name: &str, g: &std::rc::Rc<krayumi_gpu::Gpu>) -> App {
        let mut a = App::new(name);
        let (w, h) = (a.e.painter.width(), a.e.painter.height());
        let comp = krayumi_gpu::Compositor::new(g, w, h, brush::srgb_table(), 256 << 20)
            .expect("a compositor");
        let link = crate::shell::engine::GpuLink {
            gpu: g.clone(),
            comp: std::rc::Rc::new(std::cell::RefCell::new(Some(comp))),
        };
        a.e.gpu_link = Some(link.clone());
        a.gpu = Some(link);
        a.frame();
        a
    }

    /// A frame, as the window makes one: what's waiting painted, the picture composited,
    /// a stroke's last tiles read back with it.
    fn frame(&mut self) {
        let Some(link) = self.gpu.clone() else {
            return;
        };
        self.e.pen_flush();
        let mut c = link.comp.borrow_mut();
        let comp = c.as_mut().unwrap();
        let _ = self.e.picture_gpu(&self.s, &link.gpu, comp);
        let _ = comp.composite_pending(&link.gpu);
    }

    /// Where the GPU's copy of a layer (what shows) differs from the painter's (what's
    /// kept, saved and sent): (layer name, tiles).
    fn shown_vs_kept(&mut self) -> Vec<(String, usize)> {
        let Some(link) = self.gpu.clone() else {
            return Vec::new();
        };
        self.e.gpu_late_now();
        let mut c = link.comp.borrow_mut();
        let comp = c.as_mut().unwrap();
        let (w, h) = (
            self.e.painter.width() as i32,
            self.e.painter.height() as i32,
        );
        let keys: Vec<(i32, i32)> = (0..(h + 63) / 64)
            .flat_map(|y| (0..(w + 63) / 64).map(move |x| (x, y)))
            .collect();
        let blank = |px: &krayumi_gpu::TilePx| px.iter().flatten().all(|p| p[3] == 0);
        let mut out = Vec::new();
        let layers: Vec<(u32, String)> = self
            .e
            .painter
            .layers()
            .iter()
            .map(|l| (l.id, l.props.name.clone()))
            .collect();
        for (id, name) in layers {
            let src = crate::shell::engine::frames::gpu::stroke_source(&self.e.painter, id);
            if !comp.has(src) || comp.is_parked(src) {
                continue;
            }
            let Ok(tiles) = comp.read_tiles(&link.gpu, src, &keys) else {
                continue;
            };
            let n = tiles
                .iter()
                .filter(|(k, g)| {
                    let here = self.e.painter.layer_tile(id, *k).filter(|p| !blank(p));
                    let there = g.as_deref().filter(|p| !blank(p));
                    match (here, there) {
                        (None, None) => false,
                        (Some(a), Some(b)) => a != b,
                        _ => true,
                    }
                })
                .count();
            if n > 0 {
                let d = self.e.painter.layer_drawing(id);
                let detail: Vec<String> = tiles
                    .iter()
                    .filter_map(|(k, g)| {
                        let here = self.e.painter.layer_tile(id, *k).filter(|p| !blank(p));
                        let there = g.as_deref().filter(|p| !blank(p));
                        let what = match (here, there) {
                            (None, Some(_)) => "only on the GPU",
                            (Some(_), None) => "only kept",
                            (Some(a), Some(b)) if a != b => "both, differing",
                            _ => return None,
                        };
                        Some(format!("{k:?} {what}"))
                    })
                    .collect();
                eprintln!(
                    "{name}: drawing {d}, source {src:#x}, frame {}: {detail:?}",
                    self.s.frame
                );
                out.push((name, n));
            }
        }
        out
    }

    fn tick(&mut self) {
        let acts = std::mem::take(&mut self.s.actions);
        for a in acts {
            self.e.apply(&mut self.s, &a);
        }
        self.e.tick(&mut self.s, Instant::now());
        self.frame();
    }

    fn picture(&mut self) -> Vec<u8> {
        crate::shell::engine::frames::catch_up(&mut self.e, &self.s);
        self.e.painter.flush();
        self.e.painter.rgba().to_vec()
    }

    fn shared(&self) -> usize {
        self.e.together.view.shared.layers.len()
    }

    fn stroke(&mut self, y: f32) {
        self.s.tool = Tool::Brush;
        let at = |x: f32, ms: u32| Sample {
            x,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms,
        };
        self.e.pointer(&mut self.s, Phase::Down, at(300.0, 0));
        for i in 1..80 {
            self.e
                .pointer(&mut self.s, Phase::Move, at(300.0 + i as f32 * 8.0, i * 4));
        }
        self.e.pointer(&mut self.s, Phase::Up, at(940.0, 320));
    }
}

/// Pixels that differ between two pictures (by more than 3 a channel), and where.
fn differ(a: &[u8], b: &[u8], w: usize) -> (usize, Option<(usize, usize)>) {
    let mut n = 0;
    let mut first = None;
    for (i, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
        if p.iter().zip(q).any(|(x, y)| x.abs_diff(*y) > 3) {
            n += 1;
            first.get_or_insert((i % w, i / w));
        }
    }
    (n, first)
}

/// The two pictures become the same (the edits still on their way arrive) within
/// [`SAME_WITHIN`].
fn same(a: &mut App, b: &mut App, what: &str) {
    let t = Instant::now();
    loop {
        let w = a.e.painter.width() as usize;
        let (pa, pb) = (a.picture(), b.picture());
        assert_eq!(pa.len(), pb.len(), "{what}: sizes");
        let (n, first) = differ(&pa, &pb, w);
        if n == 0 {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(SAME_WITHIN),
            "{what}: {n} pixels differ, the first at {first:?}; frames {} / {}{}",
            a.s.frame,
            b.s.frame,
            state_of(&[&*a, &*b])
        );
        a.tick();
        b.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What each app has, for a failure's message: its frame, each layer's cels (drawing:hold)
/// and whether its painter has the drawings' pixels, and the edits it took in and sent.
fn state_of(apps: &[&App]) -> String {
    let mut out = String::new();
    for (k, a) in apps.iter().enumerate() {
        let st = &a.e.together.stats;
        let edits: Vec<String> = st
            .edits
            .iter()
            .map(|e| format!("{}({} tiles)", e.kind, e.tiles))
            .collect();
        out.push_str(&format!(
            "\n  app {k}: stroking {}, asks waiting {}, live {}; frame {}, synced {}, live sent {}, tiles sent {}, edits in [{}]",
            a.e.is_stroking(),
            a.e.together.asks.len(),
            a.e.together.live(),
            a.s.frame,
            a.e.together.synced(),
            st.live_sent,
            st.tiles_sent,
            edits.join(" ")
        ));
        for (i, t) in a.s.sheet.tracks.iter().enumerate() {
            let cels: Vec<String> = t
                .cels
                .iter()
                .map(|c| {
                    let have = c.drawing == 0 || a.e.painter.has_drawing(c.drawing);
                    format!("{}:{}{}", c.drawing, c.hold, if have { "" } else { "?" })
                })
                .collect();
            let name = a.s.layers.get(i).map_or("", |l| l.name.as_str());
            out.push_str(&format!("\n    {name} #{}: {}", t.layer, cels.join(" ")));
        }
    }
    out
}

/// Ticks the apps until `done` (or panics after `secs`).
fn until(apps: &mut [&mut App], secs: u64, what: &str, done: impl Fn(&[&mut App]) -> bool) {
    let t = Instant::now();
    while !done(apps) {
        assert!(
            t.elapsed() < Duration::from_secs(secs * SLOW),
            "timed out: {what}{}",
            state_of(&apps.iter().map(|a| &**a).collect::<Vec<_>>())
        );
        for a in apps.iter_mut() {
            a.tick();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Ticks a while (edits on their way arrive).
fn settle(apps: &mut [&mut App], ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        for a in apps.iter_mut() {
            a.tick();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// As [`host_and_guest`], with an animation in the cut they're in: one of Ana's layers has a
/// drawing held for a dozen frames, then another.
fn animating_together() -> (App, App) {
    use crate::shell::engine::frames::ops as fops;
    let (mut host, mut guest) = host_and_guest();
    host.stroke(500.0);
    settle(&mut [&mut host, &mut guest], 50);
    for _ in 0..11 {
        host.s.actions.push(Action::Other(fops::HOLD_LONGER.into()));
        host.tick();
    }
    let end = host.s.frames - 1;
    host.s.actions.push(Action::GoToFrame(end));
    host.s.actions.push(Action::NewDrawing);
    settle(&mut [&mut host, &mut guest], 50);
    host.stroke(300.0);
    host.s.actions.push(Action::GoToFrame(0));
    until(&mut [&mut host, &mut guest], 20, "the cut in both", |a| {
        a[0].s.frames >= 12
            && a[1].s.frames == a[0].s.frames
            && a[1].s.sheet.tracks.iter().any(|t| t.drawings().len() == 2)
    });
    same(&mut host, &mut guest, "the animation in both");
    (host, guest)
}

fn host_and_guest() -> (App, App) {
    let mut host = App::new("Ana");
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].s.together.info.is_some() && a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    assert!(code.starts_with("pp1-"));
    let mut guest = App::new("Ben");
    guest.e.together.auto = Some(Start::Join(code));
    until(&mut [&mut host, &mut guest], 30, "joining", |a| {
        a[1].e.together.synced() && a[0].shared() == 5 && a[1].shared() == 5
    });
    settle(&mut [&mut host, &mut guest], 200);
    (host, guest)
}

#[test]
fn two_apps_draw_together() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    // the project arrived: the host's four layers and the guest's own, the same pictures
    assert_eq!(
        guest.s.frame, host.s.frame,
        "the guest starts on the host's frame"
    );
    same(&mut host, &mut guest, "the same picture in both");
    // the guest may draw on its own layer only; the host's show locked there
    let own = guest.e.painter.active_layer();
    assert!(
        guest.e.together.may_draw(own),
        "its own layer is the one picked"
    );
    let clean = guest
        .s
        .layers
        .iter()
        .position(|l| l.name == "Clean")
        .unwrap();
    assert!(guest.s.layers[clean].locked, "{:?}", guest.s.layers);

    // a stroke on the guest's layer (a new drawing on a blank frame) reaches the host
    guest.stroke(700.0);
    until(
        &mut [&mut host, &mut guest],
        20,
        "the guest's stroke",
        |a| {
            a[0].e
                .together
                .stats
                .edits
                .iter()
                .any(|x| x.kind == "tiles")
        },
    );
    assert!(
        host.e.together.stats.edits.iter().any(|x| x.kind == "live"),
        "it was seen as it was drawn"
    );
    same(&mut host, &mut guest, "the guest's stroke is on the host");

    // the host's stroke reaches the guest
    host.stroke(500.0);
    same(&mut host, &mut guest, "the host's stroke is on the guest");

    // asking to draw on the host's layer: once let, it's unlocked there
    settle(&mut [&mut host, &mut guest], 200);
    let clean = guest
        .s
        .layers
        .iter()
        .position(|l| l.name == "Clean")
        .unwrap();
    let lid = guest.s.together.access[clean].as_ref().unwrap().lid.clone();
    guest
        .s
        .actions
        .push(Action::Other(format!("{}{lid}", ops::ASK)));
    until(&mut [&mut host, &mut guest], 20, "the ask", |a| {
        a[0].s.together.rows.iter().any(|r| !r.asks.is_empty())
    });
    let who = guest.e.together.me.clone();
    host.s
        .actions
        .push(Action::Other(format!("{}{lid} {who}", ops::LET)));
    let t = Instant::now();
    loop {
        let clean = guest
            .s
            .layers
            .iter()
            .position(|l| l.name == "Clean")
            .unwrap();
        if !guest.s.layers[clean].locked {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the answer: the guest may draw: {} (view), writers {:?}; painter {:?}; asks waiting {}",
            guest.e.together.view.shared.can_draw(&lid, &who),
            guest
                .e
                .together
                .view
                .shared
                .layers
                .get(&lid)
                .map(|l| &l.writers),
            guest
                .e
                .painter
                .layers()
                .iter()
                .map(|l| (l.id, &l.props.name, l.props.locked))
                .collect::<Vec<_>>(),
            guest.e.together.asks.len()
        );
        host.tick();
        guest.tick();
        std::thread::sleep(Duration::from_millis(2));
    }

    // chat
    guest.s.together.chat_text = "hello".into();
    guest.s.actions.push(Action::Other(ops::SAY.into()));
    until(&mut [&mut host, &mut guest], 20, "the chat", |a| {
        a[0].s
            .together
            .chat
            .iter()
            .any(|l| l.text == "hello" && l.name == "Ben")
    });

    // the guest leaves: the host sees it go; the guest can come back
    guest.s.actions.push(Action::Other(ops::LEAVE.into()));
    until(&mut [&mut host, &mut guest], 20, "leaving", |a| {
        a[0].s.together.info.as_ref().unwrap().members.len() == 1
    });
    assert!(!guest.e.together.live());
    assert!(guest.s.together.can_rejoin, "it can come back");
    guest.s.actions.push(Action::Other(ops::REJOIN.into()));
    until(&mut [&mut host, &mut guest], 30, "rejoining", |a| {
        a[1].e.together.synced() && a[0].s.together.info.as_ref().unwrap().members.len() == 2
    });
    same(&mut host, &mut guest, "the same picture after coming back");
}

/// What this app doesn't show (other scenes and cuts, markers, sound clips, notes, the
/// camera, palettes) comes back unchanged from it: it only changes the tracks it changed;
/// and a joiner gets all of it from it as host.
#[test]
fn what_this_app_doesnt_show_goes_round_unchanged() {
    let _one = one_at_a_time();
    use serde_json::json;
    let (mut host, mut guest) = host_and_guest();
    // a timeline as the current app makes them: three scenes, cuts, and all it has
    let rich = json!({
        "scenes": [
            {"name": "Scene 1", "markers": [{"frame": 3, "label": "hit"}],
             "audio": [{"name": "Wind", "file": "s1-abc.mp3", "start": 12, "gain": 0.8, "muted": false}],
             "cuts": [
                {"name": "Cut 2", "camera": {"x": 10, "y": 20, "width": 1600, "height": 900},
                 "action": {"4": "She turns"}, "dialogue": {"6": "Hello"}, "transition": "dissolve",
                 "tracks": {}},
                {"name": "Cut 9", "tracks": {}}
             ]},
            {"name": "Scene 2", "cuts": [{"name": "A", "tracks": {}}, {"name": "B", "tracks": {}, "transition": "flash"}]},
            {"name": "Scene 3", "markers": [{"frame": 1, "label": "in"}], "cuts": [{"name": "C", "tracks": {}}]}
        ],
        "statics": [], "mouths": [], "kinds": {},
        "stages": {}, "palettes": [{"name": "Ana", "colours": [{"name": "Ink", "hex": "#16161a"}]}]
    });
    host.e
        .together
        .send(Cmd::RawEdit(json!({"k": "timeline", "tl": rich})));
    until(&mut [&mut host, &mut guest], 20, "the timeline", |a| {
        a.iter().all(|x| {
            x.e.together
                .win
                .full_tl
                .as_ref()
                .is_some_and(|t| t.scenes.len() == 3)
        })
    });
    settle(&mut [&mut host, &mut guest], 300);
    let before = host.e.together.win.full_tl.clone().unwrap();
    // the guest draws on its own layer (a new drawing on a blank frame) and holds it longer
    guest.stroke(700.0);
    guest.s.actions.push(Action::Other(
        crate::shell::engine::frames::ops::HOLD_LONGER.into(),
    ));
    let own_lid = guest
        .e
        .together
        .lid_of(guest.e.painter.active_layer())
        .cloned()
        .unwrap();
    let own = host
        .e
        .together
        .view
        .ids
        .iter()
        .find(|(l, _)| *l == own_lid)
        .map(|(_, id)| *id)
        .unwrap();
    until(
        &mut [&mut host, &mut guest],
        20,
        "the guest's timeline",
        |a| {
            a[0].e.together.win.full_tl.as_ref().is_some_and(|t| {
                t.scenes[0].cuts[0]
                    .tracks
                    .get(&own)
                    .is_some_and(|x| x.iter().any(|e| e.drawing != 0))
            })
        },
    );
    settle(&mut [&mut host, &mut guest], 300);
    let mut after = host.e.together.win.full_tl.clone().unwrap();
    let cels = after.scenes[0].cuts[0].tracks.remove(&own).unwrap();
    let mut was = before.clone();
    was.scenes[0].cuts[0].tracks.remove(&own);
    // (the guest's new drawing's kind, if any, aside)
    after.kinds.retain(|d, _| before.kinds.contains_key(d));
    assert_eq!(after, was, "only the guest's own track changed");
    assert!(
        cels.iter().any(|c| c.drawing != 0 && c.length >= 2),
        "held longer: {cels:?}"
    );
    same(&mut host, &mut guest, "the same pictures");

    // a third joins (from the host) and gets the whole timeline
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut third = App::new("Cy");
    third.e.together.auto = Some(Start::Join(code));
    until(
        &mut [&mut host, &mut guest, &mut third],
        30,
        "the third joining",
        |a| a[2].e.together.synced(),
    );
    // (the whole timeline reaching it: waited for, not timed; #1000)
    until(
        &mut [&mut host, &mut guest, &mut third],
        30,
        "the whole timeline reaching the third",
        |a| {
            a[2].e
                .together
                .win
                .full_tl
                .as_ref()
                .is_some_and(|t| t.scenes.len() == 3 && t.scenes[0].cuts.len() == 2)
        },
    );
    let t = third.e.together.win.full_tl.as_ref().unwrap();
    assert_eq!(t.scenes.len(), 3, "every scene");
    assert_eq!(t.scenes[0].cuts.len(), 2, "every cut");
    assert_eq!(t.scenes[0].markers.len(), 1);
    assert_eq!(t.scenes[0].audio.len(), 1);
    assert_eq!(t.scenes[0].cuts[0].transition.as_deref(), Some("dissolve"));
    assert_eq!(t.palettes.len(), 1);

    // the guest's saved file has the session's whole timeline, its drawings with it
    let dir = std::env::temp_dir().join(format!("pp-together-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("guest.ppstudio");
    let ok = crate::shell::engine::files::save_to(&mut guest.e, &mut guest.s, &path);
    assert!(ok, "saved: {}", guest.s.project.note);
    let bytes = std::fs::read(&path).unwrap();
    let o = ppstudio::Opened::read(std::io::Cursor::new(bytes)).unwrap();
    let m = &o.manifest;
    assert_eq!(m.timeline.scenes.len(), 3, "every scene saved");
    assert_eq!(m.timeline.scenes[0].cuts.len(), 2, "every cut saved");
    assert_eq!(m.timeline.scenes[0].markers.len(), 1);
    assert_eq!(
        m.timeline.scenes[0].cuts[0].transition.as_deref(),
        Some("dissolve")
    );
    for sc in &m.timeline.scenes {
        for c in &sc.cuts {
            for ex in c.tracks.values() {
                for x in ex {
                    if let Some(n) = &x.drawing {
                        assert!(m.drawings.contains_key(n), "drawing {n} saved");
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A project from a file with scenes and cuts, hosted here: a joiner gets its drawings'
/// pixels too (kept as the file has them), in every cut.
#[test]
fn a_project_from_a_file_is_shared_whole() {
    let _one = one_at_a_time();
    let Ok(path) = std::env::var("PP_MULTI") else {
        return;
    };
    let mut host = App::new("Ana");
    assert!(crate::shell::engine::files::open_path(
        &mut host.e,
        &mut host.s,
        std::path::Path::new(&path)
    ));
    host.tick();
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut guest = App::new("Ben");
    guest.e.together.auto = Some(Start::Join(code));
    until(&mut [&mut host, &mut guest], 30, "joining", |a| {
        a[1].e.together.synced()
    });
    settle(&mut [&mut host, &mut guest], 500);
    eprintln!(
        "host frame {} guest frame {}; host store {} guest store {}",
        host.s.frame,
        guest.s.frame,
        host.e.frames.store.drawings.len(),
        guest.e.frames.store.drawings.len()
    );
    same(&mut host, &mut guest, "the same picture");
    let ink = |p: &[u8]| p.chunks(4).filter(|x| x[0] < 200).count();
    let (h, g) = (ink(&host.picture()), ink(&guest.picture()));
    eprintln!("ink: host {h}, guest {g}");
    assert!(g > 100, "the guest has the host's drawing ({g} px)");
}

/// The host leaves a session of three: the next one takes over and the third comes over
/// to it. That's a hand-over, not a lost session: no one goes looking for the others.
#[test]
fn a_host_leaving_hands_over() {
    let _one = one_at_a_time();
    let (mut host, mut a) = host_and_guest();
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut b = App::new("Cy");
    b.e.together.auto = Some(Start::Join(code));
    until(
        &mut [&mut host, &mut a, &mut b],
        30,
        "the third joining",
        |x| x[2].e.together.synced() && x[0].s.together.info.as_ref().unwrap().members.len() == 3,
    );
    settle(&mut [&mut host, &mut a, &mut b], 200);
    host.s.actions.push(Action::Other(ops::LEAVE.into()));
    let hosting = |x: &App| x.s.together.info.as_ref().is_some_and(|i| i.host);
    let two = |x: &App| {
        x.s.together
            .info
            .as_ref()
            .is_some_and(|i| i.members.len() == 2)
    };
    until(&mut [&mut host, &mut a, &mut b], 40, "the hand-over", |x| {
        (hosting(x[1]) || hosting(x[2])) && two(x[1]) && two(x[2])
    });
    // (past the time a lost session is noticed in: still together, no one went looking)
    settle(&mut [&mut a, &mut b], 16000);
    for x in [&a, &b] {
        assert!(two(x), "both still in the session");
        assert!(
            !x.e.together.reconnected,
            "no one went looking for the others"
        );
        let note =
            x.s.together
                .note
                .as_ref()
                .map(|n| n.0.clone())
                .unwrap_or_default();
        assert!(
            !note.contains("Lost touch"),
            "no one was told they were lost: {note}"
        );
    }
    assert!(hosting(&a) != hosting(&b), "one host");
    a.stroke(500.0);
    same(&mut a, &mut b, "drawing after the hand-over");
}

/// Taking over as host with no one else to wait for (the others may have dropped this app
/// while it was away, not left): it goes looking for them at once.
#[test]
fn taking_over_alone_goes_looking_at_once() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    host.s.actions.push(Action::Other(ops::LEAVE.into()));
    until(
        &mut [&mut host, &mut guest],
        20,
        "looking for the others",
        |x| x[1].e.together.reconnected,
    );
    let note = guest
        .s
        .together
        .note
        .as_ref()
        .map(|n| n.0.clone())
        .unwrap_or_default();
    assert!(note.contains("Lost touch"), "told: {note}");
}

/// A host sharing a project from its file sends the scenes' sound files with it (a joiner
/// can save them: the current app's host sends them too).
#[test]
fn a_host_sends_its_projects_sound_files() {
    let _one = one_at_a_time();
    // a project with a sound clip, in a file
    let dir = std::env::temp_dir().join(format!("pp-together-sound-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sound.ppstudio");
    let mut p = ppstudio::Project::new("test", "2026-11-29T00:00:00Z", 320, 180, 24);
    p.manifest.layers.push(ppstudio::Layer {
        id: 1,
        name: "Ink".into(),
        visible: true,
        opacity: 1.0,
        blend: "normal".into(),
        locked: false,
        alpha_lock: false,
        clip: false,
        imported: false,
        group: 0,
        adjust: None,
        style: None,
        text: None,
        lines: false,
        fill: None,
        smart: None,
        copy_of: None,
        link: None,
        shape: None,
    });
    let wav: Vec<u8> = (0..4000u32).map(|i| (i % 251) as u8).collect();
    let file = p.put_audio(&wav, "wav").unwrap();
    p.manifest.timeline.scenes = vec![ppstudio::Scene {
        name: "Scene 1".into(),
        cuts: vec![ppstudio::Cut {
            name: "Cut 1".into(),
            ..Default::default()
        }],
        audio: vec![ppstudio::AudioClip {
            name: "Line".into(),
            file: file.clone(),
            start: 0,
            gain: 1.0,
            muted: false,
            ..Default::default()
        }],
        ..Default::default()
    }];
    p.save(&path).unwrap();
    // asked of the window as the session asks: the file's bytes and the clip's name
    let mut host = App::new("Ana");
    assert!(crate::shell::engine::files::open_path(
        &mut host.e,
        &mut host.s,
        &path
    ));
    host.tick();
    match super::serve::serve(
        &mut host.e,
        &mut host.s,
        super::port::Req::Sound(file.clone()),
    ) {
        super::port::Resp::Sound(Some((b, name))) => {
            assert_eq!(*b, wav);
            assert_eq!(name, "Line");
        }
        _ => panic!("no sound file from the project"),
    }
    // and through a session: the joiner has it
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].s.together.info.is_some() && a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut guest = App::new("Ben");
    guest.e.together.auto = Some(Start::Join(code));
    until(&mut [&mut host, &mut guest], 30, "the sound file", |a| {
        a[1].e
            .together
            .win
            .sounds()
            .any(|(f, b)| *f == file && **b == wav)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A layer's production stage goes to the others, and back.
#[test]
fn stages_are_shared() {
    let _one = one_at_a_time();
    use crate::shell::engine::frames::ops;
    let (mut host, mut guest) = host_and_guest();
    settle(&mut [&mut host, &mut guest], 300);
    // the host's first layer (a shared one) in the roughs
    host.s.active_layer = 0;
    let lid = host
        .e
        .together
        .lid_of(host.s.sheet.tracks[0].layer)
        .cloned()
        .unwrap();
    host.s
        .actions
        .push(Action::Other(format!("{}rough", ops::SET_STAGE)));
    let on_guest = |g: &App| {
        g.e.together
            .view
            .ids
            .iter()
            .find(|(l, _)| *l == lid)
            .map(|(_, id)| *id)
    };
    until(
        &mut [&mut host, &mut guest],
        20,
        "the stage on the guest",
        |a| {
            on_guest(a[1])
                .is_some_and(|id| a[1].s.stages.get(&id).map(String::as_str) == Some("rough"))
        },
    );
    // the guest takes it out of any stage: the host has none for it either
    let gid = on_guest(&guest).unwrap();
    guest.s.active_layer = guest
        .s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == gid)
        .unwrap();
    guest
        .s
        .actions
        .push(Action::Other(format!("{}none", ops::SET_STAGE)));
    let hid = host.s.sheet.tracks[0].layer;
    until(
        &mut [&mut host, &mut guest],
        20,
        "no stage on the host",
        |a| !a[0].s.stages.contains_key(&hid),
    );
}

/// Colour labels (a layer's, their names) and titles go to the others, and a label or title
/// taken off goes for both (S23-T31, T18). (Groups' labels go by the session's group ids,
/// with groups made in the studio app: this app doesn't make shared groups.)
#[test]
fn colour_labels_and_titles_are_shared() {
    let _one = one_at_a_time();
    use crate::shell::engine::labels::PREFIX;
    let (mut host, mut guest) = host_and_guest();
    settle(&mut [&mut host, &mut guest], 300);
    host.s.active_layer = 0;
    let hid = host.s.sheet.tracks[0].layer;
    let lid = host.e.together.lid_of(hid).cloned().unwrap();
    host.s.actions.push(Action::Other(format!("{PREFIX}set 3")));
    host.s
        .actions
        .push(Action::Other(format!("{PREFIX}name 3 Character")));
    // a title on the same layer
    let mut t = crate::shell::engine::titles::TitleAnim::new(hid, (1, 1));
    t.text = "{}".into();
    host.s.title_anims.push(t);
    let on_guest = |g: &App| {
        g.e.together
            .view
            .ids
            .iter()
            .find(|(l, _)| *l == lid)
            .map(|(_, id)| *id)
    };
    until(
        &mut [&mut host, &mut guest],
        20,
        "the label, its name and the title on the guest",
        |a| {
            on_guest(a[1]).is_some_and(|id| {
                a[1].s.labels.get(&id) == Some(&3)
                    && a[1].s.title_anims.first().is_some_and(|t| t.layer == id)
            }) && crate::shell::engine::labels::name(&a[1].s, 3) == "Character"
        },
    );
    // the guest takes the label off: the host has none either
    let gid = on_guest(&guest).unwrap();
    guest.s.active_layer = guest
        .s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == gid)
        .unwrap();
    guest
        .s
        .actions
        .push(Action::Other(format!("{PREFIX}set 0")));
    until(
        &mut [&mut host, &mut guest],
        20,
        "no label on the host",
        |a| !a[0].s.labels.contains_key(&hid),
    );
    // the title taken off by the guest (who may draw on the layer): gone on the host too
    guest.s.title_anims.clear();
    until(
        &mut [&mut host, &mut guest],
        20,
        "no title on the host",
        |a| a[0].s.title_anims.is_empty(),
    );
}

/// Notes go both ways: one left here shows there (and someone joining gets them), a reply
/// there comes back, one deleted goes for both.
#[test]
fn notes_go_round_while_drawing_together() {
    let _one = one_at_a_time();
    use crate::shell::notes_ui;
    let (mut host, mut guest) = host_and_guest();
    let base = guest.s.notes.len();
    let n = notes_ui::new_note(&host.s, "Arm too long here", 2, Some((100.0, 80.0)), false);
    let id = n.id;
    notes_ui::add(&mut host.s, n);
    until(&mut [&mut host, &mut guest], 20, "the note there", |a| {
        a[1].s.notes.iter().any(|n| n.id == id)
    });
    assert_eq!(guest.s.notes.len(), base + 1);
    let i = guest.s.notes.iter().position(|n| n.id == id).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    notes_ui::reply(&mut guest.s, i, "Shortened it");
    until(&mut [&mut host, &mut guest], 20, "the reply back", |a| {
        a[0].s
            .notes
            .iter()
            .any(|n| n.id == id && n.replies.len() == 1)
    });
    let i = host.s.notes.iter().position(|n| n.id == id).unwrap();
    notes_ui::delete(&mut host.s, i);
    until(&mut [&mut host, &mut guest], 20, "deleted for both", |a| {
        !a[1].s.notes.iter().any(|n| n.id == id)
    });
}

/// A picture's file, unlike any other `seed`'s.
fn a_png(seed: u8, side: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(side, side, |x, y| {
        let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) as u8;
        image::Rgb([n, n.wrapping_add(seed), seed])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn ref_names(a: &App) -> Vec<String> {
    let mut n: Vec<String> =
        a.s.tooling
            .refs
            .pics
            .iter()
            .map(|p| p.name.clone())
            .collect();
    n.sort();
    n
}

/// References are everyone's: the host's reach whoever joins, the guest's reach the host,
/// a big one too; no one's view moves; taking back one's own takes it from all, taking
/// away someone else's only hides it here.
#[test]
fn reference_pictures_are_shared_both_ways() {
    let _one = one_at_a_time();
    let mut host = App::new("Ana");
    // (there before anyone joins)
    host.s.tooling.refs.add("pose.png", a_png(1, 64)).unwrap();
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].s.together.info.is_some() && a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut guest = App::new("Ben");
    guest.e.together.auto = Some(Start::Join(code));
    until(
        &mut [&mut host, &mut guest],
        30,
        "the host's one there",
        |a| ref_names(a[1]) == ["pose.png"],
    );
    // the guest adds a big one of their own: the host keeps looking at theirs
    let big = a_png(2, 1000);
    assert!(big.len() > 1 << 20);
    guest.s.tooling.refs.add("sword.png", big).unwrap();
    until(
        &mut [&mut host, &mut guest],
        30,
        "the guest's one back",
        |a| ref_names(a[0]) == ["pose.png", "sword.png"],
    );
    assert_eq!(host.s.tooling.refs.current().unwrap().name, "pose.png");
    // the host takes the guest's away: only here, and it doesn't come back
    host.s.tooling.refs.pics.retain(|p| p.name != "sword.png");
    settle(&mut [&mut host, &mut guest], 400);
    assert_eq!(ref_names(&host), ["pose.png"]);
    assert_eq!(ref_names(&guest), ["pose.png", "sword.png"]);
    // the host takes back their own: gone for both, the guest's view as it was
    guest.s.tooling.refs.at = 1;
    host.s.tooling.refs.pics.clear();
    host.s.tooling.refs.at = 0;
    until(&mut [&mut host, &mut guest], 20, "taken back", |a| {
        ref_names(a[1]) == ["sword.png"]
    });
    assert_eq!(guest.s.tooling.refs.current().unwrap().name, "sword.png");
}

/// A picture of one colour, its corner another (so a turned or shifted copy shows).
fn a_picture(w: u32, h: u32, red: u8) -> Vec<u8> {
    let mut px = [red, 90, 200, 255].repeat((w * h) as usize);
    for y in 0..h / 4 {
        for x in 0..w / 4 {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[220, 40, 40, 255]);
        }
    }
    px
}

/// A picture pasted by either of them shows on the other's canvas: at once, before it's
/// kept where it was moved to, and where it was put after.
#[test]
fn a_pasted_picture_goes_round_while_drawing_together() {
    let _one = one_at_a_time();
    use crate::shell::engine::tools;
    let (mut host, mut guest) = host_and_guest();
    for from_guest in [true, false] {
        let who = if from_guest { "guest" } else { "host" };
        let (a, b) = if from_guest {
            (&mut guest, &mut host)
        } else {
            (&mut host, &mut guest)
        };
        let blank = b.picture();
        let px = a_picture(400, 300, if from_guest { 30 } else { 160 });
        tools::import_picture(&mut a.e, &mut a.s, "Pasted picture", 400, 300, px);
        a.tick();
        // (not kept yet: whoever pasted it is still placing it)
        let t = Instant::now();
        while b.picture() == blank {
            assert!(
                t.elapsed() < Duration::from_secs(SAME_WITHIN),
                "the {who}'s picture never showed before Enter{}",
                state_of(&[&*a, &*b])
            );
            a.tick();
            b.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
        a.s.actions.push(Action::Other("Transform: commit".into()));
        a.tick();
        same(a, b, "the picture kept");
        assert!(b.picture() != blank, "the {who}'s picture is there");
    }
}

/// Through iroh's public relays with no direct way (needs the internet; not run in CI):
/// how soon a pasted photo shows on the other's screen, and is whole, and how long strokes
/// drawn meanwhile take to get there.
///
/// ```sh
/// KRAYUMI_RELAY_ONLY=1 cargo test -p krayumi-native a_photo_by_relay -- --ignored --nocapture
/// ```
#[test]
#[ignore = "uses the internet and iroh's public relays"]
fn a_photo_by_relay() {
    let _one = one_at_a_time();
    let mut host = App::new("Ana");
    host.e.together.offline = false;
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].s.together.info.is_some() && a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut guest = App::new("Ben");
    guest.e.together.offline = false;
    guest.e.together.auto = Some(Start::Join(code));
    until(&mut [&mut host, &mut guest], 60, "joining", |a| {
        a[1].e.together.synced() && a[0].shared() == 5 && a[1].shared() == 5
    });
    settle(&mut [&mut host, &mut guest], 3000);
    eprintln!("reached: {:?}", guest.s.together.way);
    // a photo's worth of detail: smooth shading with grain
    let (w, h) = (560u32, 480u32);
    let px: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let g = (i.wrapping_mul(2_654_435_761) >> 29) as u8;
            [(x / 3) as u8 + g, (y / 3) as u8 + g, 120 + g, 255]
        })
        .collect();
    let blank = host.picture();
    let t = Instant::now();
    crate::shell::engine::tools::import_picture(&mut guest.e, &mut guest.s, "Photo", w, h, px);
    guest.tick();
    let there = guest.picture();
    let iw = guest.e.painter.width() as usize;
    let all = differ(&there, &blank, iw).0;
    let (mut shown, mut whole) = (None, None);
    let mut said = 0;
    let sent0 = guest.e.together.net.as_ref().map_or(0, |n| {
        n.bytes.sent.load(std::sync::atomic::Ordering::Relaxed)
    });
    let got0 = host.e.together.received();
    let (mut sent_at, mut waits): (Option<Instant>, Vec<u128>) = (None, Vec::new());
    let mut last = Instant::now();
    while t.elapsed() < Duration::from_secs(40) && whole.is_none() {
        guest.tick();
        host.tick();
        // (a pointer's news each way takes the strokes' way: how long it's under way)
        if sent_at.is_none() && last.elapsed() > Duration::from_millis(400) {
            last = Instant::now();
            let n = waits.len() as f32;
            guest.s.together.pointer = Some((n + 1.0, 7.0));
            sent_at = Some(Instant::now());
        }
        let n = waits.len() as f32;
        if let Some(at) = sent_at
            && host.s.together.cursors.iter().any(|c| c.x == n + 1.0)
        {
            waits.push(at.elapsed().as_millis());
            sent_at = None;
        }
        // (a look twice a second: making the whole picture here holds the app's answers up)
        if t.elapsed().as_millis() / 500 != said {
            said = t.elapsed().as_millis() / 500;
            let p = host.picture();
            if said.is_multiple_of(4) {
                let sent = guest.e.together.net.as_ref().map_or(0, |n| {
                    n.bytes.sent.load(std::sync::atomic::Ordering::Relaxed)
                });
                eprintln!(
                    "{:.1?}: {} of {all} px show, {} still rough; {} KB queued, {} KB came",
                    t.elapsed(),
                    differ(&p, &blank, iw).0,
                    differ(&p, &there, iw).0,
                    (sent - sent0) >> 10,
                    (host.e.together.received() - got0) >> 10
                );
            }
            if shown.is_none() && differ(&p, &blank, iw).0 * 100 >= all * 95 {
                shown = Some(t.elapsed());
            }
            if differ(&p, &there, iw).0 == 0 {
                whole = Some(t.elapsed());
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    waits.sort();
    eprintln!(
        "shows after {shown:?}, whole after {whole:?}; strokes meanwhile: usually {:?} ms, at worst {:?} ms ({} looked at)",
        waits.get(waits.len() / 2),
        waits.last(),
        waits.len()
    );
    assert!(shown.is_some() && whole.is_some());
}

/// A stroke held into a circle and moved about, then its handle dragged: the other sees
/// the shape at most a few times, not once a move, and ends with the same picture.
#[test]
fn a_snapped_shape_isnt_drawn_over_and_over_there() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    host.s.tool = Tool::Brush;
    host.s.settings.quick_shape = true;
    host.s.settings.shape_hold_ms = 300;
    // (on a layer of the host's own that takes paint)
    host.s.actions.push(Action::NewLayer);
    until(&mut [&mut host, &mut guest], 20, "a layer", |a| {
        a[0].shared() == 6 && a[1].shared() == 6
    });
    settle(&mut [&mut host, &mut guest], 200);
    let at = |x: f32, y: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    let round = |i: i32| {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        (600.0 + 150.0 * a.cos(), 400.0 + 150.0 * a.sin())
    };
    let (x, y) = round(0);
    host.e.pointer(&mut host.s, Phase::Down, at(x, y, 0));
    for i in 1..=60 {
        let (x, y) = round(i);
        host.e
            .pointer(&mut host.s, Phase::Move, at(x, y, i as u32 * 8));
        host.tick();
    }
    let t = Instant::now();
    while !host.e.shape.snapped {
        assert!(t.elapsed() < Duration::from_secs(10), "it snaps");
        host.tick();
        guest.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    // held, and moved about a little for a second and a half
    let before = host.e.together.stats.live_sent;
    for i in 0..150u32 {
        let (x, y) = (750.0 + (i % 30) as f32, 400.0 + (i % 7) as f32);
        host.e
            .pointer(&mut host.s, Phase::Move, at(x, y, 2000 + i * 10));
        host.tick();
        guest.tick();
        std::thread::sleep(Duration::from_millis(8));
    }
    let sent = host.e.together.stats.live_sent - before;
    assert!(sent < 60, "{sent} messages for one held shape");
    host.e
        .pointer(&mut host.s, Phase::Up, at(770.0, 403.0, 4000));
    same(&mut host, &mut guest, "the circle there");
    // a handle dragged: the pixels go once it's let go
    let h = host.e.shape_edit.as_ref().map(super::super::edit_handles);
    let h = h.expect("its handles")[0];
    settle(&mut [&mut host, &mut guest], 300);
    let tiles = guest.e.together.stats.edits.len();
    host.e.pointer(&mut host.s, Phase::Down, at(h.0, h.1, 5000));
    for i in 1..60u32 {
        let d = i as f32;
        host.e
            .pointer(&mut host.s, Phase::Move, at(h.0 + d, h.1 + d, 5000 + i * 8));
        host.tick();
        guest.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(guest.e.together.stats.edits.len(), tiles, "nothing yet");
    host.e
        .pointer(&mut host.s, Phase::Up, at(h.0 + 60.0, h.1 + 60.0, 6000));
    same(&mut host, &mut guest, "the reshaped circle there");
}

/// Focus lines made by the host reach the guest as the same picture, and so does a drag of
/// their handle (the lines drawn again there, kept as one step).
#[test]
fn speed_lines_go_round_while_drawing_together() {
    let _one = one_at_a_time();
    use crate::shell::engine::fill::{FOCUS, FillSet, LINES_OP};
    let (mut host, mut guest) = host_and_guest();
    let (w, h) = (
        host.e.painter.width() as f32,
        host.e.painter.height() as f32,
    );
    let mut set = FillSet::new_lines(FOCUS, [0.0; 3], w, h);
    set.lines.seed = 11;
    host.s
        .actions
        .push(Action::Other(format!("{LINES_OP}{}", set.spec())));
    host.tick();
    let id = host.e.painter.active_layer();
    assert!(
        host.e
            .painter
            .layers()
            .iter()
            .any(|l| l.id == id && !l.props.fill.is_empty()),
        "{}",
        host.s.project.note
    );
    same(&mut host, &mut guest, "the focus lines on the guest");
    // the centre dragged on the host
    let c = set.lines.centre;
    let at = |x: f32, y: f32| Sample {
        x,
        y,
        pressure: 0.5,
        tilt: (0.0, 0.0),
        ms: 0,
    };
    host.tick();
    host.e.pointer(&mut host.s, Phase::Down, at(c[0], c[1]));
    host.e
        .pointer(&mut host.s, Phase::Move, at(c[0] + 60.0, c[1] + 30.0));
    host.e
        .pointer(&mut host.s, Phase::Up, at(c[0] + 60.0, c[1] + 30.0));
    let moved = host
        .e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == id)
        .and_then(|l| FillSet::parse(&l.props.fill))
        .unwrap();
    assert_eq!(moved.lines.centre, [c[0] + 60.0, c[1] + 30.0]);
    same(&mut host, &mut guest, "the moved lines on the guest");
}

/// Undo and redo here change the others' pictures too: the guest's and the host's.
#[test]
fn undo_and_redo_go_round() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    undo_and_redo(&mut host, &mut guest);
}

fn undo_and_redo(host: &mut App, guest: &mut App) {
    let (host, guest) = (host, guest);
    let blank = guest.picture();
    guest.stroke(700.0);
    same(host, guest, "the guest's stroke is on the host");
    assert!(guest.picture() != blank, "the stroke is there");
    guest.s.actions.push(Action::Undo);
    guest.tick();
    assert!(guest.picture() == blank, "undone here");
    same(host, guest, "the guest's undo is on the host");
    guest.s.actions.push(Action::Redo);
    guest.tick();
    same(host, guest, "the guest's redo is on the host");
    host.stroke(500.0);
    same(host, guest, "the host's stroke is on the guest");
    host.s.actions.push(Action::Undo);
    host.tick();
    same(host, guest, "the host's undo is on the guest");
    // two undos in a row, quickly
    guest.s.actions.push(Action::Undo);
    guest.tick();
    host.s.actions.push(Action::Undo);
    host.tick();
    same(host, guest, "both undid again");
}

/// Both drawing on one layer (the host let the guest draw on it): each one's undo takes
/// back their own stroke only, everywhere, and the other's stays.
#[test]
fn undo_on_a_shared_layer_takes_back_only_your_own() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    let clean_of = |a: &App| a.s.layers.iter().position(|l| l.name == "Clean").unwrap();
    let ci = clean_of(&guest);
    let lid = guest.s.together.access[ci].as_ref().unwrap().lid.clone();
    guest
        .s
        .actions
        .push(Action::Other(format!("{}{lid}", ops::ASK)));
    until(&mut [&mut host, &mut guest], 20, "the ask", |a| {
        a[0].s.together.rows.iter().any(|r| !r.asks.is_empty())
    });
    let who = guest.e.together.me.clone();
    host.s
        .actions
        .push(Action::Other(format!("{}{lid} {who}", ops::LET)));
    until(&mut [&mut host, &mut guest], 20, "let draw", |a| {
        let i = a[1]
            .s
            .layers
            .iter()
            .position(|l| l.name == "Clean")
            .unwrap();
        !a[1].s.layers[i].locked
    });
    for a in [&mut host, &mut guest] {
        let i = clean_of(a);
        let id = a.s.sheet.tracks[i].layer;
        crate::shell::engine::frames::catch_up(&mut a.e, &a.s);
        a.e.painter.set_active_layer(id);
        a.s.active_layer = i;
        crate::shell::engine::frames::sheet_changed(&mut a.e, &mut a.s);
    }
    settle(&mut [&mut host, &mut guest], 300);
    let before = host.picture();
    host.stroke(500.0);
    same(&mut host, &mut guest, "the host's stroke");
    let host_only = host.picture();
    // (strokes 12 px apart: their tiles are the same ones)
    guest.stroke(512.0);
    same(&mut host, &mut guest, "the guest's stroke");
    guest.s.actions.push(Action::Undo);
    guest.tick();
    same(&mut host, &mut guest, "the guest's undo");
    let w = host.e.painter.width() as usize;
    let (n, at) = differ(&host.picture(), &host_only, w);
    assert_eq!(
        n, 0,
        "the guest's undo left the host's stroke as it was ({at:?})"
    );
    host.s.actions.push(Action::Undo);
    host.tick();
    same(&mut host, &mut guest, "the host's undo");
    let (n, at) = differ(&host.picture(), &before, w);
    assert_eq!(n, 0, "both undone: as before ({at:?})");
}

/// Both drawing at once, as people do: strokes on their own layers at the same time (each
/// app taking the other's changes mid-stroke), undos between; the drawings end the same.
#[test]
fn drawing_at_once_ends_the_same() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    let mut ms = 0u32;
    for round in 0..12u32 {
        let (hy, gy) = (200.0 + round as f32 * 37.0, 260.0 + round as f32 * 41.0);
        let at = |x: f32, y: f32, ms: u32| Sample {
            x,
            y,
            pressure: 0.7,
            tilt: (0.0, 0.0),
            ms,
        };
        host.s.tool = Tool::Brush;
        guest.s.tool = Tool::Brush;
        host.e.pointer(&mut host.s, Phase::Down, at(100.0, hy, ms));
        guest
            .e
            .pointer(&mut guest.s, Phase::Down, at(1200.0, gy, ms));
        for i in 1..60u32 {
            ms += 8;
            let f = i as f32;
            host.e.pointer(
                &mut host.s,
                Phase::Move,
                at(100.0 + f * 14.0, hy + (f * 0.3).sin() * 40.0, ms),
            );
            guest.e.pointer(
                &mut guest.s,
                Phase::Move,
                at(1200.0 - f * 13.0, gy + (f * 0.2).cos() * 50.0, ms),
            );
            // (each app's window loops on while the pen moves: the other's changes come in)
            if i % 3 == 0 {
                host.tick();
                guest.tick();
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        ms += 8;
        host.e.pointer(&mut host.s, Phase::Up, at(940.0, hy, ms));
        // (the guest lifts a moment later)
        host.tick();
        guest.tick();
        guest
            .e
            .pointer(&mut guest.s, Phase::Up, at(430.0, gy, ms + 30));
        host.tick();
        guest.tick();
        if round % 4 == 3 {
            guest.s.actions.push(Action::Undo);
            host.s.actions.push(Action::Undo);
        }
    }
    same(&mut host, &mut guest, "drawing at once");
}

/// Another project while drawing together: asked first; Stay keeps the session, Leave
/// leaves it and goes on (a new project here).
#[test]
fn a_new_project_asks_then_leaves_the_session() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    use crate::shell::engine::files;
    guest.s.actions.push(Action::File(files::NEW.into()));
    guest.tick();
    let q = guest.s.project.asking.clone().expect("asked first");
    assert_eq!(q.title, "Leave Live collaboration?");
    // Stay: still drawing together
    guest
        .s
        .actions
        .push(Action::File(files::CONFIRM_CANCEL.into()));
    guest.tick();
    assert!(guest.s.project.asking.is_none());
    assert!(guest.e.together.live(), "stayed");
    // the start page asks too
    crate::shell::header::file_item(&mut guest.s, crate::shell::header::START_PAGE.into());
    guest.tick();
    assert!(guest.s.project.asking.is_some(), "the start page asks");
    assert!(!guest.s.home.shown, "not yet");
    guest
        .s
        .actions
        .push(Action::File(files::CONFIRM_CANCEL.into()));
    guest.tick();
    // Leave: out of the session, then the new project
    let doc = guest.s.doc_id;
    guest.s.actions.push(Action::File(files::NEW.into()));
    guest.tick();
    guest
        .s
        .actions
        .push(Action::File(files::LEAVE_TOGETHER.into()));
    guest.tick();
    assert!(!guest.e.together.live(), "left");
    // (the demo project has changes: then asked to save them, as without the session)
    if guest.s.project.asking.is_some() {
        guest
            .s
            .actions
            .push(Action::File(files::CONFIRM_DISCARD.into()));
        guest.tick();
    }
    assert_ne!(guest.s.doc_id, doc, "a new project");
    until(
        &mut [&mut host, &mut guest],
        20,
        "the host sees it go",
        |a| a[0].s.together.info.as_ref().unwrap().members.len() == 1,
    );
}

/// Pixels in a band across the picture (rows `y-4..=y+4`, x 300..900) that differ from
/// `blank`: a stroke there shows.
fn inked(pic: &[u8], blank: &[u8], w: usize, y: usize) -> usize {
    let mut n = 0;
    for row in y.saturating_sub(4)..=y + 4 {
        for x in 300..900 {
            let i = (row * w + x) * 4;
            if pic[i..i + 4]
                .iter()
                .zip(&blank[i..i + 4])
                .any(|(a, b)| a.abs_diff(*b) > 30)
            {
                n += 1;
            }
        }
    }
    n
}

/// Both drawing at the same moment (each one's live stroke painting on the other's
/// preview while their own goes), then one erasing: every stroke lands whole in BOTH apps,
/// the drawer's own included, and the two pictures end the same.
#[test]
fn drawing_at_the_same_moment_lands_whole_in_both() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    let w = host.e.painter.width() as usize;
    let blank = host.picture();
    let pen = |a: &mut App, ph: Phase, x: f32, y: f32, ms: u32| {
        a.e.pointer(
            &mut a.s,
            ph,
            Sample {
                x,
                y,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms,
            },
        );
    };
    let rows: Vec<(f32, f32)> = (0..6)
        .map(|r| (120.0 + r as f32 * 70.0, 150.0 + r as f32 * 70.0))
        .collect();
    for &(yh, yg) in &rows {
        host.s.tool = Tool::Brush;
        guest.s.tool = Tool::Brush;
        pen(&mut host, Phase::Down, 300.0, yh, 0);
        pen(&mut guest, Phase::Down, 300.0, yg, 0);
        for i in 1..75u32 {
            let x = 300.0 + i as f32 * 8.0;
            pen(&mut host, Phase::Move, x, yh, i * 8);
            pen(&mut guest, Phase::Move, x, yg, i * 8);
            host.tick();
            guest.tick();
            std::thread::sleep(Duration::from_millis(3));
        }
        pen(&mut host, Phase::Up, 900.0, yh, 600);
        pen(&mut guest, Phase::Up, 900.0, yg, 600);
        host.tick();
        guest.tick();
    }
    settle(&mut [&mut host, &mut guest], 600);
    same(&mut host, &mut guest, "both strokes everywhere");
    let (ph, pg) = (host.picture(), guest.picture());
    for &(yh, yg) in &rows {
        for (who, pic) in [("host", &ph), ("guest", &pg)] {
            for (whose, y) in [("host's", yh), ("guest's", yg)] {
                assert!(
                    inked(pic, &blank, w, y as usize) > 600 * 3,
                    "{whose} stroke at y {y} shows whole on the {who}: {} pixels",
                    inked(pic, &blank, w, y as usize)
                );
            }
        }
    }

    // the guest erases its own strokes while the host draws: gone in both, the host's stay
    for &(yh, yg) in &rows[..3] {
        host.s.tool = Tool::Brush;
        guest.s.tool = Tool::Eraser;
        pen(&mut host, Phase::Down, 300.0, yh + 30.0, 0);
        pen(&mut guest, Phase::Down, 300.0, yg, 0);
        for i in 1..75u32 {
            let x = 300.0 + i as f32 * 8.0;
            pen(&mut host, Phase::Move, x, yh + 30.0, i * 8);
            pen(&mut guest, Phase::Move, x, yg, i * 8);
            host.tick();
            guest.tick();
            std::thread::sleep(Duration::from_millis(3));
        }
        pen(&mut host, Phase::Up, 900.0, yh + 30.0, 600);
        pen(&mut guest, Phase::Up, 900.0, yg, 600);
        host.tick();
        guest.tick();
    }
    settle(&mut [&mut host, &mut guest], 600);
    same(&mut host, &mut guest, "after erasing");
    // the checks, through all that and a quiet while after: never a difference
    settle(&mut [&mut host, &mut guest], 6000);
    for a in [&host, &guest] {
        assert_eq!(
            a.e.together.stats.differed, 0,
            "a check found a difference where there was none"
        );
    }
}

/// Hiding, showing, undoing and redoing on one's own layer: the other app ends the same
/// after each (the owner's report 12-21: a friend hid his layer and the other screen showed
/// it in tile-sized pieces).
#[test]
fn hiding_showing_and_undo_stay_the_same_in_both() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    let w = host.e.painter.width() as usize;
    let blank = host.picture();
    for y in [200.0, 260.0, 320.0, 380.0] {
        guest.stroke(y);
        host.stroke(y + 30.0);
    }
    same(&mut host, &mut guest, "the strokes");
    let own = guest.e.painter.active_layer();
    let name = guest
        .e
        .painter
        .layers()
        .iter()
        .find(|l| l.id == own)
        .unwrap()
        .props
        .name
        .clone();
    let row = |a: &App| a.s.layers.iter().position(|l| l.name == name).unwrap();
    // the guest hides its layer: gone from both pictures
    let i = row(&guest);
    guest.s.layers[i].visible = false;
    settle(&mut [&mut host, &mut guest], 400);
    same(&mut host, &mut guest, "hidden");
    assert_eq!(
        inked(&host.picture(), &blank, w, 200),
        0,
        "the hidden layer shows nowhere on the host"
    );
    // the host draws while it's hidden; then the guest shows it again
    host.stroke(500.0);
    let i = row(&guest);
    guest.s.layers[i].visible = true;
    settle(&mut [&mut host, &mut guest], 400);
    same(&mut host, &mut guest, "shown again");
    assert!(inked(&host.picture(), &blank, w, 200) > 600 * 3);
    // undo and redo on each side
    guest.s.actions.push(Action::Undo);
    host.s.actions.push(Action::Undo);
    settle(&mut [&mut host, &mut guest], 400);
    same(&mut host, &mut guest, "after undo");
    guest.s.actions.push(Action::Redo);
    settle(&mut [&mut host, &mut guest], 400);
    same(&mut host, &mut guest, "after redo");
    // hidden while drawing on it is refused here; hidden then undone: the same
    let i = row(&guest);
    guest.s.layers[i].visible = false;
    guest.s.actions.push(Action::Undo);
    settle(&mut [&mut host, &mut guest], 400);
    same(&mut host, &mut guest, "hidden and undone");
}

/// A copy that went wrong is put right by itself: the guest loses its copy of the host's
/// layer (as if tiles never came); the host's next check, while it's quiet, shows the
/// difference and the guest gets the layer again. Then the same by the Resync button.
#[test]
fn a_copy_that_differs_is_put_right_by_the_checks() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = host_and_guest();
    host.stroke(300.0);
    host.stroke(360.0);
    same(&mut host, &mut guest, "the host's strokes");
    let lid = host
        .e
        .together
        .lid_of(host.e.painter.active_layer())
        .unwrap()
        .clone();
    guest.e.together.send(Cmd::LoseLayer(lid.clone()));
    settle(&mut [&mut host, &mut guest], 300);
    let w = host.e.painter.width() as usize;
    let (a, b) = (host.picture(), guest.picture());
    // (on a busy machine a check may have put it right already)
    assert!(
        differ(&a, &b, w).0 > 0 || guest.e.together.stats.mended > 0,
        "the guest's copy is lost"
    );
    until(
        &mut [&mut host, &mut guest],
        20,
        "put right by a check",
        |a| a[1].e.together.stats.mended > 0,
    );
    assert!(guest.e.together.stats.differed > 0);
    same(&mut host, &mut guest, "the same again");

    // the Resync button does it at once
    guest.e.together.send(Cmd::LoseLayer(lid));
    settle(&mut [&mut host, &mut guest], 200);
    let before = guest.e.together.stats.mended;
    guest.s.actions.push(Action::Other(ops::RESYNC.into()));
    until(
        &mut [&mut host, &mut guest],
        20,
        "put right by Resync",
        |a| a[1].e.together.stats.mended > before,
    );
    same(&mut host, &mut guest, "the same after Resync");
}

/// The stress test, on the machine's GPU (skipped without one, as on CI): two apps drawing
/// together, each with its pictures made by the GPU as on screen, doing many things at the
/// same moment (strokes with the brush and the eraser, hiding and showing, undo and redo).
/// At the end both pictures are the same, and in each app what shows on the GPU is what's
/// kept (saved and sent). `KRAYUMI_STRESS_ROUNDS` runs longer (default 40);
/// `KRAYUMI_STRESS_OPS` picks the kinds (stroke, hide, undo, frame, layer).
#[test]
fn stress_two_apps_on_the_gpu_end_the_same() {
    let _one = one_at_a_time();
    let g = match krayumi_gpu::Gpu::new() {
        Ok(g) => std::rc::Rc::new(g),
        Err(err) => {
            eprintln!("skipped: no GPU ({err})");
            return;
        }
    };
    let mut host = App::with_gpu("Ana", &g);
    host.e.together.auto = Some(Start::Host);
    until(&mut [&mut host], 20, "hosting", |a| {
        a[0].s.together.info.is_some() && a[0].e.together.synced()
    });
    let code = host.s.together.info.as_ref().unwrap().invite.clone();
    let mut guest = App::with_gpu("Ben", &g);
    guest.e.together.auto = Some(Start::Join(code));
    until(&mut [&mut host, &mut guest], 30, "joining", |a| {
        a[1].e.together.synced() && a[0].shared() == 5 && a[1].shared() == 5
    });
    settle(&mut [&mut host, &mut guest], 200);

    let rounds: u32 = std::env::var("KRAYUMI_STRESS_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let (w, h) = (
        host.e.painter.width() as f32,
        host.e.painter.height() as f32,
    );
    // (a fixed seed: a failure comes back the same)
    let mut seed: u64 = 0x5eed_1145;
    let mut rnd = move |n: u32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) % n as u64) as u32
    };
    let pen = |a: &mut App, ph: Phase, x: f32, y: f32, ms: u32| {
        a.e.pointer(
            &mut a.s,
            ph,
            Sample {
                x,
                y,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms,
            },
        );
    };
    let own_row = |a: &App| {
        let own = a.e.painter.active_layer();
        let name =
            a.e.painter
                .layers()
                .iter()
                .find(|l| l.id == own)
                .map(|l| l.props.name.clone())
                .unwrap_or_default();
        a.s.layers.iter().position(|l| l.name == name)
    };
    #[derive(Clone, Copy, Debug)]
    enum Do {
        Stroke {
            eraser: bool,
            x: f32,
            y: f32,
            dx: f32,
            dy: f32,
        },
        Hide,
        Undo,
        Redo,
        Frame(u32),
        NewLayer,
    }
    let mut log = Vec::new();
    for round in 0..rounds {
        let pick = |rnd: &mut dyn FnMut(u32) -> u32| match rnd(13) {
            10 | 11 => Do::Frame(rnd(4)),
            12 if rnd(3) == 0 => Do::NewLayer,
            12 => Do::Undo,
            0..=5 => Do::Stroke {
                eraser: rnd(4) == 0,
                x: 40.0 + rnd((w - 300.0) as u32) as f32,
                y: 40.0 + rnd((h - 300.0) as u32) as f32,
                dx: rnd(9) as f32 - 4.0,
                dy: rnd(9) as f32 - 4.0,
            },
            6 => Do::Hide,
            7 | 8 => Do::Undo,
            _ => Do::Redo,
        };
        // (`KRAYUMI_STRESS_OPS`: only these kinds, e.g. "stroke,frame", to narrow one down.
        // New layers are left out unless asked for: both people adding layers while drawing
        // can still stall one app's session thread waiting on the window, 12-21; open)
        let allowed = |d: &Do| {
            std::env::var("KRAYUMI_STRESS_OPS").map_or(!matches!(d, Do::NewLayer), |o| {
                let k = match d {
                    Do::Stroke { .. } => "stroke",
                    Do::Hide => "hide",
                    Do::Undo | Do::Redo => "undo",
                    Do::Frame(_) => "frame",
                    Do::NewLayer => "layer",
                };
                o.split(',').any(|x| x == k)
            })
        };
        let job = |rnd: &mut dyn FnMut(u32) -> u32| loop {
            let d = pick(rnd);
            if allowed(&d) {
                return d;
            }
        };
        let jobs = [job(&mut rnd), job(&mut rnd)];
        log.push((round, jobs));
        // the two at the same moment, point by point, frames between
        let mut apps = [&mut host, &mut guest];
        for (a, job) in apps.iter_mut().zip(jobs) {
            match job {
                Do::Stroke { eraser, x, y, .. } => {
                    a.s.tool = if eraser { Tool::Eraser } else { Tool::Brush };
                    pen(a, Phase::Down, x, y, 0);
                }
                Do::Hide => {
                    if let Some(i) = own_row(a) {
                        a.s.layers[i].visible = !a.s.layers[i].visible;
                    }
                }
                Do::Undo => a.s.actions.push(Action::Undo),
                Do::Redo => a.s.actions.push(Action::Redo),
                Do::Frame(f) => a.s.actions.push(Action::GoToFrame(f)),
                Do::NewLayer => a.s.actions.push(Action::NewLayer),
            }
        }
        for i in 1..40u32 {
            for (a, job) in apps.iter_mut().zip(jobs) {
                if let Do::Stroke { x, y, dx, dy, .. } = job {
                    let t = i as f32;
                    pen(a, Phase::Move, x + t * (6.0 + dx), y + t * dy * 3.0, i * 8);
                }
                a.tick();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        for (a, job) in apps.iter_mut().zip(jobs) {
            if let Do::Stroke { x, y, dx, dy, .. } = job {
                pen(
                    a,
                    Phase::Up,
                    x + 40.0 * (6.0 + dx),
                    y + 40.0 * dy * 3.0,
                    330,
                );
            }
            a.tick();
        }
    }
    // quiet: the checks (both kinds) have their go, then everything has arrived
    settle(&mut [&mut host, &mut guest], 6000);
    same(&mut host, &mut guest, "after the stress");
    for (who, a) in [("host", &mut host), ("guest", &mut guest)] {
        let off = a.shown_vs_kept();
        assert!(
            off.is_empty(),
            "{who}: what shows differs from what's kept: {off:?}; {} rounds: {log:?}",
            rounds
        );
        eprintln!(
            "{who}: {} tiles put right from the GPU, {} layers put right from their drawer",
            a.e.gpu_mended, a.e.together.stats.mended
        );
    }
}

/// A room on a server (S17-T06): a session moved into it goes on when whoever started it
/// leaves; empty, it's kept on disk; opened again another day, the project's all there and
/// can be drawn on; what was drawn is recorded.
#[test]
fn a_room_keeps_the_project_between_sessions() {
    use crate::room::{Room, read_kept};
    let _one = one_at_a_time();
    let dir = crate::paths::test_root().join("room-between-sessions");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ask = |adopt: Option<String>| {
        let a = crate::room::Ask {
            name: "Studio".into(),
            limit: 12,
            adopt,
            idle: 600,
            offline: true,
        };
        std::fs::write(dir.join("room.json"), serde_json::to_string(&a).unwrap()).unwrap();
    };
    // (the room beside the apps, turn by turn)
    fn with(
        room: &mut Room,
        apps: &mut [&mut App],
        secs: u64,
        what: &str,
        done: impl Fn(&Room, &[&mut App]) -> bool,
    ) {
        let t = Instant::now();
        while !done(room, apps) {
            assert!(
                t.elapsed() < Duration::from_secs(secs * SLOW),
                "timed out: {what}{}",
                state_of(&apps.iter().map(|a| &**a).collect::<Vec<_>>())
            );
            assert!(room.turn().unwrap(), "{what}: the room stays");
            for a in apps.iter_mut() {
                a.tick();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let people = |r: &Room| r.s.together.info.as_ref().map_or(0, |i| i.members.len());

    let mut ana = App::new("Ana");
    ana.e.together.auto = Some(Start::Host);
    until(&mut [&mut ana], 20, "hosting", |a| a[0].e.together.synced());
    ana.stroke(500.0);
    settle(&mut [&mut ana], 200);
    let drawn = ana.picture();
    let shared = ana.shared();

    // the room takes it in; Ana comes back to it as a guest
    ask(Some(ana.s.together.info.as_ref().unwrap().invite.clone()));
    let mut room = Room::open(&dir).unwrap();
    with(&mut room, &mut [&mut ana], 30, "the room has it", |r, _| {
        r.e.together.synced()
    });
    with(&mut room, &mut [&mut ana], 30, "kept on disk", |_, _| {
        read_kept(&dir).unwrap().is_some()
    });
    let invite = room.s.together.info.as_ref().unwrap().invite.clone();
    super::move_to_room(&mut ana.e, &mut ana.s, "kr-test", &invite);
    with(
        &mut room,
        &mut [&mut ana],
        40,
        "Ana's back in the room",
        |r, a| {
            a[0].e.together.synced()
                && r.s.together.info.as_ref().is_some_and(|i| i.host)
                && !a[0].s.together.info.as_ref().unwrap().host
        },
    );
    assert_eq!(ana.shared(), shared, "the room adds no layer of its own");
    let w = ana.e.painter.width() as usize;
    assert_eq!(
        differ(&ana.picture(), &drawn, w).0,
        0,
        "nothing lost on the way"
    );

    // her layers are still hers: what she draws now reaches the room
    let before = room.e.together.received();
    ana.stroke(650.0);
    with(&mut room, &mut [&mut ana], 20, "her stroke", |r, _| {
        r.e.together.received() > before
    });
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(5200) {
        assert!(room.turn().unwrap());
        ana.tick();
        if t.elapsed().as_millis() % 900 < 10 {
            ana.stroke(700.0 + t.elapsed().as_millis() as f32 / 60.0);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let last = ana.picture();

    // everyone goes; the room is kept, and shuts
    super::leave(&mut ana.e, &mut ana.s, None);
    let t = Instant::now();
    while people(&room) > 1 {
        assert!(t.elapsed() < Duration::from_secs(30 * SLOW), "she's gone");
        assert!(room.turn().unwrap());
        std::thread::sleep(Duration::from_millis(2));
    }
    room.turn().unwrap();
    room.close().unwrap();
    let rec = std::fs::read_dir(dir.join("recordings"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let r: crate::room::Recording =
        serde_json::from_slice(&std::fs::read(rec.join("recording.json")).unwrap()).unwrap();
    assert!(r.frames >= 3 && r.people == ["Ana"], "{r:?}");
    assert!(rec.join(format!("{:06}.jpg", r.frames)).exists());

    // another day: the room opens from the disk, and someone else finds it all there
    ask(None);
    let mut room = Room::open(&dir).unwrap();
    let t = Instant::now();
    while !room.e.together.synced() {
        assert!(t.elapsed() < Duration::from_secs(30 * SLOW), "it opens");
        assert!(room.turn().unwrap());
        std::thread::sleep(Duration::from_millis(2));
    }
    // (its address changed with the restart: the website gives the invite as it is now)
    let invite = room.s.together.info.as_ref().unwrap().invite.clone();
    let mut ben = App::new("Ben");
    super::enter_room(&mut ben.e, &mut ben.s, "kr-test", &invite);
    with(&mut room, &mut [&mut ben], 40, "Ben's in", |_, a| {
        a[0].e.together.synced() && a[0].shared() == shared + 1
    });
    ben.s.frame = ana.s.frame;
    let t = Instant::now();
    while differ(&ben.picture(), &last, w).0 > 0 {
        assert!(
            t.elapsed() < Duration::from_secs(SAME_WITHIN),
            "the project as it was left: {:?}",
            differ(&ben.picture(), &last, w)
        );
        room.turn().unwrap();
        ben.tick();
    }
    // Ana comes back too, to her own layers, and what she draws then counts
    if let Some(saved) = ana.e.together.saved.clone() {
        assert!(saved.room, "it's the room she comes back to");
    }
    super::back_to_room(&mut ana.e, &mut ana.s, "kr-test", &invite);
    with(
        &mut room,
        &mut [&mut ben, &mut ana],
        40,
        "Ana's in",
        |_, a| a[1].e.together.synced(),
    );
    ana.s.frame = ben.s.frame;
    ana.stroke(300.0);
    let t = Instant::now();
    loop {
        let (a, b) = (ana.picture(), ben.picture());
        if differ(&a, &b, w).0 == 0 && differ(&a, &last, w).0 > 0 {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(SAME_WITHIN),
            "her new stroke reaches Ben"
        );
        room.turn().unwrap();
        ana.tick();
        ben.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    super::leave(&mut ana.e, &mut ana.s, None);
    super::leave(&mut ben.e, &mut ben.s, None);
    room.close().unwrap();
}

/// Presses the pen and draws part of a stroke, without lifting it.
fn half_a_stroke(a: &mut App, y: f32) {
    a.s.tool = Tool::Brush;
    let at = |x: f32, ms: u32| Sample {
        x,
        y,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms,
    };
    a.e.pointer(&mut a.s, Phase::Down, at(300.0, 0));
    for i in 1..40 {
        a.e.pointer(&mut a.s, Phase::Move, at(300.0 + i as f32 * 8.0, i * 4));
    }
}

fn lift(a: &mut App, y: f32) {
    a.e.pointer(
        &mut a.s,
        Phase::Up,
        Sample {
            x: 620.0,
            y,
            pressure: 0.8,
            tilt: (0.0, 0.0),
            ms: 170,
        },
    );
}

/// Two blank frames of the layer this app draws on, well apart: a stroke on one starts a
/// drawing of its own there.
fn frame_apart(a: &App) -> (u32, u32) {
    let t = &a.s.sheet.tracks[a.s.active_layer];
    let free: Vec<u32> = (0..a.s.frames).filter(|f| t.drawing_at(*f) == 0).collect();
    let far = *free.last().expect("a blank frame on their own layer");
    let near = *free.first().unwrap();
    assert!(far > near + 4, "two blank frames well apart: {free:?}");
    (near, far)
}

/// Someone on another frame: their stroke isn't seen here as they draw it, nor their
/// cursor; both are on their frame, and the finished drawing is there for everyone.
#[test]
fn strokes_and_cursors_show_only_on_their_own_frame() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = animating_together();
    let (here, there) = frame_apart(&guest);
    let (sc, cut) = (host.s.cuts.scene, host.s.cuts.cut);
    host.s.actions.push(Action::GoToFrame(here));
    guest.s.actions.push(Action::GoToFrame(there));
    until(
        &mut [&mut host, &mut guest],
        20,
        "each knows where the other is",
        |a| {
            a[0].s.together.people.first().and_then(|p| p.at) == Some((sc, cut, there))
                && a[1].s.together.people.first().and_then(|p| p.at) == Some((sc, cut, here))
        },
    );
    assert!(!host.s.together.people[0].with_you, "not on this frame");
    let before = host.picture();
    let w = host.e.painter.width() as usize;

    half_a_stroke(&mut guest, 700.0);
    until(&mut [&mut host, &mut guest], 20, "the live stroke", |a| {
        a[0].e.together.stats.edits.iter().any(|x| x.kind == "live")
    });
    settle(&mut [&mut host, &mut guest], 150);
    assert_eq!(
        differ(&before, &host.picture(), w).0,
        0,
        "their stroke isn't on this frame"
    );
    assert!(!host.s.together.people[0].with_you);

    // over to their frame while they draw: there it is, and their cursor with it
    host.s.actions.push(Action::GoToFrame(there));
    settle(&mut [&mut host, &mut guest], 150);
    let with = host.picture();
    assert!(host.s.together.people[0].with_you);
    host.s.actions.push(Action::GoToFrame(here));
    settle(&mut [&mut host, &mut guest], 150);
    assert_eq!(differ(&before, &host.picture(), w).0, 0, "and gone again");

    // finished: on their frame, for both
    lift(&mut guest, 700.0);
    settle(&mut [&mut host, &mut guest], 300);
    assert_eq!(differ(&before, &host.picture(), w).0, 0);
    host.s.actions.push(Action::GoToFrame(there));
    settle(&mut [&mut host, &mut guest], 100);
    same(&mut host, &mut guest, "the drawing is on their frame");
    assert!(
        differ(&before, &with, w).0 > 0,
        "it was seen there as it was drawn"
    );
}

/// A drawing held over several frames shows on all of them, so a stroke on it does too.
#[test]
fn a_stroke_on_a_held_drawing_shows_on_every_frame_its_held() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = animating_together();
    let (at, _) = frame_apart(&guest);
    guest.s.actions.push(Action::GoToFrame(at));
    settle(&mut [&mut host, &mut guest], 50);
    guest.stroke(700.0);
    settle(&mut [&mut host, &mut guest], 100);
    for _ in 0..2 {
        guest.s.actions.push(Action::Other(
            crate::shell::engine::frames::ops::HOLD_LONGER.into(),
        ));
        settle(&mut [&mut host, &mut guest], 100);
    }
    let own = guest.s.sheet.tracks[guest.s.active_layer].layer;
    let lid = guest.e.together.lid_of(own).unwrap().clone();
    until(&mut [&mut host, &mut guest], 20, "held there too", |a| {
        let l = a[0]
            .e
            .together
            .view
            .ids
            .iter()
            .find(|(k, _)| *k == lid)
            .map(|x| x.1);
        a[0].s.sheet.tracks.iter().any(|t| {
            Some(t.layer) == l && t.drawing_at(at) != 0 && t.drawing_at(at) == t.drawing_at(at + 1)
        })
    });
    host.s.actions.push(Action::GoToFrame(at + 1));
    settle(&mut [&mut host, &mut guest], 150);
    let w = host.e.painter.width() as usize;
    let before = host.picture();
    half_a_stroke(&mut guest, 400.0);
    let t = Instant::now();
    while differ(&before, &host.picture(), w).0 == 0 {
        assert!(
            t.elapsed() < Duration::from_secs(SAME_WITHIN),
            "their stroke on the drawing held here shows as it's drawn"
        );
        host.tick();
        guest.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    host.tick();
    assert!(
        host.s.together.people[0].with_you,
        "and their cursor, while they draw it"
    );
    lift(&mut guest, 400.0);
    settle(&mut [&mut host, &mut guest], 200);
}

/// Going to someone's frame, following them, and going one's own way again.
#[test]
fn going_to_someone_and_following_them() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = animating_together();
    let (ana, ben) = (host.e.together.me.clone(), guest.e.together.me.clone());
    let act = |a: &mut App, op: &str, who: &str| {
        a.s.actions.push(Action::Other(format!("{op}{who}")));
    };
    let (sc, cut) = (host.s.cuts.scene, host.s.cuts.cut);
    let knows =
        |a: &App, f: u32| a.s.together.people.first().and_then(|p| p.at) == Some((sc, cut, f));
    guest.s.actions.push(Action::GoToFrame(5));
    until(&mut [&mut host, &mut guest], 20, "Ben's place", |a| {
        knows(a[0], 5)
    });
    act(&mut host, ops::GO_TO, &ben);
    settle(&mut [&mut host, &mut guest], 50);
    assert_eq!(host.s.frame, 5, "there");
    assert_eq!(host.s.together.follow, None, "only once");

    act(&mut host, ops::FOLLOW, &ben);
    for f in [2, 8] {
        guest.s.actions.push(Action::GoToFrame(f));
        until(&mut [&mut host, &mut guest], 20, "along with Ben", |a| {
            a[0].s.frame == f
        });
    }
    // Ben following Ana back would have them chase each other: he's told
    settle(&mut [&mut host, &mut guest], 200);
    act(&mut guest, ops::FOLLOW, &ana);
    settle(&mut [&mut host, &mut guest], 50);
    assert_eq!(guest.s.together.follow, None);
    assert!(guest.s.together.note.is_some(), "and told why");

    // not in the middle of a stroke
    let own = host
        .s
        .together
        .access
        .iter()
        .position(|x| x.as_ref().is_some_and(|x| x.mine))
        .unwrap();
    host.s.active_layer = own;
    settle(&mut [&mut host, &mut guest], 50);
    half_a_stroke(&mut host, 300.0);
    guest.s.actions.push(Action::GoToFrame(3));
    settle(&mut [&mut host, &mut guest], 250);
    assert_eq!(host.s.frame, 8, "the stroke ends where it began");
    lift(&mut host, 300.0);
    until(&mut [&mut host, &mut guest], 20, "then on", |a| {
        a[0].s.frame == 3
    });

    // moving by hand: on her own again
    host.s.actions.push(Action::GoToFrame(0));
    settle(&mut [&mut host, &mut guest], 100);
    assert_eq!(host.s.together.follow, None);
    guest.s.actions.push(Action::GoToFrame(6));
    until(&mut [&mut host, &mut guest], 20, "Ben's place", |a| {
        knows(a[0], 6)
    });
    assert_eq!(host.s.frame, 0, "she stays");

    // he leaves: no one to follow, no name left
    act(&mut host, ops::FOLLOW, &ben);
    settle(&mut [&mut host, &mut guest], 50);
    guest.s.actions.push(Action::Other(ops::LEAVE.into()));
    until(&mut [&mut host, &mut guest], 20, "Ben gone", |a| {
        a[0].s.together.people.is_empty()
    });
    assert_eq!(host.s.together.follow, None);
}

/// The onion skin with everyone's drawings: the others' layers too, not one's own others.
#[test]
fn the_onion_skin_shows_everyones_drawings() {
    let _one = one_at_a_time();
    let (mut host, mut guest) = animating_together();
    let entries = |a: &App| crate::shell::engine::frames::onion_entries(&a.s).len() / 3;
    let (near, _) = frame_apart(&guest);
    guest.s.actions.push(Action::GoToFrame(near));
    guest.s.onion = true;
    settle(&mut [&mut host, &mut guest], 100);
    assert_eq!(entries(&guest), 0, "nothing of his own yet");
    guest.s.together.everyones = true;
    assert!(entries(&guest) > 0, "Ana's drawings before and after");
    // (left the session: only his own again)
    guest.s.actions.push(Action::Other(ops::LEAVE.into()));
    guest.tick();
    assert_eq!(entries(&guest), 0);
}

// ---- Sketch It (`shell/engine/games`) ----

use crate::shell::engine::games::{self, Said, rules::Phase as Turn};

/// `names` in a game: the first hosts, everyone's a player, nothing started.
fn sketching(names: &[&str]) -> Vec<App> {
    let mut apps = vec![App::new(names[0])];
    apps[0].e.games.wanted = true;
    apps[0].e.together.auto = Some(Start::Host);
    all_until(&mut apps, "the game", |a| a[0].s.games.view.is_some());
    let code = apps[0].s.together.info.as_ref().unwrap().invite.clone();
    for n in &names[1..] {
        let mut g = App::new(n);
        g.e.together.auto = Some(Start::Join(code.clone()));
        apps.push(g);
        let want = apps.len();
        all_until(&mut apps, "everyone in", move |a| {
            a.iter().all(|x| {
                x.e.together.synced()
                    && x.s
                        .games
                        .view
                        .as_ref()
                        .is_some_and(|v| v.players.len() == want)
            })
        });
    }
    apps
}

fn all_until(apps: &mut [App], what: &str, done: impl Fn(&[App]) -> bool) {
    let t = Instant::now();
    while !done(apps) {
        assert!(
            t.elapsed() < Duration::from_secs(20 * SLOW),
            "{what}: {:?}",
            apps.iter()
                .map(|a| (&a.s.games.view, &a.s.games.lines))
                .collect::<Vec<_>>()
        );
        for a in apps.iter_mut() {
            a.tick();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn turn(a: &App) -> (Turn, u32) {
    let v = a.s.games.view.as_ref().unwrap();
    (v.phase, v.turn)
}

fn points(a: &App, name: &str) -> u32 {
    let v = a.s.games.view.as_ref().unwrap();
    v.players.iter().find(|p| p.name == name).unwrap().score
}

/// Whoever's turn it is picks the last of their three words.
fn pick(apps: &mut [App], n: u32) {
    all_until(apps, "words to pick from", |a| {
        a.iter().all(|x| turn(x) == (Turn::Picking, n))
            && a.iter().filter(|x| x.s.games.you.offers.len() == 3).count() == 1
    });
    let i = apps
        .iter()
        .position(|x| !x.s.games.you.offers.is_empty())
        .unwrap();
    let want = apps[i].s.games.you.offers[2].clone();
    apps[i]
        .s
        .actions
        .push(Action::Other(format!("{}2", games::ops::PICK)));
    all_until(apps, "drawing", |a| {
        a.iter().all(|x| turn(x) == (Turn::Drawing, n)) && a[i].s.games.you.word.is_some()
    });
    assert_eq!(
        apps[i].s.games.you.word.as_ref(),
        Some(&want),
        "the one picked"
    );
    assert!(apps.iter().all(|x| x.s.games.you.offers.is_empty()));
}

fn guess(a: &mut App, text: &str) {
    a.s.games.guess = text.into();
    a.s.actions.push(Action::Other(games::ops::GUESS.into()));
}

/// A whole turn and the start of the next: only the drawer knows the word and can draw,
/// everyone sees the drawing, a right guess pays both, and the next page is blank.
#[test]
fn sketch_it_is_played() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben"]);
    let start = Action::Other(games::ops::START.into());
    apps[1].s.actions.push(start.clone());
    apps[1].tick();
    assert_eq!(turn(&apps[1]).0, Turn::Lobby, "only the host starts it");
    apps[0].s.actions.push(start);
    pick(&mut apps, 1);
    let word = apps[0].s.games.you.word.clone().expect("the drawer's word");
    assert!(
        apps[1].s.games.you.word.is_none(),
        "not told to who guesses"
    );
    assert!(!apps[1].s.games.view.as_ref().unwrap().word.contains(&word));
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 300);
    let blank = apps[1].picture();

    // the guesser's pen does nothing; the drawer's shows for both
    apps[1].stroke(500.0);
    assert_eq!(apps[1].picture(), blank, "only the drawer draws");
    apps[0].stroke(500.0);
    let (a, b) = apps.split_at_mut(1);
    same(&mut a[0], &mut b[0], "the drawing's on both");
    assert_ne!(apps[1].picture(), blank, "it's there to guess from");

    guess(&mut apps[1], "zzz");
    all_until(&mut apps, "a wrong guess shows for everyone", |a| {
        a.iter().all(|x| {
            x.s.games
                .lines
                .iter()
                .any(|l| l.what == Said::Guess && l.text == "zzz" && l.who == "Ben")
        })
    });
    // (the drawer can't guess their own)
    guess(&mut apps[0], &word);
    apps[0].tick();
    assert_eq!(points(&apps[0], "Ana"), 0);
    guess(&mut apps[1], &word);
    all_until(&mut apps, "the turn's end", |a| {
        a.iter().all(|x| turn(x) == (Turn::Shown, 1))
    });
    for a in &apps {
        assert_eq!(points(a, "Ben"), 500, "first");
        assert!((100..=500).contains(&points(a, "Ana")), "for drawing it");
        assert_eq!(a.s.games.view.as_ref().unwrap().word, word);
        assert!(
            !a.s.games
                .lines
                .iter()
                .any(|l| l.what == Said::Right && !l.text.is_empty()),
            "the word isn't said"
        );
    }

    pick(&mut apps, 2);
    all_until(&mut apps, "the other one's word", |a| {
        a[1].s.games.you.word.is_some() && a[0].s.games.you.word.is_none()
    });
    let (a, b) = apps.split_at_mut(1);
    same(&mut a[0], &mut b[0], "a blank page for both");
    assert_eq!(apps[0].picture(), blank, "the last drawing's gone");
    all_until(&mut apps, "nothing to save", |a| {
        a.iter().all(|x| !x.s.project.unsaved)
    });

    apps[1]
        .s
        .actions
        .push(Action::Other(games::ops::LEAVE.into()));
    all_until(&mut apps, "over, with one left", |a| {
        turn(&a[0]).0 == Turn::Over && a[1].s.games.view.is_none()
    });
    assert!(apps[1].s.home.shown && !apps[1].e.together.live());
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 100);
    assert!(
        !apps[1].s.project.unsaved,
        "it doesn't ask to save the game"
    );
}

/// The host leaves in the middle of a turn: the next host carries on, with the points.
#[test]
fn sketch_it_goes_on_without_its_host() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben", "Cat"]);
    apps[0]
        .s
        .actions
        .push(Action::Other(games::ops::START.into()));
    pick(&mut apps, 1);
    apps[0]
        .s
        .actions
        .push(Action::Other(games::ops::LEAVE.into()));
    apps[0].tick();
    let _gone = apps.remove(0);
    pick(&mut apps, 2);
    all_until(&mut apps, "the next turn, from a new host", |a| {
        a.iter().all(|x| turn(x) == (Turn::Drawing, 2))
            && a.iter().filter(|x| x.e.games.game.is_some()).count() == 1
            && a.iter().filter(|x| x.s.games.you.word.is_some()).count() == 1
    });
    // (and it's played on: whoever guesses gets their points on both)
    let i = apps
        .iter()
        .position(|x| x.s.games.you.word.is_some())
        .unwrap();
    let word = apps[i].s.games.you.word.clone().unwrap();
    guess(&mut apps[1 - i], &word);
    let name = ["Ben", "Cat"][1 - i];
    all_until(&mut apps, "the points", |a| {
        a.iter().all(|x| points(x, name) == 500)
    });
}

// ---- the other games ----

fn does(a: &mut App, what: String) {
    a.s.actions.push(Action::Other(what));
}

/// `names` in game `kind` (its place in the lobby), started.
fn game_of(names: &[&str], kind: usize) -> Vec<App> {
    let mut apps = sketching(names);
    does(&mut apps[0], format!("{}kind {kind}", games::ops::SET));
    does(&mut apps[0], games::ops::START.into());
    all_until(&mut apps, "it starts", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Drawing && turn(x).1 == 1)
    });
    // (each one's page blank, and the others' away)
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
    apps
}

fn id_of(a: &App) -> String {
    a.s.together.info.as_ref().unwrap().me.id.clone()
}

/// How much of the page is drawn on, in the rows round `y`.
fn drawn_at(a: &mut App, blank: &[u8], y: usize) -> usize {
    let w = a.e.painter.width() as usize;
    let p = a.picture();
    inked(&p, blank, w, y)
}

/// Battle: everyone draws at once, nobody sees anyone else's until the vote; the votes pay.
#[test]
fn battle_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben", "Cat"], 1);
    let blank = apps[0].picture();
    for a in &mut apps {
        assert!(!a.s.games.view.as_ref().unwrap().word.is_empty());
        assert_eq!(a.picture(), blank, "everyone starts with a blank page");
    }
    for (i, a) in apps.iter_mut().enumerate() {
        a.stroke(200.0 + 200.0 * i as f32);
    }
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 600);
    for (i, a) in apps.iter_mut().enumerate() {
        for k in 0..3 {
            let n = drawn_at(a, &blank, 200 + 200 * k);
            assert_eq!(n > 0, i == k, "{i} sees only its own ({k}: {n})");
        }
    }
    for a in &mut apps {
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "every drawing, everywhere", |a| {
        a.iter().all(|x| {
            turn(x).0 == Turn::Voting && x.s.games.pics.len() == 3 && x.s.games.you.yours.is_some()
        })
    });
    // (the same drawings under the same numbers, and three different ones)
    let shown = |a: &App| {
        let v = a.s.games.view.as_ref().unwrap();
        (0..3)
            .map(|n| a.s.games.pics[&games::key(v, n)].rgba.clone())
            .collect::<Vec<_>>()
    };
    let first = shown(&apps[0]);
    assert!(apps.iter().all(|a| shown(a) == first));
    assert!(first[0] != first[1] && first[1] != first[2] && first[0] != first[2]);
    // Ana and Cat for Ben, Ben for Cat
    let n: Vec<u32> = apps.iter().map(|a| a.s.games.you.yours.unwrap()).collect();
    for (from, to) in [(0, 1), (2, 1), (1, 2)] {
        does(&mut apps[from], format!("{}{}", games::ops::VOTE, n[to]));
    }
    all_until(&mut apps, "the result", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Shown)
    });
    for a in &apps {
        let p = [points(a, "Ana"), points(a, "Ben"), points(a, "Cat")];
        assert_eq!(p, [0, 500, 400]);
    }
}

/// Telephone: the next one draws on from the drawing alone, and at the end every step is
/// there for everyone.
#[test]
fn telephone_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben", "Cat"], 2);
    let blank = apps[1].picture();
    assert!(apps[0].s.games.you.word.is_some());
    for i in 0..3 {
        let y = 200 + 200 * i;
        all_until(&mut apps, "their turn", |a| {
            a.iter()
                .all(|x| turn(x) == (Turn::Drawing, i as u32 + 1) && x.s.games.pics.len() >= i)
        });
        settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
        for k in 0..i {
            assert!(
                drawn_at(&mut apps[i], &blank, 200 + 200 * k) > 0,
                "{i} has what {k} drew"
            );
        }
        if i > 0 {
            assert!(apps[i].s.games.you.word.is_none(), "but not the word");
        }
        apps[i].stroke(y as f32);
        settle(&mut apps.iter_mut().collect::<Vec<_>>(), 300);
        assert!(drawn_at(&mut apps[i], &blank, y) > 0);
        for k in (0..3).filter(|k| *k != i) {
            assert_eq!(drawn_at(&mut apps[k], &blank, y), 0, "nobody's looking on");
        }
        does(&mut apps[i], games::ops::DONE.into());
    }
    all_until(&mut apps, "the last one's asked", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Naming)
    });
    guess(&mut apps[2], "a hat");
    all_until(&mut apps, "it shows, with every drawing", |a| {
        a.iter().all(|x| {
            let v = x.s.games.view.as_ref().unwrap();
            v.phase == Turn::Reveal
                && v.said == "a hat"
                && !v.word.is_empty()
                && (0..3).all(|n| x.s.games.pics.contains_key(&games::key(v, n)))
        })
    });
}

/// Spy: exactly one stroke a turn on the page everyone sees, round to the first one again,
/// then the vote and the spy's last guess, and everyone's told; and from its end, another game in the same lobby.
#[test]
fn spy_is_played() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben", "Cat"]);
    // (one round of two strokes each)
    for x in ["kind 3", "rounds 0", "strokes 1"] {
        does(&mut apps[0], format!("{}{x}", games::ops::SET));
    }
    does(&mut apps[0], games::ops::START.into());
    all_until(&mut apps, "everyone told", |a| {
        a.iter().all(|x| turn(x) == (Turn::Drawing, 1))
            && a.iter().filter(|x| x.s.games.you.word.is_some()).count() == 2
            && a.iter().filter(|x| x.s.games.you.spy).count() == 1
    });
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
    let blank = apps[0].picture();
    let spies: Vec<usize> = (0..3).filter(|i| apps[*i].s.games.you.spy).collect();
    assert_eq!(spies.len(), 1);
    let spy = spies[0];
    let word = apps[(spy + 1) % 3].s.games.you.word.clone().unwrap();
    for (i, a) in apps.iter().enumerate() {
        assert_eq!(a.s.games.you.word.is_none(), i == spy);
        assert!(a.s.games.view.as_ref().unwrap().spy.is_empty());
    }
    for n in 0..6 {
        let i = n % 3;
        all_until(&mut apps, "their turn", |a| {
            a.iter().all(|x| turn(x) == (Turn::Drawing, n as u32 + 1))
        });
        // (nothing to submit yet; then a second stroke isn't taken, but the first can be
        // taken back and made again)
        does(&mut apps[i], games::ops::DONE.into());
        apps[i].tick();
        assert_eq!(turn(&apps[i]), (Turn::Drawing, n as u32 + 1));
        let y = 200 + 200 * i + 60 * (n / 3);
        apps[i].stroke(90.0);
        apps[i].stroke(y as f32);
        assert_eq!(drawn_at(&mut apps[i], &blank, y), 0, "one stroke");
        apps[i].s.actions.push(Action::Undo);
        apps[i].tick();
        assert_eq!(drawn_at(&mut apps[i], &blank, 90), 0, "taken back");
        apps[i].stroke(y as f32);
        assert!(drawn_at(&mut apps[i], &blank, y) > 0, "and made again");
        does(&mut apps[i], games::ops::DONE.into());
    }
    all_until(&mut apps, "the vote", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Voting)
    });
    let (a, rest) = apps.split_at_mut(1);
    let (b, c) = rest.split_at_mut(1);
    // (each with the last to draw: their stroke may still be on its way)
    same(&mut a[0], &mut c[0], "one drawing");
    same(&mut b[0], &mut c[0], "for all three");
    for (i, a) in apps.iter_mut().enumerate() {
        let n = [200, 260, 400, 460, 600, 660].map(|y| drawn_at(a, &blank, y));
        assert!(n.iter().all(|n| *n > 0), "everyone's stroke, on {i}: {n:?}");
    }
    let ids: Vec<String> = apps.iter().map(id_of).collect();
    for (i, a) in apps.iter_mut().enumerate() {
        let to = if i == spy { (spy + 1) % 3 } else { spy };
        does(a, format!("{}{}", games::ops::VOTE, ids[to]));
    }
    all_until(&mut apps, "found", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Naming)
    });
    guess(&mut apps[spy], &word);
    all_until(&mut apps, "the spy knew", |a| {
        a.iter().all(|x| {
            let v = x.s.games.view.as_ref().unwrap();
            let told = v.spy == ids[spy] && v.word == word;
            v.phase == Turn::Shown && v.spy_won && v.caught && told
        })
    });
    // (nothing drawn since: what's shown has its time)
    all_until(&mut apps, "the end", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Over)
    });
    // Battle next, then: from a shared page to a private one, all still in the game
    does(&mut apps[0], games::ops::LOBBY.into());
    does(&mut apps[0], format!("{}kind 1", games::ops::SET));
    does(&mut apps[0], games::ops::START.into());
    all_until(&mut apps, "another game", |a| {
        a.iter().all(|x| {
            let v = x.s.games.view.as_ref().unwrap();
            v.phase == Turn::Drawing && v.game == 2
        })
    });
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
    for a in &mut apps {
        assert_eq!(a.picture(), blank, "the spy's drawing is gone");
    }
}

/// Memory: a picture shows, each draws it out of the others' sight, the app scores how alike
/// they are, and whoever's drawing is least like it is out.
#[test]
fn memory_is_played() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben", "Cat"]);
    does(&mut apps[0], format!("{}kind 4", games::ops::SET));
    does(&mut apps[0], games::ops::START.into());
    all_until(&mut apps, "the picture", |a| {
        a.iter().all(|x| turn(x) == (Turn::Looking, 1))
    });
    let before = apps[0].picture();
    apps[0].stroke(300.0);
    assert_eq!(apps[0].picture(), before, "not while it shows");
    all_until(&mut apps, "drawing it", |a| {
        a.iter().all(|x| turn(x) == (Turn::Drawing, 1))
    });
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
    // Ana draws the picture itself, Ben half of it, Cat one line
    let v = apps[0].s.games.view.clone().unwrap();
    let (w, h) = (apps[0].e.painter.width(), apps[0].e.painter.height());
    let lines = games::memory::picture(v.level, v.seed, w as f64, h as f64);
    assert!(
        apps.iter().all(|a| {
            let x = a.s.games.view.as_ref().unwrap();
            (x.level, x.seed) == (v.level, v.seed)
        }),
        "the same picture for everyone"
    );
    let half = lines.len().div_ceil(2);
    for (a, n) in apps.iter_mut().zip([lines.len(), half, 0]) {
        a.s.tool = Tool::Brush;
        for l in &lines[..n] {
            // (a point every few px, as a hand gives them: a jump from corner to corner is
            // smoothed into another shape)
            let mut fine = Vec::new();
            for w in l.windows(2) {
                let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
                let k = (dx.hypot(dy) / 4.0).ceil().max(1.0) as usize;
                for i in 0..k {
                    let t = i as f64 / k as f64;
                    fine.push(drills::svg::pt(w[0].x + dx * t, w[0].y + dy * t));
                }
            }
            fine.extend(l.last().copied());
            let l = &fine;
            let at = |i: usize| Sample {
                x: l[i].x as f32,
                y: l[i].y as f32,
                pressure: 0.8,
                tilt: (0.0, 0.0),
                ms: i as u32 * 8,
            };
            a.e.pointer(&mut a.s, Phase::Down, at(0));
            for i in 1..l.len() {
                a.e.pointer(&mut a.s, Phase::Move, at(i));
            }
            a.e.pointer(&mut a.s, Phase::Up, at(l.len() - 1));
        }
    }
    apps[2].stroke(700.0);
    for a in &mut apps {
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the scores, and every drawing", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Shown && x.s.games.pics.len() == 3)
    });
    let ids: Vec<String> = apps.iter().map(id_of).collect();
    for a in &apps {
        let v = a.s.games.view.as_ref().unwrap();
        let by: Vec<&String> = v.entries.iter().map(|e| &e.by).collect();
        let n: Vec<u32> = v.entries.iter().map(|e| e.votes).collect();
        assert_eq!(by, ids.iter().collect::<Vec<_>>(), "best first: {n:?}");
        assert!(n[0] > 85 && n[0] > n[1] + 5 && n[1] > n[2], "{n:?}");
        assert_eq!(v.loser, ids[2]);
        assert!(v.player(&ids[2]).unwrap().out);
    }
}

// ---- the games after them (`games::{copycat, chain, finish, teams, twist}`) ----

/// A line drawn as a hand would, a point every few px.
fn draw_line(a: &mut App, l: &[drills::svg::Pt]) {
    a.s.tool = Tool::Brush;
    let mut fine = Vec::new();
    for w in l.windows(2) {
        let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
        let k = (dx.hypot(dy) / 4.0).ceil().max(1.0) as usize;
        for i in 0..k {
            let t = i as f64 / k as f64;
            fine.push(drills::svg::pt(w[0].x + dx * t, w[0].y + dy * t));
        }
    }
    fine.extend(l.last().copied());
    let at = |i: usize| Sample {
        x: fine[i].x as f32,
        y: fine[i].y as f32,
        pressure: 0.8,
        tilt: (0.0, 0.0),
        ms: i as u32 * 8,
    };
    a.e.pointer(&mut a.s, Phase::Down, at(0));
    for i in 1..fine.len() {
        a.e.pointer(&mut a.s, Phase::Move, at(i));
    }
    a.e.pointer(&mut a.s, Phase::Up, at(fine.len() - 1));
}

fn view(a: &App) -> &games::rules::View {
    a.s.games.view.as_ref().unwrap()
}

/// Copycat: the picture's there for everyone, and the closest copy gets the most.
#[test]
fn copycat_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben"], 5);
    let v = view(&apps[0]).clone();
    assert_eq!(
        (v.level, v.seed),
        (view(&apps[1]).level, view(&apps[1]).seed)
    );
    let (w, h) = (apps[0].e.painter.width(), apps[0].e.painter.height());
    let lines = games::memory::picture(v.level, v.seed, w as f64, h as f64);
    for l in &lines {
        draw_line(&mut apps[0], l);
    }
    apps[1].stroke(700.0);
    for a in &mut apps {
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the scores, and both drawings", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Shown && x.s.games.pics.len() == 2)
    });
    for a in &apps {
        let (ana, ben) = (points(a, "Ana"), points(a, "Ben"));
        assert!(ana > 85 && ben < ana / 2, "{ana} {ben}");
    }
}

/// Blind Guide: only the guide's app has the picture, and can't draw; what gives it away
/// isn't passed on.
#[test]
fn blind_guide_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben", "Cat"], 8);
    let seed = apps[0].s.games.you.seed.expect("the guide's picture");
    for a in &apps[1..] {
        assert!(a.s.games.you.seed.is_none() && view(a).seed == 0);
    }
    let before = apps[0].picture();
    apps[0].stroke(300.0);
    assert_eq!(apps[0].picture(), before, "the guide doesn't draw");
    let level = view(&apps[0]).level;
    let name = games::memory::names(level, seed).remove(0);
    guess(&mut apps[0], &format!("it's a {name}"));
    let long = "a wide shape at the bottom, and a much smaller one that sits on the top of it";
    guess_after(&mut apps, long);
    all_until(&mut apps, "what the guide said", |a| {
        a.iter()
            .all(|x| x.s.games.lines.iter().any(|l| l.text == long))
    });
    for a in &apps[1..] {
        assert!(!a.s.games.lines.iter().any(|l| l.text.contains(&name)));
    }
    let (w, h) = (apps[0].e.painter.width(), apps[0].e.painter.height());
    for l in games::memory::picture(level, seed, w as f64, h as f64) {
        draw_line(&mut apps[1], &l);
    }
    apps[2].stroke(700.0);
    for a in &mut apps[1..] {
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the scores", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Shown && x.s.games.pics.len() == 2)
    });
    for a in &apps {
        let [g, b, c] = ["Ana", "Ben", "Cat"].map(|n| points(a, n));
        assert!(b > 85 && c < b, "{b} {c}");
        assert!(g.abs_diff((b + c) / 2) <= 1, "the average: {g}");
        assert_eq!(view(a).seed, seed, "it shows now");
    }
}

/// With a photo: it's sent to the guide alone, the round begins once it's there, and the
/// others have it with the scores.
#[test]
fn a_photo_goes_to_whoevers_to_see_it() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben", "Cat"]);
    let img = image::RgbImage::from_fn(900, 600, |x, y| {
        let inside = (300..600).contains(&x) && (150..450).contains(&y);
        image::Rgb(if inside {
            [40, 60, 90]
        } else {
            [230, 220, 200]
        })
    });
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut found = crate::shell::engine::ref_find::Found::default();
    (found.id, found.category) = ("one".into(), "real-life".into());
    (found.credit.title, found.credit.author) = ("Box".into(), "Someone".into());
    let photo = games::photos::ready(&found, "box", png.get_ref()).unwrap();
    // (Ben guides second: a photo that comes over the network)
    does(&mut apps[0], format!("{}kind 8", games::ops::SET));
    apps[0].tick();
    let now = Instant::now();
    for _ in 0..2 {
        let g = apps[0].e.games.game.as_mut().unwrap();
        assert!(!g.photo_came(photo.clone(), now));
    }
    does(&mut apps[0], games::ops::START.into());
    for round in 0..2usize {
        all_until(&mut apps, "the guide has it, and they draw", |a| {
            a.iter()
                .all(|x| turn(x) == (Turn::Drawing, round as u32 + 1))
        });
        let key = view(&apps[0]).photo.clone();
        for (i, a) in apps.iter().enumerate() {
            assert_eq!(a.s.games.pics.contains_key(&key), i == round, "{i}");
            assert_eq!(a.s.games.you.credit.contains("Someone"), i == round);
            assert!(view(a).credit.is_empty() && view(a).picture.is_empty());
        }
        guess(&mut apps[round], "it's a BOX");
        settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
        for (i, a) in apps.iter().enumerate() {
            assert!(i == round || !a.s.games.lines.iter().any(|l| l.text.contains("BOX")));
        }
        for i in (0..3).filter(|i| *i != round) {
            apps[i].stroke(300.0);
            does(&mut apps[i], games::ops::DONE.into());
        }
        all_until(&mut apps, "everyone sees it", |a| {
            a.iter().all(|x| {
                let v = view(x);
                let has = x.s.games.pics.contains_key(&key);
                v.phase == Turn::Shown && has && v.picture == "box" && !v.credit.is_empty()
            })
        });
    }
}

/// The guide's next words, once the last ones are taken in.
fn guess_after(apps: &mut [App], text: &str) {
    all_until(apps, "told that it gives it away", |a| {
        let l = &a[0].s.games.lines;
        l.iter()
            .any(|l| l.what == Said::Note && l.text.starts_with("That gives"))
    });
    guess(&mut apps[0], text);
}

/// Mashup: the pages go round, each with only the edge of the part above, and at the end
/// everyone has every part.
#[test]
fn mashup_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben"], 6);
    let blank = apps[0].picture();
    let h = apps[0].e.painter.height() as usize;
    let edge = (h as f32 * games::chain::EDGE).round() as usize;
    for part in 0..3u32 {
        all_until(&mut apps, "the next part", |a| {
            a.iter().all(|x| turn(x) == (Turn::Drawing, part + 1))
        });
        settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
        for a in &mut apps {
            // (the last one's low line comes out near the top; its other one doesn't show)
            assert_eq!(
                drawn_at(a, &blank, edge - 40) > 0,
                part > 0,
                "the edge, {part}"
            );
            assert_eq!(drawn_at(a, &blank, 400), 0, "and nothing else");
            a.stroke(400.0);
            a.stroke(h as f32 - 40.0);
            does(a, games::ops::DONE.into());
        }
    }
    all_until(&mut apps, "the creatures", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Reveal && x.s.games.pics.len() == 6)
    });
    let v = view(&apps[1]);
    assert_eq!(v.sheets().len(), 2);
    for sheet in v.sheets() {
        let by: Vec<&String> = v.sheet(sheet).iter().map(|p| &p.by).collect();
        assert!(by[0] != by[1] && by[1] != by[2]);
        for p in v.sheet(sheet) {
            let k = games::page_key(v, p.sheet, p.part);
            assert_eq!(apps[0].s.games.pics[&k], apps[1].s.games.pics[&k]);
        }
    }
}

/// Flipbook: the frame before shows faintly, on the page but not in the drawing; a new host
/// carries on.
#[test]
fn flipbook_is_played_and_outlives_its_host() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben", "Cat"], 7);
    let blank = apps[1].picture();
    assert!(apps.iter().all(|a| a.s.games.ghost.is_none()));
    for a in &mut apps {
        a.stroke(200.0);
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the second frame", |a| {
        a.iter()
            .all(|x| turn(x) == (Turn::Drawing, 2) && x.s.games.ghost.is_some())
    });
    for a in &mut apps {
        assert_eq!(a.picture(), blank, "the page itself is blank");
    }
    let (_, g) = apps[1].s.games.ghost.clone().unwrap();
    let most = g.rgba.chunks(4).map(|c| c[3]).max().unwrap();
    assert!(most > 60 && g.rgba[3] == 0, "{most} {}", g.rgba[3]);
    does(&mut apps[0], games::ops::LEAVE.into());
    apps[0].tick();
    let _gone = apps.remove(0);
    all_until(&mut apps, "the same frame, from a new host", |a| {
        a.iter().all(|x| {
            let v = view(x);
            v.phase == Turn::Drawing && v.step == 1 && v.turn > 2
        }) && a.iter().filter(|x| x.e.games.game.is_some()).count() == 1
    });
    assert_eq!(view(&apps[0]).pages.len(), 3, "the first frames are kept");
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 200);
    for a in &mut apps {
        a.stroke(300.0);
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the third", |a| {
        a.iter()
            .all(|x| view(x).phase == Turn::Drawing && view(x).step == 2)
    });
}

/// Finish It: the same squiggle on every page, and in what's voted on.
#[test]
fn finish_it_is_played() {
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben"], 9);
    let (a, b) = (apps[0].picture(), apps[1].picture());
    assert!(a.chunks(4).filter(|p| p[0] < 100).count() > 1000, "there");
    assert_eq!(a, b, "the same one");
    apps[0].stroke(700.0);
    assert_ne!(apps[0].picture(), a, "it's drawn on");
    for a in &mut apps {
        does(a, games::ops::DONE.into());
    }
    all_until(&mut apps, "the vote", |a| {
        a.iter()
            .all(|x| turn(x).0 == Turn::Voting && x.s.games.pics.len() == 2)
    });
    let dark = |p: &games::pictures::Pic| p.rgba.chunks(4).filter(|p| p[0] < 100).count();
    assert!(apps[1].s.games.pics.values().all(|p| dark(p) > 300));
}

/// Sketch It in two teams: each sees its own drawer's page only, and hears its own guesses.
#[test]
fn two_teams_race_for_the_same_word() {
    let _one = one_at_a_time();
    let mut apps = sketching(&["Ana", "Ben", "Cat", "Dan"]);
    does(&mut apps[0], format!("{}extra 1", games::ops::SET));
    does(&mut apps[0], games::ops::START.into());
    all_until(&mut apps, "both drawers told", |a| {
        a.iter().all(|x| turn(x) == (Turn::Drawing, 1))
            && a.iter().filter(|x| x.s.games.you.word.is_some()).count() == 2
    });
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 300);
    let blank = apps[0].picture();
    let v = view(&apps[0]).clone();
    let at = |apps: &[App], id: &str| apps.iter().position(|a| id_of(a) == id).unwrap();
    let drawers = [at(&apps, &v.drawer), at(&apps, &v.drawer2)];
    let word = apps[drawers[0]].s.games.you.word.clone().unwrap();
    assert_eq!(apps[drawers[1]].s.games.you.word.as_ref(), Some(&word));
    let team: Vec<usize> = (0..4)
        .map(|i| v.player(&id_of(&apps[i])).unwrap().team as usize)
        .collect();
    let y = [200usize, 600];
    for t in 0..2 {
        apps[drawers[t]].stroke(y[t] as f32);
    }
    let guesser = |t: usize| {
        (0..4)
            .find(|i| team[*i] == t && !drawers.contains(i))
            .unwrap()
    };
    let t0 = Instant::now();
    while (0..2).any(|t| drawn_at(&mut apps[guesser(t)], &blank, y[t]) == 0) {
        assert!(t0.elapsed() < Duration::from_secs(20 * SLOW), "their own");
        for a in apps.iter_mut() {
            a.tick();
        }
    }
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 800);
    for (i, a) in apps.iter_mut().enumerate() {
        assert!(drawn_at(a, &blank, y[team[i]]) > 0, "{i}: their team's");
        assert_eq!(drawn_at(a, &blank, y[1 - team[i]]), 0, "{i}: not theirs");
    }
    guess(&mut apps[guesser(0)], "zzz");
    all_until(&mut apps, "the team hears it", |a| {
        let heard = |x: &App| x.s.games.lines.iter().any(|l| l.text == "zzz");
        (0..4).filter(|i| team[*i] == 0).all(|i| heard(&a[i]))
    });
    settle(&mut apps.iter_mut().collect::<Vec<_>>(), 300);
    for (i, a) in apps.iter().enumerate() {
        let heard = a.s.games.lines.iter().any(|l| l.text == "zzz");
        assert_eq!(heard, team[i] == 0, "{i}");
    }
    guess(&mut apps[guesser(1)], &word);
    all_until(&mut apps, "the turn's end", |a| {
        a.iter().all(|x| turn(x).0 == Turn::Shown)
    });
    for a in &apps {
        for p in &view(a).players {
            assert_eq!(p.score > 0, p.team == 1);
        }
    }
    // the game over, everything's in sight again
    does(&mut apps[0], games::ops::LEAVE.into());
    all_until(&mut apps[..1], "away", |a| a[0].s.games.view.is_none());
    let layers = apps[0].e.painter.layers();
    assert!(layers.iter().all(|l| l.props.visible));
}

/// A silly rule put in place by hand (which one comes is by lot), on a clean page.
fn rule(a: &mut App, t: games::twist::Twist) {
    a.e.games.game.as_mut().unwrap().view.twist = t;
    a.s.games.view.as_mut().unwrap().twist = t;
    a.s.games.stroke = false;
    a.s.tool = Tool::Brush;
    a.tick();
    let l = a.e.painter.active_layer();
    let none = vec![0u8; (a.e.painter.width() * a.e.painter.height() * 4) as usize];
    a.e.painter.replace_layer_rgba(l, &none, false);
    a.e.painter.clear_history();
}

/// Battle's silly rules, each doing what it says.
#[test]
fn silly_rules_are_kept() {
    use games::twist::{GIANT, Twist};
    let _one = one_at_a_time();
    let mut apps = game_of(&["Ana", "Ben"], 1);
    let a = &mut apps[0];
    let blank = a.picture();
    let size = a.s.brush_scale;

    rule(a, Twist::OneLine);
    a.stroke(200.0);
    a.stroke(400.0);
    assert!(drawn_at(a, &blank, 200) > 0, "one");
    assert_eq!(drawn_at(a, &blank, 400), 0, "and no more");

    rule(a, Twist::NoUndo);
    a.stroke(200.0);
    let drawn = a.picture();
    a.s.actions.push(Action::Undo);
    a.tick();
    a.s.tool = Tool::Eraser;
    assert!(!games::may_draw(&a.s));
    assert_eq!(a.picture(), drawn, "it stays");

    rule(a, Twist::Giant);
    assert!((a.s.brush_px() - GIANT).abs() < 2.0);
    a.s.brush_scale = size;
    a.tick();
    assert!(
        (a.s.brush_px() - GIANT).abs() < 2.0,
        "it can't be made small"
    );

    rule(a, Twist::Circles);
    assert!((a.s.brush_scale - size).abs() < 1e-3, "the size is back");
    a.stroke(200.0);
    assert_eq!(drawn_at(a, &blank, 200), 0, "not with the brush");
    a.s.tool = Tool::Shape;
    a.s.tooling.shape_kind = crate::shell::engine::tools::ShapeKind::Rectangle;
    assert!(!games::may_draw(&a.s));
    a.s.tooling.shape_kind = crate::shell::engine::tools::ShapeKind::Ellipse;
    assert!(games::may_draw(&a.s));

    rule(a, Twist::Mirror);
    let w = a.e.painter.width();
    let line = |x0: f64, x1: f64| [drills::svg::pt(x0, 500.0), drills::svg::pt(x1, 500.0)];
    draw_line(a, &line(100.0, 250.0));
    let p = a.picture();
    let dark = |x: u32| {
        let i = ((500 * w + x) * 4) as usize;
        p[i].abs_diff(blank[i]) > 30
    };
    assert!(dark(w - 175) && !dark(175), "on the other side");
}
