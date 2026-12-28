//! Where everyone is while drawing together: each app tells the others the scene, cut and
//! frame it shows (presence, beside the session: `{"at": [scene, cut, frame], "f": id}`, `f`
//! whom it follows). From it:
//!
//! - a live stroke shows only where its drawing does: its start says the frames
//!   ([`Shows`]), and the layer it's previewed on is hidden on any other;
//! - a cursor shows only to someone on the same frame (or watching that stroke);
//! - names on the timeline, at each person's frame ([`Person`]), and going to one's frame
//!   or following them as they move.
//!
//! An older version says nothing of its frame: its strokes and cursor show everywhere, as
//! they did.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::net;
use crate::shell::engine::Engine;
use crate::shell::engine::frames::cuts;
use crate::state::{Action, State};

/// A move goes to the others at most this often (scrubbing, playing).
const PLACE_EVERY: Duration = Duration::from_millis(80);
/// Said again this often though nothing moved: presence can be lost on the way.
const PLACE_AGAIN: Duration = Duration::from_secs(3);
/// The most runs of frames a stroke's start names: it goes in one small packet. (A drawing
/// used in more places than this: on the farthest ones the stroke shows once it's done.)
const MOST_RUNS: usize = 64;
/// A static layer's drawing: on every frame of its cut.
const ALL_FRAMES: u32 = 1_000_000;

/// A place in the project: the scene's and cut's ids (the same in every app) and a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub scene: u32,
    pub cut: u32,
    pub frame: u32,
}

impl Place {
    pub fn here(s: &State) -> Place {
        Place {
            scene: s.cuts.open_scene().id,
            cut: s.cuts.open_cut().id,
            frame: s.frame,
        }
    }

    fn json(self) -> Value {
        json!([self.scene, self.cut, self.frame])
    }

    fn read(v: Option<&Value>) -> Option<Place> {
        let a = v?.as_array()?;
        let n = |i: usize| a.get(i)?.as_u64().and_then(|x| u32::try_from(x).ok());
        Some(Place {
            scene: n(0)?,
            cut: n(1)?,
            frame: n(2)?,
        })
    }

    /// Its scene and cut as this app counts them, if they've come here.
    fn index(self, s: &State) -> Option<(usize, usize)> {
        let si = s.cuts.scenes.iter().position(|x| x.id == self.scene)?;
        let ci = s.cuts.scenes[si]
            .cuts
            .iter()
            .position(|x| x.id == self.cut)?;
        Some((si, ci))
    }
}

/// Where the drawing a live stroke is on shows: runs of frames (first, how many) in a cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shows {
    scene: u32,
    cut: u32,
    runs: Vec<(u32, u32)>,
}

impl Shows {
    /// The active layer's drawing on this frame: wherever it's held or used again (one not
    /// begun yet: this frame and the hold it will get).
    pub fn now(s: &State) -> Shows {
        let here = Place::here(s);
        let track = s.sheet.tracks.get(s.active_layer);
        let runs = match track {
            Some(t) if t.kind == 'S' => vec![(0, ALL_FRAMES)],
            Some(t) if t.drawing_at(s.frame) != 0 => {
                let d = t.drawing_at(s.frame);
                let mut runs: Vec<(u32, u32)> = t
                    .spans()
                    .into_iter()
                    .filter(|(_, c)| c.drawing == d)
                    .map(|(a, c)| (a, c.hold))
                    .collect();
                // (the ones nearest first, should there be too many to say)
                runs.sort_by_key(|(a, _)| a.abs_diff(s.frame));
                runs.truncate(MOST_RUNS);
                runs
            }
            _ => {
                let hold = s.strips.picked[3] as u32 + 1;
                let left = s.frames.saturating_sub(s.frame);
                vec![(s.frame, if left > 0 { hold.min(left) } else { hold })]
            }
        };
        Shows {
            scene: here.scene,
            cut: here.cut,
            runs,
        }
    }

    pub fn json(&self) -> Value {
        json!([self.scene, self.cut, self.runs])
    }

