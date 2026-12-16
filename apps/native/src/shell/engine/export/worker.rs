//! The export off the window thread: a renderer with its own painter (the layers as they
//! were when the export started, the drawings as the window copies them in) makes each
//! frame; a writer puts them in the file (`crates/export`: FFmpeg, GIF, PNG). The two
//! overlap: a frame renders while the one before it is being written.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brush::{DrawingCopy, LayerProps, Painter, TileBuffers};

use super::{Format, resize};

/// A layer as the export renders it.
pub struct LayerSetup {
    /// the window painter's id (the plan's pairs name it)
    pub id: u32,
    pub props: LayerProps,
    /// its mask, copied (None: it has none)
    pub mask: Option<DrawingCopy>,
}

/// What to write.
pub struct Job {
    pub format: Format,
    /// the drawing's print resolution, pixels an inch (None: none set)
    pub dpi: Option<f64>,
    pub path: PathBuf,
    /// the document's size, and the file's
    pub doc: (u32, u32),
    pub out: (u32, u32),
    pub fps: u32,
    pub transparent: bool,
    /// plan frames, and output frames in all
    pub frames: u32,
    pub total: u32,
    /// bottom first
    pub layers: Vec<LayerSetup>,
    /// layers merged into one before the first frame (each run bottom first: see
    /// `static_runs`); their drawings come as [`Msg::Merge`]
    pub runs: Vec<Vec<u32>>,
    /// MP4: x264 with less memory (see `krayumi_export::Spec::lean`)
    pub lean: bool,
    /// a video's sound: mixed to a WAV file before the video starts (on the writer's thread)
    pub sound: Option<crate::shell::engine::sound::ExportSound>,
    /// each cut's camera (x, y, w, h), when frames are cut out of the canvas or have a
    /// transition (empty: every frame the whole document): the renderer frames each one at
    /// the file's size then
    pub cameras: Vec<[f64; 4]>,
    /// videos: how hard they're squeezed (Settings' video quality)
    pub quality: krayumi_export::Quality,
    /// what the file says about the work (Settings' credits: none when off)
    pub meta: Vec<(String, String)>,
    /// GIF and APNG: play once instead of looping
    pub once: bool,
    /// the project's colour space
    pub space: krayumi_export::Space,
    /// for print (TIFF and PDF): the press's CMYK
    pub print: Option<krayumi_export::PrintSpec>,
    /// black and white for print (PNG and TIFF), at a printer's resolution
    pub one_bit: Option<krayumi_export::one_bit::OneBit>,
    /// pixel art's colour cycling: the colours that go round, and how many steps a second
    pub cycle: Option<(Vec<[u8; 3]>, f32)>,
    /// the project is 16-bit: PNG and TIFF pictures are written at 16 bits where they can be
    /// (full size, no camera, opaque)
    pub deep: bool,
    /// the reference video under the frames, when it's asked for (S23-T15): the whole
    /// canvas, no camera, opaque frames at the project's rate
    pub video: Option<crate::shell::engine::video_ref::ExportVideo>,
    /// review burn-in (S23-T29): each output frame's text on it
    pub burn: Option<super::burn::Burn>,
    /// the cuts' finishing (S9-T04), when any frame has some
    pub finishing: Option<Finishing>,
}

/// The cuts' finishing an export uses (S9-T04): the finishes the frames name, the layers'
/// roles (the window's layer ids), and whether any has grain (each output frame its own).
#[derive(Debug, Clone, Default)]
pub struct Finishing {
    pub finishes: Vec<ppstudio::Finish>,
    pub roles: std::collections::BTreeMap<u32, String>,
    pub grain: bool,
}

/// From the window to the renderer, in order.
pub enum Msg {
    /// a drawing's pixels, before the first frame showing it
    Drawing(u32, Source),
    /// a static run's layer's drawing (the layer's id), merged at once, bottom up
    Merge(u32, Source),
    /// a frame: each layer's drawing (the window's layer ids), how long it's held, and the
    /// drawings no later frame shows
    Frame {
        pairs: Vec<u32>,
        repeat: u32,
        forget: Vec<u32>,
        /// its camera (an index into [`Job::cameras`]) and a transition's effect
        cam: usize,
        fx: super::Fx,
        /// keyframed layers' looks on this frame (the window's layer ids)
        motion: Vec<(u32, brush::style::Motion)>,
        /// its cut's finishing (an index into [`Finishing::finishes`])
        finish: Option<usize>,
    },
    /// no more frames (or cancelled)
    End,
}

/// Where a drawing's pixels come from.
pub enum Source {
    /// copied from the window's painter (None: it's empty)
    Copy(Option<DrawingCopy>),
    /// kept compressed out of the painter: decoded here
    Kept(crate::shell::engine::frames::store::Job),
}

impl Source {
    pub(super) fn pixels(self, pool: Option<&rayon::ThreadPool>) -> Option<DrawingCopy> {
        match self {
            Source::Copy(c) => c,
            Source::Kept(j) => {
                Some(on(pool, || DrawingCopy::from_decoded(j.decode()))).filter(|c| !c.is_empty())
            }
        }
    }
}

