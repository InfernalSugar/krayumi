//! Reading the tables of an SQLite database held in memory, enough for the files that keep
//! one: Clip Studio's .clip (inside it) and its brushes (.sut, which are one). Read only and
//! self-contained: it walks the table b-trees from the database header (`sqlite_master` on
//! page 1), follows overflow pages, and decodes each row's record. Indexes, WAL files and
//! writing aren't needed and aren't here. Written from SQLite's published file format
//! (sqlite.org/fileformat.html).

use std::collections::{BTreeMap, HashSet};

type R<T> = Result<T, String>;

/// A value in a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Real(f) => Some(*f as i64),
            _ => None,
        }
    }
    pub fn real(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Real(f) => Some(*f),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Blob(b) => Some(b),
            Value::Text(t) => Some(t.as_bytes()),
            _ => None,
        }
    }
}

/// A table's rows, each by its column names.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    /// A column's place (names match without regard to case).
    pub fn col(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
    }
    /// A row's value in a column (Null when the table has no such column).
    pub fn get<'a>(&self, row: &'a [Value], name: &str) -> &'a Value {
        const NULL: Value = Value::Null;
        self.col(name).and_then(|i| row.get(i)).unwrap_or(&NULL)
    }
}

/// An open database: its bytes and page layout.
pub struct Db<'a> {
    data: &'a [u8],
    page: usize,
    usable: usize,
    utf16: Option<bool>,
}

/// The most pages one table's walk may visit (a guard against loops in damaged files).
const PAGES_MAX: usize = 4_000_000;

impl<'a> Db<'a> {
    pub fn open(data: &'a [u8]) -> R<Self> {
        if data.len() < 100 || &data[..16] != b"SQLite format 3\0" {
            return Err("not an SQLite database".into());
        }
        let page = match u16::from_be_bytes([data[16], data[17]]) {
            1 => 65536,
            n if n >= 512 && n.is_power_of_two() => n as usize,
            _ => return Err("an SQLite page size that isn't one".into()),
        };
        let usable = page
            .checked_sub(data[20] as usize)
            .filter(|&u| u >= 480)
            .ok_or("an SQLite page with too little room")?;
        let utf16 = match u32::from_be_bytes([data[56], data[57], data[58], data[59]]) {
            0 | 1 => None,
            2 => Some(false),
            3 => Some(true),
            _ => return Err("an SQLite text encoding that isn't one".into()),
        };
        Ok(Db {
            data,
            page,
            usable,
            utf16,
        })
    }

