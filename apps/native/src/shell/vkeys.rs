//! The on-screen keyboard for Quick find: tap a key with the pen (or a finger, or the
//! mouse) to type it, or drag across the letters of a word in one stroke and the word is
//! typed, read from the keys the stroke passed over and matched to the words Quick find
//! knows (its tools, brushes, menus, settings, lessons: what there is to find).

use krayumi_ui::ui::Rect;

/// The letter rows, top to bottom.
pub const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// A key: a letter, or one of the keys along the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Letter(char),
    Space,
    Back,
    Clear,
    Done,
}

impl Key {
    /// What it says on it.
    pub fn label(self) -> String {
        match self {
            Key::Letter(c) => c.to_ascii_uppercase().to_string(),
            Key::Space => "Space".into(),
            Key::Back => "⌫".into(),
            Key::Clear => "Clear".into(),
            Key::Done => "Done".into(),
        }
    }

    /// Its name for screen readers and checks.
    pub fn name(self) -> String {
        match self {
            Key::Letter(c) => c.to_string(),
            Key::Space => "space".into(),
            Key::Back => "backspace".into(),
            Key::Clear => "clear".into(),
            Key::Done => "done".into(),
        }
    }
}

/// The keys laid out in `r`: three rows of letters (each row centred, the keys the same
/// width), then Clear, Space, ⌫ and Done along the bottom.
pub fn layout(r: Rect) -> Vec<(Key, Rect)> {
    let gap = 6.0;
    let rows = 4.0;
    let kh = (r.h - gap * (rows - 1.0)) / rows;
    let kw = (r.w - gap * 9.0) / 10.0;
    let mut out = Vec::new();
    for (i, row) in ROWS.iter().enumerate() {
        let n = row.len() as f32;
        let w = n * kw + (n - 1.0) * gap;
        let x0 = r.x + (r.w - w) / 2.0;
        let y = r.y + i as f32 * (kh + gap);
        for (j, c) in row.chars().enumerate() {
            out.push((
                Key::Letter(c),
                Rect::new(x0 + j as f32 * (kw + gap), y, kw, kh),
            ));
        }
    }
    // the bottom row: Clear (1.5 keys), Space (5), ⌫ (1.5), Done (2)
    let y = r.y + 3.0 * (kh + gap);
    let unit = (r.w - gap * 3.0) / 10.0;
    let mut x = r.x;
    for (k, u) in [
        (Key::Clear, 1.5),
        (Key::Space, 5.0),
        (Key::Back, 1.5),
        (Key::Done, 2.0),
    ] {
        let w = unit * u;
        out.push((k, Rect::new(x, y, w, kh)));
        x += w + gap;
    }
    out
}

/// The key at (x, y), if any (a press between keys: the nearest letter in reach).
pub fn key_at(keys: &[(Key, Rect)], x: f32, y: f32) -> Option<Key> {
    if let Some((k, _)) = keys.iter().find(|(_, r)| r.contains(x, y)) {
        return Some(*k);
    }
    keys.iter()
        .filter(|(k, _)| matches!(k, Key::Letter(_)))
        .map(|(k, r)| {
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            (*k, (cx - x).hypot(cy - y), r.w.max(r.h))
        })
        .filter(|(_, d, reach)| *d <= *reach * 0.75)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, ..)| k)
}

/// The letters a stroke passed over, in order (a letter stayed on: once).
pub fn passed(keys: &[(Key, Rect)], path: &[(f32, f32)]) -> String {
    let mut out = String::new();
    for p in path {
        if let Some(Key::Letter(c)) = key_at(keys, p.0, p.1)
            && !out.ends_with(c)
        {
            out.push(c);
        }
    }
    out
}

/// The words a stroke can be: every word in `names` (split on anything that isn't a
/// letter), lower case, two letters or more, each once.
pub fn vocabulary<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        for w in n.split(|c: char| !c.is_ascii_alphabetic()) {
            let w = w.to_ascii_lowercase();
            if w.len() >= 2 && !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out
}

