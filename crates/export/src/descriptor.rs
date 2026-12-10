//! Photoshop's "descriptors": the keyed, typed values Photoshop keeps layer effects in
//! (a .psd's `lfx2` / `lmfx` blocks, and .asl style files, which Krita writes into a
//! .kra too). Read from Adobe's published file format: only the value kinds styles and
//! fill layers use (a reference, `obj `, is refused); written for gradient fill layers.

type R<T> = Result<T, String>;

/// A value as a descriptor keeps it.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Desc(Desc),
    List(Vec<Val>),
    Double(f64),
    /// a number with its unit: `#Pxl` pixels, `#Prc` percent, `#Ang` degrees…
    Unit(String, f64),
    Bool(bool),
    Long(i64),
    /// (its type, its value): `BlnM` / `Mltp`, say
    Enum(String, String),
    Text(String),
    /// raw data (`tdta`: a text layer's engine data)
    Data(Vec<u8>),
    /// anything kept that styles don't need (a class, an alias, raw data)
    Other,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Desc {
    pub class: String,
    pub items: Vec<(String, Val)>,
}

impl Desc {
    pub fn get(&self, key: &str) -> Option<&Val> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn desc(&self, key: &str) -> Option<&Desc> {
        match self.get(key)? {
            Val::Desc(d) => Some(d),
            _ => None,
        }
    }
    pub fn list(&self, key: &str) -> Option<&[Val]> {
        match self.get(key)? {
            Val::List(l) => Some(l),
            _ => None,
        }
    }
    /// a number, whatever its unit
    pub fn num(&self, key: &str) -> Option<f64> {
        match self.get(key)? {
            Val::Double(v) | Val::Unit(_, v) => Some(*v),
            Val::Long(v) => Some(*v as f64),
            _ => None,
        }
    }
    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Val::Bool(b) => Some(*b),
            _ => None,
        }
    }
    /// an enum's value (`OutF`, say)
    pub fn word(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Val::Enum(_, v) => Some(v),
            _ => None,
        }
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }
}

/// How deep descriptors may sit inside each other here (a style's are 4 or 5 deep).
const DEPTH_MAX: usize = 32;

pub struct Reader<'a> {
    b: &'a [u8],
    pub p: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader { b, p: 0 }
    }
    fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self
            .p
            .checked_add(n)
            .filter(|&e| e <= self.b.len())
            .ok_or("a style ends too soon")?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    pub fn u16(&mut self) -> R<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    pub fn u32(&mut self) -> R<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn f64(&mut self) -> R<f64> {
        Ok(f64::from_be_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    pub fn tag(&mut self) -> R<String> {
        Ok(self.bytes(4)?.iter().map(|&c| c as char).collect())
    }
    /// a count that the bytes left could hold (`each`: bytes an item takes at least)
    fn count(&mut self, each: usize) -> R<usize> {
        let n = self.u32()? as usize;
        if n.saturating_mul(each) > self.b.len() - self.p {
            return Err("a style says it holds more than it does".into());
        }
        Ok(n)
    }
    fn unicode(&mut self) -> R<String> {
        let n = self.count(2)?;
        let raw = self.bytes(n * 2)?;
        let units: Vec<u16> = raw
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_string())
    }
    /// a key or class id: its length, or 0 and four letters
    fn id(&mut self) -> R<String> {
        let n = self.u32()? as usize;
        let n = if n == 0 { 4 } else { n };
        if n > 256 {
            return Err("a style key is too long to be real".into());
        }
        Ok(self.bytes(n)?.iter().map(|&c| c as char).collect())
    }

    /// A descriptor (its name, class and items).
    pub fn descriptor(&mut self) -> R<Desc> {
        self.desc_at(0)
    }

    fn desc_at(&mut self, depth: usize) -> R<Desc> {
        if depth > DEPTH_MAX {
            return Err("a style nests too deep".into());
        }
        self.unicode()?;
        let class = self.id()?;
        let n = self.count(8)?;
        let mut items = Vec::with_capacity(n);
        for _ in 0..n {
            let key = self.id()?;
            let kind = self.tag()?;
            items.push((key, self.value(&kind, depth)?));
        }
        Ok(Desc { class, items })
    }

    fn value(&mut self, kind: &str, depth: usize) -> R<Val> {
        Ok(match kind {
            "Objc" | "GlbO" => Val::Desc(self.desc_at(depth + 1)?),
            "VlLs" => {
                let n = self.count(4)?;
                let mut l = Vec::with_capacity(n);
                for _ in 0..n {
                    let k = self.tag()?;
                    l.push(self.value(&k, depth + 1)?);
                }
                Val::List(l)
            }
            "doub" => Val::Double(self.f64()?),
            "UntF" => {
                let unit = self.tag()?;
                Val::Unit(unit, self.f64()?)
            }
            "UnFl" => {
                let unit = self.tag()?;
                let n = self.count(8)?;
                let mut first = 0.0;
                for i in 0..n {
                    let v = self.f64()?;
                    if i == 0 {
                        first = v;
                    }
                }
                Val::Unit(unit, first)
            }
            "bool" => Val::Bool(self.bytes(1)?[0] != 0),
            "long" => Val::Long(self.u32()? as i32 as i64),
            "comp" => {
                let hi = self.u32()? as u64;
                Val::Long(((hi << 32) | self.u32()? as u64) as i64)
            }
            "enum" => {
                let t = self.id()?;
                Val::Enum(t, self.id()?)
            }
            "TEXT" => Val::Text(self.unicode()?),
            "type" | "GlbC" => {
                self.unicode()?;
                self.id()?;
                Val::Other
            }
            "tdta" => {
                let n = self.count(1)?;
                Val::Data(self.bytes(n)?.to_vec())
            }
            "alis" | "Pth " => {
                let n = self.count(1)?;
                self.bytes(n)?;
                Val::Other
            }
            k => return Err(format!("a style value of a kind this can't read ({k})")),
        })
    }
}

