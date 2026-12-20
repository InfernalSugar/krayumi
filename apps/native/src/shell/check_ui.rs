//! Check my drawing on screen (S15-T01): the card beside the canvas with what the checks
//! found, their marks over the canvas (never on the picture), the key (Ctrl+Shift+K), and
//! Settings › Drawing checks. The engine runs the checks ([`crate::shell::engine::check`]).

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::theme::alpha;
use krayumi_ui::ui::{Frame, Kind, Rect};

use super::kit;
use crate::ai::{self, Provider};
use crate::settings::Settings;
use crate::shell::engine::check::CheckUi;
use crate::state::{Action, State};

/// The Help menu's item.
pub const ITEM: &str = "Check my drawing";
/// Settings' section.
pub const SECTION: &str = "Drawing checks";

/// The AI's marks' colour (the maths checks' are coral).
const AI_BLUE: [f32; 4] = [0.22, 0.47, 0.93, 1.0];

/// The key, the marks and the card.
pub fn build(f: &mut Frame, card: Rect, s: &mut State) {
    if s.home.shown {
        return;
    }
    if !f.typing() && f.take_ctrl_shift_key("k") {
        s.actions.push(Action::Other("Check: run".into()));
    }
    if !s.check.open {
        return;
    }
    if s.check.marks {
        marks(f, card, s);
    }
    taps(f, card, s);
    panel(f, card, s);
}

/// The proportions' marks: violet.
const VIOLET: [f32; 4] = [0.48, 0.3, 0.86, 1.0];

/// The marks tapped for Proportions, as dots (and the head's axis once there are two).
fn taps(f: &mut Frame, card: Rect, s: &State) {
    let c = &s.check;
    if c.taps.is_empty() || (!c.marking && !c.marks) {
        return;
    }
    let pts: Vec<(f32, f32)> = c
        .taps
        .iter()
        .map(|p| s.view.to_screen(card, p.0, p.1))
        .collect();
    if pts.len() >= 2 {
        f.put(Quad::segment(pts[0], pts[1], 2.0, alpha(VIOLET, 0.7)));
    }
    for p in &pts {
        f.put(Quad::rect(p.0 - 5.0, p.1 - 5.0, 10.0, 10.0, VIOLET).radius(5.0));
    }
}

