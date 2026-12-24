//! What an NPC says, spoken in its people's own tongue: a line of plain
//! English in, samples out, made as it is asked for and never recorded.
//!
//! A line goes through four steps, a module each. `text` parts it into
//! phrases by its punctuation. `tongue` makes each word a word of the
//! people's, the same one every time. `delivery` says when each sound
//! comes, how loud and at what pitch. `synth` is the throat and mouth
//! that sound it, by the measures of one `voice`. What one lets out in a
//! fight is no line: a `cry` goes to the synthesizer as its people make it.
//!
//! Nothing here reads or writes a file: that is the binary's.

pub mod cry;
pub mod delivery;
pub mod sounds;
pub mod synth;
pub mod text;
pub mod tongue;
pub mod voice;

use audio::encode;
use audio::rng::Rng;

pub use cry::Cry;
pub use tongue::Tongue;
pub use voice::{Mood, Traits, Voice};

/// The loudest moment of a line said plainly, LUFS. A mood or a cry goes
/// over it or under.
const LEVEL: f32 = -18.0;

/// The most a line's true peak comes to, dBTP.
const PEAK: f32 = -1.0;

/// `line` as `voice` says it in `tongue`, both channels alike. `take`
/// moves its timing and its stresses a little, so a line said twice is not
/// the same sound twice; its words are the same whatever the take. A line
/// with no word in it is no samples.
pub fn say(line: &str, tongue: &Tongue, voice: &Voice, mood: Mood, take: u64) -> Vec<[f32; 2]> {
    let rng = Rng::new(take);
    let phrases: Vec<_> = text::phrases(line).into_iter().map(|p| (tongue.words(&p.words), p.end)).collect();
    if phrases.is_empty() {
        return Vec::new();
    }
    let turn = mood.turn();
    let voice = voice.turned(&turn);
    let delivery = delivery::deliver(&phrases, tongue.beat, &voice, &mut rng.fork(1));
    sounded(&delivery, &voice, turn.loud, &rng)
}

/// `cry` as `voice`, one of those who speak `tongue`, lets it out, both
/// channels alike. `take` is which of the people's ways of it, and never
/// quite the same for the next.
pub fn cry(cry: Cry, tongue: &Tongue, voice: &Voice, take: u64) -> Vec<[f32; 2]> {
    let rng = Rng::new(take);
    let turn = cry.turn();
    let voice = voice.turned(&turn);
    sounded(&cry::let_out(cry, tongue, &voice, &mut rng.fork(1)), &voice, turn.loud, &rng)
}

/// `delivery` sounded, its loudest moment `loud` decibels over a plain
/// line's.
fn sounded(delivery: &delivery::Delivery, voice: &Voice, loud: f32, rng: &Rng) -> Vec<[f32; 2]> {
    let mut audio: Vec<[f32; 2]> = synth::sound(delivery, voice, &rng.fork(2)).into_iter().map(|s| [s, s]).collect();
    encode::set_loudest_moment(&mut audio, LEVEL + loud);
    if audio::measure::true_peak(&audio) > PEAK {
        encode::set_peak(&mut audio, PEAK);
    }
    audio
}

/// `line` in `tongue` as it might be written down, its stressed syllables
/// in capitals.
pub fn reading(line: &str, tongue: &Tongue) -> String {
    let phrase = |p: text::Phrase| {
        let words: Vec<String> = tongue.words(&p.words).iter().map(|w| w.reading()).collect();
        words.join(" ") + p.end.mark()
    };
    text::phrases(line).into_iter().map(phrase).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "We need more wood for the wall.";

    fn said(line: &str, tongue: &Tongue, seed: u64) -> Vec<[f32; 2]> {
        say(line, tongue, &Voice::drawn(tongue, seed), Mood::Plain, 1)
    }

    #[test]
    fn a_line_is_the_same_samples_each_time() {
        for tongue in tongue::TONGUES {
            assert_eq!(said(LINE, tongue, 3), said(LINE, tongue, 3), "{}", tongue.people);
        }
    }

    #[test]
    fn a_line_is_whole_in_every_voice_and_mood() {
        for tongue in tongue::TONGUES {
            for seed in 0..4 {
                let voice = Voice::drawn(tongue, seed);
                for mood in Mood::ALL {
                    for line in [LINE, "Fire! Run!", "Who goes there?", "a"] {
                        let audio = say(line, tongue, &voice, mood, seed);
                        let peak = audio.iter().fold(0.0f32, |p, s| p.max(s[0].abs()));
                        assert!(audio.iter().all(|s| s[0].is_finite()) && peak > 0.01 && peak <= 1.0, "{} {seed} {mood:?} {line:?}: {peak}", tongue.people);
                    }
                }
            }
        }
    }

    #[test]
    fn a_cry_is_whole_in_every_voice() {
        for tongue in tongue::TONGUES {
            for cry in Cry::ALL {
                for take in 0..24 {
                    let audio = super::cry(cry, tongue, &Voice::drawn(tongue, take), take);
                    let peak = audio.iter().fold(0.0f32, |p, s| p.max(s[0].abs()));
                    assert!(audio.iter().all(|s| s[0].is_finite()) && peak > 0.01 && peak <= 1.0, "{} {cry:?} {take}: {peak}", tongue.people);
                }
            }
        }
    }

    #[test]
    fn what_has_no_word_is_silent() {
        for line in ["", "  ", "...", "?!"] {
            assert!(said(line, &tongue::TONGUES[0], 1).is_empty(), "{line:?}");
        }
    }

    #[test]
    fn peoples_have_words_of_their_own() {
        let readings: std::collections::HashSet<String> = tongue::TONGUES.iter().map(|t| reading(LINE, t)).collect();
        assert_eq!(readings.len(), tongue::TONGUES.len(), "{readings:?}");
    }
}
