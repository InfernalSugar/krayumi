//! Titles that animate (S23-T18): a text layer used in a film, coming in letter by letter
//! (typed on, or each letter fading up), word by word or all at once, held, then going out
//! (fading, or sliding off any side).
//!
//! The way in is laid on the text layer's timeline as drawings: one for each step of the
//! letters showing, the text whole after it. So it plays, scrubs and exports exactly as
//! drawn, with nothing worked out again while playing. The way out is two motion keys on
//! the layer (opacity, or where it is), which can be moved, eased and given a curve like any
//! other. The layer stays a text layer: change its text, font or colour and its title is laid
//! out again (in the same undo step). Every frame is drawn the same way (each letter's
//! opacity through the typesetter), so the text doesn't jump when it's whole.
//!
//! The fonts a text uses are kept in the project when it's saved (imported ones always did;
//! installed ones now too), so a title opens the same on a computer without them.
//!
//! Titles are the open cut's (laid out when it's open), kept with the project in
//! `extra.titles` by the file's layer ids, and re-timed with the rest when the frame rate
//! changes keeping the timing.

use super::Engine;
use super::frames::{self, Mark};
use super::tools::text;
use crate::state::State;

/// "Title: …" actions.
pub const PREFIX: &str = "Title: ";
/// Opens the card for the active text layer (its menu).
pub const OPEN: &str = "Animate title…";
pub const CLOSE: &str = "Title: close";
/// Lays the card's title out on its layer (one undo step).
pub const APPLY: &str = "Title: apply";

/// How it comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum In {
    None,
    /// each letter appears, one after another
    TypeOn,
    /// each letter fades up, one after another
    #[default]
    LetterFade,
    /// each word fades up
    WordFade,
    /// the whole text fades up
    Fade,
}

/// How it goes out (motion keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Out {
    #[default]
    None,
    Fade,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
}

pub const INS: [(In, &str, &str); 5] = [
    (In::None, "none", "None"),
    (In::TypeOn, "type-on", "Type on"),
    (In::LetterFade, "letter-fade", "Letters fade"),
    (In::WordFade, "word-fade", "Words fade"),
    (In::Fade, "fade", "Fade"),
];

pub const OUTS: [(Out, &str, &str); 6] = [
    (Out::None, "none", "None"),
    (Out::Fade, "fade", "Fade"),
    (Out::SlideLeft, "slide-left", "Slide ←"),
    (Out::SlideRight, "slide-right", "Slide →"),
    (Out::SlideUp, "slide-up", "Slide ↑"),
    (Out::SlideDown, "slide-down", "Slide ↓"),
];

/// The presets: (id, name, its settings).
pub const PRESETS: [(&str, &str); 3] = [
    ("title-card", "Title card"),
    ("credits", "Credits"),
    ("sign", "Sign"),
];

/// The longest any of its frame counts may be.
pub const MOST: u32 = 600;

/// A title on a text layer in a cut.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleAnim {
    /// the text layer (the painter's id)
    pub layer: u32,
    /// the cut it's in (scene id, cut id)
    pub cut: (u32, u32),
    /// the frame it starts coming in on (0-based)
    pub start: u32,
    pub enter: In,
    /// frames from one letter (or word) to the next
    pub per: u32,
    /// frames a letter's (word's, the whole's) fade takes
    pub fade: u32,
    /// frames it's held whole
    pub hold: u32,
    pub exit: Out,
    pub out_len: u32,
    /// the text as laid out (the layer's text, as kept): another means lay it out again
    pub text: String,
}

impl TitleAnim {
    pub fn new(layer: u32, cut: (u32, u32)) -> TitleAnim {
        let mut t = TitleAnim {
            layer,
            cut,
            start: 0,
            enter: In::LetterFade,
            per: 2,
            fade: 6,
            hold: 24,
            exit: Out::SlideLeft,
            out_len: 12,
            text: String::new(),
        };
        t.preset("title-card");
        t
    }

