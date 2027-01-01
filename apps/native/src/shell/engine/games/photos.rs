//! Real pictures for the games drawn from one (Memory, Copycat, Blind Guide): photos from
//! Wikimedia Commons, each looked at and picked for a clear subject everyone knows
//! (`photos.txt`), under the reference finder's licences (CC0, public domain, CC BY:
//! [`super::super::ref_find::LICENSES`]). The same one doesn't come back until the others
//! have been. Nothing is searched for: the search service answers only so often.
//!
//! The host's app fetches them ([`Finder`], off the window's thread, a few ahead) and sends
//! the round's to whoever's to see it; the round begins once they have it. Offline it has
//! those it fetched before; with none, or when one takes too long, the round has a line
//! picture instead ([`super::memory::picture`]). A drawing of one is scored as the drills
//! score a drawing of a photo ([`drills::score::grade_picture`]). Who made it shows wherever
//! it does.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use super::rules::{Game, Kind, Phase};
use crate::shell::engine::ref_find::{self, Found};

/// How big one is sent and scored: a drawing's size when it's scored.
pub const SIZE: (u32, u32) = (800, 500);
/// How long a round waits for one to be found, and to reach everyone.
pub const FIND: Duration = Duration::from_secs(12);
pub const SEND: Duration = Duration::from_secs(20);
/// Found ahead of the rounds.
const AHEAD: usize = 4;
/// None could be had (offline): tried again after this.
const AGAIN: Duration = Duration::from_secs(30);
/// Each photo: what it's of | its category | its path on Commons | title | author | licence.
const PHOTOS: &str = include_str!("photos.txt");

/// A photo of the list, as the reference finder has one.
fn listed() -> Vec<(&'static str, Found)> {
    let read = |l: &'static str| {
        let [name, category, path, title, author, license] =
            l.split('|').map(str::trim).collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let file = path.rsplit('/').next()?;
        let mut f = Found {
            id: format!("commons-{:016x}", hash(path)),
            category: category.into(),
            url: format!(
                "https://upload.wikimedia.org/wikipedia/commons/thumb/{path}/960px-{file}"
            ),
            ..Default::default()
        };
        f.credit.title = title.into();
        f.credit.author = author.into();
        f.credit.license = license.into();
        f.credit.page_url = format!("https://commons.wikimedia.org/wiki/File:{file}");
        f.credit.provider = "Wikimedia Commons".into();
        Some((name, f))
    };
    let lines = PHOTOS.lines().filter(|l| !l.starts_with('#'));
    lines.filter_map(read).collect()
}

/// The same for the same text on every computer and in every version (FNV-1a).
fn hash(text: &str) -> u64 {
    let step = |h: u64, b: u8| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    text.bytes().fold(0xcbf2_9ce4_8422_2325, step)
}

/// One to draw from.
#[derive(Debug, Clone, PartialEq)]
pub struct Photo {
    pub id: String,
    /// what it's of ("vintage car")
    pub name: String,
    pub credit: String,
    pub category: String,
    /// how hard (1–4, the grader's)
    pub tier: u32,
    /// as it's sent (a JPEG, [`SIZE`]), and grey, as it's scored
    pub file: Arc<Vec<u8>>,
    pub gray: Arc<Vec<u8>>,
}

/// `bytes` made ready: the whole picture on a white page.
pub fn ready(f: &Found, name: &str, bytes: &[u8]) -> Option<Photo> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let page = super::super::pictures::fit_on_white(&img, SIZE.0, SIZE.1);
    let gray = super::super::pictures::to_gray(&page);
    let tier = ref_find::tier_of(&page) as u32;
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 78)
        .encode_image(&image::DynamicImage::ImageRgba8(page).to_rgb8())
        .ok()?;
    Some(Photo {
        id: f.id.clone(),
        name: name.into(),
        credit: f
            .credit
            .line()
            .chars()
            .take(super::rules::MOST_CREDIT)
            .collect(),
        category: f.category.clone(),
        tier,
        file: Arc::new(file),
        gray: Arc::new(gray),
    })
}

/// What a drawing that doesn't look to be of the photo keeps of its score. (The scorer isn't
/// sure of a loose outline: next to nothing would be unfair to one, and all of it to those
/// who drew the right thing.)
const UNLIKE: f64 = 0.6;

