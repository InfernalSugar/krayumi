//! Guide mode, "What's this?" (Help › Guide mode, Shift+F1, ?): while it's on, pointing at
//! any control outlines it, and pressing it opens its Help card instead of doing what it
//! does. Menus still open (their buttons and right-clicks work as usual), so their items
//! can be pointed at too. Escape (or the mode's pill) leaves it.
//!
//! The controls are known by their names (krayumi_ui keeps them while the mode is on);
//! [`entry_for`] says which Help entry each one is.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Rect, Ui};

use crate::shell::help::catalogue;
use crate::state::State;

/// Guide mode's state (in [`State`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuideUi {
    pub on: bool,
    /// a press it took (its release is taken too)
    held: bool,
    /// the control pressed (its name), to show its card
    pub picked: Option<String>,
    /// what was pressed and had no card (said for a moment)
    pub nothing: Option<std::time::Instant>,
}

/// Guide mode on or off.
pub fn toggle(s: &mut State) {
    s.guide.on = !s.guide.on;
    s.guide.picked = None;
    krayumi_ui::ui::keep_names(s.guide.on);
}

/// Controls a press still works on in guide mode: what opens a menu.
fn passes(name: &str) -> bool {
    name.ends_with("/button") || name == "dialog/help" || name.starts_with("guide/")
}

/// A press (or its release) at (x, y): taken by guide mode (true), the control under it
/// noted to show its card.
pub fn catches(s: &mut State, ui: &Ui, x: f32, y: f32, pressed: bool) -> bool {
    if !pressed {
        return std::mem::take(&mut s.guide.held);
    }
    if !s.guide.on {
        return false;
    }
    let hit = ui.named_at(x, y);
    // (Help's own window, opened from a pick, works as usual; so does the mode's pill)
    if s.help.open || hit.as_ref().is_some_and(|h| passes(&h.0)) {
        return false;
    }
    s.guide.held = true;
    s.guide.picked = Some(hit.map_or_else(|| "region/canvas".to_string(), |h| h.0));
    true
}

/// The current tool's entry.
fn tool_entry(s: &State) -> Option<String> {
    crate::shell::help_ui::context_entry(s)
}

/// The entry covering offer `key` (`kind:label`).
fn covering(key: &str) -> Option<String> {
    catalogue().covering(key).next().map(|f| f.id.clone())
}