/// Counters the window reads.
pub struct Shared {
    /// plan frames rendered
    pub rendered: AtomicU32,
    /// output frames written
    pub written: AtomicU32,
    pub cancel: AtomicBool,
    /// tiles' memory for the window to copy drawings into (made here, so the window's
    /// copies cost no page faults), and how many tiles were offered and used in all
    pub spare: Mutex<TileBuffers>,
    pub offered: AtomicUsize,
    pub used: AtomicUsize,
    /// the renderer is done (the tiles' thread stops)
    pub rendered_all: AtomicBool,
    /// how long mixing the sound took, ms
    pub sound_ms: AtomicU32,
}

/// The window's spare tiles: topped up below LOW, kept to at most HIGH (32 MB).
const SPARE_LOW: usize = 512;
const SPARE_HIGH: usize = 1024;

impl Shared {
    /// Tiles the window has to copy into.
    fn spare(&self) -> usize {
        self.offered
            .load(Ordering::Relaxed)
            .saturating_sub(self.used.load(Ordering::Relaxed))
    }

    /// Tiles' memory to the window, up to what it keeps.
    fn offer(&self, mut b: TileBuffers) {
        b.truncate(SPARE_HIGH.saturating_sub(self.spare()));
        if b.is_empty() {
            return;
        }
        self.offered.fetch_add(b.len(), Ordering::Relaxed);
        if let Ok(mut g) = self.spare.lock() {
            g.append(b);
        }
    }

    /// More, when the window is running low.
    fn top_up(&self) {
        let have = self.spare();
        if have < SPARE_LOW {
            self.offer(TileBuffers::allocate(SPARE_LOW - have));
        }
    }
}

/// How an export went.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// plan frames rendered, output frames written
    pub rendered: u32,
    pub written: u32,
    /// rendering a frame (the painter's, and resizing): in all and the longest
    pub render: Duration,
    pub render_max: Duration,
    /// handing a frame to the writer (FFmpeg's pipe, GIF or PNG encoding): in all, longest
    pub write: Duration,
    pub write_max: Duration,
    /// from start to the file finished
    pub wall: Duration,
    /// most drawing bytes the renderer held at once
    pub held_max: usize,
    /// merging the static runs, in all
    pub merge: Duration,
}

/// The static runs' merged drawings' ids (past any the window's painter gives out).
const MERGED: u32 = 1 << 30;

/// The end of an export: where it went (Err with no text: cancelled), and its numbers.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub result: Result<PathBuf, String>,
    pub stats: Stats,
}

/// From the renderer to the writer.
enum Out {
    Frame(Vec<u8>, u32),
    /// a 16-bit project's frame at 16 bits (RGBA16, little-endian)
    Frame16(Vec<u8>, u32),
    /// the renderer is done (its numbers; an error if it failed)
    Done(Stats, Option<String>),
}

