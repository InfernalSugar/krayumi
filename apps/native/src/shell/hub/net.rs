//! The hub's talks with krayumi.com, off the drawing thread: each request on a thread of its
//! own, its answer picked up by [`poll`] the next pass. Answers are kept by key until a page
//! takes them; pictures (Hub covers, frames of animations) are decoded on the thread and kept.
//!
//! Every request carries the linked account's token; without one, it isn't sent (the page
//! says to sign in).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use krayumi_ui::ui::Frame;
use serde_json::Value;

use crate::state::State;

/// A decoded picture: width, height, RGBA.
pub type Pic = Arc<(u32, u32, Vec<u8>)>;

enum Answer {
    Json(Result<Value, String>),
    Pic(Option<Pic>),
}

struct Job {
    key: String,
    rx: Receiver<Answer>,
}

#[derive(Default)]
pub struct Net {
    jobs: Vec<Job>,
    answers: HashMap<String, Result<Value, String>>,
    pics: HashMap<String, Pic>,
    /// pictures asked for (and those that failed: not asked again this session)
    asked: HashSet<String>,
}

/// A copy of the state carries no requests under way (their answers come to the first), but
/// keeps the pictures in.
impl Clone for Net {
    fn clone(&self) -> Net {
        Net {
            jobs: Vec::new(),
            answers: HashMap::new(),
            pics: self.pics.clone(),
            asked: HashSet::new(),
        }
    }
}

impl std::fmt::Debug for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Net")
            .field("jobs", &self.jobs.len())
            .field("pics", &self.pics.len())
            .finish()
    }
}

/// The token, if the app is linked to an account.
fn token() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    crate::community::load_account()
        .map(|a| a.token)
        .filter(|t| !t.is_empty())
}

fn site() -> String {
    crate::community::site()
}

/// What a non-200 answer means, said plainly.
fn refusal(status: u16, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string));
    match (status, said) {
        (_, Some(m)) if !m.is_empty() => m,
        (401, _) => "Sign in to see this (Settings › Account).".into(),
        (403, _) => "This comes with the subscription.".into(),
        (404, _) => "That’s gone.".into(),
        (429, _) => "That’s a lot at once. Try again in a little while.".into(),
        (503, _) => "krayumi.com is busy right now. Try again soon.".into(),
        (s, _) => format!("krayumi.com said no ({s})."),
    }
}

fn call(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let token = token().ok_or_else(|| "Sign in to see this (Settings › Account).".to_string())?;
    call_as(&format!("Bearer {token}"), method, path, body)
}

fn call_as(auth: &str, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let url = format!("{}{}", site(), path);
    // (a room asleep takes a while to wake)
    let agent = crate::community::agent(if path.starts_with("/api/app/rooms") {
        90
    } else {
        30
    });
    let res = if method == "POST" {
        agent
            .post(&url)
            .header("authorization", auth)
            .header("content-type", "application/json")
            .send(body.unwrap_or(Value::Null).to_string())
    } else {
        agent.get(&url).header("authorization", auth).call()
    };
    let mut r =
        res.map_err(|_| "Couldn’t reach krayumi.com. Check your connection.".to_string())?;
    let status = r.status().as_u16();
    let text = r
        .body_mut()
        .with_config()
        .limit(16 << 20)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(refusal(status, &text));
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch_pic(path: &str) -> Option<Pic> {
    let token = token()?;
    let url = format!("{}{}", site(), path);
    let mut r = crate::community::agent(30)
        .get(&url)
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let bytes = r
        .body_mut()
        .with_config()
        .limit(8 << 20)
        .read_to_vec()
        .ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    Some(Arc::new((img.width(), img.height(), img.into_raw())))
}

impl Net {
    fn start(&mut self, key: &str, work: impl FnOnce() -> Answer + Send + 'static) {
        if self.jobs.iter().any(|j| j.key == key) {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        self.jobs.push(Job {
            key: key.to_string(),
            rx,
        });
    }

    /// Asks for `path` (GET); the answer comes under `key`.
    pub fn get(&mut self, key: &str, path: &str) {
        let path = path.to_string();
        self.start(key, move || Answer::Json(call("GET", &path, None)));
    }

    /// Sends `body` to `path` (POST); the answer comes under `key`.
    pub fn post(&mut self, key: &str, path: &str, body: Value) {
        let path = path.to_string();
        self.start(key, move || Answer::Json(call("POST", &path, Some(body))));
    }

    /// [`Net::post`] for what needs no account (opening a room with its code).
    pub fn post_open(&mut self, key: &str, path: &str, body: Value) {
        let path = path.to_string();
        self.start(key, move || {
            if cfg!(test) {
                return Answer::Json(Err("no network in tests".into()));
            }
            Answer::Json(call_as("", "POST", &path, Some(body)))
        });
    }

    /// Whether a request under `key` is under way.
    pub fn busy(&self, key: &str) -> bool {
        self.jobs.iter().any(|j| j.key == key)
    }

    /// The answer under `key`, taken (once).
    pub fn take(&mut self, key: &str) -> Option<Result<Value, String>> {
        self.answers.remove(key)
    }

    /// A picture by its path on krayumi.com: asked for the first time it's wanted, there once
    /// it's in.
    pub fn pic(&mut self, path: &str) -> Option<Pic> {
        if let Some(p) = self.pics.get(path) {
            return Some(p.clone());
        }
        if self.asked.insert(path.to_string()) && token().is_some() {
            let p = path.to_string();
            let key = format!("pic:{path}");
            self.start(&key, move || Answer::Pic(fetch_pic(&p)));
        }
        None
    }

    /// Lets pictures go (the Community page's frames, once it's left).
    pub fn forget_pics(&mut self, prefix: &str) {
        self.pics.retain(|k, _| !k.starts_with(prefix));
        self.asked.retain(|k| !k.starts_with(prefix));
    }
}

/// Each pass: answers that came in are kept; while any are under way, the frame is drawn
/// again soon (so they show without the pointer moving).
pub fn poll(f: &mut Frame, s: &mut State) {
    let net = &mut s.hub.net;
    let mut i = 0;
    while i < net.jobs.len() {
        match net.jobs[i].rx.try_recv() {
            Ok(a) => {
                let job = net.jobs.remove(i);
                match a {
                    Answer::Json(r) => {
                        net.answers.insert(job.key, r);
                    }
                    Answer::Pic(Some(p)) => {
                        net.pics
                            .insert(job.key.trim_start_matches("pic:").to_string(), p);
                    }
                    Answer::Pic(None) => {}
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => i += 1,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                net.jobs.remove(i);
            }
        }
    }
    if !net.jobs.is_empty() {
        f.again_at(Instant::now() + Duration::from_millis(80));
    }
}

/// Whether the app is linked (pages that need the account say so first).
pub fn linked(s: &State) -> bool {
    s.account.linked
}
