//! Post to the community (S24-T05): File › Post to the community… sends the drawing to the
//! krayumi.com gallery, as the account the app is linked to (Settings › Account,
//! [`crate::community`]).
//!
//! - **Only when asked:** nothing goes until the person presses Post. What goes: the drawing
//!   as it looks (one PNG, made smaller if it's big), the title and words they typed, its
//!   palette, the brushes they left ticked, and whether others may download it (off unless
//!   ticked). Never the project file, its layers, its strokes or a time-lapse.
//! - **The website decides:** it checks the words, the picture (its safety check) and the
//!   daily limit, and says why when it refuses; the window shows that.
//! - **Brushes:** the brush ids the drawing's strokes used, Krayumi's own by their library
//!   id; a brush that came from a community pack carries that pack's id, so the website
//!   links to the pack.
//! - `KRAYUMI_SITE` points it at another site (checks, a local website), as linking does.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

/// The longest title and words the website takes (its `LIMITS`).
pub const MAX_TITLE: usize = 60;
pub const MAX_WORDS: usize = 1000;
/// The most brushes listed with a post (the website's `BRUSHES_MAX`).
pub const MAX_BRUSHES: usize = 24;
/// The most colours in a palette (the website's `MAX_COLOURS`).
pub const MAX_COLOURS: usize = 8;
/// The biggest PNG the website takes (its `MAX_PNG_BYTES`), less a margin.
pub const MAX_PNG: usize = 1_400_000;
/// The longest side a posted picture starts at; smaller if its PNG is still too big.
pub const LONG_SIDE: u32 = 2048;

/// A brush the drawing used, as it's sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brush {
    pub id: String,
    /// a community pack's brush: the pack's id on the website
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
}

/// A post, as the website takes it (the PNG goes as a data URL).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Post {
    pub title: String,
    pub description: String,
    pub palette: Vec<String>,
    pub brushes: Vec<Brush>,
    pub downloadable: bool,
    pub png: String,
    /// entered in this month's challenge (S17-T10), with what the maths checks found
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub challenge: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Note>,
}

/// Something the maths checks found, in words (the website keeps the first [`MAX_NOTES`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub title: String,
    pub text: String,
}

/// The most findings sent with an entry (the website's `LIMITS.findings`).
pub const MAX_NOTES: usize = 8;

/// What the checks found, most important first, then what they liked.
pub fn notes_of(r: &critique::Report) -> Vec<Note> {
    let fixes = r.fixes.iter().map(|f| Note {
        title: f.title.clone(),
        text: f.tip.clone(),
    });
    let praise = r.praise.iter().map(|p| Note {
        title: "Working well".into(),
        text: p.clone(),
    });
    fixes
        .take(MAX_NOTES - 2)
        .chain(praise)
        .take(MAX_NOTES)
        .collect()
}

impl Post {
    /// Whether it's ready: a title, words within the website's limits.
    pub fn ready(title: &str, words: &str) -> Result<(), &'static str> {
        let t = title.trim();
        if t.is_empty() {
            return Err("Give it a title.");
        }
        if t.chars().count() > MAX_TITLE {
            return Err("The title can be at most 60 characters.");
        }
        if words.trim().chars().count() > MAX_WORDS {
            return Err("The words can be at most 1000 characters.");
        }
        Ok(())
    }
}

/// How a post went.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// it's up: its page
    Posted { url: String },
    /// the website said no, and why (in its words)
    Refused(String),
    /// the app isn't linked (any more)
    Unlinked,
    /// the website couldn't be reached
    Offline,
}

/// The post's address on `site`.
pub fn post_url(site: &str) -> String {
    format!("{}/api/community/post", site.trim_end_matches('/'))
}

/// Sends `p` with the app's `token`: the website's answer.
pub fn send(site: &str, token: &str, p: &Post) -> Outcome {
    match serde_json::to_value(p) {
        Ok(v) => send_value(site, token, &v, 60),
        Err(_) => Outcome::Refused("This post couldn't be made ready.".into()),
    }
}

/// An animation's frames for a post: each as straight RGBA, and the frames a second.
#[derive(Debug, Clone, Default)]
pub struct Moving {
    pub fps: u32,
    pub frames: Vec<std::sync::Arc<(u32, u32, Vec<u8>)>>,
}

