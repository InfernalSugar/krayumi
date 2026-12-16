//! Speech balloons (#403, comics): a balloon round a text layer, its tail pointing at the
//! speaker. The balloon is a shape layer (a closed path: an oval with a tail), white with a
//! black outline, put just under the text, so it stays crisp and can be changed like any
//! shape (right-click › Change the shape…). Made with the text layer's right-click menu,
//! one undo step.

use super::Engine;
use super::shapes::ShapeSpec;
use super::tools::pen::{Anchor, PenPath, Pt};
use crate::state::State;

/// The text layer's menu item.
pub const ITEM: &str = "Speech balloon round it";
/// The action: this, then the text layer's id (none: the picked layer).
pub const AROUND: &str = "Balloon: around ";

/// Points round the oval.
const STEPS: usize = 72;
/// Half the tail's width where it leaves the oval, degrees of the oval.
const TAIL_HALF_DEG: f32 = 11.0;

/// A balloon's outline: the oval through the box (x0, y0, x1, y1) and a tail out to `tip`,
/// as a closed path of points.
pub fn outline((x0, y0, x1, y1): (f32, f32, f32, f32), tip: Pt) -> Vec<Pt> {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = (((x1 - x0) / 2.0).max(4.0), ((y1 - y0) / 2.0).max(4.0));
    // the tail leaves the oval facing the tip
    let toward = ((tip.1 - cy) / ry).atan2((tip.0 - cx) / rx);
    let half = TAIL_HALF_DEG.to_radians();
    let at = |t: f32| (cx + rx * t.cos(), cy + ry * t.sin());
    let mut pts = Vec::with_capacity(STEPS + 3);
    // from one side of the tail round the oval to the other, then out to the tip
    for i in 0..=STEPS {
        let t = toward + half + (std::f32::consts::TAU - 2.0 * half) * i as f32 / STEPS as f32;
        pts.push(at(t));
    }
    pts.push(tip);
    pts
}

/// Where a balloon's tail points by default: down and a little left of the text, past the
/// oval by half its height.
pub fn default_tip((x0, y0, x1, y1): (f32, f32, f32, f32)) -> Pt {
    let (cx, h) = ((x0 + x1) / 2.0, y1 - y0);
    (cx - (x1 - x0) * 0.15, y1 + (h * 0.6).max(24.0))
}

/// The oval round a text's box (an oval through a box's corners is √2 its size), with room.
pub fn oval_round((x0, y0, x1, y1): (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let pad = 10.0;
    let (rx, ry) = (
        (x1 - x0) / 2.0 * std::f32::consts::SQRT_2 + pad,
        (y1 - y0) / 2.0 * std::f32::consts::SQRT_2 + pad,
    );
    (cx - rx, cy - ry, cx + rx, cy + ry)
}

/// `Balloon: around <id>`: a balloon under that text layer. Whether it was this action.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(AROUND.trim_end()) else {
        return false;
    };
    let id = rest
        .trim()
        .parse::<u32>()
        .unwrap_or_else(|_| e.painter.active_layer());
    let Some(index) = e.painter.layers().iter().position(|l| l.id == id) else {
        return true;
    };
    if e.painter.layers()[index].props.text.is_empty() {
        s.project.note = "Pick a text layer: the balloon goes round its words.".into();
        return true;
    }
    let Some([x0, y0, x1, y1]) = e.painter.layer_bounds(id) else {
        s.project.note = "That text layer is empty: type something first.".into();
        return true;
    };
    let oval = oval_round((x0, y0, x1, y1));
    let tip = default_tip(oval);
    let anchors: Vec<Anchor> = outline(oval, tip)
        .into_iter()
        .map(|p| Anchor { p, hin: p, hout: p })
        .collect();
    let mut sh = ShapeSpec::from_path(&PenPath {
        anchors,
        closed: true,
    });
    sh.fill = Some([1.0, 1.0, 1.0]);
    sh.stroke = Some([0.0, 0.0, 0.0]);
    sh.width = 3.0;
    let text_name = e.painter.layers()[index].props.name.clone();
    let made = super::shapes::add_spec(e, s, &sh, &format!("Balloon: {text_name}"));
    if made == 0 {
        s.project.note = "The balloon couldn't be drawn there.".into();
        return true;
    }
    // just under the text (added above it): one undo step with the adding
    if e.painter.move_layer(made, index) {
        e.painter.join_last_edits();
    }
    crate::shell::tour::did(s, "balloon:added");
    s.project.note =
        "A balloon round the text. Right-click it › Change the shape… to change it.".into();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_balloon_is_an_oval_with_a_tail_to_its_tip() {
        let oval = (0.0, 0.0, 200.0, 100.0);
        let tip = (80.0, 180.0);
        let pts = outline(oval, tip);
        assert_eq!(*pts.last().unwrap(), tip);
        // every other point is on the oval
        for &(x, y) in &pts[..pts.len() - 1] {
            let d = ((x - 100.0) / 100.0).powi(2) + ((y - 50.0) / 50.0).powi(2);
            assert!((d - 1.0).abs() < 1e-3, "{x} {y}");
        }
        // the gap for the tail is on the side facing the tip (below)
        let (first, last) = (pts[0], pts[pts.len() - 2]);
        assert!(first.1 > 50.0 && last.1 > 50.0, "{first:?} {last:?}");
        // the default tip is under the oval, and the oval holds the text's box
        let b = (10.0, 10.0, 110.0, 40.0);
        let o = oval_round(b);
        assert!(default_tip(o).1 > o.3);
        for (x, y) in [(b.0, b.1), (b.2, b.1), (b.0, b.3), (b.2, b.3)] {
            let (cx, cy, rx, ry) = (
                (o.0 + o.2) / 2.0,
                (o.1 + o.3) / 2.0,
                (o.2 - o.0) / 2.0,
                (o.3 - o.1) / 2.0,
            );
            assert!(((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) < 1.0);
        }
    }
}
