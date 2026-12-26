//! Tension and its release: how far a play lets it move and what for, and
//! how far it was heard to. A piece is written to a `Feeling`, one its
//! music is made to give, which says how wide the play's loudness and
//! touch may swing with its tension; the piece says where the tension goes,
//! and the seed how far of that width this play takes (`Reach`).
//!
//! `measure` reads it back from the play as it sounds: its
//! loudness from the samples; its melody's height, how fast its notes
//! come, its tempo and how far its harmony stands from home from the
//! score. The five are weighed against each other as listeners were found
//! to weigh them (Farbood, "A Parametric, Temporal Model of Musical
//! Tension", Music Perception 29:4, 2012): loudness and the melody's
//! height most, tempo and the notes' rate less, harmony least, each heard
//! over about three seconds. That study scales every feature to its own
//! excerpt; here each has one scale for all music, so two plays' numbers
//! compare.

use crate::rng::Rng;
use crate::score::{Mark, Role, Score};
use crate::theory::interval_class;

/// What a play is to make its listener feel, and how far its tension may
/// move for it: each a range the seed draws the play's own from.
#[derive(Debug, PartialEq)]
pub struct Feeling {
    pub name: &'static str,
    /// The level between no tension and all of it, LU: a little, since what
    /// builds is the groove and the harmony, and more players are louder
    /// besides.
    pub swell: (f32, f32),
    /// How much harder every note is struck under all of it than under
    /// none, velocity steps: struck harder a bank is brighter, not only
    /// louder.
    pub touch: (f32, f32),
}

/// Something missed: the tune strays and is a long time coming home.
pub const LONGING: Feeling = Feeling { name: "longing", swell: (2.0, 4.0), touch: (8.0, 14.0) };
/// A dance's: what everyone knows is coming held back, and given.
pub const JOY: Feeling = Feeling { name: "joy", swell: (0.0, 1.5), touch: (8.0, 14.0) };
/// A threat that closes in and is not over when it strikes. Its band is
/// so much larger at the end of a wave than at the start of one that the
/// level needs little help.
pub const DREAD: Feeling = Feeling { name: "dread", swell: (0.0, 1.0), touch: (10.0, 16.0) };
/// A world seen for the first time; the cue's levels are its own.
pub const WONDER: Feeling = Feeling { name: "wonder", swell: (0.0, 0.0), touch: (0.0, 0.0) };

impl Feeling {
    /// How far a play takes it.
    pub fn reach(&self, rng: &mut Rng) -> Reach {
        let within = |(a, b): (f32, f32), rng: &mut Rng| a + (b - a) * rng.f32();
        Reach { swell: within(self.swell, rng), touch: within(self.touch, rng) }
    }
}

/// How far one play's level, LU, and touch, velocity steps, move with its
/// tension.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub swell: f32,
    pub touch: f32,
}

impl Reach {
    /// The gain at `tension`, 0 to 1: full at the most.
    pub fn level(&self, tension: f32) -> f32 {
        10f32.powf(self.swell * (tension - 1.0) / 20.0)
    }

    /// Strikes every note as hard as the tension it falls under asks, `at`
    /// giving it by the tick, 0 to 1: as written halfway.
    pub fn strike(&self, score: &mut Score, at: impl Fn(u32) -> f32) {
        for n in &mut score.notes {
            n.vel = (n.vel as f32 + self.touch * (at(n.start) - 0.5)).round().clamp(1.0, 127.0) as u8;
        }
    }
}

/// What each feature counts for against the others.
const WEIGHTS: [f32; 5] = [3.0, 3.0, 2.0, 2.0, 1.0];

/// How much of each feature is one step of it: LU, semitones, doublings of
/// the tempo and of the notes' rate, and what sets a chord apart from home.
const STEPS: [f32; 5] = [3.0, 5.0, 0.15, 0.7, 1.0];

/// What each feature is called where a play says what moved it: the tempo
/// and the notes' rate are one thing to a listener.
const FEATURES: [&str; 5] = ["loudness", "melody", "rhythm", "rhythm", "harmony"];

/// How long a stretch the ear takes for one moment, and how often one is
/// read, seconds.
const HEARD_S: f64 = 3.0;
pub const STEP_S: f64 = 0.25;

