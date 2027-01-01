//! A skill under way and a skill recharging: the two clocks every skill
//! runs on beside its endurance. The server starts each and sends it once,
//! whole, the moment it began on the game clock and its length
//! (`Event::Activate`, `Event::Recharge`); both sides count from there.

use std::{collections::HashMap, time::Duration};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{message::AbilityType, moment::{lasting, Moment}};

/// One use of a skill from the moment it began: what, on whom, and how
/// long until it lands. A skill that takes hold at once has no length.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Activation {
    pub ability: AbilityType,
    pub target: Option<Entity>,
    /// The moment it began, on the game clock
    pub began: Moment,
    pub length: Duration,
}

/// How long one settles as it begins what it stands still for: a skill, or a
/// gather or a build, which a step breaks off. A player's client holds its walk
/// keys released that long from the press, and the server asks nothing of a step
/// inside it: the walk under way at the press is still arriving then, and nothing
/// sent after the client's hold reaches the server sooner than this after it
/// began.
pub const SETTLE: Duration = Duration::from_millis(150);

impl Activation {
    /// Whether it keeps its player where it stands until it lands: each blow of
    /// a swing, and a skill, but of a build that keeps `kept` of its pace
    /// through its own (`ActorAttributes::pace_kept`). Its player turns as
    /// ever, goes on through the rest behind a blow, and a dash breaks out. A
    /// parry is made on the move.
    pub fn roots(&self, kept: f32) -> bool {
        kept <= 0.0 && self.ability != AbilityType::Parry
    }

    /// Whether its user has settled at `now`: asked for again from here on it
    /// is abandoned
    pub fn settled(&self, now: Moment) -> bool {
        now.since(self.began) >= SETTLE
    }

    /// The moment it lands
    pub fn ends(&self) -> Moment {
        self.began + self.length
    }

    /// How long until it lands at `now`, nothing once it has
    pub fn left(&self, now: Moment) -> Duration {
        now.until(self.ends())
    }

    /// How far through it stands at `now`, 0 as it begins to 1 as it lands
    pub fn progress(&self, now: Moment) -> f32 {
        if self.length.is_zero() {
            return 1.0;
        }
        (now.since(self.began).as_secs_f32() / self.length.as_secs_f32()).clamp(0.0, 1.0)
    }
}

/// The skill an actor is activating, None for one activating nothing.
/// Every actor holds one, so starting and ending a skill changes it in
/// place and whatever asks next in the same frame sees it.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Activating(pub Option<Activation>);

impl Activating {
    /// Whether a parry is under way, when its user can do nothing else, a
    /// dash included
    pub fn parries(&self) -> bool {
        self.0.is_some_and(|activation| activation.ability == AbilityType::Parry)
    }
}

/// Where an actor is in its cycle of blows: a player's swing
/// (`AbilityType::SWING`), or a creature's own
/// (`ActorIdentity::cycle`). They come in their one order and begin
/// again behind the last, and nothing chooses among them, so a foe that has
/// seen the cycle once knows what comes. A creature's goes on past a blow
/// broken off, which counts as struck and is rested from, and past one it
/// could not bring to bear ([`Cycle::pass`]); a player's swing
/// broken off starts from the first ([`Cycle::restart`]). The server keeps
/// every actor's, and a client its own player's.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Cycle(Option<Struck>);

/// The last blow struck of a cycle
#[derive(Clone, Copy, Debug, PartialEq)]
struct Struck {
    place: u8,
    lands: Moment,
    /// The share of its rest it is rested from (`damage::rests`)
    rests: f32,
}

impl Cycle {
    /// The next of `blows` and its place among them, at `now`: the one
    /// behind the last struck, or the first where none was, or where that
    /// landed longer than `lapses` ago
    pub fn next(&self, blows: &[AbilityType], now: Moment, lapses: Option<Duration>) -> Option<(u8, AbilityType)> {
        let last = self.0.filter(|last| lapses.is_none_or(|lapses| now.since(last.lands) <= lapses));
        let place = last.map_or(0, |last| (last.place as usize + 1) % blows.len().max(1));
        blows.get(place).map(|&blow| (place as u8, blow))
    }