/// The Proportions part of the card: the style, face or figure, Mark (or what to tap
/// next), and what was found. Its height.
fn proportions(f: &mut Frame, x: f32, y: f32, w: f32, c: &CheckUi, acts: &mut Vec<Action>) -> f32 {
    use crate::shell::engine::check::{PROP_BODY, PROP_FACE, PROP_MARK, PROP_STOP, PROP_STYLE};
    let t = f.theme();
    let top = y;
    let mut y = y;
    y += para(f, x, y, w, "Proportions", 15.0, t.ink, 800) + 4.0;
    y += para(
        f,
        x,
        y,
        w,
        "Tap points on your drawing: they're measured against anime proportions for the style.",
        12.0,
        kit::subtle(),
        500,
    ) + 8.0;
    let mut px = x;
    for (i, st) in critique::proportions::Style::ALL.iter().enumerate() {
        let lit = c.style() == *st;
        let bw = kit::pill_width(f, st.name());
        if kit::pill(
            f,
            &format!("check/style-{i}"),
            Rect::new(px, y, bw, 32.0),
            st.name(),
            if lit { Kind::Primary } else { Kind::Ghost },
            true,
        ) {
            acts.push(Action::Other(format!("{PROP_STYLE}{i}")));
        }
        px += bw + 4.0;
    }
    y += 40.0;
    let mut px = x;
    for (name, body, op) in [("Face", false, PROP_FACE), ("Figure", true, PROP_BODY)] {
        let bw = kit::pill_width(f, name);
        if kit::pill(
            f,
            &format!("check/prop-{}", name.to_lowercase()),
            Rect::new(px, y, bw, 32.0),
            name,
            if c.prop_body == body {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            true,
        ) {
            acts.push(Action::Other(op.into()));
        }
        px += bw + 4.0;
    }
    y += 40.0;
    // a figure: how it's seen and posed (heads tall is a straight-on, standing measure,
    // #1140); Auto takes the perspective guide's horizon
    if c.prop_body {
        use crate::shell::engine::check::{PROP_POSED, PROP_VIEW};
        let mut px = x;
        let views = std::iter::once((None, "Auto view")).chain(
            critique::proportions::View::ALL
                .iter()
                .enumerate()
                .map(|(i, v)| (Some(i), v.name())),
        );
        for (i, name) in views {
            let bw = kit::pill_width(f, name) - 8.0;
            if px + bw > x + w {
                px = x;
                y += 38.0;
            }
            let tag = i.map_or("auto".to_string(), |i| i.to_string());
            if kit::pill(
                f,
                &format!("check/view-{tag}"),
                Rect::new(px, y, bw, 32.0),
                name,
                if c.prop_view == i {
                    Kind::Primary
                } else {
                    Kind::Ghost
                },
                true,
            ) {
                acts.push(Action::Other(format!("{PROP_VIEW}{tag}")));
            }
            px += bw + 4.0;
        }
        y += 38.0;
        let name = "Sitting, crouching or bending";
        let bw = (kit::pill_width(f, name) - 8.0).min(w);
        if kit::pill(
            f,
            "check/posed",
            Rect::new(x, y, bw, 32.0),
            name,
            if c.prop_posed {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            true,
        ) {
            acts.push(Action::Other(PROP_POSED.into()));
        }
        y += 40.0;
    }
    if c.marking {
        let steps = c.steps();
        let i = c.taps.len().min(steps.len() - 1);
        y += para(
            f,
            x,
            y,
            w,
            &format!("Tap {} ({} of {}).", steps[i], i + 1, steps.len()),
            14.0,
            VIOLET,
            700,
        ) + 8.0;
        let bw = kit::pill_width(f, "Stop marking");
        if kit::pill(
            f,
            "check/prop-stop",
            Rect::new(x, y, bw, 34.0),
            "Stop marking",
            Kind::Ghost,
            true,
        ) {
            acts.push(Action::Other(PROP_STOP.into()));
        }
        y += 44.0;
    } else {
        let label = if c.prop_body {
            "Mark the figure"
        } else {
            "Mark the face"
        };
        let bw = kit::pill_width(f, label);
        if kit::pill(
            f,
            "check/prop-mark",
            Rect::new(x, y, bw, 36.0),
            label,
            Kind::Secondary,
            true,
        ) {
            acts.push(Action::Other(PROP_MARK.into()));
        }
        y += 46.0;
    }
    if let Some((fixes, praise)) = &c.prop {
        if fixes.is_empty() && praise.is_empty() {
            y += para(
                f,
                x,
                y,
                w,
                "Those marks are too close together to measure.",
                13.0,
                kit::subtle(),
                500,
            ) + 6.0;
        }
        for (i, fx) in fixes.iter().enumerate() {
            y += item(f, x, y, w, i + 1, &fx.title, &fx.tip, VIOLET);
        }
        for p in praise {
            y += para(f, x, y, w, &format!("✓ {p}"), 13.0, t.ink, 600) + 6.0;
        }
    }
    y - top + 12.0
}

/// A finding's marks over the canvas: a numbered ring where it is.
fn marks(f: &mut Frame, card: Rect, s: &State) {
    let t = f.theme();
    let (dw, dh) = (s.view.doc_w as f32, s.view.doc_h as f32);
    let side = dw.max(dh);
    let mut put = |n: usize, x: f32, y: f32, r: f32, c: [f32; 4]| {
        let (sx, sy) = s.view.to_screen(card, x * dw, y * dh);
        let rr = (r * side * s.view.zoom).max(10.0);
        f.put(
            Quad::rect(sx - rr, sy - rr, rr * 2.0, rr * 2.0, alpha(c, 0.08))
                .radius(rr)
                .border(2.5, c),
        );
        let b = 20.0;
        let (bx, by) = (sx + rr * 0.7 - b / 2.0, sy - rr * 0.7 - b / 2.0);
        f.put(Quad::rect(bx, by, b, b, c).radius(b / 2.0));
        let l = f.lay_out(
            &n.to_string(),
            &Style::body(12.0, t.on_ink).weight(800),
            None,
        );
        f.put_text(&l, bx + (b - l.width) / 2.0, by + (b - l.height) / 2.0);
    };
    if let Some(m) = &s.check.maths {
        for (i, fx) in m.fixes.iter().enumerate() {
            for mk in &fx.marks {
                put(i + 1, mk.x, mk.y, mk.r, t.coral);
            }
        }
    }
    if let Some(Ok(a)) = &s.check.ai {
        for (i, fx) in a.fixes.iter().enumerate() {
            if fx.r > 0.0 {
                put(i + 1, fx.x, fx.y, fx.r, AI_BLUE);
            }
        }
    }
    if let Some((fixes, _)) = &s.check.prop {
        for (i, fx) in fixes.iter().enumerate() {
            for mk in &fx.marks {
                put(i + 1, mk.x, mk.y, mk.r, VIOLET);
            }
        }
    }
}

/// A line of the card: its text laid out in `w`, at `y`; returns its height.
#[allow(clippy::too_many_arguments)]
fn para(
    f: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    text: &str,
    size: f32,
    c: [f32; 4],
    weight: u16,
) -> f32 {
    let l = f.lay_out(text, &Style::body(size, c).weight(weight), Some(w));
    f.put_text(&l, x, y);
    l.height
}

fn panel(f: &mut Frame, card: Rect, s: &mut State) {
    let ui = crate::shell::corners::clear_of(card);
    let w = (ui.w * 0.34).clamp(340.0, 440.0);
    // (short while there's nothing to show but where to turn checks on)
    let nothing =
        s.check.maths.is_none() && s.check.ai.is_none() && !s.check.ai_busy && !s.check.maths_busy;
    let h = if nothing {
        560.0f32.min(ui.h - 32.0)
    } else {
        (ui.h - 32.0).clamp(320.0, 820.0)
    };
    let rect = Rect::new(ui.right() - w - 16.0, ui.y + 16.0, w, h);
    let rect = crate::shell::corners::clear_of_cards(rect, s);
    let c = s.check.clone();
    let mut acts: Vec<Action> = Vec::new();
    let mut open_settings = false;
    f.overlay(|f| {
        let t = f.theme();
        f.block(rect);
        f.put(
            Quad::rect(rect.x + 2.0, rect.y + 8.0, rect.w, rect.h, t.shadow(0.14))
                .radius(22.0)
                .shadow(18.0),
        );
        f.put(
            Quad::rect(rect.x, rect.y, rect.w, rect.h, t.card)
                .radius(22.0)
                .border(1.0, t.line),
        );
        f.name_rect("window/Check my drawing", rect);
        let inner = rect.inset(22.0);
        let l = f.lay_out(ITEM, &Style::display(24.0, t.ink).weight(800), None);
        f.put_text(&l, inner.x, inner.y);
        // close
        let cr = Rect::new(inner.right() - 32.0, inner.y, 32.0, 32.0);
        if kit::close_button(f, "check/close", cr) || crate::shell::kit::esc(f) {
            acts.push(Action::Other("Check: close".into()));
        }
        f.describe("check/close", krayumi_ui::a11y::Role::Button, "Close the check");
        let mut y = inner.y + 44.0;
        // nothing switched on: where to turn it on
        if c.maths.is_none() && c.ai.is_none() && !c.ai_busy && !c.maths_busy {
            y += para(
                f,
                inner.x,
                y,
                inner.w,
                "Drawing checks are off. Turn on one or both in Settings › Drawing checks:",
                14.0,
                t.ink,
                600,
            ) + 10.0;
            for line in [
                "With maths: the app's own rules (tangents, wobbly lines, values, perspective…). Free, works offline.",
                "With AI: a teacher's eye on the whole drawing, using your own ChatGPT subscription or API key.",
            ] {
                y += para(f, inner.x + 10.0, y, inner.w - 10.0, &format!("• {line}"), 13.0, kit::subtle(), 500) + 6.0;
            }
            y += 8.0;
            let bw = kit::pill_width(f, "Open Settings");
            if kit::pill(f, "check/settings", Rect::new(inner.x, y, bw, 40.0), "Open Settings", Kind::Primary, true) {
                open_settings = true;
            }
            // (Proportions needs neither: it measures the marks you tap)
            let _ = proportions(f, inner.x, y + 56.0, inner.w, &c, &mut acts);
            return;
        }
        // the buttons: again, marks
        let again_w = kit::pill_width(f, "Check again");
        if kit::pill(f, "check/again", Rect::new(inner.x, y, again_w, 36.0), "Check again", Kind::Secondary, !c.ai_busy && !c.maths_busy) {
            acts.push(Action::Other("Check: run".into()));
        }
        let mw = kit::pill_width(f, "Hide marks");
        let label = if c.marks { "Hide marks" } else { "Show marks" };
        if kit::pill(f, "check/marks", Rect::new(inner.x + again_w + 8.0, y, mw, 36.0), label, Kind::Ghost, true) {
            acts.push(Action::Other("Check: marks".into()));
        }
        y += 48.0;
        // two tabs: the app's own rules, and the AI's eye
        let mut ctab = f.value("check/tab", 0.0) as usize;
        if kit::icon_choices(
            f,
            "check/tabs",
            Rect::new(inner.x, y, inner.w, 74.0),
            &CHECK_TABS,
            &mut ctab,
        ) {
            f.set_value("check/tab", ctab as f32);
        }
        y += 84.0;
        // the results scroll
        let body = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(40.0));
        let key = "check/body/height";
        let content = f.value(key, body.h).max(body.h);
        let mut measured = content;
        f.column_in(body, 0.0, |f| {
            f.scroll_area("check/body", body.h, content, |f| {
                let top = f.alloc(0.0, 0.0).y;
                let mut y = top;
                let x = body.x;
                let w = body.w - 12.0;
                if ctab == 0 {
                y += proportions(f, x, y, w, &c, &mut acts);
                if let Some(m) = &c.maths {
                    y += para(f, x, y, w, "With maths", 15.0, t.ink, 800) + 6.0;
                    if m.fixes.is_empty() {
                        y += para(f, x, y, w, "Nothing to fix that the rules can find.", 13.0, kit::subtle(), 500) + 6.0;
                    }
                    for (i, fx) in m.fixes.iter().enumerate() {
                        y += item(f, x, y, w, i + 1, &fx.title, &fx.tip, t.coral);
                    }
                    for p in &m.praise {
                        y += para(f, x, y, w, &format!("✓ {p}"), 13.0, t.ink, 600) + 6.0;
                    }
                    y += 12.0;
                }
                if c.maths_busy {
                    y += para(f, x, y, w, "Checking…", 14.0, kit::subtle(), 600) + 8.0;
                }
                }
                if ctab == 1 {
                if c.ai.is_none() && !c.ai_busy {
                    y += para(
                        f,
                        x,
                        y,
                        w,
                        "A teacher's eye on the whole drawing, using your own ChatGPT subscription or API key: turn it on in Settings › Drawing checks.",
                        13.0,
                        kit::subtle(),
                        500,
                    ) + 6.0;
                }
                if c.ai_busy {
                    y += para(f, x, y, w, &format!("Asking {}… (it can take a minute)", c.ai_name), 14.0, kit::subtle(), 600) + 8.0;
                }
                match &c.ai {
                    Some(Ok(a)) => {
                        y += para(f, x, y, w, &format!("With AI ({})", c.ai_name), 15.0, t.ink, 800) + 6.0;
                        y += para(f, x, y, w, &a.summary, 13.0, t.ink, 500) + 8.0;
                        for (i, fx) in a.fixes.iter().enumerate() {
                            y += item(f, x, y, w, i + 1, &fx.title, &fx.tip, AI_BLUE);
                        }
                        for p in &a.praise {
                            y += para(f, x, y, w, &format!("✓ {p}"), 13.0, t.ink, 600) + 6.0;
                        }
                        y += para(f, x, y, w, "The AI's advice is an opinion: trust your eye too.", 11.0, kit::subtle(), 500) + 4.0;
                    }
                    Some(Err(why)) => {
                        y += para(f, x, y, w, &format!("The AI couldn't check it: {why}"), 13.0, t.coral, 600) + 6.0;
                    }
                    None => {}
                }
                }
                let _ = f.alloc(0.0, (y - top).max(0.0));
                measured = y - top + 12.0;
            });
        });
        f.set_value(key, measured);
    });
    if open_settings {
        s.dialogs.settings.open = true;
        s.dialogs.settings.section = section_index();
    }
    s.actions.extend(acts);
}

/// The results' tabs: the app's own rules, and the AI's eye.
const CHECK_TABS: [(&str, &str); 2] = [
    ("M4 6h16 M4 11h16 M4 16h10", "With maths"),
    (
        "M12 3l2.5 6 6 2.5-6 2.5-2.5 6-2.5-6-6-2.5 6-2.5z",
        "With AI",
    ),
];

/// A numbered finding: its number in a dot of `c`, its title, its tip. Its height.
#[allow(clippy::too_many_arguments)]
fn item(
    f: &mut Frame,
    x: f32,
    y: f32,
    w: f32,
    n: usize,
    title: &str,
    tip: &str,
    c: [f32; 4],
) -> f32 {
    let t = f.theme();
    let b = 22.0;
    f.put(Quad::rect(x, y, b, b, c).radius(b / 2.0));
    let l = f.lay_out(
        &n.to_string(),
        &Style::body(12.0, t.on_ink).weight(800),
        None,
    );
    f.put_text(&l, x + (b - l.width) / 2.0, y + (b - l.height) / 2.0);
    let tx = x + b + 10.0;
    let tw = w - b - 10.0;
    let h1 = para(f, tx, y + 1.0, tw, title, 14.0, t.ink, 700);
    let h2 = para(f, tx, y + h1 + 4.0, tw, tip, 13.0, kit::subtle(), 500);
    h1 + h2 + 16.0
}

/// Where Drawing checks is among Settings' sections.
pub fn section_index() -> usize {
    crate::shell::dialogs::SECTIONS
        .iter()
        .position(|n| *n == SECTION)
        .unwrap_or(0)
}

/// Settings › Drawing checks: the two switches, the maths checks one by one, and the AI's
/// service, key and model (kept in `ai.json`, not with the settings).
pub fn section(f: &mut Frame, st: &mut Settings, c: &mut CheckUi, acts: &mut Vec<Action>) {
    let t = f.theme();
    let w = f.remaining().w.max(300.0);
    kit::text(
        f,
        "Check my drawing (Help › Check my drawing, or Ctrl+Shift+K) looks at a drawing you made yourself, with no reference, and says what to fix next. Both kinds of check are off until you turn them on.",
        13.0,
        kit::subtle(),
        400,
    );
    kit::group(f, "Maths");
    kit::setting(
        f,
        "Check with maths",
        "The app's own rules: free, offline, the same answer each time",
        52.0,
        |f, r| {
            kit::switch(f, "dialog/settings/check-maths", r, &mut st.check_maths);
        },
    );
    if st.check_maths {
        for (id, name) in critique::CHECKS {
            let mut on = !st.check_off.iter().any(|o| o == id);
            let was = on;
            kit::setting(f, &format!("   {name}"), "", 40.0, |f, r| {
                kit::switch(f, &format!("dialog/settings/check-{id}"), r, &mut on);
            });
            if on != was {
                st.check_off.retain(|o| o != id);
                if !on {
                    st.check_off.push(id.to_string());
                }
            }
        }
    }
    if !crate::shell::features::on(st, crate::shell::features::AI) {
        kit::text(
            f,
            "Check with AI is an optional extra, turned off: File › Settings… › Features turns it on.",
            13.0,
            kit::subtle(),
            500,
        );
        return;
    }
    kit::group(f, "AI");
    kit::setting(
        f,
        "Check with AI",
        "A teacher's eye on the whole drawing, using your own account",
        52.0,
        |f, r| {
            kit::switch(f, "dialog/settings/check-ai", r, &mut st.check_ai);
        },
    );
    if !st.check_ai {
        return;
    }
    let Some(mut a) = c.ai_settings.clone() else {
        kit::text(f, "…", 13.0, kit::subtle(), 500);
        return;
    };
    let before = a.clone();
    let names: Vec<&str> = Provider::ALL.iter().map(|p| p.name()).collect();
    let mut i = Provider::ALL
        .iter()
        .position(|p| *p == a.provider)
        .unwrap_or(0);
    let r = f.alloc(w, 48.0);
    if kit::choices(f, "dialog/settings/ai-provider", r, &names, &mut i) {
        a.provider = Provider::ALL[i];
        a.model.clear();
        c.key_typed.clear();
    }
    match a.provider {
        Provider::Codex => {
            kit::text(
                f,
                "Uses your ChatGPT subscription through OpenAI's Codex app, which you install and sign in to yourself (codex login). Krayumi runs it in its read-only sandbox, so it can't change any file, in a private folder holding only the picture, and asks it to look only at that.",
                13.0,
                kit::subtle(),
                400,
            );
            match &c.codex {
                Some((ok, said)) => {
                    kit::text(f, said, 13.0, if *ok { t.ink } else { t.coral }, 600)
                }
                None if c.codex_asked => {
                    kit::text(f, "Looking for the Codex app…", 13.0, kit::subtle(), 500)
                }
                None => {}
            }
            if !c.codex_asked {
                c.codex_asked = true;
                acts.push(Action::Other("Check: codex status".into()));
            }
            if kit::button(
                f,
                "dialog/settings/codex-again",
                "Look again",
                Kind::Ghost,
                true,
            ) {
                acts.push(Action::Other("Check: codex status".into()));
            }
        }
        Provider::OpenAi | Provider::Claude => {
            let (who, url) = if a.provider == Provider::OpenAi {
                ("OpenAI", "platform.openai.com/api-keys")
            } else {
                ("Anthropic", "console.anthropic.com (API keys)")
            };
            kit::text(
                f,
                &format!(
                    "Your own {who} API key ({url}). It's kept on this computer only, in a file only you can read, and sent only to {who}{}. Each check costs a little on your account.",
                    if a.provider == Provider::OpenAi {
                        " (or to the address below, if you give one)"
                    } else {
                        ""
                    }
                ),
                13.0,
                kit::subtle(),
                400,
            );
            let have = ai::masked(a.key());
            kit::setting(
                f,
                "API key",
                if have.is_empty() { "Not set" } else { &have },
                52.0,
                |f, r| {
                    f.row_in(Rect::new(r.x, r.y + 8.0, r.w, 36.0), 0.0, |f| {
                        f.text_field(
                            "dialog/settings/ai-key",
                            &mut c.key_typed,
                            if have.is_empty() {
                                "Paste your key"
                            } else {
                                "Paste a new key"
                            },
                            (r.w - 100.0).max(120.0),
                        );
                        f.then_right();
                        let ok = !c.key_typed.trim().is_empty();
                        if f.button("dialog/settings/ai-key-save", "Keep", Kind::Secondary)
                            .clicked
                            && ok
                        {
                            a.set_key(&c.key_typed);
                            c.key_typed.clear();
                        }
                    });
                },
            );
            if !a.key().is_empty()
                && kit::button(
                    f,
                    "dialog/settings/ai-key-forget",
                    "Forget the key",
                    Kind::Ghost,
                    true,
                )
            {
                a.set_key("");
            }
            if a.provider == Provider::OpenAi {
                kit::setting(
                    f,
                    "Address",
                    "Leave empty for OpenAI; or another service that speaks its API",
                    52.0,
                    |f, r| {
                        f.row_in(Rect::new(r.x, r.y + 8.0, r.w, 36.0), 0.0, |f| {
                            f.text_field(
                                "dialog/settings/ai-url",
                                &mut a.base_url,
                                "https://api.openai.com/v1",
                                r.w,
                            );
                        });
                    },
                );
                if !ai::address_ok(&a.base_url) {
                    kit::text(
                        f,
                        "The address must start with https:// (or be http:// to this computer): your key isn't sent anywhere else.",
                        12.0,
                        t.coral,
                        600,
                    );
                }
            }
        }
    }
    let default_model = a.provider.default_model();
    kit::setting(
        f,
        "Model",
        if default_model.is_empty() {
            "Empty: the Codex app's own"
        } else {
            "Empty: the usual one"
        },
        52.0,
        |f, r| {
            f.row_in(Rect::new(r.x, r.y + 8.0, r.w, 36.0), 0.0, |f| {
                let hint = if default_model.is_empty() {
                    "the app's default"
                } else {
                    default_model
                };
                f.text_field("dialog/settings/ai-model", &mut a.model, hint, r.w);
            });
        },
    );
    kit::text(
        f,
        "Only the picture of your drawing (shrunk) and its size go to the service you chose, and only when you press Check my drawing.",
        12.0,
        kit::subtle(),
        400,
    );
    if a != before {
        if let Err(e) = ai::save(&a) {
            kit::text(f, &format!("Couldn't keep these: {e}"), 12.0, t.coral, 600);
        }
        c.ai_settings = Some(a);
    }
}
