//! How a line is said: when each sound comes, how long and how loud it is,
//! and the tune over them all.

use audio::rng::Rng;

use crate::sounds::{Manner, Sound};
use crate::text::End;
use crate::tongue::Word;
use crate::voice::Voice;

/// One sound where it is said.
#[derive(Clone, Copy, Debug)]
pub struct Spoken {
    pub sound: Sound,
    /// Seconds from the line's start.
    pub from: f32,
    pub seconds: f32,
    /// Against a vowel said plainly, linear.
    pub loud: f32,
    /// Its syllable is stressed.
    pub stressed: bool,
    /// The phrase it is of: nothing of one phrase runs into the next.
    pub phrase: usize,
}

#[derive(Clone, Debug)]
pub struct Delivery {
    pub sounds: Vec<Spoken>,
    /// Moments in order, and the pitch at each in semitones over the
    /// voice's own.
    pub tune: Vec<(f32, f32)>,
    /// The whole of it, with the silence it opens and ends on.
    pub seconds: f32,
}

/// Silence before the first sound and after the last, seconds: the last
/// one's room to die away.
pub(crate) const LEAD: f32 = 0.03;
pub(crate) const TAIL: f32 = 0.12;

/// How a phrase's end shapes it, pitches in semitones for a lilt of 1.
struct Tune {
    /// Where the phrase starts and where it has come to by its last stress.
    from: f32,
    to: f32,
    /// How far each stress stands over that, and the last one.
    stress: f32,
    last: f32,
    /// Where the last sound ends.
    end: f32,
    loud: f32,
    /// How many times longer the last syllable is.
    drawl: f32,
    /// The silence after it, seconds.
    rest: f32,
}

fn tune(end: End) -> Tune {
    match end {
        End::Pause => Tune { from: 2.0, to: 0.0, stress: 3.8, last: 3.2, end: 3.0, loud: 1.0, drawl: 1.35, rest: 0.17 },
        End::Stop => Tune { from: 2.5, to: -2.0, stress: 4.0, last: 3.8, end: -7.0, loud: 1.0, drawl: 1.5, rest: 0.42 },
        End::Ask => Tune { from: 1.0, to: -0.5, stress: 3.6, last: -1.5, end: 9.0, loud: 1.0, drawl: 1.45, rest: 0.45 },
        End::Shout => Tune { from: 3.0, to: 3.0, stress: 4.0, last: 6.0, end: -2.0, loud: 1.4, drawl: 1.6, rest: 0.34 },
        End::Trail => Tune { from: 1.5, to: -2.0, stress: 2.8, last: 1.5, end: -3.0, loud: 0.85, drawl: 1.9, rest: 0.6 },
    }
}

/// `phrases`, each at least one word, as `voice` says them, on the `beat` of
/// its tongue. `rng` is the take's.
pub fn deliver(phrases: &[(Vec<Word>, End)], beat: (f32, f32), voice: &Voice, rng: &mut Rng) -> Delivery {
    let mut out = Delivery { sounds: Vec::new(), tune: Vec::new(), seconds: 0.0 };
    let mut at = LEAD;
    let mut rest = 0.0;
    for (phrase, (words, end)) in phrases.iter().enumerate() {
        at += rest;
        let tune = tune(*end);
        let syllables: Vec<_> = words.iter().flat_map(|w| &w.syllables).collect();
        let last = syllables.len() - 1;
        // A phrase of light words alone leans on its last
        let peak = syllables.iter().rposition(|s| s.stressed).unwrap_or(last);
        for (i, syllable) in syllables.iter().enumerate() {
            let stressed = syllable.stressed || i == peak;
            let through = if peak == 0 { 1.0 } else { (i as f32 / peak as f32).min(1.0) };
            let base = tune.from + (tune.to - tune.from) * through;
            let over = if i == peak { tune.last } else if stressed { tune.stress * (0.85 + 0.3 * rng.f32()) * (1.0 - 0.3 * through) } else { 0.0 };
            let long = if stressed { beat.0 } else { beat.1 } * (0.95 + 0.1 * rng.f32());
            // The breath runs down as a phrase goes on
            let loud = tune.loud * (1.0 - 0.18 * through) * if stressed { 1.0 } else { 0.72 - 0.17 * voice.grain };

            let heart = syllable.sounds.iter().position(|s| s.manner == Manner::Vowel).expect("a syllable has a vowel");
            let (mut opens, mut shuts) = (at, at);
            for (k, sound) in syllable.sounds.iter().enumerate() {
                // What is after the onset takes up the drawl, consonants less
                let vowel = sound.manner == Manner::Vowel;
                let mut seconds = sound.seconds * if vowel { long } else { 1.0 + (long - 1.0) * 0.4 };
                if i == last && k >= heart {
                    seconds *= if vowel { tune.drawl } else { 1.0 + (tune.drawl - 1.0) * 0.5 };
                }
                seconds /= voice.pace;
                if k == heart {
                    opens = at;
                }
                out.sounds.push(Spoken { sound: *sound, from: at, seconds, loud, stressed, phrase });
                at += seconds;
                if k >= heart && sound.voiced {
                    shuts = at;
                }
            }
            let say = |t: f32, semitones: f32| (t, semitones * voice.lilt);
            let span = shuts - opens;
            out.tune.push(say(opens, base + over * 0.35));
            out.tune.push(say(opens + span * if i == last { 0.3 } else { 0.5 }, base + over));
            if i == last {
                out.tune.push(say(shuts, tune.end));
            } else {
                out.tune.push(say(shuts, base + over * 0.3));
            }
        }
        rest = tune.rest / voice.pace;
    }
    out.seconds = at + TAIL;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tongue::TONGUES;

    fn delivered(end: End) -> Delivery {
        let tongue = &TONGUES[0];
        let words = ["bring", "the", "wagon"].map(|w| tongue.word(w)).to_vec();
        deliver(&[(words, end)], tongue.beat, &Voice::drawn(tongue, 1), &mut Rng::new(1))
    }

    #[test]
    fn a_question_rises_and_a_statement_falls() {
        let turn = |end| {
            let tune = delivered(end).tune;
            tune[tune.len() - 1].1 - tune[tune.len() - 2].1
        };
        assert!(turn(End::Ask) > 0.0);
        assert!(turn(End::Stop) < 0.0);
    }

    #[test]
    fn sounds_follow_each_other() {
        for end in [End::Pause, End::Stop, End::Ask, End::Shout, End::Trail] {
            let said = delivered(end);
            for pair in said.sounds.windows(2) {
                assert!((pair[0].from + pair[0].seconds - pair[1].from).abs() < 1e-4);
            }
            assert!(said.tune.windows(2).all(|p| p[0].0 <= p[1].0), "{:?}", said.tune);
        }
    }
}
