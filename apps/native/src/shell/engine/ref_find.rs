//! Find references inside the app (S19-T14, #643): licence-clean pictures searched by
//! topic and category, added to the project's reference pictures with their credit kept.
//!
//! Where they come from: Openverse (<https://api.openverse.org>), with the same rules as
//! the website's reference service (`crates/ref-service`, ADR-0003, ADR-0005):
//!
//! - **Licences:** CC0, Public Domain Mark and CC BY only (asked for, and every result's
//!   own licence checked again). No NC, ND or SA.
//! - **Providers:** museums, libraries, NASA, national parks and Wikimedia Commons; never
//!   sites where anyone uploads anything. Photos for Real life, Animals and Environment;
//!   museums' public-domain works for Master studies.
//! - **Safety:** Openverse's mature flag and sensitivity marks, and the website's banned
//!   words (unsafe words, franchises) on the title and tags (`ref-filters`' list, shared).
//! - **Credit:** the title, the author, the licence and where it's from go with the
//!   picture into the project (`extra.refCredits`) and show under it.
//!
//! Every search and thumbnail is kept in the cache folder, so the Find tab works offline
//! with what it has seen. Difficulty (Beginner to Hard) is the grader's, measured on the
//! thumbnail, as the website does. [`random`] gives drills and gesture sessions random
//! references.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Engine;
use crate::state::State;

/// The banned words (unsafe words, franchises): the website's own list.
#[path = "../../../../../crates/ref-filters/src/words.rs"]
#[allow(dead_code)]
mod words;

pub const API: &str = "https://api.openverse.org/v1/images/";
/// The licences taken (Openverse's codes).
pub const LICENSES: &[&str] = &["cc0", "pdm", "by"];
/// Photos (Real life, Animals, Environment).
pub const PHOTO_PROVIDERS: &[&str] = &[
    "wikimedia",
    "nasa",
    "katmai_nps",
    "smithsonian_zoo_and_conservation",
    "smithsonian_gardens",
];
/// Museums' public-domain works (Master studies).
pub const ART_PROVIDERS: &[&str] = &[
    "met",
    "clevelandmuseum",
    "rijksmuseum",
    "smk",
    "brooklynmuseum",
    "nypl",
    "wellcome_collection",
    "bio_diversity",
    "smithsonian_american_art_museum",
    "smithsonian_portrait_gallery",
    "smithsonian_freer_gallery_of_art",
    "smithsonian_cooper_hewitt_museum",
];

/// The categories the Find tab searches (the website's ids and names).
pub const CATEGORIES: [(&str, &str); 4] = [
    ("real-life", "Real life"),
    ("animals", "Animals"),
    ("environment", "Environment"),
    ("masters", "Master studies"),
];

/// The difficulty tiers (the website's).
pub const TIERS: [&str; 5] = ["Any", "Beginner", "Easy", "Medium", "Hard"];

/// Actions: a picture downloaded is added ([`FindUi::ready`]); the card opens.
pub const OPEN: &str = "Find references…";
pub const ADD: &str = "Find references: add";

/// The website's topics (content/topics.json): each category's, with the searches made
/// for it.
const TOPICS: &str = include_str!("../../../../../content/topics.json");

/// A topic: its id, name and searches.
#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub id: String,
    pub name: String,
    pub queries: Vec<String>,
}

/// The topics of `category` that have searches for Openverse.
pub fn topics(category: &str) -> Vec<Topic> {
    let v: Value = serde_json::from_str(TOPICS).unwrap_or_default();
    v[category]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let queries: Vec<String> = t["sourceQueries"]["openverse"]
                .as_array()?
                .iter()
                .filter_map(|q| q.as_str().map(String::from))
                .collect();
            (!queries.is_empty()).then(|| Topic {
                id: t["id"].as_str().unwrap_or("").into(),
                name: t["name"].as_str().unwrap_or("").into(),
                queries,
            })
        })
        .collect()
}

/// Who made a picture, under what licence, and where it's from: kept with it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Credit {
    pub title: String,
    pub author: String,
    pub author_url: String,
    pub license: String,
    pub license_url: String,
    /// the page it's on (the source's own)
    pub page_url: String,
    /// who holds it (Wikimedia Commons, The Met…)
    pub provider: String,
}