/// Starts the export's threads. Frames go in through the sender; the outcome comes back
/// once.
// (a thread the system can't start: out of resources, nothing to carry on with)
#[allow(clippy::expect_used)]
pub fn spawn(job: Job) -> (mpsc::Sender<Msg>, Arc<Shared>, mpsc::Receiver<Outcome>) {
    let (tx, rx) = mpsc::channel::<Msg>();
    let (out_tx, out_rx) = mpsc::sync_channel::<Out>(1);
    let (done_tx, done_rx) = mpsc::channel();
    let shared = Arc::new(Shared {
        rendered: AtomicU32::new(0),
        written: AtomicU32::new(0),
        cancel: AtomicBool::new(false),
        spare: Mutex::new(TileBuffers::default()),
        offered: AtomicUsize::new(0),
        used: AtomicUsize::new(0),
        rendered_all: AtomicBool::new(false),
        sound_ms: AtomicU32::new(0),
    });
    // the window's tile memory, kept topped up on a thread of its own (the renderer is busy
    // for a whole frame at a time)
    let sh = shared.clone();
    std::thread::Builder::new()
        .name("export-tiles".into())
        .spawn(move || {
            lower_priority();
            while !sh.rendered_all.load(Ordering::Relaxed) && !sh.cancel.load(Ordering::Relaxed) {
                sh.top_up();
                std::thread::sleep(Duration::from_millis(2));
            }
        })
        .expect("a thread");
    let started = Instant::now();
    // the shrink the painter can do itself (a whole fraction of the document), and the size
    // it renders at
    let (dw, dh) = job.doc;
    let (ow, oh) = job.out;
    let framed = !job.cameras.is_empty();
    let k = if framed {
        // (the most the painter may shrink every camera's frame and still have the file's
        // pixels: each frame is cut out and fitted after)
        job.cameras
            .iter()
            .map(|c| ((c[2] / ow.max(1) as f64).min(c[3] / oh.max(1) as f64)).floor() as u32)
            .min()
            .unwrap_or(1)
            .max(1)
    } else if ow > 0 && dw % ow == 0 && dh % oh.max(1) == 0 && dw / ow == dh / oh.max(1) {
        (dw / ow).max(1)
    } else {
        1
    };
    let rendered_size = (dw.div_ceil(k), dh.div_ceil(k));
    let video = matches!(job.format, Format::Mp4 | Format::Webm | Format::Prores);
    // (videos come as YUV, a third of the bytes, unless they keep transparency: ProRes
    // 4444 always takes RGBA)
    let yuv = match job.format {
        Format::Mp4 => true,
        Format::Webm => !job.transparent,
        _ => false,
    };
    // videos are scaled by FFmpeg; the others here
    let resize_to = (!video && rendered_size != job.out && !framed).then_some(job.out);
    let spec = krayumi_export::Spec {
        format: job.format,
        path: job.path.to_string_lossy().into_owned(),
        width: ow,
        height: oh,
        input: (video && rendered_size != job.out && !framed).then_some(rendered_size),
        fps: job.fps,
        transparent: job.transparent,
        // (colour cycling and burn-in send every output frame on its own: a held frame
        // cycles on, or has its own number)
        frames: if job.cycle.is_some()
            || job.burn.is_some()
            || job.finishing.as_ref().is_some_and(|f| f.grain)
        {
            job.total
        } else {
            job.frames
        },
        total: job.total,
        once: job.once,
        audio: None,
        quality: job.quality,
        meta: job.meta.clone(),
        // (the pictures' own pixels an inch: the drawing's, scaled with them)
        dpi: job
            .dpi
            .map(|d| d * job.out.0 as f64 / job.doc.0.max(1) as f64),
        lean: job.lean,
        yuv,
        background: true,
        space: job.space,
        print: job.print.clone(),
        one_bit: job.one_bit,
    };

    let sh = shared.clone();
    let transparent = job.transparent;
    let deep16 = job.deep
        && job.one_bit.is_none()
        && matches!(job.format, Format::Png | Format::Tiff)
        && !transparent
        && job.cameras.is_empty()
        && resize_to.is_none()
        && job.burn.is_none()
        && k == 1;
    let (layers, runs) = (job.layers, job.runs);
    let cameras = job.cameras;
    let out_size = job.out;
    let cycle = job
        .cycle
        .clone()
        .map(|(c, speed)| (c, speed, job.fps.max(1)));
    let ref_video = job.video.clone();
    let burn = job.burn.clone();
    let finishing = job.finishing.clone();
    std::thread::Builder::new()
        .name("export-render".into())
        .spawn(move || {
            lower_priority();
            // its own threads to render on, half the cores: rayon's global ones stay free for
            // the window, and FFmpeg has room
            let n = std::thread::available_parallelism().map_or(4, |n| n.get());
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads((n / 2).max(2))
                .thread_name(|i| format!("export-{i}"))
                .start_handler(|_| lower_priority())
                .build()
                .ok();
            let (stats, err) = render(
                &rx,
                &out_tx,
                &sh,
                pool.as_ref(),
                (dw, dh),
                k,
                transparent,
                resize_to,
                yuv,
                layers,
                runs,
                (&cameras, out_size, deep16, cycle.as_ref()),
                (ref_video.as_ref(), burn.as_ref(), finishing.as_ref()),
            );
            sh.rendered_all.store(true, Ordering::Relaxed);
            let _ = out_tx.send(Out::Done(stats, err));
        })
        .expect("a thread");

    let sh = shared.clone();
    let sound = job.sound;
    std::thread::Builder::new()
        .name("export-write".into())
        .spawn(move || {
            lower_priority();
            let mut spec = spec;
            // the sound first (it waits for files still being decoded): FFmpeg reads it as the
            // video comes
            if let Some(snd) = sound.filter(|_| video) {
                let t = Instant::now();
                match snd.write_wav() {
                    Ok(wav) => spec.audio = wav,
                    Err(e) => {
                        eprintln!("export: the sound couldn't be mixed: {e}");
                        crate::applog::warn(format!("export: the sound couldn't be mixed: {e}"));
                    }
                }
                sh.sound_ms
                    .store(t.elapsed().as_millis() as u32, Ordering::Relaxed);
            }
            let (result, mut stats) = write(spec, &out_rx, &sh);
            stats.wall = started.elapsed();
            let _ = done_tx.send(Outcome { result, stats });
        })
        .expect("a thread");
    (tx, shared, done_rx)
}

/// A cycle's colours, steps a second and the file's frames a second.
type CycleOut = (Vec<[u8; 3]>, f32, u32);
/// The cameras, the file's size, whether 16-bit, and colour cycling.
type Framing<'a> = (&'a [[f64; 4]], (u32, u32), bool, Option<&'a CycleOut>);