    fn page_bytes(&self, n: u32) -> R<&'a [u8]> {
        let n = n as usize;
        if n == 0 {
            return Err("an SQLite page 0".into());
        }
        let start = (n - 1) * self.page;
        self.data
            .get(start..start + self.page)
            .ok_or_else(|| format!("SQLite page {n} is past the end"))
    }

    /// Every row of the table whose root page is `root`, with its rowid.
    fn rows(&self, root: u32) -> R<Vec<(i64, Vec<Value>)>> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        let mut seen = HashSet::new();
        let mut held = 0usize;
        while let Some(n) = stack.pop() {
            if !seen.insert(n) || seen.len() > PAGES_MAX {
                return Err("an SQLite table that loops".into());
            }
            let p = self.page_bytes(n)?;
            let h = if n == 1 { 100 } else { 0 };
            let kind = *p.get(h).ok_or("an SQLite page ends early")?;
            let cells = be16(p, h + 3)? as usize;
            match kind {
                // interior table page: children left to right, then the rightmost
                0x05 => {
                    let right = be32(p, h + 8)?;
                    let mut kids = Vec::with_capacity(cells + 1);
                    for i in 0..cells {
                        let at = be16(p, h + 12 + i * 2)? as usize;
                        kids.push(be32(p, at)?);
                    }
                    kids.push(right);
                    // (popped from the end: push right to left so rows come in order)
                    stack.extend(kids.into_iter().rev());
                }
                0x0d => {
                    for i in 0..cells {
                        let at = be16(p, h + 8 + i * 2)? as usize;
                        let (len, k) = varint(p, at)?;
                        let (rowid, k2) = varint(p, at + k)?;
                        // (a table's rows together are never more than the file: cells
                        // that all point at the same long value would otherwise be copied
                        // out once each)
                        let len = usize::try_from(len)
                            .ok()
                            .filter(|l| *l <= self.data.len() - held)
                            .ok_or("an SQLite table bigger than its file")?;
                        held += len;
                        let payload = self.payload(p, at + k + k2, len)?;
                        out.push((rowid as i64, self.record(&payload)?));
                    }
                }
                _ => return Err(format!("SQLite page {n} isn't a table page")),
            }
        }
        Ok(out)
    }

    /// A cell's payload of `len` bytes starting at `at` on page `p`, overflow pages
    /// followed.
    fn payload(&self, p: &[u8], at: usize, len: usize) -> R<Vec<u8>> {
        let u = self.usable;
        let x = u - 35;
        // (the length is whatever the file says: never more than the file holds, so a
        // damaged or crafted file can't ask for more memory than there is)
        if len > self.data.len() {
            return Err("an SQLite value longer than its file".into());
        }
        let end = |n: usize| at.checked_add(n).ok_or("an SQLite cell ends early");
        if len <= x {
            return Ok(p
                .get(at..end(len)?)
                .ok_or("an SQLite cell ends early")?
                .to_vec());
        }
        let m = (u - 12) * 32 / 255 - 23;
        let k = m + (len - m) % (u - 4);
        let local = if k <= x { k } else { m };
        let mut out = Vec::with_capacity(len);
        out.extend_from_slice(p.get(at..end(local)?).ok_or("an SQLite cell ends early")?);
        let mut next = be32(p, end(local)?)?;
        let mut hops = 0;
        while out.len() < len {
            hops += 1;
            if next == 0 || hops > PAGES_MAX {
                return Err("an SQLite value's overflow ends early".into());
            }
            let o = self.page_bytes(next)?;
            next = be32(o, 0)?;
            let take = (len - out.len()).min(u - 4);
            out.extend_from_slice(&o[4..4 + take]);
        }
        Ok(out)
    }

    fn record(&self, b: &[u8]) -> R<Vec<Value>> {
        let (hlen, mut at) = varint(b, 0)?;
        let hlen = hlen as usize;
        let mut types = Vec::new();
        while at < hlen {
            let (t, k) = varint(b, at)?;
            types.push(t);
            at += k;
        }
        let mut body = hlen;
        let mut vals = Vec::with_capacity(types.len());
        for t in types {
            let take = |n: usize, body: &mut usize| -> R<&[u8]> {
                let to = body.checked_add(n).ok_or("an SQLite row ends early")?;
                let s = b.get(*body..to).ok_or("an SQLite row ends early")?;
                *body += n;
                Ok(s)
            };
            let v = match t {
                0 => Value::Null,
                1..=6 => {
                    let n = [0, 1, 2, 3, 4, 6, 8][t as usize];
                    let s = take(n, &mut body)?;
                    let mut v: i64 = if s[0] & 0x80 != 0 { -1 } else { 0 };
                    for &c in s {
                        v = (v << 8) | c as i64;
                    }
                    Value::Int(v)
                }
                7 => {
                    let s = take(8, &mut body)?;
                    Value::Real(f64::from_be_bytes(s.try_into().unwrap()))
                }
                8 => Value::Int(0),
                9 => Value::Int(1),
                n if n >= 12 && n % 2 == 0 => {
                    Value::Blob(take(((n - 12) / 2) as usize, &mut body)?.to_vec())
                }
                n if n >= 13 => {
                    let s = take(((n - 13) / 2) as usize, &mut body)?;
                    Value::Text(self.text(s))
                }
                _ => return Err("an SQLite value of a reserved kind".into()),
            };
            vals.push(v);
        }
        Ok(vals)
    }

    fn text(&self, s: &[u8]) -> String {
        match self.utf16 {
            None => String::from_utf8_lossy(s).into_owned(),
            Some(be) => {
                let units: Vec<u16> = s
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| {
                        if be {
                            u16::from_be_bytes([c[0], c[1]])
                        } else {
                            u16::from_le_bytes([c[0], c[1]])
                        }
                    })
                    .collect();
                String::from_utf16_lossy(&units)
            }
        }
    }

    /// The tables there are: name → (root page, CREATE statement).
    pub fn tables(&self) -> R<BTreeMap<String, (u32, String)>> {
        let mut out = BTreeMap::new();
        for (_, r) in self.rows(1)? {
            // sqlite_master: type, name, tbl_name, rootpage, sql
            if r.first().and_then(Value::text) != Some("table") {
                continue;
            }
            let (Some(name), Some(root)) = (
                r.get(1).and_then(Value::text),
                r.get(3).and_then(Value::int),
            ) else {
                continue;
            };
            let sql = r.get(4).and_then(Value::text).unwrap_or_default();
            if root > 0 && root <= u32::MAX as i64 {
                out.insert(name.to_string(), (root as u32, sql.to_string()));
            }
        }
        Ok(out)
    }

    /// A table's rows by name (None: there's no such table). A column declared
    /// `INTEGER PRIMARY KEY` reads as the rowid, as SQLite has it.
    pub fn table(&self, name: &str) -> R<Option<Table>> {
        let tables = self.tables()?;
        let Some((root, sql)) = tables
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
        else {
            return Ok(None);
        };
        let (columns, key) = columns_of(&sql);
        let mut rows = Vec::new();
        for (rowid, mut r) in self.rows(root)? {
            // (rows written before a column was added are short of it)
            r.resize(columns.len().max(r.len()), Value::Null);
            if let Some(k) = key
                && let Some(v @ Value::Null) = r.get_mut(k)
            {
                *v = Value::Int(rowid);
            }
            rows.push(r);
        }
        Ok(Some(Table { columns, rows }))
    }
}