    /// [`Cycle::next`] of a player's swing
    pub fn swing(&self, now: Moment, tuning: &crate::tuning::Tuning) -> (u8, AbilityType) {
        self.next(&AbilityType::SWING, now, Some(lasting(tuning.chain_secs))).unwrap_or((0, AbilityType::Cut))
    }

    /// The moment its user may strike the next of `blows`: once the last has
    /// landed and it has rested behind it (`Tuning::blow`)
    pub fn rested(&self, blows: &[AbilityType], tuning: &crate::tuning::Tuning) -> Moment {
        self.0.map_or(Moment::ZERO, |last| last.lands + rest(blows, last.place, last.rests, tuning))
    }

    /// Whether it has struck the last of `blows` and still rests behind it at
    /// `now`: the opening its foe waits for
    pub fn winded(&self, blows: &[AbilityType], now: Moment, tuning: &crate::tuning::Tuning) -> bool {
        self.0.is_some_and(|last| last.place as usize + 1 == blows.len()) && now < self.rested(blows, tuning)
    }

    /// Strikes the blow at `place`, which lands at `lands` and is rested from
    /// for `rests` of its rest
    pub fn strike(&mut self, place: u8, lands: Moment, rests: f32) {
        self.0 = Some(Struck { place, lands, rests });
    }

    /// Passes over the blow at `place` of `blows`, unstruck: there is nothing
    /// to rest from, and the next may come at `now`
    pub fn pass(&mut self, place: u8, blows: &[AbilityType], now: Moment, tuning: &crate::tuning::Tuning) {
        self.0 = Some(Struck { place, lands: now - rest(blows, place, 1.0, tuning), rests: 1.0 });
    }

    /// Breaks the cycle off: the next is the first
    pub fn restart(&mut self) {
        self.0 = None;
    }
}

/// How long the blow at `place` of `blows` is rested from, at `share` of its
/// rest
fn rest(blows: &[AbilityType], place: u8, share: f32, tuning: &crate::tuning::Tuning) -> Duration {
    lasting(blows.get(place as usize).and_then(|&blow| tuning.blow(blow)).map_or(0.0, |blow| blow.rest * share))
}

/// One skill's recharge: the moment it began, on the game clock, and how
/// long it runs.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Recharge {
    pub began: Moment,
    pub length: Duration,
}

impl Recharge {
    /// How long until the skill is ready at `now`, nothing once it is
    pub fn left(&self, now: Moment) -> Duration {
        now.until(self.began + self.length)
    }
}

/// Each of an actor's skills recharging, the last recharge each began. A
/// skill with none, or whose recharge has run, is ready.
#[derive(Clone, Component, Debug, Default)]
pub struct Recharges(HashMap<AbilityType, Recharge>);

impl Recharges {
    /// Starts `ability`'s recharge, in place of any it was in
    pub fn start(&mut self, ability: AbilityType, recharge: Recharge) {
        self.0.insert(ability, recharge);
    }

    /// How long until `ability` is ready at `now`, nothing once it is
    pub fn left(&self, ability: AbilityType, now: Moment) -> Duration {
        self.0.get(&ability).map_or(Duration::ZERO, |recharge| recharge.left(now))
    }

    pub fn is_ready(&self, ability: AbilityType, now: Moment) -> bool {
        self.left(ability, now).is_zero()
    }

    /// `ability`'s recharge as it last began, run out or not
    pub fn of(&self, ability: AbilityType) -> Option<Recharge> {
        self.0.get(&ability).copied()
    }
}

