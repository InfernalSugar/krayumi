//! The design's tokens (the website's and the design canvas's Bento look): colours, corners
//! and spacing, in logical pixels (the interface scales them).

/// A colour from 0xRRGGBB, opaque.
pub const fn hex(v: u32) -> [f32; 4] {
    [
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
        1.0,
    ]
}

/// The same colour at `a` opacity.
pub const fn alpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Every drop shadow's colour, in every theme ([`Theme::shadow`]).
pub const SHADOW: [f32; 4] = hex(0x0A0A0D);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// the dark theme (the canvas's page stays white either way)
    pub dark_mode: bool,
    /// the page behind everything
    pub paper: [f32; 4],
    pub ink: [f32; 4],
    pub card: [f32; 4],
    pub coral: [f32; 4],
    /// on coral
    pub on_coral: [f32; 4],
    /// quiet fills and lines on paper
    pub line: [f32; 4],
    pub muted: [f32; 4],
    /// the timeline's dark card, its raised controls and lines
    pub dark: [f32; 4],
    pub dark_raised: [f32; 4],
    pub dark_line: [f32; 4],
    pub on_dark: [f32; 4],
    pub on_dark_muted: [f32; 4],
    /// keys, onion skin on
    pub highlight: [f32; 4],
    /// text and icons on an ink fill (a picked tab)
    pub on_ink: [f32; 4],
    /// quiet fills: the tab lists, wells, hovered buttons; pressed ones
    pub tablist: [f32; 4],
    pub pressed: [f32; 4],
    /// quiet text (details, notes), labels, what can't be used now
    pub subtle: [f32; 4],
    pub label: [f32; 4],
    pub disabled: [f32; 4],
    /// Live collaboration's button
    pub lilac: [f32; 4],
    /// around the page in the canvas's card
    pub desk: [f32; 4],
    /// a picked note
    pub note: [f32; 4],
    /// the keyboard's focus ring
    pub focus: [f32; 4],
    /// high contrast: quiet text and lines drawn strong
    pub high_contrast: bool,
    pub card_radius: f32,
    pub control_radius: f32,
    pub control_height: f32,
    pub gap: f32,
    pub pad: f32,
    pub text: f32,
    pub small: f32,
    pub heading: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            dark_mode: false,
            on_ink: hex(0xF6F4EF),
            tablist: hex(0xEFECE4),
            pressed: hex(0xE4E0D6),
            subtle: hex(0x5E5D63),
            label: hex(0x44434A),
            disabled: hex(0xA9A8AE),
            lilac: hex(0xD9D2FF),
            desk: hex(0xECE9E2),
            note: hex(0xFFF4D1),
            focus: hex(0x1A56DB),
            high_contrast: false,
            paper: hex(0xF6F4EF),
            ink: hex(0x16161A),
            card: hex(0xFFFFFF),
            coral: hex(0xE8492F),
            on_coral: hex(0xFFFFFF),
            line: hex(0xE4E1D8),
            muted: hex(0x55545A),
            dark: hex(0x16161A),
            dark_raised: hex(0x2A2A30),
            dark_line: hex(0x2B2B32),
            on_dark: hex(0xF6F4EF),
            on_dark_muted: hex(0xA9A8AE),
            highlight: hex(0xFFD84D),
            card_radius: 28.0,
            control_radius: 12.0,
            control_height: 44.0,
            gap: 8.0,
            pad: 20.0,
            text: 14.0,
            small: 12.0,
            heading: 28.0,
        }
    }
}

impl Theme {
    /// A surface's colour by its level (#1153): 0 round the canvas (the desk), 1 toolbars,
    /// corner clusters and pills, 2 cards and popovers, 3 a menu or popover opened from a
    /// card. Each is a step lighter than the one under it in a dark theme; a light one is
    /// the mirror (the top level white, greyer below).
    pub fn surface(&self, level: u8) -> [f32; 4] {
        let mix = |a: [f32; 4], b: [f32; 4], k: f32| {
            [
                a[0] + (b[0] - a[0]) * k,
                a[1] + (b[1] - a[1]) * k,
                a[2] + (b[2] - a[2]) * k,
                1.0,
            ]
        };
        let dark_page = self.dark_mode || self.paper[0] + self.paper[1] + self.paper[2] < 0.6;
        match level {
            0 => self.desk,
            1 => mix(self.desk, self.card, if dark_page { 0.55 } else { 0.6 }),
            2 => self.card,
            _ if dark_page => mix(self.card, self.ink, 0.07),
            _ => mix(self.card, hex(0xFFFFFF), 1.0),
        }
    }

