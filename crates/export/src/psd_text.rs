//! Text layers in PSDs: the type tool's block (`TySh`), its descriptor and the text engine's
//! data inside it, read into editable text with its styled runs: each run's size, colour,
//! font, faux bold and italic, underline; the paragraph's alignment, leading and tracking;
//! the box. Text turned, slanted or mirrored stays pixels (no editable likeness here).
//!
//! The engine data's parser and the look's lookups (`Engine`, `Style`, `family`) are ported
//! from ProCraft (github.com/bearcraft-studios/procraft, `crates/engine/src/psd/text.rs`;
//! MIT OR Apache-2.0, © the ProCraft authors), extended to read every style run.

use crate::descriptor::{Reader, Val};

/// A run of a text read: from letter `from` (counted in characters), its look.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadRun {
    pub from: usize,
    pub size: f32,
    /// sRGB 0–1
    pub color: [f32; 3],
    /// the family (a PostScript name made a family: "Arial-BoldMT" → Arial)
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// A text layer read: its words, runs (the first from letter 0), paragraph and box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadText {
    pub text: String,
    pub runs: Vec<ReadRun>,
    /// "left", "center", "right" or "justify"
    pub align: String,
    /// times the first run's size
    pub line_height: f32,
    /// canvas px after each letter
    pub letter_spacing: f32,
    /// the box's top left on the canvas, and its width (0: unwrapped)
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

/// A family and whether it's bold / italic, from a font's PostScript name.
fn family(postscript: &str) -> (String, bool, bool) {
    let (name, rest) = postscript.split_once('-').unwrap_or((postscript, ""));
    let name = name
        .strip_suffix("MT")
        .filter(|n| !n.is_empty())
        .unwrap_or(name);
    let name = name
        .strip_suffix("PS")
        .filter(|n| !n.is_empty())
        .unwrap_or(name);
    let rest = rest.to_ascii_lowercase();
    let italic = rest.contains("italic") || rest.contains("oblique") || rest.ends_with("it");
    let bold = ["semibold", "bold", "heavy", "black"]
        .iter()
        .any(|k| rest.contains(k));
    // ("TimesNewRoman" → "Times New Roman": words where the capitals start)
    let mut spaced = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0
            && c.is_ascii_uppercase()
            && !spaced.ends_with(' ')
            && name
                .chars()
                .nth(i - 1)
                .is_some_and(|p| p.is_ascii_lowercase())
        {
            spaced.push(' ');
        }
        spaced.push(c);
    }
    (spaced, bold, italic)
}

const DEEPEST: usize = 64;

#[derive(Debug)]
enum Engine {
    Dict(Vec<(String, Engine)>),
    List(Vec<Engine>),
    Number(f64),
    Bool(bool),
    Text(String),
    Other,
}