impl Credit {
    /// The credit line: "“Title” by Author · CC BY 4.0 · Wikimedia Commons".
    pub fn line(&self) -> String {
        let mut out = format!("“{}”", self.title);
        if !self.author.is_empty() {
            out.push_str(&format!(" by {}", self.author));
        }
        if !self.license.is_empty() {
            out.push_str(&format!(" · {}", self.license));
        }
        if !self.provider.is_empty() {
            out.push_str(&format!(" · {}", self.provider));
        }
        out
    }
}

/// A picture found: its id, credit, sizes, where its thumbnail and file are, its tags, its
/// difficulty tier (1–4, 0 not measured), and its thumbnail (RGBA) once fetched.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Found {
    pub id: String,
    pub category: String,
    pub credit: Credit,
    pub width: u32,
    pub height: u32,
    pub url: String,
    pub thumb_url: String,
    pub tags: Vec<String>,
    pub tier: u8,
    #[serde(skip)]
    pub thumb: Option<(u32, u32, Arc<Vec<u8>>)>,
}

/// The Find card's state (in [`State::ref_find`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FindUi {
    pub open: bool,
    pub query: String,
    /// [`CATEGORIES`]' index
    pub category: usize,
    /// [`TIERS`]' index (0: any)
    pub tier: usize,
    pub results: Vec<Found>,
    /// a search or a download under way
    pub busy: bool,
    pub note: String,
    /// offline: the results are from the cache
    pub offline: bool,
    /// a picture downloaded, to add (its result, its bytes)
    pub ready: Vec<(Found, Vec<u8>)>,
    /// pictures added from Find (for practice)
    pub added: u32,
}

fn label(code: &str, version: &str) -> String {
    let v = if version.is_empty() {
        String::new()
    } else {
        format!(" {version}")
    };
    match code {
        "cc0" => format!("CC0{v}"),
        "pdm" => format!("Public Domain Mark{v}"),
        "by" => format!("CC BY{v}"),
        other => other.to_uppercase(),
    }
}

fn provider_name(source: &str) -> String {
    match source {
        "wikimedia" => "Wikimedia Commons",
        "nasa" => "NASA",
        "katmai_nps" => "Katmai National Park (NPS)",
        "smithsonian_zoo_and_conservation" => "Smithsonian's National Zoo",
        "smithsonian_gardens" => "Smithsonian Gardens",
        "met" => "The Metropolitan Museum of Art",
        "clevelandmuseum" => "Cleveland Museum of Art",
        "rijksmuseum" => "Rijksmuseum",
        "smk" => "National Gallery of Denmark (SMK)",
        "brooklynmuseum" => "Brooklyn Museum",
        "nypl" => "New York Public Library",
        "wellcome_collection" => "Wellcome Collection",
        "bio_diversity" => "Biodiversity Heritage Library",
        "smithsonian_american_art_museum" => "Smithsonian American Art Museum",
        "smithsonian_portrait_gallery" => "National Portrait Gallery (Smithsonian)",
        "smithsonian_freer_gallery_of_art" => "Freer Gallery of Art (Smithsonian)",
        "smithsonian_cooper_hewitt_museum" => "Cooper Hewitt (Smithsonian)",
        other => other,
    }
    .to_string()
}

/// The providers searched for `category`.
pub fn providers(category: &str) -> &'static [&'static str] {
    if category == "masters" {
        ART_PROVIDERS
    } else {
        PHOTO_PROVIDERS
    }
}

/// Text with its HTML tags taken out, cut to `n` characters.
fn plain(s: &str, n: usize) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(n)
        .collect()
}

