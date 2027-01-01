use common::mount::{Dismount, Kind, Momentum};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    message::AbilityType,
    settings::{Setting, Settings},
};

/// The timed effects on an actor: what slows or holds it, the block it
/// has up, and the one stance it holds. Each slow or hold is a share of
/// its speed, and its pace is all of them together: every caller of the
/// physics takes it through [`Status::pace_of`] and
/// [`Status::turn_pace_of`], so the server, the owner's prediction and
/// every remote simulation agree. Every effect scales the walk and the
/// turn alike but the horse, which runs faster and turns slower. At no
/// pace, a root or a hold, an actor neither walks nor turns; a hold stops
/// more: a held actor does not jump, swing or use a skill either
/// ([`Status::holds`]).
///
/// Every actor has one, all of it unset on one nothing has touched
/// (`ActorAttributes` brings it): what changes it changes it in place.
/// The server sends the whole of it whenever an ability changes it, and
/// both sides count its timed effects down, so a client moves an actor at
/// the pace the server does without waiting on word that an effect ended.
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Status {
    /// Slowed: held to `pace` of its speed for `remaining` seconds
    /// ([`Status::slow`]). The server works `pace` out from its tuning and
    /// sends it, so a client holds none of the tuning.
    pub slow: Option<Timed>,
    /// Rooted, a slow to nothing: it can neither move nor turn, and swings
    /// and activates as ever ([`Status::root`])
    pub root: Option<Timed>,
    /// Held in place, by a stun or for as long as a drag slides it
    /// ([`Status::hold`])
    pub held: Option<Timed>,
    /// Held to a walk (`Setting::BurdenedPace`): a player carrying past the
    /// bag's burden limit, an NPC strolling with nothing to fight
    pub burden: bool,
    /// Walking home, an NPC whose leash broke: until it is there it takes
    /// no target, and regains `systems::combat::resources::RETURNING_HEALTH_REGEN`
    /// health a second
    pub returning: bool,
    /// The stacks of bleed on it, whoever laid them: the server's count,
    /// sent as it changes
    pub bleeds: u8,
    /// What it rides, which has a speed, a turn and may have a momentum of
    /// its own (`common::mount`), until something ends the ride
    /// (`Kind::ends`) or it glides
    pub mounted: Option<Kind>,
    /// The second mount it has with it, which a press of the jump key in the
    /// air has it on. Unbuilt: a slot of its equipment to hold it
    pub second: Kind,
    /// Struck lately: it gets on no second mount, and glides under none, for
    /// `remaining` seconds ([`Status::shake`]); its `pace` is unused
    pub shaken: Option<Timed>,
    /// Pinned: no skill of its own that is only a move, for `remaining`
    /// seconds ([`Status::pin`]); its `pace` is unused
    pub pinned: Option<Timed>,
    /// A block up: the attacks it still stops, whole
    pub block: Option<Block>,
    /// A Perfect Stride under way: it runs at `pace` of its speed, above
    /// whole
    pub perfect_stride: Option<Timed>,
    /// A Bloodlust under way: `pace` of the damage its attacks land comes
    /// back to it as health, for `remaining` seconds
    pub bloodlust: Option<Timed>,
    /// A Brace under way: no hold, slow, root or pin a foe lays on it
    /// takes, and no drag moves it, for `remaining` seconds
    /// ([`Status::is_braced`]); its `pace` is unused
    pub braced: Option<Timed>,
    /// A Surge under way: each tile it moves adds `pace` more to its next
    /// skill strike, for `remaining` seconds or until that strike spends it
    pub surge: Option<Timed>,
    /// A Vigil under way: every attack from outside its arc is blocked, for
    /// `remaining` seconds ([`Status::is_vigilant`]); its `pace` is unused
    pub vigil: Option<Timed>,
    /// A Lurk under way: no foe beyond its reach sees it, for `remaining`
    /// seconds or until it attacks (`targeting::unseen`), and a skill
    /// struck out of it lands `pace` harder
    pub lurk: Option<Timed>,
    /// Flow's capstone: it moves at `pace` of its speed, above whole, for
    /// the `remaining` seconds of the skill it is activating
    pub flow: Option<Timed>,
}

