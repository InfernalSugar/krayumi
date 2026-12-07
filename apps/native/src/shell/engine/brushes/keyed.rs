// Ported from ProCraft (github.com/bearcraft-studios/procraft, crates/engine/src/keyed.rs):
// Copyright (c) 2026 ArtCraft Team and the ProCraft contributors, MIT OR Apache-2.0.
// Reading only (its builder is left out).

#![allow(dead_code)] // (ported whole: not every reader is used yet)

//! Keyed archives: an object graph kept in a binary property list (`$objects`, `$top`). Reading
//! follows references and unwraps the common containers; writing builds the object list.

use super::plist::{self, Value};

/// A keyed archive read from a property list.
pub struct Archive {
    objects: Vec<Value>,
    root: u64,
}

/// A dictionary's value: an object, or a plain value (a string, a number).
#[derive(Clone, Copy)]
pub enum Entry<'a> {
    Object(Object<'a>),
    Value(&'a Value),
}

impl<'a> Entry<'a> {
    pub fn object(self) -> Option<Object<'a>> {
        match self {
            Entry::Object(o) => Some(o),
            Entry::Value(_) => None,
        }
    }

    pub fn real(self) -> Option<f64> {
        match self {
            Entry::Value(v) => v.as_real(),
            Entry::Object(_) => None,
        }
    }

    pub fn int(self) -> Option<i64> {
        match self {
            Entry::Value(v) => v.as_int().or_else(|| v.as_bool().map(i64::from)),
            Entry::Object(_) => None,
        }
    }

    /// A string: plain, or an `NSString` object.
    pub fn string(self) -> Option<String> {
        match self {
            Entry::Value(v) => v.as_str().map(str::to_owned),
            Entry::Object(o) => o.fields.get("NS.string")?.as_str().map(str::to_owned),
        }
    }
}

/// An object of an archive: its fields, and its class's name.
#[derive(Clone, Copy)]
pub struct Object<'a> {
    archive: &'a Archive,
    fields: &'a Value,
}

impl Archive {
    /// The archive in `bytes`, if it is one.
    pub fn read(bytes: &[u8]) -> Option<Archive> {
        let top = plist::read(bytes)?;
        let objects = match top.get("$objects")? {
            Value::Array(a) => a.clone(),
            _ => return None,
        };
        let root = top.get("$top")?.get("root")?.as_uid()?;
        Some(Archive { objects, root })
    }

    /// The archive's root object.
    pub fn root(&self) -> Option<Object<'_>> {
        self.object(self.root)
    }

    fn object(&self, uid: u64) -> Option<Object<'_>> {
        let fields = self.objects.get(usize::try_from(uid).ok()?)?;
        match fields {
            Value::Dict(_) => Some(Object {
                archive: self,
                fields,
            }),
            _ => None,
        }
    }

    /// The value at `uid`, references followed (`$null` reads as none).
    fn value(&self, uid: u64) -> Option<&Value> {
        match self.objects.get(usize::try_from(uid).ok()?)? {
            Value::String(s) if s == "$null" => None,
            v => Some(v),
        }
    }
}

impl<'a> Object<'a> {
    /// The class the object was archived as.
    pub fn class(&self) -> Option<&'a str> {
        let uid = self.fields.get("$class")?.as_uid()?;
        self.archive.object(uid)?.fields.get("$classname")?.as_str()
    }

    /// The raw value of `key`, a reference followed once.
    pub fn raw(&self, key: &str) -> Option<&'a Value> {
        match self.fields.get(key)? {
            Value::Uid(u) => self.archive.value(*u),
            v => Some(v),
        }
    }

    /// The object `key` refers to.
    pub fn object(&self, key: &str) -> Option<Object<'a>> {
        self.archive.object(self.fields.get(key)?.as_uid()?)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.raw(key)?.as_int()
    }

    pub fn real(&self, key: &str) -> Option<f64> {
        self.raw(key)?.as_real()
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        self.raw(key)?.as_bool()
    }

    pub fn data(&self, key: &str) -> Option<&'a [u8]> {
        match self.raw(key)? {
            Value::Data(d) => Some(d),
            // data kept as an object (NSMutableData)
            Value::Dict(_) => self.object(key)?.fields.get("NS.data")?.as_data(),
            _ => None,
        }
    }

    /// A string: inline, or an `NSString` object.
    pub fn string(&self, key: &str) -> Option<String> {
        match self.raw(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Dict(_) => self
                .object(key)?
                .fields
                .get("NS.string")?
                .as_str()
                .map(str::to_owned),
            _ => None,
        }
    }

    /// The values of an array (`NS.objects`) that `key` refers to, references followed once:
    /// strings and numbers kept inline.
    pub fn values(&self, key: &str) -> Vec<&'a Value> {
        let Some(list) = self
            .object(key)
            .and_then(|o| o.fields.get("NS.objects")?.as_array())
        else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|v| match v {
                Value::Uid(u) => self.archive.value(*u),
                v => Some(v),
            })
            .collect()
    }

    /// The value at `key` of this dictionary (`NS.keys` and `NS.objects`), references followed
    /// once.
    pub fn entry(&self, key: &str) -> Option<Entry<'a>> {
        let follow = |v: &'a Value| match v {
            Value::Uid(u) => self.archive.value(*u),
            v => Some(v),
        };
        let keys = self.fields.get("NS.keys")?.as_array()?;
        let at = keys
            .iter()
            .position(|k| follow(k).and_then(Value::as_str) == Some(key))?;
        let value = self.fields.get("NS.objects")?.as_array()?.get(at)?;
        match value.as_uid().and_then(|u| self.archive.object(u)) {
            Some(o) => Some(Entry::Object(o)),
            None => follow(value).map(Entry::Value),
        }
    }

    /// The objects of an array (`NS.objects`) that `key` refers to.
    pub fn array(&self, key: &str) -> Vec<Object<'a>> {
        let Some(list) = self
            .object(key)
            .and_then(|o| o.fields.get("NS.objects")?.as_array())
        else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|v| self.archive.object(v.as_uid()?))
            .collect()
    }
}
