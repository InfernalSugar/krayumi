//! Artboards (Photoshop's): several pictures in one project, each a named part of the
//! canvas (a character sheet's front, side and back views). New artboard puts one beside
//! the last (the canvas grows to hold it, one undo step); one can be made from the
//! selection; Show fits the view to it; Export saves each as its own PNG. They're kept
//! with the project (`extra.artboards`) and follow the drawing when the canvas size
//! changes.

use serde_json::{Value, json};

use super::Engine;
use super::canvas_size::{Plan, most};
use crate::state::State;

/// Most artboards a project keeps.
pub const MAX: usize = 32;
/// Room between an artboard and the next one added beside it (px).
pub const GAP: i32 = 64;
/// The actions (`… <index>`).
pub const ADD: &str = "Artboards: add";
pub const FROM_SELECTION: &str = "Artboards: from selection";
pub const DELETE: &str = "Artboards: delete ";
pub const SHOW: &str = "Artboards: show ";

/// An artboard: its name and where it is on the canvas (px).
#[derive(Debug, Clone, PartialEq)]
pub struct Artboard {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Artboard {
    /// Its part of a `cw` × `ch` canvas (x, y, w, h), or None when none of it is on it.
    pub fn on_canvas(&self, cw: u32, ch: u32) -> Option<(u32, u32, u32, u32)> {
        let x0 = self.x.max(0);
        let y0 = self.y.max(0);
        let x1 = (self.x + self.w as i32).min(cw as i32);
        let y1 = (self.y + self.h as i32).min(ch as i32);
        (x1 > x0 && y1 > y0).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
    }
}

/// A name not yet used: "Artboard <n>".
fn free_name(list: &[Artboard]) -> String {
    (1..)
        .map(|n| format!("Artboard {n}"))
        .find(|n| !list.iter().any(|a| &a.name == n))
        .unwrap_or_default()
}

/// The artboards' actions. Whether `name` was one.
pub fn act(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == ADD {
        add(e, s);
    } else if name == FROM_SELECTION {
        match super::canvas_size::selection_box(e, s) {
            Some((x, y, w, h)) if s.artboards.len() < MAX => {
                let n = free_name(&s.artboards);
                s.artboards.push(Artboard {
                    name: n.clone(),
                    x,
                    y,
                    w,
                    h,
                });
                s.project.unsaved = true;
                s.project.note = format!("{n}: {w} × {h}");
            }
            Some(_) => s.project.note = format!("A project keeps at most {MAX} artboards."),
            None => s.project.note = "Select something first.".into(),
        }
    } else if let Some(i) = name
        .strip_prefix(DELETE)
        .and_then(|i| i.parse::<usize>().ok())
    {
        if i < s.artboards.len() {
            s.artboards.remove(i);
            s.project.unsaved = true;
        }
    } else {
        return false;
    }
    true
}

/// New artboard: the first is the whole canvas; the next goes beside the rightmost, the
/// size of the last, and the canvas grows to hold it (one undo step).
fn add(e: &mut Engine, s: &mut State) {
    if s.artboards.len() >= MAX {
        s.project.note = format!("A project keeps at most {MAX} artboards.");
        return;
    }
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let n = free_name(&s.artboards);
    let Some(last) = s.artboards.last().cloned() else {
        s.artboards.push(Artboard {
            name: n.clone(),
            x: 0,
            y: 0,
            w: cw,
            h: ch,
        });
        s.project.unsaved = true;
        s.project.note = format!("{n}: the whole canvas. New artboard again adds one beside it.");
        return;
    };
    let right = s
        .artboards
        .iter()
        .map(|a| a.x + a.w as i32)
        .max()
        .unwrap_or(0);
    let top = s.artboards.iter().map(|a| a.y).min().unwrap_or(0).max(0);
    let b = Artboard {
        name: n.clone(),
        x: right + GAP,
        y: top,
        w: last.w,
        h: last.h,
    };
    let need = (
        (b.x + b.w as i32).max(cw as i32),
        (b.y + b.h as i32).max(ch as i32),
    );
    if need.0 > most() as i32 || need.1 > most() as i32 {
        s.project.note = format!("No room: the canvas can be at most {} px across.", most());
        return;
    }
    let need = (need.0 as u32, need.1 as u32);
    if need != (cw, ch) {
        let plan = Plan {
            from: (cw, ch),
            to: need,
            scale: false,
            dx: 0,
            dy: 0,
            map: None,
        };
        if let Err(why) = super::canvas_size::apply(e, s, &plan) {
            s.project.note = format!("Couldn't make room for an artboard: {why}");
            return;
        }
    }
    s.artboards.push(b);
    s.project.unsaved = true;
    s.project.note = format!("{n} added beside the others.");
}

/// The artboards after the canvas changed as `p` plans: they stay on the drawing.
pub fn moved(list: &[Artboard], p: &Plan) -> Vec<Artboard> {
    let (kx, ky) = if p.scale {
        (
            p.to.0 as f32 / p.from.0.max(1) as f32,
            p.to.1 as f32 / p.from.1.max(1) as f32,
        )
    } else {
        (1.0, 1.0)
    };
    // (a turned or mirrored canvas: each board where its corners went, upright)
    if p.map.is_some() {
        return list
            .iter()
            .map(|a| {
                let c = [
                    (a.x as f64, a.y as f64),
                    ((a.x + a.w as i32) as f64, a.y as f64),
                    (a.x as f64, (a.y + a.h as i32) as f64),
                    ((a.x + a.w as i32) as f64, (a.y + a.h as i32) as f64),
                ]
                .map(|(x, y)| p.point(x, y));
                let x0 = c.iter().map(|q| q.0).fold(f64::MAX, f64::min);
                let y0 = c.iter().map(|q| q.1).fold(f64::MAX, f64::min);
                let x1 = c.iter().map(|q| q.0).fold(f64::MIN, f64::max);
                let y1 = c.iter().map(|q| q.1).fold(f64::MIN, f64::max);
                Artboard {
                    name: a.name.clone(),
                    x: x0.round() as i32,
                    y: y0.round() as i32,
                    w: ((x1 - x0).round() as u32).max(1),
                    h: ((y1 - y0).round() as u32).max(1),
                }
            })
            .collect();
    }
    list.iter()
        .map(|a| Artboard {
            name: a.name.clone(),
            x: (a.x as f32 * kx).round() as i32 + p.dx,
            y: (a.y as f32 * ky).round() as i32 + p.dy,
            w: ((a.w as f32 * kx).round() as u32).max(1),
            h: ((a.h as f32 * ky).round() as u32).max(1),
        })
        .collect()
}

/// The artboards as the file keeps them (`extra.artboards`).
pub fn to_json(list: &[Artboard]) -> Value {
    Value::Array(
        list.iter()
            .map(|a| json!({ "name": a.name, "x": a.x, "y": a.y, "w": a.w, "h": a.h }))
            .collect(),
    )
}

/// The artboards read from the file; damaged ones are left out.
pub fn from_json(v: Option<&Value>) -> Vec<Artboard> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|a| {
            let side = |k: &str| {
                a.get(k)?
                    .as_u64()
                    .filter(|&n| (1..=most() as u64).contains(&n))
                    .map(|n| n as u32)
            };
            let at = |k: &str| {
                a.get(k)?
                    .as_i64()
                    .filter(|n| n.abs() <= 4 * most() as i64)
                    .map(|n| n as i32)
            };
            Some(Artboard {
                name: a.get("name")?.as_str()?.chars().take(60).collect(),
                x: at("x")?,
                y: at("y")?,
                w: side("w")?,
                h: side("h")?,
            })
        })
        .take(MAX)
        .collect()
}