/// The website's limits for a post that moves (its `MAX_FRAMES`, `MAX_FRAMES_BYTES`).
pub const MAX_FRAMES: usize = 240;
pub const MAX_FRAMES_BYTES: usize = 38_000_000;
/// A frame's long side (smaller than a picture's: there are many).
pub const FRAME_SIDE: u32 = 960;

/// Sends `p` as an animation: its frames, each a PNG over white at most [`FRAME_SIDE`] on
/// its long side (made smaller together until they fit the website's limit).
pub fn send_moving(site: &str, token: &str, p: &Post, m: &Moving) -> Outcome {
    let frames: Vec<_> = m.frames.iter().take(MAX_FRAMES).collect();
    let Some(first) = frames.first() else {
        return Outcome::Refused("This animation has no frames.".into());
    };
    let mut side = FRAME_SIDE.min(first.0.max(first.1));
    let encoded = loop {
        let mut out = Vec::with_capacity(frames.len());
        let mut total = 0usize;
        let mut dims = (0, 0);
        for f in &frames {
            let (pw, ph, px) = shrink(&f.2, f.0, f.1, side);
            let Some(png) = encode(&over_white(&px), pw, ph) else {
                return Outcome::Refused("A frame couldn't be made ready.".into());
            };
            total += png.len();
            dims = (pw, ph);
            out.push(png);
        }
        if total <= MAX_FRAMES_BYTES || side <= 240 {
            break (out, dims, total);
        }
        side = side * 3 / 4;
    };
    let (pngs, (w, h), total) = encoded;
    if total > MAX_FRAMES_BYTES {
        return Outcome::Refused("This animation is too big to post: try fewer frames.".into());
    }
    let Ok(mut v) = serde_json::to_value(p) else {
        return Outcome::Refused("This post couldn't be made ready.".into());
    };
    let b64 = base64::engine::general_purpose::STANDARD;
    if let Some(o) = v.as_object_mut() {
        o.remove("png");
        o.insert("kind".into(), "animation".into());
        o.insert("fps".into(), m.fps.clamp(1, 60).into());
        o.insert("width".into(), w.into());
        o.insert("height".into(), h.into());
        o.insert(
            "frames".into(),
            pngs.iter()
                .map(|b| serde_json::Value::from(b64.encode(b)))
                .collect::<Vec<_>>()
                .into(),
        );
    }
    send_value(site, token, &v, 180)
}

/// Sends a post's JSON (a picture's or an animation's) and reads the website's answer.
fn send_value(site: &str, token: &str, body: &serde_json::Value, secs: u64) -> Outcome {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(secs)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into();
    let res = agent
        .post(&post_url(site))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(body);
    let mut res = match res {
        Ok(r) => r,
        Err(_) => return Outcome::Offline,
    };
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Answer {
        url: String,
        message: String,
    }
    let status = res.status().as_u16();
    let a: Answer = res
        .body_mut()
        .with_config()
        .limit(1 << 16)
        .read_json()
        .unwrap_or_default();
    match status {
        200..=299 => {
            let url = if a.url.starts_with('/') {
                format!("{}{}", site.trim_end_matches('/'), a.url)
            } else {
                a.url
            };
            Outcome::Posted { url }
        }
        401 => Outcome::Unlinked,
        404 => {
            Outcome::Refused("The community isn't open on krayumi.com yet. Try again later.".into())
        }
        _ if a.message.trim().is_empty() => {
            Outcome::Refused(format!("The website said no (HTTP {status})."))
        }
        _ => Outcome::Refused(a.message.trim().chars().take(300).collect()),
    }
}

/// A post on its way (sent on a thread of its own).
#[derive(Debug, Clone)]
pub struct Sending {
    // (shared: the shell's state is cloned for checks and screenshots)
    rx: std::sync::Arc<std::sync::Mutex<mpsc::Receiver<Outcome>>>,
}

/// How a post is sent: the network ([`send`]), or a check's stand-in.
pub type SendWith = fn(&str, &str, &Post) -> Outcome;

/// A send with its own steps first (the window makes the PNG on the thread).
pub type SendJob = Box<dyn FnOnce(&str, &str, &Post) -> Outcome + Send>;

impl Sending {
    pub fn start(site: String, token: String, p: Post, how: SendWith) -> Sending {
        Sending::start_with(site, token, p, Box::new(how))
    }