/// How alike a drawing (grey, `w` × `h`) and a photo are, 0–100.
pub fn mark(gray: &[u8], (w, h): (usize, usize), p: &Photo) -> u32 {
    // (ink on the paper, whatever made it)
    let ink = gray.iter().filter(|v| **v < 240).count();
    if ink < 12 || (w as u32, h as u32) != SIZE {
        return 0;
    }
    let (Ok(d), Ok(r)) = (
        grader::Gray::new(SIZE.0, SIZE.1, gray.to_vec()),
        grader::Gray::new(SIZE.0, SIZE.1, p.gray.to_vec()),
    ) else {
        return 0;
    };
    let score = |gate: bool| {
        let opts = grader::GradeOptions {
            category: super::super::pictures::grade_category(&p.category).0,
            mode: grader::Mode::Sketch,
            relevance_gate: Some(gate),
            ..Default::default()
        };
        drills::score::grade_picture(&d, &r, &opts).map_or(0.0, |g| g.grade.score as f64 * 10.0)
    };
    let (sure, all) = (score(true), score(false));
    sure.max(all * UNLIKE).round().clamp(0.0, 100.0) as u32
}

/// Finds them, a few ahead (the host's app).
#[derive(Default)]
pub struct Finder {
    coming: Option<Receiver<Photo>>,
    /// how many of those asked for came
    came: usize,
    again: Option<Instant>,
}

impl Finder {
    /// Once a loop while photos are wanted, `have` of them ready: one that's in, or that
    /// there are none to be had.
    pub fn look(&mut self, have: usize, seed: u64, now: Instant) -> Option<Result<Photo, ()>> {
        if let Some(rx) = &self.coming {
            match rx.try_recv() {
                Ok(p) => {
                    self.came += 1;
                    return Some(Ok(p));
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.coming = None;
                    if self.came == 0 {
                        self.again = Some(now + AGAIN);
                        return Some(Err(()));
                    }
                }
            }
        }
        if self.again.is_some_and(|t| now < t) {
            return Some(Err(()));
        }
        if have < AHEAD {
            self.came = 0;
            self.again = None;
            self.coming = Some(start(AHEAD - have, seed));
        }
        None
    }

    /// Something may come any moment.
    pub fn busy(&self) -> bool {
        self.coming.is_some()
    }
}

fn start(n: usize, seed: u64) -> Receiver<Photo> {
    let (tx, rx) = channel();
    // (tests find nothing: as offline, with an empty cache)
    if cfg!(test) {
        return rx;
    }
    let _ = std::thread::Builder::new()
        .name("game-photos".into())
        .spawn(move || find(n, seed, &tx));
    rx
}

/// Fetches `n`, sending each as it's ready: those not shown yet first, in an order of its own
/// for each `seed`, then the ones shown longest ago.
fn find(n: usize, seed: u64, tx: &std::sync::mpsc::Sender<Photo>) {
    let mut left = n;
    let mut seen = seen();
    let (mut failed, mut offline) = (0, false);
    for (name, f) in in_order(listed(), &seen, seed) {
        if left == 0 {
            break;
        }
        // (no answer three times: only those fetched before)
        if offline && !ref_find::fetched(&f) {
            continue;
        }
        let Some(p) = ref_find::fetch(&f).ok().and_then(|b| ready(&f, name, &b)) else {
            failed += 1;
            offline = failed >= 3;
            continue;
        };
        failed = 0;
        seen.retain(|id| *id != p.id);
        seen.push_back(p.id.clone());
        keep(&seen);
        if tx.send(p).is_err() {
            return;
        }
        left -= 1;
    }
}