/// The word a stroke over `trail` (the letters it passed) means: a word that starts on its
/// first letter, ends on its last, and whose letters it passed over in order (a doubled
/// letter needs passing once). The one that leaves fewest passed letters over wins, then the
/// longer. None when nothing fits.
pub fn swipe_word(trail: &str, words: &[String]) -> Option<String> {
    let t: Vec<char> = trail.chars().collect();
    let (first, last) = (*t.first()?, *t.last()?);
    let fits = |w: &str| -> bool {
        let mut i = 0;
        for c in w.chars() {
            // (a letter typed twice in a row: passed over once)
            if i > 0 && t[i - 1] == c {
                continue;
            }
            match t[i..].iter().position(|x| *x == c) {
                Some(k) => i += k + 1,
                None => return false,
            }
        }
        true
    };
    words
        .iter()
        .filter(|w| w.starts_with(first) && w.ends_with(last) && w.len() >= 2)
        .filter(|w| fits(w))
        .min_by_key(|w| {
            let unique = w.chars().fold(0, |n, _| n + 1);
            (t.len().saturating_sub(unique), std::cmp::Reverse(w.len()))
        })
        .cloned()
}

/// What a key does to the search typed so far: the new text, and whether the keyboard
/// goes away.
pub fn press(query: &str, k: Key) -> (String, bool) {
    match k {
        Key::Letter(c) => (format!("{query}{c}"), false),
        Key::Space => (format!("{query} "), false),
        Key::Back => {
            let mut q = query.to_string();
            q.pop();
            (q, false)
        }
        Key::Clear => (String::new(), false),
        Key::Done => (query.to_string(), true),
    }
}

/// A swiped word added to the search: after a space unless it starts the search (or a
/// space is already there).
pub fn add_word(query: &str, word: &str) -> String {
    if query.is_empty() || query.ends_with(' ') {
        format!("{query}{word}")
    } else {
        format!("{query} {word}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<(Key, Rect)> {
        layout(Rect::new(0.0, 0.0, 600.0, 240.0))
    }

    fn centre(keys: &[(Key, Rect)], c: char) -> (f32, f32) {
        let r = keys.iter().find(|(k, _)| *k == Key::Letter(c)).unwrap().1;
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// A pen's stroke through the letters of `word`, with points between them.
    fn stroke(keys: &[(Key, Rect)], word: &str) -> Vec<(f32, f32)> {
        let pts: Vec<(f32, f32)> = word.chars().map(|c| centre(keys, c)).collect();
        let mut out = Vec::new();
        for w in pts.windows(2) {
            for i in 0..12 {
                let t = i as f32 / 12.0;
                out.push((
                    w[0].0 + (w[1].0 - w[0].0) * t,
                    w[0].1 + (w[1].1 - w[0].1) * t,
                ));
            }
        }
        out.push(*pts.last().unwrap());
        out
    }

    #[test]
    fn every_letter_has_a_key_and_a_tap_finds_it() {
        let ks = keys();
        for row in ROWS {
            for c in row.chars() {
                let (x, y) = centre(&ks, c);
                assert_eq!(key_at(&ks, x, y), Some(Key::Letter(c)));
            }
        }
        for k in [Key::Space, Key::Back, Key::Clear, Key::Done] {
            let r = ks.iter().find(|(x, _)| *x == k).unwrap().1;
            assert_eq!(key_at(&ks, r.x + r.w / 2.0, r.y + r.h / 2.0), Some(k));
        }
    }

    #[test]
    fn a_stroke_across_a_words_letters_types_that_word() {
        let ks = keys();
        let words = vocabulary([
            "Gaussian blur",
            "Onion skin",
            "Brush",
            "Box blur",
            "Bones",
            "Snap to guides",
            "Light sources",
            "Liquify",
        ]);
        for want in [
            "onion", "brush", "blur", "bones", "light", "liquify", "gaussian",
        ] {
            let trail = passed(&ks, &stroke(&ks, want));
            assert_eq!(
                swipe_word(&trail, &words).as_deref(),
                Some(want),
                "{want}: passed {trail}"
            );
        }
        // nothing it could be: none
        assert_eq!(swipe_word("qz", &words), None);
    }

    #[test]
    fn keys_type_space_take_back_clear_and_done() {
        assert_eq!(press("ga", Key::Letter('u')), ("gau".into(), false));
        assert_eq!(press("gau", Key::Back), ("ga".into(), false));
        assert_eq!(press("ga", Key::Space), ("ga ".into(), false));
        assert_eq!(press("ga", Key::Clear), (String::new(), false));
        assert_eq!(press("ga", Key::Done), ("ga".into(), true));
        assert_eq!(add_word("", "onion"), "onion");
        assert_eq!(add_word("box", "blur"), "box blur");
        assert_eq!(add_word("box ", "blur"), "box blur");
    }
}