    /// Its settings from a preset ([`PRESETS`]).
    pub fn preset(&mut self, id: &str) {
        let (enter, per, fade, hold, exit, out_len) = match id {
            "credits" => (In::Fade, 1, 12, 48, Out::Fade, 12),
            "sign" => (In::TypeOn, 2, 1, 36, Out::None, 0),
            _ => (In::LetterFade, 2, 6, 24, Out::SlideLeft, 12),
        };
        (
            self.enter,
            self.per,
            self.fade,
            self.hold,
            self.exit,
            self.out_len,
        ) = (enter, per, fade, hold, exit, out_len);
    }

    /// How many frames coming in takes, for a text.
    pub fn in_len(&self, text: &str) -> u32 {
        let steps = match self.enter {
            In::None => return 0,
            In::Fade => return self.fade.max(1),
            In::TypeOn | In::LetterFade => letters(text),
            In::WordFade => words(text),
        };
        let fade = if self.enter == In::TypeOn {
            1
        } else {
            self.fade.max(1)
        };
        steps.saturating_sub(1) * self.per.max(1) + fade
    }

    /// The frame going out starts on, and the first frame after it.
    pub fn out_span(&self, text: &str) -> (u32, u32) {
        let o = self.start + self.in_len(text) + self.hold;
        (
            o,
            o + if self.exit == Out::None {
                0
            } else {
                self.out_len.max(1)
            },
        )
    }

    /// Frames from its first frame to the end of going out.
    pub fn total(&self, text: &str) -> u32 {
        self.out_span(text).1
    }

