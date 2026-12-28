//! Bytes inside the journal, as Swift's `Data` writes them: base64 with its padding.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = (0..3).fold(0_u32, |group, at| {
            group << 8 | u32::from(chunk.get(at).copied().unwrap_or(0))
        });
        for at in 0..4 {
            // A byte alone gives two letters; two bytes, three.
            out.push(if at <= chunk.len() {
                char::from(ALPHABET[(group >> (18 - 6 * at)) as usize & 63])
            } else {
                '='
            });
        }
    }
    out
}

/// `None` unless it is exactly what [`encode`] writes.
pub(super) fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (groups, rest) = text.as_bytes().as_chunks::<4>();
    if !rest.is_empty() {
        return None;
    }
    for group in groups {
        let letters = group.iter().take_while(|byte| **byte != b'=').count();
        let mut bits = 0_u32;
        for byte in &group[..letters] {
            let value = ALPHABET.iter().position(|letter| letter == byte)?;
            bits = bits << 6 | value as u32;
        }
        bits <<= 6 * (4 - letters);
        let bytes = bits.to_be_bytes();
        out.extend(bytes.get(1..letters.max(1))?);
    }
    (encode(&out) == text).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_usual_one() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("ñ?>", "w7E/Pg=="),
        ] {
            assert_eq!(encode(bytes.as_bytes()), text);
            assert_eq!(decode(text).as_deref(), Some(bytes.as_bytes()));
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)), Some(all));
    }

    #[test]
    fn anything_else_is_nothing() {
        for wrong in [
            "Zg", "Zg=", "Z===", "====", "Zg==Zg==", "Zh==", "Zm9v\n", "Zm-v",
        ] {
            assert_eq!(decode(wrong), None, "{wrong}");
        }
    }
}