/// Why a result is ruled out (the website's rules), or what it is.
pub fn check(r: &Value, category: &str) -> Result<Found, &'static str> {
    let id = r["id"].as_str().ok_or("no_id")?;
    let license = r["license"].as_str().unwrap_or("").to_lowercase();
    if !LICENSES.contains(&license.as_str()) {
        return Err("licence");
    }
    let source = r["source"].as_str().unwrap_or("");
    let provider = r["provider"].as_str().unwrap_or(source);
    if !providers(category).contains(&source) || !providers(category).contains(&provider) {
        return Err("provider");
    }
    if r["mature"].as_bool() != Some(false) {
        return Err("mature");
    }
    if r["unstable__sensitivity"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        return Err("sensitive");
    }
    let filetype = r["filetype"].as_str().unwrap_or("").to_lowercase();
    if !matches!(filetype.as_str(), "jpg" | "jpeg" | "png" | "webp" | "") {
        return Err("file_type");
    }
    let (w, h) = (
        r["width"].as_u64().unwrap_or(0) as u32,
        r["height"].as_u64().unwrap_or(0) as u32,
    );
    if w.min(h) < 400 {
        return Err("tiny");
    }
    let url = r["url"].as_str().ok_or("no_image")?;
    let page = r["foreign_landing_url"].as_str().unwrap_or("");
    if !url.starts_with("https://") || !page.starts_with("https://") {
        return Err("no_https");
    }
    let title = plain(r["title"].as_str().unwrap_or(""), 120);
    let tags: Vec<String> = r["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str().map(|n| plain(n, 40)))
        .take(30)
        .collect();
    if words::banned(&format!("{title} {}", tags.join(" "))).is_some() {
        return Err("banned_word");
    }
    let thumb = r["thumbnail"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("{API}{id}/thumb/"));
    Ok(Found {
        id: id.into(),
        category: category.into(),
        credit: Credit {
            title: if title.is_empty() {
                "Untitled".into()
            } else {
                title
            },
            author: plain(r["creator"].as_str().unwrap_or(""), 80),
            author_url: r["creator_url"].as_str().unwrap_or("").into(),
            license: label(&license, r["license_version"].as_str().unwrap_or("")),
            license_url: r["license_url"].as_str().unwrap_or("").into(),
            page_url: page.into(),
            provider: provider_name(provider),
        },
        width: w,
        height: h,
        url: sized(url),
        thumb_url: thumb,
        tags,
        tier: 0,
        thumb: None,
    })
}

/// A smaller copy where the source serves one (Wikimedia: 1280 px wide).
pub fn sized(url: &str) -> String {
    const COMMONS: &str = "https://upload.wikimedia.org/wikipedia/commons/";
    if let Some(rest) = url.strip_prefix(COMMONS)
        && let [a, b, file] = rest.splitn(3, '/').collect::<Vec<_>>()[..]
        && !file.contains('/')
        && !rest.starts_with("thumb/")
    {
        return format!("{COMMONS}thumb/{a}/{b}/{file}/1280px-{file}");
    }
    url.to_string()
}

/// The search's URL: one page of `category`'s licences and providers for `q`.
pub fn search_url(q: &str, category: &str, page: u32) -> String {
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                b' ' => "+".into(),
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    format!(
        "{API}?q={}&license={}&license_type=commercial,modification&source={}&mature=false&page_size=20&page={page}",
        enc(q),
        LICENSES.join(","),
        providers(category).join(",")
    )
}

thread_local! {
    /// checks: thumbnails fetched for real (the network test)
    static LIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Checks: [`search`] with its thumbnails fetched for real.
#[cfg(test)]
fn search_live(q: &str, category: &str) -> Vec<Found> {
    let body = get_bytes(&search_url(q, category, 1), 8 << 20).unwrap_or_default();
    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
    let mut out: Vec<Found> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| check(r, category).ok())
        .collect();
    for chunk in out.chunks_mut(THUMBS_AT_ONCE) {
        std::thread::scope(|sc| {
            for f in chunk.iter_mut() {
                sc.spawn(move || {
                    LIVE.with(|l| l.set(true));
                    fetch_thumb(f)
                });
            }
        });
    }
    out.retain(|f| f.thumb.is_some());
    out
}

/// Thumbnails fetched at once, and how long one may take.
const THUMBS_AT_ONCE: usize = 6;
const THUMB_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

fn agent() -> ureq::Agent {
    agent_waiting(std::time::Duration::from_secs(20))
}

