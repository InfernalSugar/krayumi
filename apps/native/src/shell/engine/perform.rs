//! Live performance: a rigged character acted by hand and voice while it's on screen. Each
//! of the rig's sliders can follow one thing: how loud the microphone is (a mouth), a game
//! controller's stick, trigger or button, or a blink that comes by itself. The springy
//! bones swing and what's planted stays, as in the made frames.
//!
//! - **The rules it keeps to:** an input moves the one slider it was given, by as much as
//!   it's pushed, and nothing else. The voice is only its loudness: no words, no mouth
//!   shapes worked out from it. Pads aren't followed (a slider each way does it).
//! - **The stage** is the character's picture (its layer bent, the layers pinned to its
//!   bones, the drawings its sliders swap), drawn small on a thread of its own, so the
//!   window never waits for it.
//! - **Streaming:** while it's live, a page on this computer only (127.0.0.1, its address
//!   carrying a secret) shows the stage with nothing behind it: OBS takes it as a Browser
//!   source. Nothing goes on the network.
//! - **Takes:** Record writes what each slider did as keys from the frame on show, one undo
//!   step, and keeps the voice as a sound there, if asked.
//!
//! Actions: `Perform live…`, `Perform: close`, `Perform: wire <slider> <input|none>`,
//! `Perform: amount <slider> <0.25–4>`, `Perform: live on|off`, `Perform: record`,
//! `Perform: stop`, `Perform: voice on|off`, `Perform: scene on|off`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use krayumi_sound::record::{self, Recorder};
pub use ppstudio::LiveWire;

use super::Engine;
use super::bones::{self, Bone, Dab, Placed, Rig, SliderKey, SpringRun, Tips};
use super::deform::Deformer;
use super::frames;
use crate::devices::{DeviceEvent, Kind};
use crate::state::State;

pub const OPEN: &str = "Perform live…";
pub const CLOSE: &str = "Perform: close";
pub const PREFIX: &str = "Perform: ";
pub const WIRE: &str = "Perform: wire ";
pub const AMOUNT: &str = "Perform: amount ";
pub const LIVE_ON: &str = "Perform: live on";
pub const LIVE_OFF: &str = "Perform: live off";
pub const RECORD: &str = "Perform: record";
pub const STOP: &str = "Perform: stop";

/// What a slider can follow: its name in the file, and as it's shown.
pub const INPUTS: [(&str, &str); 18] = [
    ("mic", "Your voice (loudness)"),
    ("blink", "Blinks by itself"),
    ("axis:0-", "Left stick, left"),
    ("axis:0+", "Left stick, right"),
    ("axis:1-", "Left stick, up"),
    ("axis:1+", "Left stick, down"),
    ("axis:3-", "Right stick, left"),
    ("axis:3+", "Right stick, right"),
    ("axis:4-", "Right stick, up"),
    ("axis:4+", "Right stick, down"),
    ("axis:2+", "Left trigger"),
    ("axis:5+", "Right trigger"),
    ("button:0", "Button A"),
    ("button:1", "Button B"),
    ("button:2", "Button X"),
    ("button:3", "Button Y"),
    ("button:4", "Left bumper"),
    ("button:5", "Right bumper"),
];

/// The stage's longer side at most (px), and how often it's drawn.
pub const STAGE: u32 = 960;
const EVERY: Duration = Duration::from_millis(33);
/// The port the page is on (the next free one if it's taken).
pub const PORT: u16 = 47640;

/// The window ([`State::perform`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PerformUi {
    /// the rigged layer (the painter's id)
    pub layer: u32,
    pub live: bool,
    /// only the character (else the whole picture)
    pub alone: bool,
    /// a take keeps the voice too
    pub voice: bool,
    /// each slider's value now
    pub values: Vec<f32>,
    /// how loud it is (0–1)
    pub level: f32,
    /// a take going on: the frame it started on, and the one it's at
    pub take: Option<(u32, u32)>,
    /// the stage as last drawn: which, its size and pixels
    pub shot: Option<(u64, u32, u32, Arc<Vec<u8>>)>,
    /// the page's address, while it's live
    pub address: Option<String>,
    /// a game controller has been used; what it did since the last frame
    pub pad: bool,
    pub pushed: Vec<(String, f32)>,
    pub note: String,
}

impl Default for PerformUi {
    fn default() -> Self {
        PerformUi {
            layer: 0,
            live: false,
            alone: true,
            voice: true,
            values: Vec::new(),
            level: 0.0,
            take: None,
            shot: None,
            address: None,
            pad: false,
            pushed: Vec::new(),
            note: String::new(),
        }
    }
}

/// The engine's side, while it's live.
#[derive(Default)]
pub struct Perform {
    mic: Option<Recorder>,
    /// where each controller's sticks, triggers and buttons are (0–1 a way)
    pads: BTreeMap<String, f32>,
    /// the springy bones as they swing
    tips: Option<Tips>,
    since: Option<Instant>,
    last: Option<Instant>,
    took: Vec<Vec<(u32, f32)>>,
    began: Option<Instant>,
    stage: Option<(u64, Arc<Stage>)>,
    looked: Option<Instant>,
    artist: Option<Artist>,
    page: Option<Page>,
}

// ---- the inputs ----

/// How open a mouth is for a loudness (a peak, 0–1): on the ear's scale, shut in a quiet
/// room, wide at a raised voice.
pub fn loudness(peak: f32) -> f32 {
    let db = 20.0 * peak.max(1e-5).log10();
    ((db + 42.0) / 32.0).clamp(0.0, 1.0)
}