/// A CREATE TABLE statement's column names, and which (if any) is the rowid's alias.
fn columns_of(sql: &str) -> (Vec<String>, Option<usize>) {
    let (Some(a), Some(b)) = (sql.find('('), sql.rfind(')')) else {
        return (Vec::new(), None);
    };
    let inner = &sql[a + 1..b.max(a + 1)];
    let mut parts = Vec::new();
    let (mut depth, mut start, mut quote) = (0i32, 0usize, None::<char>);
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, '[') => quote = Some(']'),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    let mut cols = Vec::new();
    let mut key = None;
    for p in parts {
        let p = p.trim();
        let upper = p.to_ascii_uppercase();
        if ["PRIMARY", "UNIQUE", "CHECK", "FOREIGN", "CONSTRAINT"]
            .iter()
            .any(|k| upper.starts_with(k))
        {
            continue;
        }
        let name = if let Some(q) = p.chars().next().filter(|c| "\"'`[".contains(*c)) {
            let close = if q == '[' { ']' } else { q };
            p[1..].split(close).next().unwrap_or_default().to_string()
        } else {
            p.split_whitespace().next().unwrap_or_default().to_string()
        };
        if name.is_empty() {
            continue;
        }
        let rest: Vec<&str> = upper.split_whitespace().skip(1).collect();
        if rest.first() == Some(&"INTEGER") && upper.contains("PRIMARY KEY") {
            key = Some(cols.len());
        }
        cols.push(name);
    }
    (cols, key)
}

fn be16(b: &[u8], at: usize) -> R<u16> {
    b.get(at..at + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
        .ok_or_else(|| "an SQLite page ends early".into())
}

fn be32(b: &[u8], at: usize) -> R<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "an SQLite page ends early".into())
}

/// SQLite's varint: 1–9 bytes, big end first; its value and length.
fn varint(b: &[u8], at: usize) -> R<(u64, usize)> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let c = *b.get(at + i).ok_or("an SQLite number ends early")?;
        if i == 8 {
            return Ok(((v << 8) | c as u64, 9));
        }
        v = (v << 7) | (c & 0x7f) as u64;
        if c & 0x80 == 0 {
            return Ok((v, i + 1));
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_read_from_a_create_statement() {
        let (c, k) = columns_of(
            "CREATE TABLE Layer(_PW_ID INTEGER PRIMARY KEY AUTOINCREMENT, \"Main Id\" INTEGER, \
             [Name] TEXT DEFAULT 'a,b', Blob BLOB, UNIQUE(Name))",
        );
        assert_eq!(c, ["_PW_ID", "Main Id", "Name", "Blob"]);
        assert_eq!(k, Some(0));
    }

    #[test]
    fn varints_read_as_sqlite_writes_them() {
        assert_eq!(varint(&[0x05], 0).unwrap(), (5, 1));
        assert_eq!(varint(&[0x81, 0x00], 0).unwrap(), (128, 2));
        assert_eq!(varint(&[0xff; 9], 0).unwrap(), (u64::MAX, 9));
        assert!(varint(&[0x81], 0).is_err());
    }

    #[test]
    fn a_value_longer_than_the_file_is_refused_not_allocated() {
        // one leaf page (the schema table) whose only cell says its value is 2^63 bytes
        let mut d = vec![0u8; 1024];
        d[..16].copy_from_slice(b"SQLite format 3\0");
        d[16..18].copy_from_slice(&1024u16.to_be_bytes());
        d[100] = 0x0d;
        d[103..105].copy_from_slice(&1u16.to_be_bytes());
        d[108..110].copy_from_slice(&200u16.to_be_bytes());
        d[200..209].copy_from_slice(&[0xc0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00]);
        d[209] = 1;
        let db = Db::open(&d).unwrap();
        assert!(db.tables().is_err());
    }

    #[test]
    fn a_non_database_is_refused() {
        assert!(Db::open(b"hello").is_err());
        assert!(Db::open(&[0u8; 200]).is_err());
    }
}
