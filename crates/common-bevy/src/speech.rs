//! What a character says.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The most letters one line has.
pub const LETTERS: usize = 200;

/// One line said: something, on one line, with nothing round it and no
/// longer than [`LETTERS`]. One that came over the wire is such a line:
/// what is none does not read.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Line(String);

/// What was typed is no line: nothing, or too much, or it holds what is no
/// letter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoLine;

impl fmt::Display for NoLine {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "a line has 1 to {LETTERS} letters and no other mark")
    }
}

impl Line {
    /// The line `typed` says, without what is round it.
    pub fn new(typed: &str) -> Result<Self, NoLine> {
        let line = typed.trim();
        // What turns the writing round would turn the name before it too
        let turns = |c| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if line.is_empty() || line.chars().count() > LETTERS || line.chars().any(|c| c.is_control() || turns(c)) {
            return Err(NoLine);
        }
        Ok(Self(line.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Line {
    type Error = NoLine;

    fn try_from(line: String) -> Result<Self, NoLine> {
        // As it was said: one with something round it was never a `Line`
        Self::new(&line).and_then(|read| if read.0 == line { Ok(read) } else { Err(NoLine) })
    }
}

impl From<Line> for String {
    fn from(line: Line) -> String {
        line.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_something_on_one_line() {
        assert_eq!(Line::new("  hello, Рийд!  ").unwrap().as_str(), "hello, Рийд!");
        assert!(Line::new(&"ж".repeat(LETTERS)).is_ok());
        for none in ["", "   ", "one\ntwo", "\u{7}", "\u{202E}deeR", &"ж".repeat(LETTERS + 1)] {
            assert_eq!(Line::new(none), Err(NoLine), "{none:?}");
        }
        assert!(Line::try_from(" hello".to_owned()).is_err(), "not as a client sends one");
    }
}