/// The renderer: a painter like the window's, its drawings as they come.
#[allow(clippy::too_many_arguments)]
fn render(
    rx: &mpsc::Receiver<Msg>,
    out: &mpsc::SyncSender<Out>,
    sh: &Shared,
    pool: Option<&rayon::ThreadPool>,
    (dw, dh): (u32, u32),
    k: u32,
    transparent: bool,
    resize_to: Option<(u32, u32)>,
    yuv: bool,
    layers: Vec<LayerSetup>,
    runs: Vec<Vec<u32>>,
    (cameras, out_size, deep16, cycle): Framing,
    (video, burn, finishing): (
        Option<&crate::shell::engine::video_ref::ExportVideo>,
        Option<&super::burn::Burn>,
        Option<&Finishing>,
    ),
) -> (Stats, Option<String>) {
    use crate::shell::engine::finish;
    // (burn-in: the app's own font, drawn on each output frame)
    let mut ts = burn.map(|_| crate::shell::engine::tools::text::Typesetter::own_font_only());
    let mut st = Stats::default();
    // (output frames so far: colour cycling goes round by time)
    let mut out_n: u32 = 0;
    let mut p = Painter::new(dw, dh);
    p.set_undo_limit(brush::UNDO_LIMIT_RANGE.start().to_owned());
    let mut ids: HashMap<u32, u32> = HashMap::new();
    let mut props: HashMap<u32, LayerProps> = HashMap::new();
    for (i, l) in layers.into_iter().enumerate() {
        let id = if i == 0 {
            p.layers()[0].id
        } else {
            p.add_layer(&l.props.name)
        };
        p.set_layer_props(id, l.props.clone(), false);
        if let Some(m) = l.mask {
            p.put_mask_copy(id, m);
        }
        ids.insert(l.id, id);
        props.insert(l.id, l.props);
    }
    p.clear_history();
    // the static runs: each merged into its bottom layer's drawing as they come
    let mut merging: Vec<(DrawingCopy, usize)> =
        runs.iter().map(|_| (DrawingCopy::empty(), 0)).collect();
    let run_of = |layer: u32| runs.iter().position(|r| r.contains(&layer));
    let merged_id = |r: usize| MERGED + r as u32;
    let mut held: HashMap<u32, usize> = HashMap::new();
    let (rw, rh) = p.frame_size(k);
    // the layers by their roles, as this painter's ids (a merged run: its bottom layer)
    let froles = finishing.map(|fz| {
        finish::Roles::of(
            ids.iter()
                .filter(|(w, _)| run_of(**w).is_none_or(|r| runs[r][0] == **w))
                .map(|(w, l)| (*l, *w)),
            &fz.roles,
        )
    });
    // the bottom layers alike from frame to frame, composited once (opaque pictures only)
    let keep = std::cell::RefCell::new(brush::FrameKeep::new());
    loop {
        if sh.cancel.load(Ordering::Relaxed) {
            return (st, None);
        }
        let msg = match rx.recv_timeout(Duration::from_millis(4)) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            // the window let go of the export without ending it: it stops
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                sh.cancel.store(true, Ordering::Relaxed);
                return (st, None);
            }
        };
        match msg {
            Msg::Drawing(d, src) => {
                let copy = src.pixels(pool);
                if let Some(c) = copy {
                    held.insert(d, c.bytes());
                    p.put_drawing_copy(d, c);
                    keep.borrow_mut().forget_drawing(d);
                }
                st.held_max = st.held_max.max(held.values().sum());
            }
            Msg::Merge(layer, src) => {
                let copy = src.pixels(pool);
                let Some(r) = run_of(layer) else { continue };
                let t = Instant::now();
                if let (Some(c), Some(lp)) = (copy, props.get(&layer))
                    && lp.visible
                {
                    let acc = &mut merging[r].0;
                    sh.offer(on(pool, || acc.merge(c, lp.opacity, lp.blend)));
                }
                merging[r].1 += 1;
                if merging[r].1 == runs[r].len() {
                    // the run's done: its bottom layer shows it, the others nothing
                    let acc = std::mem::replace(&mut merging[r].0, DrawingCopy::empty());
                    held.insert(merged_id(r), acc.bytes());
                    p.put_drawing_copy(merged_id(r), acc);
                    keep.borrow_mut().forget_drawing(merged_id(r));
                    for (k, l) in runs[r].iter().enumerate() {
                        let (Some(&id), Some(lp)) = (ids.get(l), props.get(l)) else {
                            continue;
                        };
                        let mut lp = lp.clone();
                        lp.visible = k == 0;
                        lp.opacity = 1.0;
                        p.set_layer_props(id, lp, false);
                    }
                }
                st.held_max = st
                    .held_max
                    .max(held.values().sum::<usize>() + merging[r].0.bytes());
                st.merge += t.elapsed();
            }
            Msg::Frame {
                pairs,
                repeat,
                forget,
                cam,
                fx,
                motion,
                finish: fin_at,
            } => {
                let t = Instant::now();
                let fin = fin_at
                    .and_then(|i| finishing?.finishes.get(i))
                    .zip(froles.as_ref());
                // (the motions by this painter's layer ids; a merged run's layers have none)
                let moved: Vec<(u32, brush::style::Motion)> = motion
                    .iter()
                    .filter(|(l, _)| run_of(*l).is_none())
                    .filter_map(|(l, m)| Some((*ids.get(l)?, *m)))
                    .collect();
                let local = |pairs: &[u32]| -> Vec<u32> {
                    pairs
                        .chunks(2)
                        .filter_map(|c| {
                            let l = *ids.get(&c[0])?;
                            match run_of(c[0]) {
                                None => Some([l, c[1]]),
                                Some(r) if runs[r][0] == c[0] => Some([l, merged_id(r)]),
                                // (hidden: its paint is in the run's bottom layer)
                                Some(_) => None,
                            }
                        })
                        .flatten()
                        .collect()
                };
                let painter = &p;
                let render = |pairs: &[u32], k: u32| {
                    let pairs = local(pairs);
                    let mut kept = keep.borrow_mut();
                    let kept: &mut brush::FrameKeep = &mut kept;
                    on(pool, || {
                        if transparent {
                            painter.render_frame_alpha_moved(&pairs, k, &[], &moved)
                        } else {
                            painter.render_frame_kept(kept, &pairs, k, &[], &moved)
                        }
                    })
                };
                // the canvas's part of the cut's finishing (S9-T04)
                let finished = |pairs: &[u32], k: u32, base: Vec<u8>| -> Vec<u8> {
                    let Some((f, r)) = fin else {
                        return base;
                    };
                    let lp = local(pairs);
                    let size = painter.frame_size(k);
                    let moved = &moved;
                    on(pool, || {
                        finish::canvas_stage(base, size, k, f, r, transparent, &|hidden| {
                            painter.render_frame_alpha_moved(&lp, k, hidden, moved)
                        })
                    })
                };
                let mut px;
                // (a 16-bit project's plain picture: at 16 bits)
                let mut px16 = None;
                if deep16 {
                    let pairs = local(&pairs);
                    px16 = Some(on(pool, || painter.render_frame16(&pairs, &[], &moved)));
                    px = Vec::new();
                } else if cameras.is_empty() {
                    px = render(&pairs, k);
                    px = finished(&pairs, k, px);
                    if let Some((ow, oh)) = resize_to {
                        px = on(pool, || resize::resize(&px, rw, rh, ow, oh));
                    }
                    if let Some((f, _)) = fin {
                        let size = resize_to.unwrap_or((rw, rh));
                        on(pool, || finish::look_stage(&mut px, size, f));
                    }
                } else {
                    // through the camera, fitted in the file's frame (each rendered as small as
                    // the current app renders it: `floor(1 / scale)` times); a transition over
                    let frame = |pairs: &[u32], cam: usize| {
                        let c = cameras[cam.min(cameras.len() - 1)];
                        let kf = frame_shrink(c, out_size);
                        let src = render(pairs, kf);
                        let src = finished(pairs, kf, src);
                        let size = painter.frame_size(kf);
                        on(pool, || {
                            framed_frame(&src, size, kf, c, out_size, transparent)
                        })
                    };
                    px = frame(&pairs, cam);
                    if let Some((op, oc, a)) = &fx.over {
                        let b = frame(op, *oc);
                        match fx.shape {
                            Some(sh) => blend_shape(&mut px, &b, out_size, sh, *a),
                            None => blend(&mut px, &b, *a),
                        }
                    }
                    if let Some((f, _)) = fin {
                        on(pool, || finish::look_stage(&mut px, out_size, f));
                    }
                    effects(&mut px, fx.dim, fx.white);
                }
                let (rw, rh) = if cameras.is_empty() {
                    (rw, rh)
                } else {
                    out_size
                };
                // the grain: each output frame its own (a held drawing's frames too)
                let grain_size = if cameras.is_empty() {
                    resize_to.unwrap_or((rw, rh))
                } else {
                    (rw, rh)
                };
                let grain_scale = if cameras.is_empty() {
                    grain_size.0 as f32 / dw.max(1) as f32
                } else {
                    let c = cameras[cam.min(cameras.len() - 1)];
                    grain_size.0 as f32 / c[2].max(1.0) as f32
                };
                let grain_f = fin
                    .map(|(f, _)| f)
                    .filter(|f| f.grain > 0.0 && px16.is_none());
                let grained = |q: &mut Vec<u8>, n: u32| {
                    if let Some(f) = grain_f {
                        on(pool, || {
                            finish::grain_stage(q, grain_size, f, grain_scale, n)
                        });
                    }
                };
                // colour cycling: each output frame its own step round (a held frame
                // becomes as many frames, each cycled on)
                if let Some((cols, speed, fps)) = cycle
                    && px16.is_none()
                    && cols.len() > 1
                {
                    for r in 0..repeat {
                        let shift = ((out_n + r) as f32 / *fps as f32 * speed).floor() as u32;
                        let mut q = px.clone();
                        crate::shell::engine::pixel_art::cycle_pixels(&mut q, cols, shift);
                        grained(&mut q, out_n + r);
                        if let (Some(b), Some(ts)) = (burn, ts.as_mut()) {
                            b.draw(ts, &mut q, resize_to.unwrap_or((rw, rh)), out_n + r);
                        }
                        if yuv {
                            q = on(pool, || to_yuv(&q, rw, rh));
                        }
                        if out.send(Out::Frame(q, 1)).is_err() {
                            return (st, None);
                        }
                    }
                    out_n += repeat;
                    for d in forget {
                        if let Some(c) = p.take_drawing_copy(d) {
                            sh.offer(c.into_buffers());
                        }
                        held.remove(&d);
                    }
                    st.rendered += 1;
                    sh.rendered.store(st.rendered, Ordering::Relaxed);
                    continue;
                }
                // the reference video, when asked for: each output frame its own video frame
                // (a held drawing becomes as many frames)
                if let Some(vid) = video
                    && px16.is_none()
                    && cameras.is_empty()
                    && !transparent
                {
                    let (vw, vh) = resize_to.unwrap_or((rw, rh));
                    for r in 0..repeat {
                        let mut q = px.clone();
                        if let Some(j) = vid.jpeg(out_n + r) {
                            crate::shell::engine::video_ref::composite(
                                &mut q,
                                (vw, vh),
                                j,
                                &vid.look,
                            );
                        }
                        grained(&mut q, out_n + r);
                        if let (Some(b), Some(ts)) = (burn, ts.as_mut()) {
                            b.draw(ts, &mut q, (vw, vh), out_n + r);
                        }
                        if yuv {
                            q = on(pool, || to_yuv(&q, vw, vh));
                        }
                        if out.send(Out::Frame(q, 1)).is_err() {
                            return (st, None);
                        }
                    }
                    out_n += repeat;
                    for d in forget {
                        if let Some(c) = p.take_drawing_copy(d) {
                            sh.offer(c.into_buffers());
                        }
                        held.remove(&d);
                    }
                    st.rendered += 1;
                    sh.rendered.store(st.rendered, Ordering::Relaxed);
                    continue;
                }
                // burn-in (S23-T29): each output frame its own text (a held drawing becomes as
                // many frames)
                if let (Some(b), Some(ts)) = (burn, ts.as_mut())
                    && px16.is_none()
                {
                    let size = if cameras.is_empty() {
                        resize_to.unwrap_or((rw, rh))
                    } else {
                        (rw, rh)
                    };
                    for r in 0..repeat {
                        let mut q = px.clone();
                        grained(&mut q, out_n + r);
                        b.draw(ts, &mut q, size, out_n + r);
                        if yuv {
                            q = on(pool, || to_yuv(&q, size.0, size.1));
                        }
                        if out.send(Out::Frame(q, 1)).is_err() {
                            return (st, None);
                        }
                    }
                    out_n += repeat;
                    for d in forget {
                        if let Some(c) = p.take_drawing_copy(d) {
                            sh.offer(c.into_buffers());
                        }
                        held.remove(&d);
                    }
                    st.rendered += 1;
                    sh.rendered.store(st.rendered, Ordering::Relaxed);
                    continue;
                }
                // grain: each output frame its own picture
                if grain_f.is_some() {
                    for r in 0..repeat {
                        let mut q = px.clone();
                        grained(&mut q, out_n + r);
                        if yuv {
                            q = on(pool, || to_yuv(&q, rw, rh));
                        }
                        if out.send(Out::Frame(q, 1)).is_err() {
                            return (st, None);
                        }
                    }
                    out_n += repeat;
                    for d in forget {
                        if let Some(c) = p.take_drawing_copy(d) {
                            sh.offer(c.into_buffers());
                        }
                        held.remove(&d);
                    }
                    st.rendered += 1;
                    sh.rendered.store(st.rendered, Ordering::Relaxed);
                    continue;
                }
                out_n += repeat;
                if yuv {
                    // (a third of the bytes through the pipe and in FFmpeg's queues)
                    px = on(pool, || to_yuv(&px, rw, rh));
                }
                for d in forget {
                    if let Some(c) = p.take_drawing_copy(d) {
                        sh.offer(c.into_buffers());
                    }
                    held.remove(&d);
                }
                let took = t.elapsed();
                st.render += took;
                st.render_max = st.render_max.max(took);
                st.rendered += 1;
                sh.rendered.store(st.rendered, Ordering::Relaxed);
                let msg = match px16 {
                    Some(px16) => Out::Frame16(px16, repeat),
                    None => Out::Frame(px, repeat),
                };
                if out.send(msg).is_err() {
                    return (st, None);
                }
            }
            Msg::End => return (st, None),
        }
    }
}

