//! What a player rides, each mount by what it declares ([`Kind::ride`]): how
//! fast it goes, how it turns, and the momentum it has, where it has any.
//! What moves a rider reads those and never which mount it is.
//!
//! A mount with momentum carries a speed of its own ([`Carry`]), which
//! outlasts the key that made it. The client and the server each work it out
//! and must hold the same: it is whole numbers throughout, which come out
//! alike on every machine, and takes a [`BEAT_MS`] at a time, so it is the
//! same however the time is sliced.

use crate::settings::Setting;
use serde::{Deserialize, Serialize};

/// A mount. A player has a first, got on from the ground, and a second, got on
/// by a press of the jump key in the air, off the first if it rides that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Horse,
    /// Ridden as a state of the air (`Air::Gliding`), which has its sink, and
    /// its end on the ground
    #[default]
    Glider,
    Skis,
}

/// What has a rider off its mount, but for its own asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dismount {
    /// A fight begun
    Fight,
    /// A skill of its own or a gather
    Busy,
    /// A blow that lands on it
    Struck,
    /// A bouncer
    Thrown,
    /// Its feet on the ground, on snow or off it
    Grounded { snow: bool },
}

/// What a mount declares of how it goes, each a setting in hundredths.
pub struct Ride {
    /// Its speed, against its rider's run: the one it goes at, or with
    /// momentum the most it comes to
    pub pace: Setting,
    /// How fast it turns, against its rider on foot
    pub turn: Setting,
    /// None for one that is at its speed at once, and stands at once
    pub momentum: Option<Gathers>,
}

/// How a mount with momentum gathers its speed and loses it.
pub struct Gathers {
    /// The speed it gains in a second down the steepest ground that is walked
    pub pull: Setting,
    /// The speed the ground takes of it in a second
    pub drag: Setting,
    /// The speed its rider pushes it to on the flat
    pub push: Setting,
    /// The share of its speed each step of a turn takes
    pub carve: Setting,
    /// The share of its blow on the ground a landing takes of its speed
    pub jar: Setting,
    /// The most a ramp adds to how high it jumps
    pub ramp: Setting,
    /// How long after the ground is gone from under it a jump is in time
    pub late: Setting,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Horse, Kind::Glider, Kind::Skis];

    /// The number a store keeps it by, given once and never again.
    pub fn id(self) -> u32 {
        match self {
            Kind::Horse => 1,
            Kind::Glider => 2,
            Kind::Skis => 3,
        }
    }

    pub fn of(id: u32) -> Option<Kind> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Horse => "Horse",
            Kind::Glider => "Glider",
            Kind::Skis => "Skis",
        }
    }

    /// What it does for its rider, and what has them off it.
    pub fn says(self) -> &'static str {
        match self {
            Kind::Horse => "Runs and swims. A fight, work or a bouncer has you off it.",
            Kind::Glider => "Carries you ahead as it sinks. The ground or a hit ends it.",
            Kind::Skis => "Keep your speed and gather more downhill. Off snow or at a hit, they come off.",
        }
    }

    /// Whether it is a second mount.
    pub fn is_second(self) -> bool {
        matches!(self, Kind::Glider | Kind::Skis)
    }

    /// Whether `by` has its rider off it.
    pub fn ends(self, by: Dismount) -> bool {
        match (self, by) {
            (_, Dismount::Busy | Dismount::Struck) => true,
            (kind, Dismount::Fight) => !kind.is_second(),
            (Kind::Horse, Dismount::Thrown) => true,
            (Kind::Glider | Kind::Skis, Dismount::Thrown) => false,
            (Kind::Horse, Dismount::Grounded { .. }) => false,
            (Kind::Glider, Dismount::Grounded { .. }) => true,
            (Kind::Skis, Dismount::Grounded { snow }) => !snow,
        }
    }

    pub fn ride(self) -> Ride {
        match self {
            Kind::Horse => Ride { pace: Setting::MountedPace, turn: Setting::MountedTurn, momentum: None },
            Kind::Glider => Ride { pace: Setting::GlidePace, turn: Setting::GlideTurn, momentum: None },
            Kind::Skis => Ride {
                pace: Setting::SkiTop,
                turn: Setting::SkiTurn,
                momentum: Some(Gathers { pull: Setting::SkiPull, drag: Setting::SkiDrag, push: Setting::SkiPush, carve: Setting::SkiCarve, jar: Setting::SkiJar, ramp: Setting::SkiRamp, late: Setting::SkiLate }),
            },
        }
    }

    /// The body that carries the rider, by the stem of its rig under
    /// `actors/`: none for one its rider wears, who stands on its own.
    pub fn body(self) -> Option<&'static str> {
        match self {
            Kind::Horse => Some("horse"),
            Kind::Glider | Kind::Skis => None,
        }
    }
}

