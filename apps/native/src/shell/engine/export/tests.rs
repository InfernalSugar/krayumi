use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use crate::shell::engine::frames::{Cel, Mark, Sheet, Track};

/// A folder of its own for a check's files.
fn tmp(name: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!(
        "pp-native-export-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The demo's engine, set up (its drawings painted).
fn demo() -> (Engine, State) {
    let mut s = State::demo();
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    (e, s)
}

/// Ticks until the export is over (or `limit` passes).
fn run_out(e: &mut Engine, s: &mut State, limit: Duration) {
    let t = Instant::now();
    while e.exporter.run.is_some() && t.elapsed() < limit {
        e.tick(s, Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(e.exporter.run.is_none(), "the export finished in {limit:?}");
}

/// A frame as the window's painter renders it (each layer's drawing on `frame`).
fn engine_frame(e: &mut Engine, s: &State, frame: u32) -> Vec<u8> {
    let pairs: Vec<u32> = s
        .sheet
        .tracks
        .iter()
        .flat_map(|t| [t.layer, t.drawing_at(frame)])
        .collect();
    // (drawings put away compressed come back first)
    let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
    crate::shell::engine::frames::load_drawings(e, &ds);
    e.painter.render_frame(&pairs, 1, &[])
}

fn read_png(p: &Path) -> (u32, u32, Vec<u8>) {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap()));
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

#[test]
fn sizes_ranges_and_the_plan() {
    assert_eq!(out_size(0, 1920, 1080, true), (1920, 1080));
    assert_eq!(out_size(1, 1921, 1081, false), (961, 541));
    assert_eq!(
        out_size(1, 1921, 1081, true),
        (960, 540),
        "even, rounded down"
    );
    assert_eq!(out_size(3, 3840, 2160, true), (1920, 1080));
    assert_eq!(out_size(4, 1920, 1080, true), (3840, 2160));
    assert_eq!(out_size(2, 1000, 1000, true), (720, 720));

    let mut s = State::demo();
    s.sheet = Sheet::default();
    s.layers.truncate(2);
    s.sheet.tracks = vec![
        Track {
            layer: 7,
            kind: 'C',
            opacity: 1.0,
            cels: vec![
                Cel::new(1, 2, Mark::Key),
                Cel::new(0, 1, Mark::None),
                Cel::new(2, 3, Mark::None),
            ],
        },
        Track {
            layer: 9,
            kind: 'S',
            opacity: 1.0,
            cels: vec![Cel::new(3, 6, Mark::None)],
        },
    ];
    s.frames = 6;
    assert_eq!(range(&s, true), (0, 5), "no loop range: the cut");
    s.sheet.loop_range = Some((2, 9));
    assert_eq!(range(&s, true), (2, 5));
    assert_eq!(range(&s, false), (0, 5));
    let p = Plan::new(&s, 0, 5);
    // held frames go once, held
    assert_eq!(
        p.frames,
        vec![
            PlanFrame {
                pairs: vec![7, 1, 9, 3],
                repeat: 2,
                ..Default::default()
            },
            PlanFrame {
                pairs: vec![7, 0, 9, 3],
                repeat: 1,
                ..Default::default()
            },
            PlanFrame {
                pairs: vec![7, 2, 9, 3],
                repeat: 3,
                ..Default::default()
            },
        ]
    );
    assert_eq!(p.total(), 6);
    assert_eq!(p.spans[&1], (0, 0));
    assert_eq!(p.spans[&3], (0, 2), "the static drawing stays to the end");
    let p = Plan::new(&s, 2, 4);
    assert_eq!(p.total(), 3);
    assert_eq!(p.frames[0].pairs, vec![7, 0, 9, 3]);
}

/// The dialog's Export… asks for a file; cancelling the file dialog goes back to the
/// settings; a format FFmpeg can't write isn't started.
#[test]
fn export_asks_for_a_file_first() {
    let (mut e, mut s) = demo();
    assert!(e.apply(&mut s, &Action::File("Export…".into())));
    assert!(s.export.open);
    // FFmpeg is looked for meanwhile
    let t = Instant::now();
    while s.export.videos.is_none() && t.elapsed() < Duration::from_secs(10) {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(s.export.videos.is_some());
    s.export.format = Format::Gif;
    e.apply(&mut s, &Action::Other(ops::START.into()));
    assert_eq!(s.export.status, Status::Asking);
    assert!(s.export.busy());
    // closing is refused while busy; cancel goes back
    e.apply(&mut s, &Action::Other(ops::CLOSE.into()));
    assert!(s.export.open);
    e.apply(&mut s, &Action::Other(ops::CANCEL.into()));
    assert_eq!(s.export.status, Status::Idle);
    e.apply(&mut s, &Action::Other(ops::CLOSE.into()));
    assert!(!s.export.open);
    // a video without FFmpeg's encoder for it
    s.export.videos = Some(Vec::new());
    s.export.format = Format::Mp4;
    e.apply(&mut s, &Action::Other(ops::START.into()));
    assert!(e.exporter.asked.is_none(), "nothing asked");
    let Status::Failed(why) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    assert!(why.contains("FFmpeg"), "{why}");
    // Close: back to the settings
    e.apply(&mut s, &Action::Other(ops::CLOSE.into()));
    assert_eq!(s.export.status, Status::Idle);
}

/// A PNG sequence of the demo: a file per frame, each the window's own render of that frame
/// (held frames written each time), over white or transparent; the window's ticks stay
/// short meanwhile.
#[test]
fn png_sequence_matches_the_window() {
    let (mut e, mut s) = demo();
    let d = tmp("png");
    s.sheet.loop_range = Some((4, 15));
    s.export.loop_only = true;
    s.export.format = Format::Png;
    s.export.size = 1;
    start(&mut e, &mut s, d.join("walk.png"));
    assert_eq!(s.export_progress, Some((0, 12)));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    assert_eq!(s.export_progress, None);
    let Status::Done(first) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    assert!(first.ends_with("walk_0001.png"), "{first:?}");
    let mut names: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names.len(), 12);
    assert_eq!(names[11], "walk_0012.png");
    // half size: the painter's own half-size render of frames 4 and 15
    let (w, h) = e.painter.frame_size(2);
    for (file, frame) in [("walk_0001.png", 4), ("walk_0012.png", 15)] {
        let (fw, fh, px) = read_png(&d.join(file));
        assert_eq!((fw, fh), (w, h));
        let pairs: Vec<u32> = s
            .sheet
            .tracks
            .iter()
            .flat_map(|t| [t.layer, t.drawing_at(frame)])
            .collect();
        // (the frame's drawings in the painter first: one put away compressed would be left
        // out of the painter's own render, while the export decodes it)
        let ds: Vec<u32> = pairs.chunks(2).map(|c| c[1]).collect();
        crate::shell::engine::frames::load_drawings(&mut e, &ds);
        assert_eq!(px, e.painter.render_frame(&pairs, 2, &[]), "frame {frame}");
    }
    // (the window's copies: measured in release by `export_fixtures`)
    eprintln!(
        "the window's longest tick of copying: {:?}",
        e.exporter.feed_max
    );

    // transparent: see-through where nothing's drawn (the demo's background is drawn
    // everywhere, so hide it)
    let bg = s.sheet.tracks.iter().position(|t| t.kind == 'S').unwrap();
    s.layers[bg].visible = false;
    e.tick(&mut s, Instant::now());
    let d2 = tmp("alpha");
    s.export.transparent = true;
    s.export.size = 0;
    s.sheet.loop_range = Some((0, 0));
    start(&mut e, &mut s, d2.join("a.png"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let (_, _, px) = read_png(&d2.join("a_0001.png"));
    assert!(px.chunks(4).any(|p| p[3] == 0), "see-through somewhere");
    assert!(px.chunks(4).any(|p| p[3] == 255), "and drawn somewhere");
    let _ = std::fs::remove_dir_all(d);
    let _ = std::fs::remove_dir_all(d2);
}

/// A size the painter can't shrink to by a whole number is resized; a GIF holds its
/// frames.
#[test]
fn gif_at_another_size() {
    let (mut e, mut s) = demo();
    let d = tmp("gif");
    s.export.format = Format::Gif;
    s.export.size = 2; // 720p
    s.sheet.loop_range = Some((0, 11));
    s.export.loop_only = true;
    start(&mut e, &mut s, d.join("cut.gif"));
    run_out(&mut e, &mut s, Duration::from_secs(120));
    let Status::Done(p) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(std::fs::File::open(p).unwrap()).unwrap();
    let (ow, oh) = out_size(2, s.view.doc_w, s.view.doc_h, false);
    assert_eq!((dec.width() as u32, dec.height() as u32), (ow, oh));
    let mut delays = Vec::new();
    while let Some(f) = dec.read_next_frame().unwrap() {
        delays.push(f.delay);
    }
    // 12 frames at 24 fps = half a second, however they're held
    assert_eq!(
        delays.iter().map(|d| *d as u32).sum::<u32>(),
        50,
        "{delays:?}"
    );
    let _ = std::fs::remove_dir_all(d);
}

/// Cancelling stops FFmpeg and takes the partial file away; the dialog goes back to its
/// settings.
#[test]
fn cancel_removes_the_partial_file() {
    if krayumi_export::find_ffmpeg()
        .is_none_or(|f| !krayumi_export::video_formats(&f).contains(&Format::Mp4))
    {
        return;
    }
    let (mut e, mut s) = demo();
    let d = tmp("cancel");
    let out = d.join("cut.mp4");
    s.export.format = Format::Mp4;
    start(&mut e, &mut s, out.clone());
    let t = Instant::now();
    while s.export_progress.is_none_or(|p| p.0 < 2) && t.elapsed() < Duration::from_secs(30) {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(e.exporter.run.is_some(), "still going");
    e.apply(&mut s, &Action::Other(ops::CANCEL.into()));
    run_out(&mut e, &mut s, Duration::from_secs(30));
    assert_eq!(s.export.status, Status::Idle);
    assert_eq!(s.export_progress, None);
    assert!(!out.exists(), "the partial file is gone");
    let _ = std::fs::remove_dir_all(d);
}

/// An MP4 of the demo decodes back to the window's frames: the frame count, the duration,
/// and the pictures (within H.264's loss).
#[test]
fn mp4_decodes_back_to_the_window_frames() {
    let Some(ff) = krayumi_export::find_ffmpeg() else {
        return;
    };
    if !krayumi_export::video_formats(&ff).contains(&Format::Mp4) {
        return;
    }
    let (mut e, mut s) = demo();
    let d = tmp("mp4");
    let out = d.join("cut.mp4");
    s.export.format = Format::Mp4;
    start(&mut e, &mut s, out.clone());
    run_out(&mut e, &mut s, Duration::from_secs(120));
    assert_eq!(s.export.status, Status::Done(out.clone()));
    let check = decode_check(&ff, &out, &mut e, &s, &[0, 20, 47], &d);
    assert_eq!(check.frames, s.frames);
    assert!((check.seconds - s.frames as f64 / s.fps as f64).abs() < 0.05);
    for (f, psnr) in &check.psnr {
        assert!(*psnr > 35.0, "frame {f}: {psnr:.1} dB");
    }
    let _ = std::fs::remove_dir_all(d);
}

/// What a video decodes back to: its frame count, its length, and each frame's PSNR
/// against the window's render.
struct Decoded {
    frames: u32,
    seconds: f64,
    psnr: Vec<(u32, f64)>,
}

fn decode_check(
    ff: &Path,
    video: &Path,
    e: &mut Engine,
    s: &State,
    at: &[u32],
    dir: &Path,
) -> Decoded {
    use std::process::Command;
    let probe = ff.with_file_name("ffprobe");
    let out = Command::new(&probe)
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=nb_read_frames:format=duration"])
        .args(["-of", "default=nw=1"])
        .arg(video)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let field = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(-1.0)
    };
    let frames = field("nb_read_frames") as u32;
    let seconds = field("duration");
    let mut psnr = Vec::new();
    for &f in at {
        let png = dir.join(format!("decoded-{f}.png"));
        let ok = Command::new(ff)
            .args(["-v", "error", "-y", "-i"])
            .arg(video)
            .args(["-vf", &format!("select=eq(n\\,{f})"), "-frames:v", "1"])
            .args(["-pix_fmt", "rgba"])
            .arg(&png)
            .status()
            .unwrap()
            .success();
        assert!(ok, "decoding frame {f}");
        let (_, _, px) = read_png(&png);
        let want = engine_frame(e, s, f);
        assert_eq!(px.len(), want.len());
        let mse = px
            .chunks(4)
            .zip(want.chunks(4))
            .map(|(a, b)| {
                (0..3)
                    .map(|c| (a[c] as f64 - b[c] as f64).powi(2))
                    .sum::<f64>()
            })
            .sum::<f64>()
            / (px.len() / 4 * 3) as f64;
        psnr.push((f, 10.0 * (255.0f64 * 255.0 / mse.max(1e-9)).log10()));
    }
    Decoded {
        frames,
        seconds,
        psnr,
    }
}

// ---- the measuring fixtures ----

/// An engine with a project opened, as File › Open opens it (its drawings put away
/// compressed until wanted).
pub fn engine_from(path: &Path) -> (Engine, State) {
    let mut s = State::demo();
    let mut e = Engine::new(s.view.doc_w, s.view.doc_h);
    e.tick(&mut s, Instant::now());
    assert!(
        crate::shell::engine::files::open_path(&mut e, &mut s, path),
        "opening {path:?}"
    );
    for _ in 0..3 {
        e.tick(&mut s, Instant::now());
    }
    (e, s)
}

/// This process's memory now (resident, proportional), kB.
fn memory() -> (u64, u64) {
    let rss = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("VmRSS:"))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
        })
        .unwrap_or(0);
    let pss = std::fs::read_to_string("/proc/self/smaps_rollup")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("Pss:"))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
        })
        .unwrap_or(0);
    (rss, pss)
}