    pub fn read(v: Option<&Value>) -> Option<Shows> {
        let a = v?.as_array()?;
        let n = |v: &Value| v.as_u64().and_then(|x| u32::try_from(x).ok());
        Some(Shows {
            scene: n(a.first()?)?,
            cut: n(a.get(1)?)?,
            runs: a
                .get(2)?
                .as_array()?
                .iter()
                .take(MOST_RUNS)
                .filter_map(|r| Some((n(r.get(0)?)?, n(r.get(1)?)?)))
                .collect(),
        })
    }

    fn at(&self, p: Place) -> bool {
        (self.scene, self.cut) == (p.scene, p.cut)
            && self
                .runs
                .iter()
                .any(|&(a, n)| p.frame >= a && p.frame - a < n)
    }
}

/// Someone else in the session, as the interface shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub colour: [f32; 4],
    /// where they are: scene and cut (as [`State::cuts`] counts them) and frame; none: not
    /// known (an older version, or a cut that hasn't come here)
    pub at: Option<(usize, usize, u32)>,
    /// they're on the frame shown here, or drawing on a drawing that shows here (or it isn't
    /// known): their cursor shows
    pub with_you: bool,
}

impl Person {
    /// Their frame, when they're in the cut open here.
    pub fn frame_here(&self, s: &State) -> Option<u32> {
        self.at
            .filter(|a| (a.0, a.1) == (s.cuts.scene, s.cuts.cut))
            .map(|a| a.2)
    }

    /// Where they are, in words ("frame 12", "Cut 2, frame 5").
    pub fn place(&self, s: &State) -> String {
        let Some((si, ci, f)) = self.at else {
            return String::new();
        };
        if (si, ci) == (s.cuts.scene, s.cuts.cut) {
            return format!("frame {}", f + 1);
        }
        let Some(sc) = s.cuts.scenes.get(si) else {
            return String::new();
        };
        let cut = sc.cuts.get(ci).map_or("", |c| c.name.as_str());
        if si == s.cuts.scene {
            format!("{cut}, frame {}", f + 1)
        } else {
            format!("{}, {cut}, frame {}", sc.name, f + 1)
        }
    }
}

/// The engine's share.
#[derive(Default)]
pub struct People {
    /// where each person last said they are, and whom they follow
    at: HashMap<String, (Place, Option<String>)>,
    /// where each person's live stroke (or what's left of the last) shows; no entry: they
    /// didn't say
    shows: HashMap<String, Shows>,
    /// this app's place as last told, whom it follows, and when
    told: Option<(Place, Option<String>, Instant)>,
    /// following: where that last put this app (elsewhere now: its person moved by hand)
    put: Option<Place>,
}

impl People {
    /// Everyone is told again at once (someone came who doesn't know).
    pub fn tell_again(&mut self) {
        self.told = None;
    }

    pub fn left(&mut self, id: &str) {
        self.at.remove(id);
        self.shows.remove(id);
    }

    /// Following `from` leads back to `me` (they follow this person, or someone who does):
    /// each would chase the other for ever.
    fn leads_back(&self, from: &str, me: &str) -> bool {
        let mut at = from;
        for _ in 0..=self.at.len() {
            match self.at.get(at).and_then(|x| x.1.as_deref()) {
                Some(next) if next == me => return true,
                Some(next) => at = next,
                None => return false,
            }
        }
        true
    }

    /// When [`tick`] next has something to do.
    pub fn next_at(&self, s: &State) -> Instant {
        match &self.told {
            None => Instant::now(),
            Some((p, f, t)) if *p != Place::here(s) || *f != s.together.follow => *t + PLACE_EVERY,
            Some((.., t)) => *t + PLACE_AGAIN,
        }
    }
}

/// `{"at": …}` from someone. Whether it was one.
pub fn heard(e: &mut Engine, from: &str, body: &Value) -> bool {
    let Some(p) = Place::read(body.get("at")) else {
        return false;
    };
    let follows = body.get("f").and_then(Value::as_str).map(str::to_string);
    e.together.people.at.insert(from.to_string(), (p, follows));
    true
}