/// Which Help entry control `name` is (None: none).
pub fn entry_for(name: &str, s: &State) -> Option<String> {
    // a menu's item: what the menu offers
    if let Some((menu, item)) = name.split_once("/text/") {
        let kind = match menu {
            "header/file" => "file",
            "header/view" => "view",
            "header/help" => "help",
            "canvas/menu" => "canvas",
            "canvas/selection" => "selection",
            "panel/layer-menu" | "panel/blend-menu" => "layer",
            "panel/group-menu" => "group",
            "panel/colour-menu" => "colour",
            "panel/palette-menu" => "palette",
            "panel/note-menu" => "note",
            "panel/stage-menu" => "stage",
            _ => "",
        };
        if let Some(e) = covering(&format!("{kind}:{item}")) {
            return Some(e);
        }
        // (one of a menu's chips, "Rotate view › 90° left": its group's entry)
        if let Some((group, _)) = item.split_once(" › ")
            && let Some(e) = covering(&format!("{kind}:{group}"))
        {
            return Some(e);
        }
        // (a blend mode's name: blend modes; a stage's: stages)
        return match menu {
            "panel/blend-menu" | "panel/paint-blend-menu" => Some("layers.blend".into()),
            "panel/stage-menu" => Some("anim.stages".into()),
            "header/workspaces" => Some("view.workspaces-edit".into()),
            "panel/brush-menu" | "panel/brush-category" => Some("tool.brush".into()),
            _ if menu.starts_with("strips/") => Some("anim.timeline".into()),
            _ => None,
        };
    }
    let num = |prefix: &str| -> Option<usize> { name.strip_prefix(prefix)?.parse().ok() };
    if let Some(t) = name.strip_prefix("tools/") {
        if t == "swatch" {
            return Some("colour.palettes".into());
        }
        return covering(&format!("tool:{t}"));
    }
    if let Some(i) = num("header/tab/") {
        let w = s.settings.workspaces.get(i)?;
        return covering(&format!("workspace:{}", w.name)).or(Some("view.workspaces-edit".into()));
    }
    if let Some(i) = num("panel/tab/") {
        let tab = crate::shell::panel::tabs_for(s.workspace).get(i)?.0;
        return covering(&format!("panel:{tab}"));
    }
    if let Some(i) = num("dialog/settings/section/") {
        let sec = crate::shell::dialogs::SECTIONS.get(i)?;
        return covering(&format!("settings:{sec}"));
    }
    // an entry naming this control as its Show me
    if let Some(f) = catalogue()
        .features
        .iter()
        .find(|f| f.show.as_deref() == Some(name))
    {
        return Some(f.id.clone());
    }
    // by family, most particular first
    const MAP: &[(&str, &str)] = &[
        ("bug/", "file.bug"),
        ("canvas/comment", "review.workspace"),
        ("canvas/pin/", "review.notes"),
        ("canvas/shape-", "tool.shape"),
        ("canvas/guides/lights", "guides.lights"),
        ("canvas/guides/", "guides"),
        ("header/export", "file.export"),
        ("header/mark", "start.start-page"),
        ("header/undo", "start.undo"),
        ("header/redo", "start.undo"),
        ("header/together", "together"),
        ("header/mode/", "settings.simple-mode"),
        ("header/xp", "start.xp"),
        ("panel/brush-edit", "brush.creator"),
        ("panel/brush-new", "brush.creator"),
        ("panel/brush-import", "brush.creator"),
        ("panel/brush-texture", "brush.creator"),
        ("panel/size", "brush.size"),
        ("panel/paint-blend", "layers.blend"),
        ("panel/close-gaps", "tool.fill"),
        ("panel/fill-under", "tool.fill"),
        ("panel/brush", "tool.brush"),
        ("panel/opacity", "tool.brush"),
        ("panel/steady", "tool.brush"),
        ("panel/taper", "brush.taper"),
        ("panel/swatch/", "colour.swatch"),
        ("panel/named/", "colour.swatch"),
        ("panel/palette", "colour.palettes"),
        ("panel/field", "colour.palettes"),
        ("panel/hex", "colour.palettes"),
        ("panel/colour2", "colour.second"),
        ("panel/harmony", "colour.palettes"),
        ("panel/recent/", "colour.palettes"),
        ("panel/note", "review.notes"),
        ("panel/post", "review.notes"),
        ("panel/mask/", "layers.masks"),
        ("panel/group", "layers.groups"),
        ("panel/adjust", "colour.adjustments"),
        ("panel/", "layers.basics"),
        ("region/panel", "start.panel"),
        ("region/strip", "anim.timeline"),
        ("shell/edge/", "view.bars"),
        ("strips/camera", "scenes.cuts"),
        ("strips/tray/Cut", "scenes.cuts"),
        ("strips/tray/Scene", "scenes.cuts"),
        ("strips/tray/Hold", "anim.holds"),
        ("strips/tray/Mark", "anim.marks"),
        ("strips/tray/New", "anim.keys"),
        ("strips/tray/Frames", "anim.frames"),
        ("strips/new-drawing", "anim.keys"),
        ("strips/new-layer", "layers.basics"),
        ("strips/eye/", "layers.basics"),
        ("strips/solo/", "anim.timeline"),
        ("strips/grid", "anim.timeline"),
        ("strips/grip", "anim.timeline"),
        ("strips/size", "anim.timeline"),
        ("strips/onion-", "anim.onion"),
        ("strips/person", "together.frames"),
        ("strips/next-note", "review.notes"),
        ("strips/previous-note", "review.notes"),
        ("strips/approve", "review.approve"),
        ("strips/ask", "review.approve"),
        ("strips/next-", "anim.frames"),
        ("strips/previous-", "anim.frames"),
        ("strips/onion", "anim.onion"),
        ("strips/play", "anim.play"),
        ("strips/fps", "anim.play"),
        ("strips/loop", "anim.play"),
        ("strips/stage", "anim.stages"),
        ("strips/show", "anim.stages"),
        ("strips/sound-lipsync", "sound.lipsync"),
        ("strips/sound-beats", "sound.beats"),
        ("strips/sound-mixer", "sound.mixer"),
        ("strips/sound-solo", "sound.mixer"),
        ("sound-mixer/", "sound.mixer"),
        ("coach/", "anim.coach"),
        ("game/", "file.games"),
        ("library/", "anim.library"),
        ("bones/sliders/driver", "anim.joint-shapes"),
        ("bones/sliders/full", "anim.joint-shapes"),
        ("bones/sliders", "anim.pose-sliders"),
        ("motion/parent", "anim.parents"),
        ("motion/peg", "anim.parents"),
        ("motion/pivot", "anim.parents"),
        ("bones/fix", "anim.joint-shapes"),
        ("bones/bend/shaped", "anim.joint-shapes"),
        ("bones/drag", "anim.limbs"),
        ("bones/plant", "anim.limbs"),
        ("bones/unplant", "anim.limbs"),
        ("bones/unstretch", "anim.limbs"),
        ("bones/wind", "anim.wind"),
        ("bones/bend", "anim.deformers"),
        ("bones/breakdown", "anim.breakdown"),
        ("bones/cycle", "anim.reuse"),
        ("bones/name/", "anim.reuse"),
        ("library/cycle", "anim.reuse"),
        ("timesheet/", "anim.timesheets"),
        ("retime/", "anim.retime"),
        ("clips/", "anim.clips"),
        ("walk/", "anim.walk-cycle"),
        ("boil/", "anim.boil"),
        ("perform/", "anim.live"),
        ("fill-check/", "anim.fill-check"),
        ("colour-script/", "anim.colour-script"),
        ("light/", "colour.light-shadow"),
        ("lights/", "guides.lights"),
        ("track/", "anim.track-point"),
        ("pencil/", "anim.pencil-test"),
        ("shake/", "anim.camera-shake"),
        ("camera/", "anim.camera-moves"),
        ("finish/", "anim.finishing"),
        ("inbetween/", "anim.inbetweens"),
        ("smear/", "anim.smear"),
        ("record/", "sound.record"),
        ("strips/sound-record", "sound.record"),
        ("particles/", "anim.particles"),
        ("webtoon/", "export.webtoon"),
        ("corners/", "settings.interface"),
        ("sprite/", "drawing.game-sprite"),
        ("print/", "file.print"),
        ("find/", "view.find-references"),
        ("labels/", "layers.colour-labels"),
        ("title/", "anim.titles"),
        ("handoff/", "scenes.hand-off"),
        ("export/burn", "file.burn-in"),
        ("rate/", "anim.frame-rate"),
        ("project/keep-timing", "anim.frame-rate"),
        ("shots/", "anim.shot-board"),
        ("video-ref/", "anim.video-ref"),
        ("strips/range-end", "anim.retime"),
        ("cut/transition", "scenes.transitions"),
        ("strips/transition-length", "scenes.transitions"),
        ("board/", "scenes.storyboard"),
        ("batch/", "file.batch-export"),
        ("paper/", "anim.paper"),
        ("bones/spring", "anim.springs"),
        ("bones/bake", "anim.springs"),
        ("bones/", "anim.bones"),
        ("weight/", "layers.line-weight"),
        ("replay/", "file.replay"),
        ("strips/sound", "sound.lipsync"),
        ("strips/", "anim.timeline"),
        ("export/", "file.export"),
        ("comps/", "layers.comps"),
        ("artboards/", "artboards"),
        ("paint3d/", "paint3d"),
        ("adjust/balance", "colour.balance"),
        ("adjust/keep-light", "colour.balance"),
        ("adjust/", "colour.adjustments"),
        ("actions/", "file.actions"),
        ("motion/curve", "anim.motion-curves"),
        ("motion/preset", "anim.motion-curves"),
        ("motion/copy-curve", "anim.motion-curves"),
        ("motion/paste-curve", "anim.motion-curves"),
        ("motion/straighten", "anim.motion-curves"),
        ("motion/chart", "anim.motion-curves"),
        ("motion/", "anim.motion"),
        ("colorize/", "colour.colorize"),
        ("games/", "together.games"),
        ("together/start/game", "together.games"),
        ("together/go/", "together.frames"),
        ("together/follow/", "together.frames"),
        ("together/unfollow", "together.frames"),
        ("together/", "together"),
        ("help/", "start.help"),
        ("spotlight/", "start.help"),
        ("dialog/settings", "settings"),
        ("dialog/shape", "tool.shape"),
        ("dialog/canvas", "canvas.size"),
        ("dialog/new", "file.new"),
        ("dialog/style", "layers.style"),
        ("dialog/fill", "layers.fill"),
        ("dialog/refine", "sel.refine"),
        ("dialog/project", "file.project-settings"),
        ("dialog/versions", "file.versions"),
        ("dialog/about", "start.about"),
        ("dialog/help", "start.help"),
    ];
    if let Some((_, e)) = MAP.iter().find(|(p, _)| name.starts_with(p)) {
        return Some(e.to_string());
    }
    // the canvas, its pill and the tools' settings: the tool in use
    if name.starts_with("region/canvas") || name.starts_with("canvas/") {
        return tool_entry(s);
    }
    None
}

