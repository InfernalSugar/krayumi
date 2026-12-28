//! What to tell someone about a drawing: the tips after a round, from what the scorer
//! measured ([`crate::precise::About`]), so they never say anything else than the score does.
//! What's off, where, which way and by how much; the worst first. The same in the app and on
//! the website.

use crate::edges::EdgeMetrics;
use crate::precise::{Lines, Tones, worth};
use crate::score::LineMetrics;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Tip {
    pub title: String,
    pub text: String,
    /// the lesson it links to
    pub lesson: String,
    /// about how much it cost, 0 to 1
    #[serde(skip)]
    pub cost: f64,
}

/// The tips, the worst first, and what went well.
pub type Told = (Vec<Tip>, Option<String>);

fn tip(cost: f64, title: &str, text: String, lesson: &str) -> Tip {
    Tip {
        title: title.into(),
        text,
        lesson: lesson.into(),
        cost,
    }
}

/// Where, as in "most of it …"; and as in "the … is out".
const PLACES: [(&str, &str); 9] = [
    ("at the top left", "top left"),
    ("at the top", "top"),
    ("at the top right", "top right"),
    ("on the left", "left side"),
    ("in the middle", "middle"),
    ("on the right", "right side"),
    ("at the bottom left", "bottom left"),
    ("at the bottom", "bottom"),
    ("at the bottom right", "bottom right"),
];

/// "too far right", "too low", "too far left and too high".
fn which_way((x, y): (f64, f64)) -> String {
    let across = if x > 0.0 {
        "too far right"
    } else {
        "too far left"
    };
    let up = if y > 0.0 { "too low" } else { "too high" };
    match (x.abs(), y.abs()) {
        (a, b) if a > 2.2 * b => across.into(),
        (a, b) if b > 2.2 * a => up.into(),
        _ => format!("{across} and {up}"),
    }
}

fn px(v: f64) -> String {
    format!("{} px", v.round().max(1.0))
}

fn percent(v: f64) -> String {
    format!("{}%", (v.abs() * 100.0).round().max(1.0))
}

/// At or below `good` 0, at or beyond `worst` 1.
fn bad(v: f64, good: f64, worst: f64) -> f64 {
    ((v - good) / (worst - good)).clamp(0.0, 1.0)
}

