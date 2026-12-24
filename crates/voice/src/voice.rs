//! Whose voice it is, and how it feels.

use audio::rng::Rng;

use crate::tongue::Tongue;

/// One speaker's voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    /// The pitch it speaks at, Hz.
    pub pitch: f32,
    /// The length of its throat and mouth against a grown human's: every
    /// resonance lies that much lower.
    pub head: f32,
    /// How much air goes by unsung, 0 to 1.
    pub breath: f32,
    /// How hard the throat shuts, 0 a hoot to 1 a shout.
    pub edge: f32,
    /// How near its note is to a pure tone, 0 a throat that shuts at each
    /// pulse to 1 a flute.
    pub round: f32,
    /// How uneven it is, 0 one that says a sound the same each time to 1 a
    /// person's: no two pulses or vowels alike, duller as it quiets, more air
    /// than note high up, and a mouth that rings only while the throat is
    /// shut.
    pub grain: f32,
    /// How fast it speaks, 1 unhurried.
    pub pace: f32,
    /// How far its pitch moves, 1 a plain speaker's.
    pub lilt: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mood {
    Plain,
    Pleased,
    Weary,
    Alarmed,
}

/// What a mood does to a voice: semitones, how many times the lilt and the
/// pace, what it adds of breath and edge, and decibels.
struct Turn {
    pitch: f32,
    lilt: f32,
    pace: f32,
    breath: f32,
    edge: f32,
    loud: f32,
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::Plain, Mood::Pleased, Mood::Weary, Mood::Alarmed];

    fn turn(self) -> Turn {
        match self {
            Mood::Plain => Turn { pitch: 0.0, lilt: 1.0, pace: 1.0, breath: 0.0, edge: 0.0, loud: 0.0 },
            Mood::Pleased => Turn { pitch: 2.5, lilt: 1.4, pace: 1.06, breath: 0.05, edge: 0.0, loud: 1.0 },
            Mood::Weary => Turn { pitch: -2.0, lilt: 0.75, pace: 0.82, breath: 0.25, edge: -0.15, loud: -3.0 },
            Mood::Alarmed => Turn { pitch: 4.0, lilt: 1.15, pace: 1.22, breath: 0.0, edge: 0.3, loud: 4.0 },
        }
    }

    /// Decibels over a line said plainly.
    pub fn loudness(self) -> f32 {
        self.turn().loud
    }
}

impl Voice {
    /// The voice `seed` has among those who speak `tongue`: the same one for
    /// good. A deep voice comes of a long throat, by and large.
    pub fn drawn(tongue: &Tongue, seed: u64) -> Voice {
        let mut rng = Rng::new(seed).fork(0x766f_6963);
        let build = &tongue.build;
        let between = |(a, b): (f32, f32), t: f32| a + (b - a) * t;
        let small = rng.f32();
        let head = (small * 0.75 + rng.f32() * 0.25).clamp(0.0, 1.0);
        Voice {
            pitch: build.pitch.0 * (build.pitch.1 / build.pitch.0).powf(small),
            head: between(build.head, head),
            breath: between(build.breath, rng.f32()),
            edge: between(build.edge, rng.f32()),
            pace: between(build.pace, rng.f32()),
            lilt: between(build.lilt, rng.f32()),
            round: between(build.round, rng.f32()),
            grain: build.grain,
        }
    }

    pub(crate) fn in_mood(&self, mood: Mood) -> Voice {
        let turn = mood.turn();
        Voice {
            pitch: self.pitch * 2f32.powf(turn.pitch / 12.0),
            head: self.head,
            breath: (self.breath + turn.breath).clamp(0.0, 1.0),
            edge: (self.edge + turn.edge).clamp(0.0, 1.0),
            // A throat pressed hard is less of a flute
            round: self.round * (1.0 - turn.edge.max(0.0)),
            grain: self.grain,
            pace: self.pace * turn.pace,
            lilt: self.lilt * turn.lilt,
        }
    }
}