/// An effect that lasts `remaining` seconds at `pace` of the actor's speed.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Timed {
    pub pace: f32,
    pub remaining: f32,
}

impl Timed {
    fn pace(slot: Option<Timed>) -> f32 {
        slot.filter(|timed| timed.remaining > 0.0).map_or(1.0, |timed| timed.pace)
    }
}

/// A block a skill put up: it stops the next `attacks` attacks on its user
/// within `remaining` seconds, each whole, with all it carried.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Block {
    /// The skill that put it up, which says what a blocked attack's
    /// striker takes
    pub ability: AbilityType,
    pub attacks: u8,
    pub remaining: f32,
    /// What its skill does to a blocked attack's striker: seconds of a
    /// Clash's stun, the share of the blow a Counter strikes back for
    pub power: f32,
}

/// The stances, one skill each: an actor holds one at a time
/// ([`Status::take`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stance {
    PerfectStride,
    Bloodlust,
    Brace,
    Surge,
    Vigil,
    Lurk,
}

impl Stance {
    pub const ALL: [Stance; 6] = [Stance::PerfectStride, Stance::Bloodlust, Stance::Brace, Stance::Surge, Stance::Vigil, Stance::Lurk];

    /// The stance `ability` takes, for a stance's skill
    pub fn of(ability: AbilityType) -> Option<Stance> {
        match ability {
            AbilityType::PerfectStride => Some(Stance::PerfectStride),
            AbilityType::Bloodlust => Some(Stance::Bloodlust),
            AbilityType::Brace => Some(Stance::Brace),
            AbilityType::Surge => Some(Stance::Surge),
            AbilityType::Vigil => Some(Stance::Vigil),
            AbilityType::Lurk => Some(Stance::Lurk),
            _ => None,
        }
    }
}

impl Status {
    /// Has it off what it rides where `by` ends that.
    pub fn dismount(&mut self, by: Dismount) {
        self.mounted = self.mounted.filter(|kind| !kind.ends(by));
    }

    /// The share of its speed the actor moves at under every effect on it: of
    /// the speed it carries, where what it rides has momentum
    /// ([`Status::momentum`])
    pub fn pace(&self, settings: &Settings) -> f32 {
        self.effects(settings) * self.mounted.map(Kind::ride).filter(|ride| ride.momentum.is_none()).map_or(1.0, |ride| settings.share(ride.pace))
    }

    /// The pace of an actor with `status`, whole with none
    pub fn pace_of(status: Option<&Status>, settings: &Settings) -> f32 {
        status.map_or(1.0, |status| status.pace(settings))
    }

    /// The momentum of what it rides, where that has any
    pub fn momentum(&self, settings: &Settings) -> Option<Momentum> {
        Momentum::of(self.mounted?, |setting| settings.get(setting))
    }

    /// The share of its turn the actor keeps under every effect on it
    pub fn turn_pace(&self, settings: &Settings) -> f32 {
        self.effects(settings) * self.mounted.map_or(1.0, |kind| settings.share(kind.ride().turn))
    }

    /// The turn pace of an actor with `status`, whole with none
    pub fn turn_pace_of(status: Option<&Status>, settings: &Settings) -> f32 {
        status.map_or(1.0, |status| status.turn_pace(settings))
    }

    /// Every effect that scales the walk and the turn alike
    fn effects(&self, settings: &Settings) -> f32 {
        let burden = if self.burden { settings.share(Setting::BurdenedPace) } else { 1.0 };
        Timed::pace(self.slow) * Timed::pace(self.root) * Timed::pace(self.perfect_stride) * Timed::pace(self.flow) * Timed::pace(self.held) * burden
    }

    /// The place `stance` is kept in
    fn stance_mut(&mut self, stance: Stance) -> &mut Option<Timed> {
        match stance {
            Stance::PerfectStride => &mut self.perfect_stride,
            Stance::Bloodlust => &mut self.bloodlust,
            Stance::Brace => &mut self.braced,
            Stance::Surge => &mut self.surge,
            Stance::Vigil => &mut self.vigil,
            Stance::Lurk => &mut self.lurk,
        }
    }