/// Someone's stroke starts, on a drawing that shows at `on`. What's left on their preview
/// layer of a stroke elsewhere goes: it would show with this one.
pub fn stroke_starts(e: &mut Engine, from: &str, on: Option<Shows>) {
    let t = &mut e.together;
    let moved = t.people.shows.get(from) != on.as_ref();
    match on {
        Some(on) => t.people.shows.insert(from.to_string(), on),
        None => t.people.shows.remove(from),
    };
    if moved
        && !t.live_in.drawing(from)
        && let Some(&l) = t.live_in.layers.get(from)
    {
        e.painter.clear_layer_silent(l);
    }
}

/// Once a loop: following, the previews on this frame shown and the others hidden, this
/// app's place told, the people as the interface shows them. Whether the picture or the
/// interface changed.
pub fn tick(e: &mut Engine, s: &mut State) -> bool {
    if e.together.keeper || !e.together.synced() || !s.together.synced {
        return false;
    }
    let mut changed = follow(e, s);
    let here = Place::here(s);
    // the live strokes: only those on a drawing that shows here
    let previews: Vec<(String, u32)> = e
        .together
        .live_in
        .layers
        .iter()
        .map(|(m, l)| (m.clone(), *l))
        .collect();
    for (who, l) in previews {
        // (a game in two teams: not the other team's)
        let on = e.together.people.shows.get(&who).is_none_or(|x| x.at(here))
            && !super::super::games::unseen(s, &who);
        if let Some(x) = e.painter.layers().iter().find(|x| x.id == l)
            && x.props.visible != on
        {
            let mut p = x.props.clone();
            p.visible = on;
            e.painter.set_layer_props(l, p, false);
            changed = true;
        }
    }
    // this app's place, to the others
    let t = &mut e.together;
    let follows = s.together.follow.clone();
    let due = match &t.people.told {
        None => true,
        Some((p, f, at)) => {
            let every = if *p != here || *f != follows {
                PLACE_EVERY
            } else {
                PLACE_AGAIN
            };
            at.elapsed() >= every
        }
    };
    if due {
        let mut m = json!({"at": here.json()});
        if let Some(f) = &follows {
            m["f"] = json!(f);
        }
        t.send(net::Cmd::Presence(m));
        t.people.told = Some((here, follows, Instant::now()));
    }
    // everyone, for the interface
    let list = list(e, s, here);
    if s.together.people != list {
        s.together.people = list;
        changed = true;
    }
    changed
}

fn list(e: &Engine, s: &State, here: Place) -> Vec<Person> {
    let t = &e.together;
    let Some(info) = &s.together.info else {
        return Vec::new();
    };
    info.members
        .iter()
        .filter(|m| m.id != t.me)
        // (a room's own member is the server, not a person)
        .filter(|m| s.together.room.is_none() || s.together.keeper.as_ref() != Some(&m.id))
        .map(|m| {
            let at = t.people.at.get(&m.id).map(|x| x.0);
            let draws_here =
                t.live_in.drawing(&m.id) && t.people.shows.get(&m.id).is_none_or(|x| x.at(here));
            Person {
                id: m.id.clone(),
                name: s.together.member_name(&m.id),
                colour: super::member_colour(&m.id),
                at: at.and_then(|p| p.index(s).map(|(si, ci)| (si, ci, p.frame))),
                with_you: draws_here || at.is_none_or(|p| p == here),
            }
        })
        .collect()
}

/// Goes to where `id` is. Whether this app is there now (as near as its cut is long).
pub fn go_to(e: &mut Engine, s: &mut State, id: &str) -> bool {
    // (a stroke, or one being dragged into shape, ends where it began)
    if e.is_stroking() || super::super::tools::lines_tool::dragging(e) {
        return false;
    }
    let Some(p) = e.together.people.at.get(id).map(|x| x.0) else {
        return false;
    };
    let Some((si, ci)) = p.index(s) else {
        return false;
    };
    s.playing = false;
    if (si, ci) != (s.cuts.scene, s.cuts.cut) && !cuts::go(e, s, si, ci, 0) {
        return false;
    }
    super::super::frames::apply(e, s, &Action::GoToFrame(p.frame));
    super::super::frames::derive(s);
    true
}

