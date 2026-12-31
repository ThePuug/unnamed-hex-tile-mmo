//! A player's horse, and its skis, which go on and come off as it does: it rides out of combat, and anything but riding puts
//! it on its feet, opening a glider (`common_bevy::systems::movement::press`)
//! and being thrown by a bouncer (`movement::Afoot`) among the rest. The ride is
//! `Status::mounted`, sent whole to every client that sees the actor, so
//! each moves and draws it at the horse's pace.

use bevy::prelude::*;

use common_bevy::{
    components::{resources::CombatState, status::Status, AirTime},
    message::{Component, Event, *},
};

use crate::systems::gathering::Hands;

/// Gets a player on its horse or its skis, or off them, as its client asks: on only out of
/// combat, away from work and with its feet on the ground, and off anywhere.
pub fn try_mount(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut statuses: Query<&mut Status>,
    riders: Query<(Option<&CombatState>, Option<&Hands>, Option<&AirTime>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Mount { ent, skis, on } } = message else { continue };
        let (ent, skis, on) = (*ent, *skis, *on);
        let Ok((combat, hands, air)) = riders.get(ent) else { continue };
        if on && (combat.is_some_and(|c| c.in_combat) || hands.is_some_and(|hands| hands.work.is_some()) || air.is_some_and(|air| air.state.airborne())) {
            info!("mount: {ent} refused, in combat, at work or in the air");
            continue;
        }
        if statuses.get(ent).map_or(false, |s| if skis { s.skis } else { s.mounted }) == on {
            continue;
        }
        info!("mount: {ent} gets {}", if on { "on" } else { "off" });
        combat::landing::update(ent, &mut statuses, &mut writer, |status| (status.mounted, status.skis) = (on && !skis, on && skis));
    }
}

/// Puts a rider on its feet as it enters combat, uses a skill or starts
/// at a gather. Read off the `Do`s those send, so its own goes by
/// `Commands`: the bus is not both read and written by one system.
pub fn dismount(
    mut reader: MessageReader<Do>,
    mut commands: Commands,
    mut statuses: Query<&mut Status>,
) {
    for message in reader.read() {
        let ent = match message.event {
            // An ability as it starts and as it lands; a wound's tick
            // names its striker long after the blow
            Event::Activate { ent, .. }
            | Event::Resolved { ent, dot: false, .. }
            | Event::Activity { ent, activity: Some(_) } => ent,
            Event::Incremental { ent, component: Component::CombatState(CombatState { in_combat: true, .. }) } => ent,
            _ => continue,
        };
        let Ok(mut status) = statuses.get_mut(ent) else { continue };
        if status.mounted || status.skis {
            (status.mounted, status.skis) = (false, false);
            commands.write_message(Do { event: Event::Incremental { ent, component: Component::Status(*status) } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::Air;

    /// A player gets on its horse on the ground and nowhere in the air, and
    /// off it in either.
    #[test]
    fn a_horse_is_got_on_from_the_ground() {
        let asked = |air: Air, mounted: bool| {
            let mut world = World::new();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            let ent = world.spawn((Status { mounted, ..default() }, AirTime { state: air, ..default() })).id();
            world.write_message(Try { event: Event::Mount { ent, skis: false, on: !mounted } });
            world.run_system_once(try_mount).unwrap();
            world.get::<Status>(ent).unwrap().mounted
        };
        assert!(asked(Air::Grounded, false));
        for air in [Air::Crouching { left: 50, pace: 40, rises: 250 }, Air::Rising(100), Air::Falling(-400), Air::Falling(300), Air::Gliding] {
            assert!(!asked(air, false), "it got on in the air, {air:?}");
            assert!(!asked(air, true), "it did not get off in the air, {air:?}");
        }
    }

    /// Skis go on as a horse is got on, from the ground alone and in place of
    /// the horse, and work has them off.
    #[test]
    fn skis_go_on_and_come_off_as_a_horse_does() {
        let asked = |air: Air, status: Status, skis: bool, on: bool| {
            let mut world = World::new();
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            let ent = world.spawn((status, AirTime { state: air, ..default() })).id();
            world.write_message(Try { event: Event::Mount { ent, skis, on } });
            world.run_system_once(try_mount).unwrap();
            let status = world.get::<Status>(ent).unwrap();
            (status.mounted, status.skis)
        };
        let (rides, skis) = (Status { mounted: true, ..default() }, Status { skis: true, ..default() });
        assert_eq!(asked(Air::Grounded, default(), true, true), (false, true));
        assert_eq!(asked(Air::Grounded, rides, true, true), (false, true), "off its horse onto them");
        assert_eq!(asked(Air::Grounded, skis, false, true), (true, false), "and off them onto it");
        assert_eq!(asked(Air::Falling(100), default(), true, true), (false, false));
        assert_eq!(asked(Air::Falling(100), skis, true, false), (false, false));

        let mut world = World::new();
        world.init_resource::<Messages<Do>>();
        let ent = world.spawn(skis).id();
        world.write_message(Do { event: Event::Activity { ent, activity: Some(common::gathering::Activity::Haul) } });
        world.run_system_once(dismount).unwrap();
        assert!(!world.get::<Status>(ent).unwrap().skis, "at work it is off them");
    }
}