    /// What is left of `stance` on it, if it holds it now
    pub fn stance(&self, stance: Stance) -> Option<Timed> {
        let slot = match stance {
            Stance::PerfectStride => self.perfect_stride,
            Stance::Bloodlust => self.bloodlust,
            Stance::Brace => self.braced,
            Stance::Surge => self.surge,
            Stance::Vigil => self.vigil,
            Stance::Lurk => self.lurk,
        };
        slot.filter(|timed| timed.remaining > 0.0)
    }

    /// The stance it holds now, if any
    pub fn held_stance(&self) -> Option<Stance> {
        Stance::ALL.into_iter().find(|&stance| self.stance(stance).is_some())
    }

    /// Takes `stance` as `timed` has it, ending the one it held: an actor
    /// holds one stance at a time
    pub fn take(&mut self, stance: Stance, timed: Timed) {
        for other in Stance::ALL {
            *self.stance_mut(other) = None;
        }
        *self.stance_mut(stance) = Some(timed);
    }

    /// Whether a Perfect Stride holds now
    pub fn is_striding(&self) -> bool {
        self.stance(Stance::PerfectStride).is_some()
    }

    /// Whether the actor is held in place now
    pub fn is_held(&self) -> bool {
        self.held.is_some_and(|held| held.remaining > 0.0)
    }

    /// The status with every effect ended, as a body stands again with it:
    /// what its bag weighs stays, and the second mount it has with it
    pub fn ended(&self) -> Status {
        Status { burden: self.burden, second: self.second, ..default() }
    }

    /// Whether an actor with `status` is held in place now: it neither
    /// moves, turns, jumps, swings nor uses a skill.
    pub fn holds(status: Option<&Status>) -> bool {
        status.is_some_and(Status::is_held)
    }

    /// Whether a Lurk holds now: no foe beyond its reach sees it
    pub fn is_lurking(&self) -> bool {
        self.stance(Stance::Lurk).is_some()
    }

    /// Whether a Vigil holds now: every attack from outside its arc is
    /// blocked
    pub fn is_vigilant(&self) -> bool {
        self.stance(Stance::Vigil).is_some()
    }

    /// The share more each tile it has moved adds to its next skill strike
    /// now: a Surge's, none without one
    pub fn surging(&self) -> f32 {
        self.stance(Stance::Surge).map_or(0.0, |surge| surge.pace)
    }

    /// Whether a Brace holds now: nothing a foe lays on it holds or moves it
    pub fn is_braced(&self) -> bool {
        self.stance(Stance::Brace).is_some()
    }

    /// The share of the damage its attacks land that comes back to it as
    /// health now: a Bloodlust's, none without one
    pub fn lifesteal(&self) -> f32 {
        self.stance(Stance::Bloodlust).map_or(0.0, |bloodlust| bloodlust.pace)
    }

    /// The block it has up now, if it still stops an attack
    pub fn blocking(&self) -> Option<Block> {
        self.block.filter(|block| block.attacks > 0 && block.remaining > 0.0)
    }

    /// Stops one attack with the block it has up, and returns the block as
    /// it stood; None with none up, where the attack lands
    pub fn stop(&mut self) -> Option<Block> {
        let block = self.blocking()?;
        self.block = Some(Block { attacks: block.attacks - 1, ..block }).filter(|left| left.attacks > 0);
        Some(block)
    }

    /// Holds the actor for `seconds`, or for what a hold already on it has
    /// left where that is longer: a short hold never cuts a long one. A
    /// braced actor takes none. Returns whether it took.
    pub fn hold(&mut self, seconds: f32) -> bool {
        if self.is_braced() {
            return false;
        }
        let left = self.held.map_or(0.0, |held| held.remaining);
        self.held = Some(Timed { pace: 0.0, remaining: seconds.max(left) });
        true
    }

    /// Whether the actor is slowed or rooted now
    pub fn is_slowed(&self) -> bool {
        [self.slow, self.root].iter().flatten().any(|timed| timed.remaining > 0.0)
    }

