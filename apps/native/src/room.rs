//! A room on Krayumi's server (S17-T06): `krayumi --room <folder>`, started by the website
//! when someone opens the room and gone again once it's been empty for a while. No window,
//! no graphics card: the app's own engine and session, so a room draws exactly as the app
//! does.
//!
//! The folder:
//! - `room.json`: what the website asks ([`Ask`]): the room's name, how many people, and for
//!   a new room the code of the session to take in.
//! - `key`: the room's own key (its member id, the same each time it's opened).
//! - `project.zip`: the project as it was last kept ([`Kept`]), written every half a minute
//!   while it changes and when the last person leaves.
//! - `here.json`: how to reach who's in it now.
//! - `before.zip`: the same, as it was when the room was last opened.
//! - `recordings/<when>/`: a time-lapse of each session: small pictures (`000001.jpg`, …) a
//!   couple of seconds apart while people draw, and `recording.json` ([`Recording`]).
//!
//! It says how it's doing in lines of JSON on its output, one a line ([`say`]): `ready` with
//! the invite, `here` with who's in, `kept` with the project's size, `failed` with why. It
//! stops when its input closes (the website stopping, or asking it to), having kept the
//! project.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use krayumi_share::Identity;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::shell::engine::Engine;
use crate::shell::engine::together::keep::{Kept, Opening};
use crate::shell::engine::together::net;
use crate::state::{State, Workspace};

/// How often a changing project is kept.
const KEEP_EVERY: Duration = Duration::from_secs(30);
/// A recording's pictures: this far apart at first, their long side, and how many at most
/// (at the limit every other one goes and they come half as often: a long session still
/// plays in under a minute).
const SHOT_EVERY: Duration = Duration::from_secs(2);
const SHOT_SIDE: u32 = 960;
const SHOTS_MAX: usize = 900;

/// What the website asks for (`room.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub name: String,
    /// people at once
    pub limit: usize,
    /// a new room: the code of the session to take in
    pub adopt: Option<String>,
    /// gone after being empty this long (seconds)
    pub idle: u64,
    /// no relay: this computer only (checks)
    pub offline: bool,
}

/// A session's time-lapse (`recording.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    /// ms since 1970
    pub started: u64,
    pub ended: u64,
    pub width: u32,
    pub height: u32,
    /// how many pictures (`000001.jpg` on)
    pub frames: usize,
    /// everyone who was in it
    pub people: Vec<String>,
}

