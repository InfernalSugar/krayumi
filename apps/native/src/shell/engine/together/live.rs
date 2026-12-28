//! Live strokes: each stroke as it's drawn goes to the others as passing state (fast and
//! lossy, like cursors: `{"live": …}`), and theirs are drawn here with the same brush on a
//! layer of their own ("Ana (drawing now)") until their real pixels (tiles) arrive.
//!
//! The messages are the current app's (`LiveEvent` in the paint package):
//! `begin` (`k`, the stroke's number, and its style: brush, colour, size, opacity, eraser),
//! `points` (`pts`: x, y, pressure, ms since the last point, four numbers a point), `end`,
//! `cancel`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::brushes;

/// The most points a datagram carries (four numbers each, 96 numbers: the current app's
/// pieces). A datagram must fit in one packet (about 1200 bytes; a bigger one is dropped).
pub const POINTS_PER_MESSAGE: usize = 24;

/// A brush's id on the wire: the library's (one of My brushes: the brush it's based on, as
/// the current app's `sharedBrushId` sends it: the others haven't got it).
fn wire_id(id: &str) -> String {
    if brushes::is_custom(id) {
        brushes::mine::get(id).map_or_else(|| brushes::DEFAULT_BRUSH.into(), |b| b.base)
    } else {
        id.to_string()
    }
}

/// The style of a stroke starting here (the current app's `begin`): `size` is how much
/// bigger than the brush's own size it paints (its log radius plus log2 of it).
pub fn style(s: &crate::state::State) -> Value {
    let eraser = s.tool == crate::state::Tool::Eraser;
    let scale = super::super::tools::paint_scale(s);
    let [r, g, b, _] = s.colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    json!({
        "brushId": wire_id(s.paint_brush()),
        "color": format!("#{r:02x}{g:02x}{b:02x}"),
        "size": (scale * 1000.0).round() / 1000.0,
        "opacity": super::super::tools::stroke_opacity(s),
        "eraser": eraser,
    })
}

/// This app's stroke as it's drawn, waiting to go (each tick sends what's gathered).
#[derive(Debug, Default)]
pub struct LiveOut {
    /// sending is on (a session, and the stroke is on a layer this app may draw on)
    pub on: bool,
    k: u64,
    /// messages ready to go
    pub out: Vec<Value>,
    pts: Vec<f64>,
    /// checks: each piece of points says when its first point was drawn ("t", ns)
    pub stamp: bool,
    first_ns: Option<u64>,
    /// the stroke's style (to say its start again)
    style: Option<Value>,
    /// the shape the stroke snapped to, as it is now, not gone yet: its points, when it last
    /// changed and since when it's waited
    shape: Option<(Vec<[f64; 4]>, Instant, Instant)>,
    /// where the drawing a stroke is on shows, said with its start ([`super::people::Shows`])
    pub on_frames: Option<Value>,
}

/// A held shape goes to the others once it has rested this long, and at least this often
/// while it's moved about.
const SHAPE_RESTS: Duration = Duration::from_millis(150);
const SHAPE_WAITS: Duration = Duration::from_millis(700);