/// File name for an artboard's PNG beside `first` (the name asked for): "<stem> <name>.png",
/// with characters a file name can't hold left out.
pub fn file_for(first: &std::path::Path, name: &str) -> std::path::PathBuf {
    let stem = first.file_stem().map_or_else(
        || "Artboards".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    let clean: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    first.with_file_name(format!("{stem} {}.png", clean.trim()))
}

/// Saves every artboard as its own PNG (the picture as it shows, cut to the artboard),
/// named from `first`. Returns how many were saved, or why not.
pub fn export(e: &Engine, s: &State, first: &std::path::Path) -> Result<usize, String> {
    let (cw, ch) = (e.painter.width(), e.painter.height());
    let all = e.painter.render_frame(&[], 1, &[]);
    if all.len() != (cw * ch * 4) as usize {
        return Err("the picture couldn’t be made".into());
    }
    let mut n = 0;
    for a in &s.artboards {
        let Some((x, y, w, h)) = a.on_canvas(cw, ch) else {
            continue;
        };
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let i = ((row * cw + x) * 4) as usize;
            out.extend_from_slice(&all[i..i + (w * 4) as usize]);
        }
        image::save_buffer(
            file_for(first, &a.name),
            &out,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artboards_go_through_the_file_and_follow_the_canvas() {
        let list = vec![
            Artboard {
                name: "Front".into(),
                x: 0,
                y: 0,
                w: 100,
                h: 200,
            },
            Artboard {
                name: "Side".into(),
                x: 164,
                y: 0,
                w: 100,
                h: 200,
            },
        ];
        assert_eq!(from_json(Some(&to_json(&list))), list);
        let damaged = json!([{ "name": "x", "x": 0, "y": 0, "w": 0, "h": 5 }, { "name": 3 }]);
        assert!(from_json(Some(&damaged)).is_empty());
        let p = Plan {
            from: (264, 200),
            to: (528, 400),
            scale: true,
            dx: 0,
            dy: 0,
            map: None,
        };
        let m = moved(&list, &p);
        assert_eq!((m[1].x, m[1].w, m[1].h), (328, 200, 400));
        let p = Plan {
            from: (264, 200),
            to: (300, 200),
            scale: false,
            dx: 36,
            dy: 0,
            map: None,
        };
        assert_eq!(moved(&list, &p)[0].x, 36);
        assert_eq!(list[1].on_canvas(200, 100), Some((164, 0, 36, 100)));
        assert_eq!(list[1].on_canvas(150, 100), None);
        let f = file_for(std::path::Path::new("/tmp/Sheet.png"), "Back/top");
        assert_eq!(f, std::path::PathBuf::from("/tmp/Sheet Back-top.png"));
    }
}