impl Engine {
    fn parse(bytes: &[u8]) -> Option<Engine> {
        Parser { bytes, at: 0 }.value(0)
    }
    fn get(&self, key: &str) -> Option<&Engine> {
        match self {
            Engine::Dict(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn at(&self, path: &[&str]) -> Option<&Engine> {
        path.iter().try_fold(self, |e, k| e.get(k))
    }
    fn item(&self, i: usize) -> Option<&Engine> {
        match self {
            Engine::List(items) => items.get(i),
            _ => None,
        }
    }
    fn list(&self) -> &[Engine] {
        match self {
            Engine::List(items) => items,
            _ => &[],
        }
    }
    fn number(&self) -> Option<f64> {
        match self {
            Engine::Number(n) => Some(*n),
            _ => None,
        }
    }
    fn flag(&self) -> Option<bool> {
        match self {
            Engine::Bool(b) => Some(*b),
            Engine::Number(n) => Some(*n != 0.0),
            _ => None,
        }
    }
    fn text(&self) -> Option<&str> {
        match self {
            Engine::Text(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }
    fn skip_space(&mut self) {
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_whitespace() || b == 0)
        {
            self.at += 1;
        }
    }
    fn starts(&self, s: &[u8]) -> bool {
        self.bytes
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(s))
    }
    fn word(&mut self) -> &[u8] {
        let from = self.at;
        while self
            .peek()
            .is_some_and(|b| !b.is_ascii_whitespace() && !b"()<>[]/".contains(&b) && b != 0)
        {
            self.at += 1;
        }
        self.bytes.get(from..self.at).unwrap_or_default()
    }
    fn value(&mut self, depth: usize) -> Option<Engine> {
        if depth > DEEPEST {
            return None;
        }
        self.skip_space();
        if self.starts(b"<<") {
            self.at += 2;
            let mut items = Vec::new();
            loop {
                self.skip_space();
                if self.starts(b">>") {
                    self.at += 2;
                    return Some(Engine::Dict(items));
                }
                if self.peek()? != b'/' {
                    return None;
                }
                self.at += 1;
                let key = String::from_utf8_lossy(self.word()).into_owned();
                items.push((key, self.value(depth + 1)?));
            }
        }
        match self.peek()? {
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.peek()? == b']' {
                        self.at += 1;
                        return Some(Engine::List(items));
                    }
                    items.push(self.value(depth + 1)?);
                }
            }
            b'(' => {
                self.at += 1;
                let mut raw = Vec::new();
                loop {
                    let b = self.peek()?;
                    self.at += 1;
                    match b {
                        b'\\' => {
                            raw.push(self.peek()?);
                            self.at += 1;
                        }
                        b')' => break,
                        _ => raw.push(b),
                    }
                }
                Some(Engine::Text(decoded(&raw)))
            }
            b'/' => {
                self.at += 1;
                self.word();
                Some(Engine::Other)
            }
            _ => {
                let word = self.word();
                if word.is_empty() {
                    return None;
                }
                Some(match word {
                    b"true" => Engine::Bool(true),
                    b"false" => Engine::Bool(false),
                    _ => std::str::from_utf8(word)
                        .ok()
                        .and_then(|w| w.parse().ok())
                        .map_or(Engine::Other, Engine::Number),
                })
            }
        }
    }
}

/// A string's bytes as text: UTF-16 after its byte order mark, or else one byte a letter.
fn decoded(raw: &[u8]) -> String {
    match raw.strip_prefix(&[0xFE, 0xFF]) {
        Some(rest) => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&u| u16::from_be_bytes(u))
                .collect();
            String::from_utf16_lossy(&units)
        }
        None => raw.iter().map(|&b| char::from(b)).collect(),
    }
}

/// A style run's data with the normal style for what it leaves out.
struct Style<'e> {
    run: Option<&'e Engine>,
    normal: Option<&'e Engine>,
}

impl<'e> Style<'e> {
    fn get(&self, key: &str) -> Option<&'e Engine> {
        self.run
            .and_then(|r| r.get(key))
            .or_else(|| self.normal.and_then(|n| n.get(key)))
    }
    fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Engine::number)
    }
    fn flag(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Engine::flag)
    }
}

fn resources(root: &Engine) -> Option<&Engine> {
    root.get("ResourceDict")
        .or_else(|| root.get("DocumentResources"))
}

