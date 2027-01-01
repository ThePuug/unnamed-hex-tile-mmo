//! What a player rides, whichever mount it is (`common::mount`): it rides out
//! of combat, and anything but riding puts it on its feet, opening a glider
//! (`common_bevy::systems::movement::press`) and being thrown by a bouncer
//! (`movement::Afoot`) among the rest. The ride is `Status::mounted`, sent
//! whole to every client that sees the actor, so each moves and draws it as
//! its mount goes.

use bevy::prelude::*;

use common::mount::{Dismount, Kind};
use common_bevy::{
    components::{resources::CombatState, status::Status, Air, AirTime, Mounts},
    message::{Component, Event, *},
    settings::Settings,
    systems::movement::shakes,
};

use crate::systems::gathering::Hands;

/// Gets a player on a mount or off it as its client asks: on only out of
/// combat, away from work and with its feet on the ground, and off anywhere.
pub fn try_mount(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut statuses: Query<&mut Status>,
    riders: Query<(Option<&CombatState>, Option<&Hands>, Option<&AirTime>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Mount { ent, on } } = message else { continue };
        let (ent, on) = (*ent, *on);
        let Ok((combat, hands, air)) = riders.get(ent) else { continue };
        if on.is_some_and(Kind::is_second) {
            continue;
        }
        if on.is_some() && (combat.is_some_and(|c| c.in_combat) || hands.is_some_and(|hands| hands.work.is_some()) || air.is_some_and(|air| air.state.airborne())) {
            info!("mount: {ent} refused, in combat, at work or in the air");
            continue;
        }
        if statuses.get(ent).map_or(None, |s| s.mounted) == on {
            continue;
        }
        info!("mount: {ent} rides {on:?}");
        combat::landing::update(ent, &mut statuses, &mut writer, |status| status.mounted = on);
    }
}

/// Has a player take another second mount it has unlocked with it as its client
/// asks, on its feet or its first, on the ground or off it, and never in a
/// fight.
pub fn try_second(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut statuses: Query<&mut Status>,
    players: Query<(&Mounts, Option<&CombatState>, Option<&AirTime>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Second { ent, kind } } = message else { continue };
        let (ent, kind) = (*ent, *kind);
        let Ok((mounts, combat, air)) = players.get(ent) else { continue };
        if combat.is_some_and(|combat| combat.in_combat) || air.is_some_and(|air| air.state == Air::Gliding) {
            continue;
        }
        if !kind.is_second() || !mounts.0.contains(&kind) || !statuses.get(ent).is_ok_and(|status| status.second != kind && status.mounted != Some(status.second)) {
            continue;
        }
        info!("mount: {ent} has {kind:?} for its second");
        combat::landing::update(ent, &mut statuses, &mut writer, |status| status.second = kind);
    }
}