    pub fn start_with(site: String, token: String, p: Post, how: SendJob) -> Sending {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("community-post".into())
            .spawn(move || {
                let _ = tx.send(how(&site, &token, &p));
            });
        Sending {
            rx: std::sync::Arc::new(std::sync::Mutex::new(rx)),
        }
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.rx.lock().ok()?.try_recv().ok()
    }
}

/// The picture to post: straight RGBA over white paper (what the gallery shows), at most
/// [`LONG_SIDE`] on its long side, made smaller until its PNG fits.
pub fn picture_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() < w as usize * h as usize * 4 {
        return None;
    }
    let mut side = LONG_SIDE.min(w.max(h));
    loop {
        let (pw, ph, px) = shrink(rgba, w, h, side);
        let png = encode(&over_white(&px), pw, ph)?;
        if png.len() <= MAX_PNG || side <= 256 {
            return (png.len() <= MAX_PNG).then_some(png);
        }
        side = side * 3 / 4;
    }
}

/// The PNG as the data URL the website takes.
pub fn data_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// Box-filtered to at most `side` on its long side (RGBA kept).
fn shrink(src: &[u8], w: u32, h: u32, side: u32) -> (u32, u32, Vec<u8>) {
    let k = (w.max(h) as f64 / side as f64).max(1.0);
    let (ow, oh) = (
        ((w as f64 / k).round() as u32).max(1),
        ((h as f64 / k).round() as u32).max(1),
    );
    if (ow, oh) == (w, h) {
        return (w, h, src[..w as usize * h as usize * 4].to_vec());
    }
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for oy in 0..oh {
        let y0 = (oy as f64 * k) as u32;
        let y1 = (((oy + 1) as f64 * k) as u32).clamp(y0 + 1, h);
        for ox in 0..ow {
            let x0 = (ox as f64 * k) as u32;
            let x1 = (((ox + 1) as f64 * k) as u32).clamp(x0 + 1, w);
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u64;
                    }
                    n += 1;
                }
            }
            let o = ((oy * ow + ox) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    (ow, oh, out)
}

/// A picture made at most `side` on its long side, over white.
pub(crate) fn small_over_white(rgba: &[u8], w: u32, h: u32, side: u32) -> (u32, u32, Vec<u8>) {
    let (pw, ph, px) = shrink(rgba, w, h, side.min(w.max(h)).max(1));
    (pw, ph, over_white(&px))
}

/// Straight RGBA laid over white, opaque.
fn over_white(px: &[u8]) -> Vec<u8> {
    px.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u32;
            let m = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            [m(p[0]), m(p[1]), m(p[2]), 255]
        })
        .collect()
}

