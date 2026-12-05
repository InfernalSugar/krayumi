//! What the interface is, for assistive technology (screen readers, switch access, voice
//! control): each widget, as it's drawn, leaves a node saying its role, its name, its value
//! and state and where it is. The app hands them to the system (AccessKit), and the same
//! nodes give the keyboard its order (Tab, Shift+Tab).
//!
//! A widget without a name of its own (a switch, a slider, an area that's clicked) is named
//! from the text drawn on it, else the label beside or above it, as browsers do. Widgets
//! that show no text at all must be named with [`crate::ui::Frame::describe`]; the app's
//! checks fail on any left unnamed.

use crate::ui::{Id, Rect};

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Button,
    /// on or off
    Switch,
    Slider,
    /// one of a set of tabs (or segmented choices): picked or not
    Tab,
    TextInput,
    MenuItem,
    /// a list's or grid's item that's picked by clicking (a layer, a brush, a colour)
    ListItem,
    /// a heading over a part of the interface
    Heading,
    /// a picture (not clicked)
    Image,
    /// the drawing surface
    Canvas,
    /// something clicked that's none of these
    Generic,
}

impl Role {
    /// Whether it's used (pressed, typed in, dragged), not only read.
    pub fn interactive(self) -> bool {
        !matches!(self, Role::Heading | Role::Image)
    }
}

/// One node: a widget as drawn this pass.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: Id,
    pub role: Role,
    pub name: String,
    /// a text field's text, a slider's value as shown…
    pub value: Option<String>,
    /// logical pixels
    pub rect: Rect,
    /// a switch's state
    pub toggled: Option<bool>,
    /// a tab's or a list item's
    pub selected: Option<bool>,
    /// a slider's value, least and most
    pub range: Option<[f32; 3]>,
    pub disabled: bool,
    /// the keyboard can reach it (Tab)
    pub focusable: bool,
    /// under something drawn over it (a window, a menu): the keyboard can't reach or press it
    pub blocked: bool,
}

impl Node {
    pub fn new(id: Id, role: Role, rect: Rect) -> Node {
        Node {
            id,
            role,
            name: String::new(),
            value: None,
            rect,
            toggled: None,
            selected: None,
            range: None,
            disabled: false,
            focusable: role.interactive(),
            blocked: false,
        }
    }
}

/// What assistive technology (or the keyboard) asks of a node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    /// press it (a button, a tab, a switch)
    Click,
    /// give it the keyboard
    Focus,
    /// a slider a step up or down
    Increment,
    Decrement,
    /// a slider to this value
    SetValue(f32),
}

/// Names the nodes left without one from the text drawn this pass (each text where it
/// was, logical px): text on the node, else on its row to its left (a label), to its right
/// (a switch's label), or just above it.
pub(crate) fn name_from_texts(nodes: &mut [Node], texts: &[(Rect, String)]) {
    let mid = |r: &Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    // (where every widget is: text on a smaller widget inside another is that one's own)
    let rects: Vec<(Id, Rect)> = nodes
        .iter()
        .filter(|n| n.role.interactive())
        .map(|n| (n.id, n.rect))
        .collect();
    for n in nodes
        .iter_mut()
        .filter(|n| n.name.is_empty() && n.role.interactive())
    {
        let r = n.rect;
        let area = r.w * r.h;
        let inner: Vec<Rect> = rects
            .iter()
            .filter(|(i, q)| {
                *i != n.id
                    && q.w * q.h < area
                    && q.x >= r.x - 0.5
                    && q.y >= r.y - 0.5
                    && q.right() <= r.right() + 0.5
                    && q.bottom() <= r.bottom() + 0.5
            })
            .map(|(_, q)| *q)
            .collect();
        // the text on it (not on a widget inside it), in the order it was drawn
        let on: Vec<&str> = texts
            .iter()
            .filter(|(t, s)| {
                let (cx, cy) = mid(t);
                !s.trim().is_empty()
                    && r.contains(cx, cy)
                    && !inner.iter().any(|q| q.contains(cx, cy))
            })
            .map(|(_, s)| s.trim())
            .collect();
        if !on.is_empty() {
            n.name = on.join(" ");
            // (a clickable area showing its own words is, for all a reader can tell, a
            // button)
            if n.role == Role::Generic {
                n.role = Role::Button;
            }
            continue;
        }
        let same_row = |t: &Rect| {
            let cy = t.y + t.h / 2.0;
            cy >= r.y - 6.0 && cy <= r.bottom() + 6.0
        };
        let left = texts
            .iter()
            .filter(|(t, s)| {
                !s.trim().is_empty()
                    && same_row(t)
                    && t.right() <= r.x + 4.0
                    && r.x - t.right() < 320.0
            })
            .min_by(|a, b| (r.x - a.0.right()).total_cmp(&(r.x - b.0.right())));
        let right = || {
            texts
                .iter()
                .filter(|(t, s)| {
                    !s.trim().is_empty()
                        && same_row(t)
                        && t.x >= r.right() - 4.0
                        && t.x - r.right() < 200.0
                })
                .min_by(|a, b| (a.0.x - r.right()).total_cmp(&(b.0.x - r.right())))
        };
        let above = || {
            texts
                .iter()
                .filter(|(t, s)| {
                    !s.trim().is_empty()
                        && t.bottom() <= r.y + 2.0
                        && r.y - t.bottom() < 30.0
                        && t.x < r.right()
                        && t.right() > r.x
                })
                .min_by(|a, b| (r.y - a.0.bottom()).total_cmp(&(r.y - b.0.bottom())))
        };
        // (a label beside a widget names it only for form controls: an icon button next
        // to a counter isn't the counter)
        if !matches!(n.role, Role::Switch | Role::Slider | Role::TextInput) {
            continue;
        }
        if let Some((_, s)) = left.or_else(right).or_else(above) {
            n.name = s.trim().to_string();
        }
    }
}

