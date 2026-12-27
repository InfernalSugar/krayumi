//! Widgets. The interface is described in code each pass; what must last between passes
//! (values, which widget is held, focus, open menus) lives here, keyed by widget ids.
//!
//! **Nothing is drawn unless something changed.**
//! - Input runs a pass that builds the quads. If they're the same as what's on screen, no
//!   frame is sent, so an idle app (or a pointer moving over nothing that reacts) draws
//!   nothing.
//! - Timed things (a tooltip after a hover) say when the next pass is needed
//!   ([`Ui::next_pass_at`]), so the app never polls.
//!
//! **Overlays** (menus, right-click menus, pop-ups, tooltips) draw above everything. Where
//! one was open in the last pass, the pointer belongs to it, not to what's under it.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use krayumi_gpu::{Atlas, Quad};

use crate::a11y::{Node, Request, Role};
use crate::text::{Laid, Style, Text};
use crate::theme::{Theme, alpha, hex};

/// Whether `b` (x0 y0 x1 y1) lies inside `r`, give or take a pixel and a half (glyphs'
/// edges).
fn holds(r: Rect, b: [f32; 4]) -> bool {
    let e = 1.5;
    b[0] >= r.x - e && b[1] >= r.y - e && b[2] <= r.right() + e && b[3] <= r.bottom() + e
}

/// A widget's id, from its name.
pub type Id = u64;

pub fn id(name: &str) -> Id {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    let k = h.finish();
    NAMES.with(|n| {
        if let Some(m) = n.borrow_mut().as_mut() {
            m.entry(k).or_insert_with(|| name.to_string());
        }
    });
    k
}

thread_local! {
    /// While on ([`keep_names`]): each id's name, so the app can say what's under the
    /// pointer (Help's guide mode).
    static NAMES: std::cell::RefCell<Option<HashMap<Id, String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Keeps (or stops keeping) widgets' names by their ids, from the next pass.
pub fn keep_names(on: bool) {
    NAMES.with(|n| {
        let mut n = n.borrow_mut();
        match (on, n.is_some()) {
            (true, false) => *n = Some(HashMap::new()),
            (false, true) => *n = None,
            _ => {}
        }
    });
}

/// A widget's name, if names are kept.
pub fn name_of(k: Id) -> Option<String> {
    NAMES.with(|n| n.borrow().as_ref().and_then(|m| m.get(&k).cloned()))
}

/// How long the pointer rests on a widget before its tooltip shows.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(700);
/// How long input must have stopped before the system's fonts join (see [`Ui::pass`]).
pub const FONTS_JOIN_WHEN_CALM: Duration = Duration::from_millis(400);

/// How long a card, pop-up or menu takes to slide in (s), and out, and how far it travels
/// (logical px): it rises into place, and sinks away.
/// The shared motion (#1136, docs/design/GUIDELINES.md): in, 200 ms growing from 92 % and
/// fading, from the top middle of what opens (where its button is); out, 150 ms to 96 %.
const CARD_IN: f32 = 0.20;
const CARD_OUT: f32 = 0.15;
const CARD_FROM: f32 = 0.92;
const CARD_TO: f32 = 0.96;

/// Quads grown or shrunk by `s` about (`ax`, `ay`) (device pixels): what's opening or
/// closing, from its anchor.
fn scaled_about(q: &[Quad], ax: f32, ay: f32, s: f32) -> Vec<Quad> {
    q.iter()
        .map(|q| q.moved(-ax, -ay).scaled(s).moved(ax, ay))
        .collect()
}

/// The top middle of what's drawn (all of it: a pop-up's shadow comes first and sits
/// lower), device pixels.
fn anchor_of(q: &[Quad]) -> (f32, f32) {
    let (mut x0, mut x1, mut y0) = (f32::MAX, f32::MIN, f32::MAX);
    for q in q {
        let r = q.rect_xywh();
        x0 = x0.min(r[0]);
        x1 = x1.max(r[0] + r[2]);
        y0 = y0.min(r[1]);
    }
    if x0 > x1 {
        (0.0, 0.0)
    } else {
        ((x0 + x1) / 2.0, y0)
    }
}

/// The pointer, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub down: bool,
    /// went down / came up since the last pass
    pub pressed: bool,
    pub released: bool,
    /// the secondary (right) button went down since the last pass
    pub context: bool,
    pub inside: bool,
    /// scrolled since the last pass (logical pixels; positive: down)
    pub scroll: f32,
}

/// A key, as the interface needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// the keysym's name: "a", "Escape", "BackSpace", "Left"…
    pub name: String,
    /// what it types
    pub text: Option<String>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// The modifier keys held down (for a click: Shift+click picks from here to there…).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// What happened to a widget this pass.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Response {
    pub hovered: bool,
    pub held: bool,
    pub clicked: bool,
    /// right-clicked
    pub context: bool,
    /// its value changed
    pub changed: bool,
}

/// A rectangle, logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// Do the two share any area?
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// The smallest rectangle holding both.
    pub fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(
            x,
            y,
            self.right().max(o.right()) - x,
            self.bottom().max(o.bottom()) - y,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// coral: the one main action
    Primary,
    /// quiet fill
    Secondary,
    /// text only, until hovered
    Ghost,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Dir {
    Row,
    Column,
}

/// Where the next widget goes: an area filled from its start (and from its end, for
/// widgets placed on the right).
#[derive(Debug, Clone, Copy)]
struct Area {
    rect: Rect,
    dir: Dir,
    gap: f32,
    start: f32,
    end: f32,
    from_end: bool,
}

/// An open menu or pop-up: whose, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Open {
    id: Id,
    x: f32,
    y: f32,
    /// when it opened (it slides in)
    at: Instant,
}

/// A text field's editing state.
#[derive(Debug, Clone, Default)]
struct Editing {
    caret: usize,
    /// Ctrl+A: the whole text picked (what's typed next replaces it)
    all: bool,
}

/// The interface between passes.
pub struct Ui {
    pub text: Text,
    pub theme: Theme,
    /// logical → device pixels
    pub scale: f32,
    pointer: Pointer,
    /// the modifier keys held down
    mods: Held,
    keys: Vec<Key>,
    held: Option<Id>,
    /// where each widget (and each menu item, by its text) was drawn: last pass's, and this
    /// pass's so far (for Help's Show me and tours)
    rects: HashMap<Id, Rect>,
    rects_now: HashMap<Id, Rect>,
    focus: Option<Id>,
    /// Escape took the focus away this pass (a field left without its change)
    escaped: bool,
    /// Escape pressed this pass and not used by a menu (one put away) or a text field
    /// (left): what puts the window it's pressed over away
    esc_now: bool,
    /// (for all of them: the windows put away together)
    esc_all: bool,
    /// a drop-down inside a window showed at the last pass: Escape is its, not the window's
    drop_shown: bool,
    /// how many asked after Escape this pass so far, and in the last one: the last to ask
    /// is on top, and it's that one's
    esc_asked: usize,
    esc_askers: usize,
    editing: Editing,
    values: HashMap<Id, f32>,
    /// where the open menu's submenu was drawn (logical), for checks
    sub_shown: Option<Rect>,
    /// the items picked from menus since they were last taken (menu name, item text): the
    /// app's practice tasks check them
    picks: Vec<(String, String)>,
    /// a menu item to be picked as if clicked, the next time its menu is asked for
    /// (`Frame::pick`: the command palette runs menu items through their own menus)
    to_pick: Option<(Id, String)>,
    /// whether the last pass asked for the left-right arrows as the pointer
    resize_cursor: bool,
    /// eased values (`Frame::eased`): where each is, when it was last moved, and where it
    /// was going then
    eased: HashMap<Id, (f32, Instant, f32)>,
    /// scrolled lists gliding to where the wheel sent them: when each last moved
    glides: HashMap<Id, Instant>,
    /// scrolls glide (off: they jump at once, as checks want)
    pub smooth_scroll: bool,
    /// reduce motion (Settings): eased values jump to where they're going
    pub reduce_motion: bool,
    /// cards, pop-ups and menus slide in and out (the app's window turns it on; checks and
    /// pictures drawn for files keep it off, so what they read is still)
    pub motion: bool,
    /// cards and pop-ups shown now, by name: when each appeared (it slides in from then)
    cards_at: HashMap<Id, Instant>,
    /// what each card or pop-up drew this pass and the last (device px): one gone since
    /// slides out
    cards_now: HashMap<Id, Vec<Quad>>,
    cards_last: HashMap<Id, Vec<Quad>>,
    /// cards and pop-ups put away, still sliding out: what they drew, and when they went
    leaving: Vec<(Vec<Quad>, Instant)>,
    open: Option<Open>,
    /// whether the open menu or pop-up was drawn (or asked after) this pass: one nothing
    /// drew any more, its owner gone, closes (#1156)
    open_seen: std::cell::Cell<bool>,
    /// each overlay drawn at the last pass (a card, a window): where its blocked areas
    /// start and end in `blocking`
    overlay_calls: Vec<(usize, usize)>,
    /// the menu a press just closed (outside it: on the button that opened it, say), until
    /// that press is let go: the button's click then doesn't open it again (#1110)
    closed_by_press: Option<Id>,
    /// where overlays were in the last pass: the pointer is theirs there
    blocking: Vec<Rect>,
    /// The menus and pop-ups of the last pass, with their depth (1: opened from the page or
    /// a card; 2: from inside one of those): a widget under one, drawn at a lower depth,
    /// doesn't take the pointer, though it's in the overlay too (a card's own controls under
    /// the menu it opened).
    tops: Vec<(Rect, u32)>,
    hover: Option<(Id, Instant)>,
    /// a control pressed while hovered: its tooltip stays away until the pointer leaves it
    /// (it was left up over what the press opened, #1147)
    tip_pressed: Option<Id>,
    icons: HashMap<(String, u32), Option<[f32; 4]>>,
    /// pictures in the atlas by key: their pixels' hash, size and place
    pictures: HashMap<String, Picture>,
    shown: Vec<Quad>,
    next_at: Option<Instant>,
    /// the last input (the system's fonts join only once it's been calm for a while)
    last_input: Instant,
    now: Instant,
    /// when the system's fonts joined (the pass that took them lays all text out again)
    pub fonts_joined: Option<Instant>,
    /// the little notes that show when the pointer rests on a button (off: none show)
    pub tooltips: bool,
    /// no keyboard to hand (#1163): tooltips leave out the keys ("Undo (Ctrl+Z)" shows
    /// "Undo")
    pub no_keys: bool,
    /// floating panels frosted (#1151): the drawing behind shows through them, blurred
    /// (off: Reduce transparency, High contrast, and tests: solid)
    pub frosted: bool,
    /// checks (on: what a pop-up, a menu or an overlay draws outside itself is noted in
    /// `spills`)
    pub spill_check: bool,
    pub spills: Vec<String>,
    /// (with `spill_check`) the cards floating this pass, `window/…`, and where they are
    pub floating: Vec<(String, Rect)>,
    /// the accessibility tree: last pass's nodes, and this pass's so far; the text drawn
    /// this pass, where (to name widgets that have no name of their own)
    nodes: Vec<Node>,
    nodes_now: Vec<Node>,
    texts_now: Vec<(Rect, String)>,
    /// the keyboard's focus (Tab), and whether its ring shows (it hides on a click)
    kb: Option<Id>,
    kb_shown: bool,
    /// asked of a node for this pass: pressed (Enter, Space, a screen reader's click), a
    /// slider stepped or set
    activate: Option<Id>,
    nudge: Option<(Id, f32)>,
    set_to: Option<(Id, f32)>,
    /// the last key that pressed a widget, and when (a held key's repeats press once)
    last_press: Option<(String, Instant)>,
    /// the tree's names are wanted (assistive technology listening, or a check): naming
    /// widgets from the text drawn costs a little every pass, so only then
    pub a11y_wanted: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Ui::new(1.0)
    }
}

impl Ui {
    /// The named widgets (and areas) drawn last pass, with where: names are known only
    /// while [`keep_names`] is on.
    pub fn named_rects(&self) -> Vec<(String, Rect)> {
        self.rects
            .iter()
            .filter_map(|(k, r)| Some((name_of(*k)?, *r)))
            .collect()
    }

    /// The smallest named widget (or area) drawn last pass under (x, y).
    pub fn named_at(&self, x: f32, y: f32) -> Option<(String, Rect)> {
        self.named_rects()
            .into_iter()
            .filter(|(_, r)| r.contains(x, y) && r.w > 0.0 && r.h > 0.0)
            .min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
    }

    /// Where the widget (or area, or menu item: `<menu>/text/<text>`) called `name` was drawn
    /// last pass.
    pub fn rect_of(&self, name: &str) -> Option<Rect> {
        self.rects.get(&id(name)).copied()
    }

    pub fn new(scale: f32) -> Ui {
        Ui {
            text: Text::new(),
            theme: Theme::default(),
            scale,
            pointer: Pointer::default(),
            keys: Vec::new(),
            mods: Held::default(),
            held: None,
            rects: HashMap::new(),
            rects_now: HashMap::new(),
            focus: None,
            escaped: false,
            esc_now: false,
            esc_all: false,
            drop_shown: false,
            esc_asked: 0,
            esc_askers: 0,
            editing: Editing::default(),
            values: HashMap::new(),
            sub_shown: None,
            picks: Vec::new(),
            to_pick: None,
            resize_cursor: false,
            eased: HashMap::new(),
            glides: HashMap::new(),
            smooth_scroll: true,
            reduce_motion: false,
            motion: false,
            cards_at: HashMap::new(),
            cards_now: HashMap::new(),
            cards_last: HashMap::new(),
            leaving: Vec::new(),
            open: None,
            open_seen: std::cell::Cell::new(false),
            overlay_calls: Vec::new(),
            closed_by_press: None,
            blocking: Vec::new(),
            tops: Vec::new(),
            hover: None,
            tip_pressed: None,
            icons: HashMap::new(),
            pictures: HashMap::new(),
            shown: Vec::new(),
            next_at: None,
            last_input: Instant::now(),
            now: Instant::now(),
            fonts_joined: None,
            tooltips: true,
            no_keys: false,
            frosted: false,
            spill_check: false,
            floating: Vec::new(),
            spills: Vec::new(),
            nodes: Vec::new(),
            nodes_now: Vec::new(),
            texts_now: Vec::new(),
            kb: None,
            kb_shown: false,
            activate: None,
            nudge: None,
            set_to: None,
            last_press: None,
            a11y_wanted: false,
        }
    }

    /// The accessibility tree as the last pass drew it, in order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The node the keyboard is on, if any.
    pub fn keyboard_focus(&self) -> Option<Id> {
        self.kb
    }

    /// Whether the keyboard's ring shows (it's being used: Tab was pressed).
    pub fn keyboard_shown(&self) -> bool {
        self.kb_shown
    }

    /// Something asked of a node (by a screen reader, or the keyboard): done in the next
    /// pass.
    pub fn request(&mut self, node: Id, r: Request) {
        self.last_input = Instant::now();
        match r {
            Request::Click => self.activate = Some(node),
            Request::Focus => {
                self.kb = Some(node);
                self.kb_shown = true;
                // (a text field focused takes the typing)
                if self
                    .nodes
                    .iter()
                    .any(|n| n.id == node && n.role == Role::TextInput)
                {
                    self.focus = Some(node);
                    self.editing.caret = usize::MAX;
                }
            }
            Request::Increment | Request::Decrement => {
                let d = if r == Request::Increment { 1.0 } else { -1.0 };
                let was = self.nudge.filter(|x| x.0 == node).map_or(0.0, |x| x.1);
                self.nudge = Some((node, was + d));
            }
            Request::SetValue(v) => self.set_to = Some((node, v)),
        }
    }

