//! Whole decimals as Swift writes them, over the writer of `stalker-session`.

use serde_json::{Map, Value};

/// A number as Swift writes it: 1.0 is `1`.
pub(crate) fn number(value: f64) -> Value {
    // Every whole number below 2^53 is exact in both types.
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// One line of an NDJSON file, with its `\n`. Decimals inside must come from [`number`].
pub(crate) fn line(object: Map<String, Value>) -> Vec<u8> {
    stalker_session::json::line(&Value::Object(object))
}