    /// Grouped rows inside a card (inset-grouped sections): a step from the card.
    pub fn grouped(&self) -> [f32; 4] {
        let dark_page = self.dark_mode || self.paper[0] + self.paper[1] + self.paper[2] < 0.6;
        let k = if dark_page { 0.05 } else { 0.45 };
        let to = if dark_page { self.ink } else { self.desk };
        [
            self.card[0] + (to[0] - self.card[0]) * k,
            self.card[1] + (to[1] - self.card[1]) * k,
            self.card[2] + (to[2] - self.card[2]) * k,
            1.0,
        ]
    }

    /// A drop shadow's colour at `a` opacity: always a near-black, never the ink (the dark
    /// themes' ink is light, which made shadows a white glow, #1152). Dark themes get it a
    /// little stronger, so a panel still lifts off a dark page.
    pub fn shadow(&self, a: f32) -> [f32; 4] {
        let dark_page = self.dark_mode || self.paper[0] + self.paper[1] + self.paper[2] < 0.6;
        let a = if dark_page { (a * 2.2).min(0.6) } else { a };
        alpha(SHADOW, a)
    }

    /// The dark theme: the paper and the cards go dark, the ink light; coral, the timeline's
    /// dark card and the canvas's white page stay as they are.
    pub fn dark() -> Theme {
        Theme {
            dark_mode: true,
            paper: hex(0x121215),
            ink: hex(0xF2F1EE),
            card: hex(0x232329),
            line: hex(0x34343C),
            muted: hex(0xA9A8AE),
            on_ink: hex(0x16161A),
            tablist: hex(0x2A2A31),
            pressed: hex(0x3A3A43),
            subtle: hex(0xA9A8AE),
            label: hex(0xC9C8CD),
            disabled: hex(0x5E5D63),
            lilac: hex(0x453C78),
            desk: hex(0x121215),
            note: hex(0x3A3420),
            dark: hex(0x0E0E11),
            focus: hex(0x8AB4F8),
            ..Theme::default()
        }
    }

    /// The light or the dark theme (or the colour scheme picked, [`set_scheme`], which is
    /// light or dark itself).
    pub fn of(dark: bool) -> Theme {
        let picked = SCHEME.load(std::sync::atomic::Ordering::Relaxed) as usize;
        let mut t = match SCHEMES.get(picked.wrapping_sub(1)) {
            Some(id) => scheme(id).unwrap_or_default(),
            None if dark => Theme::dark(),
            None => Theme::default(),
        };
        // the person's own accent and surround (Settings), over either theme
        if let Some(c) = rgb_of(ACCENT.load(std::sync::atomic::Ordering::Relaxed)) {
            t.coral = c;
        }
        if let Some(c) = rgb_of(DESK.load(std::sync::atomic::Ordering::Relaxed)) {
            t.desk = c;
        }
        if CONTRAST.load(std::sync::atomic::Ordering::Relaxed) {
            t = t.contrasted();
        }
        t
    }

    /// High contrast: the paper and cards pure white (or black), quiet text as strong as
    /// the ink, lines and wells darker (or lighter), the ring thicker in colour.
    pub fn contrasted(mut self) -> Theme {
        self.high_contrast = true;
        if self.dark_mode {
            self.paper = hex(0x000000);
            self.card = hex(0x000000);
            self.ink = hex(0xFFFFFF);
            self.line = hex(0x8A8A94);
            self.tablist = hex(0x26262C);
            self.pressed = hex(0x4A4A55);
            self.subtle = hex(0xE6E6EA);
            self.label = hex(0xFFFFFF);
            self.muted = hex(0xE6E6EA);
            self.disabled = hex(0x9A9AA2);
            self.desk = hex(0x0A0A0C);
            self.focus = hex(0xFFD400);
        } else {
            self.paper = hex(0xFFFFFF);
            self.card = hex(0xFFFFFF);
            self.ink = hex(0x000000);
            self.line = hex(0x6A6A72);
            self.tablist = hex(0xDEDCD6);
            self.pressed = hex(0xC4C1B8);
            self.subtle = hex(0x1E1E22);
            self.label = hex(0x000000);
            self.muted = hex(0x2E2E33);
            self.disabled = hex(0x6A6A72);
            self.desk = hex(0xD8D6CF);
            self.focus = hex(0x0038C8);
        }
        self
    }
}

/// The colour schemes beyond Light and Dark (S17-T20, the subscription's): their ids, as
/// [`scheme`] knows them.
pub const SCHEMES: [&str; 4] = ["warm-paper", "pastel", "night-ink", "deep-sea"];