fn agent_waiting(wait: std::time::Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(wait))
        .user_agent(concat!(
            "Krayumi/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/InfernalSugar/krayumi)"
        ))
        .build()
        .into()
}

fn get_bytes(url: &str, most: u64) -> Result<Vec<u8>, String> {
    get_bytes_with(&agent(), url, most)
}

fn get_bytes_with(agent: &ureq::Agent, url: &str, most: u64) -> Result<Vec<u8>, String> {
    let mut res = agent
        .get(url)
        .call()
        .map_err(|e| format!("couldn't reach it ({e})"))?;
    res.body_mut()
        .with_config()
        .limit(most)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

/// Where the Find tab keeps what it has seen.
fn cache_dir() -> PathBuf {
    crate::paths::cache_dir().join("references")
}

/// Searches Openverse for `q` in `category` (page `page`): the results that pass, with
/// their thumbnails and tiers. Kept in the cache for offline use. (Blocking: call it off
/// the window's thread.)
pub fn search(q: &str, category: &str, page: u32) -> Result<Vec<Found>, String> {
    let body = get_bytes(&search_url(q, category, page), 8 << 20)?;
    let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let mut out: Vec<Found> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| check(r, category).ok())
        .collect();
    // (a few at once: one after another, twenty slow ones kept the search going for minutes)
    for chunk in out.chunks_mut(THUMBS_AT_ONCE) {
        std::thread::scope(|sc| {
            for f in chunk.iter_mut() {
                sc.spawn(move || fetch_thumb(f));
            }
        });
    }
    out.retain(|f| f.thumb.is_some());
    remember(&out);
    Ok(out)
}

/// A picture from the web, for a thumbnail: its size is read from its header first, so one
/// that claims to be enormous is never decoded (several are fetched at once).
fn web_picture(bytes: &[u8]) -> Option<image::DynamicImage> {
    crate::shell::engine::paint3d::mesh::picture(bytes, 12_000)
}

/// The thumbnail fetched (or read from the cache), and its difficulty measured.
fn fetch_thumb(f: &mut Found) {
    let file = cache_dir()
        .join("thumbs")
        .join(format!("{}.jpg", safe_id(&f.id)));
    let cached = std::fs::read(&file).ok().and_then(|b| web_picture(&b));
    let img = cached.or_else(|| {
        if cfg!(test) && !LIVE.with(|l| l.get()) {
            return None;
        }
        // Openverse's thumbnail; when it fails (it often does for Wikimedia's pictures now:
        // "Failed to render thumbnail"), the source's own small copy, then the picture itself
        let a = agent_waiting(THUMB_WAIT);
        thumb_sources(f).into_iter().find_map(|(url, most)| {
            let b = get_bytes_with(&a, &url, most).ok()?;
            let img = web_picture(&b)?;
            let _ = std::fs::create_dir_all(file.parent()?);
            let _ = std::fs::write(&file, &b);
            Some(img)
        })
    });
    let Some(img) = img else {
        return;
    };
    let small = img.thumbnail(200, 200).to_rgba8();
    let (w, h) = small.dimensions();
    if f.tier == 0 {
        f.tier = tier_of(&small);
    }
    f.thumb = Some((w, h, Arc::new(small.into_raw())));
}

/// Where a result's thumbnail can come from, in order, and how big each may be.
pub fn thumb_sources(f: &Found) -> Vec<(String, u64)> {
    let mut out = vec![(f.thumb_url.clone(), 4 << 20)];
    if let Some(small) = commons_width(&f.url, 330) {
        out.push((small, 4 << 20));
    }
    out.push((f.url.clone(), 16 << 20));
    out
}

/// A Wikimedia Commons picture at one of the widths it serves (250, 330, 500, 960, 1280…),
/// from its file or a thumbnail of it.
pub fn commons_width(url: &str, w: u32) -> Option<String> {
    const COMMONS: &str = "https://upload.wikimedia.org/wikipedia/commons/";
    let rest = url.strip_prefix(COMMONS)?;
    let rest = rest.strip_prefix("thumb/").unwrap_or(rest);
    let mut parts = rest.splitn(4, '/');
    let (a, b, file) = (parts.next()?, parts.next()?, parts.next()?);
    if a.is_empty() || b.is_empty() || file.is_empty() {
        return None;
    }
    Some(format!("{COMMONS}thumb/{a}/{b}/{file}/{w}px-{file}"))
}