    /// Each letter's opacity on frame `k` of coming in (k ≥ the in's length: whole), by
    /// char index.
    pub fn alphas(&self, text: &str, k: u32) -> Vec<f32> {
        let order = order_of(text, self.enter == In::WordFade);
        let per = self.per.max(1) as f32;
        let fade = self.fade.max(1) as f32;
        order
            .iter()
            .map(|&i| {
                let at = (k + 1) as f32;
                match self.enter {
                    In::None => 1.0,
                    In::Fade => (at / fade).min(1.0),
                    In::TypeOn => {
                        if at > i as f32 * per {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    In::LetterFade | In::WordFade => ((at - i as f32 * per) / fade).clamp(0.0, 1.0),
                }
            })
            .collect()
    }
}

/// The letters a text has (spaces and line ends aren't).
pub fn letters(text: &str) -> u32 {
    text.chars().filter(|c| !c.is_whitespace()).count() as u32
}

pub fn words(text: &str) -> u32 {
    text.split_whitespace().count() as u32
}

/// Each char's place in the order the letters (or words) come in; a space takes the next
/// letter's.
fn order_of(text: &str, by_word: bool) -> Vec<u32> {
    let chars: Vec<char> = text.chars().collect();
    let mut v = vec![0u32; chars.len()];
    let mut n = 0u32;
    let mut in_word = false;
    for (i, c) in chars.iter().enumerate() {
        if c.is_whitespace() {
            in_word = false;
            v[i] = n;
            continue;
        }
        if by_word {
            if !in_word && i > 0 && chars[..i].iter().any(|c| !c.is_whitespace()) {
                n += 1;
            }
            in_word = true;
            v[i] = n;
        } else {
            v[i] = n;
            n += 1;
        }
    }
    // (a space shows with what comes after it)
    for i in (0..chars.len()).rev() {
        if chars[i].is_whitespace() {
            v[i] = v.get(i + 1).copied().unwrap_or(n);
        }
    }
    v
}

/// The engine's side: the drawings laid for each title (by layer).
#[derive(Debug, Default)]
pub struct Titles {
    pub made: std::collections::HashMap<u32, Vec<u32>>,
    /// the two keys going out was laid as, by layer (frames): laid again, they go first
    pub out_keys: std::collections::HashMap<u32, (u32, u32)>,
    /// text layers whose text was changed here (drawing together, only the one who
    /// changed it lays its title out again: the others get the frames from the session)
    pub edited: std::collections::HashSet<u32>,
}

/// The card's state ([`State::title_card`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TitleCard {
    pub anim: TitleAnim,
    /// the layer's text (what's typed), for the card's length
    pub text: String,
    /// the title the layer had when the card opened (None: a new one)
    pub had: bool,
}

/// The open cut (scene id, cut id).
fn open_cut(s: &State) -> (u32, u32) {
    super::clips::open_cut(s)
}

/// The text layer's spec (as the painter keeps it), and that json.
fn spec_of(e: &Engine, layer: u32) -> Option<(text::TextSpec, String)> {
    let l = e.painter.layers().iter().find(|l| l.id == layer)?;
    let json = l.props.text.clone();
    Some((text::parse_text(&json)?, json))
}

/// A frame's picture: the text with each letter's opacity, on the whole canvas.
fn picture(e: &mut Engine, spec: &text::TextSpec, alpha: Vec<f32>) -> Vec<u8> {
    let (w, h) = (e.painter.width(), e.painter.height());
    let ts = e.tools.typesetter.get_or_insert_with(text::Typesetter::new);
    ts.letter_alpha = Some(alpha);
    let px = ts.render(spec, w, h);
    ts.letter_alpha = None;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for row in 0..px.h {
        let y = px.y + row as i32;
        if y < 0 || y >= h as i32 || px.x < 0 {
            continue;
        }
        let n = (px.w.min(w.saturating_sub(px.x as u32)) * 4) as usize;
        let from = (row * px.w * 4) as usize;
        let to = ((y as u32 * w + px.x as u32) * 4) as usize;
        out[to..to + n].copy_from_slice(&px.rgba[from..from + n]);
    }
    out
}

/// Lays a title out on its layer's timeline (the open cut's) and its way out as motion keys.
/// Whether it could.
pub fn lay_out(e: &mut Engine, s: &mut State, t: &mut TitleAnim) -> bool {
    let Some((spec, json)) = spec_of(e, t.layer) else {
        return false;
    };
    let Some(ti) = s.sheet.tracks.iter().position(|x| x.layer == t.layer) else {
        return false;
    };
    let text = spec.text.clone();
    let in_len = t.in_len(&text);
    // the drawings: one for each step of coming in (the same step twice: held), then whole
    let mut cels: Vec<(u32, Mark)> = vec![(0, Mark::None); t.start as usize];
    let mut made = Vec::new();
    let mut last: Option<Vec<f32>> = None;
    let mut last_d = 0;
    for k in 0..=in_len {
        let a = if k == in_len {
            vec![1.0; text.chars().count()]
        } else {
            t.alphas(&text, k)
        };
        // (opacities to a 255th: the same picture is the same drawing)
        let q: Vec<f32> = a.iter().map(|x| (x * 255.0).round() / 255.0).collect();
        if last.as_ref() != Some(&q) {
            let px = picture(e, &spec, q.clone());
            let d = e.painter.new_drawing();
            if !e.painter.put_drawing(d, &px) {
                return false;
            }
            e.frames.mark_changed(d);
            made.push(d);
            last_d = d;
            last = Some(q);
        }
        let mark = if k == 0 || k == in_len {
            Mark::Key
        } else {
            Mark::None
        };
        if k < in_len {
            cels.push((last_d, mark));
        }
    }
    // whole: held to the end of going out
    let (o0, o1) = t.out_span(&text);
    let whole_len = (o1.max(o0 + 1)) - (t.start + in_len);
    for i in 0..whole_len {
        cels.push((last_d, if i == 0 { Mark::Key } else { Mark::None }));
    }
    let track = &mut s.sheet.tracks[ti];
    track.cels.clear();
    track.unspell(&cels);
    // going out: two motion keys (the keys laid before between them go)
    let keys = s.motion.entry(t.layer).or_default();
    let prev = e.titles.out_keys.remove(&t.layer);
    keys.retain(|k| {
        let ours = prev.is_some_and(|(a, b)| k.frame == a || k.frame == b);
        !ours && !(k.frame >= o0 && k.frame <= o1)
    });
    if t.exit != Out::None {
        let (w, h) = (e.painter.width() as f32, e.painter.height() as f32);
        let (dx, dy, op) = match t.exit {
            Out::SlideLeft => (-w, 0.0, 1.0),
            Out::SlideRight => (w, 0.0, 1.0),
            Out::SlideUp => (0.0, -h, 1.0),
            Out::SlideDown => (0.0, h, 1.0),
            _ => (0.0, 0.0, 0.0),
        };
        let ease = if t.exit == Out::Fade { "linear" } else { "in" };
        super::motion::set_key(
            keys,
            ppstudio::MotionKey::plain(o0, 1.0, (0.0, 0.0), 1.0, 0.0, ease),
        );
        super::motion::set_key(
            keys,
            ppstudio::MotionKey::plain(o1, op, (dx, dy), 1.0, 0.0, "linear"),
        );
        e.titles.out_keys.insert(t.layer, (o0, o1));
    }
    if keys.is_empty() {
        s.motion.remove(&t.layer);
    }
    // the cut long enough for it
    if s.frames < o1.max(t.start + in_len + 1) {
        s.frames = o1.max(t.start + in_len + 1);
    }
    t.text = json;
    e.titles.made.insert(t.layer, made);
    super::tools::keep_fonts(e);
    e.frames.undo.join = true;
    frames::derive(s);
    frames::sync(e, s);
    true
}

/// Keeps the open cut's titles in step with their texts: a text changed (typed, restyled)
/// lays its title out again. Whether the timeline changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if s.title_anims.is_empty() || s.tooling.text.is_some() {
        return false;
    }
    let here = open_cut(s);
    let mut changed = false;
    for i in 0..s.title_anims.len() {
        if s.title_anims[i].cut != here {
            continue;
        }
        let layer = s.title_anims[i].layer;
        let Some((_, json)) = spec_of(e, layer) else {
            continue;
        };
        if json != s.title_anims[i].text {
            // (drawing together: the one who changed the text lays it out; the rest take
            // the frames, keys and title from the session)
            if s.together.live() && !e.titles.edited.remove(&layer) {
                continue;
            }
            let mut t = s.title_anims[i].clone();
            if lay_out(e, s, &mut t) {
                s.title_anims[i] = t;
                changed = true;
            }
        }
    }
    changed
}

