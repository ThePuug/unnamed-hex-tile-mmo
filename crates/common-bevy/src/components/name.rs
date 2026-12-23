//! What a character is called.

use std::{fmt, ops::RangeInclusive};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// The most letters a name has, and the fewest.
pub const LETTERS: RangeInclusive<usize> = 2..=16;
/// Room for the most letters, none of them over two bytes long.
const BYTES: usize = 2 * *LETTERS.end();

/// A character's name: letters of one alphabet, the first a capital and no
/// other. No two characters have names that read alike
/// ([`CharacterName::alike`]), which whoever keeps them sees to. One that
/// came over the wire is a name: what is none does not read.
#[derive(Clone, Component, Copy, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct CharacterName([u8; BYTES]);

/// The alphabets a name may be of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Alphabet {
    Latin,
    Cyrillic,
}

impl Alphabet {
    /// The alphabet `letter` is of, or none where no name may have it.
    pub fn of(letter: char) -> Option<Self> {
        match letter {
            'a'..='z' | 'A'..='Z' => Some(Alphabet::Latin),
            // The letters of the languages written in it now, with no marks
            // that stand apart from their letter
            '\u{0400}'..='\u{045F}' | '\u{0490}' | '\u{0491}' => Some(Alphabet::Cyrillic),
            _ => None,
        }
    }
}

/// Why what was typed is no name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unfit {
    /// It has too few letters or too many.
    Length,
    /// It has what is no letter, or letters of two alphabets.
    Letters,
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Unfit::Length => write!(f, "a name has {} to {} letters", LETTERS.start(), LETTERS.end()),
            Unfit::Letters => write!(f, "a name has letters of one alphabet and nothing else"),
        }
    }
}

/// `typed` in the case names are in, whether or not it is one: a capital
/// first and no other.
pub fn cased(typed: &str) -> String {
    let mut letters = typed.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters.flat_map(char::to_lowercase)).collect()
}

impl CharacterName {
    /// The name `typed` is, in the case names are in.
    pub fn new(typed: &str) -> Result<Self, Unfit> {
        let mut alphabets = typed.chars().map(Alphabet::of);
        let first = alphabets.next().ok_or(Unfit::Length)?;
        if first.is_none() || alphabets.any(|alphabet| alphabet != first) {
            return Err(Unfit::Letters);
        }
        if !LETTERS.contains(&typed.chars().count()) {
            return Err(Unfit::Length);
        }
        let mut bytes = [0; BYTES];
        let cased = cased(typed);
        bytes[..cased.len()].copy_from_slice(cased.as_bytes());
        Ok(Self(bytes))
    }

    pub fn as_str(&self) -> &str {
        let length = self.0.iter().position(|&byte| byte == 0).unwrap_or(BYTES);
        std::str::from_utf8(&self.0[..length]).expect("a name is made of letters")
    }

    /// The same for every name that reads like this one, in either
    /// alphabet: Cyrillic's letters that look like Latin's count as those.
    pub fn alike(&self) -> String {
        self.as_str().chars().flat_map(char::to_uppercase).map(|letter| match letter {
            'А' => 'A',
            'В' => 'B',
            'Е' | 'Ё' | 'Ѐ' => 'E',
            'К' | 'Ќ' => 'K',
            'М' => 'M',
            'Н' => 'H',
            'О' => 'O',
            'Р' => 'P',
            'С' => 'C',
            'Т' => 'T',
            'У' | 'Ў' => 'Y',
            'Х' => 'X',
            'І' | 'Ї' => 'I',
            'Ј' => 'J',
            'Ѕ' => 'S',
            letter => letter,
        }).collect()
    }
}

impl fmt::Display for CharacterName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for CharacterName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl TryFrom<String> for CharacterName {
    type Error = Unfit;

    fn try_from(name: String) -> Result<Self, Unfit> {
        Self::new(&name)
    }
}

impl From<CharacterName> for String {
    fn from(name: CharacterName) -> String {
        name.as_str().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(typed: &str) -> CharacterName {
        CharacterName::new(typed).unwrap()
    }

    #[test]
    fn a_name_is_letters_of_one_alphabet_in_one_case() {
        for (typed, called) in [("reed", "Reed"), ("REED", "Reed"), ("рийд", "Рийд"), ("ЇЖАК", "Їжак"), ("ab", "Ab"), ("Abcdefghijklmnop", "Abcdefghijklmnop"), ("щщщщщщщщщщщщщщщщ", "Щщщщщщщщщщщщщщщщ")] {
            assert_eq!(name(typed).as_str(), called);
        }
        for (typed, why) in [("", Unfit::Length), ("a", Unfit::Length), ("abcdefghijklmnopq", Unfit::Length), ("Re ed", Unfit::Letters), ("Reed1", Unfit::Letters), ("Rееd", Unfit::Letters), ("\u{0}\u{0}", Unfit::Letters), ("Re\u{0301}", Unfit::Letters)] {
            assert_eq!(CharacterName::new(typed), Err(why), "{typed:?}");
        }
    }

    /// Latin and Cyrillic have letters no one can tell apart.
    #[test]
    fn names_that_read_alike_are_alike() {
        assert_eq!(name("Coco").alike(), name("Сосо").alike(), "Latin and Cyrillic");
        assert_eq!(name("reed").alike(), name("REED").alike());
        assert_ne!(name("Reed").alike(), name("Read").alike());
        assert_ne!(name("Иван").alike(), name("Йван").alike());
    }

    /// The wire carries it as its letters, and reads it by the same rule.
    #[test]
    fn a_name_is_the_same_from_its_letters() {
        for called in ["Reed", "Щщщщщщщщщщщщщщщщ"] {
            assert_eq!(CharacterName::try_from(String::from(name(called))), Ok(name(called)));
        }
        assert!(CharacterName::try_from("Admin 1".to_owned()).is_err());
    }
}
