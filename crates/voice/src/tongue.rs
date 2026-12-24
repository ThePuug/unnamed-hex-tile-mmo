//! What a people speaks: the sounds it has, how it puts them in a word,
//! and the word it has for each English one. No word is kept anywhere: it
//! is drawn from the tongue and the English word alone, so it is the same
//! wherever and whenever it is said.

use audio::rng::Rng;

use crate::cry::Cry;
use crate::sounds::*;

/// Sounds that go together in one place of a syllable, and how often, by
/// weight.
type Choice = (&'static [Sound], f32);

/// Which syllable of a word is stressed.
#[derive(Clone, Copy, Debug)]
pub enum Stress {
    First,
    Last,
    /// Each word its own.
    Drawn,
}

/// The ends of what a people's voices are, the largest of them to the
/// smallest where the two go by size: as far apart as the ends of a slider
/// are to be heard, and no further than is still one of the people.
#[derive(Debug)]
pub struct Build {
    /// The pitch a voice speaks at, Hz.
    pub pitch: (f32, f32),
    /// Its throat and mouth against a grown human's.
    pub head: (f32, f32),
    pub breath: (f32, f32),
    pub edge: (f32, f32),
    pub round: (f32, f32),
    pub grain: f32,
    pub pace: (f32, f32),
    pub lilt: (f32, f32),
}

/// A people's tongue. `people` is the people's name as the assets have it.
#[derive(Debug)]
pub struct Tongue {
    pub people: &'static str,
    /// Its words' seed: given once, or every word it has becomes another.
    salt: u64,
    onsets: &'static [Choice],
    /// Each holds one vowel, first or after a glide.
    hearts: &'static [Choice],
    codas: &'static [Choice],
    /// How often a syllable has a coda.
    shuts: f32,
    /// How often a syllable says the one before it again.
    echoes: f32,
    stress: Stress,
    /// How long a stressed syllable is and how long any other: near each
    /// other a line patters, far apart it leans on its stresses.
    pub beat: (f32, f32),
    /// The English words it has nothing for and leaves out.
    lacks: &'static [&'static str],
    /// What its people let out in a fight, the ways of each cry in the order
    /// of [`Cry::ALL`].
    cries: [&'static [&'static [Sound]]; Cry::ALL.len()],
    pub build: Build,
}

