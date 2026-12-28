//! Text counted and cut by what a person sees as characters, close to Swift's `Character`.

/// Byte offsets where each visible character starts. `\r\n` is one, and so are a letter with its combining
/// marks, an emoji with its modifiers or joined to others, and a flag. Scripts with other joining rules count
/// by code point, where Swift may count fewer.
pub(crate) fn starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let mut previous: Option<char> = None;
    let mut flags = 0_u32;
    text.char_indices().filter_map(move |(index, current)| {
        let joins = match previous {
            None => false,
            Some(before) if before.is_control() => before == '\r' && current == '\n',
            Some('\u{200D}') if current >= '\u{2190}' => true,
            Some(_) => extends(current) || (is_flag(current) && flags % 2 == 1),
        };
        flags = if is_flag(current) { flags + 1 } else { 0 };
        previous = Some(current);
        (!joins).then_some(index)
    })
}

pub(crate) fn count(text: &str) -> usize {
    starts(text).count()
}

/// Removes the last visible character, as ⌫ does.
pub(crate) fn remove_last(text: &mut String) {
    let last = starts(text).last();
    if let Some(start) = last {
        text.truncate(start);
    }
}

fn is_flag(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn extends(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{200C}'..='\u{200D}' | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}'
        | '\u{FE20}'..='\u{FE2F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_are_what_a_person_sees() {
        for (text, expected) in [
            ("", 0),
            ("niño", 4),
            ("nin\u{0303}o", 4),
            ("a\r\nb", 3),
            ("👍🏽", 1),
            ("👩\u{200D}💻!", 2),
            ("🇲🇽🇪🇸", 2),
        ] {
            assert_eq!(count(text), expected, "{text:?}");
        }
        let mut text = String::from("hola👍🏽");
        remove_last(&mut text);
        assert_eq!(text, "hola");
        remove_last(&mut String::new());
    }
}