/// Its keys, early in the pass (before the canvas takes Escape): ? turns it on or off (not
/// while typing; Shift+F1 is the header's), Escape leaves it.
pub fn keys(f: &mut Frame, s: &mut State) {
    if !f.typing() && (f.take_plain_key("question") || f.take_shift_key("question")) {
        toggle(s);
    }
    if s.guide.on && !s.help.open && !f.any_open() && f.take_key("Escape", false) {
        toggle(s);
    }
}

/// Each pass, after everything (with Help's window drawn): the pill, the control under the
/// pointer outlined, a pick shown as its card.
pub fn build(f: &mut Frame, win: Rect, s: &mut State) {
    // Shift+F1 or ? turn it on or off (not while typing)
    if !s.guide.on {
        return;
    }
    if let Some(name) = s.guide.picked.take() {
        match entry_for(&name, s) {
            Some(id) => s.help.show(Some(&id)),
            None => s.guide.nothing = Some(std::time::Instant::now()),
        }
    }
    let t = f.theme();
    let p = f.pointer();
    let hover = (!s.help.open)
        .then(|| f.named_at(p.x, p.y))
        .flatten()
        .filter(|(n, _)| !passes(n) && !n.starts_with("region/") && entry_for(n, s).is_some());
    let nothing = s
        .guide
        .nothing
        .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1600));
    let mut leave = false;
    f.overlay(|f| {
        if let Some((_, r)) = &hover {
            let r = r.inset(-3.0);
            f.put(
                Quad::rect(r.x, r.y, r.w, r.h, alpha(t.coral, 0.08))
                    .radius(10.0)
                    .border(2.5, t.coral),
            );
        }
        // the pill, at the top in the middle
        let text = if nothing {
            "Nothing to explain there: try another control"
        } else {
            "Guide mode: click anything to see what it is · Esc to leave"
        };
        let l = f.lay_out(text, &Style::body(13.0, t.on_coral).weight(700), None);
        let (w, h) = (l.width + 28.0 + 72.0, 40.0);
        let r = Rect::new(win.x + (win.w - w) / 2.0, win.y + 150.0, w, h);
        f.block(r);
        f.put(
            Quad::rect(r.x, r.y + 4.0, r.w, r.h, t.shadow(0.2))
                .radius(20.0)
                .shadow(10.0),
        );
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.coral).radius(20.0));
        f.put_text(&l, r.x + 14.0, r.y + (h - l.height) / 2.0);
        // (its own back: "Leave" is drawn in coral, unreadable straight on the coral pill)
        let b = Rect::new(r.right() - 66.0, r.y + 4.0, 62.0, 32.0);
        f.put(Quad::rect(b.x, b.y, b.w, b.h, t.card).radius(16.0));
        if crate::shell::kit::pill(
            f,
            "guide/leave",
            b,
            "Leave",
            krayumi_ui::ui::Kind::Secondary,
            true,
        ) {
            leave = true;
        }
    });
    if leave {
        toggle(s);
    } else {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_have_their_entries() {
        let s = State::demo();
        let e = |n: &str| entry_for(n, &s);
        assert_eq!(e("tools/Brush").as_deref(), Some("tool.brush"));
        assert_eq!(
            e("header/file/text/Export…").as_deref(),
            Some("file.export")
        );
        assert_eq!(
            e("canvas/menu/text/Artboards…").as_deref(),
            Some("artboards")
        );
        assert_eq!(
            e("panel/layer-menu/text/Merge down").as_deref(),
            Some("layers.basics")
        );
        assert_eq!(
            e("panel/blend-menu/text/Multiply").as_deref(),
            Some("layers.blend")
        );
        assert_eq!(e("header/tab/0").as_deref(), Some("start.workspaces"));
        assert_eq!(e("strips/onion").as_deref(), Some("anim.onion"));
        assert_eq!(e("bug/button").as_deref(), Some("file.bug"));
        assert_eq!(
            e("region/canvas").as_deref(),
            Some("tool.brush"),
            "the tool in use"
        );
        assert!(e("nonsense/thing").is_none());
        assert!(passes("header/file/button"));
    }
}
