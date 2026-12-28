//! JSON as Swift writes it, so a file of Stalker is the same on both systems, and decimals that survive reading
//! and writing. It is the only writer of these layouts: every crate of the engine uses this one.

use crate::{Error, Result, code};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use serde_json::ser::Formatter;
use serde_json::value::RawValue;
use std::io;

/// A decimal of the manifest. It is read from its own text, because `serde_json` may round the last digit
/// unless a feature changes every crate of the build (nu9ve-json-v1 §8). Writing one that is not finite is an
/// error, as in Swift, instead of a silent `null`.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Real(pub f64);

impl From<f64> for Real {
    fn from(value: f64) -> Self {
        Self(value)
    }
}

impl Serialize for Real {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if !self.0.is_finite() {
            return Err(serde::ser::Error::custom("número no finito"));
        }
        serializer.serialize_f64(self.0)
    }
}

impl<'de> Deserialize<'de> for Real {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        match raw.get().parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Self(value)),
            _ => Err(serde::de::Error::custom("se esperaba un número")),
        }
    }
}

/// [`pretty`] of what the library and the manifest keep.
pub(crate) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let value = serde_json::to_value(value).map_err(|error| {
        Error::new(
            code::INVALID_MANIFEST,
            format!("No se pudo escribir el JSON: {error}."),
        )
    })?;
    Ok(pretty(&value))
}

/// `AtomicJSON.encode`, a `JSONEncoder` with `.prettyPrinted`, `.sortedKeys` and `.withoutEscapingSlashes`: two
/// spaces, `"key" : value`, an empty container as its brackets around a blank line, and whole decimals without
/// `.0`.
pub fn pretty(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut out, value, 0);
    out
}

/// One line of an NDJSON file with its keys sorted, and its `\n`. Its decimals are the core's: a whole one keeps
/// its `.0`.
pub fn line(value: &Value) -> Vec<u8> {
    let mut line = nu9ve_json::canonical(value);
    line.push(b'\n');
    line
}

/// One line of an NDJSON file with its keys in the order of the struct and Swift's decimals, and its `\n`.
pub fn struct_line<T: Serialize>(value: &T) -> serde_json::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(192);
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, SwiftNumbers);
    value.serialize(&mut serializer)?;
    out.push(b'\n');
    Ok(out)
}

struct SwiftNumbers;

impl Formatter for SwiftNumbers {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(decimal(value).as_bytes())
    }
}

fn decimal(value: f64) -> String {
    let mut text = nu9ve_json::python_float_repr(value);
    if text.ends_with(".0") {
        text.truncate(text.len() - 2);
    }
    text
}

fn write(out: &mut Vec<u8>, value: &Value, depth: usize) {
    match value {
        Value::Array(items) => container(out, b"[]", depth, items, |out, item| {
            write(out, item, depth + 1);
        }),
        Value::Object(map) => {
            // Sorted here too: another crate of the build may turn on `preserve_order`.
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_unstable_by_key(|(key, _)| *key);
            container(out, b"{}", depth, &entries, |out, (key, item)| {
                out.extend(nu9ve_json::canonical(&Value::from(key.as_str())));
                out.extend(b" : ");
                write(out, item, depth + 1);
            });
        }
        Value::Number(number) if number.is_f64() => {
            out.extend(decimal(number.as_f64().unwrap_or_default()).as_bytes());
        }
        scalar => out.extend(nu9ve_json::canonical(scalar)),
    }
}

fn container<T>(
    out: &mut Vec<u8>,
    brackets: &[u8; 2],
    depth: usize,
    items: &[T],
    mut item: impl FnMut(&mut Vec<u8>, &T),
) {
    let line = |out: &mut Vec<u8>, depth: usize| {
        out.push(b'\n');
        out.resize(out.len() + depth * 2, b' ');
    };
    out.push(brackets[0]);
    if items.is_empty() {
        out.push(b'\n');
    }
    for (index, value) in items.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        line(out, depth + 1);
        item(out, value);
    }
    line(out, depth);
    out.push(brackets[1]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Predicted from Foundation's writer, not captured from it.
    #[test]
    fn pretty_layout() {
        let value = serde_json::json!({
            "b": [], "a": {"z": {}, "path": "a/b", "text": "ñ\n\"\u{1}"}, "n": [1, 24.0, -12.5, 1e-7],
        });
        let expected = "{\n  \"a\" : {\n    \"path\" : \"a/b\",\n    \"text\" : \"ñ\\n\\\"\\u0001\",\n    \
             \"z\" : {\n\n    }\n  },\n  \"b\" : [\n\n  ],\n  \"n\" : [\n    1,\n    24,\n    -12.5,\n    \
             1e-07\n  ]\n}";
        assert_eq!(
            String::from_utf8(encode(&value).unwrap()).unwrap(),
            expected
        );
    }

    #[test]
    fn each_kind_of_line_keeps_its_order_and_its_decimals() {
        #[derive(Serialize)]
        struct Event {
            t: i64,
            at: [Real; 2],
            dx: f64,
        }
        let event = Event {
            t: 5,
            at: [Real(24.0), Real(0.5)],
            dx: -0.0,
        };
        assert_eq!(
            struct_line(&event).unwrap(),
            b"{\"t\":5,\"at\":[24,0.5],\"dx\":-0}\n"
        );
        assert!(struct_line(&Real(f64::NAN)).is_err());
        let value = serde_json::json!({"b": 24.0, "a": [1, "a/b"]});
        assert_eq!(line(&value), b"{\"a\":[1,\"a/b\"],\"b\":24.0}\n");
    }

    #[test]
    fn decimals_are_exact_and_finite() {
        // A fixed xorshift over the range of the manifest's decibels, rates and points.
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..200_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = (state as f64 / u64::MAX as f64 - 0.5) * 10f64.powi((state % 9) as i32 - 3);
            let bytes = encode(&Real(value)).unwrap();
            assert_eq!(serde_json::from_slice::<Real>(&bytes).unwrap(), Real(value));
        }
        for bad in ["null", "true", "\"1\"", "[]", "1e999"] {
            assert!(serde_json::from_str::<Real>(bad).is_err(), "{bad}");
        }
        assert!(encode(&Real(f64::NAN)).is_err());
        assert!(encode(&Some(Real(f64::INFINITY))).is_err());
    }
}