/// Eyes shut (1) or open (0) at `t` seconds: a quick blink every few seconds, now and then
/// two.
pub fn blink(t: f32) -> f32 {
    let one = |t: f32| {
        // (shut in 60 ms, open again in 120)
        if t < 0.0 {
            0.0
        } else if t < 0.06 {
            t / 0.06
        } else {
            (1.0 - (t - 0.06) / 0.12).max(0.0)
        }
    };
    let k = (t / 3.6).floor();
    let u = t - k * 3.6;
    // (each one at its own moment)
    let r = ((k * 12.9898).sin() * 43_758.547).rem_euclid(1.0);
    let at = 0.4 + r * 2.4;
    one(u - at).max(if r > 0.75 { one(u - at - 0.28) } else { 0.0 })
}

/// A controller's event as how far each way it's pushed: `(control, 0–1)`.
pub fn pushes(kind: &Kind) -> Vec<(String, f32)> {
    match kind {
        Kind::Button { n, pressed } => vec![(format!("button:{n}"), f32::from(*pressed))],
        // (the triggers rest at −1)
        Kind::Axis {
            n: n @ (2 | 5),
            value,
        } => {
            vec![(format!("axis:{n}+"), ((value + 1.0) / 2.0).clamp(0.0, 1.0))]
        }
        Kind::Axis { n, value } => {
            // (a stick's middle is never quite still)
            let v = if value.abs() < 0.12 {
                0.0
            } else {
                (value.abs() - 0.12) / 0.88 * value.signum()
            };
            vec![
                (format!("axis:{n}+"), v.clamp(0.0, 1.0)),
                (format!("axis:{n}-"), (-v).clamp(0.0, 1.0)),
            ]
        }
        Kind::Step { .. } => Vec::new(),
    }
}

/// A controller used while a character's live: it moves the character, not the app. Whether
/// it was taken.
pub fn feed(s: &mut State, ev: &DeviceEvent) -> bool {
    let Some(u) = s.perform.as_mut().filter(|u| u.live && ev.gamepad) else {
        return false;
    };
    u.pad = true;
    u.pushed.extend(pushes(&ev.kind));
    true
}

/// A slider's own wire.
pub fn wire_of(r: &Rig, slider: usize) -> Option<&LiveWire> {
    r.live.iter().find(|w| w.slider as usize == slider)
}

/// Whether a slider can follow an input (not a pad, nor one a bone moves).
pub fn can_follow(sl: &bones::PoseSlider) -> bool {
    !sl.pad && sl.driver.is_none()
}

// ---- the stage ----

/// A picture at the stage's size (straight RGBA8).
type Pic = Arc<Vec<u8>>;

/// How a layer on the stage moves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Still,
    /// the rig's own drawing, bent
    Bent,
    /// pinned to a bone
    Pinned(usize),
}

struct StageLayer {
    id: u32,
    part: Part,
    opacity: f32,
    clip: bool,
    pic: Pic,
}

/// Everything the character's drawn from, small.
struct Stage {
    w: u32,
    h: u32,
    k: f32,
    layers: Vec<StageLayer>,
    /// the drawings the sliders swap in
    swaps: BTreeMap<u32, Pic>,
    bones: Vec<Bone>,
    paint: Vec<Dab>,
    deformers: Vec<Deformer>,
}

/// A pose to draw.
struct Pose {
    placed: Vec<Placed>,
    deform: Vec<Vec<(f32, f32)>>,
    /// layer → the drawing swapped in
    swaps: Vec<(u32, u32)>,
}

/// The rig with its sliders where they're held now.
fn held(r: &Rig, values: &[f32]) -> Rig {
    let mut r = r.clone();
    for w in &r.live {
        let i = w.slider as usize;
        if let (Some(sl), Some(v)) = (r.sliders.get_mut(i), values.get(i))
            && can_follow(sl)
        {
            sl.keys = vec![SliderKey {
                frame: 0,
                at: [v.clamp(0.0, 1.0), 0.0],
                ease: "linear".into(),
            }];
        }
    }
    r
}

fn stage_key(e: &Engine, s: &State, r: &Rig, alone: bool) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(&e.painter.edits().to_le_bytes());
    h.update(&s.frame.to_le_bytes());
    h.update(&[u8::from(alone)]);
    for l in e.painter.layers() {
        h.update(&l.id.to_le_bytes());
        h.update(&[u8::from(l.props.visible)]);
        h.update(&l.props.opacity.to_le_bytes());
    }
    for g in e.painter.groups() {
        h.update(&[u8::from(g.visible)]);
        h.update(&g.opacity.to_le_bytes());
    }
    h.update(format!("{:?}{:?}{:?}{}", r.bones, r.pins, r.paint, r.rest).as_bytes());
    for d in &r.deformers {
        h.update(format!("{:?}{}", d.rest, d.reach).as_bytes());
    }
    for w in r.sliders.iter().flat_map(|sl| &sl.swaps) {
        h.update(w.drawing.as_bytes());
    }
    u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