/// The frame rate changed keeping the timing: each title's frames at the new rate (its
/// drawings were re-spaced with the rest of the timeline).
pub fn rate_changed(s: &mut State, from: u32, to: u32) {
    let at = |n: u32| super::frames::rate::at_rate(n as i64, from, to).max(0) as u32;
    for t in s.title_anims.iter_mut() {
        t.start = at(t.start);
        t.per = at(t.per).max(1);
        t.fade = at(t.fade).max(1);
        t.hold = at(t.hold);
        t.out_len = at(t.out_len).max(1);
    }
}

fn num(w: &[&str], k: usize) -> Option<u32> {
    w.get(k)
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v.clamp(0, MOST as i64) as u32)
}

/// Opens, changes and applies the card; lays titles out. Whether it was a title action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    if name == OPEN {
        let Some(t) = s.sheet.tracks.get(s.active_layer) else {
            return true;
        };
        let layer = t.layer;
        let Some((spec, _)) = spec_of(e, layer) else {
            s.project.note =
                "Pick a text layer to animate its title (type one with the Text tool).".into();
            return true;
        };
        let here = open_cut(s);
        let had = s
            .title_anims
            .iter()
            .find(|a| a.layer == layer && a.cut == here)
            .cloned();
        s.title_card = Some(TitleCard {
            anim: had.clone().unwrap_or_else(|| {
                let mut a = TitleAnim::new(layer, here);
                a.start = s.frame;
                a
            }),
            had: had.is_some(),
            text: spec.text,
        });
        return true;
    }
    if name == CLOSE {
        s.title_card = None;
        return true;
    }
    let Some(rest) = name.strip_prefix(PREFIX) else {
        return false;
    };
    let w: Vec<&str> = rest.split_whitespace().collect();
    let Some(card) = s.title_card.as_mut() else {
        return true;
    };
    let a = &mut card.anim;
    match w.first().copied() {
        Some("preset") => a.preset(w.get(1).copied().unwrap_or("")),
        Some("in") => {
            if let Some((v, ..)) = INS.iter().find(|x| Some(x.1) == w.get(1).copied()) {
                a.enter = *v;
            }
        }
        Some("out") => {
            if let Some((v, ..)) = OUTS.iter().find(|x| Some(x.1) == w.get(1).copied()) {
                a.exit = *v;
                if a.exit != Out::None && a.out_len == 0 {
                    a.out_len = 12;
                }
            }
        }
        Some("start") => {
            if w.get(1) == Some(&"here") {
                a.start = s.frame;
            } else if let Some(v) = num(&w, 1) {
                a.start = v;
            }
        }
        Some("per") => a.per = num(&w, 1).map_or(a.per, |v| v.max(1)),
        Some("fade") => a.fade = num(&w, 1).map_or(a.fade, |v| v.max(1)),
        Some("hold") => a.hold = num(&w, 1).unwrap_or(a.hold),
        Some("out-len") => a.out_len = num(&w, 1).map_or(a.out_len, |v| v.max(1)),
        Some("apply") => {
            let mut t = a.clone();
            if lay_out(e, s, &mut t) {
                s.title_anims
                    .retain(|x| !(x.layer == t.layer && x.cut == t.cut));
                s.title_anims.push(t.clone());
                if let Some(c) = s.title_card.as_mut() {
                    c.anim = t;
                    c.had = true;
                }
                s.project.unsaved = true;
            } else {
                s.project.note = "That text layer's title couldn't be laid out.".into();
            }
        }
        Some("remove") => {
            let (layer, cut) = (a.layer, a.cut);
            s.title_anims
                .retain(|x| !(x.layer == layer && x.cut == cut));
            if let Some((o0, o1)) = e.titles.out_keys.remove(&layer)
                && let Some(keys) = s.motion.get_mut(&layer)
            {
                keys.retain(|k| k.frame != o0 && k.frame != o1);
            }
            if let Some(c) = s.title_card.as_mut() {
                c.had = false;
            }
            s.project.unsaved = true;
        }
        _ => {}
    }
    true
}