    /// Roots the actor for `seconds`, or for what a root already on it has
    /// left where that is longer. A braced actor takes none.
    pub fn root(&mut self, seconds: f32) {
        if self.is_braced() {
            return;
        }
        let left = self.root.map_or(0.0, |root| root.remaining);
        self.root = Some(Timed { pace: 0.0, remaining: seconds.max(left) });
    }

    /// Slows the actor to `pace` for `seconds`. Slows stack: one laid over
    /// another holds it to both together, no deeper than `floor`, for the
    /// longer of the two. A braced actor takes none.
    pub fn slow(&mut self, pace: f32, seconds: f32, floor: f32) {
        if self.is_braced() {
            return;
        }
        let (held, left) = self.slow.filter(|slow| slow.remaining > 0.0).map_or((1.0, 0.0), |slow| (slow.pace, slow.remaining));
        self.slow = Some(Timed { pace: (pace * held).max(floor.min(pace)), remaining: seconds.max(left) });
    }

    /// Whether it was struck too lately to get on its second mount
    pub fn is_shaken(&self) -> bool {
        self.shaken.is_some_and(|shaken| shaken.remaining > 0.0)
    }

    /// Strikes it off what it rides and keeps it off its second mount for
    /// `seconds` from now.
    pub fn shake(&mut self, seconds: f32) {
        self.dismount(Dismount::Struck);
        self.shaken = Some(Timed { pace: 1.0, remaining: seconds });
    }

    /// Whether it is pinned now: no skill that is only a move
    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some_and(|pinned| pinned.remaining > 0.0)
    }

    /// Pins the actor for `seconds`, or for what a pin already on it has left
    /// where that is longer. A braced actor takes none.
    pub fn pin(&mut self, seconds: f32) {
        if self.is_braced() {
            return;
        }
        let left = self.pinned.map_or(0.0, |pinned| pinned.remaining);
        self.pinned = Some(Timed { pace: 1.0, remaining: seconds.max(left) });
    }

    /// Counts the timed effects down by `dt` seconds, dropping spent ones.
    /// Returns whether any was counting.
    pub fn tick(&mut self, dt: f32) -> bool {
        let mut counted = false;
        for slot in [&mut self.slow, &mut self.root, &mut self.held, &mut self.shaken, &mut self.pinned, &mut self.perfect_stride, &mut self.bloodlust, &mut self.braced, &mut self.surge, &mut self.vigil, &mut self.lurk, &mut self.flow] {
            if let Some(timed) = slot {
                timed.remaining -= dt;
                if timed.remaining <= 0.0 {
                    *slot = None;
                }
                counted = true;
            }
        }
        if let Some(block) = &mut self.block {
            block.remaining -= dt;
            if block.remaining <= 0.0 {
                self.block = None;
            }
            counted = true;
        }
        counted
    }
}

