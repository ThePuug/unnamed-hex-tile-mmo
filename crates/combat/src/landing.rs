//! What lands on an actor: damage on its health, a change to its status,
//! and a wound's ticks. Each is sent whole to the clients as it changes.

use std::time::Duration;

use bevy::prelude::*;
use common_bevy::{
    commitment::{rung, Commitment},
    components::{resources::{Endurance, Health}, status::Status, ActorAttributes},
    message::{AbilityType, Component, Do, Event as GameEvent, Outcome},
    moment::Moment,
    tuning::Tuning,
};

/// How damage comes: with a blow, one that Precision made the more of, or a
/// wound's tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    Struck,
    Critical,
    Ticks,
}

/// Takes `damage` from `health`, `target`'s, as `source`'s `ability` and
/// tells every client: the one place damage lands, whatever dealt it.
/// `how` marks a wound's tick, shown apart from a blow, and a critical one.
pub fn damage(source: Entity, target: Entity, ability: AbilityType, damage: f32, how: How, health: &mut Health, writer: &mut MessageWriter<Do>) {
    health.state = (health.state - damage).max(0.0);
    writer.write(Do { event: GameEvent::Resolved { ent: source, ability, target: Some(target), damage, outcome: Outcome::Landed, dot: how == How::Ticks, critical: how == How::Critical } });
    writer.write(Do { event: GameEvent::Incremental { ent: target, component: Component::Health(*health) } });
}

/// Changes `ent`'s status by `change` and sends the whole of it. What is
/// no actor has none, and nothing takes hold of it.
pub fn update(ent: Entity, statuses: &mut Query<&mut Status>, writer: &mut MessageWriter<Do>, change: impl FnOnce(&mut Status)) {
    let Ok(mut status) = statuses.get_mut(ent) else { return };
    change(&mut status);
    writer.write(Do { event: GameEvent::Incremental { ent, component: Component::Status(*status) } });
}

/// Stacks of bleed laid on an actor at once: damage over time, a tick a
/// second until its ticks run out. A stack deals the same whatever laid
/// it (`Tuning::bleed_tick`), stronger only as the skill that laid it
/// was, so it carries its own tick. Bleeds stack: each runs its own
/// length, and all on one actor tick together.
#[derive(Clone, Copy, Debug)]
pub struct Wound {
    pub source: Entity,
    pub ability: AbilityType,
    /// Damage each of its stacks deals a tick
    pub damage: f32,
    pub stacks: u32,
    /// When its next tick lands, on the game clock
    pub next: Moment,
    pub ticks: u8,
}

/// The wounds on an actor, each running out on its own.
#[derive(Clone, Component, Debug, Default)]
pub struct Wounds(pub Vec<Wound>);

impl Wounds {
    /// The stacks of bleed on the actor, whoever laid them
    pub fn stacks(&self) -> u32 {
        self.0.iter().map(|wound| wound.stacks).sum()
    }

    /// The count a `Status` carries of them
    pub fn shown(&self) -> u8 {
        self.stacks().min(u8::MAX as u32) as u8
    }
}

/// How many of its ticks a blow Grit holds back is spread over
pub const SPREAD: usize = 3;

/// What Grit holds back of the blows on an actor
/// (`abilities::commitment`): one wound, a tick every `Tuning::grit_tick`
/// seconds, each blow's part in equal shares on its next [`SPREAD`] ticks.
#[derive(Clone, Component, Copy, Debug, Default)]
pub struct Deferred {
    /// What each coming tick deals, the nearest first
    pub ticks: [f32; SPREAD],
    /// When the nearest lands, on the game clock: none while it holds
    /// nothing
    pub next: Option<Moment>,
    /// The blow it last held back, which its ticks are told as
    pub by: Option<(Entity, AbilityType)>,
}

impl Deferred {
    /// Everything it has yet to deal
    pub fn held(&self) -> f32 {
        self.ticks.iter().sum()
    }

    /// Holds `damage` of `source`'s `ability` back, a share on each coming
    /// tick, the nearest `every` after `now` where none was coming
    pub fn hold(&mut self, source: Entity, ability: AbilityType, damage: f32, now: Moment, every: Duration) {
        for tick in &mut self.ticks {
            *tick += damage / SPREAD as f32;
        }
        self.next.get_or_insert(now + every);
        self.by = Some((source, ability));
    }

