//! The names a session carries on disk. The app was called Stalker until 0.5: what it recorded then keeps its name
//! (`.stalker`, `producer: "stalker"`, `stalker-events/1`…) and opens the same; what is written now says devyat.

use std::path::Path;

/// The producer of new sessions, first, and the earlier one.
pub const PRODUCERS: [&str; 2] = ["devyat", "stalker"];

pub fn is_producer(value: &str) -> bool {
    PRODUCERS.contains(&value)
}

/// Whether `name` is a session folder's, by its extension.
pub fn is_bundle(name: &Path) -> bool {
    name.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(is_producer)
}

/// Whether `value` is `<producer>-<contract>`, such as `library/1`.
pub fn is_schema(value: &str, contract: &str) -> bool {
    PRODUCERS.iter().any(|producer| {
        value
            .strip_prefix(producer)
            .and_then(|rest| rest.strip_prefix('-'))
            == Some(contract)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_names_are_read() {
        for name in PRODUCERS {
            assert!(is_bundle(Path::new(&format!("a[].{name}"))));
            assert!(is_schema(&format!("{name}-library/1"), "library/1"));
        }
        assert!(!is_bundle(Path::new("a.mov")) && !is_bundle(Path::new("stalker")));
        assert!(!is_schema("stalker-library/2", "library/1"));
        assert!(!is_schema("obs-library/1", "library/1"));
    }
}