fn encode(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    enc.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

/// The drawing's palette: up to [`MAX_COLOURS`] colours that each cover a little of it, the
/// most used first, as `#rrggbb` (the website's `paletteOf`, the same steps: colours
/// bucketed, nearly see-through pixels skipped, look-alike shades merged).
pub fn palette_of(rgba: &[u8]) -> Vec<String> {
    #[derive(Clone, Copy)]
    struct B {
        r: f64,
        g: f64,
        b: f64,
        n: f64,
    }
    let px = rgba.len() / 4;
    if px == 0 {
        return Vec::new();
    }
    let step = (px / 200_000).max(1) * 4;
    let mut buckets: BTreeMap<u32, B> = BTreeMap::new();
    let mut total = 0f64;
    let mut i = 0;
    while i + 3 < rgba.len() {
        if rgba[i + 3] >= 128 {
            let (r, g, b) = (rgba[i] as f64, rgba[i + 1] as f64, rgba[i + 2] as f64);
            let key = ((rgba[i] as u32 >> 3) << 10)
                | ((rgba[i + 1] as u32 >> 3) << 5)
                | (rgba[i + 2] as u32 >> 3);
            let e = buckets.entry(key).or_insert(B {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                n: 0.0,
            });
            e.r += r;
            e.g += g;
            e.b += b;
            e.n += 1.0;
            total += 1.0;
        }
        i += step;
    }
    if total == 0.0 {
        return Vec::new();
    }
    let mut sorted: Vec<B> = buckets
        .values()
        .map(|k| B {
            r: k.r / k.n,
            g: k.g / k.n,
            b: k.b / k.n,
            n: k.n,
        })
        .collect();
    sorted.sort_by(|a, b| b.n.total_cmp(&a.n));
    let dist = |a: &B, b: &B| {
        let rm = (a.r + b.r) / 2.0;
        let (dr, dg, db) = (a.r - b.r, a.g - b.g, a.b - b.b);
        ((2.0 + rm / 256.0) * dr * dr + 4.0 * dg * dg + (2.0 + (255.0 - rm) / 256.0) * db * db)
            .sqrt()
    };
    let mut merged: Vec<B> = Vec::new();
    for c in sorted {
        if let Some(m) = merged.iter_mut().find(|m| dist(m, &c) < 60.0) {
            let n = m.n + c.n;
            m.r = (m.r * m.n + c.r * c.n) / n;
            m.g = (m.g * m.n + c.g * c.n) / n;
            m.b = (m.b * m.n + c.b * c.n) / n;
            m.n = n;
        } else {
            merged.push(c);
        }
    }
    merged.sort_by(|a, b| b.n.total_cmp(&a.n));
    merged
        .iter()
        .filter(|c| c.n / total >= 0.004)
        .take(MAX_COLOURS)
        .map(|c| {
            format!(
                "#{:02x}{:02x}{:02x}",
                c.r.round() as u8,
                c.g.round() as u8,
                c.b.round() as u8
            )
        })
        .collect()
}

/// The brush ids in a project's saved stroke log (`strokes.json`: each stroke's `brushId`),
/// in the order first used, without reading the whole log as JSON (it can be big).
pub fn brush_ids_in_log(json: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(json);
    let mut out: Vec<String> = Vec::new();
    let key = "\"brushId\"";
    let mut rest = &text[..];
    while let Some(at) = rest.find(key) {
        rest = &rest[at + key.len()..];
        let after = rest.trim_start();
        let Some(after) = after.strip_prefix(':') else {
            continue;
        };
        let after = after.trim_start();
        let Some(after) = after.strip_prefix('"') else {
            continue;
        };
        let Some(end) = after.find('"') else { break };
        let id = &after[..end];
        if !id.is_empty() && id.len() <= 80 && !out.iter().any(|x| x == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// The brushes as sent: each with the community pack it came from (by the packs installed
/// from the website: `(pack id, its brushes)`), the first [`MAX_BRUSHES`].
pub fn with_packs(ids: &[String], installed: &[(String, Vec<String>)]) -> Vec<Brush> {
    ids.iter()
        .filter(|id| {
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        })
        .take(MAX_BRUSHES)
        .map(|id| Brush {
            id: id.clone(),
            pack: installed
                .iter()
                .find(|(_, brushes)| brushes.iter().any(|b| b == id))
                .map(|(p, _)| p.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn ready_needs_a_title_within_the_limits() {
        assert!(Post::ready("", "x").is_err());
        assert!(Post::ready("  ", "").is_err());
        assert!(Post::ready(&"a".repeat(61), "").is_err());
        assert!(Post::ready("Harbour", &"w".repeat(1001)).is_err());
        assert!(Post::ready("Harbour", "").is_ok());
    }

    #[test]
    fn brushes_from_the_log_once_each_with_their_packs() {
        let log = br#"[{"brushId":"deevad-2b-pencil","points":[]},{"brushId": "mine-7"},{"brushId":"deevad-2b-pencil"},{"x":1}]"#;
        let ids = brush_ids_in_log(log);
        assert_eq!(ids, vec!["deevad-2b-pencil", "mine-7"]);
        let b = with_packs(&ids, &[("pk-1".into(), vec!["mine-7".into()])]);
        assert_eq!(
            b,
            vec![
                Brush {
                    id: "deevad-2b-pencil".into(),
                    pack: None
                },
                Brush {
                    id: "mine-7".into(),
                    pack: Some("pk-1".into())
                }
            ]
        );
        // odd ids never go
        assert!(with_packs(&["a/b".into()], &[]).is_empty());
        assert!(brush_ids_in_log(b"not json").is_empty());
    }

    #[test]
    fn palette_most_used_first_merging_shades() {
        let mut px = Vec::new();
        for _ in 0..600 {
            px.extend([255, 255, 255, 255]);
        }
        for _ in 0..300 {
            px.extend([20, 40, 200, 255]);
        }
        for _ in 0..100 {
            px.extend([24, 44, 204, 255]);
        }
        for _ in 0..900 {
            px.extend([0, 255, 0, 0]); // invisible
        }
        let p = palette_of(&px);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], "#ffffff");
        assert!(
            p[1].starts_with("#15") || p[1].starts_with("#16"),
            "{}",
            p[1]
        );
        assert!(palette_of(&[]).is_empty());
    }

    #[test]
    fn the_picture_is_over_white_and_fits() {
        // a see-through 3000 × 10 strip: shrunk to the long side, laid over white
        let (w, h) = (3000u32, 10u32);
        let rgba = vec![0u8; (w * h * 4) as usize];
        let png = picture_png(&rgba, w, h).unwrap();
        let d = png::Decoder::new(std::io::Cursor::new(png));
        let mut r = d.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert_eq!(info.width, LONG_SIDE);
        assert_eq!(&buf[..4], &[255, 255, 255, 255]);
        assert!(data_url(&[1, 2]).starts_with("data:image/png;base64,"));
        assert!(picture_png(&[], 0, 0).is_none());
    }

    /// A one-request website answering `status` with `body`; what it got comes back.
    fn site(status: u16, body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    len = line[15..].trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut b = vec![0; len];
            r.read_exact(&mut b).unwrap();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(reply.as_bytes()).unwrap();
            head + String::from_utf8_lossy(&b).as_ref()
        });
        (base, h)
    }

    fn post() -> Post {
        Post {
            title: "Harbour".into(),
            description: String::new(),
            palette: vec!["#ffffff".into()],
            brushes: vec![Brush {
                id: "b".into(),
                pack: Some("pk".into()),
            }],
            downloadable: false,
            png: data_url(&[1]),
            challenge: false,
            findings: Vec::new(),
        }
    }

    /// An entry in the monthly challenge says so and carries what the checks found; a plain
    /// post is sent as it always was.
    #[test]
    fn an_entry_carries_its_findings() {
        let plain = serde_json::to_string(&post()).unwrap();
        assert!(!plain.contains("challenge") && !plain.contains("findings"));
        let fix = |n: usize| critique::Finding {
            check: "values",
            weight: 1.0,
            title: format!("Fix {n}"),
            tip: "Darker darks.".into(),
            marks: Vec::new(),
        };
        let r = critique::Report {
            fixes: (0..20).map(fix).collect(),
            praise: vec!["Clean lines.".into(); 5],
            ms: 0.0,
        };
        let n = notes_of(&r);
        assert_eq!(n.len(), MAX_NOTES);
        assert_eq!(n[0].title, "Fix 0", "the most important first");
        assert_eq!(n[MAX_NOTES - 1].text, "Clean lines.", "and what went well");
        let p = Post {
            challenge: true,
            findings: n,
            ..post()
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["challenge"], true);
        assert_eq!(v["findings"][0]["text"], "Darker darks.");
    }

    #[test]
    fn posted_refused_and_unlinked() {
        let (base, h) = site(200, r#"{"ok":true,"id":"p1","url":"/community/p/p1"}"#);
        assert_eq!(
            send(&base, "tok", &post()),
            Outcome::Posted {
                url: format!("{base}/community/p/p1")
            }
        );
        let got = h.join().unwrap();
        assert!(got.starts_with("POST /api/community/post"));
        assert!(
            got.to_ascii_lowercase()
                .contains("authorization: bearer tok")
        );
        // (the body may come in chunks: what goes is checked as it's made)
        let sent = serde_json::to_string(&post()).unwrap();
        assert!(sent.contains(r#""pack":"pk""#) && sent.contains(r#""downloadable":false"#));

        let (base, _) = site(
            422,
            r#"{"ok":false,"message":"This drawing can’t be posted."}"#,
        );
        assert_eq!(
            send(&base, "tok", &post()),
            Outcome::Refused("This drawing can’t be posted.".into())
        );
        let (base, _) = site(401, r#"{"ok":false}"#);
        assert_eq!(send(&base, "tok", &post()), Outcome::Unlinked);
        assert_eq!(send("http://127.0.0.1:9", "tok", &post()), Outcome::Offline);
    }
}