/// The editable text a type tool block (`TySh`'s data) describes, if it reads and can be
/// held as text; None leaves the layer as pixels.
pub fn read_tysh(data: &[u8]) -> Option<ReadText> {
    let mut r = Reader::new(data);
    if r.u16().ok()? != 1 {
        return None;
    }
    let mut t = [0.0f64; 6];
    for v in &mut t {
        *v = r.f64().ok()?;
    }
    if r.u16().ok()? != 50 || r.u32().ok()? != 16 {
        return None;
    }
    let desc = r.descriptor().ok()?;
    if matches!(desc.get("Ornt"), Some(Val::Enum(_, v)) if v == "Vrtc") {
        return None;
    }
    let bounds = desc.desc("bounds")?;
    let (left, top, right) = (
        bounds.num("Left")?,
        bounds.num("Top ")?,
        bounds.num("Rght")?,
    );
    let Some(Val::Data(engine)) = desc.get("EngineData") else {
        return None;
    };
    let root = Engine::parse(engine)?;
    let editor = root.at(&["EngineDict", "Editor", "Text"])?.text()?;
    let text: String = editor
        .chars()
        .map(|c| if c == '\r' || c == '\u{3}' { '\n' } else { c })
        .collect();
    let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
    if text.is_empty() {
        return None;
    }
    // only moved and evenly scaled
    let [xx, xy, yx, yy, tx, ty] = t;
    let plain =
        yy > 0.0 && (xx - yy).abs() <= 1e-3 * yy && xy.abs() <= 1e-4 * yy && yx.abs() <= 1e-4 * yy;
    if !plain || !yy.is_finite() {
        return None;
    }
    let scale = yy;
    let res = resources(&root);
    let normal = res.and_then(|res| {
        let at = res
            .get("TheNormalStyleSheet")
            .and_then(Engine::number)
            .unwrap_or(0.0) as usize;
        res.get("StyleSheetSet")?.item(at)?.get("StyleSheetData")
    });
    let fonts: Vec<String> = res
        .and_then(|r| r.get("FontSet"))
        .map(|f| {
            f.list()
                .iter()
                .map(|x| {
                    x.get("Name")
                        .and_then(Engine::text)
                        .unwrap_or("")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    // each style run and how many letters it holds
    let runs_data = root
        .at(&["EngineDict", "StyleRun", "RunArray"])
        .map(Engine::list)
        .unwrap_or(&[]);
    let lengths: Vec<usize> = root
        .at(&["EngineDict", "StyleRun", "RunLengthArray"])
        .map(|l| {
            l.list()
                .iter()
                .filter_map(Engine::number)
                .map(|n| n.max(0.0) as usize)
                .collect()
        })
        .unwrap_or_default();
    let look = |run: Option<&Engine>| {
        let st = Style {
            run: run.and_then(|r| r.at(&["StyleSheet", "StyleSheetData"])),
            normal,
        };
        let size = (st.number("FontSize").unwrap_or(12.0) * scale) as f32;
        let filled = st.flag("FillFlag").unwrap_or(true) || !st.flag("StrokeFlag").unwrap_or(false);
        let color = match st.get("FillColor").and_then(|c| c.at(&["Values"])) {
            Some(Engine::List(v)) if filled => {
                let c = |i: usize| v.get(i).and_then(Engine::number).unwrap_or(0.0) as f32;
                [c(1), c(2), c(3)]
            }
            _ => [0.0; 3],
        };
        let ps = st
            .number("Font")
            .and_then(|i| fonts.get(i as usize))
            .cloned()
            .unwrap_or_default();
        let (font, bold, italic) = family(&ps);
        ReadRun {
            from: 0,
            size,
            color,
            font,
            bold: bold || st.flag("FauxBold").unwrap_or(false),
            italic: italic || st.flag("FauxItalic").unwrap_or(false),
            underline: st.flag("Underline").unwrap_or(false),
        }
    };
    let mut runs = Vec::new();
    // (run lengths count UTF-16 units: each letter's first unit, for a letter's place)
    let starts: Vec<usize> = text
        .chars()
        .scan(0usize, |u, c| {
            let at = *u;
            *u += c.len_utf16();
            Some(at)
        })
        .collect();
    let mut from = 0usize;
    let n = text.encode_utf16().count();
    for (k, run) in runs_data.iter().enumerate() {
        if from >= n {
            break;
        }
        let mut l = look(Some(run));
        l.from = starts.partition_point(|&u| u < from);
        if runs.last().is_none_or(|p: &ReadRun| {
            (p.size, p.color, &p.font, p.bold, p.italic, p.underline)
                != (l.size, l.color, &l.font, l.bold, l.italic, l.underline)
        }) {
            runs.push(l);
        }
        from += lengths.get(k).copied().unwrap_or(n);
    }
    if runs.is_empty() {
        runs.push(look(None));
    }
    let first = &runs[0];
    let para = |key: &str| -> Option<f64> {
        let p = root
            .at(&["EngineDict", "ParagraphRun", "RunArray"])
            .and_then(|l| l.item(0))
            .and_then(|p| p.at(&["ParagraphSheet", "Properties", key]));
        p.and_then(Engine::number)
    };
    let align = match para("Justification").map_or(0, |v| v as i64) {
        1 => "right",
        2 => "center",
        3..=6 => "justify",
        _ => "left",
    };
    let first_style = Style {
        run: runs_data
            .first()
            .and_then(|r| r.at(&["StyleSheet", "StyleSheetData"])),
        normal,
    };
    let leading = first_style
        .flag("AutoLeading")
        .filter(|a| !*a)
        .and_then(|_| first_style.number("Leading"))
        .map_or(1.2, |l| (l * scale) as f32 / first.size.max(1.0));
    // tracking: thousandths of an em
    let tracking = first_style.number("Tracking").unwrap_or(0.0) as f32 / 1000.0 * first.size;
    Some(ReadText {
        text,
        align: align.into(),
        line_height: leading.clamp(0.5, 4.0),
        letter_spacing: tracking,
        x: (xx * left + tx) as f32,
        y: (yy * top + ty) as f32,
        // (a box of text wraps in it; a point of text doesn't)
        width: if root
            .at(&["EngineDict", "Rendered", "Shapes", "Children"])
            .and_then(|c| c.item(0))
            .and_then(|c| c.get("ShapeType"))
            .and_then(Engine::number)
            == Some(1.0)
        {
            ((right - left) * scale) as f32
        } else {
            0.0
        },
        runs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unicode_into(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        out.extend((units.len() as u32).to_be_bytes());
        for u in units {
            out.extend(u.to_be_bytes());
        }
    }

    fn key_into(out: &mut Vec<u8>, key: &[u8]) {
        if key.len() == 4 {
            out.extend(0u32.to_be_bytes());
        } else {
            out.extend((key.len() as u32).to_be_bytes());
        }
        out.extend(key);
    }

    /// A type tool block (as ProCraft's test builds one), two style runs: "Hello " 10 pt
    /// blue in Helvetica Bold, "world" 20 pt red; moved by (10, 40) and scaled ×2.
    fn two_runs() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(1u16.to_be_bytes());
        for v in [2.0f64, 0.0, 0.0, 2.0, 10.0, 40.0] {
            out.extend(v.to_be_bytes());
        }
        out.extend(50u16.to_be_bytes());
        out.extend(16u32.to_be_bytes());
        let mut d = Vec::new();
        unicode_into(&mut d, "");
        key_into(&mut d, b"TxLr");
        d.extend(4u32.to_be_bytes());
        key_into(&mut d, b"Txt ");
        d.extend(b"TEXT");
        unicode_into(&mut d, "Hello world");
        key_into(&mut d, b"Ornt");
        d.extend(b"enum");
        key_into(&mut d, b"Ornt");
        key_into(&mut d, b"Hrzn");
        key_into(&mut d, b"bounds".as_slice());
        d.extend(b"Objc");
        unicode_into(&mut d, "");
        key_into(&mut d, b"bounds".as_slice());
        d.extend(4u32.to_be_bytes());
        for (k, v) in [
            (b"Left", 0.0f64),
            (b"Top ", -10.0),
            (b"Rght", 80.0),
            (b"Btom", 4.0),
        ] {
            key_into(&mut d, k);
            d.extend(b"UntF#Pnt");
            d.extend(v.to_be_bytes());
        }
        let engine = r#"
<<
	/EngineDict
	<<
		/Editor << /Text (@T@) >>
		/ParagraphRun << /RunArray [ << /ParagraphSheet << /Properties << /Justification 2 >> >> >> ] >>
		/StyleRun
		<<
			/RunArray [
			<< /StyleSheet << /StyleSheetData << /Font 1 /FontSize 10 /FillColor << /Type 1 /Values [ 1.0 0.0 0.0 1.0 ] >> >> >> >>
			<< /StyleSheet << /StyleSheetData << /Font 1 /FontSize 20 /Underline true /FillColor << /Type 1 /Values [ 1.0 1.0 0.0 0.0 ] >> >> >> >>
			]
			/RunLengthArray [ 6 6 ]
		>>
	>>
	/ResourceDict
	<<
		/FontSet [ << /Name (@A@) >> << /Name (@B@) >> ]
		/StyleSheetSet [ << /Name (Normal) /StyleSheetData << /Font 0 /FontSize 12.0 >> >> ]
	>>
>>"#;
        let utf16 = |s: &str| -> Vec<u8> {
            let mut b = vec![0xFE, 0xFF];
            for u in s.encode_utf16() {
                for byte in u.to_be_bytes() {
                    if byte == b'(' || byte == b')' || byte == b'\\' {
                        b.push(b'\\');
                    }
                    b.push(byte);
                }
            }
            b
        };
        let mut data = Vec::new();
        let mut rest = engine;
        while let Some(at) = rest.find('@') {
            data.extend(rest[..at].bytes());
            let (marker, after) = rest[at..].split_at(3);
            data.extend(match marker {
                "@T@" => utf16("Hello world\r"),
                "@A@" => utf16("AdobeInvisFont"),
                _ => utf16("Helvetica-Bold"),
            });
            rest = after;
        }
        data.extend(rest.bytes());
        key_into(&mut d, b"EngineData".as_slice());
        d.extend(b"tdta");
        d.extend((data.len() as u32).to_be_bytes());
        d.extend(data);
        out.extend(d);
        out
    }

    #[test]
    fn postscript_names_lose_their_suffixes() {
        assert_eq!(family("TimesNewRomanPSMT").0, "Times New Roman");
        let (name, bold, _) = family("TimesNewRomanPS-BoldMT");
        assert_eq!((name.as_str(), bold), ("Times New Roman", true));
        assert_eq!(family("ArialMT").0, "Arial");
    }

    #[test]
    fn a_text_reads_with_its_runs() {
        let t = read_tysh(&two_runs()).expect("read");
        assert_eq!(t.text, "Hello world");
        assert_eq!(t.align, "center");
        assert_eq!((t.x, t.y), (10.0, 20.0));
        assert_eq!(t.runs.len(), 2);
        let (a, b) = (&t.runs[0], &t.runs[1]);
        assert_eq!((a.from, a.size, a.color), (0, 20.0, [0.0, 0.0, 1.0]));
        assert_eq!((b.from, b.size, b.color), (6, 40.0, [1.0, 0.0, 0.0]));
        assert!(b.underline && !a.underline);
        assert_eq!(a.font, "Helvetica");
        assert!(a.bold && !a.italic);
        // turned text stays pixels
        let mut turned = two_runs();
        turned[2..10].copy_from_slice(&1.0f64.to_be_bytes());
        turned[10..18].copy_from_slice(&1.0f64.to_be_bytes());
        assert!(read_tysh(&turned).is_none());
        assert!(read_tysh(b"junk").is_none());
    }

    /// A PSD with a text layer opens with its text editable (runs and all), its pixels kept.
    #[test]
    fn a_psds_text_layer_comes_in_editable() {
        let (w, h) = (64u32, 32u32);
        let layer = crate::psd::PsdLayer {
            name: "Title".into(),
            opacity: 1.0,
            blend: "normal".into(),
            visible: true,
            clip: false,
            info: vec![(*b"TySh", two_runs())],
        };
        let px: Vec<u8> = (0..w * h).flat_map(|_| [0u8, 0, 255, 255]).collect();
        let mut out = Vec::new();
        crate::psd::write_psd(
            &mut out,
            w,
            h,
            &px,
            &[crate::psd::PsdItem::Layer(layer)],
            &mut |_| (px.clone(), None),
        )
        .unwrap();
        let r = crate::psd_read::read_psd(&out).unwrap();
        let l = r.layers.iter().find(|l| l.name == "Title").unwrap();
        let t = l.text.as_ref().expect("editable");
        assert_eq!(t.text, "Hello world");
        assert_eq!(t.runs.len(), 2);
        assert_eq!(&l.rgba[..4], &[0, 0, 255, 255], "its pixels kept too");
        assert!(r.notes.iter().all(|n| !n.contains("text")), "{:?}", r.notes);
    }
}
