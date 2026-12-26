//! The folk dance: a horo, and what a fight makes of it. The seed draws the
//! dance's bones first and alike whatever it is played for — its key, its
//! step, its tunes, who leads — and what stands on them is one of two
//! pieces. As it is, a village dances (`dance`): the tune in front and
//! handed about the band, over a step and one light drum. In a fight the
//! same step is marched on (`fight`): drums and a low figure in front, the
//! tune's opening bar muttered under them, and the tune itself heard whole
//! once. They share no player's part but the tune, so a listener tells
//! them apart by what they hear and not by how fast it goes, and knows them
//! for one song by the tune.

mod dance;
mod fight;

use crate::band::Part;
use crate::pieces::{Params, Setting};
use crate::rng::Rng;
use crate::score::Score;
use crate::theory::groove::{Groove, HORO};
use crate::theory::melody::{Theme, FOLK_SHAPES};
use crate::theory::phrase::{self, Form as PhraseForm, FORMS};
use crate::theory::schema::{rows, Schema, HORO as ROWS, HORO_AGAIN};
use crate::theory::{Chord, Key, Mode};

const FIDDLE: u8 = 110;
const SHANAI: u8 = 111;
const CLARINET: u8 = 71;

/// Who may lead: the players that cut through a band, the zurna first
/// among them, which led the dance and the army alike.
const LEADS: [u8; 3] = [SHANAI, FIDDLE, CLARINET];

/// The tune's register. Its middle puts every key's home between E4 and
/// D5, so no key throws the tune an octave up into a shriek, and it is
/// wide enough over home for a tune said a third up.
const TUNE: (u8, u8) = (60, 89);

/// How long the room rings: a village square, shorter than the
/// overworld's hall, so a stroke lands and is gone.
const ROOM_S: f32 = 1.6;

/// The velocity every voice strikes at before its own accent.
const VEL: i32 = 90;

/// How long a play lasts, seconds, before what it adds to its rounds.
const LASTS_S: (i32, i32) = (105, 145);

pub fn build(params: &Params) -> Score {
    match params.setting {
        Setting::Combat => fight::build(params),
        Setting::Ambient | Setting::None => dance::build(params),
    }
}