/// Counts every actor's timed effects down, on the server and on each
/// client alike.
pub fn tick_status(mut query: Query<&mut Status>, time: Res<Time>) {
    let dt = time.delta_secs();
    for mut status in &mut query {
        // An idle status is left unchanged, so what waits on a change to
        // one is not woken every tick
        if status.bypass_change_detection().tick(dt) {
            status.set_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_wears_off_on_its_own() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_systems(Update, tick_status);
        let mut alone = Status::default();
        alone.root(1.0);
        let rooted = app.world_mut().spawn(alone).id();
        let blocking = app.world_mut().spawn(Status { block: Some(Block { ability: AbilityType::Clash, attacks: 1, remaining: 1.0, power: 0.0 }), ..default() }).id();
        for _ in 0..3 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
            app.update();
        }
        assert!(app.world().get::<Status>(rooted).unwrap().root.is_none(), "a root with nothing beside it");
        assert!(app.world().get::<Status>(blocking).unwrap().block.is_none(), "and a block that stopped nothing");
    }

    #[test]
    fn slows_stack_down_to_a_floor_and_last_the_longer() {
        let settings = Settings::default();
        let mut status = Status::default();
        status.slow(0.8, 1.0, 0.25);
        let one = status.pace(&settings);
        status.slow(0.8, 3.0, 0.25);
        assert!(status.pace(&settings) < one, "a second slow deepens the first");
        assert_eq!(status.slow.unwrap().remaining, 3.0, "and the two last the longer");
        for _ in 0..20 {
            status.slow(0.8, 1.0, 0.25);
        }
        assert_eq!(status.pace(&settings), 0.25, "no deeper than the floor");
        status.tick(3.0);
        assert_eq!(status.pace(&settings), 1.0, "it runs out");
    }

    #[test]
    fn a_perfect_stride_runs_its_user_faster_until_it_runs_out() {
        let settings = Settings::default();
        let mut status = Status { perfect_stride: Some(Timed { pace: 1.25, remaining: 1.0 }), ..default() };
        assert!(status.is_striding() && status.pace(&settings) > 1.0);
        status.tick(1.0);
        assert!(!status.is_striding() && status.pace(&settings) == 1.0, "spent, it runs at its own pace");
    }

    #[test]
    fn every_effect_adjusts_the_one_pace() {
        let settings = Settings::default();
        let slowed = Status { slow: Some(Timed { pace: 0.8, remaining: 1.0 }), ..default() };
        let striding = Status { perfect_stride: Some(Timed { pace: 1.2, remaining: 1.0 }), ..default() };
        let both = Status { slow: slowed.slow, perfect_stride: striding.perfect_stride, ..default() };
        assert!(slowed.pace(&settings) < 1.0 && striding.pace(&settings) > 1.0);
        assert!((both.pace(&settings) - slowed.pace(&settings) * striding.pace(&settings)).abs() < 1e-6, "effects multiply");
        let burdened = Status { burden: true, ..both };
        assert!(burdened.pace(&settings) < both.pace(&settings));
        assert_eq!(burdened.turn_pace(&settings), burdened.pace(&settings), "an effect slows the turn as it does the walk");
        let mounted = Status { mounted: Some(Kind::Horse), ..both };
        assert!(mounted.pace(&settings) > both.pace(&settings), "the horse runs faster");
        assert!(mounted.turn_pace(&settings) < both.turn_pace(&settings), "and turns slower");
        assert_eq!(Status::pace_of(None, &settings), 1.0);
        assert_eq!(Status::turn_pace_of(None, &settings), 1.0);
    }

    #[test]
    fn a_hold_stops_the_actor_until_it_runs_out_and_a_shorter_one_never_cuts_it() {
        let settings = Settings::default();
        let mut status = Status::default();
        assert!(!status.is_held() && !Status::holds(None));
        assert!(status.hold(1.0));
        assert!(status.is_held());
        assert_eq!(status.pace(&settings), 0.0, "held, it moves at no pace");
        status.hold(0.25);
        status.tick(0.5);
        assert!(status.is_held(), "the longer hold stands");
        status.tick(0.6);
        assert!(!status.is_held());
        assert_eq!(status.pace(&settings), 1.0);
    }

    #[test]
    fn taking_a_stance_ends_the_one_before() {
        let mut status = Status::default();
        let timed = Timed { pace: 1.0, remaining: 5.0 };
        status.take(Stance::Bloodlust, timed);
        assert_eq!(status.held_stance(), Some(Stance::Bloodlust));
        status.take(Stance::Brace, timed);
        assert_eq!(status.held_stance(), Some(Stance::Brace), "the new one holds");
        assert_eq!(status.lifesteal(), 0.0, "and the one before is over");
        assert!(status.is_braced() && !status.hold(1.0), "a brace refuses a hold");
        status.tick(5.0);
        assert_eq!(status.held_stance(), None, "a stance runs out on its own");
    }

    #[test]
    fn a_block_stops_as_many_attacks_as_it_says_and_no_more() {
        let mut status = Status { block: Some(Block { ability: AbilityType::Clash, attacks: 1, remaining: 2.0, power: 0.0 }), ..default() };
        assert!(status.stop().is_some(), "the next attack is stopped");
        assert!(status.stop().is_none(), "and the one after lands");
        let mut late = Status { block: Some(Block { ability: AbilityType::Clash, attacks: 1, remaining: 2.0, power: 0.0 }), ..default() };
        late.tick(2.0);
        assert!(late.stop().is_none(), "run out, it stops nothing");
    }
}