/// The nodes the keyboard can reach, in order.
pub(crate) fn tab_order(nodes: &[Node]) -> Vec<Id> {
    let mut seen = std::collections::HashSet::new();
    nodes
        .iter()
        .filter(|n| n.focusable && !n.disabled && n.rect.w > 0.0 && n.rect.h > 0.0)
        .filter(|n| seen.insert(n.id))
        .map(|n| n.id)
        .collect()
}

/// The one after (or before) `from` in `order`, going round; the first (or last) with none.
pub(crate) fn step(order: &[Id], from: Option<Id>, back: bool) -> Option<Id> {
    if order.is_empty() {
        return None;
    }
    let n = order.len();
    let at = from.and_then(|f| order.iter().position(|o| *o == f));
    let i = match (at, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    };
    Some(order[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: Id, r: Rect) -> Node {
        Node::new(id, Role::Generic, r)
    }

    #[test]
    fn unnamed_widgets_take_the_text_on_them_or_their_label() {
        let ctl = |id, role, r| Node::new(id, role, r);
        let mut nodes = vec![
            node(1, Rect::new(0.0, 0.0, 100.0, 30.0)),
            ctl(2, Role::Switch, Rect::new(200.0, 50.0, 44.0, 26.0)),
            ctl(3, Role::Switch, Rect::new(200.0, 100.0, 44.0, 26.0)),
            ctl(4, Role::Slider, Rect::new(0.0, 200.0, 200.0, 28.0)),
            // an icon button beside a label: not named by it
            node(5, Rect::new(340.0, 104.0, 30.0, 20.0)),
        ];
        let texts = vec![
            (Rect::new(10.0, 8.0, 50.0, 14.0), "Open".to_string()),
            (
                Rect::new(20.0, 56.0, 80.0, 14.0),
                "Smooth edges".to_string(),
            ),
            (Rect::new(254.0, 106.0, 80.0, 14.0), "Snap".to_string()),
            (Rect::new(0.0, 176.0, 80.0, 14.0), "Opacity".to_string()),
        ];
        name_from_texts(&mut nodes, &texts);
        let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Open", "Smooth edges", "Snap", "Opacity", ""]);
    }

    #[test]
    fn the_keyboard_goes_round() {
        let mut nodes: Vec<Node> = (1..=3)
            .map(|i| node(i, Rect::new(0.0, i as f32 * 40.0, 50.0, 30.0)))
            .collect();
        nodes[1].disabled = true;
        nodes.push(Node::new(9, Role::Heading, Rect::new(0.0, 0.0, 50.0, 20.0)));
        let order = tab_order(&nodes);
        assert_eq!(order, [1, 3]);
        assert_eq!(step(&order, None, false), Some(1));
        assert_eq!(step(&order, Some(1), false), Some(3));
        assert_eq!(step(&order, Some(3), false), Some(1));
        assert_eq!(step(&order, Some(1), true), Some(3));
        assert_eq!(step(&order, Some(42), true), Some(3));
    }
}