/// Starts following `id` (going to them at once).
pub fn start_following(e: &mut Engine, s: &mut State, id: &str) {
    let name = s.together.member_name(id);
    if e.together.people.leads_back(id, &e.together.me) {
        s.together.say(&format!("{name} is following you already."));
        return;
    }
    if !e.together.people.at.contains_key(id) {
        s.together.say(&format!(
            "{name}'s Krayumi is an older version: it doesn't say which frame they're on."
        ));
        return;
    }
    s.together.follow = Some(id.to_string());
    e.together.people.put = None;
}

pub fn stop_following(e: &mut Engine, s: &mut State) {
    s.together.follow = None;
    e.together.people.put = None;
}

/// Moves with the person followed. Whether it moved.
fn follow(e: &mut Engine, s: &mut State) -> bool {
    let Some(id) = s.together.follow.clone() else {
        return false;
    };
    let gone = s
        .together
        .info
        .as_ref()
        .is_none_or(|i| !i.members.iter().any(|m| m.id == id));
    if gone {
        stop_following(e, s);
        return true;
    }
    let here = Place::here(s);
    // (moved by hand, or playing: this person goes their own way again. Not for the end of a
    // cut that got shorter under them.)
    let last = s.frames.saturating_sub(1);
    if s.playing
        || e.together
            .people
            .put
            .is_some_and(|p| p != here && !(p.frame > last && here.frame == last))
    {
        let name = s.together.member_name(&id);
        stop_following(e, s);
        s.together
            .say(&format!("You're not following {name} any more."));
        return true;
    }
    // (a stroke, or one being dragged into shape, ends where it began)
    if e.is_stroking() || super::super::tools::lines_tool::dragging(e) {
        return false;
    }
    let there = e.together.people.at.get(&id).map(|x| x.0);
    if there.is_some_and(|p| p != here) && !e.together.people.leads_back(&id, &e.together.me) {
        go_to(e, s, &id);
    }
    let now = Place::here(s);
    e.together.people.put = Some(now);
    now != here
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_and_where_a_stroke_shows_go_round() {
        let p = Place {
            scene: 1,
            cut: 2,
            frame: 7,
        };
        assert_eq!(Place::read(Some(&p.json())), Some(p));
        for bad in [json!(null), json!([1, 2]), json!([1, 2, -3]), json!("x")] {
            assert_eq!(Place::read(Some(&bad)), None);
        }
        let on = Shows {
            scene: 1,
            cut: 2,
            runs: vec![(6, 2), (20, 1)],
        };
        assert_eq!(Shows::read(Some(&on.json())), Some(on.clone()));
        let at = |cut, frame| {
            on.at(Place {
                scene: 1,
                cut,
                frame,
            })
        };
        assert!(at(2, 6) && at(2, 7) && at(2, 20), "held, and used again");
        assert!(!at(2, 5) && !at(2, 8) && !at(2, 21), "not beside it");
        assert!(!at(3, 6), "nor in another cut");
        // (nonsense from the wire: nothing shows, nothing breaks)
        let far = Shows::read(Some(&json!([1, 2, [[4_000_000_000u32, 4_000_000_000u32]]])));
        assert!(!far.unwrap().at(p));
    }

    #[test]
    fn following_in_a_ring_is_seen() {
        let mut t = People::default();
        let p = Place {
            scene: 1,
            cut: 1,
            frame: 0,
        };
        let mut says = |who: &str, f: Option<&str>| {
            t.at.insert(who.into(), (p, f.map(str::to_string)));
        };
        says("ben", Some("cat"));
        says("cat", Some("ana"));
        says("dan", None);
        assert!(t.leads_back("cat", "ana"), "they follow this person");
        assert!(t.leads_back("ben", "ana"), "and so does who they follow");
        assert!(!t.leads_back("dan", "ana"));
        assert!(!t.leads_back("eve", "ana"), "no one knows");
        // (two others chasing each other: not to be joined either)
        t.at.insert("cat".into(), (p, Some("ben".into())));
        assert!(t.leads_back("ben", "ana"));
    }
}