    /// Empties the furthest tick that holds anything, and says what it
    /// held
    pub fn forgive(&mut self) -> f32 {
        let forgiven = self.ticks.iter_mut().rev().find(|tick| **tick > 0.0).map_or(0.0, std::mem::take);
        if self.held() <= 0.0 {
            self.next = None;
        }
        forgiven
    }
}

/// Who last hurt an actor, and when on the game clock: what a Reprisal
/// answers (`abilities::wound`).
#[derive(Clone, Component, Copy, Debug, Default)]
pub struct Hurt(pub Option<(Entity, Moment)>);

impl Hurt {
    /// Whether `foe` hurt it last, no longer than `secs` before `now`
    pub fn answers(&self, foe: Entity, now: Moment, secs: f32) -> bool {
        self.0.is_some_and(|(by, at)| by == foe && now.since(at).as_secs_f32() <= secs)
    }
}

/// How long after the last blow between them a creature still counts a player
/// as one that fights it.
const FIGHTS_FOR: Duration = Duration::from_secs(30);

/// The players a creature fights, and when each last struck it, was struck at
/// by it or parried it: whose what it leaves is. One that only stood by is none
/// of them, and one that stood in the way is.
#[derive(Clone, Component, Debug, Default)]
pub struct Fought(Vec<(Entity, Moment)>);

impl Fought {
    /// Notes a blow between it and `player` at `now`.
    pub fn with(&mut self, player: Entity, now: Moment) {
        match self.0.iter_mut().find(|(known, _)| *known == player) {
            Some((_, at)) => *at = now,
            None => self.0.push((player, now)),
        }
    }

    /// Who fights it still at `now`, in the order they came to.
    pub fn by(&self, now: Moment) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().filter(move |(_, at)| now.since(*at) <= FIGHTS_FOR).map(|&(player, _)| player)
    }
}