impl Recharges {
    /// Every skill whose recharge runs at `now`, or ran out no longer
    /// than `linger` before it
    pub fn counting(&self, now: Moment, linger: Duration) -> impl Iterator<Item = AbilityType> + '_ {
        self.0.iter().filter(move |(_, recharge)| now < recharge.began + recharge.length + linger).map(|(&ability, _)| ability)
    }
}

/// What the skill an actor has under way has had put into it, and the
/// skill queued behind it: the server's alone. Everything but `run` and
/// `parried` is of the one activation and starts over with the next.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Effort {
    /// The share of its cost its user paid in health, 0 to 1 (Exertion)
    pub paid: f32,
    /// How many queued skills ran unbroken before it, itself counted where
    /// it was queued (Cadence)
    pub chain: u8,
    /// Whether its user still holds its key: at its natural end it runs
    /// on to the hold's limit (Momentum)
    pub held: bool,
    /// Whether it has run on past its natural end, held
    pub stretched: bool,
    /// The length it began with, before any hold or setback
    pub natural: Duration,
    /// What setbacks have taken from it: added to its length before its
    /// natural end, taken from the hold after
    pub setback: Duration,
    /// The skill queued behind it, and whom on (Cadence)
    pub queued: Option<(AbilityType, Option<Entity>)>,
    /// Queued skills begun in a row with no interruption between
    pub run: u8,
    /// When a parry of its user's last stopped a blow, on the game clock: a
    /// load for a while (Orchestration)
    pub parried: Option<Moment>,
}

impl Effort {
    /// As a new activation of `natural` length finds it: nothing put in
    /// yet, the queue empty, the run and the last parry as they stood
    pub fn begun(&self, natural: Duration) -> Self {
        Self { natural, run: self.run, parried: self.parried, ..Self::default() }
    }

