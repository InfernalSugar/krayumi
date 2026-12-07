// Ported from ProCraft (github.com/bearcraft-studios/procraft, crates/engine/src/plist.rs):
// Copyright (c) 2026 ArtCraft Team and the ProCraft contributors, MIT OR Apache-2.0.
// Reading only (its writer is left out).

#![allow(dead_code)] // (ported whole: not every reader is used yet)

//! Binary property lists (`bplist00`): reading them into [`Value`]s and writing them back. Enough
//! of the format for keyed archives: no 128-bit integers, sets or legacy types.

/// A property list value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    /// Seconds since 2001-01-01.
    Date(f64),
    Data(Vec<u8>),
    String(String),
    /// A reference to another object of a keyed archive.
    Uid(u64),
    Array(Vec<Value>),
    /// Keys in the order they were read (or are to be written).
    Dict(Vec<(String, Value)>),
}

impl Value {
    /// The value of `key`, if this is a dictionary that has it.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Real(r) if r.is_finite() => Some(*r as i64),
            Value::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    pub fn as_real(&self) -> Option<f64> {
        match self {
            Value::Real(r) => Some(*r),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int(i) => Some(*i != 0),
            _ => None,
        }
    }

    pub fn as_data(&self) -> Option<&[u8]> {
        match self {
            Value::Data(d) => Some(d),
            _ => None,
        }
    }

    pub fn as_uid(&self) -> Option<u64> {
        match self {
            Value::Uid(u) => Some(*u),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
}

/// Deepest nesting read: a list deeper than this is refused rather than followed.
const MAX_DEPTH: usize = 64;
/// Most objects a list may claim to hold.
const MAX_OBJECTS: u64 = 4_000_000;

/// Reads a binary property list; `None` if it isn't one or is damaged.
pub fn read(bytes: &[u8]) -> Option<Value> {
    if bytes.get(..8)? != b"bplist00" {
        return None;
    }
    let trailer = bytes.get(bytes.len().checked_sub(32)?..)?;
    let offset_size = usize::from(*trailer.get(6)?);
    let ref_size = usize::from(*trailer.get(7)?);
    let count = be(trailer.get(8..16)?)?;
    let top = be(trailer.get(16..24)?)?;
    let table = be(trailer.get(24..32)?)?;
    if !(1..=8).contains(&offset_size)
        || !(1..=8).contains(&ref_size)
        || count > MAX_OBJECTS
        || top >= count
    {
        return None;
    }
    let reader = Reader {
        bytes,
        offset_size,
        ref_size,
        count,
        table: usize::try_from(table).ok()?,
    };
    reader.object(top, 0)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    count: u64,
    table: usize,
}

impl Reader<'_> {
    fn offset_of(&self, object: u64) -> Option<usize> {
        if object >= self.count {
            return None;
        }
        let at = self.table.checked_add(
            usize::try_from(object)
                .ok()?
                .checked_mul(self.offset_size)?,
        )?;
        usize::try_from(be(self
            .bytes
            .get(at..at.checked_add(self.offset_size)?)?)?)
        .ok()
    }

    /// The length that follows a marker whose low nibble is `low`, and where the content starts.
    fn length(&self, at: usize, low: u8) -> Option<(usize, usize)> {
        if low != 0x0F {
            return Some((usize::from(low), at + 1));
        }
        let marker = *self.bytes.get(at + 1)?;
        if marker >> 4 != 0x1 {
            return None;
        }
        let size = 1usize << (marker & 0x0F);
        let len = usize::try_from(be(self.bytes.get(at + 2..at + 2 + size)?)?).ok()?;
        Some((len, at + 2 + size))
    }

    fn reference(&self, at: usize, i: usize) -> Option<u64> {
        let start = at.checked_add(i.checked_mul(self.ref_size)?)?;
        be(self.bytes.get(start..start.checked_add(self.ref_size)?)?)
    }

    fn object(&self, object: u64, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let at = self.offset_of(object)?;
        let marker = *self.bytes.get(at)?;
        let (kind, low) = (marker >> 4, marker & 0x0F);
        Some(match kind {
            0x0 => match low {
                0x8 => Value::Bool(false),
                0x9 => Value::Bool(true),
                _ => Value::Null,
            },
            0x1 => {
                let size = 1usize.checked_shl(u32::from(low))?;
                let raw = self.bytes.get(at + 1..at + 1 + size)?;
                // 8-byte integers are signed; shorter ones are unsigned
                let v = be(raw)?;
                Value::Int(if size == 8 {
                    v as i64
                } else {
                    i64::try_from(v).ok()?
                })
            }
            0x2 => match low {
                2 => Value::Real(f64::from(f32::from_be_bytes(
                    self.bytes.get(at + 1..at + 5)?.try_into().ok()?,
                ))),
                3 => Value::Real(f64::from_be_bytes(
                    self.bytes.get(at + 1..at + 9)?.try_into().ok()?,
                )),
                _ => return None,
            },
            0x3 => Value::Date(f64::from_be_bytes(
                self.bytes.get(at + 1..at + 9)?.try_into().ok()?,
            )),
            0x4 => {
                let (len, start) = self.length(at, low)?;
                Value::Data(self.bytes.get(start..start.checked_add(len)?)?.to_vec())
            }
            0x5 => {
                let (len, start) = self.length(at, low)?;
                let raw = self.bytes.get(start..start.checked_add(len)?)?;
                Value::String(raw.iter().map(|&b| char::from(b)).collect())
            }
            0x6 => {
                let (len, start) = self.length(at, low)?;
                let raw = self
                    .bytes
                    .get(start..start.checked_add(len.checked_mul(2)?)?)?;
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                Value::String(String::from_utf16_lossy(&units))
            }
            0x8 => Value::Uid(be(self.bytes.get(at + 1..at + 2 + usize::from(low))?)?),
            0xA => {
                let (len, start) = self.length(at, low)?;
                let mut items = Vec::with_capacity(len.min(4096));
                for i in 0..len {
                    items.push(self.object(self.reference(start, i)?, depth + 1)?);
                }
                Value::Array(items)
            }
            0xD => {
                let (len, start) = self.length(at, low)?;
                let values = start.checked_add(len.checked_mul(self.ref_size)?)?;
                let mut entries = Vec::with_capacity(len.min(4096));
                for i in 0..len {
                    let key = match self.object(self.reference(start, i)?, depth + 1)? {
                        Value::String(s) => s,
                        _ => return None,
                    };
                    entries.push((key, self.object(self.reference(values, i)?, depth + 1)?));
                }
                Value::Dict(entries)
            }
            _ => return None,
        })
    }
}

/// A big-endian unsigned integer of up to 8 bytes.
fn be(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    Some(bytes.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
}