/// A drawing of several lines. `page`: its px to an 800 × 600 page's; `loose`: how much room
/// it had ([`crate::precise::Rules::loose`]); `by_eye`: its place and size were free.
pub fn lines(l: &Lines, page: f64, loose: f64, by_eye: bool) -> Vec<Tip> {
    let a = &l.about;
    let cost = |off: f64| 1.0 - worth(off / loose);
    let mut out = Vec::new();
    if a.missing > 0.7 {
        return vec![tip(
            1.0,
            "Hardly any of it is there",
            "Most of what you were asked for is missing, or too far off to tell. Look for the \
             biggest shape first and draw that, then the next."
                .into(),
            "seeing-the-whole-subject",
        )];
    }
    if a.missing > 0.08 {
        let z = (0..9)
            .max_by(|x, y| {
                let of = |i: usize| a.zones[i].missing * a.zones[i].share;
                of(*x).total_cmp(&of(*y))
            })
            .unwrap_or(4);
        out.push(tip(
            a.missing * 2.2,
            "Some of it isn't there",
            format!(
                "About {} of the lines are missing or too far off to tell, most of them {}. Check your drawing against the target part by part before you finish.",
                percent(a.missing),
                PLACES[z].0
            ),
            "checking-as-you-go",
        ));
    }
    if a.extra > 0.1 {
        out.push(tip(
            a.extra * 1.3,
            "Lines that don't belong",
            format!(
                "About {} of what you drew is nowhere near anything in the target, most of it {}. Ghost each line first, then draw it once.",
                percent(a.extra),
                PLACES[a.extra_at].0
            ),
            "one-confident-stroke",
        ));
    }
    // the whole of it
    let moved = a.by.0.hypot(a.by.1);
    if !by_eye && moved > 4.0 * page {
        out.push(tip(
            cost(moved),
            "All of it is out of place",
            format!(
                "The whole drawing sits about {} {}. Find one point you're sure of on the \
                 canvas, and measure everything else from it.",
                px(moved / page),
                which_way(a.by)
            ),
            "measuring-with-units",
        ));
    }
    let shape = (1.0 + a.wide) / (1.0 + a.tall).max(0.1) - 1.0;
    let size = ((1.0 + a.wide) * (1.0 + a.tall)).max(0.01).sqrt() - 1.0;
    // (that much of about 150 px, half a drawing)
    if shape.abs() > 0.035 {
        out.push(tip(
            cost(shape.abs() * 90.0 * page) * 1.2,
            if shape > 0.0 {
                "Too wide for its height"
            } else {
                "Too tall for its width"
            },
            format!(
                "It's about {} too {}. Before you draw, compare the width with the height: how \
                 many times does the shorter one go into the longer?",
                percent(shape),
                if shape > 0.0 { "wide" } else { "tall" }
            ),
            "comparing-width-and-height",
        ));
    }
    if !by_eye && size.abs() > 0.035 {
        let word = if size > 0.0 { "big" } else { "small" };
        out.push(tip(
            cost(size.abs() * 120.0 * page),
            if size > 0.0 { "Too big" } else { "Too small" },
            format!(
                "All of it is about {} too {word}. Mark the top, the bottom and both sides \
                 before you draw anything inside them.",
                percent(size)
            ),
            "measuring-with-units",
        ));
    }
    // one part of it
    let part = (0..9)
        .filter(|i| a.zones[*i].share > 0.05 && a.zones[*i].missing < 0.6)
        .map(|i| (i, a.zones[i].by.0.hypot(a.zones[i].by.1)))
        .max_by(|x, y| x.1.total_cmp(&y.1));
    if let Some((i, by)) = part
        && by > 3.5 * page
    {
        out.push(tip(
            cost(by) * 0.8,
            &format!("The {} is out", PLACES[i].1),
            format!(
                "Your lines {} are about {} {}. Look at the gaps round that part, not \
                 only at the part itself.",
                PLACES[i].0,
                px(by / page),
                which_way(a.zones[i].by)
            ),
            "negative-space",
        ));
    }
    let off = l.off_px;
    if out.is_empty() && off > 3.0 * page {
        out.push(tip(
            cost(off),
            "A little off all over",
            format!(
                "Your lines are about {} from where they should be, this way and that. Slow \
                 down where lines meet, and aim for the next point with your eyes, not at the \
                 tip of the pen.",
                px(off / page)
            ),
            "draw-what-you-see",
        ));
    }
    out
}

/// The hand, in the line drills: shaking, going over a line again, open corners.
pub fn hand(m: &EdgeMetrics) -> Vec<Tip> {
    let mut out = Vec::new();
    if m.doubled > 0.2 {
        out.push(tip(
            m.doubled * 0.6,
            "Drawn more than once",
            "You went over some lines again. One line, even a wrong one, teaches your arm more \
             than three beside each other: ghost it, draw it once, leave it."
                .into(),
            "one-confident-stroke",
        ));
    }
    if m.steadiness < 0.75 {
        out.push(tip(
            (1.0 - m.steadiness) * 0.5,
            "Shaky lines",
            "The lines wobble along the way. Ghost each one a few times over the paper, then \
             draw it in one quick stroke from the shoulder: slow lines shake."
                .into(),
            "drawing-from-the-shoulder",
        ));
    }
    if m.ends < 0.75 {
        out.push(tip(
            (1.0 - m.ends) * 0.35,
            "Open corners",
            "Some lines stop short of their corners, or miss them. Start right on one corner \
             and don't lift until you're on the next."
                .into(),
            "one-confident-stroke",
        ));
    }
    out
}