/// Every tongue, a people to each.
pub static TONGUES: &[Tongue] = &[
    // Consonants that crowd, a rolled r, short plain vowels. A good half of its
    // consonants stop the throat: a line of v, l and n is one long hum
    Tongue {
        people: "human",
        salt: 1,
        onsets: &[
            (&[T], 1.8), (&[K], 1.6), (&[P], 1.3), (&[S], 1.3), (&[CH], 0.8), (&[SH], 0.8), (&[KH], 0.6), (&[TS], 0.5),
            (&[D], 0.9), (&[B], 0.7), (&[G], 0.6), (&[N], 0.6), (&[M], 0.6), (&[V], 0.5), (&[Z], 0.4), (&[R], 0.4), (&[L], 0.3), (&[ZH], 0.2),
            (&[S, T], 0.6), (&[K, R], 0.5), (&[P, R], 0.5), (&[T, R], 0.5), (&[S, K], 0.4), (&[S, V], 0.3), (&[D, R], 0.3), (&[S, L], 0.2),
        ],
        hearts: &[(&[A], 1.4), (&[E], 1.1), (&[I], 0.9), (&[O], 1.0), (&[U], 0.5), (&[UH], 0.7)],
        codas: &[(&[T], 1.0), (&[K], 0.9), (&[S], 0.8), (&[SH], 0.6), (&[KH], 0.4), (&[RR], 0.6), (&[N], 0.5), (&[M], 0.3), (&[L], 0.3)],
        shuts: 0.4,
        echoes: 0.0,
        stress: Stress::Drawn,
        beat: (1.5, 0.78),
        lacks: &[],
        cries: [
            &[&[H, A], &[H, UH], &[H, E]],
            &[&[H, Y, AA], &[H, AA], &[R, AA, H]],
            &[&[UH, KH], &[A, KH], &[H, UH, H], &[O, H]],
            &[&[A, AA, UH, H], &[UH, AA, H], &[O, AA, UH]],
        ],
        build: Build { pitch: (92.0, 225.0), head: (1.04, 0.84), breath: (0.0, 0.45), edge: (0.35, 0.9), round: (0.0, 0.0), grain: 1.0, pace: (0.78, 1.28), lilt: (0.3, 3.6) },
    },
    // Vowels that slide into each other, purrs, nothing hard but p, t and k
    Tongue {
        people: "catkin",
        salt: 2,
        onsets: &[
            (&[M], 1.6), (&[N], 0.9), (&[NY], 1.2), (&[R], 0.8), (&[M, RR], 0.7), (&[P, RR], 0.5), (&[F], 0.6), (&[S], 0.6), (&[SH], 0.3),
            (&[P], 0.5), (&[T], 0.6), (&[K], 0.4), (&[Y], 0.7), (&[W], 0.4), (&[F, R], 0.2),
        ],
        hearts: &[(&[A], 0.9), (&[AE], 0.8), (&[E], 0.6), (&[I], 0.8), (&[A, W], 1.0), (&[Y, A], 0.8), (&[Y, A, W], 0.7), (&[E, W], 0.4), (&[A, Y], 0.5), (&[Y, O], 0.3)],
        codas: &[(&[RR], 1.2), (&[PURR], 0.7), (&[N], 0.4), (&[S], 0.3), (&[F], 0.2), (&[T], 0.3)],
        shuts: 0.28,
        echoes: 0.05,
        stress: Stress::Last,
        beat: (1.22, 0.86),
        lacks: &[],
        cries: [
            &[&[M, R, A], &[R, AE], &[NY, A]],
            &[&[M, Y, AA, W], &[RR, Y, A, AA, W], &[NY, AA, W]],
            &[&[SPIT], &[M, I, AE], &[Y, AE, H], &[KH, AE]],
            &[&[M, Y, AA, O, W], &[M, I, AA, W], &[NY, AA, O, W]],
        ],
        build: Build { pitch: (175.0, 290.0), head: (0.86, 0.72), breath: (0.0, 0.4), edge: (0.4, 0.9), round: (0.0, 0.0), grain: 0.0, pace: (0.85, 1.38), lilt: (0.2, 2.6) },
    },
    // Long round vowels hooted out of a hollow chest, said over again, no hiss and no b
    Tongue {
        people: "owlkin",
        salt: 3,
        onsets: &[
            (&[H], 1.8), (&[WH], 0.7), (&[SLOW_W], 0.8), (&[K], 0.6), (&[T], 0.9), (&[SLOW_M], 0.6), (&[N], 0.9), (&[L], 0.9),
            (&[K, SLOW_W], 0.3), (&[T, SLOW_W], 0.4), (&[G], 0.3),
        ],
        hearts: &[(&[OO], 1.4), (&[U], 1.0), (&[O], 1.0), (&[OH], 0.8), (&[UH], 0.5), (&[A], 0.4), (&[O, W], 0.4), (&[SLOW_W, E], 0.2), (&[U, Y], 0.3)],
        codas: &[(&[SLOW_M], 0.8), (&[N], 0.8), (&[NG], 0.6), (&[L], 0.6), (&[K], 0.2)],
        shuts: 0.25,
        echoes: 0.28,
        stress: Stress::First,
        beat: (1.22, 0.86),
        lacks: &["the", "a", "an"],
        cries: [
            &[&[H, U], &[WH, U], &[H, O]],
            &[&[H, OO], &[WH, U, WH, OO], &[K, SLOW_W, OO]],
            &[&[WH, UH], &[H, O, K], &[WH, O]],
            &[&[H, OO, O], &[WH, OO, H, U], &[H, OH, U]],
        ],
        build: Build { pitch: (120.0, 240.0), head: (1.10, 0.92), breath: (0.15, 0.65), edge: (0.05, 0.35), round: (0.55, 0.9), grain: 0.0, pace: (0.68, 1.1), lilt: (0.1, 1.7) },
    },
];

/// English words that carry a sentence and are not what it says: each is
/// one light syllable.
const LIGHT: &[&str] = &[
    "a", "an", "the", "of", "to", "in", "on", "at", "by", "for", "from", "with", "and", "or", "but", "as", "if", "so", "than", "i", "you", "he",
    "she", "it", "we", "they", "me", "him", "her", "us", "them", "my", "your", "his", "its", "our", "their", "this", "that", "these", "those", "is",
    "are", "am", "was", "were", "be", "been", "has", "have", "had", "do", "does", "did", "will", "would", "can", "could", "shall", "should", "may",
    "might", "must", "there", "it's", "i'm", "we're", "you're", "they're", "i'll", "we'll", "you'll", "let",
];

/// Endings that make another form of a word, not another word.
const ENDINGS: &[&str] = &["ing", "ed", "es", "s"];

#[derive(Clone, Debug, PartialEq)]
pub struct Syllable {
    pub sounds: Vec<Sound>,
    pub stressed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub syllables: Vec<Syllable>,
}

impl Word {
    pub fn reading(&self) -> String {
        let syllable = |s: &Syllable| {
            let letters: String = s.sounds.iter().map(|s| s.letters).collect();
            if s.stressed { letters.to_uppercase() } else { letters }
        };
        self.syllables.iter().map(syllable).collect()
    }
}

