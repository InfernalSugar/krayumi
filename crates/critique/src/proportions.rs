//! Anime proportions (S20-T15): marks placed on a face or a figure, measured against a
//! style's ranges. Maths only, like the other checks (ADR-0002).
//!
//! - **Face:** the top of the head and the chin give the head's height and its axis (a
//!   tilted head is measured along its tilt); the eyes' corners give the eye line, the
//!   spacing between the eyes and their size; the nose and the mouth where they sit. Each
//!   is a share of the head's height, measured from the top.
//! - **Body:** the top of the head, the chin and the feet give how many heads tall.
//!
//! Each finding quotes the measured and the expected numbers, says which way to move and
//! how far (document pixels), and names the lesson and drill that teach it ([`learn`]).

use crate::{Finding, Mark};

pub type P = (f32, f32);

/// The styles, youngest look first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Chibi,
    Young,
    Teen,
    Adult,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Chibi, Style::Young, Style::Teen, Style::Adult];

    pub fn name(self) -> &'static str {
        match self {
            Style::Chibi => "Chibi",
            Style::Young => "Young",
            Style::Teen => "Teen",
            Style::Adult => "Adult",
        }
    }

    /// The ranges (low, high) for this style: eye line, eye spacing (centre to centre),
    /// eye width, nose, mouth (shares of the head's height, from the top), heads tall.
    pub fn ranges(self) -> Ranges {
        match self {
            Style::Chibi => Ranges {
                eye_line: (0.58, 0.70),
                spacing: (0.36, 0.50),
                eye_size: (0.20, 0.32),
                nose: (0.74, 0.86),
                mouth: (0.80, 0.92),
                heads: (2.0, 3.2),
            },
            Style::Young => Ranges {
                eye_line: (0.54, 0.64),
                spacing: (0.32, 0.44),
                eye_size: (0.17, 0.26),
                nose: (0.72, 0.82),
                mouth: (0.80, 0.90),
                heads: (4.0, 5.6),
            },
            Style::Teen => Ranges {
                eye_line: (0.50, 0.60),
                spacing: (0.30, 0.40),
                eye_size: (0.14, 0.22),
                nose: (0.70, 0.80),
                mouth: (0.80, 0.89),
                heads: (6.0, 7.2),
            },
            Style::Adult => Ranges {
                eye_line: (0.48, 0.56),
                spacing: (0.28, 0.38),
                eye_size: (0.12, 0.19),
                nose: (0.68, 0.78),
                mouth: (0.79, 0.88),
                heads: (7.0, 8.6),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ranges {
    pub eye_line: (f32, f32),
    pub spacing: (f32, f32),
    pub eye_size: (f32, f32),
    pub nose: (f32, f32),
    pub mouth: (f32, f32),
    pub heads: (f32, f32),
}

/// The marks of a face, in the order they're asked for (document pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceMarks {
    pub top: P,
    pub chin: P,
    /// each eye's two corners: one eye's outer and inner, the other's inner and outer
    pub eyes: [P; 4],
    pub nose: P,
    pub mouth: P,
}

/// What to tap, in order, for a face.
pub const FACE_STEPS: [&str; 8] = [
    "the top of the head (the skull, not the hair)",
    "the bottom of the chin",
    "one eye's outer corner",
    "that eye's inner corner",
    "the other eye's inner corner",
    "the other eye's outer corner",
    "the tip of the nose",
    "the middle of the mouth",
];

/// What to tap, in order, for a figure.
pub const BODY_STEPS: [&str; 3] = [
    "the top of the head",
    "the bottom of the chin",
    "the soles of the feet",
];

impl FaceMarks {
    /// From the taps in [`FACE_STEPS`]'s order.
    pub fn of(t: &[P]) -> Option<FaceMarks> {
        (t.len() >= 8).then(|| FaceMarks {
            top: t[0],
            chin: t[1],
            eyes: [t[2], t[3], t[4], t[5]],
            nose: t[6],
            mouth: t[7],
        })
    }
}

/// The lesson and drill that teach a proportions finding (by its check id): the lesson's
/// file name in `content/lessons` and the drill's id.
pub fn learn(check: &str) -> Option<(&'static str, &'static str)> {
    Some(match check {
        "proportions-eyes" | "proportions-spacing" | "proportions-eye-size" => {
            ("anime-eyes", "eye-placement")
        }
        "proportions-nose" | "proportions-mouth" => ("anime-faces", "anime-face-front"),
        "proportions-heads" => ("anime-chibi-and-heads", "anime-heads-tall"),
        _ => return None,
    })
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}
fn dot(a: P, b: P) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn mid(a: P, b: P) -> P {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}
fn dist(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// What was measured on a face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceNumbers {
    /// the head's height (px)
    pub head: f32,
    pub eye_line: f32,
    pub spacing: f32,
    pub eye_size: f32,
    pub nose: f32,
    pub mouth: f32,
}

/// The face's numbers: shares of the head's height, along its axis from the top.
pub fn face_numbers(m: &FaceMarks) -> Option<FaceNumbers> {
    let axis = sub(m.chin, m.top);
    let head = dist(m.chin, m.top);
    if head < 8.0 {
        return None;
    }
    let along = |p: P| dot(sub(p, m.top), axis) / (head * head);
    let left = mid(m.eyes[0], m.eyes[1]);
    let right = mid(m.eyes[2], m.eyes[3]);
    let size = (dist(m.eyes[0], m.eyes[1]) + dist(m.eyes[2], m.eyes[3])) / 2.0;
    Some(FaceNumbers {
        head,
        eye_line: along(mid(left, right)),
        spacing: dist(left, right) / head,
        eye_size: size / head,
        nose: along(m.nose),
        mouth: along(m.mouth),
    })
}

fn pct(v: f32) -> String {
    format!("{}%", (v * 100.0).round())
}

/// A finding when `v` is outside `r`: `what` (a noun), the ways it's off (lower share:
/// `low`, higher: `high`), how far in px for `head`.
#[allow(clippy::too_many_arguments)]
fn off(
    check: &'static str,
    what: &str,
    v: f32,
    r: (f32, f32),
    style: Style,
    head: f32,
    low: &str,
    high: &str,
    at: P,
    size: (f32, f32),
) -> Option<Finding> {
    let (lo, hi) = r;
    if (lo..=hi).contains(&v) {
        return None;
    }
    let target = if v < lo { lo } else { hi };
    let by = ((target - v).abs() * head).round();
    let way = if v < lo { low } else { high };
    let (lesson, drill) = learn(check).unwrap_or(("", ""));
    let side = size.0.max(size.1).max(1.0);
    Some(Finding {
        check,
        weight: ((target - v).abs() / (hi - lo).max(0.01)).clamp(0.2, 1.0),
        title: format!("{what} for {}", style.name()),
        tip: format!(
            "Measured {}; {} faces have {}–{}. {way} about {by} px. Lesson: {}; drill: {}.",
            pct(v),
            style.name(),
            pct(lo),
            pct(hi),
            title_of(lesson),
            title_of(drill)
        ),
        marks: vec![Mark {
            x: at.0 / size.0.max(1.0),
            y: at.1 / size.1.max(1.0),
            r: 40.0 / side,
        }],
    })
}

/// A lesson's or drill's id as a title ("anime-eyes" → "Anime eyes").
fn title_of(id: &str) -> String {
    let t = id.replace('-', " ");
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => t,
    }
}

/// The face checked against `style`: what's off, and praise for what's in range. `size`:
/// the document's (for the marks).
pub fn face(m: &FaceMarks, style: Style, size: (f32, f32)) -> (Vec<Finding>, Vec<String>) {
    let Some(n) = face_numbers(m) else {
        return (Vec::new(), Vec::new());
    };
    let r = style.ranges();
    let eyes = mid(mid(m.eyes[0], m.eyes[1]), mid(m.eyes[2], m.eyes[3]));
    let checks = [
        off(
            "proportions-eyes",
            "Eyes placed too high",
            n.eye_line,
            r.eye_line,
            style,
            n.head,
            "Move the eye line down",
            "Move the eye line up",
            eyes,
            size,
        )
        .map(|mut f| {
            if n.eye_line > r.eye_line.1 {
                f.title = format!("Eyes placed too low for {}", style.name());
            }
            f.tip = format!(
                "The eye line is {} of the head's height from the top. {}",
                pct(n.eye_line),
                f.tip
            );
            f
        }),
        off(
            "proportions-spacing",
            "Eyes too close together",
            n.spacing,
            r.spacing,
            style,
            n.head,
            "Move them apart",
            "Move them closer",
            eyes,
            size,
        )
        .map(|mut f| {
            if n.spacing > r.spacing.1 {
                f.title = format!("Eyes too far apart for {}", style.name());
            }
            f.tip = format!(
                "The eyes' centres are {} of the head's height apart. {}",
                pct(n.spacing),
                f.tip
            );
            f
        }),
        off(
            "proportions-eye-size",
            "Eyes too small",
            n.eye_size,
            r.eye_size,
            style,
            n.head,
            "Draw them wider",
            "Draw them narrower",
            eyes,
            size,
        )
        .map(|mut f| {
            if n.eye_size > r.eye_size.1 {
                f.title = format!("Eyes too big for {}", style.name());
            }
            f.tip = format!(
                "Each eye is {} of the head's height wide. {}",
                pct(n.eye_size),
                f.tip
            );
            f
        }),
        off(
            "proportions-nose",
            "Nose too high",
            n.nose,
            r.nose,
            style,
            n.head,
            "Move it down",
            "Move it up",
            m.nose,
            size,
        )
        .map(|mut f| {
            if n.nose > r.nose.1 {
                f.title = format!("Nose too low for {}", style.name());
            }
            f.tip = format!(
                "The nose sits {} of the way down the head. {}",
                pct(n.nose),
                f.tip
            );
            f
        }),
        off(
            "proportions-mouth",
            "Mouth too high",
            n.mouth,
            r.mouth,
            style,
            n.head,
            "Move it down",
            "Move it up",
            m.mouth,
            size,
        )
        .map(|mut f| {
            if n.mouth > r.mouth.1 {
                f.title = format!("Mouth too low for {}", style.name());
            }
            f.tip = format!(
                "The mouth sits {} of the way down the head. {}",
                pct(n.mouth),
                f.tip
            );
            f
        }),
    ];
    let mut praise = Vec::new();
    for (v, rr, what) in [
        (n.eye_line, r.eye_line, "The eye line"),
        (n.spacing, r.spacing, "The spacing between the eyes"),
        (n.eye_size, r.eye_size, "The eyes' size"),
        (n.nose, r.nose, "The nose"),
        (n.mouth, r.mouth, "The mouth"),
    ] {
        if (rr.0..=rr.1).contains(&v) {
            praise.push(format!(
                "{what} is right for {} ({}).",
                style.name(),
                pct(v)
            ));
        }
    }
    (checks.into_iter().flatten().collect(), praise)
}

/// How many heads tall from the top of the head, the chin and the feet.
pub fn heads_tall(top: P, chin: P, feet: P) -> Option<f32> {
    let head = dist(top, chin);
    (head >= 4.0).then(|| dist(top, feet) / head)
}

/// How the figure is seen (#1140): heads tall is a straight-on, standing measure; seen
/// from above or below the body is foreshortened, so its height on the page isn't its
/// height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Straight,
    Above,
    Below,
}