/// Light and dark.
pub fn tones(t: &Tones, page: f64) -> Vec<Tip> {
    let mut out = Vec::new();
    let side = |v: f64| if v > 0.0 { "light" } else { "dark" };
    if t.darks.abs() > 0.05 {
        let more = if t.darks > 0.0 {
            "Go over them again, in layers, until they're clearly the darkest thing there."
        } else {
            "Ease off, or leave them a layer earlier: there should be something left for the \
             very darkest spot."
        };
        out.push(tip(
            bad(t.darks.abs(), 0.03, 0.35),
            &format!("The darks are too {}", side(t.darks)),
            format!(
                "Your darkest parts are about {} too {}. {more}",
                percent(t.darks),
                side(t.darks)
            ),
            "value-range",
        ));
    }
    if t.lights.abs() > 0.05 {
        let more = if t.lights > 0.0 {
            "Even a light part has a tone: one soft layer all over it."
        } else {
            "Keep them for last and use hardly any pressure."
        };
        out.push(tip(
            bad(t.lights.abs(), 0.03, 0.3),
            &format!("The lights are too {}", side(t.lights)),
            format!(
                "Your lightest parts are about {} too {}. {more}",
                percent(t.lights),
                side(t.lights)
            ),
            "value-range",
        ));
    }
    if let Some(off) = t.off_px
        && off > 3.0 * page
    {
        out.push(tip(
            1.0 - worth(off / page),
            "The edges are out of place",
            format!(
                "Where one grey meets the next is about {} off. Draw the shapes' borders lightly \
                 first, then fill up to them.",
                px(off / page)
            ),
            "hard-and-soft-edges",
        ));
    }
    if out.is_empty() && t.off_grey > 0.04 {
        out.push(tip(
            t.off_grey,
            "Uneven greys",
            "The greys come and go within a shape. Overlap your strokes and squint: if you can \
             see patches, go back over the light ones."
                .into(),
            "squint-for-values",
        ));
    }
    out
}

/// One line: how straight, whether it landed on the dots, its angle, its taper (`tapered`: a
/// line-weight round).
pub fn line(l: &LineMetrics, tapered: bool) -> Told {
    let mut out: Vec<Tip> = Vec::new();
    let wobble = bad(l.straightness, 0.015, 0.08);
    if wobble > 0.0 {
        out.push(tip(
            wobble,
            "Not quite straight",
            format!(
                "The line bends away from straight by about {} of its length. Ghost the motion \
                 a few times over the paper, then draw in one quick stroke from the shoulder: \
                 slow lines wobble.",
                percent(l.straightness)
            ),
            "one-confident-stroke",
        ));
    }
    if let Some(e) = l.endpoint_error {
        let off = bad(e, 0.03, 0.22);
        if off > 0.0 {
            out.push(tip(
                off,
                "Missed the dots",
                format!(
                    "Your ends landed about {} of the line's length from the dots. Start with \
                     the pen right on the first dot and keep your eye on the second while you \
                     draw, not on the pen.",
                    percent(e)
                ),
                "one-confident-stroke",
            ));
        }
    }
    if let Some(a) = l.angle_error {
        let off = bad(a, 2.0, 20.0);
        if off > 0.0 {
            out.push(tip(
                off,
                "The angle is off",
                format!(
                    "About {}° away from the reference's angle. Compare the line with a true \
                     vertical or horizontal first, say how far it leans, then copy that lean.",
                    a.round().max(1.0)
                ),
                "finding-angles",
            ));
        }
    }
    match l.taper {
        None if tapered => out.push(tip(
            0.5,
            "No pen pressure read",
            "Line weight comes from pressing harder and lighter, which only a pen with pressure \
             can do. With a mouse only how straight the line is and where it lands count."
                .into(),
            "line-weight",
        )),
        Some(t) => {
            let flat = bad(-t.drop, -0.6, -0.05);
            if flat > 0.0 {
                out.push(tip(
                    flat,
                    "Not much taper",
                    "The line is nearly as thick at the end as at the start. Press firmly on \
                     the big dot, then lift off steadily as you travel so it ends thin at the \
                     small ring."
                        .into(),
                    "line-weight",
                ));
            }
            let jumps = (1.0 - t.steadiness).clamp(0.0, 1.0);
            if jumps > 0.35 {
                out.push(tip(
                    jumps * 0.8,
                    "The thickness jumps",
                    "The weight goes thick and thin again along the way. Ease off in one smooth \
                     movement instead of in steps."
                        .into(),
                    "line-weight",
                ));
            }
        }
        None => {}
    }
    let praise = if out.is_empty() {
        Some(if tapered {
            "Clean line: straight, on the dots, and tapering nicely.".to_string()
        } else {
            "Clean line: straight and on target.".to_string()
        })
    } else if wobble == 0.0 {
        Some("Lovely straight line.".to_string())
    } else {
        None
    };
    worst(out, praise)
}