/// A colour scheme by its id ([`SCHEMES`]): a whole theme, light or dark. Each keeps text as
/// readable as Light and Dark do (see the tests).
pub fn scheme(id: &str) -> Option<Theme> {
    Some(match id {
        "warm-paper" => Theme {
            paper: hex(0xF3EBDD),
            card: hex(0xFBF6EC),
            ink: hex(0x2B2118),
            line: hex(0xE3D6C1),
            muted: hex(0x5C4D3C),
            on_ink: hex(0xFBF6EC),
            tablist: hex(0xEDE2CF),
            pressed: hex(0xE0D2BA),
            subtle: hex(0x65553F),
            label: hex(0x4A3C2E),
            disabled: hex(0xB3A48F),
            desk: hex(0xE8DCC6),
            note: hex(0xFFF0C9),
            coral: hex(0xB5502A),
            lilac: hex(0xE4D9F5),
            dark: hex(0x2B2118),
            dark_raised: hex(0x3D3024),
            dark_line: hex(0x45372A),
            on_dark: hex(0xFBF6EC),
            ..Theme::default()
        },
        "pastel" => Theme {
            paper: hex(0xF4F1FA),
            card: hex(0xFFFFFF),
            ink: hex(0x24213A),
            line: hex(0xE3DDF0),
            muted: hex(0x4F4A66),
            on_ink: hex(0xF4F1FA),
            tablist: hex(0xECE6F7),
            pressed: hex(0xDED6EF),
            subtle: hex(0x5D5875),
            label: hex(0x3E3956),
            disabled: hex(0xABA6BD),
            desk: hex(0xE9E4F4),
            note: hex(0xFFF2D6),
            coral: hex(0x7458CF),
            dark: hex(0x24213A),
            dark_raised: hex(0x35314F),
            dark_line: hex(0x3B3757),
            ..Theme::default()
        },
        "night-ink" => Theme {
            paper: hex(0x0B0D14),
            card: hex(0x151926),
            ink: hex(0xE8ECF5),
            line: hex(0x2A3042),
            muted: hex(0xA3ABC2),
            on_ink: hex(0x0B0D14),
            tablist: hex(0x1E2333),
            pressed: hex(0x2C3348),
            subtle: hex(0xA3ABC2),
            label: hex(0xC8CEDD),
            disabled: hex(0x545C73),
            desk: hex(0x0F121B),
            note: hex(0x33301E),
            coral: hex(0x4A78F0),
            lilac: hex(0x3A3F78),
            dark: hex(0x080A10),
            focus: hex(0x8AB4F8),
            ..Theme::dark()
        },
        "deep-sea" => Theme {
            paper: hex(0x0C1A1E),
            card: hex(0x13262B),
            ink: hex(0xE6F2F1),
            line: hex(0x24403F),
            muted: hex(0x9DBDBA),
            on_ink: hex(0x0C1A1E),
            tablist: hex(0x1A3236),
            pressed: hex(0x24444A),
            subtle: hex(0x9DBDBA),
            label: hex(0xC5DEDB),
            disabled: hex(0x4E6B6A),
            desk: hex(0x0E1F23),
            note: hex(0x2E3320),
            coral: hex(0x1F8A75),
            lilac: hex(0x2E4A6B),
            dark: hex(0x081417),
            focus: hex(0x7FD8C9),
            ..Theme::dark()
        },
        _ => return None,
    })
}

/// The colour scheme picked: 0 none (Light or Dark), else 1 + its place in [`SCHEMES`].
static SCHEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The interface in colour scheme `id` from now on ([`SCHEMES`]; None or another: Light or
/// Dark as set). Whether it changed.
pub fn set_scheme(id: Option<&str>) -> bool {
    let i = id
        .and_then(|id| SCHEMES.iter().position(|s| *s == id))
        .map_or(0, |i| i as u8 + 1);
    SCHEME.swap(i, std::sync::atomic::Ordering::Relaxed) != i
}

static CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The interface in high contrast from now on (or not).
pub fn set_high_contrast(on: bool) {
    CONTRAST.store(on, std::sync::atomic::Ordering::Relaxed);
}

static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The person's accent and the colour around the canvas: 0xRRGGBB, or [`NONE`] for the
/// theme's own.
static ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(NONE);
static DESK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(NONE);
const NONE: u32 = u32::MAX;

fn rgb_of(c: u32) -> Option<[f32; 4]> {
    (c != NONE).then(|| {
        let k = |sh: u32| ((c >> sh) & 255) as f32 / 255.0;
        [k(16), k(8), k(0), 1.0]
    })
}

/// The accent (the theme's coral) and the colour around the canvas (its desk) from now on:
/// 0xRRGGBB each, None for the theme's own. Whether it changed.
pub fn set_colours(accent: Option<u32>, desk: Option<u32>) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let a = accent.map_or(NONE, |c| c & 0xFF_FFFF);
    let d = desk.map_or(NONE, |c| c & 0xFF_FFFF);
    let changed = ACCENT.swap(a, Relaxed) != a;
    DESK.swap(d, Relaxed) != d || changed
}