/// Lands every wound's tick that has come due, past every block, drops
/// the wounds that have none left and keeps the count its bearer's
/// `Status` carries. The wounds one skill of one
/// source laid land as one tick, less by their bearer's Composure as its
/// pool stands. What Grit held back ticks beside them, whole, since
/// Composure took its part as the blow landed, and never taking the part
/// of its health Grit's facet keeps from it. The dead bleed nothing.
pub fn tick_wounds(
    time: Res<Time>,
    runtime: Res<crate::RunTime>,
    tuning: Res<Tuning>,
    mut wounded: Query<(Entity, &mut Wounds, Option<&mut Deferred>, &mut Health, Option<&ActorAttributes>, Option<&Endurance>, Option<&mut Status>)>,
    mut writer: MessageWriter<Do>,
) {
    let now = runtime.now(&time);
    let every = Duration::from_secs_f32(tuning.grit_tick.max(0.1));
    for (ent, mut wounds, deferred, mut health, attrs, endurance, status) in &mut wounded {
        if wounds.0.is_empty() && deferred.as_ref().is_none_or(|held| held.next.is_none()) {
            continue;
        }
        let fullness = endurance.map_or(0.0, |pool| pool.state / pool.max.max(f32::EPSILON));
        let spared = attrs.map_or(0.0, |attrs| attrs.composure(&tuning, fullness));
        let kept = attrs.map_or(0.0, |attrs| rung(tuning.grit_floor, tuning.grit_floor_step, attrs.rungs(Commitment::Grit).facet)) * health.max;
        let mut due: Vec<(Entity, AbilityType, f32)> = Vec::new();
        for wound in &mut wounds.0 {
            while wound.ticks > 0 && wound.next <= now {
                match due.iter_mut().find(|(source, ability, _)| (*source, *ability) == (wound.source, wound.ability)) {
                    Some((.., tick)) => *tick += wound.damage * wound.stacks as f32,
                    None => due.push((wound.source, wound.ability, wound.damage * wound.stacks as f32)),
                }
                wound.ticks -= 1;
                wound.next += Duration::from_secs(1);
            }
        }
        for (source, ability, tick) in due {
            if health.state > 0.0 && tick > 0.0 {
                damage(source, ent, ability, tick * (1.0 - spared), How::Ticks, &mut health, &mut writer);
            }
        }
        wounds.0.retain(|wound| wound.ticks > 0 && health.state > 0.0);
        if let Some(mut status) = status.filter(|status| status.bleeds != wounds.shown()) {
            status.bleeds = wounds.shown();
            writer.write(Do { event: GameEvent::Incremental { ent, component: Component::Status(*status) } });
        }
        let Some(mut held) = deferred else { continue };
        while let Some(next) = held.next.filter(|&next| next <= now) {
            let tick = held.ticks[0].min((health.state - kept).max(0.0));
            if let Some((source, ability)) = held.by.filter(|_| tick > 0.0) {
                damage(source, ent, ability, tick, How::Ticks, &mut health, &mut writer);
            }
            held.ticks.rotate_left(1);
            held.ticks[SPREAD - 1] = 0.0;
            held.next = (held.held() > 0.0 && health.state > 0.0).then_some(next + every);
        }
        if health.state <= 0.0 {
            *held = Deferred::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn a_wound_ticks_once_a_second_until_it_runs_out() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<crate::RunTime>();
        world.init_resource::<Tuning>();
        world.init_resource::<Messages<Do>>();
        let source = world.spawn_empty().id();
        let wound = Wound { source, ability: AbilityType::Frenzy, damage: 10.0, stacks: 1, next: Moment::from_millis(1_000), ticks: 3 };
        let wounded = world.spawn((Wounds(vec![wound]), Health::full(100.0))).id();
        let at = |world: &mut World, millis: u128| {
            world.resource_mut::<crate::RunTime>().elapsed_offset = millis;
            world.run_system_once(tick_wounds).unwrap();
            world.get::<Health>(wounded).unwrap().state
        };
        assert_eq!(at(&mut world, 500), 100.0, "nothing before its first tick");
        let first = at(&mut world, 1_000);
        assert!(first < 100.0);
        assert_eq!(at(&mut world, 1_500), first, "one tick a second");
        let last = at(&mut world, 10_000);
        assert!(last < first && last > 0.0, "the rest land and no more");
        assert!(world.get::<Wounds>(wounded).unwrap().0.is_empty(), "spent, it is gone");
    }

    #[test]
    fn the_wounds_one_skill_laid_land_as_one_tick_and_each_runs_its_own_length() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<crate::RunTime>();
        world.init_resource::<Tuning>();
        world.init_resource::<Messages<Do>>();
        let source = world.spawn_empty().id();
        let wound = |ticks| Wound { source, ability: AbilityType::Graze, damage: 5.0, stacks: 2, next: Moment::from_millis(1_000), ticks };
        let wounded = world.spawn((Wounds(vec![wound(1), wound(2)]), Health::full(100.0))).id();
        let mut at = |millis: u128| {
            world.resource_mut::<crate::RunTime>().elapsed_offset = millis;
            world.run_system_once(tick_wounds).unwrap();
            let told = world.resource_mut::<Messages<Do>>().drain().filter(|told| matches!(told.event, GameEvent::Resolved { .. })).count();
            (world.get::<Health>(wounded).unwrap().state, told)
        };
        assert_eq!(at(1_000), (80.0, 1), "two stacks, one tick");
        assert_eq!(at(2_000), (70.0, 1), "the longer runs on alone");
    }

    #[test]
    fn what_grit_holds_back_lands_a_share_a_tick_and_a_later_blow_joins_the_ticks_still_coming() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<crate::RunTime>();
        world.init_resource::<Tuning>();
        world.init_resource::<Messages<Do>>();
        let every = Duration::from_secs_f32(Tuning::DEFAULT.grit_tick);
        let source = world.spawn_empty().id();
        let mut held = Deferred::default();
        held.hold(source, AbilityType::Frenzy, 30.0, Moment::from_millis(0), every);
        let bearer = world.spawn((Wounds::default(), held, Health::full(100.0))).id();
        let at = |world: &mut World, ticks: f32| {
            world.resource_mut::<crate::RunTime>().elapsed_offset = every.mul_f32(ticks).as_millis();
            world.run_system_once(tick_wounds).unwrap();
            world.get::<Health>(bearer).unwrap().state
        };
        assert_eq!(at(&mut world, 0.5), 100.0, "nothing before its first tick");
        assert_eq!(at(&mut world, 1.0), 90.0, "a third at the first");
        world.get_mut::<Deferred>(bearer).unwrap().hold(source, AbilityType::Frenzy, 30.0, Moment::from_millis(0), every);
        assert_eq!(at(&mut world, 2.0), 70.0, "a later blow's share lands with the tick already coming");
        assert_eq!(at(&mut world, 9.0), 40.0, "all of both, and no more");
        assert_eq!(world.get::<Deferred>(bearer).unwrap().next, None, "empty, it keeps no clock");
    }
}
