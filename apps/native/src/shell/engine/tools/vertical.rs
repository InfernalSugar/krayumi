//! Vertical text (S19-T17), as manga sets it (tategaki): the letters run top to bottom and
//! the columns right to left.
//!
//! - Chinese, Japanese and Korean letters stand upright, one em each.
//! - Their punctuation is set as vertical text sets it: 、。，． move to the top right of
//!   their square, and brackets, dashes, the ellipsis, the long vowel mark and the wave dash
//!   are turned a quarter to run down the column (drawn from the font's own letters, so
//!   any font works).
//! - Latin words lie on their side, turned a quarter clockwise, as a run.
//! - Up to three digits (or !!, !?, ?!) sit side by side across one em: tate-chu-yoko.
//! - A line break starts a new column to the left; with a box height (the wrap width,
//!   standing in for it), a column that reaches it carries on in the next.

/// How a piece of a column is set.
#[derive(Debug, Clone, PartialEq)]
pub enum Unit {
    /// one letter, upright
    Upright(String),
    /// a letter turned a quarter clockwise (ー, 〜, brackets, dashes)
    Turned(String),
    /// small punctuation moved to its square's top right (、。)
    Corner(String),
    /// a run of Latin text on its side
    Sideways(String),
    /// a few digits across one em
    Across(String),
}

impl Unit {
    pub fn text(&self) -> &str {
        match self {
            Unit::Upright(t)
            | Unit::Turned(t)
            | Unit::Corner(t)
            | Unit::Sideways(t)
            | Unit::Across(t) => t,
        }
    }
}

/// A letter that stands upright in a column: Chinese, Japanese and Korean letters, their
/// punctuation and full-width forms.
pub fn upright(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF       // Hangul jamo
        | 0x2E80..=0x2FDF     // CJK radicals
        | 0x3000..=0x303F     // CJK symbols and punctuation
        | 0x3040..=0x30FF     // Hiragana, Katakana
        | 0x3100..=0x31FF     // Bopomofo, Katakana extensions
        | 0x3200..=0x33FF     // enclosed, compatibility
        | 0x3400..=0x4DBF     // Han extension A
        | 0x4E00..=0x9FFF     // Han
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7AF     // Hangul syllables
        | 0xF900..=0xFAFF     // compatibility ideographs
        | 0xFE10..=0xFE1F     // vertical forms
        | 0xFE30..=0xFE4F     // CJK compatibility forms
        | 0xFF00..=0xFFEF     // full-width forms
        | 0x20000..=0x3FFFF) // Han extensions
}

/// Letters turned a quarter to run down the column.
pub fn turned(c: char) -> bool {
    matches!(
        c,
        'ー' | '〜'
            | '～'
            | '－'
            | '＝'
            | '→'
            | '←'
            | '「'
            | '」'
            | '『'
            | '』'
            | '（'
            | '）'
            | '【'
            | '】'
            | '〔'
            | '〕'
            | '〈'
            | '〉'
            | '《'
            | '》'
            | '｛'
            | '｝'
            | '［'
            | '］'
            | '…'
            | '‥'
            | '―'
            | '—'
            | '–'
    )
}

/// Small punctuation set at its square's top right.
pub fn corner(c: char) -> bool {
    matches!(c, '、' | '。' | '，' | '．' | '､' | '｡')
}

/// A run that sits across one em (tate-chu-yoko): up to three digits, or !!, !?, ?!.
pub fn across(run: &str) -> bool {
    let n = run.chars().count();
    (1..=3).contains(&n) && run.chars().all(|c| c.is_ascii_digit())
        || matches!(run, "!!" | "!?" | "?!" | "!!!" | "??")
}

/// A column's text as units, each with the index (in characters, in the whole text) of its
/// first letter.
pub fn units(col: &str, first: usize) -> Vec<(Unit, usize)> {
    let mut out = Vec::new();
    let chars: Vec<char> = col.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if upright(c) || turned(c) {
            let u = if turned(c) {
                Unit::Turned(c.to_string())
            } else if corner(c) {
                Unit::Corner(c.to_string())
            } else {
                Unit::Upright(c.to_string())
            };
            out.push((u, first + i));
            i += 1;
            continue;
        }
        // a run of anything else: Latin on its side, or a few digits across
        let start = i;
        while i < chars.len() && !upright(chars[i]) && !turned(chars[i]) {
            i += 1;
        }
        let run: String = chars[start..i].iter().collect();
        let trimmed = run.trim();
        if trimmed.is_empty() {
            // (a space between CJK letters: half an em)
            out.push((Unit::Sideways(" ".into()), first + start));
        } else if across(trimmed) {
            out.push((Unit::Across(trimmed.to_string()), first + start));
        } else {
            out.push((Unit::Sideways(run), first + start));
        }
    }
    out
}