/// It isn't a drawing of what was asked for at all.
pub fn not_it() -> Tip {
    tip(
        1.0,
        "This doesn't look like the picture",
        "The lines don't follow the picture's. Find its biggest shape, draw only that, and hold \
         the two side by side before you add anything."
            .into(),
        "seeing-the-whole-subject",
    )
}

/// A blind contour: only how steady the hand is, and whether there's a contour at all.
pub fn blind(steady: f64, enough: f64) -> Told {
    let mut out = Vec::new();
    if enough < 0.9 {
        out.push(tip(
            1.0 - enough,
            "Keep going round",
            "That's only part of the edge. Don't lift until you've been all the way round, \
             however odd it feels: nobody expects it to look like the picture."
                .into(),
            "draw-what-you-see",
        ));
    }
    if steady < 0.75 {
        out.push(tip(
            1.0 - steady,
            "A nervous line",
            "The line jumps about. Let the pen move as slowly as your eyes do along the edge, \
             at one even speed."
                .into(),
            "overlap-and-contour",
        ));
    }
    let praise = (steady >= 0.85).then(|| "A calm, steady line.".into());
    worst(out, praise)
}

/// The two that cost the most, and the praise.
pub fn worst(mut tips: Vec<Tip>, praise: Option<String>) -> Told {
    tips.sort_by(|a, b| b.cost.total_cmp(&a.cost));
    tips.truncate(2);
    (tips, praise)
}