    /// Tab, Shift+Tab, Enter, Space and the arrows on the keyboard's node, before a pass.
    fn keyboard(&mut self) {
        if self.keys.is_empty() {
            return;
        }
        let typing = self.focus.is_some();
        let role = |ui: &Ui, n: Option<Id>| {
            n.and_then(|n| ui.nodes.iter().find(|x| x.id == n))
                .map(|x| x.role)
        };
        let keys = std::mem::take(&mut self.keys);
        let mut kept = Vec::with_capacity(keys.len());
        for k in keys {
            let tab = !k.ctrl && !k.alt && (k.name == "Tab" || k.name == "ISO_Left_Tab");
            if tab {
                let back = k.shift || k.name == "ISO_Left_Tab";
                let order = crate::a11y::tab_order(&self.nodes);
                self.kb = crate::a11y::step(&order, self.kb, back);
                self.kb_shown = true;
                // a text field reached takes the typing; leaving one gives it up
                if role(self, self.kb) == Some(Role::TextInput) {
                    self.focus = self.kb;
                    self.editing.caret = usize::MAX;
                } else if typing {
                    self.focus = None;
                }
                continue;
            }
            let on = self.kb.filter(|_| self.kb_shown && !typing);
            match (on, k.name.as_str()) {
                (Some(n), "Return" | "KP_Enter" | "space") if !k.ctrl && !k.alt => {
                    // (a key held down repeats: it presses once)
                    let now = Instant::now();
                    let repeat = self.last_press.as_ref().is_some_and(|(name, at)| {
                        *name == k.name && now.duration_since(*at) < Duration::from_millis(450)
                    });
                    self.last_press = Some((k.name.clone(), now));
                    if !repeat {
                        self.activate = Some(n);
                    }
                    continue;
                }
                (Some(n), "Left" | "Right" | "Up" | "Down") if !k.ctrl && !k.alt => {
                    let up = matches!(k.name.as_str(), "Right" | "Up");
                    match role(self, Some(n)) {
                        Some(Role::Slider) => {
                            let d = if up { 1.0 } else { -1.0 };
                            self.nudge =
                                Some((n, d + self.nudge.filter(|x| x.0 == n).map_or(0.0, |x| x.1)));
                            continue;
                        }
                        // the next tab of the same set: the nodes beside it that are tabs
                        Some(Role::Tab) => {
                            let i = self.nodes.iter().position(|x| x.id == n);
                            let next = i.and_then(|i| {
                                let j = if up {
                                    i.checked_add(1)
                                } else {
                                    i.checked_sub(1)
                                }?;
                                self.nodes
                                    .get(j)
                                    .filter(|x| x.role == Role::Tab)
                                    .map(|x| x.id)
                            });
                            if let Some(m) = next {
                                self.kb = Some(m);
                                self.activate = Some(m);
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            // any other key (a shortcut, Space to pan…): the keyboard's back with the
            // drawing, the ring goes until Tab again
            let modifier = k.name.starts_with("Shift")
                || k.name.starts_with("Control")
                || k.name.starts_with("Alt")
                || k.name.starts_with("Super")
                || k.name == "Escape";
            if !modifier && !typing {
                self.kb_shown = false;
            }
            kept.push(k);
        }
        self.keys = kept;
    }

    /// Input that went elsewhere (a stroke on the canvas): the person is busy, so slow work
    /// (the system's fonts joining) waits.
    pub fn active(&mut self) {
        self.last_input = Instant::now();
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.last_input = Instant::now();
        self.pointer.x = x;
        self.pointer.y = y;
        self.pointer.inside = true;
    }
    pub fn pointer_left(&mut self) {
        self.pointer.inside = false;
    }
    /// The primary button (left; a pen's tip).
    pub fn pointer_button(&mut self, down: bool) {
        self.last_input = Instant::now();
        if down && !self.pointer.down {
            self.pointer.pressed = true;
            // (the mouse is used: the keyboard's ring goes)
            self.kb_shown = false;
        }
        if !down && self.pointer.down {
            self.pointer.released = true;
        }
        self.pointer.down = down;
    }
    /// The secondary button (right; a pen's side button) went down.
    pub fn pointer_context(&mut self) {
        self.last_input = Instant::now();
        self.pointer.context = true;
    }
    /// A value kept between passes by name ([`Frame::value`]), if there is one.
    pub fn kept(&self, name: &str) -> Option<f32> {
        self.values.get(&id(name)).copied()
    }

    pub fn scrolled(&mut self, dy: f32) {
        self.last_input = Instant::now();
        self.pointer.scroll += dy;
    }
    pub fn key(&mut self, k: Key) {
        self.last_input = Instant::now();
        self.keys.push(k);
    }

    /// The modifier keys now held down.
    pub fn set_mods(&mut self, h: Held) {
        self.mods = h;
    }

    /// A text field has the keyboard (shortcuts should leave letters alone).
    pub fn typing(&self) -> bool {
        self.focus.is_some()
    }

    /// The text field being typed in, if one is (its id: another field is another).
    pub fn focused(&self) -> Option<Id> {
        self.focus
    }

    /// Is a menu or pop-up open?
    pub fn overlay_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the open menu or pop-up is `name`.
    pub fn open_is(&self, name: &str) -> bool {
        self.open.is_some_and(|o| o.id == id(name))
    }

    /// Closes the open menu or pop-up (a press on the canvas: it closes, and draws).
    pub fn close_menu(&mut self) {
        self.open = None;
    }

    /// Is (x, y) (logical) on something drawn above everything in the last pass (a card
    /// over the canvas): the pointer there is the interface's.
    /// Where overlays were in the last pass (logical), for checks.
    pub fn overlay_rects(&self) -> &[Rect] {
        &self.blocking
    }

    pub fn over_overlay(&self, x: f32, y: f32) -> bool {
        self.blocking.iter().any(|b| b.contains(x, y))
    }

    /// A pass: build the interface (logical size `w` × `h`) with `build`. Returns the quads
    /// (device pixels) when they differ from what's on screen, None when nothing would change.
    ///
    /// When the pass acted on input (a press, a release, a key, a scroll), it builds once
    /// more with no new input before returning: a click that changed what an earlier part had
    /// already drawn (the tab picked before, a tool's highlight) then shows complete, in this
    /// frame, whoever drives the passes.
    pub fn pass(
        &mut self,
        r: &mut dyn Atlas,
        w: f32,
        h: f32,
        mut build: impl FnMut(&mut Frame),
    ) -> Option<Vec<Quad>> {
        let p = self.pointer;
        let input =
            p.pressed || p.released || p.context || p.scroll != 0.0 || !self.keys.is_empty();
        let first = self.pass_once(r, w, h, &mut build);
        if !input {
            return first;
        }
        self.pass_once(r, w, h, &mut build).or(first)
    }

    fn pass_once(
        &mut self,
        r: &mut dyn Atlas,
        w: f32,
        h: f32,
        build: &mut impl FnMut(&mut Frame),
    ) -> Option<Vec<Quad>> {
        // the system's fonts join when it's calm: joining lays every glyph out again, which
        // mustn't land in the middle of a stroke
        let calm = self.held.is_none()
            && !self.pointer.down
            && self.last_input.elapsed() >= FONTS_JOIN_WHEN_CALM;
        if calm && self.text.poll_fonts() {
            self.fonts_joined = Some(Instant::now());
            // the atlas started over: icons go in again, and the screen is redrawn
            self.icons.clear();
            self.pictures.clear();
            self.shown.clear();
            self.leaving.clear();
            self.cards_last.clear();
        }
        // the atlas filled up (many pictures: the brush library's): it starts over, and what
        // shows now goes in again
        if self.text.full {
            self.text.start_over();
            self.icons.clear();
            self.pictures.clear();
            self.shown.clear();
            self.leaving.clear();
            self.cards_last.clear();
        }
        self.text.new_pass();
        self.keyboard();
        self.nodes_now.clear();
        self.texts_now.clear();
        self.now = Instant::now();
        self.next_at = None;
        // (a submenu shows only while its menu draws it, this pass)
        self.sub_shown = None;
        // Escape closes what's open
        self.escaped = false;
        self.esc_now = false;
        self.esc_all = false;
        self.esc_askers = std::mem::take(&mut self.esc_asked);
        let drop_shown = std::mem::take(&mut self.drop_shown);
        if self.keys.iter().any(|k| k.name == "Escape") {
            if drop_shown {
                // (the drop-down goes, the window it's in stays)
                self.focus = None;
                self.keys.retain(|k| k.name != "Escape");
                self.escaped = true;
            } else if self.open.take().is_some() {
                self.keys.retain(|k| k.name != "Escape");
            } else if self.focus.take().is_some() {
                self.keys.retain(|k| k.name != "Escape");
                self.escaped = true;
                self.esc_now = true;
            } else {
                self.esc_now = true;
            }
        }
        let open_before = self.open;
        self.open_seen.set(false);
        self.resize_cursor = false;
        let mut f = Frame {
            ui: self,
            r,
            quads: Vec::new(),
            overlay: Vec::new(),
            top: Vec::new(),
            tips: Vec::new(),
            tops: Vec::new(),
            depth: 0,
            blocking: Vec::new(),
            overlay_calls: Vec::new(),
            overlay_k: None,
            areas: vec![Area {
                rect: Rect::new(0.0, 0.0, w, h),
                dir: Dir::Column,
                gap: 0.0,
                start: 0.0,
                end: 0.0,
                from_end: false,
            }],
            in_overlay: false,
            hairlines_ok: None,
            pinned: Vec::new(),
            inside_unscrolled: None,
            hovered_any: None,
            window_name: None,
        };
        build(&mut f);
        f.focus_ring();
        let Frame {
            mut quads,
            mut overlay,
            top,
            tips,
            tops,
            blocking,
            overlay_calls,
            hovered_any,
            ..
        } = f;
        self.overlay_calls = overlay_calls;
        // (menus and pop-ups over the rest of the overlay, the deeper last)
        for layer in top {
            overlay.extend(layer);
        }
        // cards and pop-ups put away this pass slide out (down a little, fading), over the
        // rest; they take no pointer
        let gone: Vec<Id> = self
            .cards_last
            .keys()
            .filter(|k| !self.cards_now.contains_key(k))
            .copied()
            .collect();
        for k in &gone {
            self.cards_at.remove(k);
            let drawn = self.cards_last.remove(k);
            if let Some(q) =
                drawn.filter(|_| self.motion && !self.reduce_motion && !self.spill_check)
            {
                self.leaving.push((q, self.now));
            }
        }
        self.cards_last = std::mem::take(&mut self.cards_now);
        let now = self.now;
        self.leaving
            .retain(|(_, at)| now.duration_since(*at).as_secs_f32() < CARD_OUT);
        for (q, at) in &self.leaving {
            let t = now.duration_since(*at).as_secs_f32() / CARD_OUT;
            let k = t * t;
            let (ax, ay) = anchor_of(q);
            overlay.extend(
                scaled_about(q, ax, ay, 1.0 - (1.0 - CARD_TO) * k)
                    .into_iter()
                    .map(|q| q.faded(1.0 - k)),
            );
        }
        if !self.leaving.is_empty() {
            let next = now + Duration::from_millis(16);
            self.next_at = Some(self.next_at.map_or(next, |a| a.min(next)));
        }
        self.tops = tops;
        self.rects = std::mem::take(&mut self.rects_now);
        if self.a11y_wanted {
            crate::a11y::name_from_texts(&mut self.nodes_now, &self.texts_now);
        }
        self.nodes = std::mem::take(&mut self.nodes_now);
        // (what was asked of a node is done, or its node is gone)
        self.activate = None;
        self.nudge = None;
        self.set_to = None;
        if self
            .kb
            .is_some_and(|k| !self.nodes.iter().any(|n| n.id == k))
        {
            self.kb = None;
        }
        if self.spill_check {
            let sc = self.scale;
            for q in &overlay {
                let Some(b) = q.shown_bounds() else { continue };
                let b = [b[0] / sc, b[1] / sc, b[2] / sc, b[3] / sc];
                if !blocking.iter().any(|r| holds(*r, b)) {
                    self.spills
                        .push(format!("overlay drawn outside every pop-up: {b:?}"));
                }
            }
        }
        quads.extend(overlay);
        quads.extend(tips);
        // a press outside every overlay closes what was open (and that press reaches nothing)
        let p = self.pointer;
        if (p.pressed || p.context)
            && self.open == open_before
            && open_before.is_some()
            && !self.blocking.iter().any(|b| b.contains(p.x, p.y))
        {
            self.closed_by_press = self.open.map(|o| o.id);
            self.open = None;
            self.shown.clear();
        }
        // a menu or pop-up nothing drew this pass (the card or bar that opened it has gone)
        // closes with it: left open, unseen, it blocked the canvas and came back with the
        // card (#1156)
        if open_before.is_some() && self.open == open_before && !self.open_seen.get() {
            self.open = None;
        }
        self.blocking = blocking;
        // hovering: when it started (for tooltips)
        match (hovered_any, self.hover) {
            (Some(id), Some((h, _))) if h == id => {}
            (Some(id), _) => self.hover = Some((id, self.now)),
            (None, _) => self.hover = None,
        }
        // (pressed: no tooltip for it till the pointer leaves it)
        if self.pointer.pressed
            && let Some((h, _)) = self.hover
        {
            self.tip_pressed = Some(h);
        } else if self.tip_pressed != self.hover.map(|h| h.0) {
            self.tip_pressed = None;
        }
        let p = &mut self.pointer;
        if p.released {
            self.held = None;
            self.closed_by_press = None;
        }
        (p.pressed, p.released, p.context, p.scroll) = (false, false, false, 0.0);
        self.keys.clear();
        if quads == self.shown {
            return None;
        }
        self.shown = quads.clone();
        Some(quads)
    }

    /// What's on screen now (device pixels): to draw again when the window needs a frame
    /// though nothing changed (a resize, a new monitor).
    pub fn shown(&self) -> &[Quad] {
        &self.shown
    }

    /// Whether the last pass asked for the left-right arrows as the pointer.
    pub fn resize_cursor(&self) -> bool {
        self.resize_cursor
    }

    /// Where the open menu's submenu was last drawn (logical px), for checks: its choices
    /// are 32 tall, 6 in.
    pub fn submenu_shown(&self) -> Option<Rect> {
        self.sub_shown
    }

    /// When the next pass is due even without input (a tooltip about to show), if ever.
    pub fn next_pass_at(&self) -> Option<Instant> {
        // while the system's fonts load: a look when it's calm, then every quarter second
        let fonts = self.text.fonts_loading().then(|| {
            (self.last_input + FONTS_JOIN_WHEN_CALM).max(self.now + Duration::from_millis(250))
        });
        match (self.next_at, fonts) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

/// A picture in the atlas: its pixels' hash, its size, and its place (texture coordinates).
type Picture = (u64, u32, u32, Option<[f32; 4]>);

/// One pass: widgets are placed and drawn into it.
pub struct Frame<'a> {
    /// while a card's padding is checked: the card, which hairlines may reach
    hairlines_ok: Option<Rect>,
    /// what [`Frame::pinned`] drew inside a scrolling area (its quads' ranges in `quads` and
    /// in `overlay`): not clipped to it
    pinned: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
    /// inside a scrolling area: whether the pointer was inside before the area cut it off
    inside_unscrolled: Option<bool>,
    /// the card being drawn in [`Frame::overlay`], named by its `window/…` area: it slides
    /// in and out
    window_name: Option<String>,
    ui: &'a mut Ui,
    r: &'a mut dyn Atlas,
    quads: Vec<Quad>,
    overlay: Vec<Quad>,
    /// What menus and pop-ups drew, by depth (index 0: depth 1): drawn over the overlay, the
    /// deeper over the shallower, so a menu opened from a card shows over the rest of that
    /// card, whatever the card draws after it.
    top: Vec<Vec<Quad>>,
    /// tooltips: drawn over everything, after the overlay's last card and menu (#1147)
    tips: Vec<Quad>,
    /// The menus and pop-ups this pass, with their depth.
    tops: Vec<(Rect, u32)>,
    /// How deep in menus and pop-ups what's being drawn is (0: neither).
    depth: u32,
    blocking: Vec<Rect>,
    /// each overlay drawn this pass: where its blocked areas start and end
    overlay_calls: Vec<(usize, usize)>,
    /// the overlay being drawn now (its place in `overlay_calls`)
    overlay_k: Option<usize>,
    areas: Vec<Area>,
    in_overlay: bool,
    hovered_any: Option<Id>,
}

impl Frame<'_> {
    pub fn theme(&self) -> Theme {
        self.ui.theme
    }

    /// How many quads are drawn so far (overlays aside): to draw something else (the
    /// canvas) between those and what comes after.
    pub fn mark(&self) -> usize {
        self.quads.len()
    }

    /// Where the next quad goes in the list being drawn (the overlay's in an overlay): for
    /// [`Frame::clip_from`].
    pub fn here(&self) -> usize {
        if self.in_overlay {
            self.overlay.len()
        } else {
            self.quads.len()
        }
    }

    /// Draw with `build`, its controls reached by the pointer only inside `r` (a scrolled
    /// part drawn by hand: rows scrolled out of view, clipped away, take no clicks).
    pub fn reach_only_in(&mut self, r: Rect, build: impl FnOnce(&mut Self)) {
        let saved = self.ui.pointer;
        if !r.contains(saved.x, saved.y) {
            self.ui.pointer.inside = false;
        }
        build(self);
        self.ui.pointer.inside = saved.inside;
    }

    /// Clips what was drawn since [`Frame::here`] gave `start` to `r` (logical).
    pub fn clip_from(&mut self, start: usize, r: Rect) {
        let sc = self.s();
        let clip = [r.x * sc, r.y * sc, r.right() * sc, r.bottom() * sc];
        let list = if self.in_overlay {
            &mut self.overlay
        } else {
            &mut self.quads
        };
        for q in list.iter_mut().skip(start) {
            *q = q.clip(clip);
        }
    }

    /// Fades what was drawn since [`Frame::here`] gave `start`: `k` as opaque (0 → 1).
    pub fn fade_from(&mut self, start: usize, k: f32) {
        let list = if self.in_overlay {
            &mut self.overlay
        } else {
            &mut self.quads
        };
        for q in list.iter_mut().skip(start) {
            *q = q.faded(k);
        }
    }

    /// Moves what was drawn since [`Frame::here`] gave `start` by (`dx`, `dy`) (logical): a
    /// card sliding in.
    pub fn shift_from(&mut self, start: usize, dx: f32, dy: f32) {
        let sc = self.s();
        let list = if self.in_overlay {
            &mut self.overlay
        } else {
            &mut self.quads
        };
        for q in list.iter_mut().skip(start) {
            *q = q.moved(dx * sc, dy * sc);
        }
    }

    /// The pointer, as this pass sees it.
    pub fn pointer(&self) -> Pointer {
        self.ui.pointer
    }

    /// The keys pressed since the last pass that nothing has taken yet (a focused text
    /// field takes the ones it types with).
    pub fn keys(&self) -> &[Key] {
        &self.ui.keys
    }

    /// Logical → device pixels (for clipping in device pixels, say).
    pub fn scale(&self) -> f32 {
        self.ui.scale
    }

    /// A text field has the keyboard (shortcuts should leave letters alone).
    pub fn typing(&self) -> bool {
        self.ui.focus.is_some()
    }

    /// Take a key pressed since the last pass, by name (case aside), with or without Ctrl:
    /// a shortcut handled here, so nothing else acts on it. True if it was pressed.
    pub fn take_key(&mut self, name: &str, ctrl: bool) -> bool {
        let i = self
            .ui
            .keys
            .iter()
            .position(|k| k.name.eq_ignore_ascii_case(name) && k.ctrl == ctrl && !k.alt);
        i.map(|i| self.ui.keys.remove(i)).is_some()
    }

    /// As [`Self::take_key`] without Ctrl, Alt or Shift (a letter's own shortcut: Shift and
    /// the letter is another's).
    pub fn take_plain_key(&mut self, name: &str) -> bool {
        let i = self
            .ui
            .keys
            .iter()
            .position(|k| k.name.eq_ignore_ascii_case(name) && !k.ctrl && !k.alt && !k.shift);
        i.map(|i| self.ui.keys.remove(i)).is_some()
    }

    /// As [`Self::take_key`], with Alt held (and not Ctrl).
    pub fn take_alt_key(&mut self, name: &str) -> bool {
        let i = self
            .ui
            .keys
            .iter()
            .position(|k| k.name.eq_ignore_ascii_case(name) && k.alt && !k.ctrl);
        i.map(|i| self.ui.keys.remove(i)).is_some()
    }

    /// As [`Self::take_key`], with Shift held (and neither Ctrl nor Alt).
    pub fn take_shift_key(&mut self, name: &str) -> bool {
        let i = self
            .ui
            .keys
            .iter()
            .position(|k| k.name.eq_ignore_ascii_case(name) && k.shift && !k.ctrl && !k.alt);
        i.map(|i| self.ui.keys.remove(i)).is_some()
    }

    /// As [`Self::take_key`], with Ctrl and Shift held (and not Alt).
    pub fn take_ctrl_shift_key(&mut self, name: &str) -> bool {
        let i = self
            .ui
            .keys
            .iter()
            .position(|k| k.name.eq_ignore_ascii_case(name) && k.shift && k.ctrl && !k.alt);
        i.map(|i| self.ui.keys.remove(i)).is_some()
    }

    /// The pointer shown as left-right arrows this pass (over a grip dragged sideways).
    pub fn want_resize_cursor(&mut self) {
        self.ui.resize_cursor = true;
    }

    /// The modifier keys held down now.
    pub fn mods(&self) -> Held {
        self.ui.mods
    }

    /// Draw with `build` above everything (as menus and pop-ups are). Mark the area it
    /// covers with [`Frame::block`] so the pointer there is its.
    pub fn overlay(&mut self, build: impl FnOnce(&mut Self)) {
        let was = self.in_overlay;
        self.in_overlay = true;
        let start = self.overlay.len();
        let outer = self.window_name.take();
        let k = self.overlay_calls.len();
        self.overlay_calls
            .push((self.blocking.len(), self.blocking.len()));
        let outer_k = self.overlay_k.replace(k);
        build(self);
        self.overlay_calls[k].1 = self.blocking.len();
        self.overlay_k = outer_k;
        // (a card named in it, `window/…`: it slides in, and out when it's put away)
        if let Some(name) = self.window_name.take() {
            self.card_motion(&name, start);
        }
        self.window_name = outer;
        self.in_overlay = was;
    }

    /// Whether what's drawn now goes over everything (a pop-up, a card, a menu): pop-ups
    /// have their own look (squarer buttons, full-width choices).
    pub fn in_overlay(&self) -> bool {
        self.in_overlay
    }

    /// The card being drawn moves itself (it slides its own way): [`Frame::overlay`]
    /// leaves it be.
    pub fn own_motion(&mut self) {
        self.window_name = None;
    }

    /// The card or pop-up `name`, drawn since `start` (in the list being drawn): for the
    /// first moments after it appears it rises into place and fades in (Reduce motion: at
    /// once), and what it drew is kept so it slides out when it's put away.
    pub fn card_motion(&mut self, name: &str, start: usize) {
        let key = id(name);
        let now = self.ui.now;
        let seen = self.ui.cards_last.contains_key(&key) || self.ui.cards_now.contains_key(&key);
        let at = if seen {
            *self.ui.cards_at.entry(key).or_insert(now)
        } else {
            self.ui.cards_at.insert(key, now);
            now
        };
        let list = if self.in_overlay {
            &self.overlay
        } else {
            &self.quads
        };
        let start = start.min(list.len());
        let drawn = list[start..].to_vec();
        self.ui.cards_now.insert(key, drawn);
        if !self.ui.motion || self.ui.reduce_motion || self.ui.spill_check {
            return;
        }
        let t = now.duration_since(at).as_secs_f32() / CARD_IN;
        if t < 1.0 {
            let k = 1.0 - (1.0 - t).powi(3);
            let list = if self.in_overlay {
                &mut self.overlay
            } else {
                &mut self.quads
            };
            let (ax, ay) = anchor_of(&list[start..]);
            let grown = scaled_about(&list[start..], ax, ay, CARD_FROM + (1.0 - CARD_FROM) * k);
            list.truncate(start);
            list.extend(grown);
            self.fade_from(start, k);
            self.again_at(now + Duration::from_millis(16));
        }
    }

    /// The pointer over `rect` belongs to what's drawn there in the overlay.
    pub fn block(&mut self, rect: Rect) {
        self.blocking.push(rect);
    }

    /// What was drawn over everything at the last pass (menus, pop-ups, cards), logical.
    pub fn blocks_last_pass(&self) -> &[Rect] {
        &self.ui.blocking
    }

    /// Whether something drawn over everything at the last pass covered all of `r` (a
    /// modal window's dimmed backdrop over the whole window).
    pub fn covered_last_pass(&self, r: Rect) -> bool {
        self.ui.blocking.iter().any(|b| {
            b.x <= r.x + 0.5
                && b.y <= r.y + 0.5
                && b.right() >= r.right() - 0.5
                && b.bottom() >= r.bottom() - 0.5
        })
    }

    /// What's open over everything so far this pass (menus, pop-ups, cards), logical.
    pub fn overlays_now(&self) -> &[Rect] {
        &self.blocking
    }

    fn s(&self) -> f32 {
        self.ui.scale
    }

    /// Draw a quad given in logical pixels (above what's drawn so far; in an overlay, above
    /// everything).
    pub fn put(&mut self, q: Quad) {
        let q = q.scaled(self.s());
        if self.in_overlay {
            self.overlay.push(q)
        } else {
            self.quads.push(q)
        }
    }

    /// Lay text out (logical sizes) for measuring and drawing.
    pub fn lay_out(&mut self, text: &str, style: &Style, max_width: Option<f32>) -> Laid {
        let s = self.s();
        let mut st = *style;
        st.size *= s;
        let laid = self
            .ui
            .text
            .lay_out(self.r, text, &st, max_width.map(|w| w * s));
        Laid {
            width: laid.width / s,
            height: laid.height / s,
            quads: laid.quads,
            text: text.to_string(),
        }
    }

    /// Draw laid-out text with its top-left at (x, y), logical pixels.
    pub fn put_text(&mut self, laid: &Laid, x: f32, y: f32) {
        if self.ui.a11y_wanted && !laid.text.is_empty() {
            self.ui
                .texts_now
                .push((Rect::new(x, y, laid.width, laid.height), laid.text.clone()));
        }
        let s = self.s();
        let (dx, dy) = ((x * s).round(), (y * s).round());
        let qs = laid.quads.iter().map(|q| q.moved(dx, dy));
        if self.in_overlay {
            self.overlay.extend(qs)
        } else {
            self.quads.extend(qs)
        }
    }

    // ---- layout ----

    /// Space for a widget `w` × `h` in the current area (a column: full width when `w` is
    /// 0; a row: full height when `h` is 0).
    pub fn alloc(&mut self, w: f32, h: f32) -> Rect {
        let a = self.areas.last_mut().expect("an area");
        let r = a.rect;
        match a.dir {
            Dir::Column => {
                let w = if w <= 0.0 { r.w } else { w };
                let y = if a.from_end {
                    r.y + r.h - a.end - h
                } else {
                    r.y + a.start
                };
                if a.from_end {
                    a.end += h + a.gap
                } else {
                    a.start += h + a.gap
                }
                Rect::new(r.x, y, w, h)
            }
            Dir::Row => {
                let h = if h <= 0.0 { r.h } else { h };
                let x = if a.from_end {
                    r.x + r.w - a.end - w
                } else {
                    r.x + a.start
                };
                if a.from_end {
                    a.end += w + a.gap
                } else {
                    a.start += w + a.gap
                }
                Rect::new(x, r.y + (r.h - h) / 2.0, w, h)
            }
        }
    }

    /// What's left of the current area.
    pub fn remaining(&self) -> Rect {
        let a = self.areas.last().expect("an area");
        match a.dir {
            Dir::Column => Rect::new(
                a.rect.x,
                a.rect.y + a.start,
                a.rect.w,
                (a.rect.h - a.start - a.end).max(0.0),
            ),
            Dir::Row => Rect::new(
                a.rect.x + a.start,
                a.rect.y,
                (a.rect.w - a.start - a.end).max(0.0),
                a.rect.h,
            ),
        }
    }

    fn within(&mut self, rect: Rect, dir: Dir, gap: f32, build: impl FnOnce(&mut Self)) {
        self.areas.push(Area {
            rect,
            dir,
            gap,
            start: 0.0,
            end: 0.0,
            from_end: false,
        });
        build(self);
        self.areas.pop();
    }

    /// Lay widgets out in `rect` in a column (`gap` apart).
    pub fn column_in(&mut self, rect: Rect, gap: f32, build: impl FnOnce(&mut Self)) {
        self.within(rect, Dir::Column, gap, build);
    }

    /// Lay widgets out in `rect` in a row (`gap` apart).
    pub fn row_in(&mut self, rect: Rect, gap: f32, build: impl FnOnce(&mut Self)) {
        self.within(rect, Dir::Row, gap, build);
    }

    /// A row `h` tall; its widgets go left to right (after [`Frame::then_right`], right to
    /// left from the end).
    pub fn row(&mut self, h: f32, build: impl FnOnce(&mut Self)) {
        let rect = self.alloc(0.0, h);
        let gap = self.ui.theme.gap;
        self.within(rect, Dir::Row, gap, build);
    }

    /// From here on in this area, widgets are placed from its end.
    pub fn then_right(&mut self) {
        if let Some(a) = self.areas.last_mut() {
            a.from_end = true;
        }
    }

    /// A white card with the design's corners and soft shadow; its content in a column.
    pub fn card(&mut self, rect: Rect, build: impl FnOnce(&mut Self)) {
        let t = self.ui.theme;
        self.put(
            Quad::rect(rect.x + 2.0, rect.y + 6.0, rect.w, rect.h, t.shadow(0.08))
                .radius(t.card_radius)
                .shadow(14.0),
        );
        self.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card).radius(t.card_radius));
        let inner = rect.inset(t.pad);
        self.within(inner, Dir::Column, t.gap * 1.5, build);
    }

    // ---- interaction ----

    fn pointer_free(&self) -> bool {
        let p = self.ui.pointer;
        (self.in_overlay || !self.ui.blocking.iter().any(|b| b.contains(p.x, p.y)))
            && !self.under_top(p.x, p.y)
            && !self.covered_later(p.x, p.y)
    }

    /// Whether (`x`, `y`) is under a window or card of the overlay drawn after what's being
    /// drawn now (at the last pass): a card's controls under a window opened over it take
    /// no clicks through it. (Menus and pop-ups: [`Frame::under_top`].)
    fn covered_later(&self, x: f32, y: f32) -> bool {
        if !self.in_overlay || self.depth > 0 {
            return false;
        }
        let n = self.blocking.len();
        // (its own card's area doesn't cover it, blocked before or after it's drawn: only
        // what later overlays drew, #1106)
        let own = self
            .overlay_k
            .and_then(|k| self.ui.overlay_calls.get(k))
            .copied()
            .unwrap_or((0, 0));
        self.ui
            .blocking
            .iter()
            .enumerate()
            .skip(n)
            .any(|(i, b)| !(own.0..own.1).contains(&i) && b.contains(x, y))
    }

    /// Whether (`x`, `y`) is under a menu or pop-up drawn over what's being drawn now (at the
    /// last pass): a card's controls under the menu that card opened.
    fn under_top(&self, x: f32, y: f32) -> bool {
        self.ui
            .tops
            .iter()
            .any(|(r, d)| *d > self.depth && r.contains(x, y))
    }

    /// Starts drawing a menu or pop-up: it goes over the rest of the overlay. Gives what
    /// [`Frame::end_top`] wants.
    fn begin_top(&mut self) -> usize {
        self.depth += 1;
        self.overlay.len()
    }

    /// Ends the menu or pop-up [`Frame::begin_top`] started (`rects`: where it shows).
    fn end_top(&mut self, from: usize, rects: &[Rect]) {
        let d = self.depth.max(1);
        let from = from.min(self.overlay.len());
        let drawn: Vec<Quad> = self.overlay.drain(from..).collect();
        while self.top.len() < d as usize {
            self.top.push(Vec::new());
        }
        self.top[d as usize - 1].extend(drawn);
        self.tops.extend(rects.iter().map(|r| (*r, d)));
        self.depth -= 1;
    }

    /// Hover, press, click and right-click on `rect` for the widget `id` (custom widgets).
    pub fn interact(&mut self, id: Id, rect: Rect) -> Response {
        self.ui.rects_now.insert(id, rect);
        // under a window or menu drawn over it: out of the keyboard's reach
        let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let blocked = (!self.in_overlay && self.ui.blocking.iter().any(|b| b.contains(cx, cy)))
            || self.under_top(cx, cy)
            || self.covered_later(cx, cy);
        let mut node = Node::new(id, Role::Generic, rect);
        node.blocked = blocked;
        node.focusable = !blocked;
        self.ui.nodes_now.push(node);
        // pressed from the keyboard or by a screen reader
        if self.ui.activate == Some(id) && !blocked {
            self.ui.activate = None;
            return Response {
                clicked: true,
                ..Response::default()
            };
        }
        let p = self.ui.pointer;
        let over = p.inside && rect.contains(p.x, p.y) && self.pointer_free();
        if over && p.pressed {
            self.ui.held = Some(id);
        }
        if over {
            self.hovered_any = Some(id);
        }
        let held = self.ui.held == Some(id);
        Response {
            hovered: over,
            held: held && p.down,
            clicked: held && p.released && over,
            context: over && p.context,
            changed: false,
        }
    }

    /// This pass's node for `id` (the last made), to say what it is.
    pub fn node(&mut self, id: Id) -> Option<&mut Node> {
        self.ui.nodes_now.iter_mut().rev().find(|n| n.id == id)
    }

    /// Names the widgets drawn so far this pass that have no name yet, from `named` (by
    /// id): a table of the app's icon-only widgets.
    pub fn name_nodes(&mut self, named: impl Fn(Id) -> Option<(Role, String)>) {
        for n in self.ui.nodes_now.iter_mut().filter(|n| n.name.is_empty()) {
            if let Some((role, name)) = named(n.id) {
                n.name = name;
                if n.role == Role::Generic {
                    n.role = role;
                    n.focusable = role.interactive() && !n.blocked;
                }
            }
        }
    }

    /// Whether the keyboard's ring shows (Tab is being used to move round).
    pub fn keyboard_shown(&self) -> bool {
        self.ui.kb_shown
    }

    /// Says what the widget `name` drawn this pass is, for assistive technology: its role
    /// and name (a name shown nowhere, as an icon's).
    pub fn describe(&mut self, name: &str, role: Role, label: &str) {
        if let Some(n) = self.node(id(name)) {
            n.role = role;
            n.focusable = role.interactive() && !n.blocked;
            if !label.is_empty() {
                n.name = label.to_string();
            }
        }
    }

    /// A node for something drawn that isn't clicked (a heading, a picture), for
    /// assistive technology.
    pub fn describe_area(&mut self, name: &str, role: Role, label: &str, rect: Rect) {
        let mut n = Node::new(id(name), role, rect);
        n.name = label.to_string();
        self.ui.nodes_now.push(n);
    }

    /// The keyboard's ring round its node, while the keyboard is used.
    fn focus_ring(&mut self) {
        let Some(k) = self.ui.kb.filter(|_| self.ui.kb_shown) else {
            return;
        };
        let Some(r) = self
            .ui
            .nodes_now
            .iter()
            .rev()
            .find(|n| n.id == k)
            .map(|n| n.rect)
        else {
            return;
        };
        let t = self.ui.theme;
        let was = self.in_overlay;
        self.in_overlay = true;
        self.put(
            Quad::rect(
                r.x - 3.0,
                r.y - 3.0,
                r.w + 6.0,
                r.h + 6.0,
                alpha(t.coral, 0.0),
            )
            .radius(10.0)
            .border(2.5, t.focus),
        );
        self.in_overlay = was;
    }

    // ---- widgets ----

    pub fn label(&mut self, text: &str) {
        let t = self.ui.theme;
        let laid = self.lay_out(text, &Style::body(t.text, t.ink), None);
        let r = self.alloc(laid.width, laid.height);
        self.put_text(&laid, r.x, r.y);
    }

    pub fn heading(&mut self, text: &str) {
        let t = self.ui.theme;
        let laid = self.lay_out(text, &Style::display(t.heading, t.ink).weight(800), None);
        let r = self.alloc(laid.width, laid.height);
        self.put_text(&laid, r.x, r.y);
        self.describe_area(&format!("heading/{text}"), Role::Heading, text, r);
    }

    pub fn button(&mut self, name: &str, text: &str, kind: Kind) -> Response {
        let t = self.ui.theme;
        let fg = if kind == Kind::Primary {
            t.on_coral
        } else {
            t.ink
        };
        let laid = self.lay_out(text, &Style::body(t.text, fg).weight(600), None);
        let rect = self.alloc(laid.width + 2.0 * 18.0, t.control_height);
        let res = self.interact(id(name), rect);
        self.describe(name, Role::Button, text);
        let base = match kind {
            Kind::Primary => t.coral,
            Kind::Secondary => t.line,
            Kind::Ghost => alpha(t.line, 0.0),
        };
        let fill = if res.held {
            mix(base, t.ink, 0.18)
        } else if res.hovered {
            if kind == Kind::Ghost {
                t.line
            } else {
                mix(base, t.card, 0.12)
            }
        } else {
            base
        };
        // (in a pop-up: squarer, as the design's; a button that takes something away is
        // outlined in red)
        let radius = if self.in_overlay {
            12.0
        } else {
            t.control_height / 2.0
        };
        let danger = self.in_overlay && kind != Kind::Primary && is_danger(text);
        let q = Quad::rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            if danger { alpha(fill, 0.0) } else { fill },
        )
        .radius(radius);
        self.put(if danger {
            q.border(1.5, danger_colour(&t))
        } else {
            q
        });
        let laid = if danger {
            self.lay_out(
                text,
                &Style::body(t.text, danger_colour(&t)).weight(600),
                None,
            )
        } else {
            laid
        };
        self.put_text(
            &laid,
            rect.x + (rect.w - laid.width) / 2.0,
            rect.y + (rect.h - laid.height) / 2.0,
        );
        res
    }

    /// An icon (an SVG path in a 24 × 24 box, drawn as a 2 px line, as the design's icons)
    /// at `size`, in `color`.
    pub fn icon(&mut self, path: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
        self.icon_stroked(path, x, y, size, color, 2.0);
    }

    /// An icon put in the atlas (as [`Frame::icon_stroked`] draws it), for quads made
    /// outside the pass (the pointer's tool cursor): its place in the atlas and its side in
    /// device pixels; none when the atlas has no room.
    pub fn icon_uv(&mut self, path: &str, size: f32, stroke: f32) -> Option<([f32; 4], u32)> {
        let px = (size * self.s()).round().max(1.0) as u32;
        let key = (format!("{path}|{stroke}"), px);
        let uv = match self.ui.icons.get(&key) {
            Some(uv) => *uv,
            None => {
                let uv = raster_icon(path, px, stroke)
                    .and_then(|rgba| self.ui.text.place(self.r, px, px, &rgba));
                self.ui.icons.insert(key, uv);
                uv
            }
        };
        uv.map(|uv| (uv, px))
    }

    /// An icon with its line `stroke` wide (in the 24 × 24 box; the design's are 2 to 2.2).
    pub fn icon_stroked(
        &mut self,
        path: &str,
        x: f32,
        y: f32,
        size: f32,
        color: [f32; 4],
        stroke: f32,
    ) {
        let Some((uv, px)) = self.icon_uv(path, size, stroke) else {
            return;
        };
        {
            let s = self.s();
            let q = Quad::glyph(
                (x * s).round(),
                (y * s).round(),
                px as f32,
                px as f32,
                uv,
                color,
            );
            if self.in_overlay {
                self.overlay.push(q)
            } else {
                self.quads.push(q)
            }
        }
    }

    /// A small picture (straight RGBA8, `w` × `h`) shown in `r`, one quad: it's kept in the
    /// atlas under `key` and put there again only when its pixels change (in the same place
    /// while its size doesn't).
    pub fn picture(&mut self, key: &str, w: u32, h: u32, rgba: &[u8], r: Rect) {
        self.picture_faded(key, w, h, rgba, r, 1.0);
    }

    /// [`Frame::picture`], `opacity` opaque (a screen fading out).
    pub fn picture_faded(&mut self, key: &str, w: u32, h: u32, rgba: &[u8], r: Rect, opacity: f32) {
        self.picture_clipped(key, w, h, rgba, r, opacity, None);
    }

    /// [`Frame::picture_faded`], only what's inside `clip` ([x0, y0, x1, y1]) showing.
    #[allow(clippy::too_many_arguments)]
    pub fn picture_clipped(
        &mut self,
        key: &str,
        w: u32,
        h: u32,
        rgba: &[u8],
        r: Rect,
        opacity: f32,
        clip: Option<[f32; 4]>,
    ) {
        if let Some(uv) = self.picture_uv(key, w, h, rgba) {
            let q = Quad::image(r.x, r.y, r.w, r.h, uv, opacity);
            self.put(match clip {
                Some(c) => q.clip(c),
                None => q,
            });
        }
    }

    /// A picture (straight RGBA8, `w` × `h`) put in the atlas under `key` (again only when
    /// its pixels change, in the same place while its size doesn't), not drawn: where it is
    /// there (u0, v0, u1, v1), for a quad of its own (None: it didn't fit).
    pub fn picture_uv(&mut self, key: &str, w: u32, h: u32, rgba: &[u8]) -> Option<[f32; 4]> {
        if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
            return None;
        }
        // FNV-1a over the pixels: cheap enough for thumbnails every pass
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for c in rgba.chunks(8) {
            let mut v = 0u64;
            for (i, b) in c.iter().enumerate() {
                v |= (*b as u64) << (i * 8);
            }
            hash = (hash ^ v).wrapping_mul(0x0000_0100_0000_01b3);
        }
        let premul = || -> Vec<u8> {
            let mut out = rgba.to_vec();
            for p in out.as_chunks_mut::<4>().0 {
                let a = p[3] as u32;
                for c in &mut p[..3] {
                    *c = (*c as u32 * a / 255) as u8;
                }
            }
            out
        };
        match self.ui.pictures.get(key) {
            Some(&(h0, _, _, uv)) if h0 == hash => uv,
            Some(&(_, w0, h1, Some(uv))) if (w0, h1) == (w, h) => {
                // the same place, new pixels
                let n = krayumi_gpu::ATLAS_SIZE as f32;
                let (x, y) = ((uv[0] * n).round() as u32, (uv[1] * n).round() as u32);
                self.r.atlas_put(x, y, w, h, &premul());
                self.ui
                    .pictures
                    .insert(key.to_string(), (hash, w, h, Some(uv)));
                Some(uv)
            }
            _ => {
                let uv = self.ui.text.place(self.r, w, h, &premul());
                self.ui.pictures.insert(key.to_string(), (hash, w, h, uv));
                uv
            }
        }
    }

    /// Whether a picture is kept under `key` at this size (so [`Frame::picture_kept`] won't
    /// read its pixels: they needn't be made).
    pub fn picture_is_kept(&self, key: &str, w: u32, h: u32) -> bool {
        matches!(self.ui.pictures.get(key), Some(&(_, w0, h0, Some(_))) if (w0, h0) == (w, h))
    }

    /// A picture that never changes under its `key` (a new picture gets a new key): its
    /// pixels are only read the first time (or after the atlas starts over), so many can
    /// show every pass at no cost.
    pub fn picture_kept(&mut self, key: &str, w: u32, h: u32, rgba: &[u8], r: Rect) {
        if let Some(&(_, w0, h0, Some(uv))) = self.ui.pictures.get(key)
            && (w0, h0) == (w, h)
        {
            self.put(Quad::image(r.x, r.y, r.w, r.h, uv, 1.0));
            return;
        }
        self.picture(key, w, h, rgba, r);
        // (didn't fit: the atlas starts over next pass, which comes at once)
        if self.ui.text.full {
            self.ui.next_at = Some(self.ui.now);
        }
    }

    /// A value going to `target` (0 to 1) over `secs`, a step each pass (and passes asked
    /// for until it's there): for things that open and close. Starts at its target.
    pub fn eased(&mut self, name: &str, target: f32, secs: f32) -> f32 {
        let k = id(name);
        let now = Instant::now();
        let (v, t, was) = self
            .ui
            .eased
            .get(&k)
            .copied()
            .unwrap_or((target, now, target));
        // (at rest until now: it starts moving now, not from the last pass, which may have
        // been long ago, and it would have jumped to the end at once)
        let t = if v == was { now } else { t };
        let step = if secs <= 0.0 || self.ui.reduce_motion {
            1.0
        } else {
            now.saturating_duration_since(t).as_secs_f32() / secs
        };
        let v = if v < target {
            (v + step).min(target)
        } else {
            (v - step).max(target)
        };
        self.ui.eased.insert(k, (v, now, target));
        if v != target {
            self.again_at(now + std::time::Duration::from_millis(12));
        }
        v
    }

    /// A scrolled list's offset (0 to `max`): the wheel over `area` moves where it's going
    /// (`free`: the pointer is this list's), and it glides there (about 60 ms), so a notch
    /// is a smooth move rather than a jump. The offset itself is kept as the value `key`
    /// (setting it moves the list at once); where it's going as `key`/to.
    pub fn glide_scroll(&mut self, key: &str, area: Rect, max: f32, free: bool) -> f32 {
        let to_key = format!("{key}/to");
        let mut cur = self.value(key, 0.0).clamp(0.0, max);
        let had_to = self.ui.values.contains_key(&id(&to_key));
        let mut to = if had_to {
            self.value(&to_key, cur).clamp(0.0, max)
        } else {
            cur
        };
        let p = self.ui.pointer;
        if p.scroll != 0.0 && free && area.contains(p.x, p.y) {
            to = (to + p.scroll).clamp(0.0, max);
        }
        let k = id(key);
        let now = Instant::now();
        if !self.ui.smooth_scroll {
            cur = to;
        } else if (to - cur).abs() > 0.5 {
            let last = self.ui.glides.get(&k).copied().unwrap_or(now);
            // (a glide starting now moves from this pass, not one long ago)
            let dt = now.saturating_duration_since(last).as_secs_f32().min(0.05);
            let dt = if dt == 0.0 { 1.0 / 120.0 } else { dt };
            cur += (to - cur) * (1.0 - (-dt / 0.06).exp());
            if (to - cur).abs() <= 0.5 {
                cur = to;
            } else {
                self.again_at(now + Duration::from_millis(6));
            }
        } else {
            cur = to;
        }
        self.ui.glides.insert(k, now);
        self.set_value(key, cur);
        self.set_value(&to_key, to);
        cur
    }

    /// A scroll bar for the scrolled view `key` (as [`Frame::glide_scroll`] keeps it): its
    /// thumb drawn in `track` (`track.x` is its column), dragged with the pointer, and a press
    /// on the track jumps there. `view_h` is the part shown, `max` how far it scrolls.
    pub fn scroll_bar(
        &mut self,
        key: &str,
        track: Rect,
        view_h: f32,
        max: f32,
        colour: [f32; 4],
        min_h: f32,
    ) {
        if max <= 0.0 || track.h <= 0.0 {
            return;
        }
        let drag_key = format!("{key}/drag");
        let to_key = format!("{key}/to");
        let off = self.value(key, 0.0).clamp(0.0, max);
        let bar_h = (track.h * view_h / (view_h + max)).max(min_h).min(track.h);
        let room = (track.h - bar_h).max(1.0);
        let by = track.y + room * off / max;
        // (wider than it's drawn: a thin bar is easy to hit)
        let hit = Rect::new(track.x - 5.0, track.y, track.w + 10.0, track.h);
        let res = self.interact(id(&format!("{key}/bar")), hit);
        // (named for screen readers: it's dragged like a slider)
        self.describe(&format!("{key}/bar"), Role::Slider, "Scroll");
        let p = self.ui.pointer;
        let mut grab = self.value(&drag_key, -1.0);
        if p.pressed && res.hovered {
            // (on the thumb: held where it was grabbed; on the track: its middle jumps there)
            grab = if (by..by + bar_h).contains(&p.y) {
                p.y - by
            } else {
                bar_h / 2.0
            };
            self.set_value(&drag_key, grab);
        }
        let mut y = by;
        if grab >= 0.0 {
            if p.down {
                y = (p.y - grab).clamp(track.y, track.y + room);
                let to = (y - track.y) / room * max;
                self.set_value(key, to);
                self.set_value(&to_key, to);
                self.again_at(Instant::now());
            } else {
                self.set_value(&drag_key, -1.0);
                grab = -1.0;
            }
        }
        let shown = if grab >= 0.0 || res.hovered {
            alpha(colour, (colour[3] * 1.8).min(1.0))
        } else {
            colour
        };
        let w = if grab >= 0.0 || res.hovered {
            track.w + 2.0
        } else {
            track.w
        };
        self.put(Quad::rect(track.x - (w - track.w) / 2.0, y, w, bar_h, shown).radius(w / 2.0));
    }

    /// Asks for another pass at `at` (or sooner, if one was asked for already): work done
    /// elsewhere (pictures drawn off the thread) shows then.
    pub fn again_at(&mut self, at: Instant) {
        self.ui.next_at = Some(self.ui.next_at.map_or(at, |n| n.min(at)));
    }

    /// A square icon button (`size` logical px); `on` shows it picked. Its `label` shows as
    /// a tooltip after a moment's hover.
    pub fn icon_button(
        &mut self,
        name: &str,
        path: &str,
        label: &str,
        on: bool,
        dark: bool,
    ) -> Response {
        let t = self.ui.theme;
        let size = 34.0;
        let rect = self.alloc(size, size);
        let res = self.interact(id(name), rect);
        self.describe(name, Role::Button, label);
        if let Some(n) = self.node(id(name)) {
            n.selected = Some(on);
        }
        let (bg, fg) = match (dark, on) {
            (true, true) => (t.on_dark, t.ink),
            (true, false) => (
                if res.hovered {
                    mix(t.dark_raised, t.on_dark, 0.12)
                } else {
                    t.dark_raised
                },
                t.on_dark,
            ),
            (false, true) => (t.ink, t.card),
            (false, false) => (
                if res.hovered {
                    t.line
                } else {
                    alpha(t.line, 0.0)
                },
                t.ink,
            ),
        };
        self.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, bg).radius(9.0));
        self.icon(path, rect.x + 8.0, rect.y + 8.0, 18.0, fg);
        if res.hovered {
            self.tooltip(id(name), label, rect);
        }
        res
    }

    /// A tooltip under `anchor`, once the pointer has rested on `owner` a moment.
    pub fn tooltip(&mut self, owner: Id, text: &str, anchor: Rect) {
        if !self.ui.tooltips {
            return;
        }
        // (a menu open: a tooltip under it, its button's, was left half hidden, #1115; the
        // menu's own tooltips, drawn in it, still show)
        if self.ui.open.is_some() && self.depth == 0 {
            return;
        }
        let Some((h, since)) = self.ui.hover else {
            // the hover starts this pass: the tooltip is due after the delay
            self.ui.next_at = Some(self.ui.now + TOOLTIP_DELAY);
            return;
        };
        if h != owner {
            self.ui.next_at = Some(self.ui.now + TOOLTIP_DELAY);
            return;
        }
        let due = since + TOOLTIP_DELAY;
        if self.ui.now < due {
            self.ui.next_at = Some(due);
            return;
        }
        // (pressed: it's away till the pointer leaves it, #1147)
        if self.ui.tip_pressed == Some(owner) || self.ui.pointer.down {
            return;
        }
        let t = self.ui.theme;
        let shown;
        let text = if self.ui.no_keys {
            shown = without_keys(text);
            shown.as_str()
        } else {
            text
        };
        // (on the ink: its own text colour, so it reads in the dark theme too, where the
        // ink is light)
        let laid = self.lay_out(text, &Style::body(t.small, t.on_ink).weight(500), None);
        let (w, hh) = (laid.width + 16.0, laid.height + 10.0);
        let x = anchor.x + (anchor.w - w) / 2.0;
        // under its anchor, or above it where there's no room below; always inside the
        // window
        let root = self.areas[0].rect;
        let below = anchor.bottom() + 6.0;
        let y = if below + hh > root.bottom() - 4.0 {
            anchor.y - 6.0 - hh
        } else {
            below
        };
        // (a control inside a card, #1147: beside the card, at the control's height, not
        // over the card's other rows; the side with room)
        let card = self.overlay_k.and_then(|k| {
            let from = self.overlay_calls.get(k).map_or(0, |c| c.0);
            self.blocking[from.min(self.blocking.len())..]
                .iter()
                .filter(|b| b.contains(anchor.x + anchor.w / 2.0, anchor.y + anchor.h / 2.0))
                .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
                .copied()
        });
        let (x, y) = match card {
            Some(c) if c.w > anchor.w * 1.5 => {
                let right = c.right() + 8.0;
                let x = if right + w <= root.right() - 4.0 {
                    right
                } else {
                    c.x - 8.0 - w
                };
                (x, anchor.y + (anchor.h - hh) / 2.0)
            }
            _ => (x, y),
        };
        let x = x.clamp(root.x + 4.0, (root.right() - w - 4.0).max(root.x + 4.0));
        let y = y.clamp(root.y + 4.0, (root.bottom() - hh - 4.0).max(root.y + 4.0));
        // (in its own layer over everything: a card's later rows, a menu, never cover it)
        let sc = self.s();
        self.tips
            .push(Quad::rect(x, y, w, hh, t.ink).radius(8.0).scaled(sc));
        let (dx, dy) = (((x + 8.0) * sc).round(), ((y + 5.0) * sc).round());
        self.tips.extend(laid.quads.iter().map(|q| q.moved(dx, dy)));
        if self.ui.a11y_wanted {
            self.ui.texts_now.push((
                Rect::new(x + 8.0, y + 5.0, laid.width, laid.height),
                laid.text.clone(),
            ));
        }
    }

    /// A switch with its label; clicking anywhere on it flips `on`. In a pop-up or card's
    /// column it's a whole row: the label on the left, the switch on the right.
    pub fn toggle(&mut self, name: &str, text: &str, on: &mut bool) -> Response {
        self.toggle_hint(name, text, "", on)
    }

    /// [`Frame::toggle`] with a line under its label saying what it does (`hint`; empty:
    /// none).
    pub fn toggle_hint(&mut self, name: &str, text: &str, hint: &str, on: &mut bool) -> Response {
        let t = self.ui.theme;
        // (the standard proportions, #1160)
        let (tw, th) = (51.0f32, 31.0f32);
        let room = self.remaining();
        let column = matches!(self.areas.last().map(|a| a.dir), Some(Dir::Column));
        // (a pop-up or card's column, room for it: a row, the switch on its right)
        let row = self.in_overlay && column && room.w >= 220.0;
        let text_w = if row { room.w - tw - 16.0 } else { f32::MAX };
        let laid = self.lay_out(
            text,
            &Style::body(t.text, t.ink).weight(if row { 600 } else { 400 }),
            row.then_some(text_w),
        );
        let hint_laid = (!hint.is_empty())
            .then(|| self.lay_out(hint, &Style::body(t.small + 1.0, t.subtle), Some(text_w)));
        let text_h = laid.height + hint_laid.as_ref().map_or(0.0, |h| h.height + 3.0);
        let rect = if row {
            self.alloc(room.w, th.max(text_h))
        } else {
            // (a switch alone, no words: just its own width)
            let gap = if text.is_empty() {
                0.0
            } else {
                10.0 + laid.width
            };
            self.alloc(tw + gap, th.max(text_h))
        };
        let mut res = self.interact(id(name), rect);
        if res.clicked {
            *on = !*on;
            res.changed = true;
        }
        self.describe(name, Role::Switch, text);
        if let Some(n) = self.node(id(name)) {
            n.toggled = Some(*on);
        }
        // the knob slides there with a little spring (#1160); off, a visible grey track
        let v = self.eased(&format!("{name}/knob"), if *on { 1.0 } else { 0.0 }, 0.25);
        let s = if *on {
            back_out(v)
        } else {
            1.0 - back_out(1.0 - v)
        };
        let off = if t.dark_mode {
            hex(0x4A4A52)
        } else {
            hex(0xC9C5BB)
        };
        let track = mix(off, t.coral, v.clamp(0.0, 1.0));
        let ty = rect.y + (rect.h - th) / 2.0;
        let sx = if row { rect.right() - tw } else { rect.x };
        self.put(Quad::rect(sx, ty, tw, th, track).radius(th / 2.0));
        let knob = th - 4.0;
        // (pressed: it stretches a little toward where it's going)
        let kw = if res.held { knob + 5.0 } else { knob };
        let kx = sx + 2.0 + s * (tw - kw - 4.0);
        self.put(
            Quad::rect(kx, ty + 3.0, kw, knob, t.shadow(0.18))
                .radius(knob / 2.0)
                .shadow(3.0),
        );
        // (a white knob, as the design's, on either theme's track)
        self.put(Quad::rect(kx, ty + 2.0, kw, knob, hex(0xFFFFFF)).radius(knob / 2.0));
        let lx = if row { rect.x } else { rect.x + tw + 10.0 };
        let ly = rect.y + (rect.h - text_h) / 2.0;
        self.put_text(&laid, lx, ly);
        if let Some(h) = &hint_laid {
            self.put_text(h, lx, ly + laid.height + 3.0);
        }
        res
    }

    /// A section's caption in a pop-up or card: small capitals in the quiet colour, and
    /// `right` (if any) at its end.
    pub fn caption(&mut self, text: &str, right: &str) {
        let t = self.ui.theme;
        let upper = text.to_uppercase();
        let laid = self.lay_out(&upper, &Style::body(11.0, t.subtle).weight(700), None);
        let rl = (!right.is_empty()).then(|| {
            self.lay_out(
                right,
                &Style::body(t.small + 1.0, t.subtle).weight(600),
                None,
            )
        });
        let h = laid.height.max(rl.as_ref().map_or(0.0, |l| l.height));
        let r = self.alloc(0.0, h);
        self.put_text(&laid, r.x, r.y + (h - laid.height) / 2.0);
        if let Some(l) = &rl {
            self.put_text(l, r.right() - l.width, r.y + (h - l.height) / 2.0);
        }
    }

    /// A thin line across the area: between a pop-up's sections.
    pub fn rule(&mut self) {
        let t = self.ui.theme;
        let r = self.alloc(0.0, 1.0);
        self.put(Quad::rect(r.x, r.y, r.w, 1.0, t.line));
    }

    /// Tabs as tiles, each an icon (a path in a 24 × 24 box) over its name, in one row across
    /// the area, in a well; the picked one is solid. `dots`: a small coral dot in a tile's
    /// corner (what's switched on), one per item or none.
    pub fn icon_tabs(
        &mut self,
        name: &str,
        items: &[(&str, &str)],
        picked: &mut usize,
        dots: &[bool],
    ) -> Response {
        self.icon_tabs_h(name, items, picked, dots, 74.0)
    }

    /// [`Frame::icon_tabs`] `h` tall: 60 or more, the icon over its name; less, the icon
    /// beside it (a tight card's).
    pub fn icon_tabs_h(
        &mut self,
        name: &str,
        items: &[(&str, &str)],
        picked: &mut usize,
        dots: &[bool],
        h: f32,
    ) -> Response {
        let t = self.ui.theme;
        let n = items.len().max(1);
        let well = if t.dark_mode {
            mix(t.card, t.paper, 0.6)
        } else {
            t.tablist
        };
        let side = h < 60.0;
        let rect = self.alloc(0.0, h);
        self.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, well).radius(16.0));
        let gap = 6.0;
        let inner = rect.inset(5.0);
        let tw = (inner.w - gap * (n as f32 - 1.0)) / n as f32;
        let mut res = Response::default();
        for (i, (icon, label)) in items.iter().enumerate() {
            let tile = Rect::new(inner.x + i as f32 * (tw + gap), inner.y, tw, inner.h);
            let tab_name = format!("{name}/{i}");
            let r = self.interact(id(&tab_name), tile);
            self.describe(&tab_name, Role::Tab, label);
            if let Some(nd) = self.node(id(&tab_name)) {
                nd.selected = Some(*picked == i || (r.clicked && *picked != i));
            }
            res.hovered |= r.hovered;
            if r.clicked && *picked != i {
                *picked = i;
                res.changed = true;
                res.clicked = true;
            }
            let on = *picked == i;
            let (bg, fg) = if on {
                (Some(t.ink), t.on_ink)
            } else if r.hovered {
                (Some(alpha(t.ink, 0.06)), t.ink)
            } else {
                (None, t.label)
            };
            if let Some(bg) = bg {
                self.put(Quad::rect(tile.x, tile.y, tile.w, tile.h, bg).radius(12.0));
            }
            // (the name shrinks to fit a narrow tile)
            let mut size = 12.0;
            let mut laid = self.lay_out(label, &Style::body(size, fg).weight(600), None);
            let room = if side { tile.w - 32.0 } else { tile.w - 8.0 };
            while laid.width > room && size > 9.0 {
                size -= 0.5;
                laid = self.lay_out(label, &Style::body(size, fg).weight(600), None);
            }
            if side {
                // (the icon beside the name, both centred in the tile)
                let iw = 18.0;
                let left = tile.x + (tile.w - iw - 6.0 - laid.width).max(0.0) / 2.0;
                self.icon(icon, left, tile.y + (tile.h - iw) / 2.0, iw, fg);
                self.put_text(
                    &laid,
                    left + iw + 6.0,
                    tile.y + (tile.h - laid.height) / 2.0,
                );
            } else {
                let top = tile.y + (tile.h - (22.0 + 6.0 + laid.height)) / 2.0;
                self.icon(icon, tile.x + (tile.w - 22.0) / 2.0, top, 22.0, fg);
                self.put_text(&laid, tile.x + (tile.w - laid.width) / 2.0, top + 28.0);
            }
            if dots.get(i).copied().unwrap_or(false) {
                self.put(
                    Quad::rect(tile.right() - 14.0, tile.y + 8.0, 7.0, 7.0, t.coral).radius(3.5),
                );
            }
        }
        res
    }

    /// A horizontal slider, `w` wide; dragging sets `value` between `min` and `max`.
    pub fn slider(&mut self, name: &str, value: &mut f32, min: f32, max: f32, w: f32) -> Response {
        let t = self.ui.theme;
        let rect = self.alloc(w, 28.0);
        let me = id(name);
        let mut res = self.interact(me, rect);
        // a step from the keyboard or a screen reader (a twentieth), or a value it set
        let stepped = match (self.ui.nudge, self.ui.set_to) {
            (Some((n, d)), _) if n == me => Some(*value + d * (max - min) / 20.0),
            (_, Some((n, v))) if n == me => Some(v),
            _ => None,
        };
        if let Some(v) = stepped {
            let v = v.clamp(min.min(max), max.max(min));
            if v != *value {
                *value = v;
                res.changed = true;
            }
        }
        self.describe(name, Role::Slider, "");
        if let Some(n) = self.node(me) {
            n.range = Some([*value, min, max]);
        }
        if res.held {
            let u = ((self.ui.pointer.x - rect.x) / rect.w).clamp(0.0, 1.0);
            let v = min + u * (max - min);
            if v != *value {
                *value = v;
                res.changed = true;
            }
        }
        let u = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        let cy = rect.y + rect.h / 2.0;
        self.put(Quad::rect(rect.x, cy - 2.0, rect.w, 4.0, t.line).radius(2.0));
        self.put(Quad::rect(rect.x, cy - 2.0, rect.w * u, 4.0, t.ink).radius(2.0));
        // (pressed, the thumb grows: you see you've got it, #1160)
        let k = if res.held { 24.0 } else { 18.0 };
        self.put(
            Quad::rect(rect.x + rect.w * u - k / 2.0, cy - k / 2.0, k, k, t.card)
                .radius(k / 2.0)
                .border(2.0, t.ink),
        );
        res
    }

    /// Segmented tabs; clicking one picks it.
    pub fn tabs(&mut self, name: &str, items: &[&str], picked: &mut usize) -> Response {
        // (never wider than the room it's in: a pop-up's tabs stay inside it)
        let room = self.remaining().w;
        self.tabs_within(
            name,
            items,
            picked,
            if room >= 60.0 { room } else { f32::MAX },
        )
    }

    /// [`Frame::tabs`] at most `max_w` wide: the room round each name shrinks, then the
    /// type, so they never run past it.
    pub fn tabs_within(
        &mut self,
        name: &str,
        items: &[&str],
        picked: &mut usize,
        max_w: f32,
    ) -> Response {
        let t = self.ui.theme;
        let n = items.len().max(1) as f32;
        let lay = |f: &mut Self, size: f32| -> Vec<Laid> {
            items
                .iter()
                .map(|s| f.lay_out(s, &Style::body(size, t.ink).weight(600), None))
                .collect()
        };
        let mut laid = lay(self, t.text);
        let sum = |l: &[Laid]| l.iter().map(|x| x.width).sum::<f32>();
        // (in a pop-up, as wide as its room, as the design's: the names spread out)
        let pop = self.in_overlay && max_w < f32::MAX / 2.0;
        let mut pad = ((max_w - 8.0 - sum(&laid)) / n).clamp(12.0, if pop { 400.0 } else { 32.0 });
        if sum(&laid) + pad * n + 8.0 > max_w {
            let size = (t.text * (max_w - 8.0 - 12.0 * n) / sum(&laid)).clamp(10.0, t.text);
            laid = lay(self, size);
            pad = ((max_w - 8.0 - sum(&laid)) / n).clamp(8.0, 32.0);
        }
        let widths: Vec<f32> = laid.iter().map(|l| l.width + pad).collect();
        let total: f32 = widths.iter().sum::<f32>() + 8.0;
        let rect = self.alloc(total, t.control_height);
        // (a pop-up's: a squarer well, the picked tile set into it, as the design's)
        // (a track a step over its surface; the picked segment a raised, lighter pill that
        // slides there, #1160)
        let (well, picked_bg, outer_r, inner_r) = if pop {
            (
                t.tablist,
                if t.dark_mode {
                    mix(t.tablist, t.ink, 0.14)
                } else {
                    t.card
                },
                12.0,
                9.0,
            )
        } else {
            (t.line, t.card, rect.h / 2.0, (rect.h - 8.0) / 2.0)
        };
        self.put(Quad::rect(rect.x, rect.y, rect.w, rect.h, well).radius(outer_r));
        let starts: Vec<f32> = widths
            .iter()
            .scan(rect.x + 4.0, |x, w| {
                let s = *x;
                *x += w;
                Some(s)
            })
            .collect();
        // (none picked, as when no preset matches: no pill, and nothing to slide from)
        let shown = *picked < widths.len();
        let at = if shown {
            self.eased(&format!("{name}/pill"), *picked as f32, 0.12 * n)
        } else {
            0.0
        };
        let (i0, f0) = (at.floor() as usize, at.fract());
        let i1 = (i0 + 1).min(widths.len().saturating_sub(1));
        let i0 = i0.min(widths.len().saturating_sub(1));
        if shown {
            let px = starts[i0] + (starts[i1] - starts[i0]) * f0;
            let pw = widths[i0] + (widths[i1] - widths[i0]) * f0;
            self.put(
                Quad::rect(px, rect.y + 5.0, pw, rect.h - 8.0, t.shadow(0.16))
                    .radius(inner_r)
                    .shadow(4.0),
            );
            self.put(Quad::rect(px, rect.y + 4.0, pw, rect.h - 8.0, picked_bg).radius(inner_r));
        }
        let mut res = Response::default();
        let mut x = rect.x + 4.0;
        for (i, (l, w)) in laid.iter().zip(&widths).enumerate() {
            let tab = Rect::new(x, rect.y + 4.0, *w, rect.h - 8.0);
            let tab_name = format!("{name}/{i}");
            let r = self.interact(id(&tab_name), tab);
            self.describe(&tab_name, Role::Tab, items[i]);
            if let Some(n) = self.node(id(&tab_name)) {
                n.selected = Some(*picked == i || (r.clicked && *picked != i));
            }
            res.hovered |= r.hovered;
            if r.clicked && *picked != i {
                *picked = i;
                res.changed = true;
                res.clicked = true;
            }
            if *picked == i {
                // (the pill, drawn above as it slides)
            } else if r.hovered {
                self.put(
                    Quad::rect(tab.x, tab.y, tab.w, tab.h, alpha(picked_bg, 0.5)).radius(inner_r),
                );
            }
            self.put_text(
                l,
                tab.x + (tab.w - l.width) / 2.0,
                tab.y + (tab.h - l.height) / 2.0,
            );
            x += w;
        }
        res
    }

    /// Give the text field `name` the keyboard (as a click on it would), the caret at byte
    /// `caret` of its text.
    pub fn focus(&mut self, name: &str, caret: usize) {
        self.ui.focus = Some(id(name));
        self.ui.editing.caret = caret;
    }

    /// Whether the text field `name` has the keyboard.
    pub fn has_focus(&self, name: &str) -> bool {
        self.ui.focus == Some(id(name))
    }

    /// Take the keyboard from whichever text field has it.
    pub fn unfocus(&mut self) {
        self.ui.focus = None;
    }

    /// Whether Escape took the keyboard from a text field this pass (its change is to be
    /// let go of).
    pub fn escaped(&self) -> bool {
        self.ui.escaped
    }

    /// Whether Escape was pressed this pass for what's open (a window or card made by the
    /// app, not a menu: Escape put that away first). Left with it a text field counts too.
    /// With several open it's the top one's alone (the last drawn): one press puts away one.
    /// Ask every pass, open or not pressed, so it's known which is on top.
    pub fn escape_pressed(&mut self) -> bool {
        self.ui.esc_asked += 1;
        if self.ui.esc_all {
            return true;
        }
        if !self.ui.esc_now || self.ui.esc_asked < self.ui.esc_askers {
            return false;
        }
        self.ui.esc_now = false;
        self.ui.keys.retain(|k| k.name != "Escape");
        true
    }

    /// This pass, as if Escape were pressed for what's open: the windows put away (one
    /// opened from a menu puts the others away first).
    pub fn force_escape(&mut self) {
        self.ui.esc_all = true;
    }

    /// A one-line text field, `w` wide. Clicking it focuses it; typing edits `value`
    /// (Backspace, Delete, Left, Right, Home, End; Escape or a click elsewhere leaves it).
    /// The caret doesn't blink, so a focused field draws nothing while idle.
    /// A number pad under the number field `name` at `field` (#1163, no keyboard): 1–9, 0,
    /// a point, ⌫ and ✓ (done: the field let go). Whether the value changed.
    fn number_pad(&mut self, name: &str, field: Rect, value: &mut String) -> bool {
        const K: f32 = 44.0;
        const GAP: f32 = 4.0;
        let keys = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", "⌫", "✓",
        ];
        let t = self.ui.theme;
        let win = self.window();
        let (w, h) = (3.0 * K + 4.0 * GAP, 5.0 * K + 6.0 * GAP);
        let x = field.x.min(win.right() - w - 8.0).max(win.x + 8.0);
        let y = if field.bottom() + 6.0 + h <= win.bottom() - 8.0 {
            field.bottom() + 6.0
        } else {
            (field.y - 6.0 - h).max(win.y + 8.0)
        };
        let pad = Rect::new(x, y, w, h);
        let mut changed = false;
        let mut done = false;
        self.overlay(|f| {
            f.block(pad);
            f.name_rect(&format!("{name}/pad"), pad);
            f.put(
                Quad::rect(pad.x, pad.y, pad.w, pad.h, t.surface(3))
                    .radius(14.0)
                    .border(1.0, t.line),
            );
            for (i, k) in keys.iter().enumerate() {
                // (✓ the whole last row)
                let (col, row) = (i % 3, i / 3);
                let r = if *k == "✓" {
                    Rect::new(
                        pad.x + GAP,
                        pad.y + GAP + 4.0 * (K + GAP),
                        3.0 * K + 2.0 * GAP,
                        K,
                    )
                } else {
                    Rect::new(
                        pad.x + GAP + col as f32 * (K + GAP),
                        pad.y + GAP + row as f32 * (K + GAP),
                        K,
                        K,
                    )
                };
                let kname = format!("{name}/pad/{k}");
                let res = f.interact(id(&kname), r);
                f.describe(&kname, Role::Button, k);
                let bg = if *k == "✓" {
                    t.coral
                } else if res.hovered {
                    alpha(t.ink, 0.12)
                } else {
                    alpha(t.ink, 0.06)
                };
                f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(10.0));
                let fg = if *k == "✓" { t.on_coral } else { t.ink };
                let l = f.lay_out(k, &Style::body(17.0, fg).weight(700), None);
                f.put_text(
                    &l,
                    r.x + (r.w - l.width) / 2.0,
                    r.y + (r.h - l.height) / 2.0,
                );
                if res.clicked {
                    match *k {
                        "⌫" => changed |= value.pop().is_some(),
                        "✓" => done = true,
                        "." if value.contains('.') => {}
                        d => {
                            value.push_str(d);
                            changed = true;
                        }
                    }
                }
            }
        });
        if done {
            self.ui.focus = None;
        }
        changed
    }

    pub fn text_field(
        &mut self,
        name: &str,
        value: &mut String,
        placeholder: &str,
        w: f32,
    ) -> Response {
        self.text_field_led(name, value, placeholder, w, 0.0)
    }

    /// A [`Frame::text_field`] whose text starts `lead` further in, for an icon drawn at its
    /// left (a search box's magnifier).
    pub fn text_field_led(
        &mut self,
        name: &str,
        value: &mut String,
        placeholder: &str,
        w: f32,
        lead: f32,
    ) -> Response {
        self.text_field_in(name, value, placeholder, w, lead, true)
    }

    /// A [`Frame::text_field_led`] drawn bare (`boxed` false): no box of its own, the text and
    /// caret only, for a field inside something drawn round it (a search pill).
    pub fn text_field_in(
        &mut self,
        name: &str,
        value: &mut String,
        placeholder: &str,
        w: f32,
        lead: f32,
        boxed: bool,
    ) -> Response {
        let t = self.ui.theme;
        let me = id(name);
        let rect = self.alloc(w, t.control_height);
        let mut res = self.interact(me, rect);
        if let Some(n) = self.node(me) {
            n.role = Role::TextInput;
            n.name = placeholder.to_string();
            n.value = Some(value.clone());
        }
        let p = self.ui.pointer;
        if res.clicked || (res.hovered && p.pressed) {
            if self.ui.focus != Some(me) {
                self.ui.editing.caret = value.len();
            }
            self.ui.editing.all = false;
            self.ui.focus = Some(me);
            // (Tab from here goes on from this field)
            self.ui.kb = Some(me);
        } else if p.pressed
            && self.pointer_free()
            && !rect.contains(p.x, p.y)
            && self.ui.focus == Some(me)
        {
            self.ui.focus = None;
        }
        // no keyboard (#1163): a number is changed by dragging across its field, or typed on
        // a number pad under it
        if self.ui.no_keys && is_number(value) {
            let (kx, kv) = (format!("{name}/drag-x"), format!("{name}/drag-v"));
            if res.hovered && p.pressed {
                self.set_value(&kx, p.x);
                self.set_value(&kv, value.trim().parse::<f32>().unwrap_or(0.0));
            } else if res.held && p.down {
                let (x0, v0) = (self.value(&kx, p.x), self.value(&kv, 0.0));
                let dx = p.x - x0;
                if dx.abs() > 6.0 {
                    // (in steps of its last digit: 12 by 1, 1.25 by 0.01)
                    let places = value.trim().split_once('.').map_or(0, |(_, d)| d.len());
                    let step = 10f32.powi(-(places as i32));
                    let v = v0 + (dx / 6.0).round() * step;
                    let shown = format!("{v:.places$}");
                    if shown != *value {
                        *value = shown;
                        res.changed = true;
                    }
                }
            }
        }
        let focused = self.ui.focus == Some(me);
        // (the pad stays while its number is wiped to type another; a text field never
        // gets one)
        let pad_key = format!("{name}/pad-on");
        let pad_was = self.value(&pad_key, 0.0) > 0.5;
        let pad_on =
            focused && self.ui.no_keys && (is_number(value) || (pad_was && is_number_typed(value)));
        self.set_value(&pad_key, if pad_on { 1.0 } else { 0.0 });
        if pad_on {
            if self.number_pad(name, rect, value) {
                res.changed = true;
            }
            self.ui.editing.caret = value.len();
        }
        if focused {
            let keys = std::mem::take(&mut self.ui.keys);
            let mut caret = self.ui.editing.caret.min(value.len());
            let mut all = self.ui.editing.all;
            for k in &keys {
                // Ctrl+A picks the whole text; typing, BackSpace or Delete then replace it
                if k.ctrl && !k.alt && k.name.eq_ignore_ascii_case("a") {
                    all = !value.is_empty();
                    caret = value.len();
                    continue;
                }
                if all {
                    let wipe = matches!(k.name.as_str(), "BackSpace" | "Delete");
                    if wipe || (k.text.is_some() && !k.ctrl) {
                        value.clear();
                        caret = 0;
                        res.changed = true;
                        all = false;
                        if wipe {
                            continue;
                        }
                    } else if matches!(k.name.as_str(), "Left" | "Right" | "Home" | "End") {
                        all = false;
                    }
                }
                match k.name.as_str() {
                    "BackSpace" => {
                        if let Some((i, _)) = value[..caret].char_indices().next_back() {
                            value.replace_range(i..caret, "");
                            caret = i;
                            res.changed = true;
                        }
                    }
                    "Delete" => {
                        if let Some(c) = value[caret..].chars().next() {
                            value.replace_range(caret..caret + c.len_utf8(), "");
                            res.changed = true;
                        }
                    }
                    "Left" => {
                        caret = value[..caret]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i)
                    }
                    "Right" => {
                        caret = value[caret..]
                            .chars()
                            .next()
                            .map_or(caret, |c| caret + c.len_utf8())
                    }
                    "Home" => caret = 0,
                    "End" => caret = value.len(),
                    _ => {
                        if let Some(text) = &k.text
                            && !k.ctrl
                        {
                            value.insert_str(caret, text);
                            caret += text.len();
                            res.changed = true;
                        }
                    }
                }
            }
            self.ui.editing.caret = caret;
            self.ui.editing.all = all;
            // keys the field didn't use stay for others (Escape was handled before the pass)
            self.ui.keys = keys
                .into_iter()
                .filter(|k| {
                    k.text.is_none()
                        && !(k.ctrl && k.name.eq_ignore_ascii_case("a"))
                        && !matches!(
                            k.name.as_str(),
                            "BackSpace" | "Delete" | "Left" | "Right" | "Home" | "End"
                        )
                })
                .collect();
        }
        let border = if focused {
            t.ink
        } else if res.hovered {
            t.muted
        } else {
            t.line
        };
        if boxed {
            self.put(
                Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                    .radius(t.control_radius)
                    .border(if focused { 2.0 } else { 1.5 }, border),
            );
        }
        let pad = 14.0 + lead;
        let (shown, color) = if value.is_empty() {
            (placeholder, t.muted)
        } else {
            (value.as_str(), t.ink)
        };
        let laid = self.lay_out(shown, &Style::body(t.text, color), None);
        let ty = rect.y + (rect.h - laid.height) / 2.0;
        // long text stays inside the field
        let start = if self.in_overlay {
            self.overlay.len()
        } else {
            self.quads.len()
        };
        // (the whole text picked: shown so)
        if focused && self.ui.editing.all && !value.is_empty() {
            self.put(
                Quad::rect(
                    rect.x + pad - 2.0,
                    ty,
                    (laid.width + 4.0).min(rect.w - pad),
                    laid.height.max(t.text),
                    alpha(t.coral, 0.28),
                )
                .radius(3.0),
            );
        }
        self.put_text(&laid, rect.x + pad, ty);
        let sc = self.s();
        let clip = [
            (rect.x + lead + pad.min(14.0) / 2.0) * sc,
            rect.y * sc,
            (rect.right() - pad / 2.0) * sc,
            rect.bottom() * sc,
        ];
        let list = if self.in_overlay {
            &mut self.overlay
        } else {
            &mut self.quads
        };
        for q in &mut list[start..] {
            *q = q.clip(clip);
        }
        if focused {
            let before = if value.is_empty() {
                0.0
            } else {
                self.lay_out(
                    &value[..self.ui.editing.caret.min(value.len())],
                    &Style::body(t.text, t.ink),
                    None,
                )
                .width
            };
            self.put(
                Quad::rect(
                    rect.x + pad + before,
                    ty + 2.0,
                    2.0,
                    laid.height.max(t.text) - 4.0,
                    t.coral,
                )
                .radius(1.0),
            );
        }
        res
    }

    /// A text box for several lines, `w` × `h`: as [`Frame::text_field`], and Enter starts a
    /// new line, Up and Down move between lines, long lines wrap at the box's width, and the
    /// text scrolls to keep the caret in view. Wrapping is done here (word by word, a word
    /// too long for a line broken by letters), so the caret sits exactly where it types.
    pub fn text_area(
        &mut self,
        name: &str,
        value: &mut String,
        placeholder: &str,
        w: f32,
        h: f32,
    ) -> Response {
        let t = self.ui.theme;
        let me = id(name);
        let rect = self.alloc(w, h);
        let mut res = self.interact(me, rect);
        if let Some(n) = self.node(me) {
            n.role = Role::TextInput;
            n.value = Some(value.clone());
        }
        if let Some(n) = self.node(me) {
            n.role = Role::TextInput;
            n.name = placeholder.to_string();
            n.value = Some(value.clone());
        }
        let p = self.ui.pointer;
        if res.clicked || (res.hovered && p.pressed) {
            if self.ui.focus != Some(me) {
                self.ui.editing.caret = value.len();
            }
            self.ui.focus = Some(me);
        } else if p.pressed
            && self.pointer_free()
            && !rect.contains(p.x, p.y)
            && self.ui.focus == Some(me)
        {
            self.ui.focus = None;
        }
        let pad = 14.0;
        let inner_w = (rect.w - 2.0 * pad).max(20.0);
        let style = Style::body(t.text, t.ink);
        let focused = self.ui.focus == Some(me);
        if focused {
            let keys = std::mem::take(&mut self.ui.keys);
            let mut caret = self.ui.editing.caret.min(value.len());
            for k in &keys {
                match k.name.as_str() {
                    "BackSpace" => {
                        if let Some((i, _)) = value[..caret].char_indices().next_back() {
                            value.replace_range(i..caret, "");
                            caret = i;
                            res.changed = true;
                        }
                    }
                    "Delete" => {
                        if let Some(c) = value[caret..].chars().next() {
                            value.replace_range(caret..caret + c.len_utf8(), "");
                            res.changed = true;
                        }
                    }
                    "Return" | "KP_Enter" => {
                        value.insert(caret, '\n');
                        caret += 1;
                        res.changed = true;
                    }
                    "Left" => {
                        caret = value[..caret]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i)
                    }
                    "Right" => {
                        caret = value[caret..]
                            .chars()
                            .next()
                            .map_or(caret, |c| caret + c.len_utf8())
                    }
                    "Up" | "Down" => {
                        let lines = self.wrap_lines(value, &style, inner_w);
                        let at = line_of(&lines, caret);
                        let to = if k.name == "Up" {
                            at.checked_sub(1)
                        } else {
                            (at + 1 < lines.len()).then_some(at + 1)
                        };
                        caret = match to {
                            Some(to) => {
                                // the same number of letters in, or the line's end
                                let (s, _) = lines[at];
                                let col = value[s..caret].chars().count();
                                let (ts, mut te) = lines[to];
                                // (a line's end is before its newline)
                                if value[ts..te].ends_with('\n') {
                                    te -= 1;
                                }
                                value[ts..te]
                                    .char_indices()
                                    .nth(col)
                                    .map_or(te, |(i, _)| ts + i)
                            }
                            None if k.name == "Up" => 0,
                            None => value.len(),
                        };
                    }
                    "Home" => caret = lines_start(value, caret),
                    "End" => caret = lines_end(value, caret),
                    _ => {
                        if let Some(text) = &k.text
                            && !k.ctrl
                        {
                            // (pasted text keeps its lines, without carriage returns)
                            let text = text.replace("\r\n", "\n").replace('\r', "\n");
                            value.insert_str(caret, &text);
                            caret += text.len();
                            res.changed = true;
                        }
                    }
                }
            }
            self.ui.editing.caret = caret;
            self.ui.keys = keys
                .into_iter()
                .filter(|k| {
                    k.text.is_none()
                        && !matches!(
                            k.name.as_str(),
                            "BackSpace"
                                | "Delete"
                                | "Left"
                                | "Right"
                                | "Up"
                                | "Down"
                                | "Home"
                                | "End"
                                | "Return"
                                | "KP_Enter"
                        )
                })
                .collect();
        }
        let border = if focused {
            t.ink
        } else if res.hovered {
            t.muted
        } else {
            t.line
        };
        self.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(t.control_radius)
                .border(if focused { 2.0 } else { 1.5 }, border),
        );
        let line_h = self.lay_out("Ag", &style, None).height.max(t.text * 1.3);
        let start = if self.in_overlay {
            self.overlay.len()
        } else {
            self.quads.len()
        };
        let top = rect.y + pad * 0.8;
        if value.is_empty() {
            let laid = self.lay_out(placeholder, &Style::body(t.text, t.muted), Some(inner_w));
            self.put_text(&laid, rect.x + pad, top);
            if focused {
                self.put(
                    Quad::rect(rect.x + pad, top + 2.0, 2.0, line_h - 4.0, t.coral).radius(1.0),
                );
            }
        } else {
            let lines = self.wrap_lines(value, &style, inner_w);
            let caret = self.ui.editing.caret.min(value.len());
            let at = line_of(&lines, caret);
            // scrolled so the caret's line shows (the start when not typing)
            let room = rect.h - 2.0 * pad * 0.8;
            let scroll = if focused {
                ((at as f32 + 1.0) * line_h - room).max(0.0)
            } else {
                0.0
            };
            for (i, &(s, e)) in lines.iter().enumerate() {
                let y = top + i as f32 * line_h - scroll;
                if y + line_h < rect.y || y > rect.bottom() {
                    continue;
                }
                let text = value[s..e].trim_end_matches('\n');
                if !text.is_empty() {
                    let laid = self.lay_out(text, &style, None);
                    self.put_text(&laid, rect.x + pad, y);
                }
            }
            if focused {
                let (s, _) = lines[at];
                let before = if caret > s {
                    self.lay_out(&value[s..caret], &style, None).width
                } else {
                    0.0
                };
                let y = top + at as f32 * line_h - scroll;
                self.put(
                    Quad::rect(rect.x + pad + before, y + 2.0, 2.0, line_h - 4.0, t.coral)
                        .radius(1.0),
                );
            }
        }
        // the text stays inside the box
        let sc = self.s();
        let clip = [
            (rect.x + pad / 2.0) * sc,
            (rect.y + 2.0) * sc,
            (rect.right() - pad / 2.0) * sc,
            (rect.bottom() - 2.0) * sc,
        ];
        let list = if self.in_overlay {
            &mut self.overlay
        } else {
            &mut self.quads
        };
        for q in &mut list[start..] {
            *q = q.clip(clip);
        }
        res
    }

    /// `value`'s lines as shown in a box `width` wide: byte ranges, each ending after its
    /// own text (and its newline, if it has one). Never empty: an empty text is one line.
    pub fn wrap_lines(&mut self, value: &str, style: &Style, width: f32) -> Vec<(usize, usize)> {
        let mut lines = Vec::new();
        let mut para = 0;
        loop {
            let end = value[para..].find('\n').map_or(value.len(), |i| para + i);
            // greedy, word by word (a word keeps the spaces after it)
            let mut line = para;
            let mut i = para;
            while i < end {
                let word_end = next_word_end(value, i, end);
                let fits = self
                    .lay_out(value[line..word_end].trim_end(), style, None)
                    .width
                    <= width;
                if fits || i == line {
                    if !fits {
                        // a word longer than the line: broken by letters
                        let mut cut = line;
                        for (k, c) in value[line..word_end].char_indices() {
                            let next = line + k + c.len_utf8();
                            if self.lay_out(&value[line..next], style, None).width > width
                                && cut > line
                            {
                                break;
                            }
                            cut = next;
                        }
                        if cut < word_end {
                            lines.push((line, cut));
                            line = cut;
                            i = cut;
                            continue;
                        }
                    }
                    i = word_end;
                } else {
                    lines.push((line, i));
                    line = i;
                }
            }
            if end < value.len() {
                lines.push((line, end + 1));
                para = end + 1;
            } else {
                lines.push((line, end));
                break;
            }
        }
        lines
    }

    /// A scrolling area `h` tall: `build` lays out content `content_h` tall inside it,
    /// moved by the scroll and clipped to the area. The wheel scrolls it.
    pub fn scroll_area(
        &mut self,
        name: &str,
        h: f32,
        content_h: f32,
        build: impl FnOnce(&mut Self),
    ) {
        let t = self.ui.theme;
        let rect = self.alloc(0.0, h);
        let key = format!("{name}/scroll");
        let max = (content_h - h).max(0.0);
        let free = self.pointer_free();
        let p = self.ui.pointer;
        let off = self.glide_scroll(&key, rect, max, free);
        let (q0, o0) = (self.quads.len(), self.overlay.len());
        let inner = Rect::new(rect.x, rect.y - off, rect.w - 10.0, content_h.max(h));
        // the pointer reaches only what's inside the visible part
        let saved = self.ui.pointer;
        if !rect.contains(p.x, p.y) {
            self.ui.pointer.inside = false;
        }
        let outer = self.inside_unscrolled;
        self.inside_unscrolled = Some(outer.unwrap_or(saved.inside));
        self.within(inner, Dir::Column, t.gap, build);
        self.inside_unscrolled = outer;
        self.ui.pointer.inside = saved.inside;
        let s = self.s();
        let clip = [rect.x * s, rect.y * s, rect.right() * s, rect.bottom() * s];
        for (i, q) in self.quads.iter_mut().enumerate().skip(q0) {
            if !self.pinned.iter().any(|(r, _)| r.contains(&i)) {
                *q = q.clip(clip);
            }
        }
        // (in a pop-up or a window, it's drawn over everything)
        for (i, q) in self.overlay.iter_mut().enumerate().skip(o0) {
            if !self.pinned.iter().any(|(_, r)| r.contains(&i)) {
                *q = q.clip(clip);
            }
        }
        let _ = off;
        self.scroll_bar(
            &key,
            Rect::new(rect.right() - 6.0, rect.y, 4.0, h),
            h,
            max,
            alpha(t.ink, 0.25),
            24.0,
        );
    }

    /// Laid out in `rect` from inside a scrolling area, but staying put: neither moved nor
    /// clipped by it (a window's buttons under what scrolls).
    pub fn pinned(&mut self, rect: Rect, build: impl FnOnce(&mut Self)) {
        let (q0, o0) = (self.quads.len(), self.overlay.len());
        let saved = self.ui.pointer.inside;
        if let Some(inside) = self.inside_unscrolled {
            self.ui.pointer.inside = inside;
        }
        self.within(rect, Dir::Column, 0.0, build);
        self.ui.pointer.inside = saved;
        self.pinned
            .push((q0..self.quads.len(), o0..self.overlay.len()));
    }

    // ---- menus and pop-ups ----

    /// Is any menu or pop-up open?
    pub fn any_open(&self) -> bool {
        self.ui.open.is_some()
    }

    /// Is the menu or pop-up called `name` open?
    /// Where the widget (or area) called `name` is: drawn this pass so far, else last pass.
    /// A menu item is `<menu>/text/<its text>`.
    pub fn rect_of(&self, name: &str) -> Option<Rect> {
        let k = id(name);
        self.ui
            .rects_now
            .get(&k)
            .or_else(|| self.ui.rects.get(&k))
            .copied()
    }

    /// The smallest named widget under (x, y), drawn this pass so far or last pass.
    pub fn named_at(&self, x: f32, y: f32) -> Option<(String, Rect)> {
        self.ui
            .rects_now
            .iter()
            .chain(self.ui.rects.iter())
            .filter(|(_, r)| r.contains(x, y) && r.w > 0.0 && r.h > 0.0)
            .filter_map(|(k, r)| Some((name_of(*k)?, *r)))
            .min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
    }

    /// Names an area (a region of the window) so [`Frame::rect_of`] finds it.
    pub fn name_rect(&mut self, name: &str, rect: Rect) {
        self.ui.rects_now.insert(id(name), rect);
        if self.ui.spill_check && self.in_overlay && name.starts_with("window/") {
            self.ui.floating.push((name.to_string(), rect));
        }
        if self.in_overlay && self.window_name.is_none() && name.starts_with("window/") {
            self.window_name = Some(name.to_string());
        }
    }

    /// (Asked by whatever draws it: the open one asked after is still owned, and stays.)
    pub fn is_open(&self, name: &str) -> bool {
        let open = self.ui.open.is_some_and(|o| o.id == id(name));
        if open {
            self.ui.open_seen.set(true);
        }
        open
    }

    /// Where the menu or pop-up `name` was opened (logical), if it's open.
    pub fn open_at(&self, name: &str) -> Option<(f32, f32)> {
        let at = self
            .ui
            .open
            .filter(|o| o.id == id(name))
            .map(|o| (o.x, o.y));
        if at.is_some() {
            self.ui.open_seen.set(true);
        }
        at
    }

    /// The whole window (logical).
    pub fn window(&self) -> Rect {
        self.areas[0].rect
    }

    /// Open the menu or pop-up `name` at (x, y) (logical), closing any other.
    pub fn open(&mut self, name: &str, x: f32, y: f32) {
        // (the press on its button closed it: that button's click doesn't open it again, so
        // pressing a button again closes what it opened, #1110)
        if self.ui.closed_by_press == Some(id(name)) {
            return;
        }
        // (a click on what opened it, while it's open: it closes)
        if self.ui.pointer.released && self.ui.open.is_some_and(|o| o.id == id(name)) {
            self.ui.open = None;
            return;
        }
        // (an item waiting for another menu: that menu has closed, it's forgotten)
        if self
            .ui
            .to_pick
            .as_ref()
            .is_some_and(|(m, _)| *m != id(name))
        {
            self.ui.to_pick = None;
        }
        // (opened again where it is: it doesn't slide in again)
        let at = match self.ui.open {
            Some(o) if o.id == id(name) => o.at,
            _ => Instant::now(),
        };
        self.ui.open = Some(Open {
            id: id(name),
            x,
            y,
            at,
        });
        // (a menu opens with none of its submenus open)
        self.ui.values.remove(&id(&format!("{name}/sub")));
        // (and scrolled to its top)
        self.ui.values.remove(&id(&format!("{name}/scroll")));
        self.ui.values.remove(&id(&format!("{name}/scroll/to")));
    }

    pub fn close(&mut self) {
        self.ui.open = None;
    }

    /// A right-click (or a pen's side button) over `area` opens the menu `name` there.
    pub fn context_area(&mut self, name: &str, area: Rect) {
        let p = self.ui.pointer;
        if p.context && area.contains(p.x, p.y) && self.pointer_free() {
            self.open(name, p.x, p.y);
        }
    }

    /// The menu `name`, if open: `build` adds its items. Dark, as the design's menus; an
    /// item clicked closes it, and its text is returned.
    pub fn menu(&mut self, name: &str, build: impl FnOnce(&mut Menu)) -> Option<String> {
        let o = self.ui.open.filter(|o| o.id == id(name))?;
        self.ui.open_seen.set(true);
        // (an item picked for the person: as if clicked, without drawing the menu)
        if let Some((_, item)) = self.ui.to_pick.take_if(|(m, _)| *m == id(name)) {
            self.close();
            self.ui.picks.push((name.to_string(), item.clone()));
            return Some(item);
        }
        let mut m = Menu {
            items: Vec::new(),
            max_h: None,
            min_w: None,
        };
        build(&mut m);
        // (no line at its foot)
        while matches!(m.items.last(), Some(Item::Sep)) {
            m.items.pop();
        }
        let t = self.ui.theme;
        // (dark in the dark theme, as the design's menus; light cards in the light one)
        let mp = MenuLook::of(&t);
        let was = self.in_overlay;
        self.in_overlay = true;
        let top_from = self.begin_top();
        let slide_from = self.overlay.len();
        let mut top_rects = Vec::new();
        let pad = 6.0;
        // measure
        let laid: Vec<(Laid, Option<Laid>)> = m
            .items
            .iter()
            .map(|it| match it {
                Item::Head(s) => (
                    self.lay_out(
                        &s.to_uppercase(),
                        &Style::body(11.0, mp.muted).weight(600),
                        None,
                    ),
                    None,
                ),
                Item::Entry {
                    text, hint, danger, ..
                } => (
                    self.lay_out(
                        text,
                        &Style::body(13.0, if *danger { mp.danger } else { mp.ink }).weight(500),
                        None,
                    ),
                    (!hint.is_empty())
                        .then(|| self.lay_out(hint, &Style::body(12.0, mp.muted), None)),
                ),
                Item::Sub { text, hint, .. } => (
                    self.lay_out(text, &Style::body(13.0, mp.ink).weight(500), None),
                    Some(self.lay_out(&format!("{hint} ›"), &Style::body(12.0, mp.muted), None)),
                ),
                Item::Sep | Item::Chips(_) => (Laid::default(), None),
            })
            .collect();
        // a chips row's chips
        let chip_laid: Vec<Vec<Laid>> = m
            .items
            .iter()
            .map(|it| match it {
                Item::Chips(c) => c
                    .iter()
                    .map(|(l, _, on)| {
                        self.lay_out(
                            l,
                            &Style::body(12.0, if *on { t.on_coral } else { mp.ink }).weight(600),
                            None,
                        )
                    })
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        let w = laid
            .iter()
            .map(|(a, b)| a.width + b.as_ref().map_or(0.0, |b| b.width + 24.0))
            .fold(160.0f32, f32::max)
            .max(m.min_w.unwrap_or(0.0) - 20.0 - 2.0 * pad)
            + 20.0
            + 2.0 * pad;
        let chips_w = w - 2.0 * pad - 16.0;
        let heights: Vec<f32> = m
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| match it {
                Item::Head(_) => 26.0,
                Item::Entry { .. } | Item::Sub { .. } => 32.0,
                Item::Chips(_) => chip_rows(&chip_laid[i], chips_w) as f32 * CHIP_ROW + 6.0,
                Item::Sep => 9.0,
            })
            .collect();
        let full_h = heights.iter().sum::<f32>() + 2.0 * pad;
        let root = self.areas[0].rect;
        // (a long one: as tall as it may be, or the window's room; the rest scrolls)
        let h = full_h
            .min(m.max_h.unwrap_or(f32::MAX))
            .min(root.h - 16.0)
            .max(60.0f32.min(full_h));
        let scroll_max = (full_h - h).max(0.0);
        let w = if scroll_max > 0.0 { w + 8.0 } else { w };
        // inside the window: moved left or up where it would run off
        let x = o.x.min(root.right() - w - 8.0).max(root.x + 8.0);
        let y = o.y.min(root.bottom() - h - 8.0).max(root.y + 8.0);
        let rect = Rect::new(x, y, w, h);
        self.ui.rects_now.insert(id(&format!("{name}/menu")), rect);
        self.blocking.push(rect);
        top_rects.push(rect);
        self.put(
            Quad::rect(rect.x, rect.y + 8.0, w, h, t.shadow(0.18))
                .radius(16.0)
                .shadow(18.0),
        );
        self.panel(rect, 16.0, mp.bg, Some((1.0, mp.line)));
        let scroll_key = format!("{name}/scroll");
        let off = self.glide_scroll(&scroll_key, rect, scroll_max, true);
        let items_from = self.overlay.len();
        // (the pointer reaches only the rows in view)
        let saved_inside = self.ui.pointer.inside;
        {
            let p = self.ui.pointer;
            if scroll_max > 0.0 && !rect.inset(pad).contains(p.x, p.y) {
                self.ui.pointer.inside = false;
            }
        }
        let mut y = rect.y + pad - off;
        let mut chosen = None;
        let mut sub_chosen: Option<String> = None;
        // (the submenu open: the item hovered last, or clicked)
        let sub_key = format!("{name}/sub");
        let mut sub_open = self.value(&sub_key, -1.0);
        let mut sub_at: Option<(usize, Rect)> = None;
        for (i, ((it, (l, hint)), ih)) in m.items.iter().zip(&laid).zip(&heights).enumerate() {
            let row = Rect::new(
                rect.x + pad,
                y,
                w - 2.0 * pad - if scroll_max > 0.0 { 8.0 } else { 0.0 },
                *ih,
            );
            if row.bottom() < rect.y || row.y > rect.bottom() {
                y += ih;
                continue;
            }
            match it {
                Item::Head(_) => self.put_text(l, row.x + 10.0, row.y + 8.0),
                Item::Sep => self.put(Quad::rect(
                    row.x + 8.0,
                    row.y + 4.0,
                    row.w - 16.0,
                    1.0,
                    mp.line,
                )),
                Item::Chips(c) => {
                    let mut x = row.x + 8.0;
                    let mut cy = row.y + 3.0;
                    for (k, ((label, value, on), l)) in c.iter().zip(&chip_laid[i]).enumerate() {
                        let cw = l.width + 2.0 * CHIP_PAD;
                        if x + cw > row.x + 8.0 + chips_w && x > row.x + 8.0 {
                            x = row.x + 8.0;
                            cy += CHIP_ROW;
                        }
                        let cr = Rect::new(x, cy, cw, CHIP_ROW - 4.0);
                        self.ui
                            .rects_now
                            .insert(id(&format!("{name}/text/{value}")), cr);
                        let cname = format!("{name}/chip/{i}/{k}");
                        let r = self.interact(id(&cname), cr);
                        self.describe(&cname, Role::MenuItem, label);
                        if let Some(n) = self.node(id(&cname)) {
                            n.selected = Some(*on);
                        }
                        let bg = if *on {
                            t.coral
                        } else if r.hovered {
                            alpha(mp.ink, 0.16)
                        } else {
                            mp.hover
                        };
                        self.put(Quad::rect(cr.x, cr.y, cr.w, cr.h, bg).radius(8.0));
                        self.put_text(l, cr.x + CHIP_PAD, cr.y + (cr.h - l.height) / 2.0);
                        if r.clicked {
                            sub_chosen = Some(value.clone());
                        }
                        x += cw + 4.0;
                    }
                }
                Item::Entry { text, value, .. } => {
                    // (a flattened submenu's choice is named by what it returns: two
                    // sections may both have an "Off")
                    let key = value.as_ref().unwrap_or(text);
                    self.ui
                        .rects_now
                        .insert(id(&format!("{name}/text/{key}")), row);
                    let r = self.interact(id(&format!("{name}/item/{i}")), row);
                    self.describe(&format!("{name}/item/{i}"), Role::MenuItem, text);
                    if r.hovered {
                        self.put(Quad::rect(row.x, row.y, row.w, row.h, mp.hover).radius(9.0));
                    }
                    self.put_text(l, row.x + 10.0, row.y + (row.h - l.height) / 2.0);
                    if let Some(hint) = hint {
                        self.put_text(
                            hint,
                            row.right() - 10.0 - hint.width,
                            row.y + (row.h - hint.height) / 2.0,
                        );
                    }
                    if r.clicked {
                        chosen = Some(i);
                    }
                    if r.hovered {
                        sub_open = -1.0;
                    }
                }
                Item::Sub { text, .. } => {
                    self.ui
                        .rects_now
                        .insert(id(&format!("{name}/text/{text}")), row);
                    let r = self.interact(id(&format!("{name}/item/{i}")), row);
                    self.describe(&format!("{name}/item/{i}"), Role::MenuItem, text);
                    if r.hovered || r.clicked {
                        sub_open = i as f32;
                    }
                    if r.hovered || sub_open as i64 == i as i64 {
                        self.put(Quad::rect(row.x, row.y, row.w, row.h, mp.hover).radius(9.0));
                    }
                    self.put_text(l, row.x + 10.0, row.y + (row.h - l.height) / 2.0);
                    if let Some(hint) = hint {
                        self.put_text(
                            hint,
                            row.right() - 10.0 - hint.width,
                            row.y + (row.h - hint.height) / 2.0,
                        );
                    }
                    if sub_open as i64 == i as i64 {
                        sub_at = Some((i, row));
                    }
                }
            }
            y += ih;
        }
        self.ui.pointer.inside = saved_inside;
        if scroll_max > 0.0 {
            let sc = self.s();
            let r = rect.inset(pad);
            let clip = [r.x * sc, r.y * sc, r.right() * sc, r.bottom() * sc];
            for q in &mut self.overlay[items_from..] {
                *q = q.clip(clip);
            }
            // the bar (dragged, or its track pressed)
            let _ = (off, full_h);
            self.scroll_bar(
                &scroll_key,
                Rect::new(rect.right() - 9.0, rect.y + pad, 4.0, h - 2.0 * pad),
                h - 2.0 * pad,
                scroll_max,
                alpha(mp.ink, 0.35),
                24.0,
            );
        }
        self.check_spill(name, rect, items_from, self.blocking.len());
        // the open item's choices, beside the menu (the other side where there's no room)
        if let Some((i, row)) = sub_at
            && let Item::Sub { text, choices, .. } = &m.items[i]
        {
            let cl: Vec<(Laid, Option<Laid>)> = choices
                .iter()
                .map(|(c, h)| {
                    (
                        self.lay_out(c, &Style::body(13.0, mp.ink).weight(500), None),
                        (!h.is_empty())
                            .then(|| self.lay_out(h, &Style::body(12.0, mp.muted), None)),
                    )
                })
                .collect();
            let sw = cl
                .iter()
                .map(|(a, b)| a.width + b.as_ref().map_or(0.0, |b| b.width + 24.0))
                .fold(120.0f32, f32::max)
                + 20.0
                + 2.0 * pad;
            let sh = choices.len() as f32 * 32.0 + 2.0 * pad;
            let sx = if rect.right() + 4.0 + sw <= root.right() - 8.0 {
                rect.right() + 4.0
            } else {
                (rect.x - 4.0 - sw).max(root.x + 8.0)
            };
            let sy = (row.y - pad)
                .min(root.bottom() - sh - 8.0)
                .max(root.y + 8.0);
            let sr = Rect::new(sx, sy, sw, sh);
            self.ui.sub_shown = Some(sr);
            self.blocking.push(sr);
            top_rects.push(sr);
            self.put(
                Quad::rect(sr.x, sr.y + 8.0, sw, sh, t.shadow(0.18))
                    .radius(16.0)
                    .shadow(18.0),
            );
            self.panel(sr, 16.0, mp.bg, Some((1.0, mp.line)));
            for (k, ((c, _), (l, h))) in choices.iter().zip(&cl).enumerate() {
                let r = Rect::new(
                    sr.x + pad,
                    sr.y + pad + k as f32 * 32.0,
                    sw - 2.0 * pad,
                    32.0,
                );
                let res = self.interact(id(&format!("{name}/sub/{i}/{k}")), r);
                if let Some(n) = self.node(id(&format!("{name}/sub/{i}/{k}"))) {
                    n.role = Role::MenuItem;
                }
                if res.hovered {
                    self.put(Quad::rect(r.x, r.y, r.w, r.h, mp.hover).radius(9.0));
                }
                self.put_text(l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
                if let Some(h) = h {
                    self.put_text(h, r.right() - 10.0 - h.width, r.y + (r.h - h.height) / 2.0);
                }
                if res.clicked {
                    sub_chosen = Some(format!("{text} › {c}"));
                }
            }
        }
        self.set_value(&sub_key, sub_open);
        // (it slides in, and out when it's put away, as cards and pop-ups do)
        self.card_motion(name, slide_from);
        self.end_top(top_from, &top_rects);
        self.in_overlay = was;
        if let Some(picked) = sub_chosen {
            self.set_value(&sub_key, -1.0);
            self.close();
            self.ui.picks.push((name.to_string(), picked.clone()));
            return Some(picked);
        }
        let i = chosen?;
        self.close();
        match &m.items[i] {
            Item::Entry {
                text,
                picked,
                value,
                ..
            } => {
                picked.set(true);
                let v = value.clone().unwrap_or_else(|| text.clone());
                self.ui.picks.push((name.to_string(), v.clone()));
                Some(v)
            }
            _ => None,
        }
    }

    /// Pick `item` of the menu `name` as a click would (a submenu's choice as
    /// "item › choice"): the menu opens, and the next time it's asked for it gives `item`
    /// without being drawn. The menu's own code carries the item out, as for a click.
    pub fn pick(&mut self, name: &str, item: &str) {
        self.open(name, 0.0, 0.0);
        self.ui.to_pick = Some((id(name), item.to_string()));
    }

    /// Whether an item [`Frame::pick`] asked for is still waiting for its menu.
    pub fn picking(&self) -> bool {
        self.ui.to_pick.is_some()
    }

    /// Forget an item [`Frame::pick`] asked for (its menu wasn't asked for).
    pub fn forget_pick(&mut self) {
        self.ui.to_pick = None;
    }

    /// The items picked from menus since the last call (menu name, item text; a submenu's
    /// as "item › choice"), oldest first.
    pub fn take_picks(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.ui.picks)
    }

    /// A pop-up card at `rect` (logical) if `name` is open, with the corners, padding and
    /// border given (a border of 0: none). Its content goes in a column.
    /// [`Frame::popup_at`] as tall as what `build` puts in it (as the last pass measured it,
    /// `first_h` until then), kept inside the window: nothing it holds is left outside.
    #[allow(clippy::too_many_arguments)]
    pub fn popup_fit(
        &mut self,
        name: &str,
        x: f32,
        y: f32,
        w: f32,
        first_h: f32,
        radius: f32,
        pad: f32,
        border: f32,
        build: impl FnOnce(&mut Self),
    ) {
        let key = format!("{name}/fit");
        let win = self.areas[0].rect;
        let h = (self.value(&key, first_h - 2.0 * pad) + 2.0 * pad).min(win.h - 16.0);
        let y = y.min(win.bottom() - h - 8.0).max(win.y + 8.0);
        let x = x.min(win.right() - w - 8.0).max(win.x + 8.0);
        let mut used = None;
        self.popup_at(name, Rect::new(x, y, w, h), radius, pad, border, |f| {
            let top = f.alloc(0.0, 0.0).y;
            build(f);
            used = Some((f.alloc(0.0, 0.0).y - top).max(40.0));
        });
        if let Some(u) = used {
            if (self.value(&key, u) - u).abs() > 0.5 {
                self.again_at(Instant::now());
            }
            self.set_value(&key, u);
        }
    }

    pub fn popup_at(
        &mut self,
        name: &str,
        rect: Rect,
        radius: f32,
        pad: f32,
        border: f32,
        build: impl FnOnce(&mut Self),
    ) {
        self.popup_arrowed(name, rect, radius, pad, border, None, build);
    }

    /// A floating panel's back at `r` (`radius` its corners, `colour` its own, `border` a
    /// hairline round it): frosted when [`Ui::frosted`] is on (#1151), the drawing behind
    /// showing through blurred under the colour, else solid.
    pub fn panel(
        &mut self,
        r: Rect,
        radius: f32,
        colour: [f32; 4],
        border: Option<(f32, [f32; 4])>,
    ) {
        if self.ui.frosted {
            self.put(
                Quad::frosted(r.x, r.y, r.w, r.h, alpha(colour, FROST_TINT), FROST_BLUR)
                    .radius(radius),
            );
            if let Some((w, c)) = border {
                self.put(
                    Quad::rect(r.x, r.y, r.w, r.h, [0.0; 4])
                        .radius(radius)
                        .border(w, c),
                );
            }
        } else {
            let q = Quad::rect(r.x, r.y, r.w, r.h, colour).radius(radius);
            self.put(match border {
                Some((w, c)) => q.border(w, c),
                None => q,
            });
        }
    }

    /// The popover `name`, if open (#1139): `w` × `h`, anchored to its button `anchor`
    /// with an arrow pointing at it; below the button, or above it when there's no room
    /// below; kept inside the window. Open it with [`Frame::toggle_popover`]. Returns where
    /// it is.
    pub fn popover_at(
        &mut self,
        name: &str,
        anchor: Rect,
        w: f32,
        h: f32,
        build: impl FnOnce(&mut Self),
    ) -> Option<Rect> {
        if !self.is_open(name) {
            return None;
        }
        let p = popover_place(self.window(), anchor, w, h);
        self.popup_arrowed(
            name,
            p.rect,
            POPOVER_RADIUS,
            POPOVER_PAD,
            1.0,
            Some((p.arrow_x, p.below)),
            build,
        );
        Some(p.rect)
    }

    /// Opens the popover `name` from its button, or puts it away if it's open: a press on
    /// its button again closes it (#1110, #1139).
    pub fn toggle_popover(&mut self, name: &str, anchor: Rect) {
        if self.is_open(name) {
            self.close();
        } else {
            self.open(name, anchor.x, anchor.bottom());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn popup_arrowed(
        &mut self,
        name: &str,
        rect: Rect,
        radius: f32,
        pad: f32,
        border: f32,
        arrow: Option<(f32, bool)>,
        build: impl FnOnce(&mut Self),
    ) {
        if !self.is_open(name) {
            return;
        }
        let t = self.ui.theme;
        let was = self.in_overlay;
        self.in_overlay = true;
        let top_from = self.begin_top();
        self.blocking.push(rect);
        self.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, rect.w, rect.h, t.shadow(0.14))
                .radius(radius)
                .shadow(18.0),
        );
        // (a popover opened from another one: a level up, #1153)
        let bg = if self.depth > 1 { t.surface(3) } else { t.card };
        self.panel(rect, radius, bg, (border > 0.0).then_some((border, t.line)));
        // (its arrow: rows narrowing to the tip at the button, over the card's edge, so the
        // edge's line stops under it; the line drawn round it first)
        let mut arrow_rect = None;
        if let Some((ax, below)) = arrow {
            let n = ARROW_H as usize;
            for (inset, colour) in [(0.0, t.line), (1.0, bg)] {
                for i in 0..n {
                    // row i from the card's edge outwards: half-width ARROW_H - i
                    let half = ARROW_H - i as f32 - inset;
                    if half <= 0.0 {
                        continue;
                    }
                    let y = if below {
                        rect.y - 1.0 - i as f32 + inset
                    } else {
                        rect.bottom() + i as f32 - inset
                    };
                    self.put(Quad::rect(ax - half, y, half * 2.0, 1.0 + inset, colour));
                }
            }
            let ar = Rect::new(
                ax - ARROW_H,
                if below {
                    rect.y - ARROW_H
                } else {
                    rect.bottom()
                },
                ARROW_H * 2.0,
                ARROW_H,
            );
            self.blocking.push(ar);
            arrow_rect = Some(ar);
        }
        let inner = rect.inset(pad);
        let (from, blocks_from) = (self.overlay.len(), self.blocking.len());
        self.within(inner, Dir::Column, t.gap * 1.5, build);
        self.check_spill(name, rect, from, blocks_from);
        if pad >= 12.0 {
            let mark = self.ui.spills.len();
            // (a hairline between a window's sections, its footer's, may run out through the
            // padding to the card's edges, #1161: still never past the card)
            self.hairlines_ok = Some(rect);
            self.check_spill(name, rect.inset(pad * 0.5), from, blocks_from);
            self.hairlines_ok = None;
            for m in &mut self.ui.spills[mark..] {
                m.insert_str(0, "(padding) ");
            }
        }
        self.card_motion(name, top_from);
        match arrow_rect {
            Some(ar) => self.end_top(top_from, &[rect, ar]),
            None => self.end_top(top_from, &[rect]),
        }
        self.in_overlay = was;
    }

    /// A drop-down at `rect`, opened by a control inside a window or pop-up: over the window
    /// and not cut off by the part of it that scrolls, its presses its own. Escape is its
    /// too: [`Frame::escaped`] then, and the window stays. Draw it each pass it's open.
    pub fn drop_down(&mut self, rect: Rect, build: impl FnOnce(&mut Self)) {
        let was = std::mem::replace(&mut self.in_overlay, true);
        let from = self.begin_top();
        self.blocking.push(rect);
        self.ui.drop_shown = true;
        let inside = self.ui.pointer.inside;
        if let Some(i) = self.inside_unscrolled {
            self.ui.pointer.inside = i;
        }
        self.within(rect, Dir::Column, 0.0, build);
        self.ui.pointer.inside = inside;
        self.end_top(from, &[rect]);
        self.in_overlay = was;
    }

    /// Checks (with [`Ui::spill_check`]): what was drawn in the overlay since `from` shows
    /// only inside `rect`, or inside what opened over it since `blocks_from`.
    fn check_spill(&mut self, name: &str, rect: Rect, from: usize, blocks_from: usize) {
        if !self.ui.spill_check {
            return;
        }
        let sc = self.s();
        let nested = &self.blocking[blocks_from.min(self.blocking.len())..];
        let mut out = Vec::new();
        for q in &self.overlay[from..] {
            let Some(b) = q.shown_bounds() else { continue };
            let b = [b[0] / sc, b[1] / sc, b[2] / sc, b[3] / sc];
            if self
                .hairlines_ok
                .is_some_and(|card| b[3] - b[1] <= 1.5 && holds(card, b))
            {
                continue;
            }
            if !holds(rect, b) && !nested.iter().any(|r| holds(*r, b)) {
                out.push(format!("{name} {rect:?} draws outside it: {b:?}"));
            }
        }
        self.ui.spills.extend(out);
    }

    /// A pop-up card under `anchor` (logical), `w` × `h`, if `name` is open.
    pub fn popup(
        &mut self,
        name: &str,
        anchor: Rect,
        w: f32,
        h: f32,
        build: impl FnOnce(&mut Self),
    ) {
        if !self.is_open(name) {
            return;
        }
        let t = self.ui.theme;
        let was = self.in_overlay;
        self.in_overlay = true;
        let rect = Rect::new(anchor.x, anchor.bottom() + 8.0, w, h);
        let top_from = self.begin_top();
        self.blocking.push(rect);
        self.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, w, h, t.shadow(0.14))
                .radius(20.0)
                .shadow(18.0),
        );
        // (a popover's 20 px corners, as the others)
        self.panel(rect, 20.0, t.card, Some((1.0, t.line)));
        let inner = rect.inset(t.pad);
        let (from, blocks_from) = (self.overlay.len(), self.blocking.len());
        self.within(inner, Dir::Column, t.gap * 1.5, build);
        self.check_spill(name, rect, from, blocks_from);
        self.card_motion(name, top_from);
        self.end_top(top_from, &[rect]);
        self.in_overlay = was;
    }

    /// A value kept between passes (for widgets the app doesn't hold state for).
    pub fn value(&mut self, name: &str, default: f32) -> f32 {
        *self.ui.values.entry(id(name)).or_insert(default)
    }
    pub fn set_value(&mut self, name: &str, v: f32) {
        self.ui.values.insert(id(name), v);
    }
    /// A value kept between passes, if one was set.
    pub fn value_of(&self, name: &str) -> Option<f32> {
        self.ui.values.get(&id(name)).copied()
    }
}

