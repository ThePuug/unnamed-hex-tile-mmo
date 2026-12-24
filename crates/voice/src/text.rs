//! A line as written, parted into the phrases it is said in.

/// How a phrase ends, which is most of its tune.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    /// More of the sentence follows.
    Pause,
    Stop,
    Ask,
    Shout,
    /// It is left hanging.
    Trail,
}

impl End {
    pub fn mark(self) -> &'static str {
        match self {
            End::Pause => ",",
            End::Stop => ".",
            End::Ask => "?",
            End::Shout => "!",
            End::Trail => "…",
        }
    }
}

/// Words said in one breath, in small letters. There is at least one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Phrase {
    pub words: Vec<String>,
    pub end: End,
}

/// The phrases of `line`, of any script. A line that ends on no mark ends
/// as a statement does.
pub fn phrases(line: &str) -> Vec<Phrase> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut marks = String::new();
    for c in line.chars().chain([' ']) {
        // An apostrophe inside a word is the word's: "don't" is one
        let inside = c.is_alphanumeric() || (matches!(c, '\'' | '’') && !word.is_empty());
        if inside {
            if !marks.is_empty() {
                close(&mut words, &marks, &mut out);
                marks.clear();
            }
            word.extend(c.to_lowercase().map(|c| if c == '’' { '\'' } else { c }));
            continue;
        }
        let whole = word.trim_end_matches('\'');
        if !whole.is_empty() {
            words.push(whole.to_owned());
        }
        word.clear();
        if ".,;:!?…—–".contains(c) {
            marks.push(c);
        }
    }
    close(&mut words, &marks, &mut out);
    out
}

fn close(words: &mut Vec<String>, marks: &str, out: &mut Vec<Phrase>) {
    if words.is_empty() {
        return;
    }
    let has = |c| marks.contains(c);
    let end = if has('?') {
        End::Ask
    } else if has('!') {
        End::Shout
    } else if has('…') || marks.contains("..") {
        End::Trail
    } else if has('.') || marks.is_empty() {
        End::Stop
    } else {
        End::Pause
    };
    out.push(Phrase { words: std::mem::take(words), end });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_parts_at_its_marks() {
        let ends = |line| phrases(line).into_iter().map(|p| (p.words.join(" "), p.end)).collect::<Vec<_>>();
        assert_eq!(ends("Well met, friend. Don’t go!"), [("well met".into(), End::Pause), ("friend".into(), End::Stop), ("don't go".into(), End::Shout)]);
        assert_eq!(ends("What?! I thought... no"), [("what".into(), End::Ask), ("i thought".into(), End::Trail), ("no".into(), End::Stop)]);
        assert_eq!(ends("Къде е 'той'?"), [("къде е той".into(), End::Ask)]);
    }
}
