//! What gestures and the pen's buttons do (S18-T27): each finger gesture (`touch::Gesture`)
//! and each of the pen's two side buttons is given an action, in Settings › Pen and canvas
//! › Gestures and pen buttons. An action is one of the app's own (the quick ring, the
//! eyedropper at that place, the eraser while the button's held, clearing the layer) or any
//! keyboard-shortcut action, by the ids `shortcuts` and `devices::map` use.

use crate::settings::Settings;
use crate::shell::touch::{Gesture, GestureSet};

/// The app's own actions: (id, name). The rest are shortcut ids.
pub const SPECIALS: [(&str, &str); 6] = [
    (NONE, "Nothing"),
    (PAN_HELD, "Move the canvas while held"),
    (RING, "Open the quick ring"),
    (EYEDROPPER, "Eyedropper (pick the colour there)"),
    (ERASER, "Eraser while held"),
    (CLEAR_LAYER, "Clear the layer"),
];
pub const NONE: &str = "none";
pub const RING: &str = "ring";
pub const EYEDROPPER: &str = "eyedropper";
pub const ERASER: &str = "eraser-held";
pub const CLEAR_LAYER: &str = "clear-layer";
/// the canvas moves with the pen while the button's held (as Space held), #1162
pub const PAN_HELD: &str = "pan-held";
/// The pen's buttons as they start (#1162, the tablet drivers' usual): the lower one moves
/// the canvas while held, the upper one picks a colour while held.
pub const PEN_USUAL: [&str; 2] = [PAN_HELD, EYEDROPPER];

/// What a gesture or a pen button does, as the shell carries it out.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    Nothing,
    /// the quick ring opens there
    Ring,
    /// the colour there picked
    Pick,
    /// the eraser while it's held (the tool before, back after)
    EraserHeld,
    /// the canvas moved with the pen while it's held
    PanHeld,
    /// the layer cleared
    ClearLayer,
    /// a shortcut action, pressed as its key
    Key(&'static str),
}

/// What action `id` runs.
pub fn run(id: &str) -> Run {
    match id {
        RING => Run::Ring,
        EYEDROPPER => Run::Pick,
        ERASER => Run::EraserHeld,
        PAN_HELD => Run::PanHeld,
        CLEAR_LAYER => Run::ClearLayer,
        other => crate::shell::shortcuts::action(other).map_or(Run::Nothing, |a| Run::Key(a.id)),
    }
}

/// An action's name, as Settings shows it.
pub fn label(id: &str) -> String {
    SPECIALS
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, n)| n.to_string())
        .or_else(|| crate::shell::shortcuts::action(id).map(|a| a.label.to_string()))
        .unwrap_or_else(|| "Nothing".into())
}

/// Every action that can be given, for `pen` (the eraser while held is the pen's only), in
/// the order Settings lists them.
pub fn choices(pen: bool) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = SPECIALS
        .iter()
        .filter(|(k, _)| pen || (*k != ERASER && *k != PAN_HELD))
        .map(|(k, n)| (k.to_string(), n.to_string()))
        .collect();
    v.extend(
        crate::shell::shortcuts::ACTIONS
            .iter()
            .filter(|a| !["undo", "flip", "flip-keys"].contains(&a.id))
            .map(|a| (a.id.to_string(), a.label.to_string())),
    );
    v
}

/// The usual action of each gesture, and whether it starts on.
pub fn usual(g: Gesture) -> (&'static str, bool) {
    match g {
        Gesture::Hold => (EYEDROPPER, true),
        Gesture::FourTap => ("full-screen", true),
        Gesture::Scrub => (CLEAR_LAYER, false),
        Gesture::QuickPinch => ("fit", true),
    }
}

/// Gesture `g`'s action, if it's on.
pub fn action_of(st: &Settings, g: Gesture) -> Option<String> {
    let (act, on) = usual(g);
    let on = st.gesture_on.get(g.key()).copied().unwrap_or(on);
    on.then(|| {
        st.gesture_do
            .get(g.key())
            .cloned()
            .unwrap_or_else(|| act.to_string())
    })
}

