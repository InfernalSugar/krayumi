//! Reference pictures while drawing together: everyone has everyone's.
//!
//! - Each app **lists** what it has (`refs`: names, not pictures), when that changes and
//!   when someone comes or goes.
//! - Who lacks one **asks** its lister for it (`refs.want`); it comes in pieces
//!   (`refs.part`), behind the drawing's own changes ([`super::flow`]), made smaller first
//!   when it's big ([`SIDE`]): it's to look at, and the lister keeps the original.
//! - **Removing** one you added removes it for everyone; one of someone else's, only here.
//! - One that comes never changes which picture this person is looking at.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};

use super::net::Cmd;
use crate::shell::engine::Engine;
use crate::shell::refs::{MAX_COUNT, RefPic, RefView, read};
use crate::state::State;

/// The most a picture goes as it is; a bigger one goes at most this many pixels a side.
const AS_IT_IS: usize = 200 << 10;
const SIDE: u32 = 1600;
/// The most bytes one that comes may have, and a piece carries.
const MOST: usize = 12 << 20;
const PART: usize = 6 << 10;

/// Practice's own passing pictures: not shared.
fn passing(p: &RefPic) -> bool {
    p.name.starts_with("Gesture pose ")
}

/// `<16 hex digits>.<extension>`: a reference's file as this app names them (it becomes a
/// file's name in the project: nothing else is taken).
fn is_file(f: &str) -> bool {
    f.split_once('.').is_some_and(|(h, x)| {
        h.len() == 16
            && h.bytes().all(|b| b.is_ascii_hexdigit())
            && (1..=5).contains(&x.len())
            && x.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// Whether a direct message is about references.
pub fn is_one(v: &Value) -> bool {
    matches!(
        v.get("k").and_then(Value::as_str),
        Some("refs" | "refs.want" | "refs.part")
    )
}

/// The picture as it goes: itself, or smaller.
fn smaller(px: &[u8]) -> Option<Vec<u8>> {
    if px.len() <= AS_IT_IS {
        return None;
    }
    let img = crate::shell::engine::paint3d::mesh::picture(px, 20_000)?;
    let img = if img.width().max(img.height()) > SIDE {
        img.resize(SIDE, SIDE, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let mut out = std::io::Cursor::new(Vec::new());
    // (one with see-through parts keeps them)
    if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255) {
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    } else {
        let to = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        img.to_rgb8().write_with_encoder(to).ok()?;
    }
    let out = out.into_inner();
    (out.len() < px.len()).then_some(out)
}

/// The messages that carry a picture.
pub fn parts(file: &str, px: Arc<Vec<u8>>) -> Vec<Value> {
    let small = smaller(&px);
    let px: &[u8] = small.as_deref().unwrap_or(&px);
    let n = px.len().div_ceil(PART);
    px.chunks(PART)
        .enumerate()
        .map(|(i, c)| json!({"k": "refs.part", "f": file, "i": i, "of": n, "d": B64.encode(c)}))
        .collect()
}

/// One on its way here: who sends it, and who added it.
struct Coming {
    from: String,
    owner: String,
    name: String,
    px: Vec<u8>,
    next: u64,
}

#[derive(Default)]
pub struct Sharing {
    /// the list as last sent (none: send it at the next tick)
    sent: Option<String>,
    /// the files here at the last tick (none: not looked yet)
    had: Option<Vec<String>>,
    /// whose each one that came is
    from: HashMap<String, String>,
    /// removed here: for everyone (this person's own), or only here
    gone: HashSet<String>,
    declined: HashSet<String>,
    /// removed by whoever added them: not taken from others who still list them
    taken_back: HashSet<String>,
    /// lists that came while joining: read once the project's here
    early: HashMap<String, Value>,
    coming: HashMap<String, Coming>,
}

impl Sharing {
    /// Everyone gets the list again (someone came, or went).
    pub fn again(&mut self) {
        self.sent = None;
    }

    /// A list that came before the project did.
    pub fn keep_for_later(&mut self, from: String, v: Value) {
        if v.get("k").and_then(Value::as_str) == Some("refs") && self.early.len() < 64 {
            self.early.insert(from, v);
        }
    }

    /// `id` left: what they were sending is asked for from whoever else has it.
    pub fn left(&mut self, id: &str) {
        self.coming.retain(|_, c| c.from != id);
        self.sent = None;
    }
}

/// What changed here goes to the others.
pub fn tick(e: &mut Engine, s: &mut State) {
    for (from, v) in std::mem::take(&mut e.together.refs.early) {
        take_list(e, s, &from, &v);
    }
    let me = e.together.me.clone();
    let r = &mut e.together.refs;
    let pics = &s.tooling.refs.pics;
    let now: Vec<String> = pics.iter().map(|p| p.file.clone()).collect();
    if r.had.as_ref() == Some(&now) && r.sent.is_some() {
        return;
    }
    for f in r.had.replace(now.clone()).unwrap_or_default() {
        if !now.contains(&f) {
            if r.from.remove(&f).is_some() {
                r.declined.insert(f);
            } else {
                r.gone.insert(f);
            }
        }
    }
    for f in &now {
        r.gone.remove(f);
        r.declined.remove(f);
    }
    let mut gone: Vec<&String> = r.gone.iter().collect();
    gone.sort();
    let list: Vec<Value> = pics
        .iter()
        .filter(|p| !passing(p) && is_file(&p.file))
        .map(|p| {
            let owner = r.from.get(&p.file).unwrap_or(&me);
            json!({"f": p.file, "n": p.name, "o": owner})
        })
        .collect();
    let nothing = list.is_empty() && gone.is_empty();
    let v = json!({"k": "refs", "list": list, "gone": gone});
    let text = v.to_string();
    if r.sent.as_ref() == Some(&text) {
        return;
    }
    let first = r.sent.replace(text).is_none();
    if !(nothing && first) {
        e.together.send(Cmd::Refs(None, v));
    }
}

/// A message about references. Whether what shows changed.
pub fn take(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
    match text("k") {
        "refs" => take_list(e, s, from, v),
        "refs.want" => {
            let f = text("f");
            if let Some(p) = s.tooling.refs.pics.iter().find(|p| p.file == f)
                && !passing(p)
            {
                e.together.send(Cmd::RefPicture(
                    from.into(),
                    p.file.clone(),
                    p.bytes.clone(),
                ));
            }
            false
        }
        _ => take_part(e, s, from, v),
    }
}

fn take_list(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let empty = Vec::new();
    let arr = |k: &str| v.get(k).and_then(Value::as_array).unwrap_or(&empty);
    let mut changed = false;
    // (theirs only: no one removes another's)
    for f in arr("gone").iter().take(10_000).filter_map(Value::as_str) {
        let r = &mut e.together.refs;
        r.coming.retain(|k, c| k != f || c.from != from);
        if r.from.get(f).is_some_and(|x| x == from) {
            r.from.remove(f);
            r.taken_back.insert(f.into());
            if let Some(had) = &mut r.had {
                had.retain(|x| x != f);
            }
            changed |= remove(s, f);
        }
    }
    for x in arr("list").iter().take(MAX_COUNT) {
        let get = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("");
        let f = get("f");
        let owner = Some(get("o")).filter(|o| !o.is_empty()).unwrap_or(from);
        let r = &mut e.together.refs;
        // (whoever took it back has it again)
        if owner == from {
            r.taken_back.remove(f);
        }
        if !is_file(f)
            || r.gone.contains(f)
            || r.declined.contains(f)
            || r.taken_back.contains(f)
            || owner == e.together.me
            || r.coming.contains_key(f)
            || s.tooling.refs.pics.iter().any(|p| p.file == f)
            || s.tooling.refs.pics.len() + r.coming.len() >= MAX_COUNT
        {
            continue;
        }
        r.coming.insert(
            f.into(),
            Coming {
                from: from.into(),
                owner: owner.into(),
                name: get("n")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect(),
                px: Vec::new(),
                next: 0,
            },
        );
        e.together.send(Cmd::Refs(
            Some(from.into()),
            json!({"k": "refs.want", "f": f}),
        ));
    }
    changed
}

fn take_part(e: &mut Engine, s: &mut State, from: &str, v: &Value) -> bool {
    let f = v.get("f").and_then(Value::as_str).unwrap_or("");
    let num = |k: &str| v.get(k).and_then(Value::as_u64);
    let r = &mut e.together.refs;
    // (only one asked for, from who was asked, in order)
    let Some(c) = r.coming.get_mut(f).filter(|c| c.from == from) else {
        return false;
    };
    let piece = v
        .get("d")
        .and_then(Value::as_str)
        .filter(|d| d.len() <= PART * 2)
        .and_then(|d| B64.decode(d).ok());
    let ok = num("i") == Some(c.next) && piece.is_some();
    c.px.extend(piece.unwrap_or_default());
    c.next += 1;
    if !ok || c.px.len() > MOST {
        r.coming.remove(f);
        r.declined.insert(f.into());
        return false;
    }
    if num("of").is_none_or(|n| c.next < n) {
        return false;
    }
    let Some(c) = r.coming.remove(f) else {
        return false;
    };
    let Some(p) = read(&c.name, Some(f), c.px) else {
        r.declined.insert(f.into());
        return false;
    };
    let refs = &mut s.tooling.refs;
    if refs.pics.len() >= MAX_COUNT || refs.pics.iter().any(|p| p.file == f) {
        return false;
    }
    refs.pics.push(p);
    let who = s.together.member_name(&c.owner);
    r.from.insert(f.into(), c.owner);
    s.project.unsaved = true;
    let how = if s.settings.reference.shown {
        ""
    } else {
        " Alt+R shows it."
    };
    s.together
        .say(&format!("{who} shared a reference picture.{how}"));
    true
}

/// One taken away; the others show as they did.
fn remove(s: &mut State, file: &str) -> bool {
    let refs = &mut s.tooling.refs;
    let Some(i) = refs.pics.iter().position(|p| p.file == file) else {
        return false;
    };
    refs.pics.remove(i);
    if i < refs.at {
        refs.at -= 1;
    } else if i == refs.at {
        refs.at = refs.at.min(refs.pics.len().saturating_sub(1));
        refs.view = RefView::default();
        refs.shown = None;
        refs.mirror = None;
    }
    s.project.unsaved = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, see_through: bool) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let n = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) as u8;
            image::Rgba([n, n.wrapping_mul(3), 90, if see_through { n } else { 255 }])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_big_picture_goes_smaller_a_small_one_as_it_is() {
        let small = png(40, 30, false);
        let p = parts("0123456789abcdef.png", Arc::new(small.clone()));
        assert_eq!(p.len(), 1);
        assert_eq!(B64.decode(p[0]["d"].as_str().unwrap()).unwrap(), small);
        let big = png(2400, 1200, false);
        assert!(big.len() > AS_IT_IS);
        let sent = smaller(&big).unwrap();
        assert!(sent.len() < big.len());
        let img = image::load_from_memory(&sent).unwrap();
        assert_eq!((img.width(), img.height()), (1600, 800));
        // see-through parts stay
        let img = image::load_from_memory(&smaller(&png(2400, 1200, true)).unwrap()).unwrap();
        assert!(img.color().has_alpha());
    }

    #[test]
    fn only_this_apps_kind_of_file_name_is_taken() {
        assert!(is_file("0123456789abcdef.png"));
        for bad in [
            "../../x.png",
            "0123456789abcdef.",
            "0123456789abcdef.p/g",
            "a.png",
            "",
        ] {
            assert!(!is_file(bad), "{bad}");
        }
    }
}