/// The theme the interface is drawn in now (for colours named outside a pass's [`Theme`]).
pub fn current() -> Theme {
    Theme::of(DARK.load(std::sync::atomic::Ordering::Relaxed))
}

/// The interface is drawn dark from now on, or light.
pub fn set_dark(dark: bool) {
    DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: [f32; 4]) -> f32 {
        let lin = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// #1153: the surface levels step up in brightness in every theme (the dark ones at
    /// least 1.05 : 1 a step, as approved), so a menu stands out from the card it came from,
    /// a card from the toolbars, the toolbars from round the canvas.
    #[test]
    fn surfaces_step_up_a_level_at_a_time() {
        let mut themes = vec![Theme::default(), Theme::dark()];
        themes.extend(SCHEMES.iter().map(|id| scheme(id).unwrap()));
        for t in themes {
            let l: Vec<f32> = (0..4).map(|k| luminance(t.surface(k))).collect();
            for k in 0..3 {
                assert!(
                    l[k + 1] >= l[k],
                    "level {} isn't lighter than {} ({:?})",
                    k + 1,
                    k,
                    t.paper
                );
            }
        }
        let d = Theme::dark();
        for k in 0..3 {
            let (a, b) = (luminance(d.surface(k)), luminance(d.surface(k + 1)));
            assert!(
                (b + 0.05) / (a + 0.05) >= 1.05,
                "dark: level {} to {} too close",
                k,
                k + 1
            );
        }
        assert!(
            luminance(d.grouped()) > luminance(d.card),
            "grouped rows lift off the card"
        );
    }

    /// A shadow is never lighter than the page or the cards it falls on, in any theme (the
    /// dark ones used to get a white glow from the ink, #1152).
    #[test]
    fn shadows_are_darker_than_every_surface_in_every_theme() {
        let mut themes = vec![
            Theme::default(),
            Theme::dark(),
            Theme::default().contrasted(),
            Theme::dark().contrasted(),
        ];
        themes.extend(SCHEMES.iter().map(|id| scheme(id).unwrap()));
        for t in themes {
            let sh = t.shadow(0.14);
            for (name, under) in [("paper", t.paper), ("card", t.card), ("desk", t.desk)] {
                // (a pure black page, high contrast's dark: nothing is darker; the shadow
                // isn't lighter than it, near black itself)
                assert!(
                    luminance(sh) < luminance(under) || luminance(under) < 0.01,
                    "a shadow is lighter than the {name} in a theme ({:?})",
                    t.paper
                );
                assert!(luminance(sh) < 0.05, "a shadow is near black");
            }
            assert!(sh[3] > 0.0 && sh[3] <= 0.6, "a shadow keeps a soft opacity");
        }
    }

    /// Every colour scheme keeps its text readable (WCAG): the ink 7:1 on the paper, the
    /// cards and the wells, quiet text 4.5:1, text on the accent 3:1 (buttons' bold
    /// labels), as Light and Dark do.
    #[test]
    fn every_scheme_keeps_its_text_readable() {
        let mut all = vec![("light", Theme::default()), ("dark", Theme::dark())];
        all.extend(SCHEMES.iter().map(|id| (*id, scheme(id).unwrap())));
        let mut bad = Vec::new();
        for (name, t) in all {
            for (bg_name, bg) in [("paper", t.paper), ("card", t.card), ("tablist", t.tablist)] {
                for (fg_name, fg, least) in [
                    ("ink", t.ink, 7.0),
                    ("subtle", t.subtle, 4.5),
                    ("label", t.label, 4.5),
                    ("muted", t.muted, 4.5),
                ] {
                    let c = contrast(fg, bg);
                    if c < least {
                        bad.push(format!("{name}: {fg_name} on {bg_name} {c:.2}"));
                    }
                }
            }
            let c = contrast(t.on_coral, t.coral);
            if c < 3.0 {
                bad.push(format!("{name}: on the accent {c:.2}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A dark scheme says it's dark (icons and the canvas's marks follow), a light one light.
    #[test]
    fn schemes_say_whether_they_are_dark() {
        for id in SCHEMES {
            let t = scheme(id).unwrap();
            assert_eq!(t.dark_mode, luminance(t.paper) < 0.2, "{id}");
        }
    }
}