/// A line for the website.
fn say(v: Value) {
    let mut o = std::io::stdout();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Writes a file whole or not at all.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The kept project, written into `dir`. Its size.
pub fn write_kept(dir: &Path, k: &Kept) -> std::io::Result<u64> {
    if !k.whole() {
        return Err(std::io::Error::other("the copy isn't whole"));
    }
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("project.json", zip::write::SimpleFileOptions::default())?;
    serde_json::to_writer(&mut z, k)?;
    let bytes = z.finish()?.into_inner();
    write_whole(&dir.join("project.zip"), &bytes)?;
    Ok(bytes.len() as u64)
}

/// The project kept in `dir`: none yet, or why it can't be read (never taken for "none": a
/// room mustn't start empty over a project that's there).
pub fn read_kept(dir: &Path) -> Result<Option<Kept>, String> {
    let f = match std::fs::File::open(dir.join("project.zip")) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut s = String::new();
    z.by_name("project.json")
        .map_err(|e| e.to_string())?
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    let k: Kept = serde_json::from_str(&s).map_err(|e| e.to_string())?;
    if !k.whole() {
        return Err("it isn't whole".into());
    }
    Ok(Some(k))
}

/// A time-lapse being made.
struct Recorder {
    dir: PathBuf,
    r: Recording,
    every: Duration,
    last: Option<Instant>,
}

impl Recorder {
    fn new(room: &Path) -> Recorder {
        let started = now_ms();
        Recorder {
            dir: room.join("recordings").join(started.to_string()),
            r: Recording {
                started,
                ..Default::default()
            },
            every: SHOT_EVERY,
            last: None,
        }
    }

    fn due(&self) -> bool {
        self.last.is_none_or(|t| t.elapsed() >= self.every)
    }

    fn file(&self, n: usize) -> PathBuf {
        self.dir.join(format!("{n:06}.jpg"))
    }

    /// One more picture.
    fn shot(&mut self, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
        self.last = Some(Instant::now());
        let (pw, ph, px) = crate::community_post::small_over_white(rgba, w, h, SHOT_SIDE);
        if self.r.frames == 0 {
            std::fs::create_dir_all(&self.dir)?;
            (self.r.width, self.r.height) = (pw, ph);
        }
        if self.r.frames >= SHOTS_MAX {
            self.thin()?;
        }
        let rgb: Vec<u8> = px
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
            .encode(&rgb, pw, ph, image::ExtendedColorType::Rgb8)
            .map_err(std::io::Error::other)?;
        self.r.frames += 1;
        std::fs::write(self.file(self.r.frames), out)
    }

    /// Every other picture goes, and they come half as often from here.
    fn thin(&mut self) -> std::io::Result<()> {
        let mut kept = 0;
        for n in 1..=self.r.frames {
            if n % 2 == 1 {
                kept += 1;
                if kept != n {
                    std::fs::rename(self.file(n), self.file(kept))?;
                }
            } else {
                std::fs::remove_file(self.file(n))?;
            }
        }
        self.r.frames = kept;
        self.every *= 2;
        Ok(())
    }

    fn met(&mut self, name: &str) {
        if !self.r.people.iter().any(|p| p == name) && self.r.people.len() < 100 {
            self.r.people.push(name.into());
        }
    }

    /// Its description, as it is now (one with a picture or two isn't a recording).
    fn write(&mut self) -> std::io::Result<()> {
        if self.r.frames == 0 {
            return Ok(());
        }
        self.r.ended = now_ms();
        write_whole(
            &self.dir.join("recording.json"),
            serde_json::to_string(&self.r)?.as_bytes(),
        )
    }

    fn finish(mut self) -> std::io::Result<()> {
        if self.r.frames < 3 {
            return match self.r.frames {
                0 => Ok(()),
                _ => std::fs::remove_dir_all(&self.dir),
            };
        }
        self.write()
    }
}

/// The room, from the window-less loop's side.
pub struct Room {
    dir: PathBuf,
    ask: Ask,
    pub e: Engine,
    pub s: State,
    rec: Option<Recorder>,
    ready: bool,
    here: Vec<String>,
    /// bytes received when it was last kept, and last recorded
    kept_at: (u64, Instant),
    shot_at: u64,
    /// a copy asked for: what had been received then
    keeping: Option<u64>,
    /// the last copy asked for
    asks: u64,
    empty_since: Instant,
}

impl Room {
    pub fn open(dir: &Path) -> Result<Room, String> {
        let ask: Ask = std::fs::read(dir.join("room.json"))
            .map_err(|e| format!("room.json: {e}"))
            .and_then(|b| serde_json::from_slice(&b).map_err(|e| format!("room.json: {e}")))?;
        let mut kept =
            read_kept(dir).map_err(|e| format!("The room's project can't be read: {e}"))?;
        if kept.is_none() && ask.adopt.is_none() {
            return Err("A new room needs a session to take in.".into());
        }
        if let Some(k) = &mut kept {
            if let Some(here) = std::fs::read(dir.join("here.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
            {
                k.here = here;
            }
            // (how it was before this session, kept beside it)
            let _ = std::fs::copy(dir.join("project.zip"), dir.join("before.zip"));
        }
        let id = Identity::load_or_create(&dir.join("key")).map_err(|e| e.to_string())?;
        let mut s = State::blank(crate::settings::Settings::default());
        s.workspace = Workspace::Draw;
        s.home.shown = false;
        // (nothing written but the room's own folder)
        s.settings.autosave_seconds = 0;
        // (a canvas of no use to anyone: the project's own takes its place)
        (s.view.doc_w, s.view.doc_h) = (64, 64);
        s.together.name = ask.name.chars().take(24).collect();
        let mut e = Engine::new(64, 64);
        e.together.offline = ask.offline;
        e.together.identity = Some(id);
        e.together.keeper = true;
        e.together.auto = Some(net::Start::Keep(Box::new(Opening {
            adopt: ask.adopt.clone(),
            kept,
            limit: ask.limit.max(1),
        })));
        Ok(Room {
            dir: dir.to_path_buf(),
            ask,
            e,
            s,
            rec: None,
            ready: false,
            here: Vec::new(),
            kept_at: (0, Instant::now()),
            shot_at: 0,
            keeping: None,
            asks: 0,
            empty_since: Instant::now(),
        })
    }

    /// Bytes that have come from the others: more means something changed.
    fn received(&self) -> u64 {
        self.e.together.received()
    }

    /// One turn. Err: the room can't go on, and why. Ok(false): empty long enough to go.
    pub fn turn(&mut self) -> Result<bool, String> {
        self.e.tick(&mut self.s, Instant::now());
        if !self.s.together.error.is_empty() {
            return Err(std::mem::take(&mut self.s.together.error));
        }
        if let Some((_, k)) = self.e.together.kept.take() {
            self.write(&k)?;
        }
        let Some(info) = self.s.together.info.clone() else {
            return Ok(true);
        };
        if !self.ready && self.s.together.synced {
            self.ready = true;
            // (a new room is on disk before anyone's told it's ready: whoever hosted the
            // session may leave it now)
            self.keep_now()?;
            say(json!({"ready": {"invite": info.invite, "id": info.me.id}}));
        }
        if !self.ready {
            return Ok(true);
        }
        let here: Vec<String> = info
            .members
            .iter()
            .filter(|m| m.id != info.me.id)
            .map(|m| m.name.clone())
            .collect();
        if here != self.here {
            say(json!({"here": here}));
            // (who's here and how to reach them, at once: if the room is cut short they may
            // carry on without it, and it goes back to them)
            let at: Vec<_> = info
                .members
                .iter()
                .filter(|m| m.id != info.me.id)
                .map(|m| &m.addr)
                .collect();
            if let Ok(b) = serde_json::to_vec(&at)
                && let Err(e) = write_whole(&self.dir.join("here.json"), &b)
            {
                eprintln!("krayumi: here.json: {e}");
            }
            if here.is_empty() {
                self.last_left()?;
            } else if self.here.is_empty() {
                self.rec = Some(Recorder::new(&self.dir));
                self.shot_at = 0;
            }
            self.here = here;
        }
        if self.here.is_empty() {
            return Ok(self.empty_since.elapsed() < Duration::from_secs(self.ask.idle.max(1)));
        }
        let got = self.received();
        if let Some(rec) = &mut self.rec {
            for n in &self.here {
                rec.met(n);
            }
            if got != self.shot_at && rec.due() {
                self.shot_at = got;
                crate::shell::engine::together::follow(&mut self.e, &mut self.s);
                self.e.painter.flush();
                let (w, h) = (self.e.painter.width(), self.e.painter.height());
                if let Err(e) = rec.shot(w, h, self.e.painter.rgba()) {
                    // (no recording rather than no room)
                    eprintln!("krayumi: recording: {e}");
                    self.rec = None;
                }
            }
        }
        if self.keeping.is_none() && got != self.kept_at.0 && self.kept_at.1.elapsed() >= KEEP_EVERY
        {
            self.keeping = Some(got);
            self.asks += 1;
            self.e.together.send(net::Cmd::Keep(self.asks));
        }
        Ok(true)
    }

    /// The last person left: everything on disk.
    fn last_left(&mut self) -> Result<(), String> {
        self.empty_since = Instant::now();
        self.keep_now()?;
        if let Some(r) = self.rec.take()
            && let Err(e) = r.finish()
        {
            eprintln!("krayumi: recording: {e}");
        }
        Ok(())
    }

    fn write(&mut self, k: &Kept) -> Result<(), String> {
        let n = write_kept(&self.dir, k).map_err(|e| format!("Couldn't keep the room: {e}"))?;
        self.kept_at = (
            self.keeping.take().unwrap_or_else(|| self.received()),
            Instant::now(),
        );
        if let Some(r) = &mut self.rec {
            let _ = r.write();
        }
        say(json!({"kept": n}));
        Ok(())
    }

    /// The project on disk, waited for.
    pub fn keep_now(&mut self) -> Result<(), String> {
        self.keeping = Some(self.received());
        self.asks += 1;
        self.e.together.send(net::Cmd::Keep(self.asks));
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            self.e.tick(&mut self.s, Instant::now());
            // (one asked for before may come first: not everything's in it)
            if let Some((n, k)) = self.e.together.kept.take()
                && n == self.asks
            {
                return self.write(&k);
            }
            if !self.e.together.live() {
                return Err("The session ended before the room was kept.".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("The room took too long to keep.".into())
    }

    /// Stops: kept, the recording finished, the session left.
    pub fn close(mut self) -> Result<(), String> {
        let r = if self.ready && !self.here.is_empty() {
            self.last_left()
        } else {
            Ok(())
        };
        crate::shell::engine::together::leave(&mut self.e, &mut self.s, None);
        r
    }
}

/// `krayumi --room <folder>`.
pub fn run(dir: &Path) -> Result<(), String> {
    let mut room = Room::open(dir).inspect_err(|e| say(json!({"failed": e})))?;
    // (its input closed: the website stopped, or asks it to)
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let on = stop.clone();
    std::thread::spawn(move || {
        let mut line = String::new();
        let mut i = std::io::stdin().lock();
        while matches!(i.read_line(&mut line), Ok(n) if n > 0) {
            line.clear();
        }
        on.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    loop {
        match room.turn() {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                say(json!({"failed": e}));
                let _ = room.close();
                return Err(e);
            }
        }
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        // (edits go between people on the session's own thread, at once: this only keeps up
        // the room's copy; empty, it hardly wakes)
        std::thread::sleep(if room.ready && room.here.is_empty() {
            Duration::from_millis(60)
        } else {
            Duration::from_millis(4)
        });
    }
    room.close()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = crate::paths::test_root().join("room").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A copy that isn't whole never takes the place of one that is, and isn't opened.
    #[test]
    fn only_a_whole_project_is_kept() {
        let d = dir("whole");
        assert_eq!(read_kept(&d), Ok(None), "none yet");
        let good = Kept {
            code: "pp1-x".into(),
            here: Vec::new(),
            messages: vec![json!({"k": "snap.begin"}), json!({"k": "snap.end"})],
        };
        write_kept(&d, &good).unwrap();
        for bad in [vec![], vec![json!({"k": "snap.begin"})]] {
            let k = Kept {
                messages: bad,
                ..good.clone()
            };
            assert!(write_kept(&d, &k).is_err());
        }
        assert_eq!(read_kept(&d), Ok(Some(good)));
        std::fs::write(d.join("project.zip"), b"torn").unwrap();
        assert!(read_kept(&d).is_err(), "said, never taken for none");
    }

    /// A long recording keeps within its limit: every other picture goes, in order.
    #[test]
    fn a_long_recording_thins_out() {
        let d = dir("thin");
        let mut r = Recorder::new(&d);
        for i in 0..SHOTS_MAX + 1 {
            let v = (i / 4) as u8;
            r.shot(2, 2, &[v, v, v, 255].repeat(4)).unwrap();
        }
        assert_eq!(r.r.frames, SHOTS_MAX / 2 + 1);
        assert_eq!(r.every, SHOT_EVERY * 2);
        let n = std::fs::read_dir(&r.dir).unwrap().count();
        assert_eq!(n, r.r.frames);
        let grey = |n: usize| image::open(r.file(n)).unwrap().to_rgb8().get_pixel(0, 0)[0];
        assert!(grey(1) < grey(200) && grey(200) < grey(r.r.frames));
    }
}