type Listed = (&'static str, Found);

fn in_order(mut all: Vec<Listed>, seen: &VecDeque<String>, seed: u64) -> Vec<Listed> {
    let mut n = seed;
    for i in (1..all.len()).rev() {
        n = n
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        all.swap(i, (n >> 33) as usize % (i + 1));
    }
    // (stable: the unseen keep the order they were dealt in)
    all.sort_by_key(|(_, f)| seen.iter().position(|id| *id == f.id).map_or(0, |i| i + 1));
    all
}

fn seen_path() -> PathBuf {
    crate::paths::cache_dir().join("game-photos-seen.txt")
}

fn seen() -> VecDeque<String> {
    let text = std::fs::read_to_string(seen_path()).unwrap_or_default();
    text.lines().map(String::from).collect()
}

fn keep(seen: &VecDeque<String>) {
    let text: String = seen.iter().map(|id| format!("{id}\n")).collect();
    let _ = std::fs::create_dir_all(crate::paths::cache_dir());
    let _ = std::fs::write(seen_path(), text);
}

impl Game {
    /// How many photos are ready for the rounds to come.
    pub fn photos_ahead(&self) -> usize {
        self.deck.len()
    }

    /// This round's photo (none: a line picture).
    pub fn photo(&self) -> Option<&Photo> {
        self.photo.as_ref()
    }

    /// What's in the round's picture ("sailing boat").
    pub fn names(&self) -> Vec<String> {
        match &self.photo {
            Some(p) => vec![p.name.clone()],
            None => super::memory::names(self.view.level, self.line_seed()),
        }
    }

    fn line_seed(&self) -> u32 {
        if self.view.kind == Kind::Memory {
            self.view.seed
        } else {
            self.picture
        }
    }

    /// A line picture with nothing in it that was in the last few.
    pub(super) fn fresh_seed(&mut self, level: u32) -> u32 {
        let mut seed = 0;
        for _ in 0..200 {
            seed = self.random(u32::MAX as usize) as u32;
            let names = super::memory::names(level, seed);
            if !names.iter().any(|n| self.shown.contains(n)) {
                self.shown.extend(names);
                break;
            }
        }
        // (of the 24 there are, or half as many at one level)
        let over = self.shown.len().saturating_sub(9);
        self.shown.drain(..over);
        seed
    }

    /// The round's picture, first: a photo once everyone who needs it has it.
    pub(super) fn picture_first(&mut self, now: Instant) {
        self.photo = None;
        self.view.photo.clear();
        self.view.credit.clear();
        self.view.picture.clear();
        if !self.view.photos {
            return self.picture_shows(now);
        }
        self.nobody_has_it();
        self.view.phase = Phase::Getting;
        self.ends = now + FIND;
        self.photo_dealt(now);
    }

    /// The next photo off the pile, if there is one: as hard as the round is.
    fn photo_dealt(&mut self, now: Instant) -> bool {
        let want = (1 + self.view.round / 2).min(4);
        let best = (0..self.deck.len()).min_by_key(|i| self.deck[*i].tier.abs_diff(want));
        let Some(i) = best else {
            return false;
        };
        let p = self.deck.remove(i);
        self.view.photo = format!("{}-{}-photo", self.view.game, self.view.turn);
        // (its title may say what it is: a guide's stays theirs)
        if self.view.kind != Kind::Guide {
            self.view.credit = p.credit.clone();
        }
        self.photo = Some(p);
        self.ends = now + SEND;
        true
    }

    /// One was found. Whether the round has been waiting for it.
    pub fn photo_came(&mut self, p: Photo, now: Instant) -> bool {
        self.deck.push(p);
        self.waits_for_photo() && self.photo_dealt(now)
    }

    /// None can be had now: this round has a line picture.
    pub fn no_photos(&mut self, now: Instant) -> bool {
        let waits = self.waits_for_photo();
        if waits {
            self.picture_shows(now);
        }
        waits
    }

    fn waits_for_photo(&self) -> bool {
        self.view.kind.photos() && self.view.phase == Phase::Getting && self.view.photo.is_empty()
    }

    /// Whether the round waits for `id` to have its photo.
    fn needs_it(&self, id: &str) -> bool {
        if self.view.kind == Kind::Guide {
            self.view.drawer == id
        } else {
            self.view.draws(id)
        }
    }

    fn nobody_has_it(&mut self) {
        for i in 0..self.view.players.len() {
            if self.needs_it(&self.view.players[i].id) {
                self.view.players[i].done = false;
            }
        }
    }

    /// `from` has the round's photo.
    pub(super) fn has_photo(&mut self, from: &str, now: Instant) -> bool {
        if self.view.phase != Phase::Getting || self.view.photo.is_empty() || !self.needs_it(from) {
            return false;
        }
        let Some(p) = self.at(from).filter(|p| !p.done) else {
            return false;
        };
        p.done = true;
        self.photo_checked(now);
        true
    }

    /// On with the round once nobody who's still here is waited for.
    pub(super) fn photo_checked(&mut self, now: Instant) {
        let all = self.view.players.iter();
        let mut wait = all.filter(|p| p.here && self.needs_it(&p.id));
        if self.view.phase == Phase::Getting && !self.view.photo.is_empty() && wait.all(|p| p.done)
        {
            self.picture_shows(now);
        }
    }

    pub(super) fn picture_shows(&mut self, now: Instant) {
        self.nobody_has_it();
        if self.view.kind == Kind::Memory {
            self.memory_look(now);
        } else {
            self.copy_draw(now);
        }
    }

    /// What the picture was, once it's over.
    pub(super) fn picture_told(&mut self) {
        self.view.picture = self.names().join(" and ");
        if let Some(p) = &self.photo {
            self.view.credit = p.credit.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::tests::playing_with;
    use super::*;

    pub fn photo(name: &str, tier: u32) -> Photo {
        Photo {
            id: name.into(),
            name: name.into(),
            credit: format!("“{name}” by Someone · CC0"),
            category: "animals".into(),
            tier,
            file: Arc::default(),
            gray: Arc::new(vec![255; (SIZE.0 * SIZE.1) as usize]),
        }
    }

    #[test]
    fn a_round_begins_once_everyone_has_its_photo() {
        let (mut g, now) = playing_with(Kind::Memory, 3, true);
        assert_eq!((g.view.phase, g.view.photo.as_str()), (Phase::Getting, ""));
        assert!(!g.ready("0", now), "there's none yet");
        assert!(g.photo_came(photo("owl", 1), now));
        assert!(!g.view.photo.is_empty() && g.view.picture.is_empty());
        assert!(
            !g.photo_came(photo("fox", 1), now),
            "that's for the next one"
        );
        assert!(g.ready("0", now) && !g.ready("0", now) && g.ready("1", now));
        assert_eq!(g.view.phase, Phase::Getting);
        // (whoever left isn't waited for)
        g.present(&["0".to_string(), "1".to_string()], now);
        assert_eq!(g.view.phase, Phase::Looking);
        assert!(g.view.players.iter().all(|p| !p.done || p.out));
        assert_eq!(g.photos_ahead(), 1);
        g.memory_draw(now);
        g.memory_hand(now);
        assert!(g.marked("0", 50, now) && g.marked("1", 60, now));
        assert_eq!(
            (g.view.phase, g.view.picture.as_str()),
            (Phase::Shown, "owl")
        );
    }

    #[test]
    fn without_one_or_when_its_late_the_round_goes_on() {
        let (mut g, now) = playing_with(Kind::Copycat, 2, true);
        assert!(g.no_photos(now), "offline: lines");
        assert_eq!((g.view.phase, g.view.photo.as_str()), (Phase::Drawing, ""));
        assert!(!g.no_photos(now), "nothing's waiting");
        let (mut g, now) = playing_with(Kind::Copycat, 2, true);
        assert!(!g.tick(now + FIND / 2) && g.tick(now + FIND));
        assert_eq!((g.view.phase, g.photo()), (Phase::Drawing, None));
        // one person's never gets there: the others don't wait for ever
        let (mut g, now) = playing_with(Kind::Copycat, 2, true);
        g.photo_came(photo("owl", 1), now);
        g.ready("0", now);
        assert!(g.tick(now + SEND));
        assert_eq!(g.view.phase, Phase::Drawing);
        assert!(g.photo().is_some() && g.view.players.iter().all(|p| !p.done));
    }

    #[test]
    fn only_the_guide_has_it_and_its_name_isnt_out() {
        let (mut g, now) = playing_with(Kind::Guide, 3, true);
        g.photo_came(photo("vintage car", 1), now);
        assert!(!g.ready("1", now) && g.ready("0", now));
        assert_eq!(g.view.phase, Phase::Drawing);
        assert!(g.view.credit.is_empty() && g.view.picture.is_empty());
        assert!(g.secret("0").credit.contains("vintage car"));
        assert!(g.secret("1").credit.is_empty());
        assert!(super::super::copycat::gives_away("an old car", &g.names()));
        assert!(
            g.done("1", now) && g.done("2", now),
            "the guide isn't waited for"
        );
        assert!(g.marked("1", 40, now) && g.marked("2", 20, now));
        assert_eq!(g.view.picture, "vintage car");
        assert!(g.view.credit.contains("Someone"));
    }

    #[test]
    fn line_pictures_dont_come_back_soon() {
        let (mut g, _) = playing_with(Kind::Memory, 2, false);
        for level in [1, 2] {
            let mut last: Vec<String> = Vec::new();
            for _ in 0..60 {
                let seed = g.fresh_seed(level);
                let n = super::super::memory::names(level, seed).remove(0);
                assert!(!last.contains(&n), "{n} again");
                last.push(n);
                if last.len() > 8 {
                    last.remove(0);
                }
            }
        }
    }

    /// What's really found, to look at, and how drawings of them score:
    /// `PHOTOS_OUT=dir cargo test … real_photos -- --ignored --nocapture`.
    #[test]
    #[ignore = "asks the network"]
    fn real_photos() {
        let dir = PathBuf::from(std::env::var("PHOTOS_OUT").expect("PHOTOS_OUT"));
        let (tx, rx) = channel();
        let t = Instant::now();
        find(8, 5 + std::process::id() as u64, &tx);
        drop(tx);
        println!("found in {:?}", t.elapsed());
        let all: Vec<Photo> = rx.iter().collect();
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        for (n, p) in all.iter().enumerate() {
            let safe = p.name.replace(' ', "-");
            std::fs::write(dir.join(format!("{n}-{safe}.jpg")), &*p.file).unwrap();
            // a drawing of it: its outlines as a person would draw them, moved and shaky
            let drawn = |p: &Photo, by: f32, every: usize| {
                let g = &p.gray;
                let mut out = vec![255u8; w * h];
                for y in 2..h - 2 {
                    for x in 2..w - 2 {
                        let i = y * w + x;
                        let d = |a: usize, b: usize| (g[a] as i32 - g[b] as i32).abs();
                        let edge = d(i - 2, i + 2) + d(i - 2 * w, i + 2 * w);
                        if edge < 90 || (x / 40 + y / 40) % every == 1 {
                            continue;
                        }
                        let (sx, sy) = ((y as f32 / 60.0).sin(), (x as f32 / 70.0).cos());
                        let nx = (x as f32 + sx * by + by) as usize;
                        let ny = (y as f32 + sy * by) as usize;
                        if nx + 1 < w && ny + 1 < h {
                            for k in [0, 1, w, w + 1] {
                                out[ny * w + nx + k] = 40;
                            }
                        }
                    }
                }
                out
            };
            let other = &all[(n + 1) % all.len()];
            let m = |d: &[u8]| mark(d, (w, h), p);
            println!(
                "{:16} tier {} {:3} KB  close {} rough {} half {} another's {}",
                p.name,
                p.tier,
                p.file.len() / 1024,
                m(&drawn(p, 2.0, 99)),
                m(&drawn(p, 12.0, 99)),
                m(&drawn(p, 6.0, 2)),
                m(&drawn(other, 2.0, 99)),
            );
            println!("                 {}", p.credit);
        }
    }

    #[test]
    fn the_list_is_whole_and_free_to_use() {
        let all = listed();
        let lines = PHOTOS
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty());
        assert_eq!(all.len(), lines.count(), "a line that can't be read");
        assert!(all.len() >= 120, "{}", all.len());
        let mut ids: Vec<&str> = all.iter().map(|x| x.1.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "one twice");
        for (name, f) in &all {
            let l = f.credit.license.as_str();
            let by = l.starts_with("CC BY ") && !l.contains("SA");
            assert!(by || l == "CC0" || l == "Public domain", "{name}: {l}");
            assert!(!by || !f.credit.author.is_empty(), "{name}: whose?");
            assert!(ref_find::CATEGORIES.iter().any(|c| c.0 == f.category));
        }
    }

    #[test]
    fn none_comes_back_until_the_others_have_been() {
        let all = listed();
        let mut seen = VecDeque::new();
        let mut first = Vec::new();
        for round in 0..all.len() as u64 {
            let id = in_order(all.clone(), &seen, round * 77)[0].1.id.clone();
            assert!(!seen.contains(&id));
            first.push(id.clone());
            seen.push_back(id);
        }
        let again = &in_order(all.clone(), &seen, 5)[0].1.id;
        assert_eq!(*again, first[0], "then the one longest ago");
        assert_ne!(first[1], in_order(all, &VecDeque::new(), 1)[1].1.id);
    }
}