/// A menu's items, added in order.
pub struct Menu {
    items: Vec<Item>,
    /// at most this tall (logical); the rest scrolls, with a bar
    max_h: Option<f32>,
    /// at least this wide (logical): room for its chips in fewer rows
    min_w: Option<f32>,
}

enum Item {
    Head(String),
    Entry {
        text: String,
        hint: String,
        danger: bool,
        picked: std::rc::Rc<std::cell::Cell<bool>>,
        /// what picking it returns, when not its text (a flattened submenu's choice:
        /// "Item › Choice", #1109)
        value: Option<String>,
    },
    /// an item that opens its own list beside the menu (hovered or clicked): its choices
    /// (text, hint); one picked returns "Item › Choice"
    Sub {
        text: String,
        hint: String,
        choices: Vec<(String, String)>,
    },
    /// a few short choices in one row (#1109): (label, what picking it returns, lit)
    Chips(Vec<(String, String, bool)>),
    Sep,
}

/// Whether a menu item was picked (read after the menu is built).
#[derive(Clone)]
pub struct Picked(std::rc::Rc<std::cell::Cell<bool>>);

impl Picked {
    pub fn get(&self) -> bool {
        self.0.get()
    }
}

impl Menu {
    /// At most `h` tall: a longer menu scrolls (the wheel over it), with a bar.
    pub fn max_height(&mut self, h: f32) {
        self.max_h = Some(h);
    }
    /// At least `w` wide: its chips sit in fewer, longer rows.
    pub fn min_width(&mut self, w: f32) {
        self.min_w = Some(w);
    }
    pub fn head(&mut self, text: &str) {
        self.items.push(Item::Head(text.into()));
    }
    pub fn separator(&mut self) {
        // (never two in a row, nor one first: a flattened submenu brings its own)
        if !self.items.is_empty() && !matches!(self.items.last(), Some(Item::Sep)) {
            self.items.push(Item::Sep);
        }
    }
    /// An item (with a hint on its right: a shortcut, a ✓, a current value). `Picked`
    /// says whether it was clicked, once `menu` has returned (not while building it).
    pub fn item(&mut self, text: &str, hint: &str) -> Picked {
        let p = std::rc::Rc::new(std::cell::Cell::new(false));
        self.items.push(Item::Entry {
            text: text.into(),
            hint: hint.into(),
            danger: false,
            picked: p.clone(),
            value: None,
        });
        Picked(p)
    }