/// Every descriptor in `d` and inside it, `d` first.
pub fn walk<'a>(d: &'a Desc, out: &mut Vec<&'a Desc>) {
    out.push(d);
    for (_, v) in &d.items {
        walk_val(v, out);
    }
}

fn walk_val<'a>(v: &'a Val, out: &mut Vec<&'a Desc>) {
    match v {
        Val::Desc(d) => walk(d, out),
        Val::List(l) => l.iter().for_each(|v| walk_val(v, out)),
        _ => {}
    }
}

/// Writing descriptors (a gradient fill layer's `GdFl`; the tests' styles).
pub mod write {
    /// A descriptor's bytes, written the way Photoshop does.
    #[derive(Default)]
    pub struct W(pub Vec<u8>);

    impl W {
        pub fn new() -> Self {
            W(Vec::new())
        }
        /// A key or class id (four letters: written as 0 and them).
        pub fn id(&mut self, s: &str) {
            if s.len() == 4 {
                self.0.extend(0u32.to_be_bytes());
            } else {
                self.0.extend((s.len() as u32).to_be_bytes());
            }
            self.0.extend(s.as_bytes());
        }
        /// A descriptor's start: its (empty) name, its class and how many items follow.
        pub fn begin(&mut self, class: &str, n: u32) {
            self.0.extend(1u32.to_be_bytes());
            self.0.extend(0u16.to_be_bytes());
            self.id(class);
            self.0.extend(n.to_be_bytes());
        }
        pub fn obj(&mut self, key: &str, class: &str, n: u32) {
            self.id(key);
            self.0.extend(b"Objc");
            self.begin(class, n);
        }
        pub fn unit(&mut self, key: &str, unit: &str, v: f64) {
            self.id(key);
            self.0.extend(b"UntF");
            self.0.extend(unit.as_bytes());
            self.0.extend(v.to_be_bytes());
        }
        pub fn double(&mut self, key: &str, v: f64) {
            self.id(key);
            self.0.extend(b"doub");
            self.0.extend(v.to_be_bytes());
        }
        pub fn flag(&mut self, key: &str, v: bool) {
            self.id(key);
            self.0.extend(b"bool");
            self.0.push(v as u8);
        }
        pub fn word(&mut self, key: &str, ty: &str, v: &str) {
            self.id(key);
            self.0.extend(b"enum");
            self.id(ty);
            self.id(v);
        }
        pub fn rgb(&mut self, key: &str, c: [f64; 3]) {
            self.obj(key, "RGBC", 3);
            self.double("Rd  ", c[0]);
            self.double("Grn ", c[1]);
            self.double("Bl  ", c[2]);
        }
        pub fn long(&mut self, key: &str, v: i32) {
            self.id(key);
            self.0.extend(b"long");
            self.0.extend(v.to_be_bytes());
        }
        pub fn text(&mut self, key: &str, v: &str) {
            self.id(key);
            self.0.extend(b"TEXT");
            let units: Vec<u16> = v.encode_utf16().chain([0]).collect();
            self.0.extend((units.len() as u32).to_be_bytes());
            for u in units {
                self.0.extend(u.to_be_bytes());
            }
        }
        /// A list of `n` descriptors follows (each begun with [`W::item`]).
        pub fn list(&mut self, key: &str, n: u32) {
            self.id(key);
            self.0.extend(b"VlLs");
            self.0.extend(n.to_be_bytes());
        }
        /// A list's next item: a descriptor of `class` with `n` items.
        pub fn item(&mut self, class: &str, n: u32) {
            self.0.extend(b"Objc");
            self.begin(class, n);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub use super::write::W;

    #[test]
    fn reads_what_it_wrote_and_refuses_lies() {
        let mut w = W::new();
        w.begin("null", 3);
        w.flag("enab", true);
        w.unit("Opct", "#Prc", 75.0);
        w.rgb("Clr ", [255.0, 0.0, 10.0]);
        let d = Reader::new(&w.0).descriptor().unwrap();
        assert_eq!(d.class, "null");
        assert_eq!(d.flag("enab"), Some(true));
        assert_eq!(d.num("Opct"), Some(75.0));
        assert_eq!(d.desc("Clr ").unwrap().num("Bl  "), Some(10.0));
        let mut all = Vec::new();
        walk(&d, &mut all);
        assert_eq!(all.len(), 2);
        // a count bigger than the bytes left: refused
        let mut lie = w.0.clone();
        lie[14..18].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(Reader::new(&lie).descriptor().is_err());
        // cut short: refused
        assert!(Reader::new(&w.0[..w.0.len() - 3]).descriptor().is_err());
    }
}