/// `text`'s own number, the same on every machine and in every build.
fn number(text: &str) -> u64 {
    // FNV-1a
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// `word` without its ending, and the ending: "wagons" is "wagon" and "s".
fn parted(word: &str) -> (String, Option<&'static str>) {
    let vowels = |s: &str| s.chars().any(|c| "aeiouy".contains(c));
    let bare = |s: &str| s.strip_suffix('e').unwrap_or(s).to_owned();
    if !word.is_ascii() || word.ends_with("ss") || word.ends_with("us") || word.ends_with("is") {
        return (word.to_owned(), None);
    }
    for ending in ENDINGS {
        let Some(stem) = word.strip_suffix(ending).filter(|s| s.len() >= 3 && vowels(s)) else { continue };
        // "trees" is of "tree" and "s"
        if matches!(*ending, "ed" | "es") && stem.ends_with('e') {
            continue;
        }
        let mut stem = bare(stem);
        let twice = stem.as_bytes().windows(2).last().is_some_and(|w| w[0] == w[1] && !b"lsz".contains(&w[0]));
        if twice && matches!(*ending, "ing" | "ed") {
            stem.pop();
        }
        // "es" and "s" are one ending to the ear of any tongue
        return (stem, Some(if *ending == "es" { "s" } else { ending }));
    }
    (bare(word), None)
}

fn draw(choices: &'static [Choice], rng: &mut Rng) -> &'static [Sound] {
    let weights: Vec<f32> = choices.iter().map(|c| c.1).collect();
    choices[rng.weighted(&weights)].0
}

impl Tongue {
    /// The tongue of `people`, by the name the assets give it.
    pub fn of(people: &str) -> Option<&'static Tongue> {
        TONGUES.iter().find(|t| t.people == people)
    }

    /// The ways its people let `cry` out.
    pub(crate) fn cries(&self, cry: Cry) -> &'static [&'static [Sound]] {
        self.cries[Cry::ALL.iter().position(|&one| one == cry).expect("a cry is one of them")]
    }

    /// What the tongue says for the words of a phrase, at least one: a phrase
    /// of nothing but words it lacks is said as if it had them.
    pub fn words(&self, english: &[String]) -> Vec<Word> {
        let has = |w: &&String| !self.lacks.contains(&w.as_str());
        let bare = !english.iter().any(|w| has(&w));
        english.iter().filter(|w| bare || has(w)).map(|w| self.word(w)).collect()
    }

    /// What the tongue has for `english`, a word in small letters of any
    /// script.
    pub fn word(&self, english: &str) -> Word {
        let seeded = |text: &str| Rng::new(number(text)).fork(self.salt);
        if LIGHT.contains(&english) {
            let mut rng = seeded(english);
            let sounds = [self.single(&mut rng), self.short(&mut rng)].concat();
            return Word { syllables: vec![Syllable { sounds, stressed: false }] };
        }
        let (stem, ending) = parted(english);
        let mut rng = seeded(&stem);
        let count = ((stem.chars().count() + rng.below(3)) / 3).clamp(1, 4);
        let mut syllables: Vec<Vec<Sound>> = Vec::with_capacity(count + 1);
        let mut shut = false;
        for i in 0..count {
            if i > 0 && !shut && rng.chance(self.echoes) {
                syllables.push(syllables[i - 1].clone());
                continue;
            }
            // One consonant after a coda, or they pile up past saying
            let mut sounds = if shut { self.single(&mut rng) } else { draw(self.onsets, &mut rng) }.to_vec();
            sounds.extend(draw(self.hearts, &mut rng));
            shut = rng.chance(self.shuts);
            if shut {
                sounds.extend(draw(self.codas, &mut rng));
            }
            syllables.push(sounds);
        }
        let stressed = match self.stress {
            Stress::First => 0,
            Stress::Last => count - 1,
            Stress::Drawn => rng.below(count),
        };
        if let Some(ending) = ending {
            let mut rng = seeded(ending).fork(1);
            syllables.push([self.single(&mut rng), self.short(&mut rng)].concat());
        }
        Word { syllables: syllables.into_iter().enumerate().map(|(i, sounds)| Syllable { sounds, stressed: i == stressed }).collect() }
    }

    fn single(&self, rng: &mut Rng) -> &'static [Sound] {
        loop {
            let onset = draw(self.onsets, rng);
            if onset.len() == 1 {
                return onset;
            }
        }
    }

    fn short(&self, rng: &mut Rng) -> &'static [Sound] {
        loop {
            let heart = draw(self.hearts, rng);
            if heart.len() == 1 && heart[0].seconds < 0.15 {
                return heart;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_of_a_word_share_it() {
        for tongue in TONGUES {
            for (one, other) in [("wagon", "wagons"), ("build", "building"), ("make", "making"), ("run", "running"), ("raise", "raised"), ("tree", "trees")] {
                let (one, other) = (tongue.word(one), tongue.word(other));
                assert_eq!(one.syllables[..], other.syllables[..one.syllables.len()], "{}", tongue.people);
                assert_eq!(other.syllables.len(), one.syllables.len() + 1);
            }
        }
        for whole in ["need", "bring", "grass", "red"] {
            assert_eq!(parted(whole).1, None, "{whole}");
        }
    }

    #[test]
    fn every_syllable_can_be_said() {
        for tongue in TONGUES {
            for english in ["we", "wood", "hearth", "blockade", "logistics", "къща", "дърво", "12", "don't", "x"] {
                let word = tongue.word(english);
                assert!(!word.syllables.is_empty());
                for syllable in &word.syllables {
                    let vowels = syllable.sounds.iter().filter(|s| s.manner == Manner::Vowel).count();
                    assert_eq!(vowels, 1, "{} {english}: {}", tongue.people, word.reading());
                }
            }
        }
    }
}
