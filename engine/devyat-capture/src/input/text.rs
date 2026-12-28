//! Text from keys, where Windows leaves part of the work: accents typed with a dead key, and characters that
//! arrive in two halves.
//!
//! The hook asks for each key's text without touching the system's dead keys, so the app in front still gets its
//! accents. The price is composing them here.

/// What a key types by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Typed {
    Nothing,
    /// An accent that waits for its letter.
    Dead(char),
    Text(String),
}

/// Each accent as the layouts give it, with pairs of letter and result.
const ACCENTS: [(&str, &str); 9] = [
    (
        "´\u{301}'",
        "aáeéiíoóuúyýcćnńsśzźlĺrŕAÁEÉIÍOÓUÚYÝCĆNŃSŚZŹLĹRŔ",
    ),
    ("`\u{300}", "aàeèiìoòuùnǹAÀEÈIÌOÒUÙNǸ"),
    (
        "^\u{302}",
        "aâeêiîoôuûcĉgĝhĥjĵsŝwŵyŷAÂEÊIÎOÔUÛCĈGĜHĤJĴSŜWŴYŶ",
    ),
    ("¨\u{308}\"", "aäeëiïoöuüyÿAÄEËIÏOÖUÜYŸ"),
    ("~\u{303}", "aãnñoõiĩuũAÃNÑOÕIĨUŨ"),
    ("°˚\u{30A}", "aåuůAÅUŮ"),
    ("¸\u{327}", "cçsşgģtţCÇSŞGĢTŢ"),
    ("ˇ\u{30C}", "cčsšzžrřnňeědďtťCČSŠZŽRŘNŇEĚDĎTŤ"),
    ("˛\u{328}", "aąeęiįuųAĄEĘIĮUŲ"),
];

fn compose(accent: char, letter: char) -> Option<char> {
    let (_, pairs) = ACCENTS.iter().find(|(names, _)| names.contains(accent))?;
    let mut pairs = pairs.chars();
    while let (Some(plain), Some(composed)) = (pairs.next(), pairs.next()) {
        if plain == letter {
            return Some(composed);
        }
    }
    None
}

/// Text being typed, one key after another.
#[derive(Debug, Default)]
pub(super) struct Composer {
    accent: Option<char>,
    /// The first half of a character sent as `VK_PACKET`.
    half: Option<u16>,
}

impl Composer {
    /// The text of a key once the one before is counted. An accent alone gives nothing yet.
    pub fn next(&mut self, typed: Typed) -> Option<String> {
        self.half = None;
        match typed {
            Typed::Nothing => None,
            // Two accents in a row are written as they are.
            Typed::Dead(accent) => match self.accent.take() {
                Some(before) => Some([before, accent].iter().collect()),
                None => {
                    self.accent = Some(accent);
                    None
                }
            },
            Typed::Text(text) => {
                let Some(accent) = self.accent.take() else {
                    return Some(text);
                };
                let mut letters = text.chars();
                match (letters.next(), letters.next()) {
                    (Some(' '), None) => Some(accent.to_string()),
                    (Some(letter), None) => Some(
                        compose(accent, letter)
                            .map_or_else(|| format!("{accent}{letter}"), String::from),
                    ),
                    _ => Some(format!("{accent}{text}")),
                }
            }
        }
    }

    /// A unit of UTF-16 from a program that types for the person: an emoji panel, dictation, a text expander.
    pub fn packet(&mut self, unit: u16) -> Option<String> {
        self.accent = None;
        let units = match self.half.take() {
            Some(first) => vec![first, unit],
            None => vec![unit],
        };
        match String::from_utf16(&units) {
            Ok(text) => Some(text).filter(|text| !text.contains(char::is_control)),
            Err(_) => {
                self.half = (0xD800..0xDC00).contains(&unit).then_some(unit);
                None
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Typed {
        Typed::Text(text.to_owned())
    }

    #[test]
    fn an_accent_joins_its_letter() {
        for (accent, letter, expected) in [
            ('´', "a", "á"),
            ('´', "E", "É"),
            ('¨', "u", "ü"),
            ('~', "n", "ñ"),
            ('^', "o", "ô"),
            ('´', " ", "´"),
            ('´', "q", "´q"),
        ] {
            let mut composer = Composer::default();
            assert_eq!(composer.next(Typed::Dead(accent)), None);
            assert_eq!(composer.next(text(letter)).as_deref(), Some(expected));
            assert_eq!(composer.next(text("a")).as_deref(), Some("a"));
        }
    }

    #[test]
    fn two_accents_are_written_and_forgetting_drops_one() {
        let mut composer = Composer::default();
        composer.next(Typed::Dead('´'));
        assert_eq!(composer.next(Typed::Dead('´')).as_deref(), Some("´´"));
        composer.next(Typed::Dead('´'));
        composer.clear();
        assert_eq!(composer.next(text("a")).as_deref(), Some("a"));
    }

    #[test]
    fn every_accent_has_whole_pairs() {
        for (names, pairs) in ACCENTS {
            assert!(pairs.chars().count().is_multiple_of(2), "{names}");
        }
    }

    #[test]
    fn a_character_in_two_halves_is_one() {
        let mut composer = Composer::default();
        let halves: Vec<u16> = "👍".encode_utf16().collect();
        assert_eq!(composer.packet(halves[0]), None);
        assert_eq!(composer.packet(halves[1]).as_deref(), Some("👍"));
        assert_eq!(composer.packet(0xF1).as_deref(), Some("ñ"));
        // A second half alone is nothing.
        assert_eq!(composer.packet(halves[1]), None);
        assert_eq!(composer.packet(0x0D), None);
    }
}
