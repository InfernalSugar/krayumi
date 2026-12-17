//! Share links and the portfolio (S17-T07, T08): a subscriber publishes a drawing, an
//! animation or a timelapse from the app to its own krayumi.com page with a player
//! (`krayumi.com/s/<id>`), as a private link or public, and takes it down any time. Public
//! links marked "On my portfolio" make their portfolio page (`krayumi.com/artists/<id>`):
//! nothing to edit on the website.
//!
//! - **Only when asked:** nothing goes until the person presses Share. What goes: the pictures
//!   (PNG, over white; an animation's frames as its PNG export makes them, a timelapse's
//!   pictures), the title and words they typed, the frame rate, and which picture shows at
//!   each tick (a held drawing goes once). Never the project file, its layers or strokes.
//! - **In steps** ([`upload`]): say what's coming, send each picture, then finish (the website's
//!   safety check looks at some of them before the link works).
//! - **The website decides:** it checks the words, the pictures and the limits, and says why
//!   when it refuses.
//!
//! `KRAYUMI_SITE` points it at another site, as linking does.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The most pictures a share takes (the website's `LIMITS.frames`), and their longest side.
pub const MAX_FRAMES: usize = 600;
pub const MAX_SIDE: u32 = 4096;
/// The longest side pictures are made at: a drawing, and an animation's or timelapse's frames.
pub const PICTURE_SIDE: u32 = 2048;
pub const MOVING_SIDE: u32 = 1280;
/// The biggest picture the website takes.
pub const MAX_FRAME_BYTES: usize = 4_000_000;
/// The longest title and words (the community's text rules).
pub const MAX_TITLE: usize = 60;
pub const MAX_WORDS: usize = 1000;

/// What's shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// the drawing as it looks
    #[default]
    Picture,
    /// the cut, frame by frame
    Animation,
    /// the drawing being made
    Timelapse,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Picture => "Drawing",
            Kind::Animation => "Animation",
            Kind::Timelapse => "Timelapse",
        }
    }
}

/// What the website is told is coming.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Meta {
    pub kind: Kind,
    pub title: String,
    pub description: String,
    pub public: bool,
    pub portfolio: bool,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub frames: usize,
    /// which picture shows at each tick
    pub timing: Vec<u32>,
    #[serde(rename = "loop")]
    pub loops: bool,
}

/// A share link, as the website lists it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Link {
    pub id: String,
    pub url: String,
    pub kind: Kind,
    pub title: String,
    pub description: String,
    pub public: bool,
    pub portfolio: bool,
    pub featured: bool,
    pub frames: u32,
    pub bytes: u64,
    pub created_at: u64,
}

/// The account's links, the space they use, and the portfolio's address.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Mine {
    pub shares: Vec<Link>,
    pub used: u64,
    pub space: u64,
    pub portfolio: String,
}

/// Why something didn't happen.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// the app isn't linked (any more)
    Unlinked,
    /// share links need the subscription
    NotSubscribed,
    /// the website said no, and why (its words)
    Refused(String),
    /// krayumi.com couldn't be reached
    Offline,
}

impl Problem {
    /// It in a sentence, for the window.
    pub fn say(&self) -> String {
        match self {
            Problem::Unlinked => {
                "This app isn't linked to your krayumi.com account. Link it in Settings › Account."
                    .into()
            }
            Problem::NotSubscribed => "Share links come with the subscription.".into(),
            Problem::Refused(why) => why.clone(),
            Problem::Offline => {
                "Krayumi couldn't reach krayumi.com. Check your connection and try again.".into()
            }
        }
    }
}

fn agent(secs: u64) -> ureq::Agent {
    crate::community::agent(secs)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    ok: bool,
    message: String,
    id: String,
    url: String,
    share: Option<Link>,
}