/// The grader's difficulty tier (1–4) of a picture.
pub fn tier_of(img: &image::RgbaImage) -> u8 {
    let (w, h) = img.dimensions();
    let px: Vec<u8> = img
        .pixels()
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8)
        .collect();
    grader::Gray::new(w, h, px)
        .map(|g| grader::difficulty::difficulty(&g).tier)
        .unwrap_or(2)
}

fn safe_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(64)
        .collect()
}

/// Every result seen, by id (the cache's index).
fn index_path() -> PathBuf {
    cache_dir().join("seen.json")
}

fn remember(found: &[Found]) {
    let mut all: BTreeMap<String, Found> = std::fs::read(index_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    for f in found {
        all.insert(f.id.clone(), f.clone());
    }
    // (the latest 2000)
    while all.len() > 2000 {
        let Some(k) = all.keys().next().cloned() else {
            break;
        };
        all.remove(&k);
    }
    if let Ok(text) = serde_json::to_vec(&all) {
        let _ = std::fs::create_dir_all(cache_dir());
        let _ = crate::paths::write_atomic(&index_path(), &text);
    }
}

/// Offline: what the cache has seen of `category` that matches `q` (every word in its
/// title or tags; an empty search: everything).
pub fn search_cached(q: &str, category: &str) -> Vec<Found> {
    let all: BTreeMap<String, Found> = std::fs::read(index_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    let mut out: Vec<Found> = all
        .into_values()
        .filter(|f| f.category == category)
        .filter(|f| {
            let text = format!("{} {}", f.credit.title, f.tags.join(" ")).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .take(40)
        .collect();
    for f in &mut out {
        fetch_thumb(f);
    }
    out.retain(|f| f.thumb.is_some());
    out
}

/// Searches, or offline the cache: the results and whether they're the cache's.
pub fn find(q: &str, category: &str, page: u32) -> (Vec<Found>, bool, Option<String>) {
    match search(q, category, page) {
        Ok(v) => (v, false, None),
        Err(why) => (search_cached(q, category), true, Some(why)),
    }
}

/// `n` random references of `category` (a random topic's random search; offline, the
/// cache's): for a gesture session or a drill. (Blocking.)
pub fn random(category: &str, n: usize, seed: u64) -> Vec<Found> {
    let ts = topics(category);
    let mut r = seed | 1;
    let mut next = || {
        // (xorshift: no extra dependency)
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r
    };
    let q = ts
        .get(next() as usize % ts.len().max(1))
        .and_then(|t| {
            t.queries
                .get(next() as usize % t.queries.len().max(1))
                .cloned()
        })
        .unwrap_or_else(|| "study".into());
    let page = 1 + (next() % 3) as u32;
    let (mut all, _, _) = find(&q, category, page);
    let mut out = Vec::new();
    while !all.is_empty() && out.len() < n {
        let i = next() as usize % all.len();
        out.push(all.swap_remove(i));
    }
    out
}

/// Whether its file is here already (it can be had offline).
pub fn fetched(f: &Found) -> bool {
    cache_dir().join("full").join(safe_id(&f.id)).exists()
}

/// The picture itself fetched (the cache's copy if it has one). (Blocking.)
pub fn fetch(f: &Found) -> Result<Vec<u8>, String> {
    let file = cache_dir().join("full").join(safe_id(&f.id));
    if let Ok(b) = std::fs::read(&file) {
        return Ok(b);
    }
    let b = get_bytes(&f.url, crate::shell::refs::MAX_BYTES as u64)?;
    if image::guess_format(&b).is_err() {
        return Err("that isn't a picture".into());
    }
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&cache_dir()));
    let _ = std::fs::write(&file, &b);
    Ok(b)
}

/// The credits kept with the project (`extra.refCredits`: by the picture's file), for the
/// pictures it still has.
pub fn credits_json(s: &State) -> Option<Value> {
    let kept: BTreeMap<&String, &Credit> = s
        .ref_credits
        .iter()
        .filter(|(file, _)| s.tooling.refs.pics.iter().any(|p| &p.file == *file))
        .collect();
    (!kept.is_empty())
        .then(|| serde_json::to_value(kept).ok())
        .flatten()
}

pub fn credits_from_json(v: Option<&Value>) -> BTreeMap<String, Credit> {
    v.and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// The credit of the picture showing, if it came from Find.
pub fn credit_of<'a>(s: &'a State, file: &str) -> Option<&'a Credit> {
    s.ref_credits.get(file)
}

/// The card's actions: pictures downloaded go into the project's references, with their
/// credit. Whether `name` was one.
pub fn apply(_e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        s.ref_find.open = true;
        return true;
    }
    if name != ADD {
        return false;
    }
    let ready = std::mem::take(&mut s.ref_find.ready);
    let mut added = 0;
    for (f, bytes) in ready {
        let title = format!(
            "{}.jpg",
            f.credit.title.chars().take(60).collect::<String>()
        );
        match s.tooling.refs.add(&title, bytes) {
            Ok(()) => {
                if let Some(p) = s.tooling.refs.current() {
                    let file = p.file.clone();
                    s.ref_credits.insert(file, f.credit.clone());
                }
                added += 1;
            }
            Err(why) => s.ref_find.note = why,
        }
    }
    if added > 0 {
        s.ref_find.added += added;
        s.settings.reference.shown = true;
        s.tooling.refs.shown = None;
        s.project.unsaved = true;
        s.ref_find.note = if added == 1 {
            "Added to the reference pictures, with its credit.".into()
        } else {
            format!("Added {added} pictures to the reference pictures, with their credits.")
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result() -> Value {
        json!({
            "id": "0b8e2a1c-3b7d-4c1e-9f0a-1234567890ab",
            "title": "Horse in a <b>field</b>",
            "creator": "A. Photographer",
            "creator_url": "https://commons.wikimedia.org/wiki/User:A",
            "license": "by",
            "license_version": "4.0",
            "license_url": "https://creativecommons.org/licenses/by/4.0/",
            "foreign_landing_url": "https://commons.wikimedia.org/wiki/File:Horse.jpg",
            "url": "https://upload.wikimedia.org/wikipedia/commons/a/ab/Horse.jpg",
            "thumbnail": "https://api.openverse.org/v1/images/0b8e/thumb/",
            "source": "wikimedia",
            "provider": "wikimedia",
            "mature": false,
            "filetype": "jpg",
            "width": 1600,
            "height": 1200,
            "tags": [{ "name": "horse" }, { "name": "animal" }],
        })
    }

    #[test]
    fn a_clean_result_keeps_its_credit() {
        let f = check(&result(), "animals").expect("passes");
        assert_eq!(f.credit.title, "Horse in a field");
        assert_eq!(f.credit.license, "CC BY 4.0");
        assert_eq!(f.credit.provider, "Wikimedia Commons");
        assert!(f.credit.line().contains("by A. Photographer"));
        // (Wikimedia's big originals: a 1280 px copy)
        assert!(
            f.url.contains("/thumb/a/ab/Horse.jpg/1280px-Horse.jpg"),
            "{}",
            f.url
        );
    }

    #[test]
    fn the_websites_rules_rule_results_out() {
        let mut r = result();
        r["license"] = json!("by-nc");
        assert_eq!(check(&r, "animals"), Err("licence"));
        let mut r = result();
        r["source"] = json!("flickr");
        r["provider"] = json!("flickr");
        assert_eq!(check(&r, "animals"), Err("provider"));
        let mut r = result();
        r["mature"] = json!(true);
        assert_eq!(check(&r, "animals"), Err("mature"));
        let mut r = result();
        r["unstable__sensitivity"] = json!(["sensitive_text"]);
        assert_eq!(check(&r, "animals"), Err("sensitive"));
        let mut r = result();
        r["title"] = json!("Pikachu plush");
        assert_eq!(check(&r, "animals"), Err("banned_word"));
        let mut r = result();
        r["width"] = json!(200);
        assert_eq!(check(&r, "animals"), Err("tiny"));
        // (a museum is for master studies, not animals' photos)
        let mut r = result();
        r["source"] = json!("met");
        r["provider"] = json!("met");
        assert_eq!(check(&r, "animals"), Err("provider"));
        assert!(check(&r, "masters").is_ok());
    }

    #[test]
    fn the_search_asks_for_clean_licences_only() {
        let u = search_url("brown horse", "animals", 2);
        assert!(u.starts_with(API));
        assert!(u.contains("q=brown+horse"));
        assert!(u.contains("license=cc0,pdm,by"));
        assert!(u.contains("mature=false"));
        assert!(u.contains("source=wikimedia,"));
        assert!(u.contains("page=2"));
        let u = search_url("café & co", "masters", 1);
        assert!(u.contains("q=caf%C3%A9+%26+co"));
        assert!(u.contains("source=met,"));
    }

    #[test]
    fn every_category_has_topics_to_search() {
        for (id, _) in CATEGORIES {
            let t = topics(id);
            assert!(!t.is_empty(), "{id} has topics");
            assert!(t.iter().all(|x| !x.queries.is_empty()));
        }
    }

    #[test]
    fn credits_are_kept_by_file() {
        let mut m = BTreeMap::new();
        m.insert(
            "abc.jpg".to_string(),
            check(&result(), "animals").unwrap().credit,
        );
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(credits_from_json(Some(&v)), m);
    }

    #[test]
    fn difficulty_rises_with_detail() {
        let flat = image::RgbaImage::from_pixel(120, 120, image::Rgba([200, 200, 200, 255]));
        let busy = image::RgbaImage::from_fn(120, 120, |x, y| {
            let v = if (x / 3 + y / 3) % 2 == 0 { 0 } else { 255 };
            image::Rgba([v, v, v, 255])
        });
        assert!(tier_of(&flat) <= tier_of(&busy));
    }

    /// Openverse's thumbnails fail for Wikimedia's pictures now (424, "Failed to render
    /// thumbnail"): the search found nothing. The source's own 330 px copy is next, then the
    /// picture itself.
    #[test]
    fn a_thumbnail_has_somewhere_else_to_come_from() {
        let f = Found {
            id: "x".into(),
            url: sized("https://upload.wikimedia.org/wikipedia/commons/6/64/Avis_Vintage_Cars.jpg"),
            thumb_url: "https://api.openverse.org/v1/images/x/thumb/".into(),
            ..Default::default()
        };
        let urls: Vec<String> = thumb_sources(&f).into_iter().map(|(u, _)| u).collect();
        assert_eq!(
            urls,
            [
                "https://api.openverse.org/v1/images/x/thumb/",
                "https://upload.wikimedia.org/wikipedia/commons/thumb/6/64/Avis_Vintage_Cars.jpg/330px-Avis_Vintage_Cars.jpg",
                "https://upload.wikimedia.org/wikipedia/commons/thumb/6/64/Avis_Vintage_Cars.jpg/1280px-Avis_Vintage_Cars.jpg",
            ]
        );
        // (a museum's picture: no Commons copy, the picture itself)
        let m = Found {
            url: "https://images.metmuseum.org/a.jpg".into(),
            thumb_url: "t".into(),
            ..Default::default()
        };
        assert_eq!(thumb_sources(&m).len(), 2);
    }

    /// The real search, on the network (run by hand: `--ignored`): results come back with
    /// thumbnails, quickly, even when Openverse's own thumbnails fail.
    #[test]
    #[ignore]
    fn a_real_search_finds_pictures() {
        let t = std::time::Instant::now();
        let r = search_live("vintage car", CATEGORIES[0].0);
        eprintln!("{} results in {:?}", r.len(), t.elapsed());
        assert!(r.len() >= 5, "{} results", r.len());
        assert!(t.elapsed() < std::time::Duration::from_secs(30));
    }
}