/// Puts a rider on its feet as it enters combat, uses a skill, starts at a
/// gather or is struck, each where its mount says that ends the ride
/// (`Kind::ends`). A player a blow hurts gets on no second mount for a while
/// either (`Status::shake`), whatever it was on, and its glider is gone as its
/// next input runs (`movement::shaken_off`). Read off the `Do`s those send, so
/// its own goes by `Commands`: the bus is not both read and written by one
/// system.
pub fn dismount(
    mut reader: MessageReader<Do>,
    mut commands: Commands,
    mut statuses: Query<(&mut Status, Has<Mounts>)>,
    settings: Res<Settings>,
) {
    for message in reader.read() {
        if let Event::Resolved { target: Some(struck), outcome: Outcome::Landed, damage, dot: false, .. } = message.event {
            if let Some((mut status, _)) = statuses.get_mut(struck).ok().filter(|&(_, rides)| rides && damage > 0.0) {
                status.shake(shakes(&settings));
                commands.write_message(Do { event: Event::Incremental { ent: struck, component: Component::Status(*status) } });
            }
        }
        let (ent, by) = match message.event {
            // An ability as it starts and as it lands; a wound's tick
            // names its striker long after the blow
            Event::Activate { ent, .. }
            | Event::Resolved { ent, dot: false, .. }
            | Event::Activity { ent, activity: Some(_) } => (ent, Dismount::Busy),
            Event::Incremental { ent, component: Component::CombatState(CombatState { in_combat: true, .. }) } => (ent, Dismount::Fight),
            _ => continue,
        };
        let Ok((mut status, _)) = statuses.get_mut(ent) else { continue };
        if status.mounted.is_some_and(|kind| kind.ends(by)) {
            status.dismount(by);
            commands.write_message(Do { event: Event::Incremental { ent, component: Component::Status(*status) } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// What a player that rides `from` is on after it asks for `on`, `air` as
    /// it stands or flies.
    fn asked(air: Air, from: Option<Kind>, on: Option<Kind>) -> Option<Kind> {
        let mut world = World::new();
        world.init_resource::<Messages<Try>>();
        world.init_resource::<Messages<Do>>();
        let ent = world.spawn((Status { mounted: from, ..default() }, AirTime { state: air, ..default() })).id();
        world.write_message(Try { event: Event::Mount { ent, on } });
        world.run_system_once(try_mount).unwrap();
        world.get::<Status>(ent).unwrap().mounted
    }

    /// A player gets on its horse on the ground and nowhere in the air, and
    /// off it in either; off its skis onto it; and on its skis by no asking.
    #[test]
    fn a_horse_is_got_on_from_the_ground() {
        let horse = Some(Kind::Horse);
        assert_eq!(asked(Air::Grounded, None, horse), horse);
        assert_eq!(asked(Air::Grounded, Some(Kind::Skis), horse), horse);
        assert_eq!(asked(Air::Grounded, None, Some(Kind::Skis)), None);
        for air in [Air::Crouching { left: 50, pace: 40, rises: 250 }, Air::Rising(100), Air::Falling(-400), Air::Falling(300), Air::Gliding] {
            assert_eq!(asked(air, None, horse), None, "it got on in the air, {air:?}");
            assert_eq!(asked(air, horse, None), None, "it did not get off in the air, {air:?}");
        }
    }

    #[test]
    fn a_second_mount_is_changed_out_of_a_fight_and_not_while_it_is_ridden() {
        let had = |mounts: &Mounts, mounted: Option<Kind>, second: Kind, kind: Kind, state: Air, in_combat: bool| {
            let mut world = World::new();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            let ent = world.spawn((Status { mounted, second, ..default() }, mounts.clone(), AirTime { state, ..default() }, CombatState { in_combat, ..default() })).id();
            world.write_message(Try { event: Event::Second { ent, kind } });
            world.run_system_once(try_second).unwrap();
            world.get::<Status>(ent).unwrap().second
        };
        let has = |mounts: &Mounts, mounted, second, kind| had(mounts, mounted, second, kind, Air::Grounded, false);
        let all = &Mounts(Kind::ALL.to_vec());
        assert_eq!(had(all, None, Kind::Skis, Kind::Glider, Air::Falling(300), false), Kind::Glider, "off a cliff it may yet take its glider");
        assert_eq!(had(all, None, Kind::Skis, Kind::Glider, Air::Falling(300), true), Kind::Skis, "but not in a fight");
        assert_eq!(had(all, None, Kind::Glider, Kind::Skis, Air::Gliding, false), Kind::Glider, "nor under the one it has");
        assert_eq!(has(&Mounts::default(), None, Kind::Glider, Kind::Skis), Kind::Glider, "it is not unlocked");
        assert_eq!(has(all, None, Kind::Glider, Kind::Skis), Kind::Skis);
        assert_eq!(has(all, Some(Kind::Horse), Kind::Skis, Kind::Glider), Kind::Glider);
        assert_eq!(has(all, Some(Kind::Skis), Kind::Skis, Kind::Glider), Kind::Skis);
        assert_eq!(has(all, None, Kind::Glider, Kind::Horse), Kind::Glider);
    }

    /// A fight begun ends a ride on the horse alone; a blow that hurts ends any
    /// and keeps its player off its second mount for a while, and one stopped, a
    /// wound's tick or a blow on a creature does neither.
    #[test]
    fn a_hit_has_a_rider_off_any_mount_and_a_fight_off_its_horse() {
        let after = |mounted: Kind, event: fn(Entity) -> Event, player: bool| {
            let mut world = World::new();
            world.init_resource::<Messages<Do>>();
            world.init_resource::<Settings>();
            let ent = world.spawn(Status { mounted: Some(mounted), ..default() }).id();
            if player {
                world.entity_mut(ent).insert(Mounts::default());
            }
            world.write_message(Do { event: event(ent) });
            world.run_system_once(dismount).unwrap();
            let status = *world.get::<Status>(ent).unwrap();
            (status.mounted, status.is_shaken())
        };
        let fight = |ent| Event::Incremental { ent, component: Component::CombatState(CombatState { in_combat: true, ..default() }) };
        assert_eq!(after(Kind::Horse, fight, true), (None, false));
        assert_eq!(after(Kind::Skis, fight, true), (Some(Kind::Skis), false));
        let blow = |target| Event::Resolved { ent: Entity::PLACEHOLDER, ability: AbilityType::Bite, target: Some(target), damage: 5.0, outcome: Outcome::Landed, dot: false, critical: false };
        for kind in [Kind::Horse, Kind::Skis] {
            assert_eq!(after(kind, blow, true), (None, true), "{kind:?}");
        }
        assert_eq!(after(Kind::Skis, blow, false), (Some(Kind::Skis), false));
        let blocked = |target| Event::Resolved { ent: Entity::PLACEHOLDER, ability: AbilityType::Bite, target: Some(target), damage: 0.0, outcome: Outcome::Blocked, dot: false, critical: false };
        let tick = |target| Event::Resolved { ent: Entity::PLACEHOLDER, ability: AbilityType::Bite, target: Some(target), damage: 5.0, outcome: Outcome::Landed, dot: true, critical: false };
        for spares in [blocked as fn(Entity) -> Event, tick] {
            assert_eq!(after(Kind::Skis, spares, true), (Some(Kind::Skis), false));
        }
    }

    #[test]
    fn work_has_a_rider_off_any_mount() {
        for kind in [Kind::Horse, Kind::Skis] {
            let mut world = World::new();
            world.init_resource::<Messages<Do>>();
            world.init_resource::<Settings>();
            let ent = world.spawn(Status { mounted: Some(kind), ..default() }).id();
            world.write_message(Do { event: Event::Activity { ent, activity: Some(common::gathering::Activity::Haul) } });
            world.run_system_once(dismount).unwrap();
            assert_eq!(world.get::<Status>(ent).unwrap().mounted, None, "{kind:?}");
        }
    }
}