impl View {
    pub const ALL: [View; 3] = [View::Straight, View::Above, View::Below];

    pub fn name(self) -> &'static str {
        match self {
            View::Straight => "Straight on",
            View::Above => "From above",
            View::Below => "From below",
        }
    }
}

/// The view a perspective guide's horizon gives (document y, down the page): the eye more
/// than a head above the figure's top looks down on it, more than a head below its feet
/// looks up at it; between, it's about straight on.
pub fn view_from_horizon(horizon_y: f32, top: P, chin: P, feet: P) -> View {
    let head = dist(top, chin).max(1.0);
    let (hi, lo) = (top.1.min(feet.1), top.1.max(feet.1));
    if horizon_y < hi - head {
        View::Above
    } else if horizon_y > lo + head {
        View::Below
    } else {
        View::Straight
    }
}

/// The figure checked against `style`, seen straight on and standing.
pub fn body(
    top: P,
    chin: P,
    feet: P,
    style: Style,
    size: (f32, f32),
) -> (Vec<Finding>, Vec<String>) {
    body_seen(top, chin, feet, style, size, View::Straight, true)
}

/// A measure this far under the style's range (a share of its low end) is no standing
/// figure seen straight on (foreshortened, crouched): heads tall can't judge it.
const NOT_STANDING_BELOW: f32 = 0.3;