/// One of the dance's sections, its kolena: a theme on its own question
/// and its own answer, two phrases, played twice running as a horo
/// plays each of its figures.
struct Kolyano {
    theme: Theme,
    /// What it is harmonised with, its question and its answer.
    first: [&'static Schema; 2],
    /// And when it comes again.
    again: [&'static Schema; 2],
}

/// What a seed's dance is, whatever it is played for.
struct Bones {
    key: Key,
    groove: &'static Groove,
    form: PhraseForm,
    /// The dance's kolena, in the order they first come: the first is the
    /// one a listener knows it by.
    kolena: Vec<Kolyano>,
    lead: u8,
    /// Where in its tempo the band takes it, of what the piece leaves it.
    pace: f32,
}

impl Bones {
    fn draw(params: &Params, rng: &mut Rng) -> Bones {
        let band = params.band;
        let mode = [Mode::Aeolian, Mode::Hijaz][rng.below(2)];
        let key = Key::new(["D", "E", "G", "A", "C"][rng.weighted(&[3.0, 3.0, 2.0, 2.0, 1.0])], mode);
        // The five-eight least: at a run its bar is under a second.
        let weights: [f32; 4] = std::array::from_fn(|i| [3.0, 1.0, 2.0, 2.0][i] * band.lean(HORO[i].name));
        let groove = &HORO[rng.weighted(&weights)];
        let form = FORMS[rng.below(FORMS.len())];
        // Each kolyano its own theme and, as far as the mode has them, its own
        // questions and answers, so two running never share their chords.
        let dealt = |from: &'static [Schema], rng: &mut Rng| {
            let (open, closed) = rows(from, mode);
            let (o, c) = (rng.below(open.len()), rng.below(closed.len()));
            move |k: usize| [open[(o + k) % open.len()], closed[(c + k) % closed.len()]]
        };
        let (first, again) = (dealt(&ROWS, rng), dealt(&HORO_AGAIN, rng));
        let kolena = (0..[3, 4][rng.weighted(&[3.0, 2.0])]).map(|k| Kolyano { theme: Theme::draw(groove, &FOLK_SHAPES, rng), first: first(k), again: again(k) }).collect();
        let (slow, quick) = band.prefs.tempo;
        Bones { key, groove, form, kolena, lead: band.program(Part::Lead, &LEADS, LEADS[0]), pace: slow + (quick - slow) * rng.f32() }
    }

    /// The tempo, eighths a minute, in `stretch` of the groove's band.
    fn tempo(&self, stretch: (f32, f32)) -> f32 {
        let (lo, hi) = (self.groove.tempo.0 as f32, self.groove.tempo.1 as f32);
        (lo + (hi - lo) * (stretch.0 + (stretch.1 - stretch.0) * self.pace)).round()
    }

    /// How long a phrase lasts at `tempo`, seconds.
    fn phrase_s(&self, tempo: f32) -> f32 {
        (phrase::BARS * self.groove.eighths()) as f32 * 60.0 / tempo
    }
}

/// A band's velocity with an accent and a little jitter so no two
/// notes strike alike.
fn vel(accent: i32, rng: &mut Rng) -> u8 {
    (VEL + accent + rng.range(-4, 4)).clamp(1, 127) as u8
}

/// The tonic nearest the middle of `lo..=hi`, an octave wide or more.
fn nearest_tonic(key: &Key, lo: u8, hi: u8) -> u8 {
    let mid = (lo + hi) / 2;
    (lo..=hi).filter(|p| p % 12 == key.tonic).min_by_key(|p| (*p as i32 - mid as i32).abs()).unwrap()
}

/// The chord's tone at `degree` nearest `to` within `lo..=hi`, an octave
/// wide or more.
fn at_degree(key: &Key, chord: Chord, degree: i32, lo: u8, hi: u8, to: u8) -> u8 {
    let key = &key.under(chord);
    *chord.pitches_within(key, lo, hi).iter().filter(|p| key.degree_of(**p) == Some(degree.rem_euclid(7) as usize)).min_by_key(|p| ((**p as i32 - to as i32).abs(), **p)).unwrap()
}

/// `weights` leaned by the band's liking for each of `names`.
fn liked<const N: usize>(params: &Params, weights: [f32; N], names: [&str; N]) -> [f32; N] {
    std::array::from_fn(|i| weights[i] * params.band.lean(names[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(seed: u64, setting: Setting) -> Params {
        Params { setting, ..Params::of(crate::pieces::find("folk-dance").unwrap(), seed) }
    }

    /// A seed's dance and its fight are one song: its key, its step and
    /// who leads it; and they are played on different drums, the fight the
    /// quicker.
    #[test]
    fn a_fight_is_the_dance_on_other_drums() {
        use crate::score::Role;
        use std::collections::HashSet;
        for seed in 0..48 {
            let (dance, fight) = (build(&play(seed, Setting::None)), build(&play(seed, Setting::Combat)));
            assert_eq!(dance.key.name(), fight.key.name(), "seed {seed}");
            assert_eq!(dance.meter.groups, fight.meter.groups, "seed {seed}");
            assert!(dance.eighth_bpm <= fight.eighth_bpm, "seed {seed}");
            let lead = |s: &Score| s.instrument(s.lead.unwrap()).program;
            assert_eq!(lead(&dance), lead(&fight), "seed {seed}");
            let drums = |s: &Score| -> HashSet<(u8, u8)> { s.notes.iter().filter(|n| s.instrument(n.channel).role == Role::Percussion).map(|n| (s.instrument(n.channel).program, n.pitch)).collect() };
            assert!(drums(&dance).is_disjoint(&drums(&fight)), "seed {seed}: a drum in both");
        }
    }
}