fn build_stage(e: &mut Engine, s: &State, layer: u32, r: &Rig, alone: bool) -> Stage {
    let (w, h) = (e.painter.width(), e.painter.height());
    let swap_of = |d: &str| d.strip_prefix('D').and_then(|d| d.parse::<u32>().ok());
    let swapped: Vec<(u32, u32)> = r
        .sliders
        .iter()
        .flat_map(|sl| &sl.swaps)
        .filter_map(|x| Some((x.layer, swap_of(&x.drawing)?)))
        .collect();
    let groups: Vec<brush::Group> = e.painter.groups().to_vec();
    // each layer that shows, from the bottom: its drawing on this frame
    let mut want = Vec::new();
    for l in e.painter.layers() {
        let part = if l.id == layer {
            Part::Bent
        } else {
            r.pins.get(&l.id).map_or(Part::Still, |b| Part::Pinned(*b))
        };
        if alone && part == Part::Still && !swapped.iter().any(|x| x.0 == l.id) {
            continue;
        }
        let (mut on, mut opacity) = (l.props.visible && l.props.adjust.is_none(), l.props.opacity);
        let mut g = l.group();
        for _ in 0..groups.len() {
            let Some(gr) = groups.iter().find(|x| x.id == g) else {
                break;
            };
            on &= gr.visible;
            opacity *= gr.opacity;
            g = gr.parent;
        }
        let d = if part == Part::Bent {
            r.rest
        } else {
            s.sheet
                .tracks
                .iter()
                .find(|t| t.layer == l.id)
                .map_or_else(|| e.painter.layer_drawing(l.id), |t| t.drawing_at(s.frame))
        };
        if on {
            want.push((l.id, part, opacity, l.props.clip, d));
        }
    }
    let all: Vec<u32> = want
        .iter()
        .map(|x| x.4)
        .chain(swapped.iter().map(|x| x.1))
        .filter(|d| *d != 0)
        .collect();
    frames::load_drawings(e, &all);
    let (mut sw, mut sh) = (w, h);
    let mut small = |d: u32| -> Pic {
        let (px, a, b) = bones::shrink_rgba(&e.painter.drawing_rgba(d), w, h, STAGE);
        (sw, sh) = (a, b);
        Arc::new(px)
    };
    let layers: Vec<StageLayer> = want
        .into_iter()
        .map(|(id, part, opacity, clip, d)| StageLayer {
            id,
            part,
            opacity,
            clip,
            pic: small(d),
        })
        .collect();
    let swaps = swapped.iter().map(|x| (x.1, small(x.1))).collect();
    let k = sw as f32 / w as f32;
    let at = |p: (f32, f32)| (p.0 * k, p.1 * k);
    Stage {
        w: sw,
        h: sh,
        k,
        layers,
        swaps,
        bones: r
            .bones
            .iter()
            .map(|b| Bone {
                head: at(b.head),
                tail: at(b.tail),
                parent: b.parent,
            })
            .collect(),
        paint: r
            .paint
            .iter()
            .map(|d| (d.0, d.1 * k, d.2 * k, d.3 * k))
            .collect(),
        deformers: r.deformers.clone(),
    }
}

