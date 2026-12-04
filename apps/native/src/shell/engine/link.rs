//! Linked pictures in the app (File › Place linked picture…): a picture placed in the
//! middle of the canvas on a new layer, kept linked to its file. Every couple of seconds the
//! files are looked at; one changed on disk is read again (off the window's thread) and
//! drawn in the same place, fitted to the same box. Its description (`LayerProps::link`) is
//! `{"path", "modified" (ms), "x", "y", "w", "h"}`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{Value, json};

use super::Engine;
use super::files::listing::Pending;
use crate::state::State;

/// How often the linked files are looked at.
const EVERY: Duration = Duration::from_secs(2);
/// File › Place linked picture…
pub const PLACE: &str = "Place linked picture…";

/// A link: the file, when it was last changed as read, and the box its picture is in.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub path: PathBuf,
    pub modified: u64,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Link {
    pub fn spec(&self) -> String {
        json!({
            "path": self.path.to_string_lossy(),
            "modified": self.modified,
            "x": self.x, "y": self.y, "w": self.w, "h": self.h,
        })
        .to_string()
    }

    pub fn parse(spec: &str) -> Option<Link> {
        let v: Value = serde_json::from_str(spec).ok()?;
        let int = |k: &str| v.get(k).and_then(Value::as_i64);
        Some(Link {
            path: PathBuf::from(v.get("path")?.as_str()?),
            modified: v.get("modified").and_then(Value::as_u64).unwrap_or(0),
            x: int("x")? as i32,
            y: int("y")? as i32,
            w: u32::try_from(int("w")?).ok().filter(|w| *w > 0)?,
            h: u32::try_from(int("h")?).ok().filter(|h| *h > 0)?,
        })
    }
}

/// When a file last changed (ms since 1970; None: not there).
pub fn modified(path: &Path) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// A picture read for a link: straight RGBA8, fitted inside `w`×`h` (its own size if it
/// fits), and when its file changed.
type Read = Result<(u32, u32, Vec<u8>, u64), String>;

fn read(path: &Path, w: u32, h: u32) -> Read {
    let when = modified(path).ok_or_else(|| "the file is gone".to_string())?;
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let img = if img.width() > w || img.height() > h {
        img.resize(w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw(), when))
}

/// What's being read: a new placing, or a layer's file again.
pub enum Reading {
    Place(PathBuf, Pending<Read>),
    Again(u32, Link, Pending<Read>),
}

/// The links' own state (in the engine).
#[derive(Default)]
pub struct Links {
    pub reading: Option<Reading>,
    looked: Option<Instant>,
    /// files said to be missing (said once)
    missing: Vec<PathBuf>,
}

/// Place the picture at `path` as a new linked layer (read off the window's thread).
pub fn place(e: &mut Engine, path: PathBuf) {
    let (w, h) = (e.painter.width(), e.painter.height());
    let p = path.clone();
    e.links.reading = Some(Reading::Place(path, Pending::start(move || read(&p, w, h))));
}

/// Each tick: a reading done is drawn; every couple of seconds the linked files are looked
/// at, and the first one changed is read again. Whether the picture may have changed.
pub fn tick(e: &mut Engine, s: &mut State, now: Instant) -> bool {
    if let Some(r) = e.links.reading.take() {
        match r {
            Reading::Place(path, p) => match p.take() {
                None => e.links.reading = Some(Reading::Place(path, p)),
                Some(Err(err)) => s.project.note = format!("Couldn’t place that picture: {err}"),
                Some(Ok((w, h, rgba, when))) => {
                    let (cw, ch) = (e.painter.width() as i32, e.painter.height() as i32);
                    let link = Link {
                        path: path.clone(),
                        modified: when,
                        x: (cw - w as i32) / 2,
                        y: (ch - h as i32) / 2,
                        w,
                        h,
                    };
                    let name = path
                        .file_stem()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    let id = e.painter.add_linked_picture(
                        &name,
                        &link.spec(),
                        link.x,
                        link.y,
                        w,
                        h,
                        &rgba,
                    );
                    if id == 0 {
                        s.project.note = "No more layers can be added.".into();
                    } else {
                        super::tools::colour::activate(e, s, id);
                        super::frames::adopt(e, s, id);
                        s.project.note = format!("{name}: linked to its file");
                    }
                    return true;
                }
            },
            Reading::Again(id, link, p) => match p.take() {
                None => e.links.reading = Some(Reading::Again(id, link, p)),
                Some(Err(_)) => {}
                Some(Ok((w, h, rgba, when))) => {
                    // (in the middle of its box)
                    let x = link.x + (link.w as i32 - w as i32) / 2;
                    let y = link.y + (link.h as i32 - h as i32) / 2;
                    let next = Link {
                        modified: when,
                        ..link
                    };
                    if e.painter.link_redraw(id, &next.spec(), x, y, w, h, &rgba) {
                        e.frames.mark_changed(e.painter.layer_drawing(id));
                        s.project.unsaved = true;
                        return true;
                    }
                }
            },
        }
        return false;
    }
    if e.links.looked.is_some_and(|t| now < t + EVERY) {
        return false;
    }
    e.links.looked = Some(now);
    let links: Vec<(u32, Link)> = e
        .painter
        .layers()
        .iter()
        .filter_map(|l| Some((l.id, Link::parse(&l.props.link)?)))
        .collect();
    for (id, link) in links {
        match modified(&link.path) {
            None => {
                if !e.links.missing.contains(&link.path) {
                    s.project.note = format!(
                        "A linked picture’s file is missing: {}",
                        link.path.display()
                    );
                    e.links.missing.push(link.path.clone());
                }
            }
            Some(t) if t != link.modified => {
                e.links.missing.retain(|p| *p != link.path);
                let (p, w, h) = (link.path.clone(), link.w, link.h);
                e.links.reading = Some(Reading::Again(
                    id,
                    link,
                    Pending::start(move || read(&p, w, h)),
                ));
                return false;
            }
            Some(_) => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_goes_through_its_description() {
        let l = Link {
            path: "/tmp/sky.png".into(),
            modified: 1_700_000_000_123,
            x: -10,
            y: 20,
            w: 300,
            h: 200,
        };
        assert_eq!(Link::parse(&l.spec()), Some(l));
        assert!(Link::parse("{}").is_none());
        assert!(Link::parse(r#"{"path":"a","x":0,"y":0,"w":0,"h":5}"#).is_none());
    }
}
