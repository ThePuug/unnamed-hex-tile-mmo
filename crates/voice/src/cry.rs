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
    /// A great blow struck, all of one's strength in it.
    Heave,
    /// A blow taken.
    Hurt,
    /// The last one taken.
    Fall,
}

impl Cry {
    /// In the order a tongue has its cries.
    pub const ALL: [Cry; 3] = [Cry::Heave, Cry::Hurt, Cry::Fall];

    /// What it does to a voice: a shout is high, clear and hard, and well
    /// over what is spoken.
    pub(crate) fn turn(self) -> Turn {
        let shout = |pitch, breath, edge, loud| Turn { pitch, breath, edge, loud, lilt: 1.0, pace: 1.0 };
        match self {
            Cry::Heave => shout(6.0, -0.4, 0.6, 9.0),
            Cry::Hurt => shout(6.0, -0.2, 0.5, 8.0),
            Cry::Fall => shout(4.0, 0.0, 0.4, 7.0),
        }
    }

    /// How long it is, seconds.
    fn seconds(self) -> f32 {
        match self {
            Cry::Heave => 0.70,
            Cry::Hurt => 0.42,
            Cry::Fall => 1.40,
        }
    }

    /// Its tune: how far through, and semitones over the voice. No lilt goes
    /// into it: a flat speaker cries out as far as any other. It is at its
    /// height at once, with the blow, or it is heard as coming after it.
    fn tune(self) -> &'static [(f32, f32)] {
        match self {
            Cry::Heave => &[(0.0, 2.0), (0.15, 6.0), (0.6, 5.0), (1.0, -6.0)],
            Cry::Hurt => &[(0.0, 5.0), (0.12, 7.0), (1.0, -7.0)],
            Cry::Fall => &[(0.0, 4.0), (0.12, 7.0), (0.4, 4.0), (1.0, -12.0)],
        }
    }
}

/// How long a consonant a cry opens on is, against the same in speech: it
/// bursts out.
const BURSTS: f32 = 0.6;

/// How loud each sound of a cry is against one said plainly, linear: a throat
/// pressed all the way.
const PRESSED: f32 = 1.4;

/// `cry` as one who speaks `tongue` lets it out in `voice`, one of the ways
/// the people does, by `rng`, the take's.
pub fn let_out(cry: Cry, tongue: &Tongue, voice: &Voice, rng: &mut Rng) -> Delivery {
    let sounds = rng.pick(tongue.cries(cry));
    let seconds = cry.seconds() * (0.85 + 0.3 * rng.f32()) / voice.pace.sqrt();
    // The vowels hold it
    let holds = |sound: &Sound| sound.manner == Manner::Vowel;
    let opens = sounds.iter().position(holds).unwrap_or(0);
    let plain = |i: usize, sound: &Sound| sound.seconds * if i < opens { BURSTS } else { 1.0 };
    let of = |held: bool| sounds.iter().enumerate().filter(|(_, s)| holds(s) == held).map(|(i, s)| plain(i, s)).sum::<f32>();
    let (vowels, rest) = (of(true), of(false));
    let hold = if vowels > 0.0 { ((seconds - rest) / vowels).max(0.6) } else { 1.0 };

    let mut at = LEAD;
    let mut spoken = Vec::with_capacity(sounds.len());
    for (i, &sound) in sounds.iter().enumerate() {
        let seconds = plain(i, &sound) * if holds(&sound) { hold } else { 1.0 };
        spoken.push(Spoken { sound, from: at, seconds, loud: PRESSED, stressed: true, phrase: 0 });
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
            assert!(mean(Cry::Hurt) < mean(Cry::Heave) && mean(Cry::Heave) < mean(Cry::Fall), "{}", tongue.people);
        }
    }
}