/// How long a carried speed holds before the ground is asked again, in
/// milliseconds. Between two beats a rider goes at one speed, which is what
/// the walk is solved for.
pub const BEAT_MS: u8 = 25;

/// One, as speeds, grades and shares are counted here.
pub const ONE: i32 = 1 << 16;

/// The share of its run a rider pushing uphill never falls under.
const CLIMB: i32 = ONE / 4;
/// The shares of its run a second a rider gains pushing and loses braking.
const PUSHES: i32 = ONE;
const BRAKES: i32 = 5 * ONE / 2;
/// How much faster the ground must fall away under a rider than it went, for it
/// to leave it: a grade by a speed. Under that it is held down, or it would
/// hop at every fold of the ground.
const LIFTS: i32 = ONE / 2;
/// How steep [`ONE`]'s grade is, a height to a distance, in [`ONE`]ths: the
/// tangent of 34 degrees, as `grid::RISE` has it.
const STEEPEST: i64 = 44_205;
/// The part of what bars its way that a rider loses of its speed in a beat.
const SCRAPES: i64 = 4;

/// What a rider does with its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Coasts,
    Pushes,
    Brakes,
}

/// A mount's momentum as the settings have it, each in [`ONE`]ths but `late`,
/// in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Momentum {
    top: i32,
    pull: i32,
    drag: i32,
    push: i32,
    carve: i32,
    jar: i32,
    ramp: i32,
    late: u8,
}

impl Momentum {
    /// That of `kind`, by `set`, which reads a setting; none where it has none.
    pub fn of(kind: Kind, set: impl Fn(Setting) -> i32) -> Option<Momentum> {
        let ride = kind.ride();
        let share = |setting| (set(setting) as i64 * ONE as i64 / 100) as i32;
        ride.momentum.map(|of| Momentum { top: share(ride.pace), pull: share(of.pull), drag: share(of.drag), push: share(of.push), carve: share(of.carve), jar: share(of.jar), ramp: share(of.ramp), late: set(of.late).clamp(0, u8::MAX as i32) as u8 })
    }

    /// The most a ramp adds to how high it jumps, as a share of that.
    pub fn ramp(self) -> f32 {
        self.ramp as f32 / ONE as f32
    }
}

/// The speed a rider carries, and how far into its beat it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carry {
    /// In [`ONE`]ths of its own run
    speed: i32,
    beat_ms: u8,
    /// How the ground climbed the way it went as its last beat ended: none in
    /// the air, and since it turned, for a slope turned down is no edge
    grade: Option<i32>,
    /// How long ago the ground was gone from under it unasked, while a jump is
    /// still in time
    slipped_ms: Option<u8>,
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

impl Carry {
    /// Carried at `percent` hundredths of its run.
    pub fn at(percent: i32) -> Carry {
        Carry { speed: (percent as i64 * ONE as i64 / 100) as i32, ..Carry::default() }
    }

    /// Its speed, as a share of its run.
    pub fn pace(self) -> f32 {
        self.speed as f32 / ONE as f32
    }