/// How far under the play's loudness a silence is counted, LU: past it,
/// quieter is no quieter.
const SILENCE_LU: f32 = 12.0;

/// How far the tension must turn back before it has turned: under it, a
/// wavering.
const TURN: f32 = 0.5;

/// The steps a play says as ten: about as far as one can go in a stretch
/// a listener holds in mind.
const TEN: f32 = 4.0;

/// A stretch the tension moves one way through, in seconds, and how far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub from: f64,
    pub to: f64,
    /// Over nothing, a build; under it, a release.
    pub by: f32,
}

/// A play's tension as measured, in steps: one is every feature moving by
/// one step of its own at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tension {
    /// The tension every `STEP_S`, against its mean.
    pub curve: Vec<f32>,
    /// Its builds and releases by turns, in order.
    pub swings: Vec<Swing>,
    /// How much of the swings each of `FEATURES` made, adding to one; under
    /// nothing, how much it held them back.
    pub by: [f32; 5],
}

impl Tension {
    pub fn builds(&self) -> usize {
        self.swings.iter().filter(|s| s.by > 0.0).count()
    }

    pub fn releases(&self) -> usize {
        self.swings.iter().filter(|s| s.by < 0.0).count()
    }

    /// How far a swing goes, on the mean.
    pub fn depth(&self) -> f32 {
        self.swings.iter().map(|s| s.by.abs()).sum::<f32>() / self.swings.len().max(1) as f32
    }

    /// How much of the swings the feature `name` made.
    pub fn made(&self, name: &str) -> f32 {
        FEATURES.iter().zip(self.by).filter(|(f, _)| **f == name).map(|(_, by)| by).sum()
    }

    /// The release that lets the most go.
    pub fn deepest(&self) -> Option<Swing> {
        self.swings.iter().copied().filter(|s| s.by < 0.0).min_by(|a, b| a.by.total_cmp(&b.by))
    }
}

impl std::fmt::Display for Tension {
    /// As a play says it, out of ten.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ten = |by: f32| by.abs() * 10.0 / TEN;
        let Some(deepest) = self.deepest() else {
            return write!(f, "its tension never lets go");
        };
        let at = deepest.to as u32;
        write!(f, "tension builds {} times and lets go {}, {:.1} of 10 a swing, the most {:.1} at {}:{:02}, by ", self.builds(), self.releases(), ten(self.depth()), ten(deepest.by), at / 60, at % 60)?;
        for (i, name) in ["rhythm", "harmony", "melody", "loudness"].into_iter().enumerate() {
            write!(f, "{}{name} {:.0}%", if i > 0 { ", " } else { "" }, 100.0 * self.made(name))?;
        }
        Ok(())
    }
}