/// The titles as the project keeps them (`extra.titles`), by the file's layer ids.
pub fn to_json(s: &State, fid: impl Fn(u32) -> Option<u32>) -> Option<serde_json::Value> {
    let v: Vec<serde_json::Value> = s
        .title_anims
        .iter()
        .filter_map(|t| {
            Some(serde_json::json!({
                "layer": fid(t.layer)?,
                "scene": t.cut.0,
                "cut": t.cut.1,
                "start": t.start,
                "in": INS.iter().find(|x| x.0 == t.enter).map_or("none", |x| x.1),
                "per": t.per,
                "fade": t.fade,
                "hold": t.hold,
                "out": OUTS.iter().find(|x| x.0 == t.exit).map_or("none", |x| x.1),
                "outLen": t.out_len,
                "text": t.text,
            }))
        })
        .collect();
    (!v.is_empty()).then_some(serde_json::Value::Array(v))
}

/// Titles read back (a layer the project hasn't got: dropped).
pub fn from_json(v: Option<&serde_json::Value>, id: impl Fn(u32) -> Option<u32>) -> Vec<TitleAnim> {
    let Some(a) = v.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let n = |x: &serde_json::Value, k: &str| {
        x.get(k)
            .and_then(|v| v.as_u64())
            .map_or(0, |v| v.min(MOST as u64) as u32)
    };
    a.iter()
        .take(256)
        .filter_map(|x| {
            let layer = id(x.get("layer")?.as_u64()? as u32)?;
            let s = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("");
            Some(TitleAnim {
                layer,
                cut: (
                    x.get("scene")?.as_u64()? as u32,
                    x.get("cut")?.as_u64()? as u32,
                ),
                start: n(x, "start"),
                enter: INS
                    .iter()
                    .find(|i| i.1 == s("in"))
                    .map_or(In::None, |i| i.0),
                per: n(x, "per").max(1),
                fade: n(x, "fade").max(1),
                hold: n(x, "hold"),
                exit: OUTS
                    .iter()
                    .find(|i| i.1 == s("out"))
                    .map_or(Out::None, |i| i.0),
                out_len: n(x, "outLen"),
                text: s("text").to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Action;

    #[test]
    fn letters_come_in_one_after_another() {
        let mut t = TitleAnim::new(1, (1, 1));
        t.enter = In::LetterFade;
        t.per = 2;
        t.fade = 4;
        let text = "Hi you";
        assert_eq!(letters(text), 5);
        assert_eq!(t.in_len(text), 4 * 2 + 4);
        // frame 0: the first letter a quarter up, the rest nothing
        let a = t.alphas(text, 0);
        assert_eq!(a.len(), 6);
        assert!((a[0] - 0.25).abs() < 1e-6 && a[1] == 0.0);
        // half way: the first letters whole, the next fading, the last not yet
        let a = t.alphas(text, 5);
        assert_eq!(a[0], 1.0);
        assert!(a[3] > 0.0 && a[3] < 1.0, "{a:?}");
        assert_eq!(a[5], 0.0);
        // by the end, all whole
        assert!(t.alphas(text, t.in_len(text) - 1).iter().all(|x| *x == 1.0));
        // words: "Hi" then "you"
        t.enter = In::WordFade;
        assert_eq!(t.in_len(text), 2 + 4);
        // typed on: a letter a step, no fading
        t.enter = In::TypeOn;
        assert_eq!(t.in_len(text), 4 * 2 + 1);
        assert!(t.alphas(text, 3).iter().all(|x| *x == 0.0 || *x == 1.0));
    }

    /// A text layer with a title in a cut, in an engine.
    fn titled(spec_text: &str) -> (Engine, State, u32) {
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(320, 180);
        e.tick(&mut s, std::time::Instant::now());
        let layer = e.painter.add_layer("Title");
        frames::sync(&mut e, &mut s);
        let spec = text::TextSpec {
            text: spec_text.into(),
            size: 40.0,
            x: 20.0,
            y: 60.0,
            color: "#16161a".into(),
            ..Default::default()
        };
        let json = text::text_json(&spec);
        assert!(e.painter.text_begin(layer, "") != 0);
        let px = e
            .tools
            .typesetter
            .get_or_insert_with(text::Typesetter::own_font_only)
            .render(&spec, 320, 180);
        e.painter
            .text_preview(&json, px.x, px.y, px.w, px.h, &px.rgba);
        e.painter.text_commit();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, std::time::Instant::now());
        s.active_layer = s
            .sheet
            .tracks
            .iter()
            .position(|t| t.layer == layer)
            .unwrap();
        (e, s, layer)
    }

    fn act(e: &mut Engine, s: &mut State, a: &str) {
        e.apply(s, &Action::Other(a.to_string()));
        e.tick(s, std::time::Instant::now());
    }

    /// How much ink the layer shows on frame `f` (the frame's drawing).
    fn ink(e: &mut Engine, s: &State, layer: u32, f: u32) -> u64 {
        let t = s.sheet.tracks.iter().find(|t| t.layer == layer).unwrap();
        let d = t.spell(f + 1)[f as usize].0;
        if d == 0 {
            return 0;
        }
        frames::load_drawings(e, &[d]);
        let px = e.painter.drawing_rgba(d);
        px.chunks(4).map(|p| p[3] as u64).sum()
    }

    #[test]
    fn a_title_card_fades_in_letter_by_letter_and_slides_out() {
        let (mut e, mut s, layer) = titled("TITLE");
        act(&mut e, &mut s, OPEN);
        assert!(s.title_card.is_some());
        act(&mut e, &mut s, &format!("{PREFIX}preset title-card"));
        act(&mut e, &mut s, &format!("{PREFIX}start 2"));
        act(&mut e, &mut s, &format!("{PREFIX}apply"));
        let t = s.title_anims.last().cloned().expect("applied");
        let in_len = t.in_len("TITLE");
        assert_eq!(in_len, 4 * 2 + 6);
        // nothing before it starts; more ink every step of coming in; whole after
        assert_eq!(ink(&mut e, &s, layer, 0), 0);
        assert_eq!(ink(&mut e, &s, layer, 1), 0);
        let mut last = 0;
        for f in 2..2 + in_len {
            let n = ink(&mut e, &s, layer, f);
            assert!(n >= last, "frame {f}: {n} after {last}");
            last = n;
        }
        let whole = ink(&mut e, &s, layer, 2 + in_len);
        assert!(whole > 0 && whole >= last);
        assert!(
            ink(&mut e, &s, layer, 3) < whole / 2,
            "the first letters only"
        );
        // the slide out: two motion keys, off to the left at the end
        let (o0, o1) = t.out_span("TITLE");
        let keys = s.motion.get(&layer).expect("keys");
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].frame, keys[1].frame), (o0, o1));
        assert_eq!(keys[1].x, -320.0);
        let m = super::super::motion::motion_at(keys, o0 + 6);
        assert!(m.dx < 0.0 && m.dx > -320.0, "on its way: {}", m.dx);
        // the cut is long enough for all of it, and the export plan has the same frames
        assert!(s.frames >= o1);
        let plan = super::super::export::Plan::new(&s, 0, s.frames - 1);
        let spelt = s
            .sheet
            .tracks
            .iter()
            .find(|x| x.layer == layer)
            .unwrap()
            .spell(s.frames);
        let mut f = 0usize;
        for p in &plan.frames {
            let d = p
                .pairs
                .chunks(2)
                .find(|c| c[0] == layer)
                .map_or(0, |c| c[1]);
            for _ in 0..p.repeat {
                assert_eq!(d, spelt[f].0, "export frame {f}");
                f += 1;
            }
        }
        // and it goes out at the same motion in the export
        let last_plan = plan.frames.last().unwrap();
        let mv = last_plan.motion.iter().find(|m| m.0 == layer).unwrap().1;
        assert_eq!(
            mv.dx,
            super::super::motion::motion_at(keys, s.frames - 1).dx
        );
    }

    #[test]
    fn a_titles_text_changed_lays_it_out_again_and_it_goes_round_the_file() {
        let (mut e, mut s, layer) = titled("AB");
        act(&mut e, &mut s, OPEN);
        act(&mut e, &mut s, &format!("{PREFIX}preset sign"));
        act(&mut e, &mut s, &format!("{PREFIX}apply"));
        let was = s.frames;
        assert_eq!(s.title_anims[0].in_len("AB"), 2 + 1);
        // a longer text: laid out again, longer
        let spec = text::TextSpec {
            text: "ABCDEFGH".into(),
            size: 40.0,
            x: 20.0,
            y: 60.0,
            ..Default::default()
        };
        let json = text::text_json(&spec);
        assert!(e.painter.text_begin(layer, "") != 0);
        e.painter.text_preview(&json, 0, 0, 0, 0, &[]);
        e.painter.text_commit();
        frames::sync(&mut e, &mut s);
        e.tick(&mut s, std::time::Instant::now());
        assert_eq!(s.title_anims[0].text, json);
        let t = &s.title_anims[0];
        assert_eq!(t.in_len("ABCDEFGH"), 7 * 2 + 1);
        assert!(s.frames >= was);
        let v = to_json(&s, Some).unwrap();
        assert_eq!(from_json(Some(&v), Some), s.title_anims);
    }
}