/// The points a shape needs to look the same (within a third of a pixel), their times
/// added up: a circle's hundreds are some fifty, a line's two. In a packet or two they come
/// together, or not at all.
fn fewer(path: &[[f64; 4]]) -> Vec<[f64; 4]> {
    let mut keep = vec![false; path.len()];
    let Some(last) = path.len().checked_sub(1) else {
        return Vec::new();
    };
    (keep[0], keep[last]) = (true, true);
    let mut spans = vec![(0, last)];
    while let Some((a, b)) = spans.pop() {
        let (p, q) = (path[a], path[b]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let len = dx.hypot(dy);
        let far = (a + 1..b)
            .map(|i| {
                let (x, y) = (path[i][0] - p[0], path[i][1] - p[1]);
                // (a closed shape's ends meet: how far from there)
                let off = if len < 1e-6 {
                    x.hypot(y)
                } else {
                    (x * dy - y * dx).abs() / len
                };
                // (its pressure as well: a twentieth of it counts as a third of a pixel)
                let t = (i - a) as f64 / (b - a) as f64;
                let press = (path[i][2] - (p[2] + (q[2] - p[2]) * t)).abs();
                (off.max(press * 20.0 / 3.0), i)
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((off, i)) = far
            && off > 1.0 / 3.0
        {
            keep[i] = true;
            spans.extend([(a, i), (i, b)]);
        }
    }
    let mut dt = 0.0;
    let mut out = Vec::new();
    for (p, k) in path.iter().zip(keep) {
        dt += p[3];
        if k {
            out.push([p[0], p[1], p[2], dt]);
            dt = 0.0;
        }
    }
    out
}

impl LiveOut {
    pub fn begin(&mut self, style: Value) {
        if !self.on {
            return;
        }
        self.flush();
        self.k += 1;
        self.style = Some(style.clone());
        self.say_begin(style);
    }

    fn say_begin(&mut self, style: Value) {
        let mut m = json!({"live": {"type": "begin", "k": self.k, "style": style}});
        if let Some(on) = &self.on_frames {
            m["live"]["on"] = on.clone();
        }
        self.out.push(m);
    }

    /// The stroke's start said again (one lost, or come before someone was ready, then
    /// still shows: a start twice is a fresh piece of the same stroke there).
    pub fn begin_again(&mut self) {
        if self.on
            && let Some(st) = self.style.clone()
        {
            self.flush();
            self.say_begin(st);
        }
    }

    /// The stroke so far dropped and begun again, in the same style (a stroke snapped to a
    /// shape: the hand-drawn one goes, the shape is drawn in its place).
    pub fn restart(&mut self) {
        if !self.on {
            return;
        }
        self.end(true);
        if let Some(st) = self.style.clone() {
            self.begin(st);
        }
    }

    /// The stroke snapped to a shape, or its shape changed: `path` is it now. It goes once
    /// it rests ([`LiveOut::take`]), the latest only; till then the others keep what they
    /// have.
    pub fn reshape(&mut self, path: Vec<[f64; 4]>) {
        if !self.on {
            return;
        }
        let now = Instant::now();
        let since = self.shape.take().map_or(now, |s| s.2);
        self.shape = Some((path, now, since));
    }

    /// When the shape waiting goes.
    pub fn shape_due_at(&self) -> Option<Instant> {
        let (_, changed, since) = self.shape.as_ref()?;
        Some((*changed + SHAPE_RESTS).min(*since + SHAPE_WAITS))
    }

    fn send_shape(&mut self) {
        if let Some((path, ..)) = self.shape.take() {
            self.restart();
            for [x, y, p, dt] in fewer(&path) {
                self.point(x as f32, y as f32, p as f32, dt);
            }
        }
    }

    /// Points gathered and not gone yet.
    pub fn has_points(&self) -> bool {
        !self.pts.is_empty()
    }

    pub fn point(&mut self, x: f32, y: f32, pressure: f32, dt_ms: f64) {
        if !self.on {
            return;
        }
        // (drawing goes on from the shape: it's there first)
        if self.shape.is_some() {
            self.send_shape();
        }
        let r1 = |v: f32| (v as f64 * 10.0).round() / 10.0;
        if self.stamp && self.pts.is_empty() {
            self.first_ns = Some(krayumi_window::clock::now_ns());
        }
        self.pts.extend([
            r1(x),
            r1(y),
            (pressure as f64 * 1000.0).round() / 1000.0,
            dt_ms.round(),
        ]);
    }

    pub fn end(&mut self, cancel: bool) {
        if !self.on {
            return;
        }
        // (a shape that hasn't gone: the drawing itself is on its way now, and takes the
        // place of what they see in one go)
        self.shape = None;
        self.flush();
        let t = if cancel { "cancel" } else { "end" };
        self.out.push(json!({"live": {"type": t, "k": self.k}}));
    }

    /// The points gathered so far become messages (in pieces of [`POINTS_PER_MESSAGE`]).
    pub fn flush(&mut self) {
        let t = self.first_ns.take();
        for c in self.pts.chunks(POINTS_PER_MESSAGE * 4) {
            let mut m = json!({"live": {"type": "points", "k": self.k, "pts": c}});
            if let Some(t) = t {
                m["live"]["t"] = json!(t);
            }
            self.out.push(m);
        }
        self.pts.clear();
    }

    pub fn take(&mut self) -> Vec<Value> {
        if self.shape_due_at().is_some_and(|t| t <= Instant::now()) {
            self.send_shape();
        }
        self.flush();
        std::mem::take(&mut self.out)
    }
}

/// Someone's stroke in progress here.
#[derive(Debug)]
struct Stroke {
    /// the painter's stroke key
    key: u32,
    brush: hokusai::Brush,
    /// when its newest message came (one whose end was lost goes after a while)
    at: std::time::Instant,
}

/// Others' live strokes: each member's preview layer and strokes going.
#[derive(Debug, Default)]
pub struct LiveIn {
    /// member → their preview layer (the painter's id)
    pub layers: HashMap<String, u32>,
    /// (member, k) → stroke
    strokes: HashMap<(String, u64), Stroke>,
    next_key: u32,
    /// when each member's newest live points came, ns (for `--stats`)
    pub last_at: HashMap<String, u64>,
    /// when each stroke's `begin` came, and when each member's tiles last came: their
    /// tiles may come before their stroke's last datagrams (the two travel apart)
    begun: HashMap<(String, u64), std::time::Instant>,
    tiles_at: HashMap<String, std::time::Instant>,
    /// members whose preview is left from a stroke that has ended, since when
    ended: HashMap<String, std::time::Instant>,
}

/// A preview left this long after its stroke ended goes (its tiles have come by then, or
/// were lost: they're the drawing either way).
pub const STALE_PREVIEW: std::time::Duration = std::time::Duration::from_secs(2);

/// What a live message did.
#[derive(Debug, PartialEq, Eq)]
pub enum Took {
    Nothing,
    /// the picture changed (and a preview layer may be new)
    Painted,
}

impl LiveIn {
    /// Whether `from` has strokes going.
    pub fn drawing(&self, from: &str) -> bool {
        self.strokes.keys().any(|(m, _)| m == from)
    }

    /// A live message from `from`. `layer` makes their preview layer when they have none
    /// (the painter's id, 0: couldn't).
    pub fn take(
        &mut self,
        p: &mut brush::Painter,
        from: &str,
        ev: &Value,
        layer: impl FnOnce(&mut brush::Painter) -> u32,
    ) -> Took {
        let Some(t) = ev.get("type").and_then(Value::as_str) else {
            return Took::Nothing;
        };
        let Some(k) = ev.get("k").and_then(Value::as_u64) else {
            return Took::Nothing;
        };
        let id = (from.to_string(), k);
        match t {
            "begin" => {
                let lid = match self.layers.get(from) {
                    Some(&l) if p.layers().iter().any(|x| x.id == l) => l,
                    _ => {
                        let l = layer(p);
                        if l == 0 {
                            return Took::Nothing;
                        }
                        self.layers.insert(from.to_string(), l);
                        l
                    }
                };
                let Some(b) = remote_brush(ev.get("style")) else {
                    return Took::Nothing;
                };
                self.next_key += 1;
                let key = self.next_key;
                if !p.remote_begin(key, lid) {
                    return Took::Nothing;
                }
                self.begun.insert(id.clone(), std::time::Instant::now());
                self.ended.remove(from);
                self.strokes.insert(
                    id,
                    Stroke {
                        key,
                        brush: b,
                        at: std::time::Instant::now(),
                    },
                );
                Took::Nothing
            }
            "points" => {
                let Some(st) = self.strokes.get_mut(&id) else {
                    return Took::Nothing;
                };
                st.at = std::time::Instant::now();
                let Some(pts) = ev.get("pts").and_then(Value::as_array) else {
                    return Took::Nothing;
                };
                let n = |i: usize| pts.get(i).and_then(Value::as_f64);
                let mut i = 0;
                let mut any = false;
                while i + 3 < pts.len() {
                    if let (Some(x), Some(y), Some(pr), Some(dt)) =
                        (n(i), n(i + 1), n(i + 2), n(i + 3))
                        && x.is_finite()
                        && y.is_finite()
                    {
                        p.remote_to(
                            st.key,
                            &st.brush,
                            x as f32,
                            y as f32,
                            pr.clamp(0.0, 1.0) as f32,
                            (dt / 1000.0).clamp(0.0005, 0.1),
                        );
                        any = true;
                    }
                    i += 4;
                }
                if any { Took::Painted } else { Took::Nothing }
            }
            "end" | "cancel" => {
                if let Some(st) = self.strokes.remove(&id) {
                    p.remote_end(st.key, &st.brush);
                }
                let begun = self.begun.remove(&id);
                // their tiles came already (after this stroke began): the preview goes now
                let tiles_first = matches!(
                    (begun, self.tiles_at.get(from)),
                    (Some(b), Some(t)) if *t >= b
                );
                if (t == "cancel" || tiles_first)
                    && !self.drawing(from)
                    && let Some(&l) = self.layers.get(from)
                {
                    p.clear_layer_silent(l);
                } else if !self.drawing(from) {
                    self.ended
                        .insert(from.to_string(), std::time::Instant::now());
                }
                Took::Painted
            }
            _ => Took::Nothing,
        }
    }

    /// Their real pixels arrived: their preview goes (unless they're mid-stroke).
    pub fn tiles_came(&mut self, p: &mut brush::Painter, from: &str) -> bool {
        self.tiles_at
            .insert(from.to_string(), std::time::Instant::now());
        if self.drawing(from) {
            return false;
        }
        self.ended.remove(from);
        match self.layers.get(from) {
            Some(&l) => {
                p.clear_layer_silent(l);
                true
            }
            None => false,
        }
    }

    /// Previews whose strokes ended a while ago go. Whether any did.
    pub fn prune(&mut self, p: &mut brush::Painter) -> bool {
        // strokes whose end never came (datagrams may be lost) end now
        let lost: Vec<(String, u64)> = self
            .strokes
            .iter()
            .filter(|(_, st)| st.at.elapsed() >= STALE_PREVIEW)
            .map(|(k, _)| k.clone())
            .collect();
        for k in lost {
            if let Some(st) = self.strokes.remove(&k) {
                p.remote_end(st.key, &st.brush);
            }
            self.begun.remove(&k);
            self.ended
                .entry(k.0)
                .or_insert_with(|| std::time::Instant::now() - STALE_PREVIEW);
        }
        let old: Vec<String> = self
            .ended
            .iter()
            .filter(|(_, t)| t.elapsed() >= STALE_PREVIEW)
            .map(|(m, _)| m.clone())
            .collect();
        for m in &old {
            self.ended.remove(m);
            if !self.drawing(m)
                && let Some(&l) = self.layers.get(m)
            {
                p.clear_layer_silent(l);
            }
        }
        !old.is_empty()
    }

    /// When [`LiveIn::prune`] next has something to do.
    pub fn prune_at(&self) -> Option<std::time::Instant> {
        self.ended
            .values()
            .chain(self.strokes.values().map(|st| &st.at))
            .map(|t| *t + STALE_PREVIEW)
            .min()
    }

    /// Someone left: their strokes and preview layer go.
    pub fn forget(&mut self, p: &mut brush::Painter, from: &str) {
        let keys: Vec<(String, u64)> = self
            .strokes
            .keys()
            .filter(|(m, _)| m == from)
            .cloned()
            .collect();
        for k in keys {
            if let Some(st) = self.strokes.remove(&k) {
                p.remote_end(st.key, &st.brush);
            }
        }
        if let Some(l) = self.layers.remove(from) {
            p.remove_layer_silent(l);
        }
        self.ended.remove(from);
        self.tiles_at.remove(from);
        self.begun.retain(|(m, _), _| m != from);
    }

    /// The session ended: every preview goes.
    pub fn clear(&mut self, p: &mut brush::Painter) {
        let who: Vec<String> = self.layers.keys().cloned().collect();
        for m in who {
            self.forget(p, &m);
        }
        self.strokes.clear();
    }
}

/// The brush a `begin`'s style asks for, set up as the current app sets it up.
fn remote_brush(style: Option<&Value>) -> Option<hokusai::Brush> {
    let st = style?;
    let id = st.get("brushId").and_then(Value::as_str).unwrap_or("");
    // (unknown ones paint with the 2B pencil, as in the current app)
    let src = brushes::parsed(id)
        .filter(|_| !brushes::is_custom(id))
        .or_else(|| brushes::parsed(brushes::DEFAULT_BRUSH))?;
    let scale = st
        .get("size")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(1.0) as f32;
    let opacity = st
        .get("opacity")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(1.0) as f32;
    let colour = st.get("color").and_then(Value::as_str).unwrap_or("#16161a");
    let n = u32::from_str_radix(colour.trim_start_matches('#'), 16).unwrap_or(0x16161a);
    let eraser = st.get("eraser").and_then(Value::as_bool).unwrap_or(false);
    Some(brushes::setup(
        &src,
        scale,
        opacity,
        [(n >> 16) as u8, (n >> 8) as u8, n as u8],
        eraser,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_goes_in_small_pieces_and_is_drawn_there() {
        let s = crate::state::State::demo();
        let mut out = LiveOut {
            on: true,
            ..Default::default()
        };
        out.begin(style(&s));
        for i in 0..250 {
            out.point(20.0 + i as f32, 40.0, 0.8, 4.0);
        }
        out.end(false);
        let msgs = out.take();
        // begin, eleven pieces of points (24 each, 10), end
        assert_eq!(msgs.len(), 13, "{msgs:?}");
        assert_eq!(msgs[1]["live"]["pts"].as_array().unwrap().len(), 24 * 4);
        for m in &msgs {
            let wire = serde_json::json!({"from": "f".repeat(64), "body": m}).to_string();
            assert!(
                wire.len() < 1100,
                "a datagram fits in a packet: {}",
                wire.len()
            );
        }
        let st = &msgs[0]["live"]["style"];
        assert_eq!(st["brushId"], "deevad-2b-pencil");
        assert_eq!(st["color"], "#16161a");
        // drawn on someone's preview layer here
        let mut p = brush::Painter::new(300, 80);
        let mut live = LiveIn::default();
        for m in &msgs {
            live.take(&mut p, "them", &m["live"], |p| {
                p.add_layer_silent("Them (drawing now)")
            });
        }
        let l = live.layers["them"];
        assert!(!p.layer_tiles(l).is_empty(), "their stroke shows");
        assert!(!live.drawing("them"));
        assert!(live.tiles_came(&mut p, "them"));
        assert!(p.layer_tiles(l).is_empty(), "replaced by their tiles");
    }

    /// A shape held and moved about goes once it rests, once, in a packet or three; let go
    /// before that, it doesn't go at all (the drawing does).
    #[test]
    fn a_held_shape_goes_once_not_with_every_move() {
        let s = crate::state::State::demo();
        let mut out = LiveOut {
            on: true,
            ..Default::default()
        };
        let circle = |r: f64| -> Vec<[f64; 4]> {
            (0..=600)
                .map(|i| {
                    let a = i as f64 / 600.0 * std::f64::consts::TAU;
                    [400.0 + r * a.cos(), 300.0 + r * a.sin(), 0.7, 8.0]
                })
                .collect()
        };
        out.begin(style(&s));
        out.point(500.0, 300.0, 0.7, 4.0);
        out.take();
        for i in 0..50 {
            out.reshape(circle(100.0 + i as f64));
            assert!(out.take().is_empty(), "nothing while it moves");
        }
        std::thread::sleep(SHAPE_RESTS + Duration::from_millis(5));
        let msgs = out.take();
        let kinds: Vec<&str> = msgs
            .iter()
            .map(|m| m["live"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds[..2], ["cancel", "begin"]);
        assert!(kinds.len() <= 5, "{} messages", kinds.len());
        assert!(out.take().is_empty(), "once");
        // the circle it was last, all the way round
        let pts: Vec<f64> = msgs[2..]
            .iter()
            .flat_map(|m| m["live"]["pts"].as_array().unwrap())
            .map(|v| v.as_f64().unwrap())
            .collect();
        for w in pts.chunks(4).collect::<Vec<_>>().windows(2) {
            let mid = ((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
            let r = (mid.0 - 400.0).hypot(mid.1 - 300.0);
            assert!((r - 149.0).abs() < 0.7, "{r}");
        }
        let time: f64 = pts.chunks(4).map(|p| p[3]).sum();
        assert!((time - 601.0 * 8.0).abs() < 60.0, "as long to draw: {time}");
        // kept moving: now and then all the same
        out.reshape(circle(80.0));
        let t = Instant::now();
        while t.elapsed() < SHAPE_WAITS + Duration::from_millis(50) {
            out.reshape(circle(80.0));
            std::thread::sleep(Duration::from_millis(10));
            if !out.take().is_empty() {
                break;
            }
        }
        assert!(t.elapsed() < SHAPE_WAITS + Duration::from_millis(50));
        // let go before it went: only the end
        out.reshape(circle(90.0));
        out.end(false);
        let msgs = out.take();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["live"]["type"], "end");
        // a straight line is its two ends
        let line: Vec<[f64; 4]> = (0..200).map(|i| [i as f64, 5.0, 0.5, 8.0]).collect();
        assert_eq!(fewer(&line).len(), 2);
    }

    /// A stroke snapped to a shape: the hand-drawn one cancelled there, and the shape drawn
    /// as a new one in the same style (only the shape shows on someone's preview).
    #[test]
    fn a_restarted_stroke_cancels_what_went_and_begins_again() {
        let s = crate::state::State::demo();
        let mut out = LiveOut {
            on: true,
            ..Default::default()
        };
        out.begin(style(&s));
        out.point(20.0, 40.0, 0.8, 4.0);
        out.point(60.0, 70.0, 0.8, 4.0);
        out.restart();
        out.point(20.0, 40.0, 0.8, 8.0);
        out.point(280.0, 40.0, 0.8, 8.0);
        out.end(false);
        let msgs = out.take();
        let kinds: Vec<(&str, u64)> = msgs
            .iter()
            .map(|m| {
                (
                    m["live"]["type"].as_str().unwrap(),
                    m["live"]["k"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("begin", 1),
                ("points", 1),
                ("cancel", 1),
                ("begin", 2),
                ("points", 2),
                ("end", 2)
            ]
        );
        assert_eq!(msgs[3]["live"]["style"], msgs[0]["live"]["style"]);
        // (not sending: nothing)
        let mut off = LiveOut::default();
        off.restart();
        assert!(off.take().is_empty());
    }
}