    /// Milliseconds its speed holds for yet: none once its beat is out, and
    /// [`Carry::beats`] is due.
    pub fn holds_ms(self) -> u8 {
        BEAT_MS - self.beat_ms
    }

    /// The same `ms` on, no further than its beat.
    pub fn after(self, by: Momentum, ms: u8) -> Carry {
        let slipped_ms = self.slipped_ms.map(|since| since.saturating_add(ms)).filter(|&since| since < by.late);
        Carry { beat_ms: (self.beat_ms + ms).min(BEAT_MS), slipped_ms, ..self }
    }

    /// Its beat begun again at the speed it has: in the air nothing changes it.
    /// As it leaves ground it was climbing, what of its speed goes up is no
    /// more speed ahead, or a ramp would give it some.
    pub fn flies(self) -> Carry {
        Carry { speed: self.ahead(), beat_ms: 0, grade: None, ..self }
    }

    /// What of its speed goes ahead once it is off the ground: all of it, but
    /// off a climb the cosine of that.
    fn ahead(self) -> i32 {
        let (one, slope) = (ONE as i64, self.grade.unwrap_or(0).max(0) as i64 * STEEPEST / ONE as i64);
        (self.speed as i64 * one / (one * one + slope * slope).isqrt()) as i32
    }

    /// Whether the ground, climbing at `grade` from here, falls away from under
    /// it: over a crest, off a ramp's end, from the flat onto a slope.
    pub fn lifts(self, grade: i32) -> bool {
        self.grade.is_some_and(|was| part(was - grade, self.speed) > LIFTS)
    }

    /// The same with the ground gone from under it, unasked.
    pub fn slips(self, by: Momentum) -> Carry {
        Carry { slipped_ms: (by.late > 0).then_some(0), ..self }
    }

    /// Whether the ground is gone from under it so lately that a jump is still
    /// from there.
    pub fn may_jump(self) -> bool {
        self.slipped_ms.is_some()
    }

    /// The same in a jump of its own.
    pub fn jumps(self) -> Carry {
        Carry { slipped_ms: None, ..self }
    }

    /// Come down on ground that climbs at `grade` the way it goes, falling at
    /// `falls` in its run's [`ONE`]ths. It goes on by what of its fall lies along
    /// the ground, which quickens it down a slope and slows it up one, less a
    /// share of what struck the ground. One that comes down as the ground does,
    /// or falls not at all, goes on as it was, for a slope come onto on its skis
    /// takes nothing of it at once either. No faster than `by` has it go unless
    /// it was.
    pub fn lands(self, by: Momentum, grade: i32, falls: i32) -> Carry {
        let one = ONE as i64;
        let (ahead, slope) = (self.speed as i64, grade as i64 * STEEPEST / one);
        let tilt = one + slope * slope / one;
        let (along, struck) = if slope > 0 {
            let down = falls.max(0) as i64;
            (ahead - down * slope / tilt, down)
        } else {
            let down = falls as i64;
            ((ahead - down * slope / one) * one / tilt, (down + ahead * slope / one).abs())
        };
        let speed = (along - struck * by.jar as i64 / one).clamp(0, ahead.max(by.top as i64)) as i32;
        Carry { speed, grade: None, slipped_ms: None, ..self }
    }

    /// How fast it goes up if it leaves the ground here, a share of its run
    /// where [`ONE`]'s grade climbs as far as it goes, and under nought down.
    pub fn climbs(self) -> f32 {
        self.grade.map_or(0.0, |grade| part(grade, self.ahead()) as f32 / ONE as f32)
    }