    /// How long `activation` has been held past its natural end at `now`,
    /// less what setbacks took: nothing before that end
    pub fn hold(&self, activation: &Activation, now: Moment) -> Duration {
        now.since(activation.began).saturating_sub(self.natural + self.setback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_goes_round_in_its_one_order_and_starts_over_where_it_is_broken() {
        use AbilityType::{Bite, Flurry, Rush};
        let tuning = crate::tuning::Tuning::DEFAULT;
        let pattern = [Bite, Bite, Flurry, Rush];
        let mut cycle = Cycle::default();
        let mut now = Moment::from_millis(5_000);
        let mut struck = Vec::new();
        for _ in 0..9 {
            let (place, blow) = cycle.next(&pattern, now, None).unwrap();
            assert!(now >= cycle.rested(&pattern, &tuning));
            cycle.strike(place, now, 1.0);
            struck.push(blow);
            assert!(now < cycle.rested(&pattern, &tuning), "it rests behind {blow:?}");
            assert_eq!(cycle.winded(&pattern, now, &tuning), blow == Rush, "and stands winded behind the last alone");
            // However long it waits for its foe, the order holds
            now = cycle.rested(&pattern, &tuning) + Duration::from_secs(30);
        }
        assert_eq!(struck, [Bite, Bite, Flurry, Rush, Bite, Bite, Flurry, Rush, Bite]);
        cycle.pass(3, &pattern, now, &tuning);
        assert_eq!((cycle.next(&pattern, now, None), cycle.winded(&pattern, now, &tuning)), (Some((0, Bite)), false), "past the last unstruck it is not winded");
        assert!(now >= cycle.rested(&pattern, &tuning), "nor rests");
        cycle.strike(2, now, 1.0);
        cycle.restart();
        assert_eq!(cycle.next(&pattern, now, None), Some((0, Bite)));
        assert_eq!(cycle.next(&[], now, None), None, "one with no blows has no next");
    }

    #[test]
    fn a_swing_goes_on_while_it_is_kept_up_and_starts_again_when_it_is_not() {
        let tuning = crate::tuning::Tuning::DEFAULT;
        let at = Moment::from_millis(5_000);
        let soon = at + Duration::from_secs_f32(tuning.chain_secs * 0.9);
        let late = at + Duration::from_secs_f32(tuning.chain_secs * 1.1);
        let mut cycle = Cycle::default();
        for (place, blow) in AbilityType::SWING.into_iter().enumerate() {
            assert_eq!(cycle.swing(soon, &tuning), (place as u8, blow));
            cycle.strike(place as u8, at, 1.0);
            assert_eq!(cycle.swing(late, &tuning), (0, AbilityType::Cut));
        }
        assert_eq!(cycle.swing(soon, &tuning), (0, AbilityType::Cut), "and again behind the last");
    }

    #[test]
    fn a_blow_is_rested_from_by_its_share_and_one_passed_over_not_at_all() {
        let tuning = crate::tuning::Tuning::DEFAULT;
        let at = Moment::from_millis(5_000);
        let rested = |rests: f32| {
            let mut cycle = Cycle::default();
            cycle.strike(0, at, rests);
            cycle.rested(&[AbilityType::Bite], &tuning)
        };
        assert!(at < rested(0.5) && rested(0.5) < rested(1.0) && rested(1.0) < rested(1.5));
    }

    #[test]
    fn a_recharge_locks_its_own_skill_until_it_runs_out() {
        let at = Moment::from_millis;
        let mut recharges = Recharges::default();
        assert!(recharges.is_ready(AbilityType::Frenzy, at(0)), "a skill never used is ready");
        recharges.start(AbilityType::Frenzy, Recharge { began: at(1_000), length: Duration::from_secs(3) });
        assert!(!recharges.is_ready(AbilityType::Frenzy, at(2_000)));
        assert!(recharges.is_ready(AbilityType::Overpower, at(2_000)), "and no other skill with it");
        assert!(recharges.left(AbilityType::Frenzy, at(3_000)) < recharges.left(AbilityType::Frenzy, at(2_000)), "it counts down");
        assert!(recharges.is_ready(AbilityType::Frenzy, at(4_000)));
    }

    #[test]
    fn a_blow_and_a_skill_root_their_player_but_for_one_that_moves_through_them_and_a_parry_no_one() {
        let under_way = |ability| Activation { ability, target: None, began: Moment::ZERO, length: Duration::from_secs(1) };
        for ability in [AbilityType::Overpower, AbilityType::Cut, AbilityType::Cleave] {
            assert!(under_way(ability).roots(0.0) && !under_way(ability).roots(0.6), "{ability:?}");
        }
        assert!(!under_way(AbilityType::Parry).roots(0.0));
    }

    /// However long it is kept up, a swing lets its player go between its blows,
    /// one that rests as little as a build can among them.
    #[test]
    fn a_swing_kept_up_has_a_gap_behind_each_of_its_blows() {
        let tuning = crate::tuning::Tuning::DEFAULT;
        let quickest = crate::systems::combat::damage::rests(&tuning, 1.0);
        let at = Moment::from_millis(5_000);
        for place in 0..AbilityType::SWING.len() {
            let mut cycle = Cycle::default();
            cycle.strike(place as u8, at, quickest);
            assert!(cycle.rested(&AbilityType::SWING, &tuning) > at, "{:?}", AbilityType::SWING[place]);
        }
    }

    #[test]
    fn an_activation_lands_its_length_after_it_began() {
        let activation = Activation { ability: AbilityType::Overpower, target: None, began: Moment::from_millis(500), length: Duration::from_millis(1_000) };
        assert_eq!(activation.ends(), Moment::from_millis(1_500));
        assert!(activation.progress(Moment::from_millis(1_000)) > activation.progress(Moment::from_millis(600)));
        assert_eq!(activation.left(Moment::from_millis(2_000)), Duration::ZERO, "nothing left once it has landed");
        assert!(!activation.settled(activation.began) && activation.settled(activation.began + SETTLE), "its user settles as it begins");
    }
}
