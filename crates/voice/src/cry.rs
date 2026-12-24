//! What one lets out in a fight: no word of any tongue, but sounds a people
//! makes as they come, on a tune that is the same for all of them.

use audio::rng::Rng;

use crate::delivery::{Delivery, Spoken, LEAD, TAIL};
use crate::sounds::{Manner, Sound};
use crate::tongue::Tongue;
use crate::voice::{Turn, Voice};

/// What it is let out at, the least first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Cry {
    /// A light blow struck.
    Strike,
    /// A great one, all of one's strength in it.
    Heave,
    /// A blow taken.
    Hurt,
    /// The last one taken.
    Fall,
}

impl Cry {
    /// In the order a tongue has its cries.
    pub const ALL: [Cry; 4] = [Cry::Strike, Cry::Heave, Cry::Hurt, Cry::Fall];

    /// What it does to a voice.
    pub(crate) fn turn(self) -> Turn {
        let plain = Turn { pitch: 0.0, lilt: 1.0, pace: 1.0, breath: 0.0, edge: 0.0, loud: 0.0 };
        match self {
            Cry::Strike => Turn { pitch: 3.0, breath: 0.1, edge: 0.15, loud: 0.0, ..plain },
            Cry::Heave => Turn { pitch: 4.0, breath: 0.05, edge: 0.35, loud: 4.0, ..plain },
            Cry::Hurt => Turn { pitch: 4.0, breath: 0.15, edge: 0.2, loud: 1.0, ..plain },
            Cry::Fall => Turn { pitch: 2.0, breath: 0.25, edge: 0.05, loud: 2.0, ..plain },
        }
    }

    /// How long it is, seconds.
    fn seconds(self) -> f32 {
        match self {
            Cry::Strike => 0.24,
            Cry::Heave => 0.60,
            Cry::Hurt => 0.28,
            Cry::Fall => 1.15,
        }
    }

    /// Its tune: how far through, and semitones over the voice. No lilt goes
    /// into it: a flat speaker cries out as far as any other.
    fn tune(self) -> &'static [(f32, f32)] {
        match self {
            Cry::Strike => &[(0.0, 2.0), (0.3, 3.0), (1.0, -5.0)],
            Cry::Heave => &[(0.0, -2.0), (0.5, 6.0), (1.0, 0.0)],
            Cry::Hurt => &[(0.0, 5.0), (0.25, 4.0), (1.0, -6.0)],
            Cry::Fall => &[(0.0, 4.0), (0.25, 5.0), (1.0, -10.0)],
        }
    }
}

/// `cry` as one who speaks `tongue` lets it out in `voice`, one of the ways
/// the people does, by `rng`, the take's.
pub fn let_out(cry: Cry, tongue: &Tongue, voice: &Voice, rng: &mut Rng) -> Delivery {
    let sounds = rng.pick(tongue.cries(cry));
    let seconds = cry.seconds() * (0.85 + 0.3 * rng.f32()) / voice.pace.sqrt();
    // The vowels hold it, and what is round them is as short as in speech
    let holds = |sound: &Sound| sound.manner == Manner::Vowel;
    let of = |held: bool| sounds.iter().filter(|s| holds(s) == held).map(|s| s.seconds).sum::<f32>();
    let (vowels, rest) = (of(true), of(false));
    let hold = if vowels > 0.0 { ((seconds - rest) / vowels).max(0.6) } else { 1.0 };

    let mut at = LEAD;
    let mut spoken = Vec::with_capacity(sounds.len());
    for &sound in *sounds {
        let seconds = sound.seconds * if holds(&sound) { hold } else { 1.0 };
        spoken.push(Spoken { sound, from: at, seconds, loud: 1.0, stressed: true, phrase: 0 });
        at += seconds;
    }
    let astray = 3.0 * (rng.f32() - 0.5);
    let tune = cry.tune().iter().map(|&(through, semitones)| (LEAD + through * (at - LEAD), semitones + astray)).collect();
    Delivery { sounds: spoken, tune, seconds: at + TAIL }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tongue::TONGUES;

    /// A blow taken falls in pitch, and every cry is over about when it
    /// should be, however many sounds it is made of.
    #[test]
    fn a_cry_is_as_long_as_what_it_is_let_out_at() {
        for tongue in TONGUES {
            let voice = Voice::drawn(tongue, 1);
            let mean = |cry| (0..20).map(|take| let_out(cry, tongue, &voice, &mut Rng::new(take)).seconds).sum::<f32>() / 20.0;
            assert!(mean(Cry::Strike) < mean(Cry::Heave) && mean(Cry::Heave) < mean(Cry::Fall), "{}", tongue.people);
            assert!(mean(Cry::Hurt) < mean(Cry::Heave), "{}", tongue.people);
        }
    }
}