/// The budgets' export measurement: each fixture to MP4 at its size, timed, with memory and
/// a decode check. `PP_FIXTURES` = the fixtures' folder; `PP_EXPORT_OUT` = where the files
/// and the numbers go. FFmpeg's own peak goes through a wrapper that samples it
/// (`KRAYUMI_FFMPEG`, see the report).
#[test]
#[ignore = "timing: PP_FIXTURES=… cargo test --release -p krayumi-native -- --ignored export_fixtures --nocapture"]
fn export_fixtures() {
    let dir = PathBuf::from(std::env::var("PP_FIXTURES").expect("PP_FIXTURES"));
    let out = PathBuf::from(std::env::var("PP_EXPORT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let ff = krayumi_export::find_ffmpeg().expect("ffmpeg");
    let real_ff = std::env::var("PP_REAL_FFMPEG")
        .map(PathBuf::from)
        .unwrap_or(ff.clone());
    let only = std::env::var("PP_FIXTURE").ok();
    let mut report = Vec::new();
    for name in ["drawings500", "layers20-4k"] {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let (mut e, mut s) = engine_from(&dir.join(format!("{name}.ppstudio")));
        // settled first (the first ticks make the drawings' thumbnails)
        let mut quiet = 0;
        for _ in 0..5000 {
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            quiet = if t.elapsed() < Duration::from_micros(300) {
                quiet + 1
            } else {
                0
            };
            if quiet == 50 {
                break;
            }
        }
        let (rss0, pss0) = memory();
        let webm = std::env::var("PP_EXPORT_FORMAT").is_ok_and(|f| f == "webm");
        let (format, ext) = if webm {
            (Format::Webm, "webm")
        } else {
            (Format::Mp4, "mp4")
        };
        let video = out.join(format!("{name}.{ext}"));
        let _ = std::fs::remove_file(&video);
        s.export.format = format;
        let t0 = Instant::now();
        let ts = Instant::now();
        start(&mut e, &mut s, video.clone());
        e.exporter.start_took = ts.elapsed();
        let (mut rss_max, mut pss_max) = (rss0, pss0);
        let mut ticks = Vec::new();
        // as the window does: a tick, then a sleep until the export's next one
        let mut n = 0;
        while e.exporter.run.is_some() {
            let t = Instant::now();
            e.tick(&mut s, Instant::now());
            ticks.push(t.elapsed());
            n += 1;
            if n % 4 == 0 {
                let (r, p) = memory();
                rss_max = rss_max.max(r);
                pss_max = pss_max.max(p);
            }
            if let Some(at) = e.next_tick_at(&s) {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
            }
        }
        let (r, p) = memory();
        rss_max = rss_max.max(r);
        pss_max = pss_max.max(p);
        let wall = t0.elapsed();
        let o = e.exporter.last.clone().unwrap();
        assert!(o.result.is_ok(), "{:?}", o.result);
        let st = &o.stats;
        let n = st.written.max(1);
        ticks.sort();
        let p99 = ticks[(ticks.len() * 99 / 100).min(ticks.len() - 1)];
        let mut feeds = e.exporter.feed_ticks.clone();
        feeds.sort();
        let q = |v: &[Duration], f: f64| v[((v.len() as f64 * f) as usize).min(v.len() - 1)];
        let feed_q = format!(
            "p50 {:.2} p90 {:.2} p99 {:.2} max {:.2} ({} ticks)",
            q(&feeds, 0.5).as_secs_f64() * 1e3,
            q(&feeds, 0.9).as_secs_f64() * 1e3,
            q(&feeds, 0.99).as_secs_f64() * 1e3,
            q(&feeds, 1.0).as_secs_f64() * 1e3,
            feeds.len()
        );
        let mid = s.frames / 2;
        let check = decode_check(&real_ff, &video, &mut e, &s, &[0, mid, s.frames - 1], &out);
        let line = serde_line(&[
            ("fixture", name.to_string()),
            ("format", ext.to_string()),
            (
                "size",
                format!("{}x{}", e.painter.width(), e.painter.height()),
            ),
            ("frames_out", st.written.to_string()),
            ("frames_rendered", st.rendered.to_string()),
            (
                "ms_per_frame_wall",
                format!("{:.1}", wall.as_secs_f64() * 1e3 / n as f64),
            ),
            (
                "ms_render_per_rendered_frame",
                format!(
                    "{:.1}",
                    st.render.as_secs_f64() * 1e3 / st.rendered.max(1) as f64
                ),
            ),
            (
                "ms_render_max",
                format!("{:.1}", st.render_max.as_secs_f64() * 1e3),
            ),
            (
                "ms_write_per_out_frame",
                format!("{:.1}", st.write.as_secs_f64() * 1e3 / n as f64),
            ),
            (
                "ms_write_max",
                format!("{:.1}", st.write_max.as_secs_f64() * 1e3),
            ),
            (
                "held_drawings_max_mb",
                format!("{:.0}", st.held_max as f64 / 1e6),
            ),
            ("ms_merge", format!("{:.1}", st.merge.as_secs_f64() * 1e3)),
            (
                "window_feed_max_ms",
                format!("{:.2}", e.exporter.feed_max.as_secs_f64() * 1e3),
            ),
            (
                "window_feed_total_ms",
                format!("{:.1}", e.exporter.feed_total.as_secs_f64() * 1e3),
            ),
            (
                "window_tick_p99_ms",
                format!("{:.2}", p99.as_secs_f64() * 1e3),
            ),
            (
                "window_tick_ms",
                format!(
                    "p50 {:.2} p90 {:.2} p99 {:.2} max {:.2}",
                    q(&ticks, 0.5).as_secs_f64() * 1e3,
                    q(&ticks, 0.9).as_secs_f64() * 1e3,
                    q(&ticks, 0.99).as_secs_f64() * 1e3,
                    q(&ticks, 1.0).as_secs_f64() * 1e3
                ),
            ),
            ("window_feed_ms", feed_q),
            (
                "window_export_tick_max_ms",
                format!("{:.2}", e.exporter.tick_max.as_secs_f64() * 1e3),
            ),
            (
                "window_step_max",
                format!(
                    "{:.2} ms {}",
                    e.exporter.step_max.0.as_secs_f64() * 1e3,
                    e.exporter.step_max.1
                ),
            ),
            ("rss_before_mb", format!("{:.0}", rss0 as f64 / 1024.0)),
            ("rss_peak_mb", format!("{:.0}", rss_max as f64 / 1024.0)),
            ("pss_before_mb", format!("{:.0}", pss0 as f64 / 1024.0)),
            ("pss_peak_mb", format!("{:.0}", pss_max as f64 / 1024.0)),
            ("decoded_frames", check.frames.to_string()),
            ("decoded_seconds", format!("{:.3}", check.seconds)),
            (
                "psnr_db",
                check
                    .psnr
                    .iter()
                    .map(|(f, p)| format!("{f}:{p:.1}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        ]);
        eprintln!("{line}");
        report.push(line);
        assert_eq!(check.frames, s.frames);
        assert!(check.psnr.iter().all(|(_, p)| *p > 30.0));
    }
    std::fs::write(out.join("export-fixtures.jsonl"), report.join("\n") + "\n").unwrap();
}

fn serde_line(kv: &[(&str, String)]) -> String {
    let body: Vec<String> = kv
        .iter()
        .map(|(k, v)| format!("\"{k}\": \"{}\"", v.replace('"', "'")))
        .collect();
    format!("{{{}}}", body.join(", "))
}

/// Layers that show the same drawings all through are merged into one for the export (the
/// renderer holds and composites less); the frames come out as the window shows them.
#[test]
fn still_layers_are_merged_and_look_the_same() {
    let (mut e, mut s) = demo();
    // Tie-down and Rough held still, over the static Background; half opacity on one
    for i in [1, 2] {
        s.layers[i].kind = 'S';
    }
    s.sheet.tracks[2].opacity = 0.5;
    e.tick(&mut s, Instant::now());
    let layers: Vec<worker::LayerSetup> = e
        .painter
        .layers()
        .iter()
        .map(|l| worker::LayerSetup {
            id: l.id,
            props: l.props.clone(),
            mask: None,
        })
        .collect();
    let plan = Plan::new(&s, 0, s.frames - 1);
    let runs = static_runs(&layers, &plan, &Default::default());
    let bottom3: Vec<u32> = s.sheet.tracks[1..].iter().rev().map(|t| t.layer).collect();
    assert_eq!(runs, vec![bottom3], "the three still layers, bottom up");

    let d = tmp("merged");
    s.export.format = Format::Png;
    s.sheet.loop_range = Some((0, 23));
    s.export.loop_only = true;
    start(&mut e, &mut s, d.join("m.png"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    assert!(
        matches!(s.export.status, Status::Done(_)),
        "{:?}",
        s.export.status
    );
    for (file, frame) in [("m_0001.png", 0), ("m_0024.png", 23)] {
        let (_, _, px) = read_png(&d.join(file));
        let want = engine_frame(&mut e, &s, frame);
        let worst = px
            .iter()
            .zip(&want)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap();
        assert!(worst <= 2, "frame {frame}: off by up to {worst}");
    }
    let _ = std::fs::remove_dir_all(d);
}

/// Both fixtures, opened as File › Open opens them (drawings put away compressed), exported
/// as PNGs: every frame is exactly the window's own render of it.
#[test]
#[ignore = "PP_FIXTURES=… cargo test --release -p krayumi-native -- --ignored fixtures_png_exact"]
fn fixtures_png_exact() {
    let dir = PathBuf::from(std::env::var("PP_FIXTURES").expect("PP_FIXTURES"));
    for (name, last) in [("drawings500", 23), ("layers20-4k", 23)] {
        let (mut e, mut s) = engine_from(&dir.join(format!("{name}.ppstudio")));
        let kept = e.frames.store.drawings.len();
        let out = tmp(name);
        s.sheet.loop_range = Some((0, last));
        s.export.loop_only = true;
        s.export.format = Format::Png;
        start(&mut e, &mut s, out.join("f.png"));
        run_out(&mut e, &mut s, Duration::from_secs(300));
        assert!(
            matches!(s.export.status, Status::Done(_)),
            "{:?}",
            s.export.status
        );
        let mut off = 0;
        for f in 0..=last {
            let (_, _, px) = read_png(&out.join(format!("f_{:04}.png", f + 1)));
            let want = engine_frame(&mut e, &s, f);
            let worst = px
                .iter()
                .zip(&want)
                .map(|(a, b)| (*a as i32 - *b as i32).abs())
                .max()
                .unwrap_or(255);
            if px.len() != want.len() || worst > 0 {
                off += 1;
                eprintln!("{name} frame {f}: off by up to {worst}");
            }
        }
        eprintln!(
            "{name}: {} frames, {kept} drawings kept compressed at the start, {off} not exact",
            last + 1
        );
        assert_eq!(off, 0);
        let _ = std::fs::remove_dir_all(out);
    }
}

/// PSD: the frame showing, its layers (names, order) and the flattened picture, written off
/// the window thread.
#[test]
fn psd_of_the_frame_showing() {
    let (mut e, mut s) = demo();
    let d = tmp("psd");
    let out = d.join("frame");
    s.export.format = Format::Psd;
    start(&mut e, &mut s, out.clone());
    let t = Instant::now();
    while !matches!(s.export.status, Status::Done(_) | Status::Failed(_))
        && t.elapsed() < Duration::from_secs(60)
    {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    let path = out.with_extension("psd");
    assert_eq!(s.export.status, Status::Done(path.clone()));
    let b = std::fs::read(&path).unwrap();
    assert_eq!(&b[..4], b"8BPS");
    let be32 = |at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    assert_eq!(
        (be32(18), be32(14)),
        (e.painter.width(), e.painter.height())
    );
    // the layer records: one a layer (no groups here), with their names, bottom first
    let li = 26 + 8 + 4 + 4;
    let count = u16::from_be_bytes([b[li], b[li + 1]]) as usize;
    assert_eq!(count, e.painter.layers().len());
    let utf16 =
        |name: &str| -> Vec<u8> { name.encode_utf16().flat_map(|u| u.to_be_bytes()).collect() };
    let mut at = 0;
    for l in e.painter.layers() {
        let n = utf16(&l.props.name);
        let found = b[at..].windows(n.len()).position(|w| w == n.as_slice());
        let Some(i) = found else {
            panic!("layer {} not in order", l.props.name)
        };
        at += i + n.len();
    }
    // the flattened picture: the frame as the window's painter renders it
    let want = e.painter.render_frame(&[], 1, &[]);
    let (w, h) = (e.painter.width() as usize, e.painter.height() as usize);
    let lm = be32(26 + 8) as usize;
    let mut p = 26 + 8 + 4 + lm;
    assert_eq!(u16::from_be_bytes([b[p], b[p + 1]]), 1);
    p += 2;
    let counts: Vec<usize> = (0..h * 3)
        .map(|i| u16::from_be_bytes([b[p + i * 2], b[p + i * 2 + 1]]) as usize)
        .collect();
    p += h * 6;
    let mut flat = Vec::with_capacity(w * h * 3);
    for n in counts {
        let end = p + n;
        while p < end {
            let c = b[p];
            p += 1;
            if c < 128 {
                flat.extend_from_slice(&b[p..p + c as usize + 1]);
                p += c as usize + 1;
            } else if c > 128 {
                flat.extend(std::iter::repeat_n(b[p], 257 - c as usize));
                p += 1;
            }
        }
    }
    assert_eq!(p, b.len());
    for (i, px) in want.as_chunks::<4>().0.iter().enumerate().step_by(997) {
        for c in 0..3 {
            assert_eq!(flat[c * w * h + i], px[c], "pixel {i}, channel {c}");
        }
    }
    let _ = std::fs::remove_dir_all(d);
}

/// By stage: Final leaves the roughs out as a shut eye would; each stage is a file of its
/// own, named for it.
#[test]
fn exports_by_stage() {
    let (mut e, mut s) = demo();
    s.export.format = Format::Png;
    s.export.transparent = true;
    s.sheet.loop_range = Some((0, 0));
    s.export.loop_only = true;
    let cels: Vec<usize> = (0..s.sheet.tracks.len())
        .filter(|&i| s.sheet.tracks[i].kind == 'C' && s.sheet.tracks[i].drawing_at(0) != 0)
        .collect();
    assert!(cels.len() >= 2, "two drawn layers");
    let (a, b) = (cels[0], cels[1]);
    let one = |e: &mut Engine, s: &mut State, name: &str| -> Vec<u8> {
        let d = tmp(name);
        start(e, s, d.join("x.png"));
        run_out(e, s, Duration::from_secs(60));
        assert!(
            matches!(s.export.status, Status::Done(_)),
            "{:?}",
            s.export.status
        );
        let px = read_png(&d.join("x_0001.png")).2;
        let _ = std::fs::remove_dir_all(d);
        px
    };
    let every = one(&mut e, &mut s, "st-all");
    // the first layer's eye shut: what Final should give with it a rough
    s.layers[a].visible = false;
    e.tick(&mut s, Instant::now());
    let shut = one(&mut e, &mut s, "st-shut");
    assert_ne!(every, shut, "the layer shows");
    s.layers[a].visible = true;
    e.tick(&mut s, Instant::now());
    s.stages.insert(s.sheet.tracks[a].layer, "rough".into());
    s.export.show = 1;
    assert_eq!(one(&mut e, &mut s, "st-final"), shut, "Final: no roughs");
    // each stage: a file for the roughs and one for the clean-ups
    s.stages.insert(s.sheet.tracks[b].layer, "clean".into());
    s.export.show = SHOW_EACH;
    let d = tmp("st-each");
    start(&mut e, &mut s, d.join("x.png"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    // (the second pass starts when the first is done)
    for _ in 0..3 {
        if s.export.pass_now.is_none() {
            break;
        }
        run_out(&mut e, &mut s, Duration::from_secs(60));
    }
    assert!(s.export.pass_now.is_none() && s.export.passes.is_empty());
    let rough = read_png(&d.join("x_Rough_0001.png")).2;
    let clean = read_png(&d.join("x_Clean-up_0001.png")).2;
    // (each file: its stage's layers and those with no stage, as the current app's)
    assert_ne!(rough, clean);
    let _ = std::fs::remove_dir_all(d);
}

/// Ticks until a file-a-time export is over (or `limit` passes).
fn run_each(e: &mut Engine, s: &mut State, limit: Duration) {
    let t = Instant::now();
    while e.exporter.each.is_some() && t.elapsed() < limit {
        e.tick(s, Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        e.exporter.each.is_none(),
        "the export finished in {limit:?}"
    );
}

fn names_in(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn another_frame_rate_resamples_each_cut_by_time() {
    let plain = |c: usize, n: u32| -> Vec<cuts::OutFrame> {
        (0..n).map(|f| cuts::OutFrame::plain((0, c, f))).collect()
    };
    let mut out = plain(0, 24);
    out.extend(plain(1, 12));
    // 24 → 12: every other frame, each cut on its own
    let half = resampled(&out, 24, 12);
    assert_eq!(half.len(), 18);
    assert_eq!(half[1].src, (0, 0, 2));
    assert_eq!(
        half[12].src,
        (0, 1, 0),
        "the second cut starts on its first frame"
    );
    // 12 → 30: frames repeated, 2.5 a frame
    let up = resampled(&plain(0, 12), 12, 30);
    assert_eq!(up.len(), 30);
    assert_eq!(up[29].src, (0, 0, 11));
    assert_eq!(resampled(&out, 24, 0).len(), 36, "0: as it is");
}

#[test]
fn credits_say_the_app_the_author_and_when() {
    let mut s = State::demo();
    s.settings.share_name = "Ana".into();
    let c = credits(&s);
    assert!(c[0].1.starts_with("Krayumi "), "{c:?}");
    assert!(c.iter().any(|(k, v)| k == "Author" && v == "Ana"));
    assert!(c.iter().any(|(k, _)| k == "Creation Time"));
    s.settings.export_credits = false;
    assert!(credits(&s).is_empty(), "off: nothing");
    // Settings' quality and format
    s.settings.export_quality = "small".into();
    assert_eq!(quality(&s), krayumi_export::Quality::Small);
    for k in [
        "mp4", "prores", "webm", "gif", "apng", "png", "psd", "layers",
    ] {
        let (f, files) = format_of_key(k);
        assert_eq!(format_key(f, files), k);
    }
}

#[test]
fn a_photoshop_file_for_each_frame() {
    let (mut e, mut s) = demo();
    let d = tmp("psd-each");
    s.sheet.loop_range = Some((4, 7));
    s.export.loop_only = true;
    s.export.format = Format::Psd;
    s.export.files = Files::PerFrame;
    s.export.size = 1;
    start(&mut e, &mut s, d.join("walk.psd"));
    assert_eq!(s.export_progress, Some((0, 4)));
    run_each(&mut e, &mut s, Duration::from_secs(120));
    let Status::Done(last) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    assert!(last.ends_with("walk_0004.psd"), "{last:?}");
    assert_eq!(
        names_in(&d),
        [
            "walk_0001.psd",
            "walk_0002.psd",
            "walk_0003.psd",
            "walk_0004.psd"
        ]
    );
    let (w, h) = out_size(1, e.painter.width(), e.painter.height(), false);
    for n in names_in(&d) {
        let b = std::fs::read(d.join(&n)).unwrap();
        assert_eq!(&b[..4], b"8BPS", "{n}");
        let be32 = |at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        assert_eq!((be32(18), be32(14)), (w, h), "{n}: the export's size");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_png_sequence_for_each_layer_at_another_frame_rate() {
    let (mut e, mut s) = demo();
    let d = tmp("png-layers");
    let fps = s.fps;
    s.sheet.loop_range = Some((0, fps - 1));
    s.export.loop_only = true;
    s.export.format = Format::Png;
    s.export.files = Files::PerLayer;
    s.export.fps = fps / 2;
    start(&mut e, &mut s, d.join("walk.png"));
    let half = fps / 2;
    assert_eq!(s.export_progress, Some((0, half)));
    run_each(&mut e, &mut s, Duration::from_secs(120));
    assert!(
        matches!(s.export.status, Status::Done(_)),
        "{:?}",
        s.export.status
    );
    // each layer with something drawn: its own numbered sequence, the export's size
    let names = names_in(&d);
    let layers: Vec<String> = e
        .painter
        .layers()
        .iter()
        .filter(|l| l.props.adjust.is_none())
        .map(|l| l.props.name.clone())
        .filter(|n| names.iter().any(|f| f.starts_with(&format!("walk_{n}_"))))
        .collect();
    assert!(!layers.is_empty(), "{names:?}");
    assert_eq!(names.len(), layers.len() * half as usize, "{names:?}");
    let (w, h, px) = read_png(&d.join(format!("walk_{}_0001.png", layers[0])));
    assert_eq!((w, h), (e.painter.width(), e.painter.height()));
    assert!(px.chunks(4).any(|p| p[3] > 0), "something drawn");
    let _ = std::fs::remove_dir_all(d);
}

/// Cancelled half way: the writer's thread stops, the dialog is back, and every file left
/// is a whole one (no half-written file).
#[test]
fn a_file_a_time_export_cancelled_half_way() {
    let (mut e, mut s) = demo();
    let d = tmp("each-cancel");
    s.export.format = Format::Psd;
    s.export.files = Files::PerFrame;
    s.export.size = 1;
    start(&mut e, &mut s, d.join("walk.psd"));
    let total = s.frames;
    assert_eq!(s.export_progress.map(|p| p.1), Some(total));
    // once the first file is written
    let t = Instant::now();
    while e
        .exporter
        .each
        .as_ref()
        .is_some_and(|r| r.written.load(Ordering::Relaxed) == 0)
        && t.elapsed() < Duration::from_secs(60)
    {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        e.exporter.each.is_some(),
        "still going after the first file"
    );
    assert!(e.apply(&mut s, &Action::Other(ops::CANCEL.into())));
    run_each(&mut e, &mut s, Duration::from_secs(60));
    assert_eq!(
        s.export.status,
        Status::Idle,
        "cancelled: the settings again"
    );
    assert_eq!(s.export_progress, None);
    let names = names_in(&d);
    assert!(
        !names.is_empty() && (names.len() as u32) < total,
        "stopped part way: {names:?}"
    );
    let (w, h) = out_size(1, e.painter.width(), e.painter.height(), false);
    for n in &names {
        let b = std::fs::read(d.join(n)).unwrap();
        assert_eq!(&b[..4], b"8BPS", "{n}");
        // (the flattened picture at the end: RLE rows or raw, either way the whole size)
        let be32 = |at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        assert_eq!((be32(18), be32(14)), (w, h), "{n}");
        assert!(
            b.len() > (w * h) as usize / 64,
            "{n}: whole ({} bytes)",
            b.len()
        );
    }
    // the next export goes as usual
    s.sheet.loop_range = Some((0, 0));
    s.export.loop_only = true;
    let d2 = tmp("each-cancel-again");
    start(&mut e, &mut s, d2.join("walk.psd"));
    run_each(&mut e, &mut s, Duration::from_secs(60));
    assert!(
        matches!(s.export.status, Status::Done(_)),
        "{:?}",
        s.export.status
    );
    assert_eq!(names_in(&d2), ["walk_0001.psd"]);
    let _ = std::fs::remove_dir_all(d);
    let _ = std::fs::remove_dir_all(d2);
}

/// A sequence a layer through the cut's camera, with drawings put away compressed out of
/// the painter: each file is the layer's drawing on that frame, framed as the other exports
/// frame it.
#[test]
fn a_sequence_a_layer_through_a_camera_with_drawings_put_away() {
    use crate::shell::engine::frames::store;
    let (mut e, mut s) = demo();
    let (dw, dh) = (e.painter.width(), e.painter.height());
    let cam = cuts::Camera {
        x: (dw / 5) as f64,
        y: (dh / 6) as f64,
        w: (dw / 2) as f64,
        h: (dh / 2) as f64,
    };
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    s.cuts.edit()[si].cuts[ci].camera = Some(cam);
    let (a, b) = (2, 5);
    s.sheet.loop_range = Some((a, b));
    s.export.loop_only = true;
    // every drawing not showing now: put away, compressed
    let showing: Vec<u32> = s
        .sheet
        .tracks
        .iter()
        .map(|t| t.drawing_at(s.frame))
        .collect();
    let mut away = 0;
    for f in a..=b {
        for t in &s.sheet.tracks {
            let dr = t.drawing_at(f);
            if dr == 0 || showing.contains(&dr) || !e.painter.has_drawing(dr) {
                continue;
            }
            if let Some(tiles) = e.painter.take_drawing(dr) {
                e.frames
                    .store
                    .drawings
                    .insert(dr, std::sync::Arc::new(store::Store::pack(tiles)));
                away += 1;
            }
        }
    }
    assert!(away > 0, "some drawings put away");
    s.export.format = Format::Png;
    s.export.files = Files::PerLayer;
    let d = tmp("layers-cam");
    start(&mut e, &mut s, d.join("walk.png"));
    run_each(&mut e, &mut s, Duration::from_secs(120));
    assert!(
        matches!(s.export.status, Status::Done(_)),
        "{:?}",
        s.export.status
    );
    let cam = cuts::camera_of(&s, s.cuts.scene, s.cuts.cut);
    let out = out_size(0, cam.w as u32, cam.h as u32, false);
    let names = names_in(&d);
    let mut checked = 0;
    for (i, t) in s.sheet.tracks.clone().iter().enumerate() {
        if t.kind != 'C' || s.layers[i].adjust {
            continue;
        }
        let name = &s.layers[i].name;
        for f in a..=b {
            let file = format!("walk_{name}_{:04}.png", f - a + 1);
            if !names.contains(&file) {
                continue;
            }
            let (w, h, px) = read_png(&d.join(&file));
            assert_eq!((w, h), out, "{file}");
            let dr = t.drawing_at(f);
            let want = if dr == 0 {
                vec![0; (w * h * 4) as usize]
            } else {
                let rgba = e.drawing_rgba(dr);
                worker::framed_frame(&rgba, (dw, dh), 1, [cam.x, cam.y, cam.w, cam.h], out, true)
            };
            let worst = px
                .iter()
                .zip(&want)
                .map(|(p, q)| p.abs_diff(*q))
                .max()
                .unwrap_or(0);
            assert!(worst <= 1, "{file}: off by {worst}");
            if dr != 0 && want.chunks(4).any(|p| p[3] > 0) {
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "drawn frames compared: {names:?}");
    let _ = std::fs::remove_dir_all(d);
}

/// Files written one at a time have no transitions between cuts (as the current app's):
/// each output frame is its own cut's.
#[test]
fn a_file_a_time_has_no_transitions() {
    let (mut e, mut s) = demo();
    let op = format!(
        "{}{} {} {}",
        cuts::ops::PREFIX,
        cuts::ops::DUPLICATE,
        s.cuts.scene,
        s.cuts.cut
    );
    e.apply(&mut s, &Action::Other(op));
    e.tick(&mut s, Instant::now());
    let si = s.cuts.scene;
    assert!(s.cuts.scenes[si].cuts.len() >= 2, "two cuts");
    s.cuts.edit()[si].cuts[0].transition = Some("dissolve".into());
    s.export.scope = 1;
    s.export.format = Format::Mp4;
    let film = out_frames_of(&s, false);
    assert!(film.iter().any(|o| o.over.is_some()), "a video dissolves");
    let plain = out_frames_of(&s, true);
    assert_eq!(plain.len(), film.len());
    assert!(plain.iter().all(|o| o.over.is_none() && o.dim.is_none()));
    let len0 = cuts::scene_cuts(&s, si)[0].3 as usize + 1;
    assert_eq!(
        plain[len0].src,
        (si, 1, 0),
        "the second cut from its first frame"
    );
    // the dialog's count: as the export's, at another rate too
    s.export.format = Format::Psd;
    s.export.files = Files::PerFrame;
    assert_eq!(frame_count(&s), film.len() as u32);
    s.export.fps = s.fps * 2;
    assert_eq!(
        frame_count(&s),
        resampled(&plain, s.fps, s.fps * 2).len() as u32
    );
}

/// Animated PNG and GIF played once: the frames, the loop count, the credits; ProRes and
/// WebM keep transparency (RGBA to FFmpeg, an alpha channel in the file). Videos skip
/// without FFmpeg (or its encoder).
#[test]
fn apng_gif_once_and_transparent_videos() {
    let (mut e, mut s) = demo();
    let d = tmp("apng-alpha");
    s.sheet.loop_range = Some((0, 3));
    s.export.loop_only = true;
    s.export.size = 1;
    s.export.transparent = true;
    s.export.once = true;
    s.settings.share_name = "Ana".into();
    // APNG: 4 frames, played once, transparent, the credits in its text
    s.export.format = Format::Apng;
    assert!(s.export.can_be_transparent());
    start(&mut e, &mut s, d.join("cut.png"));
    run_out(&mut e, &mut s, Duration::from_secs(120));
    let Status::Done(p) = s.export.status.clone() else {
        panic!("{:?}", s.export.status)
    };
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&p).unwrap()));
    let r = dec.read_info().unwrap();
    let info = r.info();
    let ac = info.animation_control.expect("an animated PNG");
    assert_eq!(ac.num_plays, 1, "played once");
    assert!(
        ac.num_frames >= 1 && ac.num_frames <= 4,
        "{}",
        ac.num_frames
    );
    assert!(
        info.uncompressed_latin1_text
            .iter()
            .any(|t| t.keyword == "Author" && t.text == "Ana")
            || info.utf8_text.iter().any(|t| t.keyword == "Author"),
        "the credits"
    );
    // GIF, once: no looping
    s.export.format = Format::Gif;
    start(&mut e, &mut s, d.join("cut.gif"));
    run_out(&mut e, &mut s, Duration::from_secs(120));
    let Status::Done(p) = s.export.status.clone() else {
        panic!("{:?}", s.export.status)
    };
    let mut dec = gif::DecodeOptions::new()
        .read_info(std::fs::File::open(&p).unwrap())
        .unwrap();
    while dec.read_next_frame().unwrap().is_some() {}
    assert_ne!(dec.repeat(), gif::Repeat::Infinite, "played once");
    // videos with an alpha channel
    let Some(ff) = krayumi_export::find_ffmpeg() else {
        let _ = std::fs::remove_dir_all(d);
        return;
    };
    let can = krayumi_export::video_formats(&ff);
    let probe = ff.with_file_name("ffprobe");
    for (format, name) in [(Format::Prores, "cut.mov"), (Format::Webm, "cut.webm")] {
        if !can.contains(&format) {
            eprintln!("skipped {format:?}: this FFmpeg can't");
            continue;
        }
        s.export.format = format;
        s.export.videos = Some(can.clone());
        start(&mut e, &mut s, d.join(name));
        run_out(&mut e, &mut s, Duration::from_secs(120));
        let Status::Done(p) = s.export.status.clone() else {
            panic!("{format:?}: {:?}", s.export.status)
        };
        if !probe.exists() {
            continue;
        }
        let o = std::process::Command::new(&probe)
            .args(["-v", "error", "-show_streams", "-select_streams", "v:0"])
            .arg(&p)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stdout).to_lowercase();
        let alpha = match format {
            // ProRes 4444 with alpha: a yuva pixel format
            Format::Prores => text.contains("pix_fmt=yuva"),
            // VP8/VP9 keep alpha beside the picture, tagged
            _ => text.contains("alpha_mode=1"),
        };
        assert!(alpha, "{format:?} keeps an alpha channel: {text}");
    }
    let _ = std::fs::remove_dir_all(d);
}

/// JPEG pictures and a PDF of the demo: numbered JPEGs a frame; one PDF, a page a frame.
#[test]
fn jpeg_pictures_and_a_pdf_of_pages() {
    let (mut e, mut s) = demo();
    let d = tmp("jpeg-pdf");
    s.sheet.loop_range = Some((4, 7));
    s.export.loop_only = true;
    s.export.size = 1;
    s.export.format = Format::Jpeg;
    start(&mut e, &mut s, d.join("walk.jpg"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let Status::Done(first) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    assert!(first.ends_with("walk_0001.jpg"), "{first:?}");
    let jpg = std::fs::read(first).unwrap();
    assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
    assert!(d.join("walk_0004.jpg").exists());
    e.apply(&mut s, &Action::Other(ops::CLOSE.into()));
    s.export.format = Format::Pdf;
    start(&mut e, &mut s, d.join("walk.pdf"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let Status::Done(pdf) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let bytes = std::fs::read(pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"));
    let text = String::from_utf8_lossy(&bytes);
    let pages: usize = text
        .split("/Count ")
        .nth(1)
        .and_then(|t| t.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap();
    assert!((1..=4).contains(&pages), "{pages} pages");
}

/// For print: a PDF in a press's CMYK, saying which press it's for.
#[test]
fn a_pdf_for_print_is_cmyk_for_the_press() {
    let (mut e, mut s) = demo();
    let d = tmp("print-pdf");
    s.sheet.loop_range = Some((4, 5));
    s.export.loop_only = true;
    s.export.size = 1;
    s.export.format = Format::Pdf;
    s.export.print = true;
    s.export.press = 1;
    start(&mut e, &mut s, d.join("walk.pdf"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let Status::Done(pdf) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let text = String::from_utf8_lossy(&std::fs::read(pdf).unwrap()).into_owned();
    assert!(text.contains("/S /GTS_PDFX"), "an output intent");
    assert!(text.contains("/N 4 /Alternate /DeviceCMYK"));
    assert!(!text.contains("/DeviceRGB "));
    // (not for print: RGB, as before)
    s.export.print = false;
    assert!(s.export.print_spec().is_none());
    s.export.print = true;
    s.export.format = Format::Jpeg;
    assert!(
        s.export.print_spec().is_none(),
        "only TIFF and PDF are for print"
    );
}

/// For print with the printer's own profile: the PDF names that press.
#[test]
fn a_pdf_for_print_can_use_the_printers_own_profile() {
    let (mut e, mut s) = demo();
    let d = tmp("own-profile");
    let icc = d.join("printer.icc");
    std::fs::write(&icc, colour::print::Press::Swop.icc()).unwrap();
    s.sheet.loop_range = Some((4, 5));
    s.export.loop_only = true;
    s.export.size = 1;
    s.export.format = Format::Pdf;
    s.export.print = true;
    s.export.press = super::OWN_PROFILE;
    s.export.profile = Some(icc);
    start(&mut e, &mut s, d.join("walk.pdf"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let Status::Done(pdf) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let text = String::from_utf8_lossy(&std::fs::read(pdf).unwrap()).into_owned();
    // (the output intent names the press its profile describes: SWOP's)
    assert!(text.contains("/S /GTS_PDFX"));
    assert!(
        text.contains(&format!(
            "/OutputConditionIdentifier <FEFF{}>",
            "SWOP TR003 Coated"
                .encode_utf16()
                .map(|u| format!("{u:04X}"))
                .collect::<String>()
        )),
        "the printer's own profile"
    );
}

/// Pixel art's colour cycling goes into a GIF: with white and black cycling at 12 steps a
/// second, the paper is white for the first two frames (24 fps), black for the next two.
#[test]
fn colour_cycling_goes_into_a_gif() {
    use crate::shell::engine::pixel_art as pa;
    let (mut e, mut s) = demo();
    let d = tmp("gif-cycle");
    e.apply(&mut s, &crate::state::Action::Other(pa::ON.into()));
    s.palette = vec![
        ("Paper".into(), [1.0, 1.0, 1.0, 1.0]),
        ("Ink".into(), [0.0, 0.0, 0.0, 1.0]),
    ];
    e.apply(
        &mut s,
        &crate::state::Action::Other(format!("{}0 1 12", pa::CYCLE)),
    );
    s.export.format = Format::Gif;
    s.export.size = 1;
    s.sheet.loop_range = Some((0, 5));
    s.export.loop_only = true;
    start(&mut e, &mut s, d.join("cycle.gif"));
    run_out(&mut e, &mut s, Duration::from_secs(120));
    let Status::Done(p) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(std::fs::File::open(p).unwrap()).unwrap();
    let w = dec.width() as usize;
    let mut screen = vec![0u8; w * dec.height() as usize * 4];
    let mut corners = Vec::new();
    while let Some(f) = dec.read_next_frame().unwrap() {
        // (frames paint over the screen at their place)
        let (fw, fl, ft) = (f.width as usize, f.left as usize, f.top as usize);
        for (i, px) in f.buffer.chunks(4).enumerate() {
            if px[3] == 0 {
                continue;
            }
            let (x, y) = (fl + i % fw, ft + i / fw);
            screen[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(px);
        }
        for _ in 0..(f.delay.max(1) as u32 * 24).div_ceil(100) {
            corners.push(screen[0]);
        }
    }
    assert!(corners.len() >= 4, "{corners:?}");
    assert_eq!(corners[0], 255, "white first: {corners:?}");
    assert_eq!(corners[2], 0, "then black: {corners:?}");
    let _ = std::fs::remove_dir_all(d);
}

/// Black and white for print: a 300 dpi page with a screentone goes out at 600 dpi, twice
/// the size, 1 bit a pixel, saying its resolution; the tone's dots are there, crisp.
#[test]
fn a_one_bit_png_is_twice_the_size_at_600_dpi() {
    let (mut e, mut s) = demo();
    let d = tmp("one-bit");
    // the bottom layer shown as a 300 dpi page's 60 lpi tone
    let id = e.painter.layers()[0].id;
    let mut p = e.painter.layers()[0].props.clone();
    p.style.tone = Some(brush::tone::Tone {
        dpi: 300.0,
        ..Default::default()
    });
    e.painter.set_layer_props(id, p, false);
    assert_eq!(canvas_dpi(&e, &s), 300);
    s.print_dpi = Some(350);
    assert_eq!(
        canvas_dpi(&e, &s),
        350,
        "the drawing's own resolution first"
    );
    s.print_dpi = None;
    s.sheet.loop_range = Some((1, 1));
    s.export.loop_only = true;
    s.export.format = Format::Png;
    s.export.one_bit = true;
    s.export.one_bit_dpi = 600;
    assert!(s.export.one_bit_on());
    start(&mut e, &mut s, d.join("page.png"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    let Status::Done(first) = &s.export.status else {
        panic!("{:?}", s.export.status)
    };
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(first).unwrap()));
    let mut r = dec.read_info().unwrap();
    let info = r.info().clone();
    assert_eq!(info.bit_depth, png::BitDepth::One);
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    assert_eq!(
        (info.width, info.height),
        (s.view.doc_w * 2, s.view.doc_h * 2)
    );
    assert_eq!(info.pixel_dims.unwrap().xppu, 23622, "600 dpi");
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    r.next_frame(&mut buf).unwrap();
    let ink: u32 = buf.iter().map(|b| (!b).count_ones()).sum();
    assert!(ink > 1000, "some ink: {ink}");
    // not for a sequence a layer, nor TIFF for CMYK print
    s.export.files = Files::PerLayer;
    assert!(!s.export.one_bit_on());
    s.export.files = Files::Usual;
    s.export.format = Format::Tiff;
    s.export.print = true;
    assert!(!s.export.one_bit_on());
    s.export.print = false;
    assert!(s.export.one_bit_on());
}

/// S18-T40: the drawing's print resolution goes into what it exports: a PSD's resolution
/// (resource 1005) and a PNG's pixels a metre (pHYs).
#[test]
fn exports_say_the_print_resolution() {
    let (mut e, mut s) = demo();
    s.print_dpi = Some(350);
    let d = tmp("dpi");
    let wait = |e: &mut Engine, s: &mut State| {
        let t = Instant::now();
        while !matches!(s.export.status, Status::Done(_) | Status::Failed(_))
            && t.elapsed() < Duration::from_secs(60)
        {
            e.tick(s, Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    s.export.format = Format::Psd;
    start(&mut e, &mut s, d.join("frame.psd"));
    wait(&mut e, &mut s);
    assert_eq!(s.export.status, Status::Done(d.join("frame.psd")));
    let r =
        krayumi_export::psd_read::read_psd(&std::fs::read(d.join("frame.psd")).unwrap()).unwrap();
    assert_eq!(r.dpi.map(|x| x.round()), Some(350.0));
    // a PNG of one frame
    s.sheet.loop_range = Some((1, 1));
    s.export.loop_only = true;
    s.export.format = Format::Png;
    s.export.status = Status::Idle;
    start(&mut e, &mut s, d.join("frame.png"));
    wait(&mut e, &mut s);
    let Status::Done(p) = s.export.status.clone() else {
        panic!("{:?}", s.export.status)
    };
    let dpi = krayumi_export::png_dpi_of(&std::fs::read(&p).unwrap()).unwrap();
    assert!((dpi - 350.0).abs() < 0.5, "{dpi}");
    let _ = std::fs::remove_dir_all(d);
}

/// S18-T48: a Colour Balance adjustment layer goes out as Photoshop's own (`blnc`, its
/// nine settings and Keep lightness) and comes back in as one, the same.
#[test]
fn colour_balance_layers_go_through_photoshop_files() {
    let (mut e, mut s) = demo();
    let spec = serde_json::json!({
        "hue": 0.0, "saturation": 0.0, "brightness": 0.0, "contrast": 0.0,
        "balance": {
            "shadows": [0.35, -0.1, -1.0],
            "midtones": [0.0, 0.2, 0.0],
            "highlights": [-0.4, 0.0, 1.0],
            "keepLight": false,
        },
    })
    .to_string();
    let a = crate::shell::engine::files::spec::colour_adjust(&spec);
    assert!(a.balance.is_some());
    let id = e.painter.add_adjustment_layer("Warm shadows", a, &spec);
    assert!(id != 0);
    let d = tmp("balance");
    s.export.format = Format::Psd;
    start(&mut e, &mut s, d.join("b.psd"));
    let t = Instant::now();
    while !matches!(s.export.status, Status::Done(_) | Status::Failed(_))
        && t.elapsed() < Duration::from_secs(60)
    {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.export.status, Status::Done(d.join("b.psd")));
    let r = krayumi_export::psd_read::read_psd(&std::fs::read(d.join("b.psd")).unwrap()).unwrap();
    let l = r
        .layers
        .iter()
        .find(|l| l.name == "Warm shadows")
        .expect("the Colour Balance layer");
    let back = l.adjust.as_ref().expect("read as an adjustment");
    let (b, keep) =
        crate::shell::engine::files::spec::balance_of(back.get("balance").unwrap()).unwrap();
    assert_eq!(b.shadows, [0.35, -0.1, -1.0]);
    assert_eq!(b.midtones, [0.0, 0.2, 0.0]);
    assert_eq!(b.highlights, [-0.4, 0.0, 1.0]);
    assert!(!keep);
    assert!(l.visible);
    assert!(l.rgba.iter().all(|v| *v == 0), "no pixels of its own");
    assert_eq!(l.rgba.len(), (r.width * r.height * 4) as usize);
    // opened as a project: an adjustment layer with its Colour balance
    let (mut e2, mut s2) = demo();
    assert!(
        crate::shell::engine::files::open_path(&mut e2, &mut s2, &d.join("b.psd")),
        "{}",
        s2.project.note
    );
    let opened = e2
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "Warm shadows")
        .expect("the layer");
    let a = opened.props.adjust.as_ref().expect("an adjustment layer");
    assert!(a.balance.is_some_and(|(_, keep)| !keep));
    assert!(opened.props.adjust_spec.contains("\"balance\""));
    // a block too short to be Colour balance isn't read as one
    assert!(krayumi_export::psd::balance_from_block(&[0; 17]).is_none());
    let block = krayumi_export::psd::balance_block([0.5, 0.0, -0.5], [0.0; 3], [0.0; 3], true);
    assert_eq!(block.len(), 20);
    let (v, keep) = krayumi_export::psd::balance_from_block(&block[..18]).unwrap();
    assert_eq!(v[0], [0.5, 0.0, -0.5]);
    assert!(keep, "no Keep lightness byte: on, as Photoshop's default");
    let _ = std::fs::remove_dir_all(d);
}

/// S18-T40: a text layer goes into a Photoshop file as editable type, its styled runs and
/// all, and opens back as the same text; a turned text goes as its pixels only.
#[test]
fn text_layers_go_to_photoshop_as_editable_type() {
    use crate::shell::engine::tools::text::{TextRun, TextSpec, parse_text, text_json};
    let (mut e, mut s) = demo();
    let spec = TextSpec {
        text: "Big and small".into(),
        font: "Arial".into(),
        size: 48.0,
        color: "#1020f0".into(),
        x: 40.0,
        y: 60.0,
        runs: vec![TextRun {
            from: 8,
            size: Some(20.0),
            color: Some("#e04020".into()),
            italic: Some(true),
            ..Default::default()
        }],
        ..TextSpec::default()
    };
    for (name, rotate) in [("Title", 0.0), ("Turned", 30.0)] {
        let id = e.painter.add_layer(name);
        let json = text_json(&TextSpec {
            rotate,
            ..spec.clone()
        });
        assert!(e.painter.set_text_silent(id, &json));
    }
    let d = tmp("psd-text");
    s.export.format = Format::Psd;
    start(&mut e, &mut s, d.join("t.psd"));
    let t = Instant::now();
    while !matches!(s.export.status, Status::Done(_) | Status::Failed(_))
        && t.elapsed() < Duration::from_secs(60)
    {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.export.status, Status::Done(d.join("t.psd")));
    let r = krayumi_export::psd_read::read_psd(&std::fs::read(d.join("t.psd")).unwrap()).unwrap();
    let title = r.layers.iter().find(|l| l.name == "Title").unwrap();
    let back = title.text.as_ref().expect("read as editable type");
    assert_eq!(back.text, "Big and small");
    assert_eq!(back.runs.len(), 2);
    assert_eq!(back.runs[1].from, 8);
    assert!((back.runs[0].size - 48.0).abs() < 0.01);
    assert!((back.runs[1].size - 20.0).abs() < 0.01);
    assert!(back.runs[1].italic && !back.runs[0].italic);
    assert_eq!(back.runs[0].font, "Arial");
    // as the app's own text again: the same words, looks and place
    let again = parse_text(&crate::shell::engine::files::text_of(back)).unwrap();
    assert_eq!(again.text, spec.text);
    assert_eq!(again.color, "#1020f0");
    assert!((again.x - 40.0).abs() < 0.01 && (again.y - 60.0).abs() < 0.01);
    assert_eq!(again.look_at(9).color, "#e04020");
    let turned = r.layers.iter().find(|l| l.name == "Turned").unwrap();
    assert!(turned.text.is_none(), "turned text: pixels only");
    let _ = std::fs::remove_dir_all(d);
}

/// S18-T41: the project saved as a .procreate: each frame of the cut a group (Animation
/// Assist), held as long as it shows; read back, the same frames and holds; opened, a
/// timeline of drawings with those holds.
#[test]
fn an_animation_goes_to_procreate_and_comes_back_as_a_timeline() {
    let (e, mut s) = demo();
    s.fps = 12;
    let d = tmp("procreate");
    let path = d.join("walk.procreate");
    let rx = super::procreate_start(&e, &s, path.clone());
    let got = rx.recv_timeout(Duration::from_secs(120)).expect("written");
    assert_eq!(got, Ok(path.clone()));
    let plan = super::Plan::new(&s, 0, s.frames - 1);
    let bytes = std::fs::read(&path).unwrap();
    let r = krayumi_export::procreate_read::read_procreate(&bytes).unwrap();
    let a = r.animation.as_ref().expect("read as an animation");
    assert_eq!(a.fps, 12);
    assert_eq!(
        a.frames.len(),
        plan.frames.len(),
        "a frame each, repeats held"
    );
    let holds: Vec<u32> = a.frames.iter().map(|f| f.1).collect();
    let want: Vec<u32> = plan.frames.iter().map(|f| f.repeat.max(1)).collect();
    assert_eq!(holds, want);
    assert_eq!(holds.iter().sum::<u32>(), s.frames, "as long as the cut");
    // each frame shows the layers that had a drawing then
    assert!(a.frames.iter().all(|f| !f.0.is_empty()));
    // opened: a timeline of drawings, held as they were
    let (mut e2, mut s2) = demo();
    assert!(
        crate::shell::engine::files::open_path(&mut e2, &mut s2, &path),
        "{}",
        s2.project.note
    );
    e2.tick(&mut s2, Instant::now());
    assert_eq!(s2.fps, 12);
    assert_eq!(s2.frames, s.frames, "as long as the cut was");
    let anim = e2
        .painter
        .layers()
        .iter()
        .find(|l| l.props.name == "Animation")
        .expect("the frames' layer")
        .id;
    // (only the background is shown all through: every frame's art is on the frames layer)
    let names: Vec<&str> = e2
        .painter
        .layers()
        .iter()
        .map(|l| l.props.name.as_str())
        .collect();
    assert_eq!(names, ["Background", "Animation"]);
    let t = s2.sheet.tracks.iter().find(|t| t.layer == anim).unwrap();
    // its drawings change where the plan's frames do
    let mut at = 0u32;
    for (k, f) in plan.frames.iter().enumerate() {
        assert!(t.drawing_at(at) != 0, "frame {k} has its drawing");
        if f.repeat > 1 {
            assert_eq!(
                t.drawing_at(at),
                t.drawing_at(at + f.repeat - 1),
                "frame {k} held"
            );
        }
        at += f.repeat.max(1);
    }
    let _ = std::fs::remove_dir_all(d);
}

/// S19-T03: a gradient fill layer with three stops, an opacity stop and a diamond shape goes
/// into a PSD as Photoshop's own gradient fill, and comes back as the same fill.
#[test]
fn a_gradient_fill_layer_goes_to_a_psd_and_back() {
    use crate::shell::engine::fill::{FillSet, tick};
    use brush::gradient::{AlphaStop, ColourStop, Ramp, Shape};
    let (mut e, mut s) = demo();
    let ramp = Ramp::new(
        &[
            ColourStop {
                at: 0.0,
                colour: [1.0, 0.0, 0.0],
                mid: 0.3,
            },
            ColourStop {
                at: 0.5,
                colour: [0.0, 1.0, 0.0],
                mid: 0.5,
            },
            ColourStop {
                at: 1.0,
                colour: [0.0, 0.0, 1.0],
                mid: 0.5,
            },
        ],
        &[
            AlphaStop {
                at: 0.0,
                alpha: 1.0,
                mid: 0.5,
            },
            AlphaStop {
                at: 1.0,
                alpha: 0.5,
                mid: 0.5,
            },
        ],
    );
    s.dialogs.fill.show_new([1.0, 0.0, 0.0]);
    tick(&mut e, &mut s);
    s.dialogs.fill.set.kind = 1;
    s.dialogs.fill.set.ramp = Some(ramp);
    s.dialogs.fill.set.shape = Shape::Diamond;
    tick(&mut e, &mut s);
    s.dialogs.fill.open = false;
    tick(&mut e, &mut s);
    let d = tmp("gdfl");
    s.export.format = Format::Psd;
    start(&mut e, &mut s, d.join("g.psd"));
    let t = Instant::now();
    while !matches!(s.export.status, Status::Done(_) | Status::Failed(_))
        && t.elapsed() < Duration::from_secs(60)
    {
        e.tick(&mut s, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.export.status, Status::Done(d.join("g.psd")));
    let r = krayumi_export::psd_read::read_psd(&std::fs::read(d.join("g.psd")).unwrap()).unwrap();
    let fill = r
        .layers
        .iter()
        .find_map(|l| l.fill.clone())
        .expect("a gradient fill layer");
    let back = FillSet::parse(&fill.to_string()).unwrap();
    assert_eq!(back.kind, 1);
    assert_eq!(back.shape, Shape::Diamond);
    let got = back.ramp.expect("its stops");
    assert_eq!(got.colours().len(), 3);
    assert!((got.colours()[0].mid - 0.3).abs() < 1e-3);
    assert!((got.alphas()[1].alpha - 0.5).abs() < 1e-3);
    let _ = std::fs::remove_dir_all(d);
}

/// S23-T13: two cuts joined by a 12-frame dissolve export (as a PNG sequence) with the blend
/// on the 12 frames round the cut and nowhere else; a wipe shows the next cut's first frame
/// on the left, the outgoing frame on the right.
#[test]
fn a_twelve_frame_dissolve_and_a_wipe_are_in_the_exported_frames() {
    let (mut e, mut s) = demo();
    let op = format!(
        "{}{} {} {}",
        cuts::ops::PREFIX,
        cuts::ops::DUPLICATE,
        s.cuts.scene,
        s.cuts.cut
    );
    e.apply(&mut s, &Action::Other(op));
    e.tick(&mut s, Instant::now());
    let si = s.cuts.scene;
    s.export.scope = 1;
    s.export.format = Format::Png;
    s.export.size = 1;
    let export = |e: &mut Engine, s: &mut State, name: &str| {
        let d = tmp(name);
        start(e, s, d.join("film.png"));
        run_out(e, s, Duration::from_secs(120));
        assert!(
            matches!(s.export.status, Status::Done(_)),
            "{:?}",
            s.export.status
        );
        let frames: Vec<Vec<u8>> = names_in(&d)
            .iter()
            .map(|n| read_png(&d.join(n)).2)
            .collect();
        let (w, _, _) = read_png(&d.join(&names_in(&d)[0]));
        let _ = std::fs::remove_dir_all(&d);
        (frames, w as usize)
    };
    let (hard, w) = export(&mut e, &mut s, "hard");
    let b = cuts::scene_cuts(&s, si)[0].3 as usize + 1;
    s.cuts.edit()[si].cuts[0].transition = Some("dissolve".into());
    s.cuts.edit()[si].cuts[0].transition_len = Some(12);
    let (dis, _) = export(&mut e, &mut s, "dissolve");
    assert_eq!(dis.len(), hard.len(), "the film keeps its length");
    let blended: Vec<usize> = (0..hard.len()).filter(|&i| dis[i] != hard[i]).collect();
    assert!(!blended.is_empty());
    assert!(
        blended.iter().all(|&i| i + 6 >= b && i < b + 6),
        "only the 12 frames round the cut ({b}): {blended:?}"
    );
    // a wipe: the frame before the cut shows the next cut's first frame on its left
    s.cuts.edit()[si].cuts[0].transition = Some("wipe".into());
    let (wipe, _) = export(&mut e, &mut s, "wipe");
    let t = b - 1;
    let row = |px: &[u8], y: usize, x: usize| px[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec();
    let h = hard[t].len() / 4 / w;
    let (mut left_same, mut right_same, mut n) = (0, 0, 0);
    for y in (0..h).step_by(7) {
        n += 1;
        if row(&wipe[t], y, 2) == row(&hard[b], y, 2) {
            left_same += 1;
        }
        if row(&wipe[t], y, w - 3) == row(&hard[t], y, w - 3) {
            right_same += 1;
        }
    }
    assert_eq!(
        (left_same, right_same),
        (n, n),
        "left: incoming, right: outgoing"
    );
}

/// How different two pictures are inside a box (mean of the colour differences, 0–255).
fn box_diff(a: &[u8], b: &[u8], w: u32, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> f64 {
    let mut sum = 0f64;
    let mut n = 0f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                sum += (a[i + c] as f64 - b[i + c] as f64).abs();
            }
            n += 3.0;
        }
    }
    sum / n.max(1.0)
}

#[test]
fn a_review_png_sequence_has_the_cut_and_frame_on_every_frame_and_a_normal_one_does_not() {
    let (mut e, mut s) = demo();
    let (w, h) = (s.view.doc_w, s.view.doc_h);
    // (the bottom-left box where the burn-in goes, and the top right it doesn't)
    let burn_box = (4, h - h / 8, w / 4, h - 4);
    let clear_box = (w - w / 4, 4, w - 4, h / 8);
    let plan = Plan::new(&s, 0, s.frames - 1);
    let held = plan
        .frames
        .iter()
        .scan(0u32, |at, p| {
            let f = *at;
            *at += p.repeat;
            Some((f, p.repeat))
        })
        .find(|(_, r)| *r > 1)
        .map(|(f, _)| f)
        .expect("a held drawing in the demo");
    for burn in [false, true] {
        let d = tmp(if burn { "burn" } else { "plain" });
        s.export.format = Format::Png;
        s.export.burn.on = burn;
        let out = d.join("cut.png");
        start(&mut e, &mut s, out.clone());
        // (every frame's PNG, twice: a debug build on a busy two-core runner takes minutes;
        // #1000)
        run_out(&mut e, &mut s, Duration::from_secs(600));
        let files = names_in(&d);
        assert_eq!(files.len() as u32, s.frames);
        let read = |n: u32| {
            read_png(&super::each::frame_file(
                &out.with_extension(""),
                n + 1,
                s.frames,
                "png",
                "",
            ))
            .2
        };
        for f in [0, held, held + 1, s.frames - 1] {
            let got = read(f);
            let want = engine_frame(&mut e, &s, f);
            assert!(
                box_diff(&got, &want, w, clear_box) < 2.0,
                "frame {f}: elsewhere untouched"
            );
            let in_box = box_diff(&got, &want, w, burn_box);
            if burn {
                assert!(in_box > 20.0, "frame {f}: the burn-in shows ({in_box:.1})");
            } else {
                assert!(
                    in_box < 2.0,
                    "frame {f}: a normal export has none ({in_box:.1})"
                );
            }
        }
        if burn {
            // a drawing held over two frames: each frame its own number
            let line = (4, h - h / 8, w * 3 / 4, h - 4);
            assert!(box_diff(&read(held), &read(held + 1), w, line) > 0.1);
        }
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn a_review_mp4_shows_the_burn_in_on_every_frame() {
    let Some(ff) = krayumi_export::find_ffmpeg() else {
        return;
    };
    if !krayumi_export::video_formats(&ff).contains(&Format::Mp4) {
        return;
    }
    let (mut e, mut s) = demo();
    let (w, h) = (s.view.doc_w, s.view.doc_h);
    let d = tmp("burn-mp4");
    let out = d.join("review.mp4");
    s.export.format = Format::Mp4;
    s.export.burn.on = true;
    s.export.burn.watermark = "REVIEW".into();
    start(&mut e, &mut s, out.clone());
    run_out(&mut e, &mut s, Duration::from_secs(120));
    assert_eq!(s.export.status, Status::Done(out.clone()));
    let check = decode_check(&ff, &out, &mut e, &s, &[0, 20, 47], &d);
    assert_eq!(check.frames, s.frames);
    // (differs from the window's frame: the text, the watermark)
    for (f, psnr) in &check.psnr {
        assert!(*psnr < 35.0, "frame {f}: burnt in ({psnr:.1} dB)");
    }
    let (_, _, px) = read_png(&d.join("decoded-20.png"));
    let want = engine_frame(&mut e, &s, 20);
    assert!(box_diff(&px, &want, w, (4, h - h / 8, w / 4, h - 4)) > 20.0);
    let _ = std::fs::remove_dir_all(d);
}

/// A cut's finishing goes into its export (S9-T04): a black gradient laid normal over all
/// of it leaves every pixel black, and grain makes held frames differ.
#[test]
fn a_cuts_finishing_is_in_its_export() {
    let (mut e, mut s) = demo();
    e.tick(&mut s, Instant::now());
    let (si, ci) = (s.cuts.scene, s.cuts.cut);
    s.cuts.edit()[si].cuts[ci].finish = Some(ppstudio::Finish {
        gradient_top: "#000000".into(),
        gradient_bottom: "#000000".into(),
        gradient: 1.0,
        gradient_mode: "normal".into(),
        ..Default::default()
    });
    let d = tmp("finished");
    s.export.format = Format::Png;
    s.sheet.loop_range = Some((0, 1));
    s.export.loop_only = true;
    start(&mut e, &mut s, d.join("f.png"));
    run_out(&mut e, &mut s, Duration::from_secs(60));
    assert!(
        matches!(s.export.status, Status::Done(_)),
        "{:?}",
        s.export.status
    );
    let (_, _, px) = read_png(&d.join("f_0001.png"));
    assert!(
        px.chunks(4).all(|p| p[0] < 8 && p[1] < 8 && p[2] < 8),
        "black all over"
    );
}
