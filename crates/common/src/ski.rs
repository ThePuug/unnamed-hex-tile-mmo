//! The speed a skier carries. It is the one speed on the ground that outlasts
//! the key that made it, so the client and the server each work it out and
//! must hold the same: it is whole numbers throughout, which come out alike on
//! every machine, and takes a [`BEAT_MS`] at a time, so it is the same however
//! the time is sliced.

use crate::settings::Setting;
use serde::{Deserialize, Serialize};

/// How long a speed holds before the ground is asked again, in milliseconds.
/// Between two beats a skier goes at one speed, which is what the walk is
/// solved for.
pub const BEAT_MS: u8 = 25;

/// One, as speeds, grades and shares are counted here.
pub const ONE: i32 = 1 << 16;

/// The share of its run a skier skating uphill never falls under.
const CLIMB: i32 = ONE / 4;
/// The shares of its run a second a skier gains skating and loses braking.
const SKATES: i32 = ONE;
const BRAKES: i32 = 5 * ONE / 2;
/// The part of what bars its way that a skier loses of its speed in a beat.
const SCRAPES: i64 = 4;

/// What a skier does with its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Coasts,
    /// Pushes on, up to `Setting::SkiSkate`
    Skates,
    Brakes,
}

/// A skier's speed, and how far into its beat it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ski {
    /// In [`ONE`]ths of its own run
    speed: i32,
    beat_ms: u8,
}

/// `share` of `of`, both in [`ONE`]ths.
fn part(of: i32, share: i32) -> i32 {
    (of as i64 * share as i64 / ONE as i64) as i32
}

/// What a rate of `a_second` comes to in a beat.
fn beat(a_second: i32) -> i32 {
    (a_second as i64 * BEAT_MS as i64 / 1000) as i32
}

/// `share`, one at 1.0, in [`ONE`]ths.
pub fn counted(share: f32) -> i32 {
    (share * ONE as f32).round() as i32
}

impl Ski {
    /// Its speed, as a share of its run.
    pub fn pace(self) -> f32 {
        self.speed as f32 / ONE as f32
    }

    /// Milliseconds its speed holds for yet: none once its beat is out, and
    /// [`Ski::beats`] is due.
    pub fn holds_ms(self) -> u8 {
        BEAT_MS - self.beat_ms
    }

    /// The same `ms` on, no further than its beat.
    pub fn after(self, ms: u8) -> Ski {
        Ski { beat_ms: (self.beat_ms + ms).min(BEAT_MS), ..self }
    }

    /// Its beat begun again at the speed it has: in the air nothing changes it.
    pub fn flies(self) -> Ski {
        Ski { beat_ms: 0, ..self }
    }

    /// Its beat begun again on ground that climbs at `grade` the way it goes,
    /// [`ONE`] the steepest that is walked and under nought downhill, with
    /// `clear` of that way open to it. `set` reads a setting.
    pub fn beats(self, grade: i32, clear: i32, way: Way, set: impl Fn(Setting) -> i32) -> Ski {
        let share = |setting| (set(setting) as i64 * ONE as i64 / 100) as i32;
        let (pull, drag, top, skate) = (share(Setting::SkiPull), share(Setting::SkiDrag), share(Setting::SkiTop), share(Setting::SkiSkate));
        let mut speed = self.speed;
        // The air takes at the top speed what the steepest slope gives there
        let of_top = (speed as i64 * ONE as i64 / top as i64) as i32;
        let air = part((pull - drag).max(0), part(of_top, of_top));
        speed -= beat(part(pull, grade) + drag + air);
        match way {
            Way::Skates if speed < skate => speed = (speed + beat(SKATES)).min(skate),
            Way::Brakes => speed -= beat(BRAKES),
            _ => {}
        }
        let barred = ONE - clear.clamp(0, ONE);
        speed -= (speed as i64 * barred as i64 / (SCRAPES * ONE as i64)) as i32;
        Ski { speed: speed.max(if way == Way::Skates { CLIMB.min(skate) } else { 0 }), beat_ms: 0 }
    }

    /// A turn's step, which its edges take some of its speed for.
    pub fn carves(self, set: impl Fn(Setting) -> i32) -> Ski {
        Ski { speed: self.speed - (self.speed as i64 * set(Setting::SkiCarve) as i64 / 100) as i32, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skier's speed after `secs` on one grade.
    fn after(mut ski: Ski, grade: f32, way: Way, secs: u32) -> f32 {
        for _ in 0..secs * 1000 / BEAT_MS as u32 {
            ski = ski.beats(counted(grade), ONE, way, |setting| setting.default());
        }
        ski.pace()
    }

    fn going(pace: f32) -> Ski {
        Ski { speed: counted(pace), beat_ms: 0 }
    }

    #[test]
    fn it_runs_down_to_its_top_speed_and_comes_to_rest_on_the_flat() {
        let top = Setting::SkiTop.default() as f32 / 100.0;
        assert!((after(Ski::default(), -1.0, Way::Coasts, 60) - top).abs() < 0.02);
        assert!(after(going(top), 0.0, Way::Coasts, 4) > 0.5, "it carries over the flat");
        assert_eq!(after(going(top), 0.0, Way::Coasts, 60), 0.0);
        assert_eq!(after(Ski::default(), 0.0, Way::Coasts, 5), 0.0, "and none sets off by itself");
    }

    #[test]
    fn it_brakes_skates_and_climbs() {
        assert_eq!(after(going(3.0), -1.0, Way::Brakes, 5), 0.0, "a brake holds on the steepest");
        assert!((after(Ski::default(), 0.0, Way::Skates, 5) - Setting::SkiSkate.default() as f32 / 100.0).abs() < 0.02);
        assert!(after(Ski::default(), 1.0, Way::Skates, 5) > 0.2);
        assert!(after(going(3.0), -1.0, Way::Skates, 1) > 2.5, "skating never holds back one that is faster");
    }

    #[test]
    fn a_wall_and_a_turn_take_their_part() {
        let set = |setting: Setting| setting.default();
        let head_on = (0..20).fold(going(3.0), |ski, _| ski.beats(0, 0, Way::Coasts, set));
        assert!(head_on.pace() < 0.05, "{}", head_on.pace());
        let hairpin = (0..12).fold(going(3.0), |ski, _| ski.carves(set));
        assert!((1.5..2.6).contains(&hairpin.pace()), "{}", hairpin.pace());
    }

    /// The very numbers a mixed run comes to: a machine that gives others
    /// would have its skiers put right at every input. A change to the rates
    /// sets it again.
    #[test]
    fn a_run_has_one_fingerprint() {
        let mut ski = Ski::default();
        let mut print = 0xcbf2_9ce4_8422_2325u64;
        for n in 0..4000i32 {
            let way = [Way::Skates, Way::Coasts, Way::Coasts, Way::Brakes][(n / 97 % 4) as usize];
            ski = ski.beats((n * 7919) % (2 * ONE) - ONE - ONE / 4, ONE - (n * 31) % (ONE / 8), way, |setting| setting.default());
            if n % 11 == 0 {
                ski = ski.carves(|setting| setting.default());
            }
            print = (print ^ ski.speed as u64).wrapping_mul(0x100_0000_01b3);
        }
        assert_eq!(print, 0xf69c_8660_0f07_38b3, "{print:#x}");
    }
}