    /// An item's choices, one level (#1109: no menu inside a menu): a section under its
    /// heading, each choice a row; picked, a choice returns "`text` › choice". `hint`: the
    /// choice now, ticked.
    pub fn sub(&mut self, text: &str, hint: &str, choices: &[(&str, &str)]) {
        if !self.items.is_empty() && !matches!(self.items.last(), Some(Item::Sep)) {
            self.items.push(Item::Sep);
        }
        self.items.push(Item::Head(text.into()));
        for (c, h) in choices {
            // (the choice now ticked, unless its own hint says so already)
            let shown = if !hint.is_empty() && *c == hint && h.is_empty() {
                "✓".to_string()
            } else {
                h.to_string()
            };
            self.items.push(Item::Entry {
                text: c.to_string(),
                hint: shown,
                danger: false,
                picked: std::rc::Rc::new(std::cell::Cell::new(false)),
                value: Some(format!("{text} › {c}")),
            });
        }
        self.items.push(Item::Sep);
    }

    /// A few short choices in one row, the one now lit (#1109: in place of a submenu of
    /// them): (label, what picking it returns, lit).
    pub fn chips(&mut self, chips: &[(&str, &str, bool)]) {
        self.items.push(Item::Chips(
            chips
                .iter()
                .map(|(l, v, on)| (l.to_string(), v.to_string(), *on))
                .collect(),
        ));
    }

