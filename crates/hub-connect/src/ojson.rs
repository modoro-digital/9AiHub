//! Minimal order-preserving JSON value.
//!
//! `serde_json::Value` sorts object keys unless the workspace-wide
//! `preserve_order` feature is on, which would reorder a user's settings file
//! on every write. This tiny type keeps keys in file order without touching
//! workspace features.

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    /// Look up `key` in an object. On an array, `key` may be a selector
    /// `[field=value]` (see [`selector`]) that matches the first object
    /// element whose string `field` equals `value`.
    pub fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            J::Arr(a) => {
                let (f, v) = selector(key)?;
                a.iter().find(|e| e.matches(f, v))
            }
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut J> {
        match self {
            J::Obj(m) => m.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            J::Arr(a) => {
                let (f, v) = selector(key)?;
                a.iter_mut().find(|e| e.matches(f, v))
            }
            _ => None,
        }
    }

    /// Insert or replace (in place, keeping position). On an array with a
    /// selector key, replaces the matching element or appends. Returns false
    /// if `self` is neither (or the key is not a selector for an array).
    pub fn insert(&mut self, key: &str, value: J) -> bool {
        match self {
            J::Obj(m) => {
                if let Some(slot) = m.iter_mut().find(|(k, _)| k == key) {
                    slot.1 = value;
                } else {
                    m.push((key.to_string(), value));
                }
                true
            }
            J::Arr(a) => {
                let Some((f, v)) = selector(key) else {
                    return false;
                };
                match a.iter_mut().find(|e| e.matches(f, v)) {
                    Some(slot) => *slot = value,
                    None => a.push(value),
                }
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<J> {
        match self {
            J::Obj(m) => {
                let idx = m.iter().position(|(k, _)| k == key)?;
                Some(m.remove(idx).1)
            }
            J::Arr(a) => {
                let (f, v) = selector(key)?;
                let idx = a.iter().position(|e| e.matches(f, v))?;
                Some(a.remove(idx))
            }
            _ => None,
        }
    }

    fn matches(&self, field: &str, value: &str) -> bool {
        self.get(field).and_then(J::as_str) == Some(value)
    }

    pub fn is_arr(&self) -> bool {
        matches!(self, J::Arr(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_obj(&self) -> bool {
        matches!(self, J::Obj(_))
    }
}

/// Parse an array-element selector `[field=value]`.
pub fn selector(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix('[')?.strip_suffix(']')?.split_once('=')
}

/// Build a selector key for [`J::get`] and friends.
pub fn select(field: &str, value: &str) -> String {
    format!("[{field}={value}]")
}

impl From<&serde_json::Value> for J {
    fn from(v: &serde_json::Value) -> Self {
        match v {
            serde_json::Value::Null => J::Null,
            serde_json::Value::Bool(b) => J::Bool(*b),
            serde_json::Value::Number(n) => J::Num(n.clone()),
            serde_json::Value::String(s) => J::Str(s.clone()),
            serde_json::Value::Array(a) => J::Arr(a.iter().map(J::from).collect()),
            serde_json::Value::Object(o) => {
                J::Obj(o.iter().map(|(k, v)| (k.clone(), J::from(v))).collect())
            }
        }
    }
}

impl Serialize for J {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            J::Null => s.serialize_unit(),
            J::Bool(b) => s.serialize_bool(*b),
            J::Num(n) => n.serialize(s),
            J::Str(v) => s.serialize_str(v),
            J::Arr(a) => {
                let mut seq = s.serialize_seq(Some(a.len()))?;
                for v in a {
                    seq.serialize_element(v)?;
                }
                seq.end()
            }
            J::Obj(m) => {
                let mut map = s.serialize_map(Some(m.len()))?;
                for (k, v) in m {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

struct JVisitor;

impl<'de> Visitor<'de> for JVisitor {
    type Value = J;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_none<E: de::Error>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<J, D::Error> {
        J::deserialize(d)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<J, E> {
        Ok(J::Bool(v))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<J, E> {
        Ok(J::Num(v.into()))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<J, E> {
        Ok(J::Num(v.into()))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<J, E> {
        serde_json::Number::from_f64(v)
            .map(J::Num)
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<J, E> {
        Ok(J::Str(v.to_string()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<J, E> {
        Ok(J::Str(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<J, A::Error> {
        let mut out = Vec::new();
        while let Some(v) = seq.next_element::<J>()? {
            out.push(v);
        }
        Ok(J::Arr(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<J, A::Error> {
        let mut obj = J::Obj(Vec::new());
        while let Some((k, v)) = map.next_entry::<String, J>()? {
            obj.insert(&k, v);
        }
        Ok(obj)
    }
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<J, D::Error> {
        d.deserialize_any(JVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_key_order() {
        let text = r#"{"zeta":1,"alpha":{"y":true,"b":[1,2.5,"x",null]}}"#;
        let j: J = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&j).unwrap(), text);
    }

    #[test]
    fn array_selectors() {
        let mut j: J = serde_json::from_str(r#"[{"id":"a","v":1},{"id":"b","v":2}]"#).unwrap();
        assert_eq!(
            j.get("[id=b]").and_then(|e| e.get("v")),
            Some(&J::Num(2.into()))
        );
        assert!(j.get("id").is_none());
        assert!(j.insert("[id=c]", serde_json::from_str(r#"{"id":"c"}"#).unwrap()));
        assert!(j.insert(
            "[id=a]",
            serde_json::from_str(r#"{"id":"a","v":9}"#).unwrap()
        ));
        assert!(j.remove("[id=b]").is_some());
        assert_eq!(
            serde_json::to_string(&j).unwrap(),
            r#"[{"id":"a","v":9},{"id":"c"}]"#
        );
        assert!(!j.insert("plain", J::Null));
    }
}
