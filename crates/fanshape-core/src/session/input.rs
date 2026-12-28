//! Decode untrusted adapter input once. `Value` alone would silently retain
//! the last occurrence of a key before typed request validation can see it.
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

pub fn parse_json(input: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice::<Unique>(input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input))
        .map(|value| value.0)
}

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(JsonVisitor).map(Unique)
    }
}

struct JsonVisitor;
impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON with unique object keys")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut result = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if result.contains_key(&key) {
                return Err(A::Error::custom(format!(
                    "duplicate JSON key: {}",
                    key.chars().take(128).collect::<String>()
                )));
            }
            result.insert(key, map.next_value::<Unique>()?.0);
        }
        Ok(Value::Object(result))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut result = Vec::new();
        while let Some(Unique(item)) = seq.next_element()? {
            result.push(item);
        }
        Ok(Value::Array(result))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_decoded_duplicates_only_in_the_same_object() {
        let duplicate = br#"{"items":[{"a":1,"\u0061":2}]}"#;
        assert!(
            parse_json(duplicate)
                .unwrap_err()
                .to_string()
                .contains("duplicate JSON key: a")
        );
        let valid = br#"[{"a":-1},{"a":18446744073709551615},true,null,0.35,"text"]"#;
        assert_eq!(
            parse_json(valid).unwrap(),
            serde_json::from_slice::<Value>(valid).unwrap()
        );
    }
}
