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
    /// Draw together's button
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
    /// The dark theme: the paper and the cards go dark, the ink light; coral, the timeline's
    /// dark card and the canvas's white page stay as they are.
    pub fn dark() -> Theme {
        Theme {
            dark_mode: true,
            paper: hex(0x121215),
            ink: hex(0xF2F1EE),
            card: hex(0x1E1E23),
            line: hex(0x34343C),
            muted: hex(0xA9A8AE),
            on_ink: hex(0x16161A),
            tablist: hex(0x2A2A31),
            pressed: hex(0x3A3A43),
            subtle: hex(0xA9A8AE),
            label: hex(0xC9C8CD),
            disabled: hex(0x5E5D63),
            lilac: hex(0x453C78),
            desk: hex(0x17171B),
            note: hex(0x3A3420),
            dark: hex(0x0E0E11),
            focus: hex(0x8AB4F8),
            ..Theme::default()
        }
    }

    /// The light or the dark theme.
    pub fn of(dark: bool) -> Theme {
        let mut t = if dark {
            Theme::dark()
        } else {
            Theme::default()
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