/// A unit placed: its column (0: the rightmost), its middle across the box, its top, the
/// room it takes down the column, its first letter.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub unit: Unit,
    pub col: usize,
    pub cx: f32,
    pub y: f32,
    pub len: f32,
    pub letter: usize,
}

/// The units placed in columns: `size` the em, `line_height` the column pitch (× size),
/// `spacing` added after each unit, `max_h` the box's height (0: none, columns only break at
/// line breaks); `extent` gives how far a unit runs down the column (an upright or across
/// one: an em). The placements and the box (width, height).
pub fn place(
    text: &str,
    size: f32,
    line_height: f32,
    spacing: f32,
    max_h: f32,
    extent: &mut dyn FnMut(&Unit, usize) -> f32,
) -> (Vec<Placed>, f32, f32) {
    let pitch = size * line_height.max(0.5);
    let mut placed: Vec<Placed> = Vec::new();
    let mut col = 0usize;
    let mut tallest = 0f32;
    let mut first = 0usize;
    for para in text.split('\n') {
        let mut y = 0f32;
        for (u, letter) in units(para, first) {
            let len = extent(&u, letter);
            if max_h > 0.0 && y > 0.0 && y + len > max_h {
                col += 1;
                y = 0.0;
            }
            placed.push(Placed {
                unit: u,
                col,
                cx: 0.0,
                y,
                len,
                letter,
            });
            y += len + spacing;
            tallest = tallest.max(y - spacing);
        }
        first += para.chars().count() + 1;
        col += 1;
    }
    let cols = col.max(1);
    let width = cols as f32 * pitch;
    for p in &mut placed {
        p.cx = width - (p.col as f32 + 0.5) * pitch;
    }
    let height = if max_h > 0.0 {
        max_h
    } else {
        tallest.max(size)
    };
    (placed, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_set_upright_sideways_or_across() {
        let u: Vec<Unit> = units("今日は2024年、Tokyoへ!?", 0)
            .into_iter()
            .map(|x| x.0)
            .collect();
        assert_eq!(
            u,
            vec![
                Unit::Upright("今".into()),
                Unit::Upright("日".into()),
                Unit::Upright("は".into()),
                // four digits are too many to sit across: on their side
                Unit::Sideways("2024".into()),
                Unit::Upright("年".into()),
                Unit::Corner("、".into()),
                Unit::Sideways("Tokyo".into()),
                Unit::Upright("へ".into()),
                Unit::Across("!?".into()),
            ]
        );
        let u: Vec<Unit> = units("12月「ラーメン」", 0)
            .into_iter()
            .map(|x| x.0)
            .collect();
        assert_eq!(u[0], Unit::Across("12".into()));
        assert_eq!(u[2], Unit::Turned("「".into()));
        assert_eq!(u[4], Unit::Turned("ー".into()));
        assert_eq!(u.last(), Some(&Unit::Turned("」".into())));
    }

    #[test]
    fn columns_run_right_to_left_and_wrap_at_the_box_height() {
        let em = &mut |u: &Unit, _: usize| match u {
            Unit::Sideways(t) => t.chars().count() as f32 * 5.0,
            _ => 10.0,
        };
        // two lines: two columns, the first on the right
        let (p, w, h) = place("あいう\nえお", 10.0, 1.5, 0.0, 0.0, em);
        assert_eq!(w, 30.0);
        assert_eq!(h, 30.0);
        assert_eq!(p[0].cx, 22.5);
        assert_eq!(p[3].cx, 7.5);
        assert_eq!((p[1].y, p[2].y), (10.0, 20.0));
        assert_eq!(p[3].y, 0.0);
        assert_eq!(p[3].letter, 4, "letters count across the line break");
        // a box 25 high: two letters a column
        let (p, w, _) = place("あいうえ", 10.0, 1.0, 0.0, 25.0, em);
        assert_eq!(w, 20.0);
        assert_eq!(p.iter().map(|x| x.col).collect::<Vec<_>>(), [0, 0, 1, 1]);
        assert_eq!(p[2].y, 0.0);
        // a Latin word runs its own length down the column
        let (p, _, h) = place("aOKb", 10.0, 1.0, 2.0, 0.0, em);
        assert_eq!(p.len(), 1);
        assert_eq!(h, 20.0);
    }

    #[test]
    fn a_vertical_text_is_drawn_down_its_columns() {
        use crate::shell::engine::tools::text::{TextSpec, Typesetter};
        let mut ts = Typesetter::own_font_only();
        let ink = |p: &crate::shell::engine::tools::text::TextPixels| {
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
            for y in 0..p.h {
                for x in 0..p.w {
                    if p.rgba[((y * p.w + x) * 4 + 3) as usize] > 64 {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                }
            }
            (
                x0 as i32 + p.x,
                y0 as i32 + p.y,
                x1 as i32 + p.x,
                y1 as i32 + p.y,
            )
        };
        let spec = TextSpec {
            text: "HELLO".into(),
            size: 40.0,
            x: 100.0,
            y: 20.0,
            vertical: true,
            ..Default::default()
        };
        let p = ts.render(&spec, 800, 800);
        let (x0, y0, x1, y1) = ink(&p);
        // on its side: tall and narrow, inside its column
        assert!(y1 - y0 > 3 * (x1 - x0), "{:?}", (x0, y0, x1, y1));
        assert!(x0 >= 100 && x1 <= 100 + (40.0 * 1.2) as i32 + 2);
        assert!(y0 >= 18);
        // the same flat: wide
        let flat = ts.render(
            &TextSpec {
                vertical: false,
                ..spec.clone()
            },
            800,
            800,
        );
        let (fx0, fy0, fx1, fy1) = ink(&flat);
        assert!(fx1 - fx0 > 3 * (fy1 - fy0));
        // a second line: a column to the left, the first stays on the right
        let two = ts.render(
            &TextSpec {
                text: "HELLO\nHI".into(),
                ..spec.clone()
            },
            800,
            800,
        );
        let l = ts.layout(&TextSpec {
            text: "HELLO\nHI".into(),
            ..spec.clone()
        });
        assert_eq!(l.lines.len(), 2);
        assert!((l.width - 2.0 * 48.0).abs() < 0.01);
        let (tx0, _, tx1, _) = ink(&two);
        assert!(tx1 > tx0 + 48, "two columns");
        // up to three digits sit across one em
        let across = ts.render(
            &TextSpec {
                text: "12".into(),
                ..spec.clone()
            },
            800,
            800,
        );
        let (ax0, ay0, ax1, ay1) = ink(&across);
        assert!(ax1 - ax0 > ay1 - ay0, "12 across, not down");
        assert!(ax1 - ax0 <= 44, "within one em: {}", ax1 - ax0);
        // kept in its file
        let json = crate::shell::engine::tools::text::text_json(&spec);
        assert!(json.contains("\"vertical\":true"));
        assert!(
            crate::shell::engine::tools::text::parse_text(&json)
                .unwrap()
                .vertical
        );
        assert!(
            !crate::shell::engine::tools::text::text_json(&TextSpec::default())
                .contains("vertical")
        );
    }

    /// A picture to look at (PP_SAVE=<folder>): Japanese set vertically with the system's
    /// fonts.
    #[test]
    #[ignore = "a picture to look at"]
    fn vertical_sheet() {
        use crate::shell::engine::tools::text::{TextSpec, Typesetter};
        let Ok(dir) = std::env::var("PP_SAVE") else {
            return;
        };
        let mut ts = Typesetter::new();
        let spec = TextSpec {
            text: "今日は、\n「ラーメン」を\n12杯!?\nTokyoで".into(),
            size: 48.0,
            x: 20.0,
            y: 20.0,
            vertical: true,
            font: "Noto Sans CJK JP".into(),
            ..Default::default()
        };
        let p = ts.render(&spec, 400, 500);
        let mut img = image::RgbaImage::from_pixel(400, 500, image::Rgba([255, 255, 255, 255]));
        for y in 0..p.h {
            for x in 0..p.w {
                let i = ((y * p.w + x) * 4) as usize;
                let a = p.rgba[i + 3] as u32;
                let v = (255 - a) as u8;
                img.put_pixel(x + p.x as u32, y + p.y as u32, image::Rgba([v, v, v, 255]));
            }
        }
        img.save(format!("{dir}/vertical.png")).unwrap();
    }
}