/// The tension of `score` as `audio`, its render, sounds: from its first
/// note to where its ending begins, since every play comes from silence and
/// goes back to it.
pub fn measure(score: &Score, audio: &[[f32; 2]]) -> Tension {
    let end = score.seconds(score.marked(Mark::Coda).next().unwrap_or(score.end()));
    let n = (end / STEP_S) as usize;
    if n < 2 {
        return Tension::default();
    }
    let (blocks, starts) = audio::measure::block_loudness(audio);
    let floor = audio::measure::integrated(audio) - SILENCE_LU;
    let onsets: Vec<f64> = {
        let mut ticks: Vec<u32> = score.notes.iter().map(|n| n.start).collect();
        ticks.sort();
        ticks.dedup();
        ticks.into_iter().map(|t| score.seconds(t)).collect()
    };
    // The melody is the lead's, and where the lead rests whoever else plays
    // one's.
    let line = |of: &dyn Fn(u8) -> bool| -> Vec<(f64, u8)> { score.notes.iter().filter(|n| of(n.channel)).map(|n| (score.seconds(n.start), n.pitch)).collect() };
    let led = line(&|ch| score.lead == Some(ch));
    let others = line(&|ch| score.lead != Some(ch) && matches!(score.instrument(ch).role, Role::Melody | Role::Doubling));

    // Each moment's stretch, centred on it.
    let mean = |over: &[f32]| over.iter().sum::<f32>() / over.len().max(1) as f32;
    let mut height = led.iter().chain(&others).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |t| t.1 as f32);
    // Each feature at each moment, as it weighs in the whole.
    let features: Vec<[f32; 5]> = (0..n)
        .map(|k| {
            let at = k as f64 * STEP_S;
            let (a, z) = ((at - HEARD_S / 2.0).max(0.0), (at + HEARD_S / 2.0).min(end));
            let heard: Vec<f32> = blocks.iter().zip(&starts).filter(|(_, s)| (a..z).contains(&(**s as f64))).map(|(l, _)| l.max(floor)).collect();
            let loudness = if heard.is_empty() { floor } else { mean(&heard) };
            // A melody that rests is remembered where it was.
            for line in [&led, &others] {
                let sung: Vec<f32> = line.iter().filter(|(s, _)| (a..z).contains(s)).map(|(_, p)| *p as f32).collect();
                if !sung.is_empty() {
                    height = mean(&sung);
                    break;
                }
            }
            let rate = (onsets.iter().filter(|s| (a..z).contains(*s)).count() as f64 / (z - a)).max(0.5) as f32;
            let tick = score.tick_at(at);
            let away = distance(score, tick);
            let heard = [loudness, height, score.bpm_at(tick).log2(), rate.log2(), away];
            let all: f32 = WEIGHTS.iter().sum();
            std::array::from_fn(|f| heard[f] / STEPS[f] * WEIGHTS[f] / all)
        })
        .collect();
    let curve: Vec<f32> = features.iter().map(|f| f.iter().sum()).collect();
    let middle = mean(&curve);
    let curve: Vec<f32> = curve.into_iter().map(|t| t - middle).collect();
    let swings = swings(&curve);
    let whole: f32 = swings.iter().map(|s| s.by.abs()).sum();
    let at = |s: f64| features[(s / STEP_S).round() as usize];
    let by = std::array::from_fn(|f| swings.iter().map(|s| (at(s.to)[f] - at(s.from)[f]) * s.by.signum()).sum::<f32>() / whole.max(1e-6));
    Tension { curve, swings, by }
}

/// What sets the harmony at `tick` apart from home: a chord that is not the
/// tonic's, a tone borrowed from outside the mode, and a tone a semitone from
/// the tonic, each one.
fn distance(score: &Score, tick: u32) -> f32 {
    if score.harmony.is_empty() {
        return 0.0;
    }
    let chord = score.chord_at(tick);
    let key = score.key.under(chord);
    let away = chord.root.rem_euclid(7) != 0;
    let borrowed = chord.alter[..chord.size as usize].iter().any(|a| *a != 0);
    let leans = chord.degrees().iter().any(|d| interval_class(key.pitch(*d, 4), key.pitch(0, 4)) == 1);
    [away, borrowed, leans].iter().filter(|b| **b).count() as f32
}

/// The builds and releases of `curve`: from each turn of it to the next, a
/// turn being where it goes back by `TURN` or more.
fn swings(curve: &[f32]) -> Vec<Swing> {
    let mut turns: Vec<usize> = vec![0];
    // The furthest point since the last turn, and which way it lies.
    let mut far = 0;
    let mut way = 0.0f32;
    for i in 1..curve.len() {
        let from = *turns.last().unwrap();
        if way == 0.0 {
            if (curve[i] - curve[from]).abs() >= TURN {
                way = (curve[i] - curve[from]).signum();
                far = i;
            }
        } else if (curve[i] - curve[far]) * way > 0.0 {
            far = i;
        } else if (curve[far] - curve[i]) * way >= TURN {
            turns.push(far);
            way = -way;
            far = i;
        }
    }
    if way != 0.0 {
        turns.push(far);
    }
    turns.windows(2).map(|w| Swing { from: w[0] as f64 * STEP_S, to: w[1] as f64 * STEP_S, by: curve[w[1]] - curve[w[0]] }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A curve's swings go from turn to turn by turns, and a wavering
    /// smaller than a turn is none.
    #[test]
    fn a_wavering_is_no_swing() {
        assert!(swings(&[0.0, 0.2, 0.0, 0.3, 0.1]).is_empty());
        let s = swings(&[0.0, 1.0, 0.9, 2.0, 1.0, 0.0, 0.1, 3.0]);
        assert_eq!(s.iter().map(|s| s.by).collect::<Vec<f32>>(), vec![2.0, -2.0, 3.0]);
        assert_eq!((s[1].from, s[1].to), (3.0 * STEP_S, 5.0 * STEP_S));
    }
}