/// A picture turned with a bone about its joint (straight RGBA8).
fn pinned(px: &[u8], (w, h): (u32, u32), p: &Placed) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; w * h * 4];
    let (s, c) = p.turn.sin_cos();
    let get = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0.0; 4];
        }
        let i = (y as usize * w + x as usize) * 4;
        let a = px[i + 3] as f32;
        [
            px[i] as f32 * a,
            px[i + 1] as f32 * a,
            px[i + 2] as f32 * a,
            a,
        ]
    };
    for y in 0..h {
        for x in 0..w {
            // where it comes from: turned back about the joint
            let (dx, dy) = (x as f32 + 0.5 - p.head.0, y as f32 + 0.5 - p.head.1);
            let sx = p.rest_head.0 + dx * c + dy * s - 0.5;
            let sy = p.rest_head.1 - dx * s + dy * c - 0.5;
            let (ix, iy) = (sx.floor(), sy.floor());
            if ix < -1.0 || iy < -1.0 || ix >= w as f32 || iy >= h as f32 {
                continue;
            }
            let (ax, ay) = (sx - ix, sy - iy);
            let (ix, iy) = (ix as i64, iy as i64);
            let q = [
                (get(ix, iy), (1.0 - ax) * (1.0 - ay)),
                (get(ix + 1, iy), ax * (1.0 - ay)),
                (get(ix, iy + 1), (1.0 - ax) * ay),
                (get(ix + 1, iy + 1), ax * ay),
            ];
            let mut v = [0.0f32; 4];
            for (p, k) in q {
                for i in 0..4 {
                    v[i] += p[i] * k;
                }
            }
            if v[3] > 0.5 {
                let o = (y * w + x) * 4;
                for i in 0..3 {
                    out[o + i] = (v[i] / v[3]).round().clamp(0.0, 255.0) as u8;
                }
                out[o + 3] = v[3].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// The stage in a pose (straight RGBA8).
fn draw(st: &Stage, pose: &Pose) -> Vec<u8> {
    let n = (st.w * st.h) as usize;
    // (premultiplied, 0–1)
    let mut out = vec![[0f32; 4]; n];
    // the layer that ones clipped to it are kept inside
    let mut base = vec![0f32; n];
    let k = st.k;
    for l in &st.layers {
        let shown = pose
            .swaps
            .iter()
            .find(|x| x.0 == l.id)
            .and_then(|x| st.swaps.get(&x.1))
            .unwrap_or(&l.pic);
        let px: std::borrow::Cow<[u8]> = match l.part {
            Part::Still => shown.as_slice().into(),
            Part::Pinned(b) => match pose.placed.get(b) {
                Some(p) => pinned(shown, (st.w, st.h), p).into(),
                None => shown.as_slice().into(),
            },
            Part::Bent => bones::bend_picture_with(
                shown,
                (st.w, st.h),
                &st.bones,
                &st.paint,
                &pose.placed,
                &|p| {
                    let q = super::deform::map_all(&st.deformers, &pose.deform, (p.0 / k, p.1 / k));
                    (q.0 * k, q.1 * k)
                },
            )
            .into(),
        };
        for ((o, b), p) in out.iter_mut().zip(&mut base).zip(px.as_chunks::<4>().0) {
            let own = p[3] as f32 / 255.0;
            let mut a = own * l.opacity;
            if l.clip {
                a *= *b;
            } else {
                *b = own;
            }
            if a <= 0.0 {
                continue;
            }
            for i in 0..3 {
                o[i] = p[i] as f32 / 255.0 * a + o[i] * (1.0 - a);
            }
            o[3] = a + o[3] * (1.0 - a);
        }
    }
    let mut px = Vec::with_capacity(n * 4);
    for o in out {
        let a = o[3].max(1e-6);
        for v in &o[..3] {
            px.push((v / a * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        px.push((o[3] * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    px
}

/// A drawn stage: which one it is, its size and its pixels.
#[derive(Clone)]
struct Shot {
    n: u64,
    w: u32,
    h: u32,
    px: Arc<Vec<u8>>,
}

type Shots = Arc<Mutex<Option<Shot>>>;
type Job = Arc<(Mutex<(Option<(Arc<Stage>, Pose)>, bool)>, Condvar)>;

/// The thread that draws: always the newest pose, any it's too late for let go.
struct Artist {
    job: Job,
    shots: Shots,
}

impl Artist {
    fn start() -> Artist {
        let job: Job = Default::default();
        let shots: Shots = Default::default();
        let (j, out) = (job.clone(), shots.clone());
        let _ = std::thread::Builder::new()
            .name("live-stage".into())
            .spawn(move || {
                let mut n = 0;
                loop {
                    let Ok(mut g) = j.0.lock() else { return };
                    let (st, pose) = loop {
                        if g.1 {
                            return;
                        }
                        if let Some(x) = g.0.take() {
                            break x;
                        }
                        let Ok(next) = j.1.wait(g) else { return };
                        g = next;
                    };
                    drop(g);
                    let px = Arc::new(draw(&st, &pose));
                    n += 1;
                    if let Ok(mut o) = out.lock() {
                        *o = Some(Shot {
                            n,
                            w: st.w,
                            h: st.h,
                            px,
                        });
                    }
                }
            });
        Artist { job, shots }
    }

    fn ask(&self, st: Arc<Stage>, pose: Pose) {
        if let Ok(mut g) = self.job.0.lock() {
            g.0 = Some((st, pose));
        }
        self.job.1.notify_one();
    }

    fn newest(&self) -> Option<Shot> {
        self.shots.lock().ok()?.clone()
    }
}

impl Drop for Artist {
    fn drop(&mut self) {
        if let Ok(mut g) = self.job.0.lock() {
            g.1 = true;
        }
        self.job.1.notify_all();
    }
}

// ---- the page OBS shows ----

/// The page's server: this computer only.
struct Page {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
}

const HTML: &str = r#"<!doctype html><meta charset="utf-8"><title>Krayumi live</title>
<style>html,body{margin:0;height:100%;background:transparent;overflow:hidden}
canvas{width:100%;height:100%;object-fit:contain}</style><canvas id="c"></canvas><script>
const c=document.getElementById("c"),x=c.getContext("2d");let n=0;
async function go(){for(;;){try{
const r=await fetch(location.pathname+"/frame?after="+n);
if(r.status===200){n=+r.headers.get("X-Frame");
const w=+r.headers.get("X-Width"),h=+r.headers.get("X-Height"),b=await r.arrayBuffer();
if(c.width!==w||c.height!==h){c.width=w;c.height=h}
x.putImageData(new ImageData(new Uint8ClampedArray(b),w,h),0,0)}
else if(r.status!==204)await new Promise(r=>setTimeout(r,500))}
catch(e){n=0;x.clearRect(0,0,c.width,c.height);await new Promise(r=>setTimeout(r,1000))}}}
go()</script>"#;

/// The most askers at once (OBS, a preview or two).
const MOST_ASKERS: usize = 8;

impl Page {
    fn start(shots: Shots, token: String, port: u16) -> Result<Page, String> {
        let listener = (port..port.saturating_add(10))
            .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
            .or_else(|| TcpListener::bind(("127.0.0.1", 0)).ok())
            .ok_or("no free port on this computer")?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let (halt, key) = (stop.clone(), token.clone());
        std::thread::Builder::new()
            .name("live-page".into())
            .spawn(move || {
                let busy = Arc::new(AtomicUsize::new(0));
                while !halt.load(Ordering::Relaxed) {
                    let Ok((st, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    if busy.fetch_add(1, Ordering::Relaxed) >= MOST_ASKERS {
                        busy.fetch_sub(1, Ordering::Relaxed);
                        continue;
                    }
                    let (shots, key, halt, done) =
                        (shots.clone(), key.clone(), halt.clone(), busy.clone());
                    let ok = std::thread::Builder::new()
                        .name("live-page-answer".into())
                        .spawn(move || {
                            answer(st, &key, &shots, &halt);
                            done.fetch_sub(1, Ordering::Relaxed);
                        });
                    if ok.is_err() {
                        busy.fetch_sub(1, Ordering::Relaxed);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Page { addr, token, stop })
    }

    fn address(&self) -> String {
        format!("http://{}/{}", self.addr, self.token)
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn answer(mut st: TcpStream, token: &str, shots: &Shots, stop: &AtomicBool) {
    let _ = st.set_nonblocking(false);
    let _ = st.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = st.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 << 10 {
        match st.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let target = head
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("GET "))
        .and_then(|l| l.split(' ').next())
        .unwrap_or("");
    let mut say = |status: &str, kind: &str, more: &str, body: &[u8]| {
        let _ = st.write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        );
        let _ = st.write_all(body);
    };
    // (the secret first: without it nothing's said)
    let Some(rest) = target
        .strip_prefix('/')
        .and_then(|t| t.strip_prefix(token))
        .filter(|_| !token.is_empty())
    else {
        return say("404 Not Found", "text/plain", "", b"");
    };
    if rest.is_empty() {
        return say("200 OK", "text/html; charset=utf-8", "", HTML.as_bytes());
    }
    let Some(after) = rest.strip_prefix("/frame?after=") else {
        return say("404 Not Found", "text/plain", "", b"");
    };
    let after: u64 = after.parse().unwrap_or(0);
    // the next one when there is one (a second at most, then asked again)
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        let shot = shots.lock().ok().and_then(|s| s.clone());
        if let Some(sh) = shot.filter(|s| s.n != after) {
            let more = format!(
                "X-Frame: {}\r\nX-Width: {}\r\nX-Height: {}\r\n",
                sh.n, sh.w, sh.h
            );
            return say("200 OK", "application/octet-stream", &more, &sh.px);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    say("204 No Content", "text/plain", "", b"");
}

/// The page's secret: made once and kept, so the address OBS was given stays good.
fn secret() -> String {
    let file = crate::paths::config_dir().join("live-address");
    if let Ok(t) = std::fs::read_to_string(&file) {
        let t = t.trim();
        if t.len() == 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return t.to_string();
        }
    }
    let t = crate::phone::token();
    let _ = std::fs::create_dir_all(crate::paths::config_dir());
    let _ = crate::paths::write_atomic(&file, t.as_bytes());
    t
}

// ---- takes ----

/// A take's samples as keys: those a straight line between its neighbours doesn't give
/// (within `off`) left out.
pub fn thin(v: &[(u32, f32)], off: f32) -> Vec<(u32, f32)> {
    if v.len() < 3 {
        return v.to_vec();
    }
    let (a, b) = (v[0], v[v.len() - 1]);
    let line = |f: u32| a.1 + (b.1 - a.1) * (f - a.0) as f32 / (b.0 - a.0).max(1) as f32;
    let far = v
        .iter()
        .enumerate()
        .map(|(i, p)| (i, (p.1 - line(p.0)).abs()))
        .fold((0, 0.0f32), |m, x| if x.1 > m.1 { x } else { m });
    if far.1 <= off {
        return vec![a, b];
    }
    let mut out = thin(&v[..=far.0], off);
    out.pop();
    out.extend(thin(&v[far.0..], off));
    out
}

fn begin_take(e: &mut Engine, s: &mut State, now: Instant) {
    let f = s.frame;
    let Some(u) = s.perform.as_mut().filter(|u| u.live && u.take.is_none()) else {
        return;
    };
    u.take = Some((f, f));
    u.note.clear();
    e.perform.began = Some(now);
    e.perform.took = vec![Vec::new(); u.values.len()];
    if u.voice
        && let Some(m) = &e.perform.mic
    {
        m.start(now);
    }
}

fn end_take(e: &mut Engine, s: &mut State) {
    let Some(u) = s.perform.as_mut() else { return };
    let Some((from, to)) = u.take.take() else {
        return;
    };
    let (layer, voice) = (u.layer, u.voice);
    e.perform.began = None;
    let took = std::mem::take(&mut e.perform.took);
    let mut n = 0;
    if let Some(r) = s.rigs.get_mut(&layer) {
        let wired: Vec<usize> = r.live.iter().map(|w| w.slider as usize).collect();
        for i in wired {
            let (Some(sl), Some(v)) = (r.sliders.get_mut(i), took.get(i)) else {
                continue;
            };
            if v.is_empty() || !can_follow(sl) {
                continue;
            }
            sl.keys.retain(|k| k.frame < from || k.frame > to);
            for (frame, x) in thin(v, 0.02) {
                if sl.keys.len() < ppstudio::RIG_KEYS_MAX {
                    sl.keys.push(SliderKey {
                        frame,
                        at: [x, 0.0],
                        ease: "linear".into(),
                    });
                    n += 1;
                }
            }
            sl.keys.sort_by_key(|k| k.frame);
        }
    }
    let heard = e.perform.mic.as_ref().map(|m| m.stop()).unwrap_or_default();
    if voice && heard.len() > record::RATE as usize / 10 {
        let shown = std::mem::replace(&mut s.frame, from);
        super::sound::add_sound(e, s, "Live take.wav", record::wav(&heard));
        s.frame = shown;
    }
    s.project.unsaved = true;
    if let Some(u) = s.perform.as_mut() {
        u.note = format!(
            "Kept as {n} keys on frames {} to {}. Open Bones and click Make the frames to draw it.",
            from + 1,
            to + 1
        );
    }
}

// ---- opening, going live ----

/// Opens on the active layer's rig (or the only one).
fn open(s: &mut State) {
    let on = s.sheet.tracks.get(s.active_layer).map(|t| t.layer);
    let layer = on
        .filter(|l| s.rigs.contains_key(l))
        .or_else(|| match s.rigs.len() {
            1 => s.rigs.keys().next().copied(),
            _ => None,
        });
    let Some(layer) = layer else {
        s.project.note =
            "Give the character bones and a slider first (Bones…), then perform it live.".into();
        return;
    };
    s.bones_ui.open = false;
    s.perform = Some(PerformUi {
        layer,
        ..Default::default()
    });
}

/// A made-up microphone (Help's preview, checks): none is ever opened then.
pub fn pretend(e: &mut Engine) {
    e.perform.mic = Some(Recorder::sample_voice());
}

fn go_live(e: &mut Engine, s: &mut State) {
    let Some(u) = s.perform.as_mut().filter(|u| !u.live) else {
        return;
    };
    let Some(r) = s.rigs.get(&u.layer) else {
        return;
    };
    u.note.clear();
    if r.bones.is_empty() {
        u.note = "Draw bones on the character first (Bones…).".into();
        return;
    }
    if r.live.is_empty() {
        u.note = "Give a slider something to follow first.".into();
        return;
    }
    let made_up = e.perform.mic.take().filter(|m| m.is_fake());
    let quiet = made_up.is_some();
    e.perform = Perform {
        mic: made_up,
        ..Default::default()
    };
    if e.perform.mic.is_none() && r.live.iter().any(|w| w.input == "mic") {
        match Recorder::open(None) {
            Ok(m) => e.perform.mic = Some(m),
            Err(err) => u.note = format!("The microphone can't be heard: {err}"),
        }
    }
    let artist = Artist::start();
    // (a preview or a check opens no port)
    if !quiet {
        match Page::start(artist.shots.clone(), secret(), PORT) {
            Ok(p) => {
                u.address = Some(p.address());
                e.perform.page = Some(p);
            }
            Err(err) => u.note = format!("It can't be streamed: {err}"),
        }
    }
    e.perform.artist = Some(artist);
    u.live = true;
    u.values = vec![0.0; r.sliders.len()];
}

fn go_quiet(e: &mut Engine, s: &mut State) {
    end_take(e, s);
    let made_up = e.perform.mic.take().filter(|m| m.is_fake());
    e.perform = Perform {
        mic: made_up,
        ..Default::default()
    };
    if let Some(u) = s.perform.as_mut() {
        u.live = false;
        u.address = None;
        u.level = 0.0;
    }
}

/// Each frame while it's live: the inputs read, the sliders moved, the pose given to be
/// drawn, what's been drawn shown.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    let Some(u) = s.perform.as_ref() else {
        if e.perform.artist.is_some() {
            e.perform = Perform::default();
        }
        return false;
    };
    if !u.live {
        return false;
    }
    let Some(r) = s.rigs.get(&u.layer).cloned() else {
        // (its layer or its bones are gone)
        go_quiet(e, s);
        s.perform = None;
        return true;
    };
    // (its layer deleted, or its rig's drawing gone, while it's live)
    let gone = e.painter.layers().iter().all(|l| l.id != u.layer);
    if gone || r.bones.is_empty() {
        go_quiet(e, s);
        s.perform = None;
        return true;
    }
    if e.perform.last.is_some_and(|t| now < t + EVERY / 2) {
        return false;
    }
    let (layer, alone) = (u.layer, u.alone);
    let p = &mut e.perform;
    let dt = p
        .last
        .map_or(EVERY, |t| now.duration_since(t))
        .min(Duration::from_millis(250))
        .as_secs_f32();
    p.last = Some(now);
    let since = now
        .duration_since(*p.since.get_or_insert(now))
        .as_secs_f32();
    let peak = p.mic.as_ref().map_or(0.0, |m| {
        m.speak(now);
        m.shared.take_peak()
    });
    let failed = p.mic.as_ref().is_some_and(|m| m.failed());
    let Some(u) = s.perform.as_mut() else {
        return false;
    };
    if failed {
        u.note = "The microphone stopped working.".into();
    }
    // (opens at once, closes a little slower: a mouth between words)
    let loud = loudness(peak);
    let ease = |was: f32, to: f32, up: f32, down: f32| {
        let t = if to > was { up } else { down };
        was + (to - was) * (1.0 - (-dt / t).exp())
    };
    u.level = ease(u.level, loud, 0.02, 0.09);
    p.pads.extend(u.pushed.drain(..));
    u.values.resize(r.sliders.len(), 0.0);
    for w in &r.live {
        let Some(v) = u.values.get_mut(w.slider as usize) else {
            continue;
        };
        let k = w.amount.clamp(0.25, 4.0);
        *v = match w.input.as_str() {
            "mic" => (u.level * k).min(1.0),
            "blink" => (blink(since) * k).min(1.0),
            // (a stick isn't jerky: a moment's ease)
            i => {
                let to = p.pads.get(i).copied().unwrap_or(0.0) * k;
                ease(*v, to.min(1.0), 0.04, 0.05)
            }
        };
    }
    // a take: each slider's value on the frame it's come to
    let mut f = s.frame;
    let mut over = false;
    if let (Some((from, _)), Some(began)) = (u.take, p.began) {
        let gone = now.saturating_duration_since(began).as_secs_f64();
        let at = from + (gone * s.fps.max(1) as f64) as u32;
        over = at >= s.frames;
        f = at.min(s.frames.saturating_sub(1)).max(from);
        for (i, v) in u.values.iter().enumerate() {
            let Some(t) = p.took.get_mut(i) else { continue };
            match t.last_mut() {
                Some(l) if l.0 == f => l.1 = *v,
                _ => t.push((f, *v)),
            }
        }
        u.take = Some((from, f));
    }
    let values = u.values.clone();
    // the pose: the sliders as they're held, the springs on from where they were
    let live = held(&r, &values);
    let fps = s.fps.max(1);
    let mut run = SpringRun::resume(
        &live.bones,
        live.drive(),
        &live.springs,
        f,
        fps,
        p.tips.take(),
    );
    run.carry(dt, since);
    let turns = run.turns();
    p.tips = Some(run.into_tips());
    // what it's drawn from, made again when a drawing changed (at most twice a second)
    let due = p.stage.is_none()
        || p.looked
            .is_none_or(|t| now >= t + Duration::from_millis(500));
    if due && !e.is_stroking() {
        e.perform.looked = Some(now);
        let key = stage_key(e, s, &r, alone);
        if e.perform.stage.as_ref().is_none_or(|x| x.0 != key) {
            let st = build_stage(e, s, layer, &r, alone);
            // (loading drawings can count as an edit: as it is now)
            let key = stage_key(e, s, &r, alone);
            e.perform.stage = Some((key, Arc::new(st)));
        }
    }
    let p = &e.perform;
    if let (Some(a), Some((_, st))) = (&p.artist, &p.stage) {
        let lengths = live.drive().lengths(f as f32, live.bones.len());
        let sh = live.shift_on(f);
        a.ask(
            st.clone(),
            Pose {
                placed: bones::pose_full(&st.bones, &turns, &lengths, (sh.0 * st.k, sh.1 * st.k)),
                deform: live.deform_on(f, &turns),
                swaps: bones::slider_swaps_in(&live, f, &turns),
            },
        );
        if let (Some(u), Some(x)) = (s.perform.as_mut(), a.newest())
            && u.shot.as_ref().is_none_or(|o| o.0 != x.n)
        {
            u.shot = Some((x.n, x.w, x.h, x.px));
        }
    }
    if over {
        end_take(e, s);
    }
    true
}

pub fn next_tick_at(e: &Engine, s: &State) -> Option<Instant> {
    s.perform
        .as_ref()
        .filter(|u| u.live)
        .map(|_| e.perform.last.map_or_else(Instant::now, |t| t + EVERY))
}

/// Whether `name` was one of its actions.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        go_quiet(e, s);
        open(s);
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let (word, arg) = rest.split_once(' ').unwrap_or((rest, ""));
    let layer = s.perform.as_ref().map_or(0, |u| u.layer);
    match (word, arg) {
        ("close", _) => {
            go_quiet(e, s);
            s.perform = None;
        }
        ("live", "on") => go_live(e, s),
        ("live", _) => go_quiet(e, s),
        ("record", _) => {
            // (from the last moment it was drawn: a preview's clock is its own)
            let now = e.perform.last.unwrap_or_else(Instant::now);
            begin_take(e, s, now);
        }
        ("stop", _) => end_take(e, s),
        ("voice", v) => {
            if let Some(u) = s.perform.as_mut() {
                u.voice = v == "on";
            }
        }
        ("scene", v) => {
            if let Some(u) = s.perform.as_mut() {
                u.alone = v != "on";
            }
        }
        ("wire" | "amount", _) => {
            let (i, v) = arg.split_once(' ').unwrap_or((arg, ""));
            if let (Some(r), Ok(i)) = (s.rigs.get_mut(&layer), i.parse::<usize>())
                && r.sliders.get(i).is_some_and(can_follow)
            {
                let was = wire_of(r, i).map_or(1.0, |w| w.amount);
                if word == "amount" {
                    if let (Ok(k), Some(w)) = (
                        v.parse::<f32>(),
                        r.live.iter_mut().find(|w| w.slider as usize == i),
                    ) && k.is_finite()
                    {
                        w.amount = k.clamp(0.25, 4.0);
                    }
                } else {
                    r.live.retain(|w| w.slider as usize != i);
                    if INPUTS.iter().any(|x| x.0 == v) {
                        r.live.push(LiveWire {
                            slider: i as u32,
                            input: v.into(),
                            amount: was,
                        });
                        r.live.sort_by_key(|w| w.slider);
                    }
                    s.project.unsaved = true;
                    // (the voice wanted only now: heard from now)
                    if v == "mic"
                        && s.perform.as_ref().is_some_and(|u| u.live)
                        && e.perform.mic.is_none()
                    {
                        match Recorder::open(None) {
                            Ok(m) => e.perform.mic = Some(m),
                            Err(err) => {
                                if let Some(u) = s.perform.as_mut() {
                                    u.note = format!("The microphone can't be heard: {err}");
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;

    #[test]
    fn a_voice_opens_the_mouth_and_a_quiet_room_doesnt() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(0.005), 0.0);
        assert!((0.3..0.8).contains(&loudness(0.05)));
        assert!(loudness(0.4) > 0.95);
    }

    #[test]
    fn blinks_are_short_and_come_every_few_seconds() {
        let v: Vec<f32> = (0..6000).map(|k| blink(k as f32 * 0.01)).collect();
        let shut = v.iter().filter(|x| **x > 0.5).count() as f32 / v.len() as f32;
        assert!((0.01..0.08).contains(&shut), "{shut}");
        let blinks = v.windows(2).filter(|w| w[0] <= 0.5 && w[1] > 0.5).count();
        assert!((14..30).contains(&blinks), "{blinks} in a minute");
    }

    #[test]
    fn sticks_and_triggers_push_one_way_each() {
        let ax = |n, value| pushes(&Kind::Axis { n, value });
        assert_eq!(
            ax(0, 1.0),
            [("axis:0+".into(), 1.0), ("axis:0-".into(), 0.0)]
        );
        assert_eq!(ax(0, -1.0)[1].1, 1.0);
        assert_eq!(ax(1, 0.08)[0].1, 0.0, "a stick at rest is still");
        assert_eq!(ax(2, -1.0), [("axis:2+".into(), 0.0)], "a trigger let go");
        assert_eq!(ax(5, 1.0)[0].1, 1.0);
    }

    #[test]
    fn a_takes_keys_keep_its_shape_in_fewer_keys() {
        let v: Vec<(u32, f32)> = (0..60)
            .map(|f| (f, (f as f32 * 0.21).sin().max(0.0)))
            .collect();
        let k = thin(&v, 0.02);
        assert!(k.len() < 40, "{}", k.len());
        for (f, x) in &v {
            let i = k.iter().rposition(|p| p.0 <= *f).unwrap().min(k.len() - 2);
            let (a, b) = (k[i], k[i + 1]);
            let y = a.1 + (b.1 - a.1) * (f - a.0) as f32 / (b.0 - a.0) as f32;
            assert!((x - y).abs() < 0.021, "frame {f}");
        }
        assert_eq!(thin(&[(3, 0.5)], 0.02), [(3, 0.5)]);
    }

    /// A character with an arm slider and a mouth slider, live on a made-up voice.
    fn live() -> (Engine, State, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        s.onion = false;
        s.fps = 24;
        s.frame = 0;
        let mut e = Engine::new(400, 320);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        s.active_layer = li;
        let layer = s.sheet.tracks[li].layer;
        let d = s.sheet.tracks[li].drawing_at(0);
        let mut px = vec![0u8; 400 * 320 * 4];
        for y in 90..110 {
            for x in 100..300 {
                let i = (y * 400 + x) * 4;
                px[i..i + 4].copy_from_slice(&[200, 30, 30, 255]);
            }
        }
        frames::load_drawings(&mut e, &[d]);
        e.painter.put_drawing(d, &px);
        for a in [
            bones::OPEN.to_string(),
            format!("{}100 100 200 100", bones::ADD),
            format!("{}200 100 300 100", bones::ADD),
            format!("{}slider", bones::SLIDER_NEW),
            format!("{}0 1 0 0 1.5707", bones::SLIDER_POSE),
            format!("{}slider", bones::SLIDER_NEW),
            format!("{}1 1 0 0.3 0", bones::SLIDER_POSE),
            OPEN.into(),
            format!("{WIRE}0 axis:0+"),
            format!("{WIRE}1 mic"),
        ] {
            assert!(e.apply(&mut s, &Action::Other(a)));
            e.tick(&mut s, Instant::now());
        }
        pretend(&mut e);
        e.apply(&mut s, &Action::Other(LIVE_ON.into()));
        assert!(s.perform.as_ref().unwrap().live);
        (e, s, layer)
    }

    fn pad(value: f32) -> DeviceEvent {
        DeviceEvent {
            device: "Pad".into(),
            gamepad: true,
            kind: Kind::Axis { n: 0, value },
        }
    }

    #[test]
    fn a_stick_and_a_voice_move_the_character_and_a_take_is_kept() {
        let (mut e, mut s, layer) = live();
        let keys = s.rigs[&layer].keys.clone();
        assert!(feed(&mut s, &pad(1.0)), "the stick is the character's");
        let mut now = Instant::now();
        begin_take(&mut e, &mut s, now);
        let mut spoke = 0.0f32;
        for k in 0..45 {
            if k == 25 {
                feed(&mut s, &pad(0.0));
            }
            now += Duration::from_millis(33);
            tick(&mut e, &mut s, now);
            spoke = spoke.max(s.perform.as_ref().unwrap().values[1]);
        }
        assert!(spoke > 0.4, "the voice was heard: {spoke}");
        // the stage: drawn, see-through behind the character, the arm where it's posed
        let t = Instant::now();
        while s.perform.as_ref().unwrap().shot.is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
            now += Duration::from_millis(33);
            tick(&mut e, &mut s, now);
        }
        let (_, w, h, px) = s.perform.as_ref().unwrap().shot.clone().unwrap();
        assert_eq!((w, h), (400, 320));
        assert_eq!(px[3], 0, "nothing behind it");
        let most = px.as_chunks::<4>().0.iter().max_by_key(|p| p[3]).unwrap();
        assert!(most[3] > 100 && most[0] > 150, "{most:?}");
        e.apply(&mut s, &Action::Other(STOP.into()));
        e.tick(&mut s, now);
        let r = &s.rigs[&layer];
        assert_eq!(r.keys, keys, "the body's keys aren't touched");
        let v = |f: f32| bones::slider_value(&r.sliders[0], f).0;
        assert!(v(12.0) > 0.95 && v(33.0) < 0.05, "{} {}", v(12.0), v(33.0));
        assert!(!r.sliders[1].keys.is_empty());
        // one undo step
        e.apply(&mut s, &Action::Undo);
        e.tick(&mut s, now);
        assert!(s.rigs[&layer].sliders[0].keys.is_empty());
        // off: the stick is the app's again
        e.apply(&mut s, &Action::Other(LIVE_OFF.into()));
        assert!(!feed(&mut s, &pad(1.0)));
    }

    #[test]
    fn pads_and_driven_sliders_arent_followed_and_odd_inputs_are_turned_away() {
        let (mut e, mut s, layer) = live();
        for a in [
            format!("{}pad", bones::SLIDER_NEW),
            format!("{}1 0 0 1", bones::SLIDER_DRIVE),
            format!("{WIRE}2 mic"),
            format!("{WIRE}0 axis:99+"),
            format!("{WIRE}77 mic"),
        ] {
            e.apply(&mut s, &Action::Other(a));
        }
        assert!(s.rigs[&layer].live.iter().all(|w| w.slider == 1));
        // its layer's rig gone while it's live: it stops, no fuss
        s.rigs.clear();
        tick(&mut e, &mut s, Instant::now() + Duration::from_secs(1));
        assert!(s.perform.is_none() && e.perform.artist.is_none());
    }

    #[test]
    fn the_page_is_this_computers_only_and_needs_its_secret() {
        let shots: Shots = Default::default();
        *shots.lock().unwrap() = Some(Shot {
            n: 7,
            w: 1,
            h: 1,
            px: Arc::new(vec![1, 2, 3, 4]),
        });
        let p = Page::start(shots, "abc123".into(), 0).unwrap();
        assert!(p.addr.ip().is_loopback());
        let ask = |path: &str| {
            let mut st = TcpStream::connect(p.addr).unwrap();
            st.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
                .unwrap();
            let mut v = Vec::new();
            let _ = st.read_to_end(&mut v);
            v
        };
        assert!(ask("/").starts_with(b"HTTP/1.1 404"));
        assert!(ask("/frame?after=0").starts_with(b"HTTP/1.1 404"));
        assert!(ask("/abc123").starts_with(b"HTTP/1.1 200"));
        let f = ask("/abc123/frame?after=0");
        assert!(f.starts_with(b"HTTP/1.1 200") && f.ends_with(&[1, 2, 3, 4]));
        assert!(String::from_utf8_lossy(&f).contains("X-Frame: 7"));
        assert!(ask("/abc123/frame?after=7").starts_with(b"HTTP/1.1 204"));
    }
}