    /// Its beat begun again under `by` on ground that climbs at `grade` the way
    /// it goes, [`ONE`] the steepest that is walked and under nought downhill,
    /// with `clear` of that way open to it.
    pub fn beats(self, by: Momentum, grade: i32, clear: i32, way: Way) -> Carry {
        let mut speed = self.speed;
        // The air takes at the top speed what the steepest slope gives there
        let of_top = (speed as i64 * ONE as i64 / by.top as i64) as i32;
        let air = part((by.pull - by.drag).max(0), part(of_top, of_top));
        speed -= beat(part(by.pull, grade) + by.drag + air);
        match way {
            Way::Pushes if speed < by.push => speed = (speed + beat(PUSHES)).min(by.push),
            Way::Brakes => speed -= beat(BRAKES),
            _ => {}
        }
        let barred = ONE - clear.clamp(0, ONE);
        speed -= (speed as i64 * barred as i64 / (SCRAPES * ONE as i64)) as i32;
        Carry { speed: speed.max(if way == Way::Pushes { CLIMB.min(by.push) } else { 0 }), beat_ms: 0, grade: Some(grade), slipped_ms: None }
    }

    /// A turn's step, which takes some of its speed.
    pub fn carves(self, by: Momentum) -> Carry {
        Carry { speed: self.speed - part(self.speed, by.carve), grade: None, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skis() -> Momentum {
        Momentum::of(Kind::Skis, |setting| setting.default()).unwrap()
    }

    /// A rider's speed on skis after `secs` on one grade.
    fn after(mut carry: Carry, grade: f32, way: Way, secs: u32) -> f32 {
        for _ in 0..secs * 1000 / BEAT_MS as u32 {
            carry = carry.beats(skis(), counted(grade), ONE, way);
        }
        carry.pace()
    }

    fn going(pace: f32) -> Carry {
        Carry { speed: counted(pace), ..Carry::default() }
    }

    #[test]
    fn it_runs_down_to_its_top_speed_and_comes_to_rest_on_the_flat() {
        let top = Setting::SkiTop.default() as f32 / 100.0;
        assert!((after(Carry::default(), -1.0, Way::Coasts, 60) - top).abs() < 0.02);
        assert!(after(going(top), 0.0, Way::Coasts, 4) > 0.5, "it carries over the flat");
        assert_eq!(after(going(top), 0.0, Way::Coasts, 60), 0.0);
        assert_eq!(after(Carry::default(), 0.0, Way::Coasts, 5), 0.0, "and none sets off by itself");
    }

    #[test]
    fn it_brakes_skates_and_climbs() {
        assert_eq!(after(going(3.0), -1.0, Way::Brakes, 5), 0.0, "a brake holds on the steepest");
        assert!((after(Carry::default(), 0.0, Way::Pushes, 5) - Setting::SkiPush.default() as f32 / 100.0).abs() < 0.02);
        assert!(after(Carry::default(), 1.0, Way::Pushes, 5) > 0.2);
        assert!(after(going(3.0), -1.0, Way::Pushes, 1) > 2.5, "skating never holds back one that is faster");
    }

    #[test]
    fn a_wall_and_a_turn_take_their_part() {
        let head_on = (0..20).fold(going(3.0), |carry, _| carry.beats(skis(), 0, 0, Way::Coasts));
        assert!(head_on.pace() < 0.05, "{}", head_on.pace());
        let hairpin = (0..12).fold(going(3.0), |carry, _| carry.carves(skis()));
        assert!((1.5..2.6).contains(&hairpin.pace()), "{}", hairpin.pace());
    }

    #[test]
    fn it_leaves_ground_that_falls_away_faster_than_it_goes() {
        let on = |pace: f32, was: f32| going(pace).beats(skis(), counted(was), ONE, Way::Coasts);
        assert!(on(2.0, 0.0).lifts(counted(-0.8)), "from the flat onto a slope");
        assert!(on(2.0, 0.6).lifts(0), "off a ramp's end");
        assert!(!on(2.0, 0.0).lifts(counted(-0.1)) && !on(0.4, 0.0).lifts(-ONE), "not over a fold, nor slowly");
        assert!(!on(2.0, -0.8).lifts(0), "nor at a slope's foot");
        assert!(!on(2.0, 0.0).carves(skis()).lifts(-ONE), "nor turning down a slope");
        assert!(!on(2.0, 0.6).flies().lifts(-ONE), "nor as it lands");
    }

    #[test]
    fn a_ramp_gives_it_no_speed() {
        for (pace, grade) in [(1.5, 0.4), (2.0, 1.0), (3.3, 1.0)] {
            let on = Carry { grade: Some(counted(grade)), ..going(pace) };
            let (up, off) = (on.climbs() * STEEPEST as f32 / ONE as f32, on.flies());
            assert!((up.hypot(off.pace()) - pace).abs() < 0.001, "{pace} up {grade}: {up} up and {} ahead", off.pace());
            assert!((up / off.pace() - grade * STEEPEST as f32 / ONE as f32).abs() < 0.001, "and it leaves the way the ramp points");
            assert_eq!(off.flies(), off, "once");
        }
        let down = Carry { grade: Some(-ONE), ..going(2.0) };
        assert_eq!(down.flies().pace(), 2.0, "off a slope it was going down it keeps its speed ahead");
    }

    #[test]
    fn a_landing_turns_a_fall_along_the_ground() {
        let after = |grade: f32, falls: f32| going(2.0).lands(skis(), counted(grade), counted(falls)).pace();
        assert_eq!(after(0.0, 0.0), 2.0);
        assert!((1.5..2.0).contains(&after(0.0, 1.5)), "flat, it is jarred: {}", after(0.0, 1.5));
        let with = 2.0 * STEEPEST as f32 / ONE as f32;
        assert!((after(-1.0, with) - 2.0).abs() < 0.01, "down as the slope goes it loses nothing: {}", after(-1.0, with));
        assert!(after(-1.0, 3.0) > 2.1, "a long fall down a slope quickens it: {}", after(-1.0, 3.0));
        assert!((0.8..1.5).contains(&after(1.0, 1.0)), "a hop up one slows it: {}", after(1.0, 1.0));
        assert_eq!(after(1.0, 0.0), 2.0, "and coming onto one takes nothing");
        assert!(after(1.0, 1.5) < after(0.3, 1.5) && after(0.3, 1.5) < after(0.0, 1.5), "the steeper the more");
        assert_eq!(after(1.0, 4.0), 0.0, "and a long fall against one stops it");
        assert!(after(-1.0, 40.0) <= Setting::SkiTop.default() as f32 / 100.0);
    }

    #[test]
    fn a_jump_is_in_time_for_a_moment_after_the_ground_is_gone() {
        let by = skis();
        let slipped = going(2.0).slips(by);
        assert!(!going(2.0).may_jump() && slipped.after(by, 100).may_jump());
        assert!(!slipped.after(by, 100).after(by, 100).may_jump() && !slipped.jumps().may_jump());
        assert!(!going(2.0).slips(Momentum { late: 0, ..by }).may_jump());
    }

    /// The very numbers a mixed run comes to: a machine that gives others
    /// would have its riders put right at every input. The rates are its own,
    /// so the settings may be tuned.
    #[test]
    fn a_run_has_one_fingerprint() {
        let by = Momentum { top: 33 * ONE / 10, pull: 6 * ONE / 5, drag: 9 * ONE / 50, push: 4 * ONE / 5, carve: 3 * ONE / 100, ..skis() };
        let mut carry = Carry::default();
        let mut print = 0xcbf2_9ce4_8422_2325u64;
        for n in 0..4000i32 {
            let way = [Way::Pushes, Way::Coasts, Way::Coasts, Way::Brakes][(n / 97 % 4) as usize];
            carry = carry.beats(by, (n * 7919) % (2 * ONE) - ONE - ONE / 4, ONE - (n * 31) % (ONE / 8), way);
            if n % 11 == 0 {
                carry = carry.carves(by);
            }
            print = (print ^ carry.speed as u64).wrapping_mul(0x100_0000_01b3);
        }
        assert_eq!(print, 0x610e_7bc3_a3bf_e44c, "{print:#x}");
    }
}