/// Pen button `k`'s action (0: the first, 1: the second).
pub fn pen_action(st: &Settings, k: usize) -> String {
    st.pen_buttons
        .get(k)
        .cloned()
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| PEN_USUAL[k.min(1)].into())
}

/// The gestures that are on, for the touches.
pub fn set_of(st: &Settings) -> GestureSet {
    let on = |g| action_of(st, g).is_some_and(|a| a != NONE);
    GestureSet {
        hold: on(Gesture::Hold),
        hold_ms: st.hold_ms.clamp(200, 2000),
        four_tap: on(Gesture::FourTap),
        scrub: on(Gesture::Scrub),
        quick_pinch: on(Gesture::QuickPinch),
        held_undo: st.held_undo,
    }
}

thread_local! {
    /// The pen's side buttons as last seen (bits: button 1, 2…), and the last one pressed
    /// and when: Settings' live test (#1162).
    static PEN_NOW: std::cell::Cell<(u32, Option<(u32, std::time::Instant)>)> =
        const { std::cell::Cell::new((0, None)) };
}

/// The pen's side buttons now (the shell's, from each pen event): `newly` those just
/// pressed.
pub fn pen_seen(buttons: u32, newly: u32) {
    PEN_NOW.with(|p| {
        let (_, last) = p.get();
        let last = if newly != 0 {
            Some((newly.trailing_zeros(), std::time::Instant::now()))
        } else {
            last
        };
        p.set((buttons, last));
    });
}

/// The pen's buttons held now, and the last one pressed and when (Settings' live test).
pub fn pen_now() -> (u32, Option<(u32, std::time::Instant)>) {
    PEN_NOW.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_gestures_and_buttons_and_any_shortcut() {
        let mut st = Settings::default();
        assert_eq!(action_of(&st, Gesture::Hold).as_deref(), Some(EYEDROPPER));
        assert_eq!(action_of(&st, Gesture::Scrub), None, "scrub starts off");
        assert_eq!(
            pen_action(&st, 0),
            PAN_HELD,
            "the lower button moves the canvas"
        );
        assert_eq!(
            pen_action(&st, 1),
            EYEDROPPER,
            "the upper one picks a colour"
        );
        assert_eq!(run(PAN_HELD), Run::PanHeld);
        let g = set_of(&st);
        assert!(g.hold && g.four_tap && g.quick_pinch && g.held_undo && !g.scrub);
        st.gesture_on.insert("scrub".into(), true);
        st.gesture_do.insert("four-tap".into(), "onion".into());
        assert_eq!(action_of(&st, Gesture::Scrub).as_deref(), Some(CLEAR_LAYER));
        assert_eq!(
            run(&action_of(&st, Gesture::FourTap).unwrap()),
            Run::Key("onion")
        );
        assert_eq!(run("eraser-held"), Run::EraserHeld);
        assert_eq!(run("nonsense"), Run::Nothing);
        assert!(choices(true).iter().any(|c| c.0 == ERASER));
        assert!(
            !choices(false).iter().any(|c| c.0 == ERASER),
            "fingers: no eraser held"
        );
        assert_eq!(label("fit"), "Fit the canvas");
    }

    /// #1162's live test: the buttons held, and the last one pressed.
    #[test]
    fn the_pen_buttons_pressed_are_seen() {
        pen_seen(0, 0);
        assert_eq!(pen_now().0, 0);
        pen_seen(2, 2);
        let (held, last) = pen_now();
        assert_eq!(held, 2);
        assert_eq!(last.map(|l| l.0), Some(1), "button 2 last pressed");
        pen_seen(0, 0);
        assert_eq!(pen_now().0, 0, "let go");
        assert_eq!(pen_now().1.map(|l| l.0), Some(1), "still the last pressed");
    }
}