/// How many times smaller a frame through camera `c` is rendered for an output `out` big:
/// `max(1, floor(1 / scale))`, as the current app's export (`placeCamera`'s scale).
pub fn frame_shrink(c: [f64; 4], (ow, oh): (u32, u32)) -> u32 {
    let k = (ow as f64 / c[2]).min(oh as f64 / c[3]);
    ((1.0 / k).floor() as u32).max(1)
}

/// Catmull-Rom's weights for the four taps around a sample `t` (0–1) past the second.
fn catmull_rom(t: f64) -> [f64; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        (-t3 + 2.0 * t2 - t) / 2.0,
        (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0,
        (-3.0 * t3 + 4.0 * t2 + t) / 2.0,
        (t3 - t2) / 2.0,
    ]
}

/// A frame rendered whole (`size`, the document shrunk `k` times) cut to a camera (document
/// pixels) and drawn into `out` as the current app's export draws it (`drawImage` of the
/// camera's part, fractional, into `placeCamera`'s rectangle, fractional, smoothed "high":
/// a Catmull-Rom cubic on premultiplied colour, the rectangle's edges antialiased by how much
/// of each pixel they cover), over white (or clear when transparent).
pub fn framed_frame(
    px: &[u8],
    (rw, rh): (u32, u32),
    k: u32,
    cam: [f64; 4],
    (ow, oh): (u32, u32),
    transparent: bool,
) -> Vec<u8> {
    use rayon::prelude::*;
    let k = k.max(1) as f64;
    let (sx, sy, sw, sh) = (cam[0] / k, cam[1] / k, cam[2] / k, cam[3] / k);
    let place = super::super::frames::cuts::Camera {
        x: cam[0],
        y: cam[1],
        w: cam[2],
        h: cam[3],
    }
    .place((ow as f64, oh as f64))
    .0;
    let [ax, ay, aw, ah] = place;
    let bar: [u8; 4] = if transparent { [0; 4] } else { [255; 4] };
    let mut out: Vec<u8> = bar.repeat((ow * oh) as usize);
    // the taps stay inside the camera's part of the picture (as drawing a part of a picture
    // samples only it)
    let (x0, x1) = (
        sx.floor().max(0.0) as i64,
        ((sx + sw).ceil() as i64).min(rw as i64) - 1,
    );
    let (y0, y1) = (
        sy.floor().max(0.0) as i64,
        ((sy + sh).ceil() as i64).min(rh as i64) - 1,
    );
    let premul = |x: i64, y: i64| -> [f64; 4] {
        let x = x.clamp(x0, x1) as usize;
        let y = y.clamp(y0, y1) as usize;
        let i = (y * rw as usize + x) * 4;
        let a = px[i + 3] as f64 / 255.0;
        [
            px[i] as f64 / 255.0 * a,
            px[i + 1] as f64 / 255.0 * a,
            px[i + 2] as f64 / 255.0 * a,
            a,
        ]
    };
    let (fx, fy) = (sw / aw, sh / ah);
    let identity = (fx - 1.0).abs() < 1e-9
        && (fy - 1.0).abs() < 1e-9
        && (ax - ax.round()).abs() < 1e-9
        && (ay - ay.round()).abs() < 1e-9
        && (sx - sx.round()).abs() < 1e-9
        && (sy - sy.round()).abs() < 1e-9;
    let overlap = |p: f64, a: f64, len: f64| ((p + 1.0).min(a + len) - p.max(a)).clamp(0.0, 1.0);
    out.par_chunks_mut(ow as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let cy = overlap(y as f64, ay, ah);
            if cy <= 0.0 {
                return;
            }
            let v = sy + (y as f64 + 0.5 - ay) * fy - 0.5;
            let (vy, ty) = (v.floor(), v - v.floor());
            let wy = catmull_rom(ty);
            for x in 0..ow as usize {
                let cx = overlap(x as f64, ax, aw);
                if cx <= 0.0 {
                    continue;
                }
                let mut c = [0.0f64; 4];
                if identity {
                    c = premul(
                        (sx + x as f64 - ax).round() as i64,
                        (sy + y as f64 - ay).round() as i64,
                    );
                } else {
                    let u = sx + (x as f64 + 0.5 - ax) * fx - 0.5;
                    let (ux, tx) = (u.floor(), u - u.floor());
                    let wx = catmull_rom(tx);
                    for (j, wyj) in wy.iter().enumerate() {
                        for (i, wxi) in wx.iter().enumerate() {
                            let p = premul(ux as i64 - 1 + i as i64, vy as i64 - 1 + j as i64);
                            let w = wxi * wyj;
                            for ch in 0..4 {
                                c[ch] += p[ch] * w;
                            }
                        }
                    }
                    c[3] = c[3].clamp(0.0, 1.0);
                    for ch in 0..3 {
                        c[ch] = c[ch].clamp(0.0, c[3]);
                    }
                }
                // over what's there (white or clear), by how much of the pixel it covers
                let cov = cx * cy;
                let o = &mut row[x * 4..x * 4 + 4];
                let da = o[3] as f64 / 255.0;
                let d = [
                    o[0] as f64 / 255.0 * da,
                    o[1] as f64 / 255.0 * da,
                    o[2] as f64 / 255.0 * da,
                    da,
                ];
                let mut r = [0.0; 4];
                for ch in 0..4 {
                    r[ch] = c[ch] * cov + d[ch] * (1.0 - c[3] * cov);
                }
                let a = r[3];
                for ch in 0..3 {
                    o[ch] = if a > 0.0 {
                        ((r[ch] / a).clamp(0.0, 1.0) * 255.0).round() as u8
                    } else {
                        0
                    };
                }
                o[3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
    out
}

/// An opacity as a canvas takes it: in 256ths (`globalAlpha`, a fill's alpha: 8 bits).
fn alpha8(a: f32) -> u32 {
    (a.clamp(0.0, 1.0) * 255.0).round() as u32
}

/// x / 255, rounded.
fn div255(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

/// `b` laid over `a` at `alpha` (a dissolve: the two blended, as a canvas draws a picture at
/// a `globalAlpha`: in 8 bits).
pub fn blend(a: &mut [u8], b: &[u8], alpha: f32) {
    let t = alpha8(alpha);
    for (x, y) in a.iter_mut().zip(b) {
        // (the picture scaled by the alpha, then what's under by what's left: two steps)
        *x = (div255(*y as u32 * t) + div255(*x as u32 * (255 - t))).min(255) as u8;
    }
}

/// A wipe's or an iris's frame: `b` shows inside the shape grown to `k` (0–1) of the way,
/// `a` outside it, with a soft edge two pixels wide.
pub fn blend_shape(
    a: &mut [u8],
    b: &[u8],
    (w, h): (u32, u32),
    shape: crate::shell::engine::frames::cuts::Shape,
    k: f32,
) {
    use crate::shell::engine::frames::cuts::Shape;
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let reach = (cx * cx + cy * cy).sqrt();
    let edge = 2.0f32;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // how far inside the shape's edge (px; negative: outside)
            let inside = match shape {
                Shape::Wipe => k * (wf + edge) - px,
                Shape::Iris => k * (reach + edge) - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt(),
            };
            let t = (inside / edge + 0.5).clamp(0.0, 1.0);
            if t <= 0.0 {
                continue;
            }
            let i = ((y * w + x) * 4) as usize;
            if i + 4 > a.len() || i + 4 > b.len() {
                return;
            }
            if t >= 1.0 {
                a[i..i + 4].copy_from_slice(&b[i..i + 4]);
            } else {
                blend(&mut a[i..i + 4], &b[i..i + 4], t);
            }
        }
    }
}

/// A flash's darkening (brightness `dim`) and white over the frame (as the current app fills
/// black at 1 − dim where there's picture, then white, over it: each in 8 bits).
pub fn effects(px: &mut [u8], dim: Option<f32>, white: Option<f32>) {
    if dim.is_none() && white.is_none() {
        return;
    }
    let k = dim.map(|d| alpha8(1.0 - d));
    let w = white.map(alpha8);
    for p in px.chunks_mut(4) {
        if let Some(k) = k {
            // black over, where there's picture (its alpha stays)
            for c in &mut p[..3] {
                *c = div255(*c as u32 * (255 - k)) as u8;
            }
        }
        if let Some(w) = w {
            let a = p[3] as u32;
            // white over: premultiplied, then back
            let a2 = a + div255((255 - a) * w);
            for c in &mut p[..3] {
                let pm = div255(*c as u32 * a);
                // (white scaled by its alpha, then what's under by what's left: two steps)
                let pm2 = div255(255 * w) + div255(pm * (255 - w));
                *c = (pm2 * 255 + a2 / 2).checked_div(a2).unwrap_or(0).min(255) as u8;
            }
            p[3] = a2.min(255) as u8;
        }
    }
}

/// This thread runs below the window's (an export takes every core it's given; the window
/// must still get one at once whenever it has a frame to draw).
fn lower_priority() {
    crate::priority::lower_this_thread(krayumi_export::BACKGROUND_NICE);
}

/// A frame as YUV 4:2:0 for FFmpeg, its row pairs on many threads.
fn to_yuv(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    use rayon::prelude::*;
    let (wu, hu) = (w as usize, h as usize);
    let cw = wu.div_ceil(2);
    let mut out = vec![0u8; krayumi_export::yuv420_len(w, h)];
    let (ys, uv) = out.split_at_mut(wu * hu);
    let (us, vs) = uv.split_at_mut(cw * hu.div_ceil(2));
    ys.par_chunks_mut(2 * wu)
        .zip(us.par_chunks_mut(cw))
        .zip(vs.par_chunks_mut(cw))
        .enumerate()
        .for_each(|(pair, ((y, u), v))| krayumi_export::yuv420_row_pair(rgba, w, h, pair, y, u, v));
    out
}

/// `f` on the export's threads (rayon's work inside it goes there).
fn on<T: Send>(pool: Option<&rayon::ThreadPool>, f: impl FnOnce() -> T + Send) -> T {
    match pool {
        Some(p) => p.install(f),
        None => f(),
    }
}

/// The writer: the file, from the frames as they're rendered.
fn write(
    spec: krayumi_export::Spec,
    rx: &mpsc::Receiver<Out>,
    sh: &Shared,
) -> (Result<PathBuf, String>, Stats) {
    let wav = spec.audio.clone();
    let mut job = match krayumi_export::Job::begin(spec) {
        Ok(j) => j,
        Err(e) => {
            if let Some(w) = wav {
                let _ = std::fs::remove_file(w);
            }
            sh.cancel.store(true, Ordering::Relaxed);
            // (the renderer's numbers, once it's stopped)
            let stats = drain(rx);
            return (Err(e), stats);
        }
    };
    let mut write = Duration::ZERO;
    let mut write_max = Duration::ZERO;
    let mut written = 0;
    let finish = |mut s: Stats, write, write_max, written| {
        s.write = write;
        s.write_max = write_max;
        s.written = written;
        s
    };
    loop {
        let msg = rx.recv();
        if sh.cancel.load(Ordering::Relaxed) {
            job.cancel();
            let s = match msg {
                Ok(Out::Done(s, _)) => s,
                _ => drain(rx),
            };
            return (Err(String::new()), finish(s, write, write_max, written));
        }
        match msg {
            Ok(m @ (Out::Frame(..) | Out::Frame16(..))) => {
                let t = Instant::now();
                let (r, repeat) = match m {
                    Out::Frame16(px, repeat) => (job.frame16(&px, repeat), repeat),
                    Out::Frame(px, repeat) => (job.frame(&px, repeat), repeat),
                    _ => unreachable!(),
                };
                if let Err(e) = r {
                    sh.cancel.store(true, Ordering::Relaxed);
                    job.cancel();
                    let s = drain(rx);
                    return (Err(e), finish(s, write, write_max, written));
                }
                let took = t.elapsed();
                write += took;
                write_max = write_max.max(took);
                written += repeat;
                sh.written.store(written, Ordering::Relaxed);
            }
            Ok(Out::Done(s, err)) => {
                let s = finish(s, write, write_max, written);
                if let Some(e) = err {
                    job.cancel();
                    return (Err(e), s);
                }
                return (job.end().map(PathBuf::from), s);
            }
            Err(_) => {
                job.cancel();
                return (Err(String::new()), Stats::default());
            }
        }
    }
}

/// What's left from the renderer, until it says it's done: its numbers.
fn drain(rx: &mpsc::Receiver<Out>) -> Stats {
    while let Ok(m) = rx.recv() {
        if let Out::Done(s, _) = m {
            return s;
        }
    }
    Stats::default()
}