    /// An item whose choices open beside the menu, a menu inside it: only where one level
    /// can't hold them (#1109 asks for none); a choice picked returns "`text` › choice".
    pub fn sub_beside(&mut self, text: &str, hint: &str, choices: &[(&str, &str)]) {
        self.items.push(Item::Sub {
            text: text.into(),
            hint: hint.into(),
            choices: choices
                .iter()
                .map(|(t, h)| (t.to_string(), h.to_string()))
                .collect(),
        });
    }

    /// An item that destroys something (Delete…), in red.
    pub fn danger(&mut self, text: &str, hint: &str) -> Picked {
        let p = std::rc::Rc::new(std::cell::Cell::new(false));
        self.items.push(Item::Entry {
            text: text.into(),
            hint: hint.into(),
            danger: true,
            picked: p.clone(),
            value: None,
        });
        Picked(p)
    }
}

/// An icon path (24 × 24 box) as a white mask, `px` square, 2 px lines with round ends.
fn raster_icon(path: &str, px: u32, stroke: f32) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="#fff" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let k = px as f32 / 24.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    // white, premultiplied: every channel is the coverage
    Some(
        pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[3]; 4])
            .collect(),
    )
}

/// Whether a button's words take something away (Delete, Remove, Leave…): outlined in red.
pub fn is_danger(text: &str) -> bool {
    let t = text.trim_start_matches(['✕', ' ']);
    [
        "Delete",
        "Remove",
        "Take it down",
        "Leave",
        "Don’t save",
        "Don't save",
        "Clear moves",
        "Clear shake",
        "Remove mask",
    ]
    .iter()
    .any(|d| t.starts_with(d))
}