/// The figure checked against `style` as it's seen (`view`) and posed (`standing`)
/// (#1140): heads tall judged only for a standing figure seen straight on; otherwise, or
/// when the number is far off for one, it says it can't judge rather than give a wrong fix.
/// A fix is in heads, and in pixels only when that fits the canvas.
pub fn body_seen(
    top: P,
    chin: P,
    feet: P,
    style: Style,
    size: (f32, f32),
    view: View,
    standing: bool,
) -> (Vec<Finding>, Vec<String>) {
    let Some(h) = heads_tall(top, chin, feet) else {
        return (Vec::new(), Vec::new());
    };
    let (lo, hi) = style.ranges().heads;
    let short = h < lo;
    let head = dist(top, chin);
    let side = size.0.max(size.1).max(1.0);
    let (lesson, drill) = learn("proportions-heads").unwrap_or(("", ""));
    let mark = Mark {
        x: mid(top, feet).0 / size.0.max(1.0),
        y: mid(top, feet).1 / size.1.max(1.0),
        r: dist(top, feet) / 2.0 / side,
    };
    // can't judge: foreshortened or not standing (even when the number happens to be in
    // range), or far too short to be a standing figure seen straight on
    let why = if view != View::Straight {
        Some(format!(
            "Seen {}, the figure is foreshortened: its height on the page isn't its height.",
            if view == View::Above {
                "from above"
            } else {
                "from below"
            }
        ))
    } else if !standing {
        Some("A sitting, crouching or bending figure isn't its standing height.".to_string())
    } else if (lo..=hi).contains(&h) {
        return (
            Vec::new(),
            vec![format!("{:.1} heads tall: right for {}.", h, style.name())],
        );
    } else if short && h < lo * NOT_STANDING_BELOW {
        Some(format!(
            "{:.1} heads is far under any standing {} figure: this looks foreshortened or posed.",
            h,
            style.name()
        ))
    } else {
        None
    };
    if let Some(why) = why {
        return (
            vec![Finding {
                check: "proportions-heads",
                weight: 0.2,
                title: "Heads tall can't be judged from this view".into(),
                tip: format!(
                    "Measured {:.1} heads on the page. {why} Compare each part with the head instead (torso about 3 heads for {}, legs about half the height), or check a straight-on, standing sketch. Lesson: {}; drill: {}.",
                    h,
                    style.name(),
                    title_of(lesson),
                    title_of(drill)
                ),
                marks: vec![mark],
            }],
            Vec::new(),
        );
    };
    let target = if short { lo } else { hi };
    let heads = (target - h).abs();
    let by = (heads * head).round();
    // (in pixels only when that fits the canvas: a fix bigger than the page is no fix)
    let px = if by <= size.1.max(size.0) {
        format!(" (about {by} px)")
    } else {
        String::new()
    };
    (
        vec![Finding {
            check: "proportions-heads",
            weight: (heads / (hi - lo).max(0.1)).clamp(0.2, 1.0),
            title: format!(
                "{} for {}",
                if short {
                    "Too few heads tall"
                } else {
                    "Too many heads tall"
                },
                style.name()
            ),
            tip: format!(
                "Measured {:.1} heads tall; {} figures are {:.1}–{:.1}. {} the body by about {:.1} heads{px}, or {} the head. Lesson: {}; drill: {}.",
                h,
                style.name(),
                lo,
                hi,
                if short { "Lengthen" } else { "Shorten" },
                heads,
                if short { "shrink" } else { "enlarge" },
                title_of(lesson),
                title_of(drill)
            ),
            marks: vec![mark],
        }],
        Vec::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A front face 200 px tall at (300, 100): eyes at `eye` of the way down.
    fn face_at(eye: f32) -> FaceMarks {
        let (x, top, h) = (300.0, 100.0, 200.0);
        let ey = top + h * eye;
        FaceMarks {
            top: (x, top),
            chin: (x, top + h),
            // eyes 34 px wide, centres 70 px apart
            eyes: [
                (x - 52.0, ey),
                (x - 18.0, ey),
                (x + 18.0, ey),
                (x + 52.0, ey),
            ],
            nose: (x, top + h * 0.75),
            mouth: (x, top + h * 0.85),
        }
    }

    #[test]
    fn eyes_too_high_for_a_teen_say_so_with_the_numbers_and_the_eye_lesson() {
        let (fixes, praise) = face(&face_at(0.40), Style::Teen, (800.0, 600.0));
        let f = fixes
            .iter()
            .find(|f| f.check == "proportions-eyes")
            .expect("the eye line is flagged");
        assert!(f.title.contains("too high"), "{}", f.title);
        assert!(f.tip.contains("40%"), "measured: {}", f.tip);
        assert!(f.tip.contains("50%–60%"), "expected: {}", f.tip);
        assert!(f.tip.contains("down about 20 px"), "{}", f.tip);
        assert!(f.tip.contains("Anime eyes"), "the eye lesson: {}", f.tip);
        assert_eq!(learn(f.check).unwrap().0, "anime-eyes");
        // the rest is right for a teen
        assert!(praise.iter().any(|p| p.contains("nose")), "{praise:?}");
        assert_eq!(fixes.len(), 1, "{fixes:?}");
    }

    #[test]
    fn the_same_face_reads_differently_by_style() {
        // eyes at 64%: right for chibi, too low for an adult
        let m = face_at(0.64);
        assert!(
            !face(&m, Style::Chibi, (800.0, 600.0))
                .0
                .iter()
                .any(|f| f.check == "proportions-eyes")
        );
        let (fixes, _) = face(&m, Style::Adult, (800.0, 600.0));
        let f = fixes
            .iter()
            .find(|f| f.check == "proportions-eyes")
            .unwrap();
        assert!(f.title.contains("too low"), "{}", f.title);
    }

    #[test]
    fn a_tilted_head_is_measured_along_its_tilt() {
        // the teen face above, turned 30° about the top of the head
        let m = face_at(0.55);
        let (s, c) = (30f32.to_radians().sin(), 30f32.to_radians().cos());
        let turn = |p: P| {
            let (dx, dy) = (p.0 - m.top.0, p.1 - m.top.1);
            (m.top.0 + dx * c - dy * s, m.top.1 + dx * s + dy * c)
        };
        let t = FaceMarks {
            top: m.top,
            chin: turn(m.chin),
            eyes: m.eyes.map(turn),
            nose: turn(m.nose),
            mouth: turn(m.mouth),
        };
        let a = face_numbers(&m).unwrap();
        let b = face_numbers(&t).unwrap();
        assert!((a.eye_line - b.eye_line).abs() < 1e-3);
        assert!((a.spacing - b.spacing).abs() < 1e-3);
    }

    #[test]
    fn heads_tall_for_a_body() {
        // a 2.5-head chibi: right for chibi, far too short for an adult
        let (top, chin, feet) = ((100.0, 50.0), (100.0, 130.0), (100.0, 250.0));
        assert!((heads_tall(top, chin, feet).unwrap() - 2.5).abs() < 1e-3);
        let (fixes, praise) = body(top, chin, feet, Style::Chibi, (400.0, 300.0));
        assert!(fixes.is_empty() && praise[0].contains("2.5 heads"));
        let (fixes, _) = body(top, chin, feet, Style::Adult, (400.0, 300.0));
        assert!(
            fixes[0].tip.contains("Measured 2.5 heads tall"),
            "{}",
            fixes[0].tip
        );
        assert!(fixes[0].tip.contains("7.0–8.6"));
    }

    /// #1140: the owner's figure, 1.5 heads on the page checked as an Adult, gets no
    /// "lengthen by 1782 px": far under any standing adult, it can't be judged.
    #[test]
    fn a_figure_far_too_short_to_be_standing_is_not_judged() {
        let (top, chin, feet) = ((500.0, 100.0), (500.0, 900.0), (500.0, 1300.0));
        let (fixes, _) = body(top, chin, feet, Style::Adult, (2000.0, 1500.0));
        assert_eq!(fixes[0].title, "Heads tall can't be judged from this view");
        assert!(
            !fixes[0].tip.contains("px"),
            "no pixel fix: {}",
            fixes[0].tip
        );
    }

    /// A figure seen from above, from below, or posed: heads tall isn't judged; on a
    /// two-point grid the horizon tells the view.
    #[test]
    fn foreshortened_or_posed_figures_are_not_judged_by_heads_tall() {
        // 5 heads: too few for an Adult seen straight on and standing
        let (top, chin, feet) = ((300.0, 200.0), (300.0, 280.0), (300.0, 600.0));
        let size = (800.0, 800.0);
        let (straight, _) = body_seen(top, chin, feet, Style::Adult, size, View::Straight, true);
        assert!(straight[0].title.starts_with("Too few heads tall"));
        for view in [View::Above, View::Below] {
            let (f, _) = body_seen(top, chin, feet, Style::Adult, size, view, true);
            assert_eq!(
                f[0].title, "Heads tall can't be judged from this view",
                "{view:?}"
            );
            assert!(f[0].tip.contains("foreshortened"));
        }
        // (in range, but seen from above: still not judged, no praise)
        let (t2, c2, f2) = ((300.0, 100.0), (300.0, 160.0), (300.0, 580.0));
        let (f, praise) = body_seen(t2, c2, f2, Style::Adult, size, View::Above, true);
        assert!(praise.is_empty() && f[0].title.starts_with("Heads tall can't"));
        let (sitting, _) = body_seen(top, chin, feet, Style::Adult, size, View::Straight, false);
        assert!(sitting[0].tip.contains("sitting"));
        // a two-point grid: its horizon well above the head, at it, well under the feet
        assert_eq!(view_from_horizon(40.0, top, chin, feet), View::Above);
        assert_eq!(view_from_horizon(260.0, top, chin, feet), View::Straight);
        assert_eq!(view_from_horizon(760.0, top, chin, feet), View::Below);
    }

    /// A fix is given in heads; in pixels only when that fits the canvas.
    #[test]
    fn a_heads_fix_bigger_than_the_canvas_has_no_pixel_count() {
        let (top, chin, feet) = ((100.0, 10.0), (100.0, 90.0), (100.0, 410.0));
        let (fit, _) = body(top, chin, feet, Style::Adult, (2000.0, 2000.0));
        assert!(fit[0].tip.contains("heads (about"), "{}", fit[0].tip);
        let (small, _) = body(top, chin, feet, Style::Adult, (150.0, 150.0));
        assert!(!small[0].tip.contains(" px)"), "{}", small[0].tip);
        assert!(small[0].tip.contains("2.0 heads"), "{}", small[0].tip);
    }

    #[test]
    fn too_few_marks_or_a_tiny_head_find_nothing() {
        assert!(FaceMarks::of(&[(0.0, 0.0); 5]).is_none());
        let mut m = face_at(0.5);
        m.chin = (m.top.0, m.top.1 + 2.0);
        assert!(face(&m, Style::Teen, (100.0, 100.0)).0.is_empty());
    }
}