/// The answer, or the problem its status says.
fn read(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, Problem> {
    let mut r = r.map_err(|_| Problem::Offline)?;
    let status = r.status().as_u16();
    let a: Answer = r
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_json()
        .unwrap_or_default();
    match status {
        200..=299 => Ok(a),
        401 => Err(Problem::Unlinked),
        403 => Err(Problem::NotSubscribed),
        404 if a.message.is_empty() => Err(Problem::Refused(
            "Share links aren't open on krayumi.com yet. Try again later.".into(),
        )),
        _ if a.message.trim().is_empty() => Err(Problem::Refused(format!(
            "krayumi.com said no (HTTP {status})."
        ))),
        _ => Err(Problem::Refused(
            a.message.trim().chars().take(300).collect(),
        )),
    }
}

fn auth(token: &str) -> String {
    format!("Bearer {token}")
}

/// The account's share links.
pub fn list(site: &str, token: &str) -> Result<Mine, Problem> {
    let mut r = agent(30)
        .get(&format!("{site}/api/app/shares"))
        .header("authorization", &auth(token))
        .call()
        .map_err(|_| Problem::Offline)?;
    match r.status().as_u16() {
        200 => r
            .body_mut()
            .with_config()
            .limit(4 << 20)
            .read_json()
            .map_err(|e| Problem::Refused(e.to_string())),
        401 => Err(Problem::Unlinked),
        404 => Ok(Mine::default()),
        s => Err(Problem::Refused(format!("krayumi.com said no (HTTP {s})."))),
    }
}

/// Shares the pictures (`frames[i]` is picture `i`, as `meta.timing` names them): what's
/// coming, each picture, then finish. `progress(sent, total)` after each picture. The link,
/// once it's live; an unfinished one is dropped by the website a day later.
pub fn upload(
    site: &str,
    token: &str,
    meta: &Meta,
    frames: &[Vec<u8>],
    progress: &dyn Fn(usize, usize),
) -> Result<Link, Problem> {
    if frames.len() != meta.frames {
        return Err(Problem::Refused("Some pictures are missing.".into()));
    }
    let a = read(
        agent(30)
            .post(&format!("{site}/api/app/shares"))
            .header("authorization", &auth(token))
            .send_json(meta),
    )?;
    if a.id.is_empty() {
        return Err(Problem::Refused(
            "krayumi.com didn't start the share.".into(),
        ));
    }
    let id = a.id;
    let slow = agent(120);
    for (n, png) in frames.iter().enumerate() {
        // (a picture that failed on the way is tried once more)
        let send = || {
            slow.put(&format!("{site}/api/app/shares/{id}/frames/{n}"))
                .header("authorization", &auth(token))
                .content_type("image/png")
                .send(&png[..])
        };
        let r = match read(send()) {
            Err(Problem::Offline) => read(send()),
            r => r,
        };
        r?;
        progress(n + 1, frames.len());
    }
    let done = read(
        agent(120)
            .post(&format!("{site}/api/app/shares/{id}/finish"))
            .header("authorization", &auth(token))
            .send_json(serde_json::json!({})),
    )?;
    done.share
        .filter(|_| done.ok)
        .ok_or_else(|| Problem::Refused("krayumi.com didn't put it up.".into()))
}

/// Changes a link: its words, whether it's public, whether it's on the portfolio.
pub fn update(
    site: &str,
    token: &str,
    id: &str,
    change: &serde_json::Value,
) -> Result<Link, Problem> {
    let a = read(
        agent(30)
            .patch(&format!("{site}/api/app/shares/{id}"))
            .header("authorization", &auth(token))
            .send_json(change),
    )?;
    a.share
        .ok_or_else(|| Problem::Refused("krayumi.com didn't say what changed.".into()))
}

/// Takes a link down: its page and pictures go.
pub fn remove(site: &str, token: &str, id: &str) -> Result<(), Problem> {
    // (as JSON: the website refuses a bare DELETE from outside its own pages)
    read(
        agent(30)
            .delete(&format!("{site}/api/app/shares/{id}"))
            .header("authorization", &auth(token))
            .force_send_body()
            .send_json(serde_json::json!({})),
    )
    .map(|_| ())
}

/// Whether the words are ready: a title, words within the limits.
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

// ── the pictures ──────────────────────────────────────────────────────────────────────

/// The size `w` × `h` fits in at most `side` on its long side.
pub fn fit(w: u32, h: u32, side: u32) -> (u32, u32) {
    let k = (side as f64 / w.max(h).max(1) as f64).min(1.0);
    (
        ((w as f64 * k).round() as u32).max(1),
        ((h as f64 * k).round() as u32).max(1),
    )
}

/// Straight RGBA over white, made `w` × `h` (smaller, or the same), as a PNG.
pub fn png_of(rgba: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Option<Vec<u8>> {
    let img = image::RgbaImage::from_raw(sw, sh, rgba.get(..(sw * sh * 4) as usize)?.to_vec())?;
    let img = if (w, h) == (sw, sh) {
        img
    } else {
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
    };
    let mut px = img.into_raw();
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(&px, w, h, image::ExtendedColorType::Rgba8)
    .ok()?;
    Some(out)
}

/// The drawing as one picture, at most [`PICTURE_SIDE`] on its long side, made smaller until
/// its PNG fits.
pub fn picture(rgba: &[u8], w: u32, h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut side = PICTURE_SIDE;
    loop {
        let (pw, ph) = fit(w, h, side);
        let png = png_of(rgba, w, h, pw, ph)?;
        if png.len() <= MAX_FRAME_BYTES {
            return Some((pw, ph, png));
        }
        if side <= 256 {
            return None;
        }
        side = side * 3 / 4;
    }
}

/// `n` items taken evenly, at most `most` of them (all when they fit): their indices.
pub fn evenly(n: usize, most: usize) -> Vec<usize> {
    if n <= most {
        return (0..n).collect();
    }
    (0..most)
        .map(|i| (i * (n - 1)) / (most - 1).max(1))
        .collect()
}

/// Pictures that are the same kept once: (the pictures, which one each tick shows).
pub fn dedupe(frames: Vec<Vec<u8>>) -> (Vec<Vec<u8>>, Vec<u32>) {
    let mut seen: HashMap<Vec<u8>, u32> = HashMap::new();
    let mut kept = Vec::new();
    let mut timing = Vec::with_capacity(frames.len());
    for f in frames {
        let h = Sha256::digest(&f).to_vec();
        let i = *seen.entry(h).or_insert_with(|| {
            kept.push(f);
            (kept.len() - 1) as u32
        });
        timing.push(i);
    }
    (kept, timing)
}

/// A timelapse's pictures (JPEG, as the project keeps them) as PNGs all one size: the first's,
/// at most [`MOVING_SIDE`]; at most [`MAX_FRAMES`] of them, taken evenly.
pub fn timelapse(jpegs: &[Vec<u8>]) -> Option<(u32, u32, Vec<Vec<u8>>)> {
    let pick = evenly(jpegs.len(), MAX_FRAMES);
    let mut size = None;
    let mut out = Vec::with_capacity(pick.len());
    for i in pick {
        let Ok(img) = image::load_from_memory(&jpegs[i]) else {
            continue;
        };
        let img = img.to_rgba8();
        let (sw, sh) = img.dimensions();
        let (w, h) = *size.get_or_insert_with(|| fit(sw, sh, MOVING_SIDE));
        out.push(png_of(img.as_raw(), sw, sh, w, h)?);
    }
    let (w, h) = size?;
    Some((w, h, out))
}

/// An animation's frames as the PNG export wrote them (`<stem>_0001.png`…, in `dir`): their
/// bytes in order.
pub fn exported_frames(dir: &std::path::Path) -> Vec<Vec<u8>> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    files.sort();
    files
        .iter()
        .take(MAX_TICKS)
        .filter_map(|p| std::fs::read(p).ok())
        .collect()
}

/// The most ticks a share's timing has (the website's `LIMITS.ticks`).
pub const MAX_TICKS: usize = 20_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_pictures_go_once_with_their_timing() {
        let (kept, timing) = dedupe(vec![
            b"a".to_vec(),
            b"a".to_vec(),
            b"b".to_vec(),
            b"a".to_vec(),
        ]);
        assert_eq!(kept, vec![b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(timing, vec![0, 0, 1, 0]);
    }

    #[test]
    fn sizes_and_samples() {
        assert_eq!(fit(4000, 2000, 2048), (2048, 1024));
        assert_eq!(fit(100, 50, 2048), (100, 50));
        assert_eq!(evenly(3, 600), vec![0, 1, 2]);
        let e = evenly(1000, 5);
        assert_eq!(e, vec![0, 249, 499, 749, 999]);
        assert!(ready("", "").is_err());
        assert!(ready("Harbour", "").is_ok());
    }

    #[test]
    fn a_picture_goes_over_white_at_its_size() {
        // a clear pixel and a red one
        let rgba = [0, 0, 0, 0, 255, 0, 0, 255];
        let (w, h, png) = picture(&rgba, 2, 1).unwrap();
        assert_eq!((w, h), (2, 1));
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(1, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn a_timelapse_is_made_one_size() {
        let jpeg = |w: u32, h: u32| {
            let mut out = Vec::new();
            image::RgbImage::from_pixel(w, h, image::Rgb([10, 20, 30]))
                .write_to(
                    &mut std::io::Cursor::new(&mut out),
                    image::ImageFormat::Jpeg,
                )
                .unwrap();
            out
        };
        let (w, h, pngs) = timelapse(&[jpeg(2000, 1000), jpeg(1000, 1000)]).unwrap();
        assert_eq!((w, h), (1280, 640));
        assert_eq!(pngs.len(), 2);
        for p in &pngs {
            let img = image::load_from_memory(p).unwrap();
            assert_eq!((img.width(), img.height()), (1280, 640));
        }
    }

    /// A stand-in krayumi.com: takes a share in steps, lists it, takes it down.
    fn site() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Read, Write};
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap_or(0);
                let mut len = 0usize;
                let mut authed = false;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    let lower = h.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                    authed |= lower.starts_with("authorization: bearer good");
                }
                let mut body = vec![0u8; len];
                let _ = r.read_exact(&mut body);
                let mut it = first.split(' ');
                let (method, path) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                log.lock().unwrap().push(format!("{method} {path}"));
                let link = r#"{"id":"abc","url":"http://x/s/abc","kind":"animation","title":"Bounce","public":true,"portfolio":true,"frames":2}"#;
                let (code, out) = if !authed {
                    (401, "{}".to_string())
                } else {
                    match (method, path) {
                        ("POST", "/api/app/shares") => (
                            200,
                            r#"{"ok":true,"id":"abc","url":"http://x/s/abc"}"#.into(),
                        ),
                        ("PUT", p) if p.starts_with("/api/app/shares/abc/frames/") => {
                            if body.starts_with(&[0x89, b'P']) {
                                (200, r#"{"ok":true}"#.into())
                            } else {
                                (
                                    400,
                                    r#"{"ok":false,"message":"Pictures go as PNG."}"#.into(),
                                )
                            }
                        }
                        ("POST", "/api/app/shares/abc/finish") => {
                            (200, format!(r#"{{"ok":true,"share":{link}}}"#))
                        }
                        ("GET", "/api/app/shares") => (
                            200,
                            format!(
                                r#"{{"shares":[{link}],"used":10,"space":100,"portfolio":"http://x/artists/u"}}"#
                            ),
                        ),
                        ("PATCH", "/api/app/shares/abc") => {
                            (200, format!(r#"{{"ok":true,"share":{link}}}"#))
                        }
                        ("DELETE", "/api/app/shares/abc") => (200, r#"{"ok":true}"#.into()),
                        _ => (404, "{}".into()),
                    }
                };
                let mut s = s;
                let _ = write!(
                    s,
                    "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
                    out.len()
                );
            }
        });
        (url, seen)
    }

    fn meta() -> Meta {
        Meta {
            kind: Kind::Animation,
            title: "Bounce".into(),
            description: String::new(),
            public: true,
            portfolio: true,
            width: 2,
            height: 1,
            fps: 12.0,
            frames: 2,
            timing: vec![0, 0, 1],
            loops: true,
        }
    }

    #[test]
    fn a_share_goes_in_steps_and_can_be_listed_changed_and_taken_down() {
        let (url, seen) = site();
        let png = picture(&[0, 0, 0, 255, 9, 9, 9, 255], 2, 1).unwrap().2;
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let s2 = sent.clone();
        let link = upload(&url, "good", &meta(), &[png.clone(), png], &move |n, of| {
            s2.lock().unwrap().push((n, of))
        })
        .unwrap();
        assert_eq!(link.url, "http://x/s/abc");
        assert_eq!(*sent.lock().unwrap(), vec![(1, 2), (2, 2)]);
        assert_eq!(
            seen.lock().unwrap()[..4],
            [
                "POST /api/app/shares",
                "PUT /api/app/shares/abc/frames/0",
                "PUT /api/app/shares/abc/frames/1",
                "POST /api/app/shares/abc/finish"
            ]
        );
        let mine = list(&url, "good").unwrap();
        assert_eq!(mine.shares[0].kind, Kind::Animation);
        assert_eq!(mine.portfolio, "http://x/artists/u");
        assert!(update(&url, "good", "abc", &serde_json::json!({"public": false})).is_ok());
        assert!(remove(&url, "good", "abc").is_ok());
        // a picture that isn't a PNG: the website's words come back
        assert_eq!(
            upload(
                &url,
                "good",
                &meta(),
                &[b"x".to_vec(), b"y".to_vec()],
                &|_, _| {}
            ),
            Err(Problem::Refused("Pictures go as PNG.".into()))
        );
        assert_eq!(list(&url, "stale"), Err(Problem::Unlinked));
    }
}