/// The red of a button that takes something away, readable on either theme's cards.
pub fn danger_colour(t: &Theme) -> [f32; 4] {
    if t.dark_mode {
        hex(0xFF8A78)
    } else {
        hex(0xC0391F)
    }
}

/// A menu's colours: dark in the dark theme (the design's menus), the theme's own light
/// card, ink and lines in the light one.
#[derive(Clone, Copy)]
struct MenuLook {
    bg: [f32; 4],
    line: [f32; 4],
    hover: [f32; 4],
    ink: [f32; 4],
    muted: [f32; 4],
    danger: [f32; 4],
}

impl MenuLook {
    fn of(t: &Theme) -> MenuLook {
        if t.dark_mode {
            // (level 3: a step over the card it came from, #1153)
            MenuLook {
                bg: t.surface(3),
                line: hex(0x45454E),
                hover: hex(0x3B3B43),
                ink: t.on_dark,
                muted: t.on_dark_muted,
                danger: hex(0xFF7A66),
            }
        } else {
            MenuLook {
                bg: t.surface(3),
                line: t.line,
                hover: t.tablist,
                ink: t.ink,
                muted: t.subtle,
                danger: hex(0xC0391F),
            }
        }
    }
}

/// An ease with a little overshoot (a spring's feel), 0 to 1.
fn back_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let (c1, c3) = (1.4f32, 2.4f32);
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// The line (of [`Frame::wrap_lines`]) the caret at byte `caret` is on: a caret where a
/// wrapped line ends goes at the start of the next.
fn line_of(lines: &[(usize, usize)], caret: usize) -> usize {
    lines.iter().rposition(|&(s, _)| s <= caret).unwrap_or(0)
}