/// What went well in a drawing of lines (or of greys), if anything did.
pub fn praise(
    l: Option<&Lines>,
    t: Option<&Tones>,
    m: Option<&EdgeMetrics>,
    score: f64,
) -> Option<String> {
    if score >= 9.3 {
        return Some("Right where it should be. Lovely.".into());
    }
    if m.is_some_and(|m| m.steadiness >= 0.88) && score > 3.0 {
        return Some("Steady, confident lines.".into());
    }
    if let Some(t) = t {
        return (t.darks.abs() < 0.04 && t.lights.abs() < 0.04)
            .then(|| "Your lights and darks are well judged.".into());
    }
    let l = l?;
    let a = &l.about;
    if a.missing < 0.05 && a.extra < 0.05 {
        return Some("Everything's there, and nothing that shouldn't be.".into());
    }
    let shape = (1.0 + a.wide) / (1.0 + a.tall).max(0.1) - 1.0;
    (shape.abs() < 0.03 && a.missing < 0.3).then(|| "The proportions are right.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::precise::{Rules, from_lines};
    use crate::svg::{Pt, pt};

    const W: usize = 800;
    const H: usize = 600;

    /// A house, a door in it, and a sun.
    fn house() -> Vec<Vec<Pt>> {
        let l = |p: &[(f64, f64)]| p.iter().map(|&(x, y)| pt(x, y)).collect::<Vec<_>>();
        vec![
            l(&[
                (250.0, 280.0),
                (250.0, 480.0),
                (520.0, 480.0),
                (520.0, 280.0),
            ]),
            l(&[
                (220.0, 290.0),
                (385.0, 140.0),
                (550.0, 290.0),
                (220.0, 290.0),
            ]),
            l(&[
                (350.0, 480.0),
                (350.0, 380.0),
                (420.0, 380.0),
                (420.0, 480.0),
            ]),
            (0..=60)
                .map(|i| {
                    let a = i as f64 / 60.0 * std::f64::consts::TAU;
                    pt(650.0 + 50.0 * a.cos(), 150.0 + 50.0 * a.sin())
                })
                .collect(),
        ]
    }

    fn draw(lines: &[Vec<Pt>]) -> Vec<u8> {
        let mut g = vec![255u8; W * H];
        for l in lines {
            for s in l.windows(2) {
                let n = ((s[1].x - s[0].x).hypot(s[1].y - s[0].y) * 2.0).ceil() as usize + 1;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let x = (s[0].x + (s[1].x - s[0].x) * t).round() as i64;
                    let y = (s[0].y + (s[1].y - s[0].y) * t).round() as i64;
                    for (u, v) in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                        if (0..W as i64).contains(&u) && (0..H as i64).contains(&v) {
                            g[v as usize * W + u as usize] = 30;
                        }
                    }
                }
            }
        }
        g
    }

    /// The tips for the house drawn through `f`, on marks or by eye.
    fn told(by_eye: bool, f: impl Fn(usize, Pt) -> Option<Pt>) -> (Vec<Tip>, f64) {
        let fine = |l: &Vec<Pt>| -> Vec<Pt> {
            let mut out = Vec::new();
            for s in l.windows(2) {
                for i in 0..20 {
                    let t = i as f64 / 20.0;
                    out.push(pt(
                        s[0].x + (s[1].x - s[0].x) * t,
                        s[0].y + (s[1].y - s[0].y) * t,
                    ));
                }
            }
            out.extend(l.last().copied());
            out
        };
        let mine: Vec<Vec<Pt>> = house()
            .iter()
            .enumerate()
            .map(|(k, l)| {
                fine(l)
                    .into_iter()
                    .filter_map(|p| f(k, p))
                    .collect::<Vec<_>>()
            })
            .filter(|l| l.len() > 1)
            .collect();
        let r = Rules {
            by_eye,
            loose: 1.0,
            filled: false,
            slack: 0.0,
        };
        let l = from_lines(&draw(&mine), W, H, &house(), &r).unwrap();
        let mut t = lines(&l, 1.0, 1.0, by_eye);
        t.sort_by(|a, b| b.cost.total_cmp(&a.cost));
        (t, l.score)
    }

    /// The number before `unit` in a tip.
    fn number(t: &Tip, unit: &str) -> f64 {
        let i = t.text.find(unit).unwrap_or_else(|| panic!("{t:?}"));
        t.text[..i]
            .trim_end()
            .rsplit(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }

    #[test]
    fn a_tip_says_what_was_really_done() {
        // the same drawing: nothing to say
        assert!(told(false, |_, p| Some(p)).0.is_empty());

        // all of it 20 px too low
        let (t, _) = told(false, |_, p| Some(pt(p.x, p.y + 20.0)));
        assert_eq!(t[0].title, "All of it is out of place", "{t:?}");
        assert!(
            t[0].text.contains("too low") && !t[0].text.contains("right"),
            "{t:?}"
        );
        assert!((15.0..=24.0).contains(&number(&t[0], "px")), "{t:?}");
        // (by eye it's free)
        let (t, s) = told(true, |_, p| Some(pt(p.x - 60.0, p.y + 40.0)));
        assert!(t.is_empty() && s > 0.95, "{t:?} {s}");

        // an eighth too wide, on marks and by eye
        for by_eye in [false, true] {
            let (t, _) = told(by_eye, |_, p| Some(pt(400.0 + (p.x - 400.0) * 1.125, p.y)));
            assert_eq!(t[0].title, "Too wide for its height", "{by_eye}: {t:?}");
            assert!(
                (8.0..=15.0).contains(&number(&t[0], "%")),
                "{by_eye}: {t:?}"
            );
        }
        let (t, _) = told(true, |_, p| Some(pt(p.x, 300.0 + (p.y - 300.0) * 1.15)));
        assert_eq!(t[0].title, "Too tall for its width", "{t:?}");

        // all of it a tenth too small, on marks
        let (t, _) = told(false, |_, p| {
            Some(pt(400.0 + (p.x - 400.0) * 0.9, 300.0 + (p.y - 300.0) * 0.9))
        });
        assert!(t.iter().any(|t| t.title == "Too small"), "{t:?}");

        // the sun left out: at the top right
        let (t, _) = told(false, |k, p| (k != 3).then_some(p));
        assert_eq!(t[0].title, "Some of it isn't there", "{t:?}");
        assert!(t[0].text.contains("at the top right"), "{t:?}");

        // the sun alone out of place: that part, and the way it went
        let (t, _) = told(false, |k, p| {
            Some(if k == 3 { pt(p.x, p.y + 18.0) } else { p })
        });
        assert_eq!(t[0].title, "The top right is out", "{t:?}");
        assert!(t[0].text.contains("too low"), "{t:?}");
    }

    #[test]
    fn a_worse_mistake_comes_first_and_costs_more() {
        let (a, small) = told(false, |_, p| Some(pt(p.x + 6.0, p.y)));
        let (b, big) = told(false, |_, p| Some(pt(p.x + 25.0, p.y)));
        assert!(small > big + 0.2, "{small} {big}");
        assert!(b[0].cost > a[0].cost);
        let (two, _) = told(false, |k, p| (k != 3).then(|| pt(p.x + 7.0, p.y)));
        assert_eq!(two[0].title, "Some of it isn't there", "{two:?}");
        assert_eq!(two[1].title, "All of it is out of place", "{two:?}");
    }

    /// A line drill's tips are about the line (straight, on the dots, the taper), never the
    /// picture-matching ones about proportions; a mouse's flat pressure is said so.
    #[test]
    fn a_line_rounds_tips_are_about_the_line() {
        use crate::score::{LineMetrics, Taper};
        let wobbly = LineMetrics {
            straightness: 0.07,
            endpoint_error: Some(0.15),
            angle_error: None,
            taper: None,
            score: 0.3,
        };
        let (tips, praise) = line(&wobbly, true);
        let titles: Vec<&str> = tips.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(tips.len(), 2, "{titles:?}");
        assert!(titles.contains(&"Not quite straight"), "{titles:?}");
        assert!(praise.is_none());
        // a mouse on a line-weight round: told why the taper can't count
        let mouse = LineMetrics {
            straightness: 0.005,
            endpoint_error: Some(0.01),
            angle_error: None,
            taper: None,
            score: 0.9,
        };
        let (tips, _) = line(&mouse, true);
        assert_eq!(tips[0].title, "No pen pressure read");
        // a clean tapered line: praise, no tips
        let clean = LineMetrics {
            taper: Some(Taper {
                drop: 0.7,
                steadiness: 0.95,
                score: 0.95,
            }),
            ..mouse
        };
        let (tips, praise) = line(&clean, true);
        assert!(
            tips.is_empty(),
            "{:?}",
            tips.iter().map(|t| &t.title).collect::<Vec<_>>()
        );
        assert!(praise.is_some_and(|p| p.contains("tapering")));
        // an angle round off by 12°
        let angled = LineMetrics {
            straightness: 0.005,
            endpoint_error: None,
            angle_error: Some(12.0),
            taper: None,
            score: 0.5,
        };
        let (tips, _) = line(&angled, false);
        assert_eq!(tips[0].title, "The angle is off");
        assert!(tips[0].text.contains("12°"));
    }

    #[test]
    fn every_tip_links_to_a_lesson_there_is() {
        for l in include_str!("tell.rs").split('"') {
            let id = l.contains('-') && l.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
            if id {
                assert!(crate::lessons::lesson(l).is_some(), "{l}");
            }
        }
    }
}
