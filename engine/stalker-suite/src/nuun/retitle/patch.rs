//! Changes only the project of a manifest. What Stalker does not know, how each number is written and every other
//! byte stay as they are, which reading and writing it again would not do.

use serde_json::{Map, Value};
use stalker_session::{Error, Result, SessionProject, code};
use std::collections::HashSet;
use std::ops::Range;

/// The bytes of `manifest` with this project at its top level. A key that is twice is an error.
pub(super) fn with_project(manifest: &[u8], project: &SessionProject) -> Result<Vec<u8>> {
    // Whole and an object, before looking for its parts.
    serde_json::from_slice::<Map<String, Value>>(manifest)
        .map_err(|error| invalid(&format!("El manifest no se pudo leer: {error}.")))?;
    let project = serde_json::to_value(project)
        .map(|project| nu9ve_json::canonical(&project))
        .map_err(|error| invalid(&format!("El proyecto no se pudo escribir: {error}.")))?;

    let start = skip(manifest, 0) + 1;
    let mut keys = HashSet::new();
    let mut current: Option<Range<usize>> = None;
    let mut at = skip(manifest, start);
    while manifest.get(at) == Some(&b'"') {
        let key_end = string_end(manifest, at)?;
        let key: String = serde_json::from_slice(&manifest[at..key_end])
            .map_err(|_| invalid("El manifest tiene una clave que no se entiende."))?;
        let colon = skip(manifest, key_end);
        let value = skip(manifest, colon + 1);
        let end = value_end(manifest, value)?;
        if key == "project" {
            current = Some(value..end);
        }
        if let Some(twice) = keys.replace(key) {
            return Err(invalid(&format!(
                "El manifest tiene dos veces la clave «{twice}»."
            )));
        }
        at = skip(manifest, end);
        if manifest.get(at) == Some(&b',') {
            at = skip(manifest, at + 1);
        }
    }
    let mut out = Vec::with_capacity(manifest.len() + project.len() + 16);
    match current {
        Some(range) => {
            out.extend_from_slice(&manifest[..range.start]);
            out.extend(project);
            out.extend_from_slice(&manifest[range.end..]);
        }
        None => {
            out.extend_from_slice(&manifest[..start]);
            out.extend(br#""project":"#);
            out.extend(project);
            if !keys.is_empty() {
                out.push(b',');
            }
            out.extend_from_slice(&manifest[start..]);
        }
    }
    Ok(out)
}

fn invalid(message: &str) -> Error {
    Error::new(code::INVALID_MANIFEST, message)
}

fn cut() -> Error {
    invalid("El manifest está cortado.")
}

fn skip(bytes: &[u8], from: usize) -> usize {
    let blank = bytes
        .iter()
        .skip(from)
        .take_while(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        .count();
    from + blank
}

/// After the closing quote of the string that starts at `from`.
fn string_end(bytes: &[u8], from: usize) -> Result<usize> {
    let mut at = from + 1;
    loop {
        match bytes.get(at).ok_or_else(cut)? {
            b'"' => return Ok(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}

/// After the value that starts at `from`.
fn value_end(bytes: &[u8], from: usize) -> Result<usize> {
    match bytes.get(from).ok_or_else(cut)? {
        b'"' => string_end(bytes, from),
        b'{' | b'[' => {
            let mut depth = 0_usize;
            let mut at = from;
            loop {
                match bytes.get(at).ok_or_else(cut)? {
                    b'"' => {
                        at = string_end(bytes, at)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => depth -= 1,
                    _ => {}
                }
                at += 1;
                if depth == 0 {
                    return Ok(at);
                }
            }
        }
        _ => {
            let length = bytes[from..]
                .iter()
                .take_while(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}'))
                .count();
            Ok(from + length)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::project;
    use super::*;

    fn patched(text: &str) -> Result<String> {
        with_project(text.as_bytes(), &project("nuevo", "mx"))
            .map(|bytes| String::from_utf8(bytes).unwrap())
    }

    const PROJECT: &str = r#"{"country":"mx","name":"nuevo","version":1}"#;

    #[test]
    fn every_other_byte_stays() {
        let unknown =
            r#"  "future": [18446744073709551615, 1.234567890123456789, {"q": "a}b\"]"}]  "#;
        assert_eq!(
            patched(&format!(
                "{{\n{unknown}, \"project\" : {{\"name\":\"viejo\"}}\n}}\n"
            ))
            .unwrap(),
            format!("{{\n{unknown}, \"project\" : {PROJECT}\n}}\n")
        );
        assert_eq!(
            patched(r#"{"a":{"project":1},"project":null,"b":true}"#).unwrap(),
            format!(r#"{{"a":{{"project":1}},"project":{PROJECT},"b":true}}"#)
        );
    }

    #[test]
    fn a_manifest_without_project_gets_it() {
        assert_eq!(
            patched(r#"{ "a":1}"#).unwrap(),
            format!(r#"{{"project":{PROJECT}, "a":1}}"#)
        );
        assert_eq!(
            patched("{}").unwrap(),
            format!(r#"{{"project":{PROJECT}}}"#)
        );
    }

    #[test]
    fn a_key_twice_or_a_broken_manifest_is_an_error() {
        for wrong in [
            r#"{"project":null,"project":null}"#,
            r#"{"a":1,"\u0061":2}"#,
            r#"{"a":1"#,
            "[]",
            "",
        ] {
            assert_eq!(
                patched(wrong).unwrap_err().code,
                code::INVALID_MANIFEST,
                "{wrong}"
            );
        }
    }
}