/// Where the line of text (up to a newline) holding `caret` starts.
fn lines_start(value: &str, caret: usize) -> usize {
    value[..caret].rfind('\n').map_or(0, |i| i + 1)
}

/// Where the line of text holding `caret` ends (before its newline).
fn lines_end(value: &str, caret: usize) -> usize {
    value[caret..].find('\n').map_or(value.len(), |i| caret + i)
}

/// The end of the word starting at `i` and the spaces after it, at most `end`.
fn next_word_end(value: &str, i: usize, end: usize) -> usize {
    let s = &value[i..end];
    let word = s.find(char::is_whitespace).unwrap_or(s.len());
    let spaces = s[word..]
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(s.len() - word);
    i + word + spaces
}

/// Whether a field's text is a number being typed (empty, "-", "3.", "."): the pad stays.
fn is_number_typed(text: &str) -> bool {
    text.chars()
        .enumerate()
        .all(|(i, c)| c.is_ascii_digit() || c == '.' || (c == '-' && i == 0))
}

/// Whether a field's text is a number (#1163: dragged or typed on a number pad).
fn is_number(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t.parse::<f64>().is_ok()
}

/// A tip without its keys (#1163, no keyboard): "Undo (Ctrl+Z)" → "Undo", "Brush (B) ·
/// again: Brushes" → "Brush · again: Brushes"; words in brackets that aren't keys stay.
pub fn without_keys(text: &str) -> String {
    let is_key = |inner: &str| {
        let inner = inner.trim();
        !inner.is_empty()
            && inner.split(['+', ',', '/']).map(str::trim).all(|part| {
                let p = part.to_lowercase();
                part.chars().count() == 1
                    || [
                        "ctrl",
                        "shift",
                        "alt",
                        "cmd",
                        "esc",
                        "escape",
                        "space",
                        "enter",
                        "tab",
                        "delete",
                        "backspace",
                        "home",
                        "end",
                        "or",
                    ]
                    .iter()
                    .any(|k| p == *k || p.starts_with(&format!("{k} ")))
                    || (p.starts_with('f') && p[1..].parse::<u8>().is_ok())
                    || p.starts_with("hold ")
            })
    };
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(" (") {
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let inner = &rest[open + 2..open + close];
        out.push_str(&rest[..open]);
        if !is_key(inner) {
            out.push_str(&rest[open..open + close + 1]);
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// A menu's chips: a row's height, and a chip's padding either side of its label.
const CHIP_ROW: f32 = 34.0;
const CHIP_PAD: f32 = 10.0;

/// How many rows `chips` take, `w` wide.
fn chip_rows(chips: &[Laid], w: f32) -> usize {
    let mut rows = 1;
    let mut x = 0.0;
    for l in chips {
        let cw = l.width + 2.0 * CHIP_PAD;
        if x + cw > w && x > 0.0 {
            rows += 1;
            x = 0.0;
        }
        x += cw + 4.0;
    }
    rows
}

/// A frosted panel's tint (how much of its own colour covers the blurred drawing: text on
/// it stays readable over light and dark drawings) and its blur (frame pixels), #1151.
pub const FROST_TINT: f32 = 0.8;
pub const FROST_BLUR: f32 = 12.0;

/// A popover's arrow: how far it stands out from the card (#1139).
pub const ARROW_H: f32 = 8.0;
/// The room between a popover's arrow tip and its button.
pub const POPOVER_GAP: f32 = 4.0;
/// A popover's corners and inside padding, as the guidelines' (#1126).
pub const POPOVER_RADIUS: f32 = 20.0;
pub const POPOVER_PAD: f32 = 14.0;
/// How far a popover keeps from the window's edges.
const POPOVER_EDGE: f32 = 8.0;

/// Where a popover sits against its button (see [`Frame::popover_at`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopoverPlace {
    pub rect: Rect,
    /// the arrow tip's x (on the card's top edge when below, its bottom edge when above)
    pub arrow_x: f32,
    /// below the button (arrow up), else above it (arrow down)
    pub below: bool,
}

/// A popover `w` × `h` for the button `anchor` in `win`: centred under the button, its
/// arrow at the button's middle; above the button when it doesn't fit below and fits
/// better above; slid sideways to stay `POPOVER_EDGE` inside the window, the arrow still
/// at the button (but never off the card's rounded corners).
pub fn popover_place(win: Rect, anchor: Rect, w: f32, h: f32) -> PopoverPlace {
    let off = ARROW_H + POPOVER_GAP;
    let w = w.min(win.w - 2.0 * POPOVER_EDGE).max(0.0);
    let room_below = win.bottom() - POPOVER_EDGE - (anchor.bottom() + off);
    let room_above = anchor.y - off - (win.y + POPOVER_EDGE);
    let below = room_below >= h || room_below >= room_above;
    let h = h.min(if below { room_below } else { room_above }).max(0.0);
    let cx = anchor.x + anchor.w / 2.0;
    let x = (cx - w / 2.0)
        .min(win.right() - POPOVER_EDGE - w)
        .max(win.x + POPOVER_EDGE);
    let y = if below {
        anchor.bottom() + off
    } else {
        anchor.y - off - h
    };
    let lo = x + POPOVER_RADIUS + ARROW_H;
    let hi = x + w - POPOVER_RADIUS - ARROW_H;
    let arrow_x = if lo <= hi {
        cx.clamp(lo, hi)
    } else {
        x + w / 2.0
    };
    PopoverPlace {
        rect: Rect::new(x, y, w, h),
        arrow_x,
        below,
    }
}

#[cfg(test)]
mod text_area_helpers {
    use super::*;

    #[test]
    fn lines_and_words() {
        assert_eq!(next_word_end("ab  cd", 0, 6), 4);
        assert_eq!(next_word_end("ab  cd", 4, 6), 6);
        assert_eq!(lines_start("ab\ncd", 4), 3);
        assert_eq!(lines_end("ab\ncd", 1), 2);
        let lines = [(0, 3), (3, 5), (5, 5)];
        assert_eq!(line_of(&lines, 0), 0);
        assert_eq!(line_of(&lines, 3), 1);
        assert_eq!(line_of(&lines, 5), 2);
    }
}
